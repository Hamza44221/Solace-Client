use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Cursor},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};
use url::Url;

use super::{plain_motd, public_ip, read_status, resolve_server, Players, ServerAddress};
use crate::game::download;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_ICON_BYTES: usize = 64 * 1024;
const MAX_CACHE_ENTRIES: usize = 256;
const ICON_TTL: u64 = 24 * 60 * 60;
const MISS_TTL: u64 = 5 * 60;
const ICON_PROVIDERS: &[&str] = &[
    "https://mc-api.co/v1/icon/",
    "https://api.mcsrvstat.us/icon/",
    "https://api.mcstatus.io/v2/icon/",
];
// The latter two services return these valid-looking placeholders when an icon is unavailable.
const DEFAULT_ICONS: &[&str] = &[
    "269ccdff0970b73aa3b93ef8c05f6584333d1a953cb9c822a65f0adef2505614",
    "64c805f532718c4e4201b9bd66525923dc9d80db0f2f13ae02532b831ca9a17c",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PopularServer {
    name: String,
    host: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    icon_urls: Vec<String>,
    asset_key: Option<String>,
}

static POPULAR_SERVERS: LazyLock<Vec<PopularServer>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("popular_servers.json")).expect("valid built-in server catalog")
});

fn popular_server(host: &str) -> Option<&'static PopularServer> {
    POPULAR_SERVERS
        .iter()
        .flat_map(|server| std::iter::once(&server.host).chain(&server.aliases).map(move |name| (name, server)))
        .filter(|(name, _)| host == name.as_str() || host.strip_suffix(name.as_str()).is_some_and(|prefix| prefix.ends_with('.')))
        .max_by_key(|(name, _)| name.len())
        .map(|(_, server)| server)
}

pub(crate) fn catalog_name(address: &str) -> Option<&'static str> {
    let address = ServerAddress::parse(address).ok()?;
    popular_server(&address.host).map(|server| server.name.as_str())
}

#[derive(Deserialize, Serialize)]
struct CacheEntry {
    image: Option<String>,
    expires: u64,
}

type IconCache = HashMap<String, CacheEntry>;

#[derive(Default)]
pub struct ServerIcons(Mutex<Option<IconCache>>);

impl ServerIcons {
    fn get(&self, path: Option<&Path>, key: &str) -> Option<Option<String>> {
        let mut state = self.0.lock().ok()?;
        state.get_or_insert_with(|| load_cache(path))
            .get(key)
            .filter(|entry| entry.expires > seconds_now())
            .map(|entry| entry.image.clone())
    }

    fn remember(&self, path: Option<&Path>, key: String, image: Option<String>) {
        let Ok(mut state) = self.0.lock() else { return };
        let cache = state.get_or_insert_with(|| load_cache(path));
        let now = seconds_now();
        cache.retain(|_, entry| entry.expires > now);
        if cache.len() >= MAX_CACHE_ENTRIES && !cache.contains_key(&key) {
            if let Some(oldest) = cache.iter().min_by_key(|(_, entry)| entry.expires).map(|(key, _)| key.clone()) {
                cache.remove(&oldest);
            }
        }
        let expires = now + if image.is_some() { ICON_TTL } else { MISS_TTL };
        cache.insert(key, CacheEntry { image, expires });
        if let Some(path) = path {
            // Rich Presence still works if the cache directory is unavailable.
            let _ = save_cache(path, cache);
        }
    }
}

fn seconds_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn load_cache(path: Option<&Path>) -> IconCache {
    path.filter(|path| fs::metadata(path).is_ok_and(|metadata| metadata.len() <= 512 * 1024))
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_cache(path: &Path, cache: &IconCache) -> io::Result<()> {
    let directory = path.parent().ok_or_else(|| io::Error::other("Missing icon cache directory"))?;
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(temporary.as_file_mut(), cache)?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordServerStatus {
    display_name: Option<String>,
    motd: Option<String>,
    online_players: Option<u32>,
    max_players: Option<u32>,
    small_image: Option<String>,
}

#[derive(Deserialize)]
struct PublicStatus {
    online: bool,
    motd: Option<PublicMotd>,
    players: Option<Players>,
}

#[derive(Deserialize)]
struct PublicMotd {
    clean: String,
}

#[tauri::command]
pub async fn discord_server_status(
    app: AppHandle,
    ip: String,
    client_id: String,
    asset_key: Option<String>,
    icons: State<'_, ServerIcons>,
) -> Result<DiscordServerStatus, String> {
    let address = ServerAddress::parse(&ip)?;
    let catalog = popular_server(&address.host);
    let status = read_status(&address).await;
    // Use third-party lookup only for publicly reachable addresses.
    let public = match &status {
        Some(status) => status.public_peer,
        None => {
            let (peers, _) = resolve_server(&address).await;
            !peers.is_empty() && peers.iter().all(|peer| public_ip(peer.ip()))
        }
    };
    let host = address.to_string();
    let keys: Vec<&str> = [asset_key.as_deref(), catalog.and_then(|server| server.asset_key.as_deref())]
        .into_iter().flatten().filter(|key| valid_asset_key(key)).collect();
    let cache_path = cache_path(&app);
    let client = download::client().ok();
    let (small_image, remote) = if let Some(client) = client.as_ref().filter(|_| public) {
        tokio::join!(
            find_icon(client, &icons, cache_path.as_deref(), &host, &client_id, &keys, catalog),
            async {
                if status.as_ref().is_none_or(|status| status.online_players.is_none()) {
                    public_status(client, &host).await
                } else {
                    None
                }
            },
        )
    } else {
        (None, None)
    };

    let icon_source = match small_image.as_deref() {
        Some(image) if !image.starts_with("https://") => "discord-asset",
        Some(image) if catalog.is_some_and(|server| server.icon_urls.iter().any(|url| url == image)) => "catalog-url",
        Some(_) => "api-url",
        None => "none",
    };
    crate::discord_log::write(&app, "server-status", serde_json::json!({
        "host": address.host,
        "catalogName": catalog.map(|server| &server.name),
        "iconSource": icon_source,
        "icon": small_image,
    }));
    let remote_players = remote.as_ref().and_then(|remote| remote.players.as_ref());
    Ok(DiscordServerStatus {
        display_name: catalog.map(|server| server.name.clone()),
        motd: status.as_ref().map(|status| status.motd.clone()).filter(|motd| !motd.is_empty())
            .or_else(|| remote.as_ref().and_then(|remote| remote.motd.as_ref()).map(|motd| plain_motd(&motd.clean))),
        online_players: status.as_ref().and_then(|status| status.online_players)
            .or_else(|| remote_players.map(|players| players.online)),
        max_players: status.as_ref().and_then(|status| status.max_players)
            .or_else(|| remote_players.map(|players| players.max)),
        small_image,
    })
}

fn cache_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok().map(|root| root.join("discord-server-icons.json"))
}

async fn find_icon(
    client: &Client, icons: &ServerIcons, path: Option<&Path>, host: &str,
    client_id: &str, keys: &[&str], catalog: Option<&PopularServer>,
) -> Option<String> {
    let cache_key = format!("{host}/{client_id}/{}", keys.join(","));
    if let Some(cached) = icons.get(path, &cache_key) {
        return cached;
    }
    let image = if let Some(asset) = uploaded_asset(client, client_id, keys).await {
        Some(asset)
    } else {
        external_icon(client, host, catalog).await
    };
    icons.remember(path, cache_key, image.clone());
    image
}

fn valid_asset_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'))
}

async fn uploaded_asset(client: &Client, client_id: &str, keys: &[&str]) -> Option<String> {
    #[derive(Deserialize)]
    struct DiscordAsset { name: String }
    if keys.is_empty() || !(17..=20).contains(&client_id.len()) || !client_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let endpoint = Url::parse(&format!("https://discord.com/api/v10/oauth2/applications/{client_id}/assets")).ok()?;
    let bytes = fetch_bounded(client, endpoint, 128 * 1024).await?;
    let assets: Vec<DiscordAsset> = serde_json::from_slice(&bytes).ok()?;
    keys.iter().find(|key| assets.iter().any(|asset| asset.name == **key)).map(|key| (*key).to_owned())
}

async fn external_icon(client: &Client, host: &str, catalog: Option<&PopularServer>) -> Option<String> {
    let urls = catalog.into_iter().flat_map(|server| &server.icon_urls)
        .filter_map(|url| Url::parse(url).ok())
        .chain(ICON_PROVIDERS.iter().filter_map(|base| endpoint(base, host)));
    let mut tried = HashSet::new();
    for url in urls.filter(|url| tried.insert(url.clone())) {
        if fetch_bounded(client, url.clone(), MAX_ICON_BYTES).await.is_some_and(|bytes| valid_icon(&bytes)) {
            return Some(url.into());
        }
    }
    None
}

async fn public_status(client: &Client, host: &str) -> Option<PublicStatus> {
    let url = endpoint("https://api.mcstatus.io/v2/status/java/", host)?;
    let bytes = fetch_bounded(client, url, 128 * 1024).await?;
    let status: PublicStatus = serde_json::from_slice(&bytes).ok()?;
    status.online.then_some(status)
}

fn endpoint(base: &str, host: &str) -> Option<Url> {
    let mut url = Url::parse(base).ok()?;
    url.path_segments_mut().ok()?.pop_if_empty().push(host);
    Some(url)
}

async fn fetch_bounded(client: &Client, url: Url, limit: usize) -> Option<Vec<u8>> {
    let mut response = client.get(url).timeout(REQUEST_TIMEOUT).send().await.ok()?.error_for_status().ok()?;
    if response.content_length().is_some_and(|length| length > limit as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > limit - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

fn valid_icon(bytes: &[u8]) -> bool {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_limits(png::Limits { bytes: 512 * 1024 });
    let Ok(mut image) = decoder.read_info() else { return false };
    if (image.info().width, image.info().height) != (64, 64) {
        return false;
    }
    let Some(size) = image.output_buffer_size() else { return false };
    if image.next_frame(&mut vec![0; size]).is_err() {
        return false;
    }
    !DEFAULT_ICONS.contains(&format!("{:x}", Sha256::digest(bytes)).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_hosts_and_matches_catalog_aliases_and_subdomains() {
        for (address, expected) in [
            ("MC.HYPIXEL.NET.:25565", "Hypixel"),
            ("proxy.play.hypixel.net", "Hypixel"),
            ("EU.MINEMEN.CLUB:25565", "Minemen Club"),
            ("as.mineman.club", "Minemen Club"),
            ("cobblemon.mc-complex.com", "Complex Gaming"),
            ("constantiam.net", "Constantiam"),
        ] {
            let address = ServerAddress::parse(address).unwrap();
            assert_eq!(popular_server(&address.host).unwrap().name, expected);
        }
        assert!(popular_server("fakehypixel.net").is_none());
        assert!(popular_server("hypixel.net.example.com").is_none());
        assert!((80..=120).contains(&POPULAR_SERVERS.len()));
    }

    #[test]
    fn cache_survives_restart_and_expires_both_hits_and_misses() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("icons.json");
        let image = Some("https://api.mcsrvstat.us/icon/minemen.club".to_owned());
        let icons = ServerIcons::default();
        icons.remember(Some(&file), "minemen".to_owned(), image.clone());
        icons.remember(Some(&file), "missing".to_owned(), None);

        let restart = ServerIcons::default();
        assert_eq!(restart.get(Some(&file), "minemen"), Some(image));
        assert_eq!(restart.get(Some(&file), "missing"), Some(None));
        let mut cache = load_cache(Some(&file));
        for entry in cache.values_mut() {
            entry.expires = seconds_now().saturating_sub(1);
        }
        save_cache(&file, &cache).unwrap();
        let expired = ServerIcons::default();
        assert_eq!(expired.get(Some(&file), "minemen"), None);
        assert_eq!(expired.get(Some(&file), "missing"), None);
    }

    #[test]
    fn accepts_only_decodable_server_icons_at_the_expected_size() {
        fn make_png(size: u32) -> Vec<u8> {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, size, size);
                encoder.set_color(png::ColorType::Rgba);
                encoder.write_header().unwrap()
                    .write_image_data(&vec![255; (size * size * 4) as usize]).unwrap();
            }
            bytes
        }
        let image = make_png(64);
        assert!(valid_icon(&image));
        assert!(!valid_icon(&image[..32]));
        assert!(!valid_icon(&make_png(128)));
        assert!(!valid_icon(b"<html>Bad Gateway</html>"));
    }
}
