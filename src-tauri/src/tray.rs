use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, Window, WindowEvent,
};

const TRAY_ID: &str = "solace-tray";

#[derive(Default)]
pub struct TrayState(AtomicBool);

impl TrayState {
    pub(crate) fn enabled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[tauri::command]
pub fn set_tray_on_close(
    app: AppHandle,
    state: State<'_, TrayState>,
    enabled: bool,
) -> Result<(), String> {
    if state.0.load(Ordering::Relaxed) == enabled {
        return Ok(());
    }
    if enabled {
        create_tray(&app).map_err(|error| error.to_string())?;
    } else {
        app.remove_tray_by_id(TRAY_ID);
    }
    state.0.store(enabled, Ordering::Relaxed);
    Ok(())
}

fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open-solace", "Open Solace", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit-solace", "Quit Solace", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Solace Launcher")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open-solace" => restore_window(app),
            "quit-solace" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                restore_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn restore_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main"
            && window.state::<TrayState>().0.load(Ordering::Relaxed)
            && window.hide().is_ok()
        {
            api.prevent_close();
        }
    }
}
