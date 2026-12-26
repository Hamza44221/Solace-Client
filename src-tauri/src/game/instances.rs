use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use super::{
    mods,
    versions::{release_number, CatalogState, Loader},
    LaunchState, DEFAULT_VERSION,
};

const REGISTRY: &str = "instances.json";
const LAST_PLAYED: &str = "last-played-instance";
const PENDING_DELETIONS: &str = ".pending-deletions";
const LEGACY_LOADERS: [Loader; 3] = [Loader::Vanilla, Loader::Forge, Loader::NeoForge];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Instance {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) loader: Loader,
    #[serde(default)]
    icon: InstanceIcon,
    #[serde(default, rename = "playtimeSeconds")]
    playtime_seconds: u64,
    #[serde(default, rename = "javaPath", skip_serializing_if = "Option::is_none")]
    pub(super) java_path: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceIcon {
    #[default]
    Default,
    Grass,
    Diamond,
    Sword,
    Creeper,
}

pub(super) fn app_directory(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|error| format!("Could not find the Solace app data folder: {error}"))
}

pub fn initialize(app: &AppHandle) -> Result<(), String> {
    let root = app_directory(app)?;
    initialize_registry(&root)
        .map_err(|error| format!("Could not initialize Minecraft instances: {error}"))?;
    if !super::java_is_running() {
        migrate_mod_filenames(&root);
    }
    Ok(())
}

fn migrate_mod_filenames(root: &Path) {
    let instances = match read_instances(root) {
        Ok(instances) => instances,
        Err(error) => {
            eprintln!("[Solace] Could not read instances for mod filename migration: {error}");
            return;
        }
    };
    for instance in instances {
        let result = (|| {
            let game_dir = game_directory(root, &instance)?;
            if game_dir.join("mods").symlink_metadata().is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
                return Ok(());
            }
            let directory = mods::instance_mods_directory(&game_dir)?;
            super::managed_mods::migrate(&directory).map_err(|error| error.to_string())
        })();
        if let Err(error) = result {
            eprintln!("[Solace] Could not migrate mod filenames for {}: {error}", instance.id);
        }
    }
}

#[tauri::command]
pub fn get_instances(app: AppHandle) -> Result<Vec<Instance>, String> {
    read_instances(&app_directory(&app)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstanceFolder {
    Instance,
    Mods,
    Logs,
    CrashReports,
    Screenshots,
    Config,
}

impl InstanceFolder {
    fn subfolder(self) -> Option<&'static str> {
        match self {
            Self::Instance => None,
            Self::Mods => Some("mods"),
            Self::Logs => Some("logs"),
            Self::CrashReports => Some("crash-reports"),
            Self::Screenshots => Some("screenshots"),
            Self::Config => Some("config"),
        }
    }
}

#[tauri::command]
pub async fn open_instance_folder(app: AppHandle, instance_id: String, folder: InstanceFolder) -> Result<(), String> {
    let root = app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let instance = lookup(&root, &instance_id)?;
        let directory = game_directory(&root, &instance)?;
        let path = match folder.subfolder() {
            Some(name) => content_directory(&directory, name)?,
            None => directory,
        };
        opener::open(&path).map_err(|error| format!("Could not open {}: {error}", path.display()))
    }).await.map_err(|error| format!("Opening the instance folder was interrupted: {error}"))?
}

#[tauri::command]
pub fn get_instance_path(app: AppHandle, instance_id: String) -> Result<PathBuf, String> {
    let root = app_directory(&app)?;
    game_directory(&root, &lookup(&root, &instance_id)?)
}

#[tauri::command]
pub fn get_last_played_instance(app: AppHandle) -> Result<Option<String>, String> {
    read_last_played(&app_directory(&app)?)
        .map_err(|error| format!("Could not read the last played instance: {error}"))
}

fn read_last_played(root: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(root.join(LAST_PLAYED)) {
        Ok(id) => Ok(Some(id)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn save_last_played(root: &Path, id: &str) -> io::Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(root)?;
    temporary.write_all(id.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(root.join(LAST_PLAYED))
        .map_err(|error| error.error)?;
    Ok(())
}

#[tauri::command]
pub async fn create_instance(
    app: AppHandle,
    catalog: State<'_, CatalogState>,
    name: String,
    version: String,
    loader: Loader,
    icon: Option<InstanceIcon>,
    fast_renderer: Option<bool>,
) -> Result<Instance, String> {
    catalog.validate_selection(&version, loader).await?;
    let root = app_directory(&app)?;
    let creation_root = root.clone();
    let creation_app = app.clone();
    let instance = tauri::async_runtime::spawn_blocking(move || {
        create(
            &creation_root,
            &name,
            &version,
            loader,
            icon.unwrap_or_default(),
            |instance, directory| mods::ensure_solace_hud(&creation_app, instance, directory).map(|_| ()),
        )
    })
    .await
    .map_err(|error| format!("Instance creation was interrupted: {error}"))?
    .map_err(|error| format!("Could not create the Minecraft instance: {error}"))?;
    if !fast_renderer.unwrap_or(false) && mods::has_bundled_hud(&app, instance.loader, &instance.version) {
        let result = async {
            let directory = mods::instance_mods_directory(&game_directory(&root, &instance)?)?;
            super::performance_mods::ensure_fabric_api(&directory, &instance.version).await
        }.await;
        if let Err(error) = result {
            eprintln!("[Solace] {}: could not prepare Fabric API: {error}. Solace will retry at launch.", instance.id);
        }
    }
    Ok(instance)
}

#[tauri::command]
pub async fn update_instance(
    app: AppHandle,
    id: String,
    new_name: String,
    icon: Option<InstanceIcon>,
    java_path: Option<String>,
) -> Result<Instance, String> {
    let root = app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || update(&root, &id, &new_name, icon, java_path))
        .await
        .map_err(|error| format!("Instance update was interrupted: {error}"))?
        .map_err(|error| format!("Could not update the instance: {error}"))
}

#[tauri::command]
pub async fn duplicate_instance(
    app: AppHandle,
    state: State<'_, LaunchState>,
    id: String,
) -> Result<Instance, String> {
    let permit = Arc::clone(&state.0).try_lock_owned().map_err(|_| {
        "Wait for the current operation or close Minecraft before duplicating an instance."
    })?;
    let root = app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        duplicate(&root, &id)
    })
    .await
    .map_err(|error| format!("Instance duplication was interrupted: {error}"))?
    .map_err(|error| format!("Could not duplicate the instance: {error}"))
}

#[tauri::command]
pub async fn delete_instance(
    app: AppHandle,
    state: State<'_, LaunchState>,
    id: String,
) -> Result<Option<String>, String> {
    let permit = Arc::clone(&state.0).try_lock_owned().map_err(|_| {
        "Wait for the current operation or close Minecraft before deleting an instance."
    })?;
    let root = app_directory(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        delete(&root, &id)
    })
    .await
    .map_err(|error| format!("Instance deletion was interrupted: {error}"))?
    .map_err(|error| format!("Could not delete the instance: {error}"))
}

pub(super) fn read_instances(root: &Path) -> Result<Vec<Instance>, String> {
    read_registry(root).map_err(|error| format!("Could not read Solace's instances: {error}"))
}

pub(super) fn lookup(root: &Path, id: &str) -> Result<Instance, String> {
    read_instances(root)?
        .into_iter()
        .find(|instance| instance.id == id)
        .ok_or_else(|| "Select an existing Minecraft instance.".into())
}

pub(super) fn game_directory(root: &Path, instance: &Instance) -> Result<PathBuf, String> {
    let parent = root.join("instances");
    let path = parent.join(&instance.id);
    let expected_parent = fs::canonicalize(root)
        .map_err(|error| error.to_string())?
        .join("instances");
    if fs::canonicalize(&parent).map_err(|error| error.to_string())? != expected_parent
        || fs::canonicalize(&path)
            .map_err(|error| format!("Could not access the instance folder: {error}"))?
            != expected_parent.join(&instance.id)
    {
        return Err("The game folder must be inside its Solace instance.".into());
    }
    Ok(path)
}

pub(super) fn content_directory(game_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let directory = game_dir.join(name);
    let folder_error = |error| format!("Could not prepare the instance {name} folder: {error}");
    match fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(folder_error(error)),
    }
    if fs::canonicalize(&directory).map_err(folder_error)?
        != fs::canonicalize(game_dir).map_err(folder_error)?.join(name)
    {
        return Err(format!(
            "The {name} folder must be inside its Minecraft instance."
        ));
    }
    Ok(directory)
}

fn registry_lock(root: &Path) -> io::Result<File> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".instances.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn read_registry(root: &Path) -> io::Result<Vec<Instance>> {
    let instances: Vec<Instance> =
        serde_json::from_reader(BufReader::new(File::open(root.join(REGISTRY))?))?;
    let mut ids = HashSet::new();
    for instance in &instances {
        let prefix = format!("{}-{}-", instance.loader.directory(), instance.version);
        let valid_suffix = instance.id.strip_prefix(&prefix).is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        });
        if release_number(&instance.version).is_none() || !valid_suffix || !ids.insert(&instance.id)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "instances.json contains an invalid or duplicate instance ID",
            ));
        }
    }
    Ok(instances)
}

fn write_registry(root: &Path, instances: &[Instance]) -> io::Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), instances)?;
    temporary.write_all(b"\n")?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(root.join(REGISTRY))
        .map_err(|error| error.error)?;
    Ok(())
}

fn make_instance(name: &str, version: &str, loader: Loader, number: u32) -> Instance {
    let name = name.trim();
    Instance {
        id: format!("{}-{version}-{number}", loader.directory()),
        name: if name.is_empty() {
            format!("{} {version}", loader.label())
        } else {
            name.into()
        },
        version: version.into(),
        loader,
        icon: InstanceIcon::Default,
        playtime_seconds: 0,
        java_path: None,
    }
}

fn duplicate(root: &Path, id: &str) -> io::Result<Instance> {
    let _lock = registry_lock(root)?;
    let parent = instances_directory(root)?;
    let mut instances = read_registry(root)?;
    let source = instances.iter().find(|instance| instance.id == id).ok_or_else(instance_not_found)?;
    let source_dir = checked_directory(&parent, id)?.ok_or_else(instance_not_found)?;
    let name = format!("{} (Copy)", source.name);
    let mut available = None;
    for number in 1..=u32::MAX {
        let candidate = make_instance(&name, &source.version, source.loader, number);
        if instances.iter().any(|entry| entry.id == candidate.id)
            || parent.join(&candidate.id).try_exists()?
            || parent.join(PENDING_DELETIONS).join(&candidate.id).try_exists()?
        {
            continue;
        }
        available = Some(candidate);
        break;
    }
    let mut copy = available.ok_or_else(|| io::Error::other("No available instance IDs"))?;
    copy.icon = source.icon;
    copy.java_path.clone_from(&source.java_path);

    let staging = tempfile::tempdir_in(&parent)?;
    copy_contents(&source_dir, staging.path(), &["logs", "crash-reports", super::GAME_LOG, "session.lock"])?;
    fs::create_dir_all(staging.path().join("mods"))?;
    let destination = parent.join(&copy.id);
    fs::rename(staging.path(), &destination)?;
    instances.push(copy.clone());
    if let Err(error) = write_registry(root, &instances) {
        if let Err(cleanup) = fs::rename(&destination, staging.path()) {
            return Err(io::Error::other(format!("{error}. Could not remove the unregistered copy: {cleanup}")));
        }
        return Err(error);
    }
    Ok(copy)
}

pub(super) fn add_playtime(root: &Path, id: &str, seconds: u64) -> io::Result<u64> {
    let _lock = registry_lock(root)?;
    let mut instances = read_registry(root)?;
    let instance = instances.iter_mut().find(|instance| instance.id == id).ok_or_else(instance_not_found)?;
    instance.playtime_seconds = instance.playtime_seconds.saturating_add(seconds);
    let total = instance.playtime_seconds;
    write_registry(root, &instances)?;
    Ok(total)
}

fn create(
    root: &Path,
    name: &str,
    version: &str,
    loader: Loader,
    icon: InstanceIcon,
    prepare_mods: impl FnOnce(&Instance, &Path) -> io::Result<()>,
) -> io::Result<Instance> {
    let _lock = registry_lock(root)?;
    let parent = instances_directory(root)?;
    let mut instances = read_registry(root)?;
    for number in 1..=u32::MAX {
        let mut instance = make_instance(name, version, loader, number);
        if instances.iter().any(|entry| entry.id == instance.id)
            || parent
                .join(PENDING_DELETIONS)
                .join(&instance.id)
                .try_exists()?
        {
            continue;
        }
        let destination = parent.join(&instance.id);
        match fs::create_dir(&destination) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        instance.icon = icon;
        instances.push(instance.clone());
        let mods_dir = destination.join("mods");
        if let Err(error) = fs::create_dir(&mods_dir)
            .and_then(|_| prepare_mods(&instance, &mods_dir))
            .and_then(|_| write_registry(root, &instances))
        {
            let _ = fs::remove_file(mods_dir.join(mods::SOLACE_HUD_FILENAME));
            let _ = fs::remove_file(destination.join(mods::HUD_LOG_FILENAME));
            let _ = fs::remove_dir(&mods_dir);
            let _ = fs::remove_dir(&destination);
            return Err(error);
        }
        return Ok(instance);
    }
    Err(io::Error::other("No available instance IDs"))
}

fn update(
    root: &Path,
    id: &str,
    new_name: &str,
    icon: Option<InstanceIcon>,
    java_path: Option<String>,
) -> io::Result<Instance> {
    let name = new_name.trim();
    if name.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter an instance name.",
        ));
    }
    let _lock = registry_lock(root)?;
    let mut instances = read_registry(root)?;
    let instance = instances
        .iter_mut()
        .find(|entry| entry.id == id)
        .ok_or_else(instance_not_found)?;
    name.clone_into(&mut instance.name);
    if let Some(icon) = icon {
        instance.icon = icon;
    }
    if let Some(path) = java_path {
        instance.java_path = if path.trim().is_empty() {
            None
        } else {
            super::java::custom_path(&path).map_err(io::Error::other)?;
            Some(path.trim().to_owned())
        };
    }
    let updated = instance.clone();
    write_registry(root, &instances)?;
    Ok(updated)
}

fn instance_not_found() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "Select an existing Minecraft instance.",
    )
}

fn checked_directory(parent: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let path = parent.join(name);
    match fs::symlink_metadata(&path) {
        Ok(metadata)
            if metadata.is_dir()
                && fs::canonicalize(&path)? == fs::canonicalize(parent)?.join(name) =>
        {
            Ok(Some(path))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::other(
            "The instance directory points outside its Solace folder.",
        )),
    }
}

fn delete(root: &Path, id: &str) -> io::Result<Option<String>> {
    let _lock = registry_lock(root)?;
    let mut instances = read_registry(root)?;
    let index = instances
        .iter()
        .position(|entry| entry.id == id)
        .ok_or_else(instance_not_found)?;
    let parent = instances_directory(root)?;
    let mut staged = None;
    if let Some(folder) = checked_directory(&parent, id)? {
        let pending = parent.join(PENDING_DELETIONS);
        match fs::create_dir(&pending) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let pending =
            checked_directory(&parent, PENDING_DELETIONS)?.ok_or_else(instance_not_found)?;
        let destination = pending.join(id);
        fs::rename(&folder, &destination)?;
        staged = Some((folder, pending, destination));
    } else if let Some(pending) = checked_directory(&parent, PENDING_DELETIONS)? {
        // A previous attempt may have stopped after moving the folder.
        if let Some(destination) = checked_directory(&pending, id)? {
            staged = Some((parent.join(id), pending, destination));
        }
    }

    instances.remove(index);
    if let Err(error) = write_registry(root, &instances) {
        if let Some((folder, _, destination)) = staged {
            if let Err(restore) = fs::rename(destination, folder) {
                return Err(io::Error::other(format!(
                    "{error}. Solace could not restore the staged folder: {restore}"
                )));
            }
        }
        return Err(error);
    }
    if matches!(read_last_played(root), Ok(Some(last)) if last == id) {
        if let Err(error) = fs::remove_file(root.join(LAST_PLAYED)) {
            eprintln!("[Solace] Could not clear the last played instance {id}: {error}");
        }
    }
    Ok(staged.and_then(|(_, pending, destination)| {
        purge_staged(&pending, id).err().map(|error| {
            format!(
                "Instance removed. Solace will retry deleting {} on restart: {error}",
                destination.display()
            )
        })
    }))
}

fn purge_staged(pending: &Path, id: &str) -> io::Result<()> {
    if let Some(path) = checked_directory(pending, id)? {
        fs::remove_dir_all(path)?;
    }
    Ok(())
}

fn recover_deletions(parent: &Path, instances: &[Instance]) -> io::Result<()> {
    let Some(pending) = checked_directory(parent, PENDING_DELETIONS)? else {
        return Ok(());
    };
    for entry in fs::read_dir(&pending)? {
        let entry = entry?;
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        if instances.iter().any(|entry| entry.id == id) {
            if let Some(folder) = checked_directory(&pending, &id)? {
                fs::rename(folder, parent.join(&id))?;
            }
        } else if let Err(error) = purge_staged(&pending, &id) {
            eprintln!(
                "[Solace] Could not finish deleting {}: {error}",
                entry.path().display()
            );
        }
    }
    Ok(())
}

fn instances_directory(root: &Path) -> io::Result<PathBuf> {
    let path = root.join("instances");
    fs::create_dir_all(&path)?;
    if fs::canonicalize(&path)? != fs::canonicalize(root)?.join("instances") {
        return Err(io::Error::other(
            "The instances folder must be inside the Solace app data folder",
        ));
    }
    Ok(path)
}

fn initialize_registry(root: &Path) -> io::Result<()> {
    let _lock = registry_lock(root)?;
    let parent = instances_directory(root)?;
    if root.join(REGISTRY).try_exists()? {
        return recover_deletions(&parent, &read_registry(root)?);
    }

    let legacy = root.join("minecraft");
    let legacy_instances = legacy.join("instances");
    let old_default_mods = legacy_instances.join(DEFAULT_VERSION).join("mods");
    let original_mods = if old_default_mods.is_dir() {
        old_default_mods
    } else {
        legacy.join("mods")
    };
    let mut instances = vec![make_instance("", DEFAULT_VERSION, Loader::Fabric, 1)];
    stage_instance(&parent, &instances[0], |stage| {
        copy_contents(
            &legacy,
            stage,
            &[
                "assets",
                "libraries",
                "versions",
                "installers",
                "instances",
                "launcher_profiles.json",
                "mods",
                ".fabric",
            ],
        )?;
        copy_contents(&original_mods, &stage.join("mods"), &[])
    })?;

    for entry in directory_entries(&legacy_instances)?.into_iter().flatten() {
        let entry = entry?;
        let Some(version) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|name| release_number(name).is_some())
        else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let old = entry.path();
        let loader_dirs = LEGACY_LOADERS.map(Loader::directory);
        if version != DEFAULT_VERSION
            && fs::read_dir(&old)?.any(|entry| {
                entry.map_or(true, |entry| {
                    !loader_dirs
                        .iter()
                        .any(|loader| entry.file_name() == *loader)
                })
            })
        {
            let instance = make_instance("", &version, Loader::Fabric, 1);
            stage_instance(&parent, &instance, |stage| {
                copy_contents(&old, stage, &loader_dirs)
            })?;
            instances.push(instance);
        }
        for loader in LEGACY_LOADERS {
            let source = old.join(loader.directory());
            if source.is_dir() {
                let instance = make_instance("", &version, loader, 1);
                stage_instance(&parent, &instance, |stage| {
                    copy_contents(&source, stage, &[])
                })?;
                instances.push(instance);
            }
        }
    }
    write_registry(root, &instances)
}

fn stage_instance(
    parent: &Path,
    instance: &Instance,
    populate: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let destination = parent.join(&instance.id);
    if destination.try_exists()? {
        // A prior attempt may have finished copying before it wrote the registry.
        return Ok(());
    }
    let staging = tempfile::tempdir_in(parent)?;
    fs::create_dir(staging.path().join("mods"))?;
    populate(staging.path())?;
    fs::rename(staging.path(), destination)
}

fn directory_entries(path: &Path) -> io::Result<Option<fs::ReadDir>> {
    match fs::read_dir(path) {
        Ok(entries) => Ok(Some(entries)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn copy_contents(source: &Path, destination: &Path, excluded: &[&str]) -> io::Result<()> {
    let Some(entries) = directory_entries(source)? else { return Ok(()) };
    let source_root = fs::canonicalize(source)?;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if excluded.iter().any(|excluded| name == *excluded) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() || fs::canonicalize(entry.path())? != source_root.join(&name) {
            continue;
        }
        let target = destination.join(name);
        if file_type.is_dir() {
            fs::create_dir_all(&target)?;
            copy_contents(&entry.path(), &target, &[])?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_instance_files_and_tracks_playtime_independently() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        initialize_registry(root).unwrap();
        let first = create(root, "Survival", "1.21.1", Loader::Fabric, InstanceIcon::Grass, |_, _| Ok(())).unwrap();
        let original = root.join("instances").join(&first.id);
        fs::create_dir_all(original.join("saves").join("World")).unwrap();
        fs::write(original.join("saves").join("World").join("level.dat"), "world").unwrap();
        fs::write(original.join("mods").join("sample.jar"), "mod").unwrap();
        fs::create_dir(original.join("config")).unwrap();
        fs::write(original.join("config").join("fabric.json"), "{}").unwrap();
        fs::write(original.join(super::super::GAME_LOG), "stale").unwrap();
        assert_eq!(add_playtime(root, &first.id, 3600).unwrap(), 3600);
        assert_eq!(add_playtime(root, &first.id, 120).unwrap(), 3720);
        let copy = duplicate(root, &first.id).unwrap();
        assert_ne!(copy.id, first.id);
        assert_eq!(copy.name, "Survival (Copy)");
        assert_eq!(copy.icon, first.icon);
        assert_eq!(copy.playtime_seconds, 0);
        let copied = root.join("instances").join(&copy.id);
        for name in ["saves/World/level.dat", "mods/sample.jar", "config/fabric.json"] {
            assert_eq!(fs::read(copied.join(name)).unwrap(), fs::read(original.join(name)).unwrap());
        }
        assert!(!copied.join(super::super::GAME_LOG).exists());
        assert_eq!(read_registry(root).unwrap().iter().find(|entry| entry.id == first.id).unwrap().playtime_seconds, 3720);
    }

    #[test]
    fn creates_separate_instances_with_custom_and_default_names() {
        let root = tempfile::tempdir().unwrap();
        initialize_registry(root.path()).unwrap();
        let hud = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/hud/solacehud-1.21.1.jar");
        let install_hud = |_: &Instance, directory: &Path| mods::update_solace_hud(&hud, directory);
        let custom = create(
            root.path(),
            "  PvP  ",
            "1.21.1",
            Loader::Fabric,
            InstanceIcon::Diamond,
            install_hud,
        )
        .unwrap();
        let default = create(
            root.path(),
            "  ",
            "1.21.1",
            Loader::Fabric,
            InstanceIcon::Default,
            install_hud,
        )
        .unwrap();
        assert_eq!(custom.name, "PvP");
        assert_eq!(default.name, "Fabric 1.21.1");
        assert_eq!(custom.id, "fabric-1.21.1-2");
        assert_eq!(default.id, "fabric-1.21.1-3");
        assert_eq!(lookup(root.path(), &custom.id).unwrap().name, "PvP");
        assert_eq!(
            lookup(root.path(), &custom.id).unwrap().icon,
            InstanceIcon::Diamond
        );
        for instance in [custom, default] {
            let installed = game_directory(root.path(), &instance)
                .unwrap()
                .join("mods")
                .join(mods::SOLACE_HUD_FILENAME);
            assert_eq!(fs::read(installed).unwrap(), fs::read(&hud).unwrap());
        }
        assert!(lookup(root.path(), "../minecraft").is_err());
    }

    #[test]
    fn failed_hud_install_leaves_no_new_instance() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        initialize_registry(root).unwrap();
        let initial = fs::read(root.join(REGISTRY)).unwrap();
        let result = create(
            root,
            "PvP",
            "1.21.1",
            Loader::Fabric,
            InstanceIcon::Default,
            |_, directory| mods::update_solace_hud(&root.join("missing.jar"), directory),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(fs::read(root.join(REGISTRY)).unwrap(), initial);
        assert!(!root.join("instances/fabric-1.21.1-2").exists());
    }

    #[test]
    fn renames_without_moving_files_and_deletes_only_the_requested_instance() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        initialize_registry(root).unwrap();
        let default = &read_registry(root).unwrap()[0];
        let custom = create(
            root,
            "PvP",
            "1.21.1",
            Loader::Fabric,
            InstanceIcon::Grass,
            |_, _| Ok(()),
        )
        .unwrap();
        let folder = game_directory(root, &custom).unwrap();
        fs::write(folder.join("mods/example.jar"), b"test mod").unwrap();
        assert!(read_last_played(root).unwrap().is_none());
        save_last_played(root, &default.id).unwrap();
        save_last_played(root, &custom.id).unwrap();

        let renamed = update(
            root,
            &custom.id,
            "  Speed runs  ",
            Some(InstanceIcon::Sword),
            None,
        )
        .unwrap();
        assert_eq!(renamed.id, custom.id);
        assert_eq!(
            read_last_played(root).unwrap().as_deref(),
            Some(custom.id.as_str())
        );
        assert_eq!(lookup(root, &custom.id).unwrap().name, "Speed runs");
        assert_eq!(lookup(root, &custom.id).unwrap().icon, InstanceIcon::Sword);
        assert!(folder.join("mods/example.jar").is_file());
        assert!(update(root, &custom.id, " ", None, None).is_err());
        assert!(delete(root, "../minecraft").is_err());

        assert!(delete(root, &custom.id).unwrap().is_none());
        assert!(read_last_played(root).unwrap().is_none());
        assert!(!folder.exists());
        assert!(content_directory(&folder, "mods").is_err());
        assert!(!folder.exists());
        assert!(lookup(root, &custom.id).is_err());
        assert!(game_directory(root, default).is_ok());
        assert!(delete(root, &default.id).unwrap().is_none());
        initialize_registry(root).unwrap();
        assert!(read_registry(root).unwrap().is_empty());
    }

    #[test]
    fn recovers_an_interruption_on_either_side_of_the_registry_write() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        initialize_registry(root).unwrap();
        let entry = &read_registry(root).unwrap()[0];
        let folder = game_directory(root, entry).unwrap();
        let pending = root.join("instances").join(PENDING_DELETIONS);
        fs::create_dir(&pending).unwrap();
        let staged = pending.join(&entry.id);

        fs::rename(&folder, &staged).unwrap();
        initialize_registry(root).unwrap();
        assert!(folder.is_dir());
        assert!(!staged.exists());

        fs::rename(&folder, &staged).unwrap();
        write_registry(root, &[]).unwrap();
        initialize_registry(root).unwrap();
        assert!(!folder.exists());
        assert!(!staged.exists());
    }

    #[test]
    fn imports_legacy_profiles_without_sharing_the_old_mods_or_game_caches() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join("minecraft");
        for path in [
            "saves",
            "mods",
            "assets",
            "instances/1.21.1/mods",
            "instances/1.20.4/vanilla/saves",
        ] {
            fs::create_dir_all(old.join(path)).unwrap();
        }
        fs::write(old.join("saves/world"), b"world data").unwrap();
        fs::write(old.join("mods/example.jar"), b"old mods").unwrap();
        fs::write(
            old.join("instances/1.21.1/mods/example.jar.disabled"),
            b"managed mods",
        )
        .unwrap();
        fs::write(
            old.join("instances/1.20.4/vanilla/saves/world"),
            b"other world",
        )
        .unwrap();
        initialize_registry(root.path()).unwrap();
        initialize_registry(root.path()).unwrap();

        let default = root.path().join("instances/fabric-1.21.1-1");
        let vanilla = root.path().join("instances/vanilla-1.20.4-1");
        assert_eq!(read_registry(root.path()).unwrap().len(), 2);
        assert!(default.join("saves/world").is_file());
        assert!(default.join("mods/example.jar.disabled").is_file());
        assert!(!default.join("mods/example.jar").exists());
        assert!(!default.join("assets").exists());
        assert!(vanilla.join("saves/world").is_file());
        assert!(vanilla.join("mods").is_dir());
        assert!(old.join("saves/world").is_file());
    }
}
