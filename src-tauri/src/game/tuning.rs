use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const G1: &[&str] = &[
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+UseG1GC",
    "-XX:MaxGCPauseMillis=50",
    "-XX:G1NewSizePercent=20",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapRegionSize=32M",
];

pub(super) fn auto_jvm_args(java: &Path, user: Vec<String>) -> Vec<String> {
    let custom_gc = user.iter().any(|arg| {
        (arg.starts_with("-XX:+Use") && arg.ends_with("GC") && arg != "-XX:+UseG1GC")
            || arg == "-XX:-UseG1GC"
            || arg == "-XX:-UnlockExperimentalVMOptions"
    });
    if custom_gc {
        return user;
    }
    let mut command = Command::new(java);
    command
        .args(G1)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    if !command.status().is_ok_and(|status| status.success()) {
        eprintln!("[Solace] The selected Java does not support the complete G1 tuning profile.");
        return user;
    }
    let mut arguments = G1
        .iter()
        .filter(|&&flag| flag != "-XX:+UseG1GC" || !user.iter().any(|arg| arg == flag))
        .map(|flag| (*flag).to_owned())
        .collect::<Vec<_>>();
    arguments.extend(user);
    arguments
}

pub(super) fn apply(
    directory: &Path,
    version: &str,
    vsync: Option<bool>,
    low_end: bool,
    mods_dir: Option<&Path>,
) -> io::Result<()> {
    let mut options = BTreeMap::new();
    if let Some(vsync) = vsync {
        options.insert("enableVsync", if vsync { "true" } else { "false" });
    }
    if low_end {
        let release = super::versions::release_number(version).unwrap_or((99, 0, 0));
        options.extend([
            ("renderDistance", "8"),
            ("particles", "2"),
            ("entityShadows", "false"),
            ("enableVsync", "false"),
        ]);
        if release >= (1, 18, 0) {
            options.insert("simulationDistance", "5");
        }
        if release >= (1, 21, 6) {
            options.insert("graphicsPreset", "\"fast\"");
        } else if release >= (1, 16, 0) {
            options.insert("graphicsMode", "0");
        } else {
            options.insert("fancyGraphics", "false");
        }
        options.insert("ao", if release >= (1, 19, 0) { "false" } else { "0" });
        options.insert(
            "renderClouds",
            if release >= (1, 19, 0) {
                "\"false\""
            } else {
                "false"
            },
        );
    }
    if options.is_empty() {
        return Ok(());
    }
    let options_path = directory.join("options.txt");
    let original = match fs::read_to_string(&options_path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let mut remaining = options.clone();
    let mut content = String::new();
    for line in original.lines() {
        let Some((key, _)) = line.split_once(':') else {
            content.push_str(line);
            content.push('\n');
            continue;
        };
        if let Some(value) = remaining.remove(key) {
            use std::fmt::Write as _;
            let _ = writeln!(content, "{key}:{value}");
        } else if !options.contains_key(key) {
            content.push_str(line);
            content.push('\n');
        }
    }
    for (key, value) in remaining {
        use std::fmt::Write as _;
        let _ = writeln!(content, "{key}:{value}");
    }
    if content != original {
        write(&options_path, content.as_bytes())?;
    }

    if low_end {
        if let Err(error) = configure_sodium(directory, mods_dir) {
            eprintln!("[Solace] Could not apply the optional Sodium settings: {error}");
        }
    }
    Ok(())
}

fn configure_sodium(directory: &Path, mods_dir: Option<&Path>) -> io::Result<()> {
    let config = directory.join("config/sodium-options.json");
    let exists = config.is_file();
    let installed = mods_dir
        .and_then(|directory| fs::read_dir(directory).ok())
        .is_some_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                let file = entry.file_name().to_string_lossy().to_ascii_lowercase();
                file.ends_with(".jar")
                    && (file.starts_with("sodium-")
                        || file == "sodium.jar")
            })
        });
    if !exists && !installed {
        return Ok(());
    }
    let mut value = if exists {
        serde_json::from_slice::<serde_json::Value>(&fs::read(&config)?)?
    } else {
        serde_json::json!({})
    };
    let root = value
        .as_object_mut()
        .ok_or_else(|| io::Error::other("Invalid Sodium configuration"))?;
    let performance = root
        .entry("performance")
        .or_insert(serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| io::Error::other("Invalid Sodium performance section"))?;
    for key in [
        "use_entity_culling",
        "use_particle_culling",
        "animate_only_visible_textures",
    ] {
        performance.insert(key.to_owned(), true.into());
    }
    fs::create_dir_all(config.parent().unwrap())?;
    write(&config, &serde_json::to_vec_pretty(&value)?)
}

fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing preferences directory"))?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    output.write_all(data)?;
    output.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_preserves_other_options_and_sodium_settings() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(
            dir.join("options.txt"),
            "renderDistance:16\nenableVsync:true\ngamma:0.8\n",
        )
        .unwrap();
        fs::create_dir(dir.join("config")).unwrap();
        fs::write(
            dir.join("config/sodium-options.json"),
            br#"{"advanced":{"ignore":"keep"}}"#,
        )
        .unwrap();
        apply(dir, "1.21.11", Some(true), true, None).unwrap();
        let options = fs::read_to_string(dir.join("options.txt")).unwrap();
        for line in [
            "renderDistance:8",
            "enableVsync:false",
            "gamma:0.8",
            "graphicsPreset:\"fast\"",
            "simulationDistance:5",
        ] {
            assert!(options.lines().any(|value| value == line), "missing {line}");
        }
        assert_eq!(options.matches("renderDistance:").count(), 1);
        let sodium: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join("config/sodium-options.json")).unwrap())
                .unwrap();
        assert_eq!(sodium["advanced"]["ignore"], "keep");
        assert_eq!(sodium["performance"]["use_entity_culling"], true);
    }
}
