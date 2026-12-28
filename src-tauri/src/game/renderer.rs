use std::{fs, path::{Path, PathBuf}};

use serde::Deserialize;

use crate::file_io as files;

use super::{managed_mods, modrinth::{self, ProjectFile}, mods::{fabric_id, regular_file_exists}};

const KEY: &str = "vulkanmod";
const PARKED_NAME: &str = ".solace-vulkanmod.cached";
const PROJECT: &str = "JYQhtZtO";

pub(super) struct Renderer {
    pub vulkan: bool,
    pub notice: Option<String>,
}

impl Renderer {
    fn standard(notice: Option<String>) -> Self { Self { vulkan: false, notice } }
}

#[derive(Deserialize)]
struct Release {
    id: String,
    project_id: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    date_published: String,
    version_type: String,
    files: Vec<ProjectFile>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    dependency_type: String,
}

fn conflict_name(id: &str) -> Option<&'static str> {
    match id {
        "sodium" | "sodium-extra" | "reeses-sodium-options" => Some("Sodium or a Sodium add-on"),
        "iris" => Some("Iris"),
        "embeddium" => Some("Embeddium"),
        "canvas" => Some("Canvas"),
        "indium" => Some("Indium"),
        "optifabric" | "optifine" => Some("OptiFine or OptiFabric"),
        _ => None,
    }
}

#[derive(Default)]
struct InstalledRenderers {
    external_vulkan: bool,
    conflicts: Vec<&'static str>,
}

pub(super) fn is_managed(directory: &Path, filename: &str) -> bool {
    managed_mods::recorded(directory, KEY).ok().flatten()
        .is_some_and(|name| name.eq_ignore_ascii_case(filename))
}

fn installed(directory: &Path, managed: Option<&str>) -> std::io::Result<InstalledRenderers> {
    let mut result = InstalledRenderers::default();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if managed.is_some_and(|managed| name.eq_ignore_ascii_case(managed)) || !name.to_ascii_lowercase().ends_with(".jar")
            || !entry.file_type()?.is_file() {
            continue;
        }
        let id = fabric_id(&entry.path());
        match id.as_deref() {
            Some("vulkanmod") => result.external_vulkan = true,
            Some(id) => result.conflicts.extend(conflict_name(id)),
            None if name.eq_ignore_ascii_case("sodium.jar") => result.conflicts.extend(conflict_name("sodium")),
            _ => {}
        }
    }
    result.conflicts.sort_unstable();
    result.conflicts.dedup();
    Ok(result)
}

fn park(active: Option<PathBuf>, cached: &Path) -> Result<(), String> {
    let error = |err: std::io::Error| format!("Could not deactivate the launcher-managed VulkanMod: {err}");
    if let Some(active) = active.filter(|path| !managed_mods::is_disabled(path)) {
        if !regular_file_exists(&active).map_err(error)? {
            return Ok(());
        }
        regular_file_exists(cached).map_err(error)?;
        files::rename(active, cached).map_err(error)?;
    }
    Ok(())
}

pub(super) async fn prepare(directory: &Path, version: &str, requested: bool) -> Result<Renderer, String> {
    let filename = managed_mods::recorded(directory, KEY).map_err(|error| error.to_string())?;
    let managed = match filename.as_deref() {
        Some(name) => managed_mods::existing(directory, name).map_err(|error| error.to_string())?,
        None => None,
    };
    let cached = directory.join(PARKED_NAME);
    let mods = installed(directory, filename.as_deref()).map_err(|error| format!("Could not check renderer compatibility: {error}"))?;
    let conflicts = mods.conflicts.join(", ");
    if mods.external_vulkan {
        park(managed, &cached)?;
        if !conflicts.is_empty() {
            return Err(format!("This instance contains VulkanMod and {conflicts}. Turn one renderer off in Mods → Installed before playing."));
        }
        return Ok(Renderer { vulkan: true, notice: None });
    }
    if !requested {
        park(managed, &cached)?;
        return Ok(Renderer::standard(None));
    }
    if managed.as_deref().is_some_and(managed_mods::is_disabled) {
        return Ok(Renderer::standard(Some("VulkanMod is disabled in Mods → Installed. Using the instance’s regular renderer.".into())));
    }
    if !conflicts.is_empty() {
        park(managed, &cached)?;
        return Ok(Renderer::standard(Some(format!(
            "VulkanMod was skipped because {conflicts} is enabled. Turn it off in Mods → Installed to use VulkanMod."
        ))));
    }

    let ready = async {
        let client = modrinth::client()?;
        let releases: Vec<Release> = modrinth::json(
            client.get(format!("{}/project/{PROJECT}/version", modrinth::API)).query(&[
                ("game_versions", serde_json::json!([version]).to_string()),
                ("loaders", r#"["fabric"]"#.into()),
                ("include_changelog", "false".into()),
            ]),
        ).await?;
        let (stable, file) = compatible_file(&releases, version)
            .ok_or_else(|| format!("No compatible standalone VulkanMod stable release or prerelease for Minecraft {version} Fabric."))?;
        let active = directory.join(&file.filename);
        if managed.is_none() && managed_mods::existing(directory, &file.filename).map_err(|error| error.to_string())?.is_none() {
            modrinth::download_file(&client, file, &cached, true).await?;
            if fabric_id(&cached).as_deref() != Some(KEY) {
                return Err("The downloaded archive is missing the VulkanMod mod ID.".into());
            }
            managed_mods::record(directory, KEY, &file.filename).map_err(|error| error.to_string())?;
            files::rename(&cached, &active).map_err(|error| format!("Could not activate VulkanMod: {error}"))?;
        } else {
            managed_mods::install(&client, directory, KEY, file, true).await?;
        }
        if fabric_id(&active).as_deref() != Some(KEY) {
            return Err("The downloaded archive is missing the VulkanMod mod ID.".into());
        }
        Ok::<_, String>(stable)
    }.await;
    match ready {
        Ok(stable) => Ok(Renderer {
            vulkan: true,
            notice: (!stable).then(|| format!("Minecraft {version} is using a prerelease of VulkanMod.")),
        }),
        Err(error) => {
            if let Some(filename) = managed_mods::recorded(directory, KEY).map_err(|error| error.to_string())? {
                park(Some(directory.join(filename)), &cached)?;
            }
            Ok(Renderer::standard(Some(format!("{error} Using the instance’s regular renderer."))))
        }
    }
}

fn compatible_file<'a>(releases: &'a [Release], version: &str) -> Option<(bool, &'a ProjectFile)> {
    releases.iter()
        .filter(|release| release.project_id == PROJECT && matches!(release.version_type.as_str(), "release" | "beta")
            && release.game_versions.iter().any(|game| game == version)
            && release.loaders.iter().any(|loader| loader == "fabric")
            && !release.dependencies.iter().any(|dep| dep.dependency_type == "required"))
        .filter_map(|release| {
            if release.id.is_empty() || !release.id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return None;
            }
            let prefix = format!("https://cdn.modrinth.com/data/{PROJECT}/versions/{}/", release.id);
            let file = release.files.iter().find(|file| {
                file.primary && modrinth::is_safe_filename(&file.filename, ".jar") && file.url.starts_with(&prefix)
            })?;
            Some((release.version_type == "release", &release.date_published, file))
        })
        .max_by_key(|(stable, date, _)| (*stable, *date))
        .map(|(stable, _, file)| (stable, file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn jar(directory: &Path, filename: &str, id: &str) {
        let mut zip = zip::ZipWriter::new(fs::File::create(directory.join(filename)).unwrap());
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        write!(zip, r#"{{"id":"{id}"}}"#).unwrap();
        zip.finish().unwrap();
    }

    #[tokio::test]
    async fn conflict_parks_managed_renderer_and_leaves_user_mods_untouched() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let filename = "VulkanMod_1.21.11.jar";
        jar(path, filename, "vulkanmod");
        managed_mods::record(path, KEY, filename).unwrap();
        jar(path, "renamed-renderer.jar", "sodium");
        let result = prepare(path, "1.21.11", true).await.unwrap();
        assert!(!result.vulkan);
        assert!(result.notice.unwrap().contains("Sodium"));
        assert!(path.join(PARKED_NAME).is_file());
        assert!(!path.join(filename).exists());
        assert!(path.join("renamed-renderer.jar").is_file());
        jar(path, "user-vulkan.jar", "vulkanmod");
        assert!(prepare(path, "1.21.11", false).await.err().unwrap().contains("before playing"));
    }

    #[tokio::test]
    async fn disabled_user_choice_survives_the_global_preference() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let filename = "VulkanMod_1.21.11.jar";
        let disabled = format!("{filename}.disabled");
        jar(path, &disabled, "vulkanmod");
        managed_mods::record(path, KEY, filename).unwrap();
        let result = prepare(path, "1.21.11", true).await.unwrap();
        assert!(!result.vulkan);
        assert!(path.join(disabled).is_file());
        assert!(!path.join(filename).exists());
    }

    #[tokio::test]
    #[ignore = "queries Modrinth and downloads a real VulkanMod release"]
    async fn installs_and_reuses_a_verified_version_and_skips_unsupported_versions() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let result = prepare(path, "1.21.11", true).await.unwrap();
        assert!(result.vulkan, "{:?}", result.notice);
        let filename = managed_mods::recorded(path, KEY).unwrap().unwrap();
        assert!(filename.starts_with("VulkanMod"));
        let active = path.join(filename);
        let modified = fs::metadata(&active).unwrap().modified().unwrap();
        assert!(!prepare(path, "1.21.11", false).await.unwrap().vulkan);
        assert!(prepare(path, "1.21.11", true).await.unwrap().vulkan);
        assert_eq!(fs::metadata(&active).unwrap().modified().unwrap(), modified);
        assert!(!prepare(path, "1.14", true).await.unwrap().vulkan);
        assert!(!active.exists());
    }
}
