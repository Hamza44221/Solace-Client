use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use mc_launcher_core::{
    compatibility::{apply_compatibility, CompatibilityPolicy},
    core::version::VersionJson,
    install::{
        assets::{asset_index_path, plan_asset_index_download, plan_asset_object_downloads_from_index, AssetIndexJson},
        client::{fetch_vanilla_version, read_version_json, write_version_json},
        loader::{installer_command_args, write_loader_profile, InstallerInvocation},
        natives::extract_natives_for_platform,
        vanilla::plan_vanilla_downloads_for_platform,
    },
    loader::{fabric, forge, neoforge, LoaderKind},
    net::{
        download::{Checksum, DownloadTask},
        http,
    },
    platform::Platform,
    prelude::{InstallRequest, Launcher, LoaderSpec, LoaderVersion, ProgressReporter},
};
use serde::Deserialize;

use super::download::{self, Transfer};

pub(super) fn install(
    launcher: &Launcher,
    request: InstallRequest,
    known_vanilla: Option<VersionJson>,
    java: &Path,
    reporter: &mut dyn ProgressReporter,
) -> Result<String, download::Error> {
    let minecraft = &request.minecraft_version;
    let root = launcher.minecraft_dir();
    let vanilla = match read_version_json(root, minecraft) {
        Ok(version) if version.id.as_deref() == Some(minecraft.as_str()) && version.inherits_from.is_none() => version,
        _ => {
            let version = match known_vanilla {
                Some(version) => version,
                None => fetch_vanilla_version(minecraft)?,
            };
            if version.id.as_deref() != Some(minecraft.as_str()) || version.inherits_from.is_some() {
                return Err(io::Error::other("Mojang returned an unexpected Minecraft profile.").into());
            }
            write_version_json(root, &version)?;
            version
        }
    };
    let profile_id = match &request.loader {
        None => minecraft.clone(),
        Some(LoaderSpec::Fabric { version }) => {
            let version = match version {
                LoaderVersion::Exact(version) => version.clone(),
                _ => {
                    let versions = fabric::list_loader_versions()?;
                    fabric::latest_stable_loader(&versions)?.version.clone()
                }
            };
            let id = format!("fabric-loader-{version}-{minecraft}");
            if launcher.load_version(&id).is_err() {
                let profile = fabric::fetch_profile(minecraft, &version)?;
                if profile.id.as_deref() != Some(id.as_str()) || profile.inherits_from.as_deref() != Some(minecraft.as_str()) {
                    return Err(io::Error::other("Fabric returned an unexpected loader profile.").into());
                }
                write_loader_profile(root, &profile)?;
            }
            id
        }
        Some(LoaderSpec::NeoForge {
            version: LoaderVersion::Exact(version),
        }) => {
            let id = neoforge::neoforge_installed_version_id(minecraft, version);
            if launcher.load_version(&id).is_err() {
                install_files(&vanilla, root, reporter)?;
                let jar = download_installer(
                    root,
                    "neoforge",
                    version,
                    &neoforge::installer_url(version),
                    reporter,
                )?;
                run_loader_installer(root, java, jar, LoaderKind::NeoForge, "NeoForge")?;
            }
            id
        }
        Some(LoaderSpec::Forge {
            version: LoaderVersion::Exact(version),
        }) => {
            if super::versions::catalog_release(minecraft).is_none() {
                let jar = download_installer(root, "forge", version, &forge::installer_url(version), reporter)?;
                install_classic_forge(root, minecraft, version, &jar)?
            } else {
                let id = forge::forge_installed_version_id(version)?;
                if launcher.load_version(&id).is_err() {
                    install_files(&vanilla, root, reporter)?;
                    let jar = download_installer(root, "forge", version, &forge::installer_url(version), reporter)?;
                    run_loader_installer(root, java, jar, LoaderKind::Forge, "Forge")?;
                    let profile = read_version_json(root, &id)?;
                    if profile.id.as_deref() != Some(id.as_str())
                        || profile.inherits_from.as_deref() != Some(minecraft.as_str())
                    {
                        return Err(io::Error::other("Forge installed an unexpected Minecraft profile.").into());
                    }
                }
                id
            }
        }
        _ => {
            return Ok(launcher
                .install_with_progress(request, reporter)?
                .version_id)
        }
    };
    let merged = launcher.load_version(&profile_id)?;
    install_files(&merged, root, reporter)?;
    Ok(profile_id)
}

fn install_files(
    version: &VersionJson,
    root: &Path,
    reporter: &mut dyn ProgressReporter,
) -> Result<(), download::Error> {
    let platform = Platform::current();
    let patched = apply_compatibility(version, platform, CompatibilityPolicy::Auto);
    let version = &patched.version;
    let id = version.id.as_deref().ok_or("Minecraft profile has no ID")?;
    let index_path = version.asset_index.as_ref().map(|index| asset_index_path(root, &index.id));
    download::install(
        plan_asset_index_download(version, root)?.into_iter().map(|task| Transfer {
            size: version.asset_index.as_ref().and_then(|index| u64::try_from(index.size).ok()),
            task,
        }).collect(),
        reporter,
    )?;
    let mut sizes: std::collections::HashMap<_, _> = version.downloads.values()
        .filter_map(|entry| u64::try_from(entry.size).ok().map(|size| (entry.url.as_str(), size))).collect();
    for library in &version.libraries {
        if let Some(downloads) = &library.downloads {
            for artifact in downloads.artifact.iter().chain(downloads.classifiers.values()) {
                if let Ok(size) = u64::try_from(artifact.size) {
                    sizes.insert(&artifact.url, size);
                }
            }
        }
    }
    let plan = plan_vanilla_downloads_for_platform(version, root, platform, CompatibilityPolicy::Disabled)?;
    let mut files: Vec<_> = plan.tasks.into_iter()
        .filter(|task| index_path.as_ref() != Some(&task.destination))
        .map(|task| Transfer { size: sizes.get(task.url.as_str()).copied(), task })
        .collect();
    if let Some(index_path) = index_path {
        let index: AssetIndexJson = serde_json::from_reader(fs::File::open(index_path)?)?;
        let sizes: std::collections::HashMap<_, _> = index.objects.values().map(|entry| (entry.hash.as_str(), entry.size)).collect();
        let plan = plan_asset_object_downloads_from_index(&index, root);
        files.extend(plan.tasks.into_iter().map(|task| {
            let size = match &task.checksum {
                Some(Checksum::Sha1(hash)) => sizes.get(hash.as_str()).and_then(|size| u64::try_from(*size).ok()),
                _ => None,
            };
            Transfer { task, size }
        }));
    }
    // Libraries (including native archives) and assets share a single worker pool.
    download::install(files, reporter)?;
    extract_natives_for_platform(&version.libraries, root, id, platform)?;
    Ok(())
}

fn download_installer(
    root: &Path,
    loader: &str,
    version: &str,
    url: &str,
    reporter: &mut dyn ProgressReporter,
) -> Result<PathBuf, download::Error> {
    if version.is_empty()
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    {
        return Err(io::Error::other("Invalid loader version in provider metadata").into());
    }
    let destination = root
        .join("installers")
        .join(format!("{loader}-{version}.jar"));
    let checksum = http::get_text(&format!("{url}.sha1"))?;
    let checksum = checksum
        .split_whitespace()
        .next()
        .filter(|value| value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| io::Error::other("Invalid loader installer checksum"))?;
    download::install(
        vec![Transfer::from(DownloadTask {
                url: url.into(),
                destination: destination.clone(),
                checksum: Some(Checksum::Sha1(checksum.to_ascii_lowercase())),
                label: format!("{loader} installer {version}"),
        })],
        reporter,
    )?;
    Ok(destination)
}

fn run_loader_installer(root: &Path, java: &Path, installer: PathBuf, loader: LoaderKind, label: &str) -> io::Result<()> {
    // The installer expects a launcher profile file even in a Solace-managed directory.
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("launcher_profiles.json"))
    {
        Ok(mut file) => io::Write::write_all(&mut file, br#"{"profiles":{}}"#)?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let args = installer_command_args(&InstallerInvocation {
        loader,
        java_executable: java.to_path_buf(),
        installer_path: installer,
        minecraft_dir: root.to_path_buf(),
    });
    let mut command = Command::new(java);
    command.args(args).current_dir(root);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let output = command.output()?;
    if !output.status.success() {
        eprintln!(
            "[Solace] {label} installer: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Err(io::Error::other(format!(
            "{label} installer exited with {}. See the terminal output.",
            output.status
        )));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClassicProfile {
    install: ClassicInstall,
    version_info: VersionJson,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClassicInstall {
    file_path: String,
    minecraft: String,
}

fn install_classic_forge(
    root: &Path,
    minecraft: &str,
    version: &str,
    installer: &Path,
) -> Result<String, download::Error> {
    let mut archive = zip::ZipArchive::new(fs::File::open(installer)?)?;
    let mut profile: ClassicProfile =
        serde_json::from_reader(archive.by_name("install_profile.json")?)?;
    let id = profile
        .version_info
        .id
        .clone()
        .filter(|id| {
            id.starts_with(&format!("{minecraft}-"))
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        })
        .ok_or_else(|| io::Error::other("Unexpected classic Forge profile ID"))?;
    if profile.install.minecraft != minecraft {
        return Err(io::Error::other(
            "Classic Forge installer targets the wrong Minecraft version",
        )
        .into());
    }
    let library_dir = root
        .join("libraries/net/minecraftforge/forge")
        .join(version);
    fs::create_dir_all(&library_dir)?;
    let destination = library_dir.join(format!("forge-{version}.jar"));
    if !destination.is_file() {
        let mut universal = archive.by_name(&profile.install.file_path)?;
        let temporary = destination.with_extension("part");
        {
            let mut output = fs::File::create(&temporary)?;
            io::copy(&mut universal, &mut output)?;
        }
        fs::rename(temporary, destination)?;
    }
    profile.version_info.inherits_from = Some(minecraft.into());
    for library in &mut profile.version_info.libraries {
        if library.url.is_none() {
            library.url = Some("https://libraries.minecraft.net/".into());
        }
    }
    write_loader_profile(root, &profile.version_info)?;
    Ok(id)
}
