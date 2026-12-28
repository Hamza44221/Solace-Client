use std::{io::ErrorKind, path::Path};

use reqwest::Client;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha512};
use tauri::{AppHandle, State};
use tokio::{
    fs,
    io::{AsyncReadExt, BufWriter},
};
use crate::file_io as files;

use super::{
    instances, mods, performance_mods,
    versions::{catalog_release, Loader},
    LaunchState,
};

pub(super) const API: &str = "https://api.modrinth.com/v2";
const SEARCH_LIMIT: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectType {
    Mod,
    Resourcepack,
    Shader,
}

impl ProjectType {
    fn name(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::Resourcepack => "resourcepack",
            Self::Shader => "shader",
        }
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::Resourcepack => "resourcepacks",
            Self::Shader => "shaderpacks",
        }
    }

    fn platform(self, loader: Loader) -> &'static str {
        match self {
            Self::Mod => loader.directory(),
            Self::Resourcepack => "minecraft",
            Self::Shader if matches!(loader, Loader::Fabric | Loader::NeoForge) => "iris",
            Self::Shader => "optifine",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Mod => ".jar",
            Self::Resourcepack | Self::Shader => ".zip",
        }
    }
}

#[derive(Deserialize, Serialize)]
pub struct ProjectHit {
    #[serde(rename(deserialize = "project_id"))]
    id: String,
    slug: String,
    title: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
}

#[derive(Deserialize)]
struct SearchResults {
    hits: Vec<ProjectHit>,
    total_hits: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    hits: Vec<ProjectHit>,
    total_hits: u64,
    page_size: u32,
}

#[derive(Deserialize)]
struct Project {
    id: String,
    slug: String,
    title: String,
    project_type: String,
}

#[derive(Deserialize)]
struct StoreVersion {
    date_published: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<ProjectFile>,
}

#[derive(Deserialize)]
pub(super) struct ProjectFile {
    pub(super) primary: bool,
    pub(super) filename: String,
    pub(super) url: String,
    pub(super) hashes: FileHashes,
    pub(super) size: u64,
}

#[derive(Deserialize)]
pub(super) struct FileHashes {
    pub(super) sha512: String,
}

#[tauri::command]
pub async fn search_modrinth(
    query: String,
    project_type: ProjectType,
    version: String,
    loader: Loader,
    offset: u32,
) -> Result<SearchPage, String> {
    if catalog_release(&version).is_none() {
        return Err("Select a Minecraft 1.14 or newer instance to browse Modrinth.".into());
    }
    let results = search(&client()?, &query, project_type, &version, loader, offset).await?;
    Ok(SearchPage {
        hits: results.hits,
        total_hits: results.total_hits,
        page_size: SEARCH_LIMIT,
    })
}

async fn search(
    client: &Client,
    query: &str,
    project_type: ProjectType,
    version: &str,
    loader: Loader,
    offset: u32,
) -> Result<SearchResults, String> {
    if project_type == ProjectType::Mod && loader == Loader::Vanilla {
        return Ok(SearchResults {
            hits: Vec::new(),
            total_hits: 0,
        });
    }
    let facets = serde_json::json!([
        [format!("versions:{version}")],
        [format!("categories:{}", project_type.platform(loader))],
        [format!("project_type:{}", project_type.name())],
    ]);
    let query = query.trim();
    let url = format!("{API}/search");
    let response = client.get(url).query(&[
        ("query", query),
        ("facets", &facets.to_string()),
        ("limit", &SEARCH_LIMIT.to_string()),
        ("offset", &offset.to_string()),
        (
            "index",
            if query.is_empty() {
                "downloads"
            } else {
                "relevance"
            },
        ),
    ]);
    json(response).await
}

#[tauri::command]
pub async fn install_modrinth_project(
    app: AppHandle,
    state: State<'_, LaunchState>,
    project_id: String,
    instance_id: String,
    project_type: ProjectType,
) -> Result<String, String> {
    let _permit = state.claim(&instance_id)?;
    let root = instances::app_directory(&app)?;
    install_in_instance(&client()?, &root, &instance_id, &project_id, project_type).await
}

async fn install_in_instance(
    client: &Client,
    root: &Path,
    instance_id: &str,
    id: &str,
    project_type: ProjectType,
) -> Result<String, String> {
    let instance = instances::lookup(root, instance_id)?;
    let game_dir = instances::game_directory(root, &instance)?;
    let version = instance.version.as_str();
    let loader = instance.loader;
    if catalog_release(version).is_none() {
        return Err("Select a Minecraft 1.14 or newer instance to install this project.".into());
    }
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err("Invalid Modrinth project ID.".into());
    }
    if project_type == ProjectType::Mod && loader == Loader::Vanilla {
        return Err(format!(
            "{} needs a mod loader to install mods.",
            instance.name
        ));
    }

    let project: Project = json(client.get(format!("{API}/project/{id}"))).await?;
    if project.project_type != project_type.name() {
        return Err("This Modrinth project does not match the selected tab.".into());
    }
    let platform = project_type.platform(loader);
    let versions: Vec<StoreVersion> =
        json(client.get(format!("{API}/project/{id}/version")).query(&[
            ("game_versions", serde_json::json!([version]).to_string()),
            ("loaders", serde_json::json!([platform]).to_string()),
            ("include_changelog", "false".into()),
        ]))
        .await?;
    let latest = versions
        .iter()
        .filter(|candidate| {
            candidate
                .game_versions
                .iter()
                .any(|supported| supported == version)
                && candidate
                    .loaders
                    .iter()
                    .any(|supported| supported == platform)
        })
        .max_by_key(|candidate| &candidate.date_published)
        .ok_or_else(|| {
            format!(
                "{} has no compatible download for {} (Minecraft {version} · {}).",
                project.title,
                instance.name,
                loader.label()
            )
        })?;
    let file = latest
        .files
        .iter()
        .find(|file| file.primary)
        .ok_or_else(|| format!("{} does not provide a primary download.", project.title))?;
    if !is_safe_filename(&file.filename, project_type.extension()) {
        return Err(format!(
            "Modrinth provided an unsupported filename for {}.",
            project.title
        ));
    }

    let directory = instances::content_directory(&game_dir, project_type.folder())?;
    let installed = if project_type == ProjectType::Mod {
        super::managed_mods::migrate(&directory).map_err(|error| error.to_string())?;
        let key = if (performance_mods::manages_performance_mods(loader, version)
            && performance_mods::is_managed_project(&project.slug))
            || super::managed_mods::recorded(&directory, &project.slug).map_err(|error| error.to_string())?.is_some()
        {
            Some(project.slug.as_str())
        } else if super::managed_mods::recorded(&directory, &project.id).map_err(|error| error.to_string())?.is_some() {
            Some(project.id.as_str())
        } else {
            None
        };
        if let Some(key) = key {
            super::managed_mods::install(client, &directory, key, file, true).await?
        } else {
            let destination = mods::mod_download_path(&directory, &file.filename).map_err(|error| error.to_string())?;
            download_file(client, file, &destination, false).await?
        }
    } else {
        download_file(client, file, &directory.join(&file.filename), false).await?
    };
    Ok(if installed {
        format!("Installed {} in {}.", project.title, instance.name)
    } else {
        format!(
            "{} is already installed in {}.",
            project.title, instance.name
        )
    })
}

pub(super) fn client() -> Result<Client, String> {
    super::download::client()
        .map_err(|error| format!("Could not initialize Modrinth: {error}"))
}

pub(super) async fn json<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, String> {
    request
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|error| format!("Modrinth request failed: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Could not read the Modrinth response: {error}"))
}

pub(super) fn is_safe_filename(name: &str, extension: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|digit| {
            matches!(
                digit,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    !stem.is_empty()
        && !reserved
        && name.ends_with(extension)
        && !name
            .chars()
            .any(|character| character.is_control() || "/\\:<>\"|?*".contains(character))
}

pub(super) async fn file_matches(path: &Path, file: &ProjectFile) -> Result<bool, String> {
    let metadata = files::retry_async(path, "inspect mod", || fs::symlink_metadata(path)).await.map_err(|error| error.to_string())?;
    Ok(metadata.is_file() && metadata.len() == file.size
        && file_hash(path).await?.eq_ignore_ascii_case(&file.hashes.sha512))
}

pub(super) async fn download_file(
    client: &Client,
    file: &ProjectFile,
    destination: &Path,
    replace: bool,
) -> Result<bool, String> {
    match files::retry_async(destination, "inspect mod", || fs::symlink_metadata(destination)).await {
        Ok(metadata) => {
            if !metadata.is_file() {
                return Err(format!("{} is not a regular file.", destination.display()));
            }
            if file_matches(destination, file).await? {
                return Ok(false);
            }
            if !replace {
                return Err(format!(
                    "A different file named {} is already in this instance.",
                    file.filename
                ));
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Could not check {}: {error}",
                destination.display()
            ))
        }
    }

    let error = |message: std::io::Error| format!("Could not save {}: {message}", file.filename);
    let staging_path = destination.to_path_buf();
    let (temporary, handle) = tauri::async_runtime::spawn_blocking(move || {
        let temporary = files::stage(&staging_path)?;
        let handle = files::retry(&staging_path, "open staged mod for", || temporary.reopen())?;
        Ok::<_, std::io::Error>((temporary, handle))
    }).await.map_err(|error| error.to_string())?.map_err(error)?;
    let mut output = BufWriter::with_capacity(256 * 1024, fs::File::from_std(handle));
    eprintln!("[Solace] Downloading {}", file.filename);
    let mut response = client
        .get(&file.url)
        .send()
        .await
        .and_then(|response| response.error_for_status())
        .map_err(|error| format!("Could not download {}: {error}", file.filename))?;
    let mut hash = Sha512::new();
    let mut size = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Could not finish downloading {}: {error}", file.filename))?
    {
        size += chunk.len() as u64;
        if size > file.size {
            break;
        }
        hash.update(&chunk);
        files::write_all_async(destination, &mut output, &chunk).await.map_err(error)?;
    }
    if size != file.size
        || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&file.hashes.sha512)
    {
        return Err(format!(
            "The download for {} failed its integrity check.",
            file.filename
        ));
    }
    files::flush_async(destination, &mut output).await.map_err(error)?;
    files::retry_async(destination, "sync mod", || output.get_ref().sync_all()).await.map_err(error)?;
    drop(output);
    let destination = destination.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || files::publish(temporary, &destination, replace))
        .await.map_err(|error| error.to_string())?.map_err(error)?;
    Ok(true)
}

async fn file_hash(path: &Path) -> Result<String, String> {
    let error = |error: std::io::Error| format!("Could not read {}: {error}", path.display());
    let mut file = files::retry_async(path, "open mod", || fs::File::open(path)).await.map_err(error)?;
    let mut buffer = [0u8; 16 * 1024];
    let mut hash = Sha512::new();
    loop {
        let count = file.read(&mut buffer).await.map_err(error)?;
        if count == 0 {
            return Ok(format!("{:x}", hash.finalize()));
        }
        hash.update(&buffer[..count]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_project_filenames_for_the_selected_type() {
        assert!(is_safe_filename("Sodium-1.21.1.jar", ".jar"));
        assert!(is_safe_filename("Faithful 32x - 1.21.1.zip", ".zip"));
        for name in [
            "../outside.jar",
            "sub\\mod.jar",
            "C:outside.jar",
            "NUL.jar",
            "COM1.jar",
            "shader.zip",
        ] {
            assert!(!is_safe_filename(name, ".jar"));
        }
    }

    #[tokio::test]
    #[ignore = "queries live Modrinth and downloads files into a temporary instance"]
    async fn live_store_searches_and_installs_each_project_type() {
        let client = client().unwrap();
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let active_id = "fabric-1.20.4-1";
        let target_id = "fabric-1.21.1-1";
        let active_directory = root.join("instances").join(active_id);
        let target_directory = root.join("instances").join(target_id);
        fs::create_dir_all(&active_directory).await.unwrap();
        fs::create_dir_all(&target_directory).await.unwrap();
        fs::write(
            root.join("instances.json"),
            serde_json::json!([
                { "id": active_id, "name": "Active", "version": "1.20.4", "loader": "fabric" },
                { "id": target_id, "name": "Target", "version": "1.21.1", "loader": "fabric" },
            ])
            .to_string(),
        )
        .await
        .unwrap();

        let first = search(&client, "", ProjectType::Mod, "1.20.4", Loader::Fabric, 0)
            .await
            .unwrap();
        let next = search(
            &client,
            "",
            ProjectType::Mod,
            "1.20.4",
            Loader::Fabric,
            SEARCH_LIMIT,
        )
        .await
        .unwrap();
        assert_eq!(first.hits.len(), SEARCH_LIMIT as usize);
        assert_eq!(next.hits.len(), SEARCH_LIMIT as usize);
        assert!(first.total_hits > u64::from(SEARCH_LIMIT));
        assert_ne!(first.hits[0].id, next.hits[0].id);

        for (project_type, query, slug) in [
            (ProjectType::Mod, "Sodium", "sodium"),
            (ProjectType::Resourcepack, "Faithful 32x", "faithful-32x"),
            (
                ProjectType::Shader,
                "Complementary",
                "complementary-reimagined",
            ),
        ] {
            let results = search(&client, query, project_type, "1.21.1", Loader::Fabric, 0)
                .await
                .unwrap();
            let project = results
                .hits
                .iter()
                .find(|project| project.slug == slug)
                .unwrap();
            let payload = serde_json::to_value(project).unwrap();
            assert_eq!(payload["id"], project.id);
            let message = install_in_instance(&client, root, target_id, &project.id, project_type)
                .await
                .unwrap();
            assert!(message.starts_with("Installed "));
            assert!(message.ends_with(" in Target."));
            assert!(!active_directory.join(project_type.folder()).exists());
            let mut files = fs::read_dir(target_directory.join(project_type.folder()))
                .await
                .unwrap();
            let mut downloads = Vec::new();
            while let Some(file) = files.next_entry().await.unwrap() {
                if file.file_name().to_string_lossy().ends_with(project_type.extension()) {
                    downloads.push(file.file_name());
                }
            }
            assert_eq!(downloads.len(), 1);
            let message = install_in_instance(&client, root, target_id, &project.id, project_type)
                .await
                .unwrap();
            assert!(message.ends_with("is already installed in Target."));
        }
        let target_mods = target_directory.join("mods");
        let target_filename = super::super::managed_mods::recorded(&target_mods, "sodium").unwrap().unwrap();
        assert!(target_filename.starts_with("sodium-"));
        install_in_instance(&client, root, active_id, "sodium", ProjectType::Mod)
            .await
            .unwrap();
        let active_mods = active_directory.join("mods");
        let active_filename = super::super::managed_mods::recorded(&active_mods, "sodium").unwrap().unwrap();
        assert_ne!(
            file_hash(&active_mods.join(active_filename))
                .await
                .unwrap(),
            file_hash(&target_mods.join(target_filename))
                .await
                .unwrap(),
        );
    }
}
