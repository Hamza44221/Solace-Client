use std::{collections::HashSet, path::Path, sync::Arc, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

use mc_launcher_core::{
    core::version::VersionJson,
    install::client::read_version_json,
    loader::{forge, neoforge},
    prelude::{LoaderSpec, LoaderVersion},
};
use reqwest::Client;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::State;
use tokio::sync::Mutex;

const MOJANG: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const FABRIC: &str = "https://meta.fabricmc.net/v2/versions/game";
const NEOFORGE: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const FORGE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric,
    NeoForge,
    Forge,
}

impl Loader {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric => "Fabric",
            Self::NeoForge => "NeoForge",
            Self::Forge => "Forge",
        }
    }

    pub(super) fn directory(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Fabric => "fabric",
            Self::NeoForge => "neoforge",
            Self::Forge => "forge",
        }
    }
}

#[derive(Default)]
pub struct CatalogState(Mutex<Option<(Instant, Arc<Catalog>)>>);

#[derive(Clone, Serialize)]
pub struct VersionInfo {
    id: String,
    r#type: String,
    loaders: Vec<Loader>,
}

struct Catalog {
    client: Client,
    versions: Vec<(VersionInfo, String)>,
    neoforge: Vec<String>,
    forge: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    versions: Vec<ManifestVersion>,
}

#[derive(Deserialize)]
struct ManifestVersion {
    id: String,
    r#type: String,
    url: String,
}

#[derive(Deserialize)]
struct FabricGameVersion {
    version: String,
}

#[tauri::command]
pub async fn get_available_versions(
    state: State<'_, CatalogState>,
    refresh: Option<bool>,
) -> Result<Vec<VersionInfo>, String> {
    let catalog = state.catalog(refresh.unwrap_or(false)).await?;
    Ok(catalog
        .versions
        .iter()
        .map(|(version, _)| version.clone())
        .collect())
}

impl CatalogState {
    async fn catalog(&self, force: bool) -> Result<Arc<Catalog>, String> {
        let mut cached = self.0.lock().await;
        if !force {
            if let Some((loaded, catalog)) = &*cached {
                if loaded.elapsed() < Duration::from_secs(300) {
                    return Ok(Arc::clone(catalog));
                }
            }
        }
        match fetch_catalog().await {
            Ok(catalog) => {
                let catalog = Arc::new(catalog);
                *cached = Some((Instant::now(), Arc::clone(&catalog)));
                Ok(catalog)
            }
            Err(error) if !force && cached.is_some() => {
                eprintln!("[Solace] Could not refresh the Minecraft catalog: {error}");
                Ok(Arc::clone(&cached.as_ref().unwrap().1))
            }
            Err(error) => Err(error),
        }
    }

    async fn supported_version(
        &self,
        id: &str,
        loader: Loader,
    ) -> Result<(Arc<Catalog>, String), String> {
        if catalog_release(id).is_none() {
            return Err("Solace supports Minecraft 1.14 and newer.".into());
        }
        let catalog = self.catalog(false).await?;
        let (entry, url) = catalog
            .versions
            .iter()
            .find(|(version, _)| version.id == id)
            .ok_or_else(|| format!("Minecraft {id} is unavailable."))?;
        if !entry.loaders.contains(&loader) {
            return Err(format!(
                "{} is unavailable for Minecraft {id}.",
                loader.label()
            ));
        }
        let url = url.clone();
        Ok((catalog, url))
    }

    pub(super) async fn validate_selection(&self, id: &str, loader: Loader) -> Result<(), String> {
        self.supported_version(id, loader).await.map(|_| ())
    }

    pub(super) async fn launch_options(
        &self,
        id: &str,
        loader: Loader,
        minecraft_dir: &Path,
    ) -> Result<(u8, Option<LoaderSpec>, Option<VersionJson>), String> {
        let (catalog, url) = self.supported_version(id, loader).await?;
        let root = minecraft_dir.to_path_buf();
        let expected = id.to_owned();
        let cached = tokio::task::spawn_blocking(move || read_version_json(&root, &expected).ok()
            .filter(|value| value.id.as_deref() == Some(expected.as_str()) && value.inherits_from.is_none()))
            .await.map_err(|error| format!("Could not read the Minecraft profile cache: {error}"))?;
        let metadata = match cached {
            Some(cached) => Some(cached),
            None => match get_json::<VersionJson>(&catalog.client, &url).await {
                Ok(version) if version.id.as_deref() == Some(id) && version.inherits_from.is_none() => Some(version),
                Ok(_) => return Err("Mojang returned an unexpected version profile.".into()),
                Err(error) => {
                    eprintln!("[Solace] Minecraft {id} metadata unavailable, using the version fallback: {error}");
                    None
                }
            }
        };
        let declared_java = metadata.as_ref().and_then(|value| value.java_version.as_ref())
            .and_then(|entry| u8::try_from(entry.major_version).ok()).filter(|&version| version > 0);
        let java = required_java(id, declared_java);
        let specification = match loader {
            // The core represents Vanilla as an InstallRequest without a loader.
            Loader::Vanilla => None,
            Loader::Fabric => Some(LoaderSpec::Fabric {
                version: LoaderVersion::LatestStable,
            }),
            Loader::NeoForge => Some(LoaderSpec::NeoForge {
                version: LoaderVersion::Exact(
                    neoforge::latest_for_minecraft(&catalog.neoforge, id)
                        .map_err(|error| error.to_string())?
                        .into(),
                ),
            }),
            Loader::Forge => Some(LoaderSpec::Forge {
                version: LoaderVersion::Exact(
                    forge::latest_for_minecraft(&catalog.forge, id)
                        .map_err(|error| error.to_string())?
                        .into(),
                ),
            }),
        };
        Ok((java, specification, metadata))
    }
}

fn required_java(id: &str, declared: Option<u8>) -> u8 {
    // Mojang lists Java 16 for 1.17. Solace uses Java 17 for that generation.
    if matches!(numeric_version(id), Some((1, 14..=21, _))) {
        fallback_java(id)
    } else {
        declared.unwrap_or_else(|| fallback_java(id))
    }
}

fn fallback_java(id: &str) -> u8 {
    let version = numeric_version(id).unwrap_or((25, 0, 0));
    if version <= (1, 16, 5) {
        8
    } else if version <= (1, 20, 4) {
        17
    } else if version.0 == 1 && version.1 <= 21 {
        21
    } else {
        25
    }
}

pub(super) fn release_number(id: &str) -> Option<(u32, u32, u32)> {
    numeric_version(id).filter(|version| *version >= (1, 8, 9))
}

pub(super) fn catalog_release(id: &str) -> Option<(u32, u32, u32)> {
    release_number(id).filter(|version| *version >= (1, 14, 0))
}

fn numeric_version(id: &str) -> Option<(u32, u32, u32)> {
    let mut parts = id.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    (parts.next().is_none() && id.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.'))
    .then_some((major, minor, patch))
}

async fn fetch_catalog() -> Result<Catalog, String> {
    let client = super::download::client().map_err(|error| error.to_string())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let manifest_url = format!("{MOJANG}?solace_refresh={now}");
    let (manifest, fabric, neo_versions, forge_versions) = tokio::join!(
        get_json::<Manifest>(&client, &manifest_url),
        get_json::<Vec<FabricGameVersion>>(&client, FABRIC),
        maven_versions(&client, NEOFORGE),
        maven_versions(&client, FORGE),
    );
    let manifest =
        manifest.map_err(|error| format!("Could not load Mojang's release catalog: {error}"))?;
    let fabric: HashSet<_> = provider_or_empty("Fabric", fabric)
        .into_iter()
        .map(|entry| entry.version)
        .collect();
    let neoforge = provider_or_empty("NeoForge", neo_versions);
    let mut forge = provider_or_empty("Forge", forge_versions);
    // Maven metadata is not always ordered within a Minecraft version.
    forge.sort_by_cached_key(|version| {
        version.split('-').nth(1).unwrap_or_default().split('.')
            .map(|part| part.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>()
    });
    let mut versions: Vec<_> = manifest
        .versions
        .into_iter()
        .filter_map(|version| {
            catalog_release(&version.id)?;
            if version.r#type != "release" {
                return None;
            }
            let mut loaders = vec![Loader::Vanilla];
            if fabric.contains(&version.id) {
                loaders.push(Loader::Fabric);
            }
            if neoforge::latest_for_minecraft(&neoforge, &version.id).is_ok() {
                loaders.push(Loader::NeoForge);
            }
            if forge::latest_for_minecraft(&forge, &version.id).is_ok() {
                loaders.push(Loader::Forge);
            }
            Some((
                VersionInfo {
                    id: version.id,
                    r#type: version.r#type,
                    loaders,
                },
                version.url,
            ))
        })
        .collect();
    versions.sort_by_key(|(entry, _)| std::cmp::Reverse(catalog_release(&entry.id)));
    Ok(Catalog {
        client,
        versions,
        neoforge,
        forge,
    })
}

fn provider_or_empty<T>(name: &str, result: Result<Vec<T>, String>) -> Vec<T> {
    result.unwrap_or_else(|error| {
        eprintln!("[Solace] Could not load {name} versions: {error}");
        Vec::new()
    })
}

async fn get_json<T: DeserializeOwned>(client: &Client, url: &str) -> Result<T, String> {
    client
        .get(url)
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())
}

async fn maven_versions(client: &Client, url: &str) -> Result<Vec<String>, String> {
    let xml = client
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .text()
        .await
        .map_err(|error| error.to_string())?;
    forge::parse_maven_metadata(&xml)
        .map(|metadata| metadata.versions)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_legacy_and_calendar_releases_but_rejects_unsafe_ids() {
        assert_eq!(release_number("1.8.9"), Some((1, 8, 9)));
        assert_eq!(release_number("1.21.11"), Some((1, 21, 11)));
        assert_eq!(release_number("26.4"), Some((26, 4, 0)));
        assert_eq!(release_number("1.8.8"), None);
        assert_eq!(release_number("26.4.1-rc-1"), None);
        assert_eq!(release_number("../1.21.1"), None);
        assert_eq!(catalog_release("1.8.9"), None);
        assert_eq!(catalog_release("1.13.2"), None);
        assert_eq!(catalog_release("1.14"), Some((1, 14, 0)));
        assert_eq!(catalog_release("26.4"), Some((26, 4, 0)));
    }

    #[test]
    fn matches_java_to_the_supported_release_generations() {
        for (release, java) in [("1.14", 8), ("1.16.5", 8), ("1.17", 17), ("1.20.4", 17),
            ("1.20.5", 21), ("1.21.11", 21), ("26.1", 25)] {
            assert_eq!(required_java(release, None), java);
        }
        assert_eq!(required_java("1.17.1", Some(16)), 17);
        assert_eq!(required_java("26.4", Some(32)), 32);
    }

    #[tokio::test]
    #[ignore = "queries live Mojang and loader metadata"]
    async fn live_catalog_resolves_vanilla_and_loader_options() {
        let state = CatalogState::default();
        let profile_cache = tempfile::tempdir().unwrap();
        let catalog = state.catalog(true).await.unwrap();
        assert!(catalog.versions.iter().any(|(version, _)| version.id == "1.21.11"));
        let cached = state.catalog(false).await.unwrap();
        assert!(Arc::ptr_eq(&catalog, &cached));
        let refreshed = state.catalog(true).await.unwrap();
        assert!(!Arc::ptr_eq(&cached, &refreshed));
        assert!(catalog.versions.iter().any(|(version, _)| version.id == "1.14"));
        assert!(catalog.versions.iter().all(|(version, _)| catalog_release(&version.id).is_some()));
        assert!(catalog.versions.iter().any(
            |(version, _)| release_number(&version.id).is_some_and(|(major, _, _)| major >= 26)
        ));
        assert!(matches!(
            state
                .launch_options("1.21.1", Loader::Vanilla, profile_cache.path())
                .await
                .unwrap(),
            (21, None, _)
        ));
        assert!(matches!(
            state
                .launch_options("1.20.4", Loader::NeoForge, profile_cache.path())
                .await
                .unwrap(),
            (17, Some(LoaderSpec::NeoForge { .. }), _)
        ));
        assert!(matches!(
            state.launch_options("1.14.4", Loader::Forge, profile_cache.path()).await.unwrap(),
            (8, Some(LoaderSpec::Forge { .. }), _)
        ));
        assert!(state.launch_options("1.8.9", Loader::Fabric, profile_cache.path()).await.is_err());
    }
}
