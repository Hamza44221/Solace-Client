use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::AppHandle;

use crate::file_io as files;

use super::{instances, GAME_LOG};

const MAX_CHUNK_BYTES: u64 = 8192;
const MAX_PENDING_BYTES: u64 = 256 * 1024;

pub(super) fn epoch_millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn safe_file(path: &Path) -> Option<SystemTime> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let parent = fs::canonicalize(path.parent()?).ok()?;
    (fs::canonicalize(path).ok()? == parent.join(path.file_name()?))
        .then(|| metadata.modified().ok())
        .flatten()
}

fn instance_subfolder(root: &Path, name: &str) -> Option<PathBuf> {
    let directory = root.join(name);
    let expected = fs::canonicalize(root).ok()?.join(name);
    (fs::canonicalize(&directory).ok()? == expected && directory.is_dir()).then_some(directory)
}

pub(super) fn current_game_log(root: &Path, started: SystemTime) -> Option<LogTail> {
    let path = instance_subfolder(root, "logs")?.join("latest.log");
    (safe_file(&path)? >= started).then(|| LogTail::new(&path).ok()).flatten()
}

pub(super) fn latest_crash_report(root: &Path, started: SystemTime) -> Option<PathBuf> {
    let reports = instance_subfolder(root, "crash-reports")?;
    // Minecraft can write its first report within the same filesystem timestamp tick.
    let threshold = started.checked_sub(Duration::from_secs(1)).unwrap_or(started);
    fs::read_dir(reports)
        .ok()?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()?.to_str()? != "txt" {
                return None;
            }
            let modified = safe_file(&path)?;
            (modified >= threshold).then_some((modified, path))
        })
        .max()
        .map(|(_, path)| path)
}

fn crash_log(root: &Path, started: SystemTime) -> Option<PathBuf> {
    latest_crash_report(root, started)
        .or_else(|| {
            let path = instance_subfolder(root, "logs")?.join("latest.log");
            let threshold = started.checked_sub(Duration::from_secs(1)).unwrap_or(started);
            (safe_file(&path)? >= threshold).then_some(path)
        })
        .or_else(|| {
            let path = root.join(GAME_LOG);
            safe_file(&path).map(|_| path)
        })
}

#[tauri::command]
pub async fn open_crash_log(app: AppHandle, instance_id: String, started_at: u64) -> Result<(), String> {
    access_crash_log(app, instance_id, started_at, false).await
}

#[tauri::command]
pub async fn reveal_crash_log(app: AppHandle, instance_id: String, started_at: u64) -> Result<(), String> {
    access_crash_log(app, instance_id, started_at, true).await
}

async fn access_crash_log(app: AppHandle, instance_id: String, started_at: u64, reveal: bool) -> Result<(), String> {
    let root = instances::app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let started = UNIX_EPOCH
            .checked_add(Duration::from_millis(started_at))
            .ok_or("Could not read the game start time.")?;
        let instance = instances::lookup(&root, &instance_id)?;
        let directory = instances::game_directory(&root, &instance)?;
        let path = crash_log(&directory, started).ok_or("No crash report or game log was found.")?;
        if reveal {
            tauri_plugin_opener::reveal_item_in_dir(&path)
                .map_err(|error| format!("Could not reveal {}: {error}", path.display()))
        } else {
            opener::open(&path).map_err(|error| format!("Could not open {}: {error}", path.display()))
        }
    })
    .await
    .map_err(|error| format!("Could not open the crash log: {error}"))?
}

pub(super) fn failure_details(root: &Path, started: SystemTime) -> Option<String> {
    let crash = crash_log(root, started).and_then(|path| LogTail::new(&path).ok()?.read(true).ok());
    let launch = LogTail::new(&root.join(GAME_LOG)).ok().and_then(|mut tail| tail.read(true).ok());
    match (crash.filter(|text| !text.trim().is_empty()), launch.filter(|text| !text.trim().is_empty())) {
        (Some(crash), Some(launch)) if crash != launch => Some(format!("{launch}\n\n{crash}")),
        (Some(crash), _) => Some(crash),
        (_, launch) => launch,
    }
}

pub(super) struct LogTail {
    file: File,
    offset: u64,
    partial: Vec<u8>,
}

impl LogTail {
    pub(super) fn new(path: &Path) -> io::Result<Self> {
        Ok(Self { file: files::open(path)?, offset: 0, partial: Vec::new() })
    }

    pub(super) fn read(&mut self, finished: bool) -> io::Result<String> {
        let length = self.file.metadata()?.len();
        let first = if self.offset > length { 0 } else { self.offset }.max(length.saturating_sub(MAX_CHUNK_BYTES));
        self.read_range(first, length, finished)
    }

    pub(super) fn read_pending(&mut self) -> io::Result<String> {
        let length = self.file.metadata()?.len();
        let first = if self.offset > length { 0 } else { self.offset };
        self.read_range(first, length.min(first + MAX_PENDING_BYTES), false)
    }

    fn read_range(&mut self, first: u64, end: u64, finished: bool) -> io::Result<String> {
        if first != self.offset {
            self.partial.clear();
            self.offset = first;
        }
        let mut bytes = Vec::new();
        self.file.seek(SeekFrom::Start(first))?;
        (&mut self.file).take(end - first).read_to_end(&mut bytes)?;
        self.offset = first + bytes.len() as u64;
        self.partial.extend(bytes);
        let end = if finished || self.partial.len() > MAX_CHUNK_BYTES as usize {
            self.partial.len()
        } else {
            self.partial.iter().rposition(|&byte| byte == b'\n').map_or(0, |at| at + 1)
        };
        let complete = self.partial.drain(..end).collect::<Vec<_>>();
        Ok(String::from_utf8_lossy(&complete).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn crash_log_prefers_reports_from_the_current_run_and_falls_back() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let reports = root.join("crash-reports");
        fs::create_dir(&reports).unwrap();
        let launcher_log = root.join(GAME_LOG);
        fs::write(&launcher_log, "Java output").unwrap();
        let old = reports.join("old.txt");
        fs::write(&old, "old crash").unwrap();
        fs::OpenOptions::new().write(true).open(&old).unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(600)).unwrap();
        let start = SystemTime::now();
        assert_eq!(crash_log(root, start), Some(launcher_log));
        let latest = reports.join("crash.txt");
        fs::write(&latest, "current crash").unwrap();
        assert_eq!(crash_log(root, start), Some(latest));
    }

    #[test]
    fn log_tail_keeps_partial_lines_until_they_finish() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all("Minecraft started\nCaf".as_bytes()).unwrap();
        let mut tail = LogTail::new(file.path()).unwrap();
        assert_eq!(tail.read(false).unwrap(), "Minecraft started\n");
        file.write_all("é\nlast".as_bytes()).unwrap();
        assert_eq!(tail.read(false).unwrap(), "Café\n");
        assert_eq!(tail.read(true).unwrap(), "last");
        assert!(tail.read(true).unwrap().is_empty());
    }

    #[test]
    fn current_log_tail_ignores_stale_runs_and_keeps_early_connection_lines() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("logs");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("latest.log");
        let started = SystemTime::now();
        fs::write(&path, "Joining a previous server\n").unwrap();
        fs::OpenOptions::new().write(true).open(&path).unwrap()
            .set_modified(started - Duration::from_secs(60)).unwrap();
        assert!(current_game_log(root.path(), started).is_none());
        let line = "[09:00:00] [Render thread/INFO]: Connecting to mc.hypixel.net, 25565\n";
        fs::write(&path, format!("{line}{}", "Normal game log line\n".repeat(2000))).unwrap();
        fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(started).unwrap();
        let mut tail = current_game_log(root.path(), started).unwrap();
        assert!(tail.read_pending().unwrap().starts_with(line));
        assert!(tail.read_pending().unwrap().is_empty());
    }
}
