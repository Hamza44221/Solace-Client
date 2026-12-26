use std::{fs, io, path::Path};

use tauri::{AppHandle, Manager};

const LEGACY_BRAND_DIRECTORY: &str = "Astra";
const LEGACY_DIRECTORY: &str = "com.launcher.minecraftclient";

pub fn prepare(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let paths = app.path();
    let root = paths.app_data_dir()?;
    let data = paths.data_dir()?;
    copy_directory_if_missing(&data.join(LEGACY_BRAND_DIRECTORY), &root).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Could not copy your legacy launcher data to Solace. Close the old launcher and try again. {error}"),
        )
    })?;

    fs::create_dir_all(&root)?;
    copy_directory_if_missing(
        &data.join(LEGACY_DIRECTORY).join("minecraft"),
        &root.join("minecraft"),
    )?;
    #[cfg(windows)]
    copy_directory_if_missing(
        &paths
            .local_data_dir()?
            .join(LEGACY_DIRECTORY)
            .join("EBWebView"),
        &paths.app_local_data_dir()?.join("EBWebView"),
    )?;
    Ok(())
}

fn copy_directory_if_missing(source: &Path, destination: &Path) -> io::Result<()> {
    if destination.try_exists()? || !source.try_exists()? {
        return Ok(());
    }

    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("The data folder has no parent directory."))?;
    let staging = tempfile::Builder::new()
        .prefix(".solace-migration-")
        .tempdir_in(parent)?;
    let staged_data = staging.path().join("data");
    copy_directory(source, &staged_data)?;
    if destination.try_exists()? {
        return Ok(());
    }
    fs::rename(staged_data, destination)
}

fn copy_directory(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let source = entry.path();
        let destination = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_directory(&source, &destination)?;
        } else if file_type.is_file() {
            fs::copy(&source, &destination)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "Cannot migrate the linked or special file {}.",
                    source.display()
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_instances_and_webview_storage_once_without_modifying_the_legacy_directory() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join(LEGACY_BRAND_DIRECTORY);
        let solace = root.path().join("Solace");
        let paths = [
            "instances.json",
            "instances/fabric-1.21.1-1/mods/mod.jar.disabled",
            "EBWebView/Default/Local Storage/leveldb/000003.log",
        ];
        for path in paths {
            let source = legacy.join(path);
            fs::create_dir_all(source.parent().unwrap()).unwrap();
            fs::write(source, path).unwrap();
        }

        copy_directory_if_missing(&legacy, &solace).unwrap();
        for path in paths {
            assert_eq!(fs::read_to_string(legacy.join(path)).unwrap(), path);
            assert_eq!(fs::read_to_string(solace.join(path)).unwrap(), path);
        }

        fs::write(solace.join("instances.json"), "new Solace data").unwrap();
        copy_directory_if_missing(&legacy, &solace).unwrap();
        assert_eq!(
            fs::read_to_string(solace.join("instances.json")).unwrap(),
            "new Solace data"
        );
        assert_eq!(
            fs::read_to_string(legacy.join("instances.json")).unwrap(),
            "instances.json"
        );
    }

    #[test]
    fn a_failed_copy_does_not_leave_a_partial_solace_folder() {
        let root = tempfile::tempdir().unwrap();
        let legacy = root.path().join(LEGACY_BRAND_DIRECTORY);
        let solace = root.path().join("Solace");
        fs::write(&legacy, "not a directory").unwrap();

        assert!(copy_directory_if_missing(&legacy, &solace).is_err());
        assert!(!solace.exists());
        assert_eq!(fs::read_to_string(legacy).unwrap(), "not a directory");
    }
}
