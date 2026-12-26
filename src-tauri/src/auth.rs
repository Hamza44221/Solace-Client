mod refresh_store;

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{distributions::Alphanumeric, rngs::OsRng, Rng};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager, State};
use tiny_http::{Header, Method, Response, Server};
use tokio::sync::{oneshot, Mutex};
use url::Url;
use refresh_store::{account_key, RefreshStore};

const CLIENT_ID: &str = "89131bea-16a9-45e7-add1-ddfb02f2cfa8";
const LOOPBACK: &str = "127.0.0.1:8080";
const REDIRECT_URI: &str = "http://localhost:8080/auth/callback";
const AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBOX_USER_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MINECRAFT_TOKEN_URL: &str =
    "https://api.minecraftservices.com/authentication/login_with_xbox";
pub(crate) const PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(120);
const EXCHANGE_WINDOW: Duration = Duration::from_secs(30);
const SCOPE: &str = "XboxLive.signin offline_access";

#[derive(Default)]
pub struct AuthState {
    attempt: Mutex<Option<Attempt>>,
    sessions: Mutex<()>,
}

struct Attempt {
    verifier: String,
    deadline: Instant,
    callback: Option<oneshot::Receiver<Result<String, String>>>,
    code: Option<String>,
}

#[derive(Serialize)]
pub struct LoginStart {
    url: String,
    verifier: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftSession {
    token: String,
    uuid: String,
    username: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    skin_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skin_model: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<u64>,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum SessionRestore {
    Ready { session: MinecraftSession },
    NeedsSignIn,
    Rejected,
}
fn random_string() -> String {
    OsRng
        .sample_iter(Alphanumeric)
        .take(64)
        .map(char::from)
        .collect()
}

fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn authorization_url(verifier: &str, state: &str, select_account: bool) -> Result<Url, String> {
    let mut url = Url::parse(AUTHORIZE_URL).map_err(|_| "Invalid Microsoft authorization URL.")?;
    url.query_pairs_mut()
        .append_pair("client_id", CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("scope", SCOPE)
        .append_pair("code_challenge", &code_challenge(verifier))
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state);
    if select_account {
        url.query_pairs_mut()
            .append_pair("prompt", "select_account");
    }
    Ok(url)
}

#[tauri::command]
pub async fn start_pkce_login(
    auth: State<'_, AuthState>,
    select_account: Option<bool>,
) -> Result<LoginStart, String> {
    let mut active = auth.attempt.lock().await;
    if active
        .as_ref()
        .is_some_and(|attempt| Instant::now() < attempt.deadline)
    {
        return Err("A Microsoft sign-in is already in progress.".into());
    }

    let verifier = random_string();
    let state = random_string();
    let url = authorization_url(&verifier, &state, select_account.unwrap_or(false))?.to_string();
    let browser_url = url.clone();

    // Bind before opening the browser so the redirect can be received immediately.
    let server = tokio::task::spawn_blocking(move || -> Result<Server, String> {
        let server = Server::http(LOOPBACK).map_err(|_| {
            "Could not listen on 127.0.0.1:8080. Check whether another app is using port 8080."
                .to_string()
        })?;
        tauri_plugin_opener::open_url(browser_url, None::<&str>)
            .map_err(|_| "Could not open the default browser.".to_string())?;
        Ok(server)
    })
    .await
    .map_err(|_| "Could not start the sign-in listener.".to_string())??;

    let deadline = Instant::now() + CALLBACK_TIMEOUT;
    let (send, receive) = oneshot::channel();
    tokio::task::spawn_blocking(move || {
        let _ = send.send(receive_callback(&server, &state, deadline));
    });

    *active = Some(Attempt {
        verifier: verifier.clone(),
        deadline,
        callback: Some(receive),
        code: None,
    });
    Ok(LoginStart { url, verifier })
}

fn callback_result(target: &str, expected_state: &str) -> Option<Result<String, &'static str>> {
    if !target.starts_with('/') {
        return None;
    }
    let redirect = Url::parse(REDIRECT_URI).ok()?;
    let url = redirect.join(target).ok()?;
    if url.path() != redirect.path() || url.origin() != redirect.origin() {
        return None;
    }

    let mut returned_state = None;
    let mut code = None;
    let mut has_error = false;
    for (name, value) in url.query_pairs() {
        match name.as_ref() {
            "state" if returned_state.is_none() => returned_state = Some(value),
            "code" if code.is_none() => code = Some(value),
            "state" | "code" => return None,
            "error" => has_error = true,
            _ => {}
        }
    }

    if returned_state.as_deref() != Some(expected_state) {
        return None;
    }
    if has_error {
        return Some(Err("Microsoft sign-in was canceled or denied."));
    }
    code.filter(|code| !code.is_empty())
        .map(|code| Ok(code.into_owned()))
}

fn receive_callback(server: &Server, state: &str, deadline: Instant) -> Result<String, String> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Microsoft sign-in timed out. Check the browser for a redirect or registration error, then try again.".into());
        }
        let request = server
            .recv_timeout(remaining)
            .map_err(|_| "The sign-in listener stopped unexpectedly.".to_string())?;
        let Some(request) = request else { continue };

        let result = if request.method() == &Method::Get {
            callback_result(request.url(), state)
        } else {
            None
        };
        let (status, message) = match &result {
            Some(Ok(_)) => (
                200,
                "Solace received the sign-in response. You can return to Solace.",
            ),
            Some(Err(_)) => (
                400,
                "Microsoft sign-in did not finish. Return to Solace to retry.",
            ),
            None => (
                400,
                "This request does not match the current Solace sign-in.",
            ),
        };
        let response = Response::from_string(message)
            .with_status_code(status)
            .with_header(
                Header::from_bytes("Cache-Control", "no-store").expect("valid static header"),
            );
        let _ = request.respond(response);

        if let Some(result) = result {
            return result.map_err(str::to_owned);
        }
    }
}

#[tauri::command]
pub async fn wait_for_pkce_callback(
    verifier: String,
    auth: State<'_, AuthState>,
) -> Result<String, String> {
    let receiver = auth
        .attempt
        .lock()
        .await
        .as_mut()
        .filter(|attempt| attempt.verifier == verifier)
        .and_then(|attempt| attempt.callback.take())
        .ok_or("There is no matching Microsoft sign-in to wait for.")?;
    let result = receiver
        .await
        .unwrap_or_else(|_| Err("The sign-in listener stopped unexpectedly.".into()));

    let mut active = auth.attempt.lock().await;
    let attempt = active
        .as_mut()
        .filter(|attempt| attempt.verifier == verifier)
        .ok_or("This Microsoft sign-in attempt has expired.")?;
    match result {
        Ok(code) => {
            attempt.code = Some(code.clone());
            attempt.deadline = Instant::now() + EXCHANGE_WINDOW;
            Ok(code)
        }
        Err(error) => {
            *active = None;
            Err(error)
        }
    }
}

#[derive(Deserialize)]
struct AccessToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct OAuthError {
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XboxToken {
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct XstsToken {
    token: String,
    display_claims: DisplayClaims,
}

#[derive(Deserialize)]
struct DisplayClaims {
    xui: Vec<XboxUser>,
}

#[derive(Deserialize)]
struct XboxUser {
    uhs: String,
}

#[derive(Deserialize)]
struct MinecraftProfile {
    id: String,
    name: String,
    #[serde(default)]
    skins: Vec<MinecraftSkin>,
}

impl MinecraftProfile {
    fn into_session(self, token: String) -> MinecraftSession {
        let skin = self.skins.into_iter().find(|skin| skin.state == "ACTIVE");
        let skin_model = skin.as_ref().and_then(MinecraftSkin::model);
        MinecraftSession {
            token,
            uuid: self.id,
            username: self.name,
            skin_url: skin.map(|skin| skin.url),
            skin_model,
            expires_at: None,
        }
    }
}

#[derive(Deserialize, Serialize)]
pub(crate) struct MinecraftSkin {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    pub(crate) state: String,
    url: String,
    #[serde(default, deserialize_with = "deserialize_skin_variant", skip_serializing_if = "Option::is_none")]
    pub(crate) variant: Option<SkinVariant>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SkinVariant {
    Classic,
    Slim,
}

impl SkinVariant {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("classic") {
            Some(Self::Classic)
        } else if value.eq_ignore_ascii_case("slim") {
            Some(Self::Slim)
        } else {
            None
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Slim => "slim",
        }
    }
}

fn deserialize_skin_variant<'de, D>(value: D) -> Result<Option<SkinVariant>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(value)?.as_deref().and_then(SkinVariant::parse))
}

impl MinecraftSkin {
    fn model(&self) -> Option<&'static str> {
        self.variant.map(|variant| match variant {
            SkinVariant::Classic => "default",
            SkinVariant::Slim => "slim",
        })
    }
}

async fn request_json<T: DeserializeOwned>(
    request: RequestBuilder,
    step: &str,
) -> Result<T, String> {
    let response = request
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| format!("Could not reach {step}. Check your connection and try again."))?;
    let status = response.status();
    if step == "Minecraft profile" && status == StatusCode::NOT_FOUND {
        return Err("This Microsoft account has no Minecraft: Java Edition profile.".into());
    }
    if !status.is_success() {
        return Err(format!(
            "{step} rejected the sign-in request (HTTP {status})."
        ));
    }
    response
        .json()
        .await
        .map_err(|_| format!("{step} returned an unexpected response."))
}

fn sign_in_client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Could not initialize the sign-in HTTP client.".into())
}

async fn check_minecraft_profile(client: &Client, endpoint: &str, token: &str) -> Result<Option<MinecraftProfile>, String> {
    let response = client.get(endpoint)
        .bearer_auth(token)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| "Could not check the saved session. Check your connection and try again.")?;
    match response.status() {
        StatusCode::OK => {
            response.json()
                .await
                .map(Some)
                .map_err(|_| "Minecraft profile returned an unexpected response.".into())
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => Ok(None),
        status => Err(format!("Could not check the saved session (HTTP {status}).")),
    }
}

fn session_store(app: &AppHandle) -> Result<RefreshStore, String> {
    let folder = app.path().app_data_dir().map_err(|_| "Could not locate the Microsoft session folder.")?;
    RefreshStore::open(&folder).map_err(|_| "Could not open Microsoft session storage.".into())
}

async fn refresh_microsoft_access(
    client: &Client,
    endpoint: &str,
    refresh_token: &str,
) -> Result<Option<AccessToken>, String> {
    let response = client.post(endpoint)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("scope", SCOPE),
        ])
        .send().await
        .map_err(|_| "Could not reach Microsoft to refresh your sign-in. Check your connection and try again.")?;
    let status = response.status();
    if status.is_success() {
        return response.json().await.map(Some)
            .map_err(|_| "Microsoft returned an unexpected refresh response.".into());
    }
    if matches!(status, StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED)
        && response.json::<OAuthError>().await.is_ok_and(|error| matches!(
            error.error.as_str(),
            "invalid_grant" | "interaction_required" | "consent_required" | "login_required"
        ))
    {
        return Ok(None);
    }
    Err(format!("Could not refresh your Microsoft sign-in (HTTP {status}). Try again."))
}

#[tauri::command]
pub async fn restore_minecraft_session(
    app: AppHandle,
    auth: State<'_, AuthState>,
    uuid: String,
    token: String,
) -> Result<SessionRestore, String> {
    let account = account_key(&uuid)?;
    let _permit = auth.sessions.lock().await;
    let client = sign_in_client()?;
    if !token.is_empty() {
        if let Some(profile) = check_minecraft_profile(&client, PROFILE_URL, &token).await? {
            if account_key(&profile.id)? != account {
                return Ok(SessionRestore::Rejected);
            }
            return Ok(SessionRestore::Ready { session: profile.into_session(token) });
        }
    }

    let store = session_store(&app)?;
    let Some(saved) = store.load(&account).map_err(|_| "Could not read your saved Microsoft sign-in.")? else {
        return Ok(SessionRestore::NeedsSignIn);
    };
    let Some(microsoft) = refresh_microsoft_access(&client, TOKEN_URL, &saved).await? else {
        store.forget(Some(&account)).map_err(|_| "Could not remove the rejected Microsoft credential.")?;
        return Ok(SessionRestore::Rejected);
    };
    // Persist the replacement before contacting Xbox so a downstream failure doesn't lose it.
    if let Some(replacement) = microsoft.refresh_token.as_deref() {
        store.save(&account, replacement).map_err(|_| "Could not save your refreshed Microsoft sign-in.")?;
    }
    let session = minecraft_session(&client, &microsoft.access_token).await?;
    if account_key(&session.uuid)? != account {
        store.forget(Some(&account)).map_err(|_| "Could not remove the mismatched Microsoft credential.")?;
        return Ok(SessionRestore::Rejected);
    }
    Ok(SessionRestore::Ready { session })
}

#[tauri::command]
pub async fn forget_minecraft_sessions(
    app: AppHandle,
    auth: State<'_, AuthState>,
    uuid: Option<String>,
) -> Result<(), String> {
    let _permit = auth.sessions.lock().await;
    *auth.attempt.lock().await = None;
    session_store(&app)?.forget(uuid.as_deref())
        .map_err(|_| "Could not remove your saved Microsoft sign-in.".into())
}

#[tauri::command]
pub async fn exchange_code_for_tokens(
    app: AppHandle,
    code: String,
    verifier: String,
    expected_uuid: Option<String>,
    auth: State<'_, AuthState>,
) -> Result<MinecraftSession, String> {
    let _permit = auth.sessions.lock().await;
    {
        let mut active = auth.attempt.lock().await;
        active
            .as_ref()
            .filter(|attempt| {
                attempt.verifier == verifier
                    && attempt.code.as_deref() == Some(code.as_str())
                    && Instant::now() < attempt.deadline
            })
            .ok_or("The authorization code has expired or does not match this sign-in.")?;
        *active = None;
    }

    let client = sign_in_client()?;

    let microsoft: AccessToken = request_json(
        client.post(TOKEN_URL).form(&[
            ("client_id", CLIENT_ID),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", verifier.as_str()),
        ]),
        "Microsoft token service",
    )
    .await?;

    let session = minecraft_session(&client, &microsoft.access_token).await?;
    let account = account_key(&session.uuid)?;
    if let Some(expected) = expected_uuid {
        if account_key(&expected)? != account {
            return Err(format!("Microsoft signed in as {}. Choose the Microsoft account for this saved player, or use Continue with Microsoft to add another account.", session.username));
        }
    }
    #[cfg(windows)]
    if let Some(refresh_token) = microsoft.refresh_token.as_deref() {
        session_store(&app)?.save(&account, refresh_token)
            .map_err(|_| "Could not save your Microsoft sign-in on this PC.")?;
    }
    Ok(session)
}

async fn minecraft_session(client: &Client, microsoft_access_token: &str) -> Result<MinecraftSession, String> {
    let xbox: XboxToken = request_json(
        client.post(XBOX_USER_URL).json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={microsoft_access_token}"),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        })),
        "Xbox Live",
    )
    .await?;

    let xsts: XstsToken = request_json(
        client.post(XSTS_URL).json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbox.token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        })),
        "Xbox XSTS",
    )
    .await?;
    let user_hash = xsts
        .display_claims
        .xui
        .first()
        .map(|user| user.uhs.as_str())
        .filter(|hash| !hash.is_empty())
        .ok_or("Xbox XSTS did not return a user hash.")?;

    let minecraft: AccessToken = request_json(
        client.post(MINECRAFT_TOKEN_URL).json(&json!({
            "identityToken": format!("XBL3.0 x={user_hash};{}", xsts.token),
        })),
        "Minecraft Services",
    )
    .await?;
    let profile: MinecraftProfile = request_json(
        client.get(PROFILE_URL).bearer_auth(&minecraft.access_token),
        "Minecraft profile",
    )
    .await?;

    let mut session = profile.into_session(minecraft.access_token);
    session.expires_at = minecraft.expires_in.and_then(|seconds| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
        now.checked_add(seconds.checked_mul(1000)?)
    });
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn refresh_grant_accepts_rotation_and_distinguishes_provider_rejection_from_outages() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/token", server.server_addr());
        let fixture = std::thread::spawn(move || {
            let responses = [
                (200, r#"{"access_token":"test-access","refresh_token":"test-rotated"}"#),
                (400, r#"{"error":"invalid_grant"}"#),
                (429, r#"{"error":"invalid_grant"}"#),
                (503, r#"{"error":"temporarily_unavailable"}"#),
            ];
            for (status, body) in responses {
                let mut request = server.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
                assert_eq!(request.method(), &Method::Post);
                assert_eq!(request.url(), "/token");
                let mut form = Vec::new();
                request.as_reader().read_to_end(&mut form).unwrap();
                let form: std::collections::HashMap<_, _> = url::form_urlencoded::parse(&form).collect();
                assert_eq!(form["client_id"], CLIENT_ID);
                assert_eq!(form["grant_type"], "refresh_token");
                assert_eq!(form["refresh_token"], "test-original");
                assert_eq!(form["scope"], SCOPE);
                assert!(!form.contains_key("client_secret"));
                request.respond(Response::from_string(body).with_status_code(status)).unwrap();
            }
        });
        let client = Client::builder().timeout(Duration::from_secs(5)).build().unwrap();
        let rotated = refresh_microsoft_access(&client, &endpoint, "test-original").await.unwrap().unwrap();
        assert_eq!(rotated.access_token, "test-access");
        assert_eq!(rotated.refresh_token.as_deref(), Some("test-rotated"));
        assert!(refresh_microsoft_access(&client, &endpoint, "test-original").await.unwrap().is_none());
        assert!(refresh_microsoft_access(&client, &endpoint, "test-original").await.is_err());
        assert!(refresh_microsoft_access(&client, &endpoint, "test-original").await.is_err());
        fixture.join().unwrap();
    }

    #[test]
    fn session_exposes_only_the_active_skin_and_allows_profiles_without_skins() {
        let profile: MinecraftProfile = serde_json::from_value(json!({
            "id": "example", "name": "AstraTester", "skins": [
                { "state": "INACTIVE", "url": "https://textures.minecraft.net/texture/old", "variant": "CLASSIC" },
                { "state": "ACTIVE", "url": "https://textures.minecraft.net/texture/current", "variant": "SLIM" }
            ]
        })).unwrap();
        let session = serde_json::to_value(profile.into_session("token".into())).unwrap();
        assert_eq!(
            session["skinUrl"],
            "https://textures.minecraft.net/texture/current"
        );
        assert_eq!(session["skinModel"], "slim");

        let old: MinecraftProfile =
            serde_json::from_value(json!({ "id": "old", "name": "OlderProfile" })).unwrap();
        let session = serde_json::to_value(old.into_session("token".into())).unwrap();
        assert!(session.get("skinUrl").is_none());
        assert!(session.get("skinModel").is_none());
    }

    #[test]
    fn calculates_the_rfc_7636_challenge() {
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
        );
    }

    #[test]
    fn authorization_uses_the_registered_client_redirect_and_pkce() {
        let url = authorization_url("test-verifier", "test-state", true)
            .expect("build authorization URL");
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();

        assert_eq!(params["client_id"], "89131bea-16a9-45e7-add1-ddfb02f2cfa8");
        assert_eq!(
            params["redirect_uri"],
            "http://localhost:8080/auth/callback"
        );
        assert_eq!(params["code_challenge_method"], "S256");
        assert_eq!(params["prompt"], "select_account");
        assert_eq!(params["code_challenge"], code_challenge("test-verifier"));
        assert_eq!(params["state"], "test-state");
    }

    #[test]
    fn callback_requires_the_expected_path_and_unique_state() {
        assert_eq!(
            callback_result("/auth/callback?state=demo&code=abc%2B1", "demo"),
            Some(Ok("abc+1".into()))
        );
        assert_eq!(
            callback_result("/auth/callback?state=wrong&code=abc", "demo"),
            None
        );
        assert_eq!(
            callback_result("/auth/callback?state=demo&state=wrong&code=abc", "demo"),
            None
        );
        assert_eq!(
            callback_result("/auth/callback?state=demo&code=abc&code=def", "demo"),
            None
        );
        assert_eq!(
            callback_result("/callback?state=demo&code=abc", "demo"),
            None
        );
        assert!(matches!(
            callback_result("/auth/callback?state=demo&error=access_denied", "demo"),
            Some(Err(_))
        ));
    }

    #[tokio::test]
    async fn listener_ignores_unmatched_requests_and_returns_the_matching_code() {
        let server = Server::http("127.0.0.1:0").expect("bind test listener");
        let address = server.server_addr().to_ip().expect("loopback address");
        let callback = tokio::task::spawn_blocking(move || {
            receive_callback(&server, "expected", Instant::now() + Duration::from_secs(5))
        });
        let client = Client::new();

        let invalid = client
            .get(format!(
                "http://{address}/auth/callback?state=wrong&code=unused"
            ))
            .send()
            .await
            .expect("mismatched callback response");
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
        assert!(!callback.is_finished());

        let accepted = client
            .get(format!(
                "http://{address}/auth/callback?state=expected&code=test-code"
            ))
            .send()
            .await
            .expect("matched callback response");
        assert_eq!(accepted.status(), StatusCode::OK);
        assert_eq!(accepted.headers()["cache-control"], "no-store");
        assert_eq!(
            callback.await.expect("callback task").expect("test code"),
            "test-code"
        );
    }
}
