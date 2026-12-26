use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Duration,
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tokio::{fs::File, io::AsyncReadExt};

use crate::auth::{MinecraftSkin, SkinVariant, PROFILE_URL};

const SKINS_URL: &str = "https://api.minecraftservices.com/minecraft/profile/skins";
const WARDROBE_FILE: &str = "wardrobe.json";
const MAX_SKIN_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize, Serialize)]
pub struct MojangProfile {
    #[serde(default)]
    skins: Vec<MinecraftSkin>,
    #[serde(default)]
    capes: Vec<MojangCape>,
}

#[derive(Serialize)]
pub struct SkinUpload {
    message: &'static str,
    profile: Option<MojangProfile>,
    skin_png: String,
    accepted_variant: SkinVariant,
}

#[derive(Deserialize, Serialize)]
struct MojangCape {
    id: String,
    state: String,
    url: String,
    alias: String,
}

#[derive(Deserialize, Serialize)]
pub struct EquippedCosmetic {
    cosmetic_id: String,
    cosmetic_type: String,
}

#[tauri::command]
pub async fn get_mojang_profile(token: String) -> Result<MojangProfile, String> {
    fetch_profile(&minecraft_client()?, PROFILE_URL, &token).await
}

#[tauri::command]
pub async fn upload_minecraft_skin(
    token: String,
    file_path: String,
    variant: String,
) -> Result<SkinUpload, String> {
    upload_skin(
        &minecraft_client()?,
        SKINS_URL,
        &token,
        Path::new(&file_path),
        &variant,
    )
    .await
}

#[tauri::command]
pub async fn get_equipped_cosmetic(app: AppHandle) -> Result<Option<EquippedCosmetic>, String> {
    let path = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not find the Solace app data folder: {error}"))?
        .join(WARDROBE_FILE);
    let bytes = match tokio::fs::read(path).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read the wardrobe: {error}")),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| format!("Could not read the equipped cosmetic: {error}"))
}

#[tauri::command]
pub async fn save_equipped_cosmetic(
    app: AppHandle,
    cosmetic_id: String,
    cosmetic_type: String,
) -> Result<(), String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not find the Solace app data folder: {error}"))?;
    tauri::async_runtime::spawn_blocking(move || save_cosmetic(&root, &cosmetic_id, &cosmetic_type))
        .await
        .map_err(|error| format!("Wardrobe save was interrupted: {error}"))?
        .map_err(|error| format!("Could not update the wardrobe: {error}"))
}

fn minecraft_client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Could not start the Minecraft Services client.".into())
}

fn account_token(token: &str) -> Result<&str, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Sign in to Minecraft to use your wardrobe.".into());
    }
    Ok(token)
}

fn check_response(status: StatusCode, action: &str) -> Result<(), String> {
    match status {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            Err("Minecraft rejected this session. Sign in again and retry.".into())
        }
        _ => Err(format!(
            "Minecraft Services could not {action} (HTTP {status})."
        )),
    }
}

async fn fetch_profile(
    client: &Client,
    endpoint: &str,
    token: &str,
) -> Result<MojangProfile, String> {
    let response = client
        .get(endpoint)
        .bearer_auth(account_token(token)?)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|_| "Could not reach Minecraft Services. Check your connection and retry.")?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err("This account has no Minecraft: Java Edition profile.".into());
    }
    check_response(response.status(), "load your Minecraft profile")?;
    response
        .json()
        .await
        .map_err(|_| "Could not read the Minecraft profile response.".into())
}

async fn upload_skin(
    client: &Client,
    endpoint: &str,
    token: &str,
    file_path: &Path,
    variant: &str,
) -> Result<SkinUpload, String> {
    let token = account_token(token)?;
    let variant = SkinVariant::parse(variant)
        .ok_or("Choose either the Slim or Classic skin variant.")?;
    let file_bytes = read_skin(file_path, variant.as_str()).await?;
    let skin_png = STANDARD.encode(&file_bytes);
    let form = reqwest::multipart::Form::new()
        .text("variant", variant.as_str())
        .part(
            "file",
            reqwest::multipart::Part::bytes(file_bytes)
                .file_name("skin.png")
                .mime_str("image/png")
                .map_err(|_| "Could not prepare the skin for upload.")?,
        );
    let response = client
        .post(endpoint)
        .bearer_auth(token)
        .multipart(form)
        .send()
        .await
        .map_err(|_| "Could not reach Minecraft Services. Check your connection and retry.")?;
    check_response(response.status(), "upload the skin")?;
    // The uploaded PNG can update the local preview even when the profile or CDN is delayed.
    let profile = response.json::<MojangProfile>().await.ok();
    let accepted_variant = profile
        .as_ref()
        .and_then(|profile| profile.skins.iter().find(|skin| skin.state.eq_ignore_ascii_case("active")))
        .and_then(|skin| skin.variant)
        .unwrap_or(variant);
    Ok(SkinUpload {
        message: "Minecraft skin uploaded.",
        profile,
        skin_png,
        accepted_variant,
    })
}

async fn read_skin(path: &Path, variant: &str) -> Result<Vec<u8>, String> {
    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|_| "Could not access the selected skin file.")?;
    if !metadata.is_file() {
        return Err("Choose a Minecraft skin PNG file.".into());
    }
    if metadata.len() > MAX_SKIN_BYTES {
        return Err("Choose a skin PNG under 1 MiB.".into());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .await
        .map_err(|_| "Could not open the selected skin file.")?
        .take(MAX_SKIN_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "Could not read the selected skin file.")?;
    if bytes.len() as u64 > MAX_SKIN_BYTES {
        return Err("Choose a skin PNG under 1 MiB.".into());
    }
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR") || bytes.len() < 33 {
        return Err("Choose a Minecraft skin PNG file.".into());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width != 64 || !matches!(height, 32 | 64) {
        return Err("A Minecraft skin must be 64 × 64 or 64 × 32 pixels.".into());
    }
    if variant == "slim" && height == 32 {
        return Err("Slim skins require a 64 × 64 PNG. Choose Classic for a 64 × 32 skin.".into());
    }
    Ok(bytes)
}

fn save_cosmetic(root: &Path, id: &str, cosmetic_type: &str) -> io::Result<()> {
    let destination = root.join(WARDROBE_FILE);
    let cosmetic_type = cosmetic_type.trim();
    if cosmetic_type == "none" {
        return match fs::remove_file(destination) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
    }
    let id = id.trim();
    if id.is_empty() || cosmetic_type.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Choose a cosmetic ID and type.",
        ));
    }

    fs::create_dir_all(root)?;
    let mut temporary = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(
        temporary.as_file_mut(),
        &EquippedCosmetic {
            cosmetic_id: id.into(),
            cosmetic_type: cosmetic_type.into(),
        },
    )?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(destination)
        .map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tiny_http::{Header, Method, Response, Server};

    #[tokio::test]
    async fn fetches_official_skins_and_capes_from_the_authenticated_profile() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/minecraft/profile", server.server_addr());
        let fixture = json!({
            "id": "account-id",
            "name": "Player",
            "skins": [{"id":"skin-id", "state":"ACTIVE", "url":"https://textures.minecraft.net/texture/skin", "variant":"SLIM"}],
            "capes": [{"id":"cape-id", "state":"ACTIVE", "url":"https://textures.minecraft.net/texture/cape", "alias":"Migrator"}]
        });
        let body = fixture.to_string();
        let responder = std::thread::spawn(move || {
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.method(), &Method::Get);
            assert_eq!(request.url(), "/minecraft/profile");
            assert!(request.headers().iter().any(|header| {
                header.field.equiv("Authorization") && header.value.as_str() == "Bearer test-token"
            }));
            request
                .respond(
                    Response::from_string(body).with_header(
                        Header::from_bytes("Content-Type", "application/json").unwrap(),
                    ),
                )
                .unwrap();
        });
        let profile = fetch_profile(&Client::new(), &endpoint, "test-token")
            .await
            .unwrap();
        responder.join().unwrap();
        assert_eq!(
            serde_json::to_value(profile).unwrap(),
            json!({
                "skins": [{"id":"skin-id", "state":"ACTIVE", "url":"https://textures.minecraft.net/texture/skin", "variant":"slim"}],
                "capes": fixture["capes"]
            })
        );
    }

    #[tokio::test]
    async fn posts_the_selected_png_as_multipart() {
        let fixture = tempfile::tempdir().unwrap();
        let skin = fixture.path().join("example.png");
        let bytes = include_bytes!("../../public/cosmetics-textures/aura-particle.png");
        fs::write(&skin, bytes).unwrap();
        let server = Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/minecraft/profile/skins", server.server_addr());
        let responder = std::thread::spawn(move || {
            for (variant, response) in [
                (
                    "slim",
                    Response::from_string(
                        json!({
                            "skins": [{"id": "example", "state": "ACTIVE", "url": "https://textures.minecraft.net/texture/example", "variant": "sLiM"}],
                            "capes": []
                        })
                        .to_string(),
                    ),
                ),
                ("classic", Response::from_string("").with_status_code(204)),
            ] {
            let mut request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.method(), &Method::Post);
            assert_eq!(request.url(), "/minecraft/profile/skins");
            let headers = request.headers();
            assert!(headers.iter().any(|header| {
                header.field.equiv("Authorization") && header.value.as_str() == "Bearer test-token"
            }));
            assert!(headers.iter().any(|header| {
                header.field.equiv("Content-Type")
                    && header
                        .value
                        .as_str()
                        .starts_with("multipart/form-data; boundary=")
            }));
            let mut body = Vec::new();
            request.as_reader().read_to_end(&mut body).unwrap();
            let text = String::from_utf8_lossy(&body);
            assert!(text.contains(&format!("name=\"variant\"\r\n\r\n{variant}\r\n")));
            assert!(text.contains("name=\"file\"; filename=\"skin.png\""));
            assert!(text
                .to_ascii_lowercase()
                .contains("content-type: image/png"));
            assert!(body.windows(bytes.len()).any(|window| window == bytes));
            request.respond(response).unwrap();
            }
        });
        let client = Client::new();
        let invalid = upload_skin(&client, &endpoint, "test-token", &skin, "fat").await;
        assert!(matches!(invalid, Err(message) if message.contains("Slim or Classic")));
        let slim = upload_skin(&client, &endpoint, "test-token", &skin, "SLIM")
            .await
            .unwrap();
        assert_eq!(slim.message, "Minecraft skin uploaded.");
        assert_eq!(STANDARD.decode(&slim.skin_png).unwrap().as_slice(), bytes);
        let profile = serde_json::to_value(slim.profile.unwrap()).unwrap();
        assert_eq!(profile["skins"][0]["variant"], "slim");
        assert_eq!(slim.accepted_variant, SkinVariant::Slim);
        let classic = upload_skin(&client, &endpoint, "test-token", &skin, "Classic")
            .await
            .unwrap();
        assert!(classic.profile.is_none());
        assert_eq!(classic.accepted_variant, SkinVariant::Classic);
        responder.join().unwrap();
    }

    #[tokio::test]
    async fn legacy_skin_dimensions_are_accepted_only_for_classic() {
        let fixture = tempfile::tempdir().unwrap();
        let skin = fixture.path().join("legacy.png");
        fs::write(
            &skin,
            include_bytes!("../../public/cosmetics-textures/cape-basic.png"),
        )
        .unwrap();
        assert!(read_skin(&skin, "classic").await.is_ok());
        assert!(read_skin(&skin, "slim")
            .await
            .unwrap_err()
            .contains("64 × 64"));
    }

    #[test]
    fn saves_replaces_and_clears_the_hud_wardrobe_file() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let path = root.join(WARDROBE_FILE);
        save_cosmetic(root, "void-cape", "cape").unwrap();
        save_cosmetic(root, "pearl-wings", "wings").unwrap();
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            actual,
            json!({"cosmetic_id":"pearl-wings", "cosmetic_type":"wings"})
        );
        save_cosmetic(root, "", "none").unwrap();
        assert!(!path.exists());
        save_cosmetic(root, "", "none").unwrap();
    }
}
