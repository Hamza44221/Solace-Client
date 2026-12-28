#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod data_directory;
mod discord_log;
mod file_io;
mod game;
mod tray;
mod wardrobe;

#[cfg(windows)]
use tauri_plugin_frame::WebviewWindowExt;

fn main() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_discord_rpc::init());

    #[cfg(windows)]
    let builder = builder.plugin(
        tauri_plugin_frame::FramePluginBuilder::new()
            .titlebar_height(40)
            .button_width(46)
            .snap_overlay(true)
            .build(),
    );

    builder
        .setup(|app| {
            file_io::initialize(app.handle());
            data_directory::prepare(app.handle())?;
            game::instances::initialize(app.handle()).map_err(std::io::Error::other)?;
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .ok_or_else(|| std::io::Error::other("Missing Solace main window configuration"))?;
            let mut window_builder = tauri::WebviewWindowBuilder::from_config(app, config)?
                .devtools(cfg!(debug_assertions));
            if !cfg!(debug_assertions) {
                window_builder = window_builder.initialization_script(
                    "window.addEventListener('contextmenu', (event) => event.preventDefault());",
                );
            }
            let window = window_builder.build()?;
            #[cfg(windows)]
            if !cfg!(debug_assertions) {
                restrict_webview(&window)?;
            }
            #[cfg(windows)]
            window.create_overlay_titlebar()?;
            Ok(())
        })
        .manage(auth::AuthState::default())
        .manage(game::LaunchState::default())
        .manage(game::versions::CatalogState::default())
        .manage(game::servers::icons::ServerIcons::default())
        .manage(tray::TrayState::default())
        .on_window_event(tray::on_window_event)
        .invoke_handler(tauri::generate_handler![
            auth::start_pkce_login,
            auth::wait_for_pkce_callback,
            auth::exchange_code_for_tokens,
            auth::restore_minecraft_session,
            auth::forget_minecraft_sessions,
            tray::set_tray_on_close,
            game::versions::get_available_versions,
            game::instances::get_instances,
            game::instances::get_last_played_instance,
            game::instances::create_instance,
            game::instances::duplicate_instance,
            game::instances::update_instance,
            game::instances::delete_instance,
            game::instances::open_instance_folder,
            game::instances::get_instance_path,
            game::verify_instance_files,
            game::launch_game,
            game::get_active_launches,
            game::get_active_server,
            discord_log::discord_rpc_trace,
            game::java::get_java_installations,
            game::java::validate_java_path,
            game::logs::open_crash_log,
            game::logs::reveal_crash_log,
            game::servers::ping_server,
            game::servers::icons::discord_server_status,
            game::mods::get_installed_mods,
            game::mods::toggle_mod_status,
            game::mods::delete_mod,
            game::mods::open_mods_folder,
            game::modrinth::search_modrinth,
            game::modrinth::install_modrinth_project,
            wardrobe::get_mojang_profile,
            wardrobe::upload_minecraft_skin,
            wardrobe::get_equipped_cosmetic,
            wardrobe::save_equipped_cosmetic,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the launcher");
}

#[cfg(windows)]
fn restrict_webview(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|platform| {
        let result = unsafe {
            platform
                .controller()
                .CoreWebView2()
                .and_then(|webview| webview.Settings())
                .and_then(|settings| {
                    settings.SetAreDefaultContextMenusEnabled(false)?;
                    settings.SetAreDevToolsEnabled(false)
                })
        };
        if let Err(error) = result {
            eprintln!("[Solace] Could not apply WebView2 settings: {error}");
        }
    })?;
    Ok(())
}
