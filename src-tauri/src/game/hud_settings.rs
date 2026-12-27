use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::instances;

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Scale {
    Small,
    #[default]
    Normal,
    Large,
}

impl Scale {
    fn percent(self) -> u8 {
        match self {
            Self::Small => 75,
            Self::Normal => 100,
            Self::Large => 125,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct HudPreferences {
    hud_scale: Scale,
    hud_visible: Option<bool>,
    hud_scale_revision: u64,
    hud_visibility_revision: u64,
}

#[derive(Default, Deserialize, Serialize)]
struct Applied {
    scale: u64,
    visibility: u64,
}

impl HudPreferences {
    pub fn sync(&self, game: &Path) -> Result<(), String> {
        let dir = instances::content_directory(game, "config")?;
        let path = dir.join("solacehud.json");
        let marker = dir.join(".solacehud-launcher.json");
        let mut data: Map<String, Value> = read(&path)?.unwrap_or_default();
        let before = data.clone();
        let mut applied: Applied = read(&marker)?.unwrap_or_default();
        let set_scale = self.hud_scale_revision > applied.scale;
        let set_visibility = self.hud_visibility_revision > applied.visibility;
        if set_scale || !data.contains_key("hudSizePercent") {
            let scale = if set_scale {
                self.hud_scale
            } else {
                data.get("scale").and_then(Value::as_str).map_or(self.hud_scale, |value| match value {
                    "small" => Scale::Small,
                    "normal" => Scale::Normal,
                    "large" => Scale::Large,
                    _ => self.hud_scale,
                })
            };
            data.insert("hudSizePercent".into(), Value::from(scale.percent()));
        }
        if !data.contains_key("hudVisible") || set_visibility {
            data.insert(
                "hudVisible".into(),
                Value::Bool(self.hud_visible.unwrap_or(true)),
            );
        }
        if data != before {
            write(&path, &data)?;
        }
        if set_scale || set_visibility {
            applied.scale = applied.scale.max(self.hud_scale_revision);
            applied.visibility = applied.visibility.max(self.hud_visibility_revision);
            write(&marker, &applied)?;
        }
        Ok(())
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(format!("{} is not a regular file", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    }
    let file = fs::File::open(path).map_err(|error| error.to_string())?;
    serde_json::from_reader(io::BufReader::new(file))
        .map(Some)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))
}

fn write(path: &Path, data: &impl Serialize) -> Result<(), String> {
    let mut staged = tempfile::NamedTempFile::new_in(path.parent().unwrap())
        .map_err(|error| error.to_string())?;
    serde_json::to_writer_pretty(staged.as_file_mut(), data).map_err(|error| error.to_string())?;
    staged
        .as_file()
        .sync_all()
        .map_err(|error| error.to_string())?;
    staged.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_launcher_changes_and_preserves_module_positions_and_subsequent_f6() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("config");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("solacehud.json");
        fs::write(&file, r##"{"scale":"small","hudVisible":false,"accentColor":"#FFB900","performance":["SMART_CAP"],"modules":{"fps":{"x":72,"y":34,"enabled":false}}}"##).unwrap();
        HudPreferences::default().sync(root.path()).unwrap();
        let initial: Value = read(&file).unwrap().unwrap();
        assert_eq!(initial["scale"], "small");
        assert_eq!(initial["hudSizePercent"], 75);
        assert_eq!(initial["hudVisible"], false);

        let settings = HudPreferences {
            hud_scale: Scale::Large,
            hud_visible: Some(true),
            hud_scale_revision: 2,
            hud_visibility_revision: 2,
        };
        settings.sync(root.path()).unwrap();
        let mut result: Value = read(&file).unwrap().unwrap();
        assert_eq!(result["scale"], "small");
        assert_eq!(result["hudSizePercent"], 125);
        assert_eq!(result["hudVisible"], true);
        assert_eq!(result["modules"], initial["modules"]);
        assert_eq!(result["accentColor"], initial["accentColor"]);
        assert_eq!(result["performance"], initial["performance"]);
        result["hudVisible"] = Value::Bool(false);
        result["hudSizePercent"] = Value::from(117);
        result["modules"]["fps"]["x"] = Value::from(85);
        write(&file, &result).unwrap();
        settings.sync(root.path()).unwrap();
        let after: Value = read(&file).unwrap().unwrap();
        assert_eq!(after, result);
    }
}
