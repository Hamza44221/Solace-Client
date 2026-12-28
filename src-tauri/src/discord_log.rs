use std::{fs, io::Write, sync::Mutex};

use serde_json::Value;
use tauri::{AppHandle, Manager};

static LOG_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn write(app: &AppHandle, event: &str, data: Value) {
    let Ok(root) = app.path().data_dir() else { return };
    let directory = root.join("Solace").join("logs");
    let Ok(_guard) = LOG_LOCK.lock() else { return };
    if fs::create_dir_all(&directory).is_err() { return }
    let path = directory.join("discord-rpc.log");
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    if let Ok(mut file) = options.open(&path) {
        let timestamp = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let _ = writeln!(file, "{timestamp} {event} {data}");
    }
}

#[tauri::command]
pub(crate) fn discord_rpc_trace(app: AppHandle, event: String, data: Value) {
    if matches!(event.as_str(), "ipc-connected" | "ipc-error" | "payload-sent" | "detection-error") {
        write(&app, &event, data);
    }
}
