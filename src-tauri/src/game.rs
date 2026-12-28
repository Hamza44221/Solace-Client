pub(crate) mod instances;
mod download;
mod hud_settings;
pub(crate) mod java;
mod loaders;
pub(crate) mod logs;
pub(crate) mod modrinth;
pub(crate) mod mods;
mod managed_mods;
mod natives;
mod performance_mods;
mod renderer;
mod tuning;
pub(crate) mod servers;
mod server_connection;
mod sessions;
pub(crate) mod versions;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use mc_launcher_core::prelude::{
    Account, InstallRequest, JavaInstallPolicy, LaunchOptions, Launcher, LoaderSpec, ProgressEvent,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use self::performance_mods::ensure_performance_mods;
pub use self::sessions::LaunchState;
use self::versions::{CatalogState, Loader};
use crate::file_io as files;

const DEFAULT_VERSION: &str = "1.21.1";
const GAME_LOG: &str = "launcher-game.log";
const STARTUP_GRACE: Duration = Duration::from_secs(5);

struct JvmConfiguration {
    executable: PathBuf,
    extra_args: Vec<String>,
    ram_gb: u32,
    automatic: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePreferences {
    resolution: Option<(u32, u32)>,
    v_sync: Option<bool>,
    #[serde(default)]
    low_end_preset: bool,
    #[serde(default)]
    fast_renderer: bool,
    show_fps_on_startup: Option<bool>,
    default_server_ip: Option<String>,
    #[serde(flatten)]
    hud: hud_settings::HudPreferences,
}

impl GamePreferences {
    fn custom_resolution(&self, fullscreen: bool) -> Option<(u32, u32)> {
        self.resolution.filter(|&(width, height)| {
            !fullscreen && (640..=7680).contains(&width) && (480..=4320).contains(&height)
        })
    }

    fn apply(&self, game_dir: &Path, version: &str, mods_dir: Option<&Path>) -> std::io::Result<()> {
        tuning::apply(game_dir, version, self.v_sync, self.low_end_preset, mods_dir)
    }
}

fn server_launch_args(version: &str, address: &str) -> Result<Vec<String>, String> {
    if address.trim().is_empty() {
        return Ok(Vec::new());
    }
    let target = servers::ServerAddress::parse(address)?;

    // Quick Play replaced --server/--port starting with Minecraft 1.20.
    let supports_quick_play = version.strip_prefix("1.").map_or(true, |rest| {
        rest.split('.')
            .next()
            .and_then(|minor| minor.parse::<u32>().ok())
            .is_some_and(|minor| minor >= 20)
    });
    if supports_quick_play {
        return Ok(vec!["--quickPlayMultiplayer".into(), target.to_string()]);
    }

    let mut args = vec!["--server".into(), target.host];
    if let Some(port) = target.port {
        args.extend(["--port".into(), port.to_string()]);
    }
    Ok(args)
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum LaunchPhase {
    Launching,
    Running,
    Idle,
    Error,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchProgress<'a> {
    instance_id: &'a str,
    phase: LaunchPhase,
    message: &'a str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchOutput<'a> {
    instance_id: &'a str,
    text: &'a str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FinishedLaunch<'a> {
    phase: LaunchPhase,
    message: &'a str,
    instance_id: &'a str,
    playtime_seconds: Option<u64>,
    crash_started_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<String>,
}

#[derive(Serialize)]
pub struct LaunchFailure {
    message: String,
    code: Option<&'static str>,
}

impl From<String> for LaunchFailure {
    fn from(message: String) -> Self {
        Self { message, code: None }
    }
}

impl From<&str> for LaunchFailure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

fn report(app: &AppHandle, instance_id: &str, phase: LaunchPhase, message: &str) {
    eprintln!("[Solace] {instance_id}: {message}");
    let _ = app.emit("launch-progress", LaunchProgress { instance_id, phase, message });
}

fn output(app: &AppHandle, instance_id: &str, event: &str, text: &str) {
    let _ = app.emit(event, LaunchOutput { instance_id, text });
}

#[tauri::command]
pub fn get_active_launches(state: State<'_, LaunchState>) -> Vec<sessions::ActiveLaunch> {
    state.active_launches()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveServer {
    address: String,
    display_name: Option<&'static str>,
}

#[tauri::command]
pub fn get_active_server(state: State<'_, LaunchState>) -> Option<ActiveServer> {
    state.active_server().map(|address| ActiveServer {
        display_name: servers::icons::catalog_name(&address),
        address,
    })
}

async fn prepare_fabric_mods(
    app: &AppHandle,
    directory: &Path,
    version: &str,
    fast_renderer: bool,
    status: impl Fn(&str),
) -> Result<Option<String>, String> {
    managed_mods::migrate(directory)
        .map_err(|error| format!("Could not migrate legacy mod filenames: {error}"))?;
    let renderer = renderer::prepare(directory, version, fast_renderer).await?;
    if let Some(message) = renderer.notice.as_deref() {
        status(message);
    }
    if renderer.vulkan {
        let warning = "VulkanMod is active. Solace HUD requires OpenGL and is disabled while VulkanMod is loaded.";
        status(warning);
        return Ok(Some(match renderer.notice {
            Some(notice) => format!("{notice} {warning}"),
            None => warning.into(),
        }));
    }
    if performance_mods::manages_performance_mods(Loader::Fabric, version) {
        status("Downloading performance mods…");
        ensure_performance_mods(directory, version).await?;
    } else if mods::has_bundled_hud(app, Loader::Fabric, version) {
        if let Err(error) = performance_mods::ensure_fabric_api(directory, version).await {
            if error.contains("(Windows error 32)") { return Err(error); }
            let warning = format!("Could not prepare Fabric API: {error}");
            status(&warning);
            return Ok(Some(match renderer.notice {
                Some(notice) => format!("{notice} {warning}"),
                None => warning,
            }));
        }
    }
    Ok(renderer.notice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_preferences_update_only_configured_options() {
        let game = tempfile::tempdir().unwrap();
        let path = game.path().join("options.txt");
        fs::write(
            &path,
            "version:3955\nrenderDistance:8\nrenderDistance:9\nmaxFps:60\nlang:en_us\n",
        )
        .unwrap();

        let preferences = GamePreferences {
            resolution: Some((1600, 900)),
            v_sync: Some(true),
            ..Default::default()
        };
        preferences.apply(game.path(), "1.21.1", None).unwrap();
        let expected = "version:3955\nrenderDistance:8\nrenderDistance:9\nmaxFps:60\nlang:en_us\nenableVsync:true\n";
        assert_eq!(fs::read_to_string(path).unwrap(), expected);
        assert_eq!(preferences.custom_resolution(false), Some((1600, 900)));
        assert_eq!(preferences.custom_resolution(true), None);
    }

    #[test]
    fn server_addresses_use_version_specific_arguments() {
        assert_eq!(
            server_launch_args("1.21.1", " play.example.com ").unwrap(),
            ["--quickPlayMultiplayer", "play.example.com"]
        );
        assert_eq!(
            server_launch_args("1.8.9", "127.0.0.1:25566").unwrap(),
            ["--server", "127.0.0.1", "--port", "25566"]
        );
        assert_eq!(
            server_launch_args("1.20", "[::1]:25565").unwrap(),
            ["--quickPlayMultiplayer", "[::1]:25565"]
        );
        assert!(server_launch_args("1.21.1", " ").unwrap().is_empty());
        for address in [
            "https://example.com",
            "example.com:0",
            "example.com:65536",
            "example.com --demo",
        ] {
            assert!(server_launch_args("1.21.1", address).is_err());
        }
    }
}

#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, LaunchState>,
    catalog: State<'_, CatalogState>,
    token: String,
    uuid: String,
    username: String,
    instance_id: String,
    ram_gb: u32,
    close_on_launch: bool,
    minimize_on_launch: Option<bool>,
    java_path: Option<String>,
    java_mode: Option<java::JavaMode>,
    use_global_java: Option<bool>,
    jvm_args: Option<String>,
    fullscreen_on_launch: Option<bool>,
    show_game_log_on_launch: Option<bool>,
    game_preferences: Option<GamePreferences>,
) -> Result<(), LaunchFailure> {
    if !(2..=16).contains(&ram_gb) {
        return Err("Choose a RAM allocation between 2 and 16 GB in Settings.".into());
    }
    if token.trim().is_empty() || uuid.trim().is_empty() || username.trim().is_empty() {
        return Err("Sign in to Solace before launching Minecraft.".into());
    }
    let extra_args = shlex::split(jvm_args.as_deref().unwrap_or("-XX:+UseG1GC"))
        .ok_or_else(|| "Check the quotes in Settings → Java → Custom JVM Arguments.".to_owned())?;
    let permit = state.claim(&instance_id)?;
    permit.set_phase(LaunchPhase::Launching);
    let root = instances::app_directory(&app)?;
    let instance = instances::lookup(&root, &instance_id)?;
    let game_dir = instances::game_directory(&root, &instance)?;
    let loader = instance.loader;
    let version = &instance.version;
    let game_preferences = game_preferences.unwrap_or_default();
    let quick_join = game_preferences.default_server_ip.as_deref()
        .filter(|address| !address.trim().is_empty())
        .map(servers::ServerAddress::parse).transpose()?;
    let minecraft_dir = root.join("minecraft");
    report(&app, &instance_id, LaunchPhase::Launching, "Preparing Minecraft files…");
    let preparation = state.preparation.lock().await;
    let (java_version, loader_spec, version_metadata) = catalog.launch_options(version, loader, &minecraft_dir).await?;
    let game_log = game_dir.join(GAME_LOG);
    report(
        &app,
        &instance_id,
        LaunchPhase::Launching,
        &format!("Looking for Java {java_version}…"),
    );
    let show_logs = show_game_log_on_launch.unwrap_or(false);
    let status = |message: &str| {
        report(&app, &instance_id, LaunchPhase::Launching, message);
    };
    let java_mode = java_mode.unwrap_or_default();
    let instance_java = if use_global_java.unwrap_or(false) {
        None
    } else {
        instance.java_path.as_deref().filter(|value| !value.trim().is_empty())
    };
    let automatic = instance_java.is_none() && matches!(java_mode, java::JavaMode::Automatic);
    let java = java::resolve(
        &root, java_version, java_mode, java_path.as_deref(), instance_java, status,
    ).await.map_err(|message| LaunchFailure {
        message,
        code: Some(if automatic { "AUTO_JAVA_FAILED" } else { "JAVA_PATH_FAILED" }),
    })?;
    status(&format!("Using Java {java_version} at {}", java.display()));
    let mods_dir = if loader == Loader::Vanilla {
        None
    } else {
        let directory = mods::instance_mods_directory(&game_dir)?;
        if loader == Loader::Fabric {
            if let Some(notice) = prepare_fabric_mods(&app, &directory, version, game_preferences.fast_renderer, status).await? {
                output(&app, &instance_id, "launch-warning", &notice);
            }
        } else {
            managed_mods::migrate(&directory)
                .map_err(|error| format!("Could not migrate legacy mod filenames: {error}"))?;
        }
        Some(directory)
    };
    if loader != Loader::Fabric && game_preferences.fast_renderer {
        let warning = "Fast Renderer is available for compatible Fabric instances. Using this instance’s regular renderer.";
        status(warning);
        output(&app, &instance_id, "launch-warning", warning);
    }

    let log_token = token.clone();
    let account = Account::Microsoft {
        access_token: token,
        uuid,
        username,
    };
    let jvm = JvmConfiguration {
        executable: java,
        extra_args,
        ram_gb,
        automatic,
    };

    let install_app = app.clone();
    let instance_name = instance.name.clone();
    let running_message = format!("{instance_name} is running.");
    let launch_root = root.clone();
    let instance_directory = game_dir.clone();
    let launching_id = instance_id.clone();
    let (mut child, started, clock) = tauri::async_runtime::spawn_blocking(move || {
        if let Some(directory) = mods_dir.as_deref() {
            match mods::ensure_solace_hud(&install_app, &instance, directory) {
                Ok(Some(warning)) => report(&install_app, &launching_id, LaunchPhase::Launching, &warning),
                Ok(None) => {},
                Err(error) => {
                    let message = format!("Could not update Solace HUD for {launching_id}: {error}");
                    if error.kind() != std::io::ErrorKind::NotFound {
                        return Err(message);
                    }
                    report(&install_app, &launching_id, LaunchPhase::Launching, &format!("{message}. Launching without updating the HUD."));
                }
            }
        }
        if loader == Loader::Fabric {
            if let Err(error) = game_preferences.hud.sync(&game_dir) {
                let warning = format!("Could not sync Solace HUD settings: {error}");
                if files::lock_retry_exhausted(&error) { return Err(warning); }
                eprintln!("[Solace] {warning}");
                if show_logs {
                    output(&install_app, &launching_id, "launch-log", &format!("{warning}\n"));
                }
            }
        }
        let (child, started) = prepare_and_spawn(
            &install_app,
            &launching_id,
            &minecraft_dir,
            &game_dir,
            mods_dir.as_deref(),
            &instance.version,
            loader,
            loader_spec,
            version_metadata,
            jvm,
            account,
            fullscreen_on_launch.unwrap_or(false),
            game_preferences,
            show_logs,
        )?;
        let clock = Instant::now();
        if let Err(error) = instances::save_last_played(&launch_root, &launching_id) {
            eprintln!("[Solace] Could not save the last played instance {launching_id}: {error}");
        }
        Ok::<_, String>((child, started, clock))
    })
    .await
    .map_err(|error| format!("The Minecraft launch task stopped unexpectedly: {error}"))??;
    drop(preparation);

    tauri::async_runtime::spawn_blocking(move || {
        let mut running = false;
        let mut exit_after_game = false;
        let mut tail = show_logs.then(|| logs::LogTail::new(&game_log).ok()).flatten();
        let mut latest = None;
        let mut stdout = logs::LogTail::new(&game_log).ok();
        let mut connection = server_connection::ConnectionWatch::new(child.id());
        let mut active_server = None;
        let mut next_server_poll = Instant::now();
        if let Some(address) = quick_join {
            connection.connect(address, "quick-join");
            next_server_poll += Duration::from_secs(1);
            update_active_server(&app, &permit, &mut connection, &mut active_server);
        }
        let exit = loop {
            match child.try_wait() {
                Ok(None) => {
                    if let Some(tail) = &mut tail {
                        if let Ok(text) = tail.read(false) {
                            if !text.is_empty() {
                                output(&app, &instance_id, "launch-log", &text.replace(&log_token, "[redacted]"));
                            }
                        }
                    }
                    if Instant::now() >= next_server_poll {
                        next_server_poll = Instant::now() + Duration::from_secs(1);
                        if latest.is_none() {
                            latest = logs::current_game_log(&instance_directory, started);
                        }
                        if let Some(text) = latest.as_mut().and_then(|tail| tail.read_pending().ok()) {
                            connection.read_log(&text, "latest.log");
                        } else if let Some(text) = stdout.as_mut().and_then(|tail| tail.read_pending().ok()) {
                            connection.read_log(&text, GAME_LOG);
                        }
                        update_active_server(&app, &permit, &mut connection, &mut active_server);
                    }
                    if !running && clock.elapsed() >= STARTUP_GRACE {
                        running = true;
                        permit.set_phase(LaunchPhase::Running);
                        report(&app, &instance_id, LaunchPhase::Running, &running_message);
                        if let Some(window) = app.get_webview_window("main") {
                            let result = if close_on_launch {
                                let hidden = window.hide();
                                exit_after_game = hidden.is_ok() && !app.state::<crate::tray::TrayState>().enabled();
                                hidden
                            } else if minimize_on_launch.unwrap_or(false) {
                                window.minimize()
                            } else {
                                Ok(())
                            };
                            if let Err(error) = result {
                                report(&app, &instance_id, LaunchPhase::Running,
                                    &format!("Minecraft is running. Solace could not hide or minimize its window: {error}"));
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Ok(Some(status)) => break Ok(status),
                Err(error) => break Err(error),
            }
        };
        if active_server.take().is_some() {
            permit.set_server(None);
            crate::discord_log::write(&app, "server-cleared", serde_json::json!({"reason": "process-exit"}));
            let _ = app.emit("game-server-changed", ());
        }
        if show_logs {
            if let Some(text) = tail.as_mut().and_then(|tail| tail.read(true).ok()).filter(|text| !text.is_empty()) {
                output(&app, &instance_id, "launch-log", &text.replace(&log_token, "[redacted]"));
            }
        }
        let playtime = match instances::add_playtime(&root, &instance_id, clock.elapsed().as_secs()) {
            Ok(total) => Some(total),
            Err(error) => {
                eprintln!("[Solace] Could not save playtime for {instance_id}: {error}");
                None
            }
        };
        let report_exists = logs::latest_crash_report(&instance_directory, started).is_some();
        let (phase, message, crashed) = match exit {
            Ok(status) if status.success() && !report_exists => (LaunchPhase::Idle, format!("{instance_name} closed."), false),
            Ok(status) if status.success() => (LaunchPhase::Error, "Minecraft closed after writing a crash report.".into(), true),
            Ok(status) => (LaunchPhase::Error, format!("Minecraft exited with {status}."), true),
            Err(error) => (LaunchPhase::Error, format!("Could not monitor Minecraft: {error}"), report_exists),
        };
        let failed = matches!(phase, LaunchPhase::Error);
        let log = if failed {
            // The window may already be hidden or minimized for a previously healthy process.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            logs::failure_details(&instance_directory, started).map(|text| text.replace(&log_token, "[redacted]"))
        } else {
            None
        };
        eprintln!("[Solace] {message}");
        drop(permit);
        let _ = app.emit("launch-progress", FinishedLaunch {
            phase,
            message: &message,
            instance_id: &instance_id,
            playtime_seconds: playtime,
            crash_started_at: crashed.then(|| logs::epoch_millis(started)),
            log,
        });
        if exit_after_game && !failed && app.state::<LaunchState>().active_launches().is_empty()
            && app.get_webview_window("main").is_some_and(|window| window.is_visible().is_ok_and(|visible| !visible)) {
            app.exit(0);
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn verify_instance_files(
    app: AppHandle,
    state: State<'_, LaunchState>,
    catalog: State<'_, CatalogState>,
    instance_id: String,
    java_mode: Option<java::JavaMode>,
    java_path: Option<String>,
    fast_renderer: Option<bool>,
) -> Result<String, String> {
    let _permit = state.claim(&instance_id)?;
    let _preparation = state.preparation.lock().await;
    let root = instances::app_directory(&app)?;
    let instance = instances::lookup(&root, &instance_id)?;
    let game_dir = instances::game_directory(&root, &instance)?;
    let minecraft_dir = instances::content_directory(&root, "minecraft")?;
    let (major, loader, metadata) = catalog.launch_options(&instance.version, instance.loader, &minecraft_dir).await?;
    let java = if matches!(instance.loader, Loader::NeoForge | Loader::Forge) {
        java::resolve(&root, major, java_mode.unwrap_or_default(), java_path.as_deref(), instance.java_path.as_deref(),
            |status| eprintln!("[Solace] {status}")).await?
    } else {
        // The vanilla and Fabric installer paths do not invoke Java.
        PathBuf::from("java")
    };
    let mut warnings = Vec::new();
    if instance.loader == Loader::Fabric {
        let mods_dir = mods::instance_mods_directory(&game_dir)?;
        warnings.extend(prepare_fabric_mods(&app, &mods_dir, &instance.version, fast_renderer.unwrap_or(false),
            |message| eprintln!("[Solace] {message}")).await?);
        warnings.extend(mods::ensure_solace_hud(&app, &instance, &mods_dir)
            .map_err(|error| format!("Could not verify the bundled Solace HUD: {error}"))?);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let launcher = Launcher::new(&minecraft_dir);
        let installed = loaders::install(&launcher, InstallRequest {
            minecraft_version: instance.version,
            loader,
            java: JavaInstallPolicy::Never,
        }, metadata, &java, &mut |_: ProgressEvent| {})
            .map_err(|error| format!("Could not verify Minecraft files: {error}"))?;
        let profile = loaders::load_version(&launcher, &installed).map_err(|error| error.to_string())?;
        natives::prepare(&profile, &minecraft_dir, &game_dir)
            .map_err(|error| format!("Could not verify Minecraft natives: {error}"))?;
        let mut message = format!("Verified files for {}.", instance.name);
        for warning in warnings {
            message.push(' ');
            message.push_str(&warning);
        }
        Ok(message)
    }).await.map_err(|error| format!("Instance verification was interrupted: {error}"))?
}

fn update_active_server(
    app: &AppHandle,
    permit: &sessions::InstancePermit,
    connection: &mut server_connection::ConnectionWatch,
    active: &mut Option<String>,
) {
    let server = connection.active_address();
    if &server == active { return }
    if let Some(address) = &server {
        let host = servers::ServerAddress::parse(address).ok().map(|parsed| parsed.host);
        crate::discord_log::write(app, "server-detected", serde_json::json!({
            "host": host, "catalogName": servers::icons::catalog_name(address), "source": connection.reason(),
        }));
    } else {
        crate::discord_log::write(app, "server-cleared", serde_json::json!({"reason": connection.reason()}));
    }
    permit.set_server(server.clone());
    *active = server;
    let _ = app.emit("game-server-changed", ());
}

fn prepare_and_spawn(
    app: &AppHandle,
    instance_id: &str,
    minecraft_dir: &Path,
    game_dir: &Path,
    mods_dir: Option<&Path>,
    minecraft_version: &str,
    loader: Loader,
    loader_spec: Option<LoaderSpec>,
    version_metadata: Option<mc_launcher_core::core::version::VersionJson>,
    jvm: JvmConfiguration,
    account: Account,
    fullscreen: bool,
    game_preferences: GamePreferences,
    show_logs: bool,
) -> Result<(Child, SystemTime), String> {
    let server_args = server_launch_args(
        minecraft_version,
        game_preferences
            .default_server_ip
            .as_deref()
            .unwrap_or_default(),
    )?;
    let JvmConfiguration {
        executable: java,
        extra_args,
        ram_gb,
        automatic,
    } = jvm;
    let launcher = Launcher::new(minecraft_dir);
    let assets = minecraft_dir.join("assets");
    let fabric_libraries = minecraft_dir.join("libraries").join("net").join("fabricmc");
    let mut last_message = "";
    let mut next_log = Instant::now();
    report(
        app,
        instance_id,
        LaunchPhase::Launching,
        &format!(
            "Resolving Minecraft {minecraft_version} ({})…",
            loader.label()
        ),
    );
    let installed = loaders::install(
        &launcher,
        InstallRequest {
            minecraft_version: minecraft_version.into(),
            loader: loader_spec,
            java: JavaInstallPolicy::Never,
        },
        version_metadata,
        &java,
        &mut |event| match event {
            ProgressEvent::TaskStarted { path, label } => {
                let message = if path.starts_with(&assets) {
                    "Downloading assets…"
                } else if path.starts_with(&fabric_libraries) {
                    "Installing Fabric…"
                } else {
                    "Downloading Minecraft and libraries…"
                };
                if message != last_message {
                    report(app, instance_id, LaunchPhase::Launching, message);
                    last_message = message;
                }
                let now = Instant::now();
                if now >= next_log {
                    eprintln!("[Solace] Downloading {label}");
                    if show_logs {
                        output(app, instance_id, "launch-log", &format!("Downloading {label}\n"));
                    }
                    next_log = now + Duration::from_secs(1);
                }
            }
            _ => {}
        },
    );
    let installed = installed.map_err(|error| {
        format!(
            "Could not install Minecraft {minecraft_version} ({}): {error}",
            loader.label()
        )
    })?;

    report(
        app,
        instance_id,
        LaunchPhase::Launching,
        &format!("Starting Minecraft {minecraft_version}…"),
    );
    let version = loaders::load_version(&launcher, &installed)
        .map_err(|error| format!("Could not load the Minecraft profile: {error}"))?;
    let natives_directory = natives::prepare(&version, minecraft_dir, game_dir)
        .map_err(|error| format!("Could not prepare Minecraft natives: {error}"))?;
    let launch = launcher
        .build_launch_command_from_version(
            &version,
            LaunchOptions {
                account,
                java_executable: Some(java),
                game_directory: Some(game_dir.to_path_buf()),
                natives_directory: Some(natives_directory),
                custom_resolution: game_preferences.custom_resolution(fullscreen),
                launcher_name: "Solace".into(),
                launcher_version: app.package_info().version.to_string(),
                ..Default::default()
            },
        )
        .map_err(|error| format!("Could not prepare the Minecraft launch: {error}"))?;

    game_preferences.apply(game_dir, minecraft_version, mods_dir)
        .map_err(|error| format!("Could not save Minecraft game preferences: {error}"))?;

    let log = files::create(game_dir.join(GAME_LOG))
        .map_err(|error| format!("Could not open {GAME_LOG}: {error}"))?;
    let errors = log
        .try_clone()
        .map_err(|error| format!("Could not open the Minecraft error log: {error}"))?;
    let mut command = Command::new(&launch.executable);
    if let (Loader::Fabric, Some(mods_dir)) = (loader, mods_dir) {
        let mut mods_property = std::ffi::OsString::from("-Dfabric.modsFolder=");
        mods_property.push(mods_dir);
        command.arg(mods_property);
    }
    let initial_heap = format!("-Xms{ram_gb}G");
    let maximum_heap = format!("-Xmx{ram_gb}G");
    let extra_args = if automatic {
        tuning::auto_jvm_args(&launch.executable, extra_args)
    } else {
        extra_args
    };
    eprintln!("[Solace] Java heap: {initial_heap} {maximum_heap}");
    command
        .args(extra_args)
        .arg(format!(
            "-Dsolace.showFpsOnStartup={}",
            game_preferences.show_fps_on_startup.unwrap_or(true)
        ))
        .args([initial_heap, maximum_heap])
        .args(&launch.args)
        .args(fullscreen.then_some("--fullscreen"))
        .args(server_args)
        .current_dir(&launch.working_dir)
        .envs(launch.env)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(errors);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let started = SystemTime::now();
    command
        .spawn()
        .map(|child| (child, started))
        .map_err(|error| format!("Could not start Minecraft: {error}"))
}
