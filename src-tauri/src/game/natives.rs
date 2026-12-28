use std::{
    collections::BTreeMap,
    fs, io,
    path::{Component, Path, PathBuf},
};

use mc_launcher_core::{
    compatibility::{apply_compatibility, CompatibilityPolicy},
    core::version::VersionJson,
    install::natives::extract_natives_for_platform,
    platform::Platform,
    LauncherError,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::file_io as files;

use super::{download, instances};

const MANIFEST: &str = ".solace-native-files.json";

#[derive(Deserialize, Eq, PartialEq, Serialize)]
struct FileHash {
    bytes: u64,
    sha256: String,
}

type Manifest = BTreeMap<PathBuf, FileHash>;

pub(super) fn prepare(
    version: &VersionJson,
    minecraft: &Path,
    instance: &Path,
) -> Result<PathBuf, download::Error> {
    let platform = Platform::current();
    let patched = apply_compatibility(version, platform, CompatibilityPolicy::Auto);
    let libraries = &patched.version.libraries;
    let mut description = serde_json::to_value(libraries)?;
    description.sort_all_objects();
    let mut hash = Sha256::new();
    hash.update(format!("solace-natives-v1:{platform:?}:"));
    hash.update(serde_json::to_vec(&description)?);
    let key = format!("{:x}", hash.finalize());
    let prefix = format!("{}-", &key[..24]);

    let directory = instances::content_directory(instance, "natives")?;
    let root = fs::canonicalize(&directory)?;
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&prefix)
            && entry.file_type()?.is_dir()
            && fs::canonicalize(entry.path())? == root.join(entry.file_name())
            && valid_cache(&entry.path())?
        {
            return Ok(entry.path());
        }
    }

    // The library extractor uses a version directory beneath the shared root.
    // Give it a fresh staging ID so it never truncates a DLL held by a JVM.
    let versions = minecraft.join("versions");
    files::create_dir_all(&versions)?;
    let stage = files::retry(&versions, "stage Minecraft natives in", || {
        tempfile::Builder::new().prefix(".solace-natives-").tempdir_in(&versions)
    })?;
    let id = stage.path().file_name().and_then(|name| name.to_str())
        .ok_or("Native staging path has no version directory")?;
    let extracted = files::retry(stage.path(), "extract Minecraft natives into", || {
        extract_natives_for_platform(libraries, minecraft, id, platform).map_err(|error| match error {
            LauncherError::Io { source } => source,
            LauncherError::Zip { source: zip::result::ZipError::Io(source) } => source,
            error => io::Error::other(error),
        })
    })?;
    let mut manifest = Manifest::new();
    collect_hashes(&extracted, &extracted, &mut manifest)?;
    files::write_atomic(&extracted.join(MANIFEST), &serde_json::to_vec(&manifest)?)?;

    // Publish a new generation. A corrupt old cache can be bypassed even if a
    // previous game still holds some of its library files.
    let suffix = id.strip_prefix(".solace-natives-").unwrap_or(id);
    let destination = directory.join(format!("{prefix}{suffix}"));
    files::rename(&extracted, &destination)?;
    Ok(destination)
}

fn file_hash(path: &Path) -> io::Result<FileHash> {
    files::retry(path, "verify native library", || {
        let mut hash = Sha256::new();
        let bytes = io::copy(&mut fs::File::open(path)?, &mut hash)?;
        Ok(FileHash { bytes, sha256: format!("{:x}", hash.finalize()) })
    })
}

fn collect_hashes(root: &Path, directory: &Path, manifest: &mut Manifest) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_hashes(root, &path, manifest)?;
        } else if kind.is_file() {
            let relative = path.strip_prefix(root).map_err(io::Error::other)?;
            manifest.insert(relative.to_path_buf(), file_hash(&path)?);
        } else {
            return Err(io::Error::other("Native archive contains an unexpected file type"));
        }
    }
    Ok(())
}

fn valid_cache(directory: &Path) -> io::Result<bool> {
    let manifest = match files::read(directory.join(MANIFEST)) {
        Ok(bytes) => serde_json::from_slice::<Manifest>(&bytes).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let Some(manifest) = manifest else { return Ok(false) };
    let root = fs::canonicalize(directory)?;
    for (relative, expected) in manifest {
        if relative.as_os_str().is_empty() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
            return Ok(false);
        }
        let path = directory.join(&relative);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && meta.len() == expected.bytes => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        if fs::canonicalize(&path)? != root.join(relative) || file_hash(&path)? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_version_instances_get_separate_natives_and_reuse_verified_files() {
        use std::io::Write;
        use zip::{write::SimpleFileOptions, ZipWriter};

        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("minecraft");
        let library = shared.join("libraries/example/native.jar");
        fs::create_dir_all(library.parent().unwrap()).unwrap();
        let mut archive = ZipWriter::new(fs::File::create(&library).unwrap());
        archive.start_file("native.dll", SimpleFileOptions::default()).unwrap();
        archive.write_all(b"immutable native library").unwrap();
        archive.finish().unwrap();

        let platform = Platform::current();
        let classifier = format!("natives-{}", platform.minecraft_os_name());
        let metadata = serde_json::json!({
            "id": "test-version",
            "libraries": [{
                "name": "example:native:1",
                "natives": { (platform.minecraft_os_name()): &classifier },
                "downloads": { "classifiers": { (&classifier): {
                    "path": "example/native.jar", "sha1": "test", "size": 1, "url": "https://example.invalid"
                } } }
            }]
        });
        let version: VersionJson = serde_json::from_value(metadata).unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();

        let shared_old = shared.join("versions/test-version/natives");
        fs::create_dir_all(&shared_old).unwrap();
        fs::write(shared_old.join("native.dll"), b"already used by first Java process").unwrap();
        let first_cache = prepare(&version, &shared, &first).unwrap();
        let second_cache = prepare(&version, &shared, &second).unwrap();
        assert!(first_cache.starts_with(&first) && second_cache.starts_with(&second));
        assert_eq!(fs::read(first_cache.join("native.dll")).unwrap(), b"immutable native library");
        assert_eq!(prepare(&version, &shared, &first).unwrap(), first_cache);
        assert_eq!(fs::read(shared_old.join("native.dll")).unwrap(), b"already used by first Java process");

        fs::write(first_cache.join("native.dll"), b"bad").unwrap();
        let repaired = prepare(&version, &shared, &first).unwrap();
        assert_ne!(repaired, first_cache);
        assert_eq!(fs::read(repaired.join("native.dll")).unwrap(), b"immutable native library");
    }
}
