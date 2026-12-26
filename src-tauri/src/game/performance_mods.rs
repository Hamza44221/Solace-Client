use std::{collections::BTreeMap, path::Path};

use futures_util::{stream, StreamExt, TryStreamExt};
use reqwest::Client;
use serde::Deserialize;

use super::{
    modrinth::{self, ProjectFile},
    download::WORKERS,
    managed_mods,
    mods,
    versions::Loader,
    DEFAULT_VERSION,
};

const PROJECTS: &[&str] = &[
    "sodium",
    "lithium",
    "ferrite-core",
    "immediatelyfast",
    "entityculling",
    "fabric-api", // Provides the Fabric modules Sodium uses, even when omitted from its API metadata.
];

const FABRIC_API: &str = "fabric-api";

pub(super) fn manages_performance_mods(loader: Loader, version: &str) -> bool {
    loader == Loader::Fabric && matches!(version, DEFAULT_VERSION | "1.20.4")
}

pub(super) fn is_managed_project(slug: &str) -> bool {
    PROJECTS.contains(&slug)
}

fn has_fabric_api(directory: &Path) -> std::io::Result<bool> {
    if let Some(filename) = managed_mods::recorded(directory, FABRIC_API)? {
        if let Some(path) = managed_mods::existing(directory, &filename)? {
            if managed_mods::is_disabled(&path) || mods::fabric_id(&path).as_deref() == Some(FABRIC_API) {
                return Ok(true);
            }
        }
    }
    Ok(mods::find_fabric_mod(directory, FABRIC_API)?.is_some())
}

pub(super) async fn ensure_fabric_api(directory: &Path, version: &str) -> Result<(), String> {
    if has_fabric_api(directory).map_err(|error| error.to_string())? {
        return Ok(());
    }
    let client = modrinth::client()?;
    let release = latest_version(&client, FABRIC_API, version).await?;
    let file = release.files.iter()
        .find(|file| file.primary && modrinth::is_safe_filename(&file.filename, ".jar"))
        .ok_or("Modrinth did not provide a primary Fabric API JAR.")?;
    install_jar(&client, directory, FABRIC_API, file).await
}

#[derive(Deserialize)]
struct ModVersion {
    id: String,
    project_id: String,
    date_published: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<ProjectFile>,
    dependencies: Vec<ModDependency>,
}

impl ModVersion {
    fn is_compatible(&self, minecraft_version: &str) -> bool {
        self.game_versions
            .iter()
            .any(|version| version == minecraft_version)
            && self.loaders.iter().any(|loader| loader == "fabric")
    }
}

#[derive(Deserialize)]
struct ModDependency {
    dependency_type: String,
    project_id: Option<String>,
    version_id: Option<String>,
}

pub(super) async fn ensure_performance_mods(
    mods_dir: &Path,
    minecraft_version: &str,
) -> Result<(), String> {
    let client = modrinth::client()?;

    let mut selected = BTreeMap::new();
    let mut dependencies = Vec::new();
    let projects: Vec<_> = PROJECTS.iter().map(|project| (*project).to_owned()).collect();
    let lookups = projects.into_iter().map(|project| {
        let client = client.clone();
        let minecraft_version = minecraft_version.to_owned();
        async move {
            let version = latest_version(&client, &project, &minecraft_version).await?;
            Ok::<_, String>((project, version))
        }
    });
    let resolved: Vec<_> = stream::iter(lookups).buffer_unordered(WORKERS).try_collect().await?;
    for (project, mut version) in resolved {
        dependencies.append(&mut version.dependencies);
        selected.insert(version.project_id.clone(), (project.to_owned(), version));
    }

    while let Some(dependency) = dependencies.pop() {
        if dependency.dependency_type != "required" {
            continue;
        }
        let mut version = if let Some(version_id) = dependency.version_id {
            if selected
                .values()
                .any(|(_, version)| version.id == version_id)
            {
                continue;
            }
            modrinth::json(client.get(format!("{}/version/{version_id}", modrinth::API))).await?
        } else if let Some(project_id) = dependency.project_id {
            if selected.contains_key(&project_id) {
                continue;
            }
            latest_version(&client, &project_id, minecraft_version).await?
        } else {
            return Err(
                "A performance mod requires a dependency without a Modrinth project or version ID."
                    .into(),
            );
        };

        let project = version.project_id.clone();
        if !version.is_compatible(minecraft_version) || selected.contains_key(&project) {
            return Err(format!("Required Modrinth version {} for {project} conflicts with the Minecraft {minecraft_version} Fabric mod set.", version.id));
        }
        dependencies.append(&mut version.dependencies);
        selected.insert(project.clone(), (project, version));
    }

    stream::iter(selected.into_values().map(|(name, version)| {
        let client = &client;
        async move {
            let file = version.files.iter()
                .find(|file| file.primary && modrinth::is_safe_filename(&file.filename, ".jar"))
                .ok_or_else(|| format!("Modrinth did not provide a primary JAR for {name}."))?;
            install_jar(client, mods_dir, &name, file).await
        }
    })).buffer_unordered(WORKERS).try_for_each(|()| async { Ok(()) }).await
}

async fn latest_version(
    client: &Client,
    project: &str,
    minecraft_version: &str,
) -> Result<ModVersion, String> {
    let mut url = reqwest::Url::parse(&format!("{}/project/{project}/version", modrinth::API))
        .map_err(|error| format!("Could not build the Modrinth request for {project}: {error}"))?;
    url.query_pairs_mut()
        .append_pair("game_versions", &format!(r#"["{minecraft_version}"]"#))
        .append_pair("loaders", r#"["fabric"]"#)
        .append_pair("include_changelog", "false");
    let versions: Vec<ModVersion> = modrinth::json(client.get(url)).await?;
    versions
        .into_iter()
        .filter(|version| version.is_compatible(minecraft_version))
        .max_by(|left, right| left.date_published.cmp(&right.date_published))
        .ok_or_else(|| {
            format!(
                "Modrinth has no {project} version for Minecraft {minecraft_version} with Fabric."
            )
        })
}

async fn install_jar(
    client: &Client,
    mods_dir: &Path,
    name: &str,
    file: &ProjectFile,
) -> Result<(), String> {
    if name == FABRIC_API && has_fabric_api(mods_dir).map_err(|error| error.to_string())? {
        return Ok(());
    }
    // A JAR supplied by the user may already provide this mod under another name.
    let fabric_id = if name == "ferrite-core" { "ferritecore" } else { name };
    if managed_mods::recorded(mods_dir, name).map_err(|error| error.to_string())?.is_none()
        && mods::find_fabric_mod(mods_dir, fabric_id)
            .map_err(|error| error.to_string())?
            .is_some_and(|path| path != mods_dir.join(&file.filename))
    {
        return Ok(());
    }
    managed_mods::install(client, mods_dir, name, file, false)
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha512};
    use std::{fs, io::Write};

    #[tokio::test]
    async fn fabric_api_keeps_a_renamed_disabled_jar() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("custom-api.jar.disabled");
        let mut jar = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        jar.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        jar.write_all(br#"{"id":"fabric-api"}"#).unwrap();
        jar.finish().unwrap();

        ensure_fabric_api(directory.path(), "1.21.11").await.unwrap();
        assert!(path.is_file());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn automatic_install_respects_disabled_and_deleted_mods() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("mods");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("astra-sodium.jar.disabled"), b"mod").unwrap();
        managed_mods::migrate(&directory).unwrap();
        let file = ProjectFile {
            primary: true,
            filename: "sodium-fabric-0.6.13.jar".into(),
            url: "invalid".into(),
            hashes: modrinth::FileHashes {
                sha512: format!("{:x}", Sha512::digest(b"mod")),
            },
            size: 3,
        };
        let client = Client::new();
        install_jar(&client, &directory, "sodium", &file)
            .await
            .unwrap();
        let disabled = directory.join("sodium-fabric-0.6.13.jar.disabled");
        assert!(disabled.is_file());
        assert!(!directory.join("sodium.jar.disabled").exists());

        managed_mods::remember_removal(&directory, &file.filename).unwrap();
        fs::remove_file(disabled).unwrap();
        install_jar(&client, &directory, "sodium", &file)
            .await
            .unwrap();
        assert!(!directory.join(&file.filename).exists());
    }
}
