use std::{
    fmt, fs::{self, File},
    io::{self, Write},
    path::Path,
    sync::OnceLock,
    time::Duration,
};

use tauri::AppHandle;

static APP: OnceLock<AppHandle> = OnceLock::new();
const SHARING_VIOLATION: i32 = 32;
const DELAYS_MS: &[u64] = &[200, 250, 300, 350, 400, 450, 500];

pub(crate) fn initialize(app: &AppHandle) {
    let _ = APP.set(app.clone());
}

pub(crate) fn is_locked(error: &io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(SHARING_VIOLATION)
}

fn rename_error(error: io::Error, paths: &[&Path]) -> io::Error {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{Foundation::ERROR_ACCESS_DENIED, Storage::FileSystem::{
            DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        }};

        // An atomic replace can report access denied for a sharing conflict.
        // Opening a DELETE-access handle without changing the file distinguishes it from an ACL failure.
        if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) && paths.iter().any(|path| {
            fs::OpenOptions::new().access_mode(DELETE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path).is_err_and(|error| is_locked(&error))
        }) {
            return io::Error::from_raw_os_error(SHARING_VIOLATION);
        }
    }
    #[cfg(not(windows))]
    let _ = paths;
    error
}

#[derive(Debug)]
struct LockedPath(String);

impl fmt::Display for LockedPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result { self.0.fmt(formatter) }
}

impl std::error::Error for LockedPath {}

pub(crate) fn lock_retry_exhausted(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|source| source.is::<LockedPath>())
}

fn delay(path: &Path, action: &str, error: io::Error, attempt: usize) -> io::Result<Duration> {
    if !is_locked(&error) {
        return Err(error);
    }

    let max_attempts = DELAYS_MS.len() + 1;
    let Some(&millis) = DELAYS_MS.get(attempt) else {
        return Err(io::Error::new(
            error.kind(),
            LockedPath(format!(
                "Could not {action} {}. Another process still has this path locked after {max_attempts} attempts (Windows error 32). Close the other Minecraft or Java processes, or wait a moment and retry.",
                path.display()
            )),
        ));
    };
    let next_attempt = attempt + 2;
    eprintln!(
        "[Solace] Windows error 32: {action} {}. Retrying in {millis} ms ({next_attempt}/{max_attempts}).",
        path.display()
    );
    if let Some(app) = APP.get() {
        crate::discord_log::write(app, "file-sharing-retry", serde_json::json!({
            "path": path, "operation": action, "windowsError": SHARING_VIOLATION,
            "nextAttempt": next_attempt, "maxAttempts": max_attempts, "delayMs": millis,
        }));
    }
    Ok(Duration::from_millis(millis))
}

pub(crate) fn retry<T>(path: &Path, action: &str, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match operation() {
            Ok(output) => return Ok(output),
            Err(error) => std::thread::sleep(delay(path, action, error, attempt)?),
        }
        attempt += 1;
    }
}

pub(crate) async fn retry_async<T, F>(
    path: &Path,
    action: &str,
    mut operation: impl FnMut() -> F,
) -> io::Result<T>
where F: std::future::Future<Output = io::Result<T>> + Send,
{
    let mut attempt = 0;
    loop {
        match operation().await {
            Ok(output) => return Ok(output),
            Err(error) => tokio::time::sleep(delay(path, action, error, attempt)?).await,
        }
        attempt += 1;
    }
}

pub(crate) async fn write_all_async(
    path: &Path,
    writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    mut bytes: &[u8],
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    while !bytes.is_empty() {
        let mut attempt = 0;
        let written = loop {
            match writer.write(bytes).await {
                Ok(written) => break written,
                Err(error) => tokio::time::sleep(delay(path, "write", error, attempt)?).await,
            }
            attempt += 1;
        };
        if written == 0 { return Err(io::Error::from(io::ErrorKind::WriteZero)); }
        bytes = &bytes[written..];
    }
    Ok(())
}

pub(crate) async fn flush_async(path: &Path, writer: &mut (impl tokio::io::AsyncWrite + Unpin)) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut attempt = 0;
    loop {
        match writer.flush().await {
            Ok(()) => return Ok(()),
            Err(error) => tokio::time::sleep(delay(path, "flush", error, attempt)?).await,
        }
        attempt += 1;
    }
}

pub(crate) fn open(path: impl AsRef<Path>) -> io::Result<File> {
    let path = path.as_ref();
    retry(path, "open", || File::open(path))
}

pub(crate) fn create(path: impl AsRef<Path>) -> io::Result<File> {
    let path = path.as_ref();
    retry(path, "create", || File::create(path))
}

pub(crate) fn create_new(path: impl AsRef<Path>) -> io::Result<File> {
    let path = path.as_ref();
    retry(path, "create", || File::create_new(path))
}

pub(crate) fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    retry(path, "read", || fs::read(path))
}

pub(crate) fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    retry(path, "read", || fs::read_to_string(path))
}

pub(crate) fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    retry(path, "create directory", || fs::create_dir(path))
}

pub(crate) fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    retry(path, "create directory", || fs::create_dir_all(path))
}

pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    retry(from, &format!("move to {} from", to.display()), || {
        fs::rename(from, to).map_err(|error| rename_error(error, &[from, to]))
    })
}

pub(crate) fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let (from, to) = (from.as_ref(), to.as_ref());
    retry(to, &format!("copy {} to", from.display()), || fs::copy(from, to))
}

pub(crate) fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    retry(path, "remove", || fs::remove_file(path).map_err(|error| rename_error(error, &[path])))
}

pub(crate) fn remove_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    retry(path, "remove directory", || fs::remove_dir(path).map_err(|error| rename_error(error, &[path])))
}

pub(crate) fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    retry(path, "remove directory", || fs::remove_dir_all(path).map_err(|error| rename_error(error, &[path])))
}

pub(crate) fn stage(path: &Path) -> io::Result<tempfile::NamedTempFile> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Missing destination directory"))?;
    retry(path, "stage", || tempfile::NamedTempFile::new_in(parent))
}

// Keep the same verified download or config bytes if publishing the staged file
// encounters a lock. Re-downloading or replacing an open handle is unnecessary.
pub(crate) fn publish(temp: tempfile::NamedTempFile, path: &Path, replace: bool) -> io::Result<()> {
    let mut pending = Some(temp);
    retry(path, "publish", || {
        let temp = pending.take().expect("staged file is available");
        let result = if replace { temp.persist(path) } else { temp.persist_noclobber(path) };
        match result {
            Ok(_) => Ok(()),
            Err(error) => {
                let cause = rename_error(error.error, &[path, error.file.path()]);
                pending = Some(error.file);
                Err(cause)
            }
        }
    })
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = retry(path, "write", || {
        let mut temp = stage(path)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        Ok(temp)
    })?;
    publish(temp, path, true)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn retries_actual_windows_sharing_violation_until_the_file_is_released() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("instance.json");
        fs::write(&path, b"old").unwrap();
        let handle = fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert!(is_locked(&File::open(&path).unwrap_err()));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(handle);
        });
        write_atomic(&path, b"new").unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn persistent_lock_keeps_the_file_and_names_it_in_the_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("launcher-game.log");
        fs::write(&path, b"previous output").unwrap();
        let handle = fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let error = create(&path).unwrap_err().to_string();
        assert!(error.contains(path.to_str().unwrap()));
        assert!(error.contains("8 attempts") && error.contains("Close the other Minecraft or Java processes"));
        drop(handle);
        assert_eq!(fs::read(&path).unwrap(), b"previous output");
    }
}
