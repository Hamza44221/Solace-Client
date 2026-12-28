use std::{
    collections::HashSet,
    env, fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use futures_util::{stream, StreamExt};
use reqwest::{header, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tokio::io::BufWriter;

use crate::file_io as files;

use super::{download, instances};

#[cfg(windows)]
const EXECUTABLE: &str = "java.exe";
#[cfg(not(windows))]
const EXECUTABLE: &str = "java";
const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;
const MAX_EXTRACTED: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JavaMode {
    #[default]
    Automatic,
    Manual,
}

#[derive(Serialize)]
pub struct JavaInstallation {
    major: u8,
    path: PathBuf,
}

#[derive(Deserialize)]
struct Release {
    binary: Binary,
}
#[derive(Deserialize)]
struct Binary {
    package: Package,
}
#[derive(Deserialize)]
struct Package {
    link: String,
    checksum: String,
    size: u64,
}

fn java_in(home: &Path) -> PathBuf {
    home.join("bin").join(EXECUTABLE)
}

fn children(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry.file_type().ok()?.is_dir().then(|| entry.path())
        })
}

fn java_candidates(root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    paths.extend(env::var_os("JAVA_HOME").map(|home| java_in(Path::new(&home))));
    if let Some(path) = env::var_os("PATH") {
        paths.extend(env::split_paths(&path).map(|folder| folder.join(EXECUTABLE)));
    }
    paths.extend(children(&root.join("runtimes")).map(|home| java_in(&home)));
    #[cfg(windows)]
    for location in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(folder) = env::var_os(location).map(PathBuf::from) {
            for vendor in [
                "Eclipse Adoptium",
                "AdoptOpenJDK",
                "Temurin",
                "Microsoft",
                "Java",
                "Oracle",
                "Oracle/Java",
                "Zulu",
                "Azul",
                "Amazon Corretto",
                "BellSoft",
            ] {
                let vendor = folder.join(vendor);
                paths.push(java_in(&vendor));
                paths.extend(children(&vendor).map(|home| java_in(&home)));
            }
        }
    }
    let mut seen = HashSet::new();
    paths.retain(|path| {
        path.is_absolute()
            && path.is_file()
            && fs::canonicalize(path).is_ok_and(|real| seen.insert(real))
    });
    paths
}

fn parse_major(text: &str) -> Option<u8> {
    text.lines().find_map(|line| {
        let (_, version) = line.split_once(" version \"")?;
        let (version, _) = version.split_once('"')?;
        let mut parts = version.split(['.', '-', '+', '_']);
        match parts.next()? {
            "1" => parts.next()?.parse().ok(),
            major => major.parse().ok(),
        }
    })
}

fn java_major(path: &Path) -> Option<u8> {
    let mut command = Command::new(path);
    command
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS")
        .env_remove("_JAVA_OPTIONS");
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_major(&String::from_utf8_lossy(&output.stderr))
        .or_else(|| parse_major(&String::from_utf8_lossy(&output.stdout)))
}

pub(super) fn custom_path(value: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value.trim());
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    if path.is_absolute() {
        if path.is_dir() {
            let executable = [java_in(&path), path.join(EXECUTABLE)];
            if let Some(java) = executable.into_iter().find(|candidate| candidate.is_file()) {
                return Ok(java);
            }
        } else if path.is_file() {
            if name.eq_ignore_ascii_case(EXECUTABLE) {
                return Ok(path);
            }
            #[cfg(windows)]
            if name.eq_ignore_ascii_case("javaw.exe") {
                // Use the matching console binary for reliable version checks and captured logs.
                let console = path.with_file_name(EXECUTABLE);
                if console.is_file() {
                    return Ok(console);
                }
            }
        }
    }
    if value.trim().is_empty() {
        Err("No Java installation selected. Browse for java.exe, javaw.exe, or the Java folder.".into())
    } else {
        Err(format!("Could not find an installed {EXECUTABLE} at {}. Choose the executable or the Java folder.", path.display()))
    }
}

#[tauri::command]
pub async fn validate_java_path(path: String) -> Result<PathBuf, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let java = custom_path(&path)?;
        java_major(&java).ok_or_else(|| format!("Could not run Java at {} to check its version.", java.display()))?;
        Ok(java)
    }).await.map_err(|error| format!("Java validation was interrupted: {error}"))?
}

#[tauri::command]
pub async fn get_java_installations(app: AppHandle) -> Result<Vec<JavaInstallation>, String> {
    let root = instances::app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut found: Vec<_> = java_candidates(&root)
            .into_iter()
            .filter_map(|path| {
                Some(JavaInstallation {
                    major: java_major(&path)?,
                    path,
                })
            })
            .collect();
        found.sort_by_key(|item| item.major);
        found
    })
    .await
    .map_err(|error| format!("Java detection was interrupted: {error}"))
}

pub(super) async fn resolve(
    root: &Path,
    required: u8,
    mode: JavaMode,
    global: Option<&str>,
    instance: Option<&str>,
    progress: impl Fn(&str),
) -> Result<PathBuf, String> {
    let override_path = instance
        .filter(|path| !path.trim().is_empty())
        .or_else(|| match mode {
            JavaMode::Automatic => None,
            JavaMode::Manual => Some(global.unwrap_or_default()),
        });
    let override_path = override_path.map(custom_path).transpose()?;
    let root = root.to_owned();
    let scan_root = root.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        if let Some(path) = override_path {
            return match java_major(&path) {
                Some(major) if major == required => Ok(Some(path)),
                Some(major) => Err(format!("This instance requires Java {required}. The custom installation is Java {major}.")),
                None => Err(format!("Could not check the selected Java at {}.", path.display())),
            };
        }
        Ok(java_candidates(&scan_root).into_iter().find(|path| java_major(path) == Some(required)))
    }).await.map_err(|error| format!("Java detection was interrupted: {error}"))??;
    if let Some(path) = selected {
        Ok(path)
    } else {
        install(&root, required, progress)
            .await
            .map_err(|error| format!("Could not install Java {required}: {error}"))
    }
}

async fn install(
    root: &Path,
    major: u8,
    progress: impl Fn(&str),
) -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>> {
    let arch = match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => "x64",
        ("windows", "aarch64") => "aarch64",
        _ => {
            return Err("Automatic Java installation is available on Windows x64 and ARM64.".into())
        }
    };
    let runtimes = instances::content_directory(root, "runtimes")?;
    let destination = runtimes.join(format!("java-{major}"));
    let work = tempfile::tempdir_in(&runtimes)?;
    let archive = work.path().join("runtime.zip");
    let client = download::client()?;
    progress(&format!("Downloading Java {major}…"));
    let mut package = None;
    for kind in ["jre", "jdk"] {
        let url = format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type={kind}&os=windows&vendor=eclipse");
        let response = client.get(url).send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let releases: Vec<Release> = response.error_for_status()?.json().await?;
        if let Some(release) = releases.into_iter().next() {
            package = Some(release.binary.package);
            break;
        }
    }
    let package =
        package.ok_or("No Temurin runtime is published for this Java version and architecture.")?;
    let url = url::Url::parse(&package.link)?;
    let distribution = format!("/adoptium/temurin{major}-binaries/releases/download/");
    if url.scheme() != "https"
        || url.host_str() != Some("github.com")
        || !url.path().starts_with(&distribution)
        || !url.path().ends_with(".zip")
        || !(1..=MAX_ARCHIVE).contains(&package.size)
        || package.checksum.len() != 64
        || !package
            .checksum
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("Adoptium returned invalid package metadata.".into());
    }
    download_archive(&client, &url, &archive, &package, major, &progress).await?;
    progress(&format!("Installing Java {major}…"));
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let payload = work.path().join("payload");
        files::create_dir(&payload)?;
        extract_zip(&archive, &payload)?;
        let home = std::iter::once(payload.clone())
            .chain(children(&payload))
            .find(|dir| java_major(&java_in(dir)) == Some(major))
            .ok_or_else(|| io::Error::other("Extracted Temurin runtime is missing or reports the wrong version."))?;
        if destination.exists() {
            if java_major(&java_in(&destination)) == Some(major) {
                return Ok(java_in(&destination));
            }
            let backup = tempfile::tempdir_in(destination.parent().unwrap())?;
            files::rename(&destination, backup.path().join(format!("java-{major}")))?;
            let _ = backup.keep();
        }
        files::rename(home, &destination)?;
        Ok::<_, io::Error>(java_in(&destination))
    }).await??)
}

async fn download_archive(
    client: &reqwest::Client,
    url: &url::Url,
    archive: &Path,
    package: &Package,
    major: u8,
    progress: &impl Fn(&str),
) -> Result<(), download::Error> {
    if package.size >= 8 * 1024 * 1024 {
        match ranged_archive(client, url, archive, package, major, progress).await {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) => eprintln!("[Solace] Retrying Java {major} as one stream: {error}"),
        }
    }
    let mut response = client.get(url.clone()).send().await?.error_for_status()?;
    let mut output = BufWriter::with_capacity(256 * 1024, files::retry_async(archive, "create Java archive", || tokio::fs::File::create(archive)).await?);
    let mut hash = Sha256::new();
    let mut received = 0;
    let mut last_step = 0;
    while let Some(chunk) = response.chunk().await? {
        received += chunk.len() as u64;
        if received > package.size {
            return Err("Java archive exceeded its advertised size.".into());
        }
        hash.update(&chunk);
        files::write_all_async(archive, &mut output, &chunk).await?;
        let step = received * 10 / package.size;
        if step > last_step {
            progress(&format!("Downloading Java {major}… {}%", step * 10));
            last_step = step;
        }
    }
    files::flush_async(archive, &mut output).await?;
    drop(output);
    if received != package.size
        || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&package.checksum)
    {
        return Err("The Temurin archive failed SHA-256 verification.".into());
    }
    Ok(())
}

async fn ranged_archive(
    client: &reqwest::Client,
    url: &url::Url,
    archive: &Path,
    package: &Package,
    major: u8,
    progress: &impl Fn(&str),
) -> Result<bool, download::Error> {
    let probe = client.get(url.clone()).header(header::RANGE, "bytes=0-0")
        .timeout(Duration::from_secs(20)).send().await?;
    if probe.status() != StatusCode::PARTIAL_CONTENT
        || probe.headers().get(header::CONTENT_RANGE).and_then(|value| value.to_str().ok())
            != Some(format!("bytes 0-0/{}", package.size).as_str()) {
        return Ok(false);
    }
    // Use the same resolved CDN URL for each range, keeping the server's stable archive identity.
    let url = probe.url().clone();
    drop(probe);
    let workspace = tempfile::tempdir_in(archive.parent().ok_or("Missing Java archive directory")?)?;
    let directory = workspace.path();
    let size = package.size;
    let part_size = size.div_ceil(download::WORKERS as u64).max(1024 * 1024);
    let mut work = stream::iter((0..size).step_by(part_size as usize).enumerate().map(|(i, first)| {
        let url = url.clone();
        async move {
            let last = (first + part_size).min(size) - 1;
            let expected = last - first + 1;
            let mut response = client.get(url).header(header::RANGE, format!("bytes={first}-{last}")).send().await?;
            let expected_range = format!("bytes {first}-{last}/{size}");
            if response.status() != StatusCode::PARTIAL_CONTENT
                || response.headers().get(header::CONTENT_RANGE).and_then(|value| value.to_str().ok()) != Some(expected_range.as_str()) {
                return Err(io::Error::other("Java CDN returned an unexpected byte range.").into());
            }
            let path = directory.join(format!("{i:04}.part"));
            let mut output = BufWriter::with_capacity(256 * 1024, files::retry_async(&path, "create Java archive segment", || tokio::fs::File::create(&path)).await?);
            let mut received = 0;
            while let Some(chunk) = response.chunk().await? {
                received += chunk.len() as u64;
                if received > expected { return Err(io::Error::other("Java byte range exceeded its length.").into()); }
                files::write_all_async(&path, &mut output, &chunk).await?;
            }
            if received != expected { return Err(io::Error::other("Java byte range ended early.").into()); }
            files::flush_async(&path, &mut output).await?;
            Ok::<_, download::Error>((path, received))
        }
    })).buffer_unordered(download::WORKERS);
    let mut parts = Vec::new();
    let mut received = 0;
    let mut step = 0;
    while let Some(part) = work.next().await {
        let (path, bytes) = part?;
        parts.push(path);
        received += bytes;
        if received * 10 / size > step {
            step = received * 10 / size;
            progress(&format!("Downloading Java {major}… {}%", step * 10));
        }
    }
    drop(work);
    parts.sort();
    let archive = archive.to_owned();
    let checksum = package.checksum.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _workspace = workspace;
        let mut output = files::create(&archive)?;
        let mut hash = Sha256::new();
        let mut length = 0;
        for path in parts {
            length += download::append_file(&mut output, &path, &mut hash)?;
        }
        if length != size || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&checksum) {
            return Err(io::Error::other("Java archive failed SHA-256 verification."));
        }
        output.flush()
    }).await??;
    Ok(true)
}

fn extract_zip(archive: &Path, root: &Path) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(files::open(archive)?)?;
    let mut size = 0u64;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let relative = entry
            .enclosed_name()
            .filter(|path| {
                path.components().all(|part| {
                    matches!(part, Component::Normal(name)
                if !name.to_string_lossy().contains([':', '\\']))
                })
            })
            .ok_or_else(|| io::Error::other("Unsafe filename in the Temurin ZIP."))?;
        if entry.is_symlink() {
            return Err(io::Error::other(
                "Unexpected symbolic link in the Temurin ZIP.",
            ));
        }
        let destination = root.join(relative);
        if entry.is_dir() {
            files::create_dir_all(destination)?;
            continue;
        }
        size = size.saturating_add(entry.size());
        if size > MAX_EXTRACTED {
            return Err(io::Error::other(
                "Temurin archive expanded beyond its limit.",
            ));
        }
        files::create_dir_all(destination.parent().unwrap())?;
        let mut file = files::create_new(destination)?;
        if io::copy(&mut entry, &mut file)? != entry.size() {
            return Err(io::Error::other("Incomplete file in the Temurin ZIP."));
        }
        file.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_current_java_versions() {
        for (text, major) in [
            ("java version \"1.8.0_514\"", 8),
            ("openjdk version \"17.0.21\"", 17),
            ("openjdk version \"21.0.13\"", 21),
            ("openjdk version \"25-ea\"", 25),
        ] {
            assert_eq!(parse_major(text), Some(major));
        }
        assert_eq!(parse_major("not java"), None);
    }

    #[cfg(windows)]
    #[test]
    fn picked_java_home_bin_javaw_and_console_resolve_to_one_runtime() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let console = bin.join("java.exe");
        let windowed = bin.join("javaw.exe");
        fs::write(&console, []).unwrap();
        fs::write(&windowed, []).unwrap();
        for path in [home.path(), &bin, &windowed, &console] {
            assert_eq!(custom_path(path.to_str().unwrap()).unwrap(), console);
        }
        let unrelated = bin.join("other.exe");
        fs::write(&unrelated, []).unwrap();
        assert!(custom_path(unrelated.to_str().unwrap()).is_err());
        assert!(custom_path("").is_err());
    }


    #[tokio::test]
    #[ignore = "downloads the official Temurin archive into a temporary directory"]
    async fn downloads_verifies_and_reuses_temurin() {
        let folder = tempfile::tempdir().unwrap();
        let major = env::var("SOLACE_TEST_JAVA")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(21);
        let installed = install(folder.path(), major, |message| eprintln!("{message}"))
            .await
            .unwrap();
        assert_eq!(java_major(&installed), Some(major));
        assert_eq!(
            resolve(
                folder.path(),
                major,
                JavaMode::Automatic,
                None,
                None,
                |_| panic!("should use a matching installation")
            )
            .await
            .unwrap()
            .file_name(),
            installed.file_name()
        );
    }
}
