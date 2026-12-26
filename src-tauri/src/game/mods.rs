use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use serde::Serialize;
use tauri::{path::BaseDirectory, AppHandle, Manager, State};

use super::{
    instances::{self, Instance},
    managed_mods,
    versions::Loader,
    LaunchState,
};

const DISABLED: &str = ".disabled";
pub(super) const SOLACE_HUD_FILENAME: &str = "solacehud.jar";
pub(super) const HUD_LOG_FILENAME: &str = "solace-hud.log";
const LEGACY_HUD_FILENAME: &str = "astrahud.jar";

#[derive(Serialize)]
pub struct InstalledMod {
    filename: String,
    size: u64,
    enabled: bool,
    system: bool,
    system_name: Option<&'static str>,
}

pub(super) fn instance_mods_directory(game_dir: &Path) -> Result<PathBuf, String> {
    instances::content_directory(game_dir, "mods")
}

pub(super) fn mod_download_path(directory: &Path, filename: &str) -> std::io::Result<PathBuf> {
    Ok(managed_mods::existing(directory, filename)?.unwrap_or_else(|| directory.join(filename)))
}

pub(super) fn ensure_solace_hud(
    app: &AppHandle,
    instance: &Instance,
    directory: &Path,
) -> io::Result<Option<String>> {
    if instance.loader != Loader::Fabric {
        return Ok(None);
    }
    if let Some(resource) = hud_resource(instance.loader, &instance.version) {
        let source = app.path().resolve(resource, BaseDirectory::Resource).map_err(io::Error::other)?;
        if regular_file_exists(&source)? {
            validate_hud(&source, &instance.version)?;
            update_solace_hud(&source, directory)?;
            return Ok(None);
        }
    }
    reconcile_unbundled_hud(directory, &instance.version)?;
    let warning = format!(
        "No bundled Solace HUD for Minecraft {} ({}). Skipping HUD installation.",
        instance.version, instance.id
    );
    eprintln!("[Solace] Warning: {warning}");
    if let Err(error) = write_hud_warning(directory, &warning) {
        eprintln!("[Solace] Could not save the HUD warning: {error}");
    }
    Ok(Some(warning))
}

fn hud_resource(loader: Loader, version: &str) -> Option<String> {
    (loader == Loader::Fabric && super::versions::release_number(version).is_some_and(|number| number >= (1, 20, 4)))
        .then(|| format!("resources/hud/solacehud-{version}.jar"))
}

pub(super) fn has_bundled_hud(app: &AppHandle, loader: Loader, version: &str) -> bool {
    hud_resource(loader, version)
        .and_then(|resource| app.path().resolve(resource, BaseDirectory::Resource).ok())
        .is_some_and(|path| path.is_file())
}

fn reconcile_unbundled_hud(directory: &Path, version: &str) -> io::Result<()> {
    let disabled =
        regular_file_exists(&directory.join(format!("{SOLACE_HUD_FILENAME}{DISABLED}")))?
            || regular_file_exists(&directory.join(format!("{LEGACY_HUD_FILENAME}{DISABLED}")))?;
    let mut has_compatible_hud = false;
    for filename in [SOLACE_HUD_FILENAME, LEGACY_HUD_FILENAME] {
        let installed = directory.join(filename);
        if regular_file_exists(&installed)? {
            if disabled || has_compatible_hud || validate_hud(&installed, version).is_err() {
                archive_hud(&installed, directory)?;
            } else {
                has_compatible_hud = true;
            }
        }
    }
    Ok(())
}

fn write_hud_warning(mods: &Path, warning: &str) -> io::Result<()> {
    let instance_directory = mods
        .parent()
        .ok_or_else(|| io::Error::other("Missing instance directory"))?;
    let mut log = tempfile::NamedTempFile::new_in(instance_directory)?;
    writeln!(log, "{warning}")?;
    log.persist(instance_directory.join(HUD_LOG_FILENAME))
        .map_err(|error| error.error)?;
    Ok(())
}

fn validate_hud(source: &Path, version: &str) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(fs::File::open(source)?)?;
    let metadata: serde_json::Value = serde_json::from_reader(archive.by_name("fabric.mod.json")?)?;
    if matches!(metadata["id"].as_str(), Some("solacehud" | "astrahud"))
        && metadata["depends"]["minecraft"].as_str() == Some(version)
    {
        return Ok(());
    }
    Err(io::Error::new(
        ErrorKind::InvalidData,
        format!(
            "{} is not a Solace HUD for Minecraft {version}",
            source.display()
        ),
    ))
}

pub(super) fn update_solace_hud(source: &Path, directory: &Path) -> io::Result<()> {
    let jar = fs::read(source)?;
    let enabled = directory.join(SOLACE_HUD_FILENAME);
    let disabled = directory.join(format!("{SOLACE_HUD_FILENAME}{DISABLED}"));
    let legacy_enabled = directory.join(LEGACY_HUD_FILENAME);
    let legacy_disabled = directory.join(format!("{LEGACY_HUD_FILENAME}{DISABLED}"));
    let destination = if regular_file_exists(&disabled)? || regular_file_exists(&legacy_disabled)? {
        &disabled
    } else {
        &enabled
    };
    if !regular_file_exists(destination)? || fs::read(destination)? != jar {
        let mut staged = tempfile::NamedTempFile::new_in(directory)?;
        staged.write_all(&jar)?;
        staged.as_file().sync_all()?;
        staged.persist(destination).map_err(|error| error.error)?;
        eprintln!("[Solace] Updated Solace HUD at {}", destination.display());
    }
    for old in [&enabled, &legacy_enabled, &legacy_disabled] {
        if old != destination && regular_file_exists(old)? {
            archive_hud(old, directory)?;
        }
    }
    Ok(())
}

pub(super) fn regular_file_exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("{} must be a regular file", path.display()),
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn archive_hud(path: &Path, mods: &Path) -> io::Result<()> {
    let instance_directory = mods
        .parent()
        .ok_or_else(|| io::Error::other("Missing instance directory"))?;
    let archive = tempfile::Builder::new()
        .prefix(".solace-hud-backup-")
        .tempdir_in(instance_directory)?;
    let destination = archive.path().join(
        path.file_name()
            .ok_or_else(|| io::Error::other("Missing HUD filename"))?,
    );
    fs::rename(path, &destination)?;
    let _ = archive.keep();
    eprintln!("[Solace] Archived old HUD at {}", destination.display());
    Ok(())
}

fn selected_mods(app: &AppHandle, instance_id: &str) -> Result<(Instance, PathBuf), String> {
    let root = instances::app_directory(app)?;
    let instance = instances::lookup(&root, instance_id)?;
    if instance.loader == Loader::Vanilla {
        return Err("Choose an instance with a mod loader to manage mods.".into());
    }
    let directory = instance_mods_directory(&instances::game_directory(&root, &instance)?)?;
    Ok((instance, directory))
}

fn is_system_hud(jar_filename: &str) -> bool {
    jar_filename.eq_ignore_ascii_case(SOLACE_HUD_FILENAME)
        || jar_filename.eq_ignore_ascii_case(LEGACY_HUD_FILENAME)
}

fn system_name(filename: &str, path: &Path) -> Option<&'static str> {
    if is_system_hud(filename) {
        Some("Solace HUD")
    } else if path.parent().is_some_and(|directory| super::renderer::is_managed(directory, filename)) {
        Some("VulkanMod")
    } else {
        None
    }
}

pub(super) fn fabric_id(path: &Path) -> Option<String> {
    let mut jar = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let manifest = jar.by_name("fabric.mod.json").ok()?;
    let mut bytes = Vec::new();
    manifest.take(64 * 1024).read_to_end(&mut bytes).ok()?;
    let metadata: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    metadata["id"].as_str().map(str::to_owned)
}

pub(super) fn find_fabric_mod(directory: &Path, id: &str) -> io::Result<Option<PathBuf>> {
    let mut disabled = None;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.ends_with(".jar") || name.ends_with(".jar.disabled")) || !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        if fabric_id(&path).as_deref() == Some(id) {
            if !managed_mods::is_disabled(&path) {
                return Ok(Some(path));
            }
            disabled = Some(path);
        }
    }
    Ok(disabled)
}

pub(super) fn mod_filename(filename: &str) -> Option<(&str, bool)> {
    let jar_filename = filename.strip_suffix(DISABLED).unwrap_or(filename);
    super::modrinth::is_safe_filename(jar_filename, ".jar")
        .then_some((jar_filename, jar_filename == filename))
}

fn read_mods(directory: &Path) -> std::io::Result<Vec<InstalledMod>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut mods = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Ok(filename) = entry.file_name().into_string() else {
            continue;
        };
        let Some((jar_filename, enabled)) = mod_filename(&filename) else {
            continue;
        };
        if entry.file_type()?.is_file() {
            let system_name = system_name(jar_filename, &entry.path());
            mods.push(InstalledMod {
                system: system_name.is_some(),
                system_name,
                filename,
                enabled,
                size: entry.metadata()?.len(),
            });
        }
    }
    mods.sort_unstable_by_key(|item| item.filename.to_ascii_lowercase());
    Ok(mods)
}

fn check_mod_file<'a>(directory: &Path, filename: &'a str) -> Result<(&'a str, bool), String> {
    let status = mod_filename(filename).ok_or("Select a valid mod filename.")?;
    let metadata = fs::symlink_metadata(directory.join(filename))
        .map_err(|error| format!("Could not access {filename}: {error}"))?;
    if !metadata.is_file() {
        return Err("Select a regular mod file in this instance.".into());
    }
    Ok(status)
}

fn toggle_mod(directory: &Path, filename: &str) -> Result<(), String> {
    let (jar_filename, enabled) = check_mod_file(directory, filename)?;
    let destination = if enabled {
        directory.join(format!("{filename}{DISABLED}"))
    } else {
        directory.join(jar_filename)
    };
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(format!("{} already exists.", destination.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Could not check the destination for {filename}: {error}"
            ))
        }
    }
    fs::rename(directory.join(filename), destination)
        .map_err(|error| format!("Could not change the status of {filename}: {error}"))
}

fn remove_mod(directory: &Path, filename: &str) -> Result<(), String> {
    let (jar_filename, _) = check_mod_file(directory, filename)?;
    if let Some(name) = system_name(jar_filename, &directory.join(filename)) {
        return Err(format!("{name} is managed by the launcher. Use its toggle to turn it off."));
    }
    managed_mods::remember_removal(directory, jar_filename)
        .map_err(|error| format!("Could not record removal of {filename}: {error}"))?;
    fs::remove_file(directory.join(filename))
        .map_err(|error| format!("Could not delete {filename}: {error}"))
}

#[tauri::command]
pub fn get_installed_mods(
    app: AppHandle,
    state: State<'_, LaunchState>,
    instance_id: String,
) -> Result<Vec<InstalledMod>, String> {
    let (instance, directory) = selected_mods(&app, &instance_id)?;
    if let Ok(_permit) = state.0.try_lock() {
        managed_mods::migrate(&directory)
            .map_err(|error| format!("Could not migrate legacy mod filenames: {error}"))?;
        if let Err(error) = ensure_solace_hud(&app, &instance, &directory) {
            eprintln!("[Solace] Warning: could not update Solace HUD for {instance_id}: {error}");
        }
    }
    read_mods(&directory).map_err(|error| format!("Could not read the mods folder: {error}"))
}

#[tauri::command]
pub fn toggle_mod_status(
    app: AppHandle,
    state: State<'_, LaunchState>,
    instance_id: String,
    filename: String,
) -> Result<(), String> {
    let _permit = state
        .0
        .try_lock()
        .map_err(|_| "Close Minecraft before changing mods.")?;
    let (_, directory) = selected_mods(&app, &instance_id)?;
    toggle_mod(&directory, &filename)
}

#[tauri::command]
pub fn delete_mod(
    app: AppHandle,
    state: State<'_, LaunchState>,
    instance_id: String,
    filename: String,
) -> Result<(), String> {
    let _permit = state
        .0
        .try_lock()
        .map_err(|_| "Close Minecraft before deleting mods.")?;
    let (_, directory) = selected_mods(&app, &instance_id)?;
    remove_mod(&directory, &filename)
}

#[tauri::command]
pub fn open_mods_folder(app: AppHandle, instance_id: String) -> Result<(), String> {
    let (_, directory) = selected_mods(&app, &instance_id)?;
    opener::open(directory).map_err(|error| format!("Could not open the mods folder: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_mods_in_the_selected_instance() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("fabric-1.21.1-1");
        let other = root.path().join("fabric-1.21.1-2");
        fs::create_dir(&current).unwrap();
        fs::create_dir(&other).unwrap();
        let current = instance_mods_directory(&current).unwrap();
        let other = instance_mods_directory(&other).unwrap();
        fs::write(current.join("sodium-fabric.jar"), b"mod").unwrap();
        managed_mods::record(&current, "sodium", "sodium-fabric.jar").unwrap();
        fs::write(current.join("notes.txt"), b"ignore").unwrap();
        assert!(read_mods(&other).unwrap().is_empty());
        let files = read_mods(&current).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].filename, "sodium-fabric.jar");
        assert_eq!(files[0].size, 3);
        assert!(files[0].enabled);

        toggle_mod(&current, "sodium-fabric.jar").unwrap();
        assert!(!read_mods(&current).unwrap()[0].enabled);
        assert!(current.join("sodium-fabric.jar.disabled").is_file());
        toggle_mod(&current, "sodium-fabric.jar.disabled").unwrap();
        remove_mod(&current, "sodium-fabric.jar").unwrap();
        assert!(current.join(".sodium.jar.removed").is_file());
        assert!(read_mods(&current).unwrap().is_empty());
        assert!(remove_mod(&current, "../sodium-fabric.jar").is_err());
    }

    #[test]
    fn replaces_the_old_hud_and_preserves_its_disabled_status() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("bundled.jar");
        fs::write(&source, b"Solace HUD").unwrap();
        let directory = root.path().join("mods");
        fs::create_dir(&directory).unwrap();
        let legacy_enabled = directory.join(LEGACY_HUD_FILENAME);
        let legacy_disabled = directory.join(format!("{LEGACY_HUD_FILENAME}{DISABLED}"));
        fs::write(&legacy_enabled, b"old build").unwrap();
        fs::write(&legacy_disabled, b"old disabled build").unwrap();
        fs::write(directory.join(SOLACE_HUD_FILENAME), b"enabled copy").unwrap();
        assert!(remove_mod(&directory, LEGACY_HUD_FILENAME).is_err());

        update_solace_hud(&source, &directory).unwrap();

        assert!(!legacy_enabled.exists());
        assert!(!legacy_disabled.exists());
        assert!(!directory.join(SOLACE_HUD_FILENAME).exists());
        assert_eq!(
            fs::read(directory.join(format!("{SOLACE_HUD_FILENAME}{DISABLED}"))).unwrap(),
            b"Solace HUD",
        );
        let installed = read_mods(&directory).unwrap();
        assert_eq!(installed.len(), 1);
        assert!(installed[0].system);
        assert!(!installed[0].enabled);
        let backups: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".solace-hud-backup-")
            })
            .collect();
        assert_eq!(backups.len(), 3);
    }

    #[test]
    fn chooses_exact_fabric_resources_and_checks_embedded_minecraft_version() {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR"));
        for version in ["1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1", "1.21.2", "1.21.3",
            "1.21.4", "1.21.5", "1.21.6", "1.21.7", "1.21.8", "1.21.9", "1.21.10", "1.21.11"] {
            let resource = hud_resource(Loader::Fabric, version).unwrap();
            assert_eq!(resource, format!("resources/hud/solacehud-{version}.jar"));
            validate_hud(&resources.join(&resource), version).unwrap();
            assert!(validate_hud(&resources.join(&resource), "1.20.3").is_err());
            for loader in [Loader::Vanilla, Loader::NeoForge, Loader::Forge] {
                assert!(hud_resource(loader, version).is_none());
            }
        }
        assert!(hud_resource(Loader::Fabric, "1.20.3").is_none());
        assert!(hud_resource(Loader::Fabric, "../1.21.1").is_none());
    }

    #[test]
    fn missing_exact_build_archives_stale_enabled_hud_and_keeps_disabled_preference() {
        let root = tempfile::tempdir().unwrap();
        let directory = instance_mods_directory(root.path()).unwrap();
        let enabled = directory.join(SOLACE_HUD_FILENAME);
        let disabled = directory.join(format!("{LEGACY_HUD_FILENAME}{DISABLED}"));
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/hud/solacehud-1.21.1.jar");
        fs::copy(&source, &enabled).unwrap();
        fs::write(&disabled, b"old disabled build").unwrap();
        fs::write(directory.join("unrelated.jar"), b"user mod").unwrap();

        reconcile_unbundled_hud(&directory, "1.21.3").unwrap();
        write_hud_warning(&directory, "No HUD build for Minecraft 1.21.3").unwrap();

        assert!(!enabled.exists());
        assert!(disabled.is_file());
        assert!(directory.join("unrelated.jar").is_file());
        assert!(fs::read_to_string(root.path().join(HUD_LOG_FILENAME))
            .unwrap()
            .contains("No HUD build for Minecraft 1.21.3"));
        let archived = fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path().join(SOLACE_HUD_FILENAME))
            .find(|candidate| candidate.is_file())
            .unwrap();
        assert_eq!(fs::read(archived).unwrap(), fs::read(source).unwrap());
    }

    #[test]
    fn updates_solace_hud_without_changing_its_enabled_state() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("solacehud-0.1.0.jar");
        let directory = root.path().join("mods");
        fs::create_dir(&directory).unwrap();
        let enabled = directory.join(SOLACE_HUD_FILENAME);
        let disabled = directory.join("solacehud.jar.disabled");

        fs::write(&source, b"first build").unwrap();
        update_solace_hud(&source, &directory).unwrap();
        assert_eq!(fs::read(&enabled).unwrap(), b"first build");
        fs::write(&source, b"second build").unwrap();
        update_solace_hud(&source, &directory).unwrap();
        assert_eq!(fs::read(&enabled).unwrap(), b"second build");
        assert!(remove_mod(&directory, SOLACE_HUD_FILENAME).is_err());

        toggle_mod(&directory, SOLACE_HUD_FILENAME).unwrap();
        fs::write(&source, b"third build").unwrap();
        fs::write(&enabled, b"duplicate enabled copy").unwrap();
        update_solace_hud(&source, &directory).unwrap();
        assert!(!enabled.exists());
        assert_eq!(fs::read(&disabled).unwrap(), b"third build");
        assert!(remove_mod(&directory, "solacehud.jar.disabled").is_err());

        fs::remove_file(&source).unwrap();
        assert_eq!(
            update_solace_hud(&source, &directory).unwrap_err().kind(),
            ErrorKind::NotFound,
        );
        toggle_mod(&directory, "solacehud.jar.disabled").unwrap();
        assert_eq!(fs::read(&enabled).unwrap(), b"third build");
    }
}
