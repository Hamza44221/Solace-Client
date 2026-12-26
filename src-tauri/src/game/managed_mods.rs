use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

use reqwest::Client;

use super::{
    modrinth::{self, ProjectFile},
    mods::{mod_filename, regular_file_exists},
};

const RECEIPT_PREFIX: &str = ".solace-mod-";

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn receipt(directory: &Path, key: &str) -> io::Result<PathBuf> {
    if !valid_key(key) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Invalid Modrinth project key",
        ));
    }
    Ok(directory.join(format!("{RECEIPT_PREFIX}{key}")))
}

pub(super) fn recorded(directory: &Path, key: &str) -> io::Result<Option<String>> {
    let path = receipt(directory, key)?;
    if !regular_file_exists(&path)? {
        return Ok(None);
    }
    let name = fs::read_to_string(path)?;
    if !modrinth::is_safe_filename(&name, ".jar") {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Invalid managed mod filename",
        ));
    }
    Ok(Some(name))
}

pub(super) fn record(directory: &Path, key: &str, filename: &str) -> io::Result<()> {
    if !modrinth::is_safe_filename(filename, ".jar") {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "Invalid managed mod filename",
        ));
    }
    if recorded(directory, key)?.as_deref() == Some(filename) {
        return Ok(());
    }
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(filename.as_bytes())?;
    temporary
        .persist(receipt(directory, key)?)
        .map_err(|error| error.error)?;
    Ok(())
}

fn removed_marker(directory: &Path, key: &str) -> PathBuf {
    directory.join(format!(".{key}.jar.removed"))
}

pub(super) fn remember_removal(directory: &Path, filename: &str) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(key) = name
            .to_str()
            .and_then(|name| name.strip_prefix(RECEIPT_PREFIX))
        else {
            continue;
        };
        if valid_key(key)
            && entry.file_type()?.is_file()
            && recorded(directory, key)?.is_some_and(|name| name.eq_ignore_ascii_case(filename))
        {
            match fs::File::create_new(removed_marker(directory, key)) {
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

pub(super) fn existing(directory: &Path, filename: &str) -> io::Result<Option<PathBuf>> {
    let disabled = directory.join(format!("{filename}.disabled"));
    if regular_file_exists(&disabled)? {
        return Ok(Some(disabled));
    }
    let enabled = directory.join(filename);
    Ok(regular_file_exists(&enabled)?.then_some(enabled))
}

pub(super) fn is_disabled(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "disabled")
}

fn archive(path: &Path, mods: &Path) -> io::Result<()> {
    let instance = mods
        .parent()
        .ok_or_else(|| io::Error::other("Missing instance directory"))?;
    let backup = tempfile::Builder::new()
        .prefix(".solace-mod-backup-")
        .tempdir_in(instance)?;
    let destination = backup.path().join(
        path.file_name()
            .ok_or_else(|| io::Error::other("Missing mod filename"))?,
    );
    fs::rename(path, &destination)?;
    let _ = backup.keep();
    eprintln!("[Solace] Saved a replaced mod at {}", destination.display());
    Ok(())
}

fn migrate_jar(directory: &Path, legacy: &str, original: &str, enabled: bool) -> io::Result<()> {
    let source = directory.join(legacy);
    let canonical_enabled = directory.join(original);
    let canonical_disabled = directory.join(format!("{original}.disabled"));
    let has_enabled = regular_file_exists(&canonical_enabled)?;
    let has_disabled = regular_file_exists(&canonical_disabled)?;
    if has_disabled {
        if has_enabled {
            archive(&canonical_enabled, directory)?;
        }
        return archive(&source, directory);
    }
    if has_enabled {
        if !enabled {
            fs::rename(canonical_enabled, canonical_disabled)?;
        }
        return archive(&source, directory);
    }
    let destination = if enabled {
        canonical_enabled
    } else {
        canonical_disabled
    };
    fs::rename(source, destination)
}

pub(super) fn migrate(directory: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            if let Ok(name) = entry.file_name().into_string() {
                files.push(name);
            }
        }
    }
    // Process disabled copies first so a collision cannot turn a mod back on.
    files.sort_by_key(|name| !name.ends_with(".disabled"));
    for name in files {
        if let Some(key) = name
            .strip_prefix(".astra-")
            .and_then(|name| name.strip_suffix(".jar.removed"))
        {
            if valid_key(key) && !is_hud(key) {
                let destination = removed_marker(directory, key);
                if regular_file_exists(&destination)? {
                    fs::remove_file(directory.join(name))?;
                } else {
                    fs::rename(directory.join(name), destination)?;
                }
            }
            continue;
        }
        let Some((jar, enabled)) = mod_filename(&name) else {
            continue;
        };
        let original = match jar {
            "solace-vulkanmod.jar" => "vulkanmod.jar",
            _ => match jar.strip_prefix("astra-") {
                Some(original)
                    if !is_hud(original) && modrinth::is_safe_filename(original, ".jar") =>
                {
                    original
                }
                _ => continue,
            },
        };
        let key = original.trim_end_matches(".jar");
        if valid_key(key) && recorded(directory, key)?.is_none() {
            record(directory, key, original)?;
        }
        migrate_jar(directory, &name, original, enabled)?;
    }
    Ok(())
}

fn is_hud(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("solacehud") || lower.starts_with("astrahud")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_preserves_disabled_collisions_and_hud() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("mods");
        fs::create_dir(&directory).unwrap();
        for (name, data) in [
            ("astra-fabric-api.jar", "legacy API"),
            ("astra-sodium.jar.disabled", "disabled legacy Sodium"),
            ("sodium.jar", "original Sodium"),
            ("astra-lithium.jar", "enabled legacy Lithium"),
            ("lithium.jar.disabled", "original disabled Lithium"),
            ("astra-solacehud-custom.jar", "HUD"),
            ("solacehud-1.21.1.jar", "HUD"),
            (".astra-ferrite-core.jar.removed", ""),
            ("player-mod.jar", "custom mod"),
        ] {
            fs::write(directory.join(name), data).unwrap();
        }
        fs::create_dir(directory.join("astra-project.jar")).unwrap();
        migrate(&directory).unwrap();
        migrate(&directory).unwrap();
        assert_eq!(
            fs::read_to_string(directory.join("fabric-api.jar")).unwrap(),
            "legacy API"
        );
        assert_eq!(
            fs::read_to_string(directory.join("sodium.jar.disabled")).unwrap(),
            "original Sodium"
        );
        assert_eq!(
            fs::read_to_string(directory.join("lithium.jar.disabled")).unwrap(),
            "original disabled Lithium"
        );
        assert!(!directory.join("sodium.jar").exists());
        assert!(!directory.join("astra-sodium.jar.disabled").exists());
        assert!(!directory.join("astra-lithium.jar").exists());
        assert!(directory.join("astra-solacehud-custom.jar").is_file());
        assert!(directory.join("solacehud-1.21.1.jar").is_file());
        assert!(directory.join("player-mod.jar").is_file());
        assert!(directory.join("astra-project.jar").is_dir());
        assert!(directory.join(".ferrite-core.jar.removed").is_file());
        assert_eq!(
            recorded(&directory, "sodium").unwrap().as_deref(),
            Some("sodium.jar")
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);
    }
}

pub(super) async fn install(
    client: &Client,
    directory: &Path,
    key: &str,
    file: &ProjectFile,
    explicit: bool,
) -> Result<bool, String> {
    if !modrinth::is_safe_filename(&file.filename, ".jar") {
        return Err(format!(
            "Modrinth provided an unsupported filename for {key}."
        ));
    }
    let install_error = |error: io::Error| format!("Could not update {key}: {error}");
    let previous_name = recorded(directory, key).map_err(install_error)?;
    let previous = match previous_name.as_deref() {
        Some(name) => existing(directory, name).map_err(install_error)?,
        None => None,
    };
    let published = existing(directory, &file.filename).map_err(install_error)?;
    let marker = removed_marker(directory, key);
    if previous.is_none()
        && published.is_none()
        && !explicit
        && regular_file_exists(&marker).map_err(install_error)?
    {
        return Ok(false);
    }
    let should_disable = previous.as_deref().is_some_and(is_disabled)
        || published.as_deref().is_some_and(is_disabled);
    let active = directory.join(&file.filename);
    let destination = if should_disable {
        directory.join(format!("{}.disabled", file.filename))
    } else {
        active.clone()
    };
    let owns_published = previous_name
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(&file.filename));

    let installed = if published.as_ref().is_some_and(|path| path != &destination) {
        // Keep the file already at the canonical name if its contents match.
        modrinth::download_file(client, file, &active, owns_published).await?;
        fs::rename(&active, &destination).map_err(install_error)?;
        true
    } else if let Some(old) = previous
        .as_ref()
        .filter(|path| Some(*path) != published.as_ref())
    {
        if published.is_none() && modrinth::file_matches(old, file).await? {
            fs::rename(old, &destination).map_err(install_error)?;
            true
        } else {
            let installed =
                modrinth::download_file(client, file, &destination, owns_published).await?;
            if let Err(error) = archive(old, directory) {
                if installed && published.is_none() {
                    let _ = fs::remove_file(&destination);
                }
                return Err(install_error(error));
            }
            installed
        }
    } else {
        modrinth::download_file(client, file, &destination, owns_published).await?
    };
    if should_disable && regular_file_exists(&active).map_err(install_error)? {
        archive(&active, directory).map_err(install_error)?;
    }
    if let Some(old) = previous.filter(|path| path != &destination) {
        if regular_file_exists(&old).map_err(install_error)? {
            archive(&old, directory).map_err(install_error)?;
        }
    }
    record(directory, key, &file.filename).map_err(install_error)?;
    if explicit && regular_file_exists(&marker).map_err(install_error)? {
        fs::remove_file(marker).map_err(install_error)?;
    }
    Ok(installed)
}
