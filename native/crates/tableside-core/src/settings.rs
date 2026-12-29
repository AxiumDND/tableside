use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElectronSettings {
    pub campaign_folder: Option<String>,
    pub last_open_path: Option<String>,
    pub table_mode: Option<String>,
    pub right_panel: Option<String>,
    pub theme: Option<String>,
    pub update_channel: Option<String>,
}

pub fn read_electron_settings(data_dir: &Path) -> ElectronSettings {
    let path = data_dir.join("settings.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn remember_open_campaign(data_dir: &Path, campaign_folder: &Path, last_open_path: Option<&str>) {
    let path = data_dir.join("settings.json");
    let mut value = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !value.is_object() {
        value = serde_json::json!({});
    }
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "campaignFolder".into(),
            serde_json::Value::String(campaign_folder.to_string_lossy().into_owned()),
        );
        if let Some(note) = last_open_path {
            object.insert("lastOpenPath".into(), serde_json::Value::String(note.to_string()));
        }
    }
    let _ = fs::create_dir_all(data_dir);
    let _ = fs::write(path, serde_json::to_vec_pretty(&value).unwrap_or_default());
}

pub fn restored_campaign_folder(settings: &ElectronSettings) -> Option<PathBuf> {
    let folder = PathBuf::from(settings.campaign_folder.as_deref()?.trim());
    if folder.as_os_str().is_empty() {
        return None;
    }
    if folder.join("campaign.json").is_file() {
        Some(folder)
    } else {
        None
    }
}

pub fn restored_note_path(campaign_folder: &Path, settings: &ElectronSettings) -> Option<String> {
    let relative = settings.last_open_path.as_deref()?.trim().replace('\\', "/");
    if relative.is_empty() || relative.contains("..") {
        return None;
    }
    let path = campaign_folder.join(&relative);
    if path.is_file() {
        Some(relative)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn restores_a_campaign_folder_and_last_note_from_electron_settings() {
        let dir = std::env::temp_dir().join(format!("tableside-settings-{}", std::process::id()));
        let campaign = dir.join("night");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(campaign.join("Sessions")).unwrap();
        fs::write(campaign.join("campaign.json"), "{\"name\":\"Night\"}").unwrap();
        fs::write(campaign.join("Sessions").join("Tonight.md"), "# Tonight\n").unwrap();
        fs::write(
            dir.join("settings.json"),
            r#"{
              "campaignFolder": CAMPAIGN,
              "lastOpenPath": "Sessions/Tonight.md",
              "tableMode": "vtt",
              "theme": "classic"
            }"#
            .replace("CAMPAIGN", &serde_json::to_string(&campaign.to_string_lossy()).unwrap()),
        )
        .unwrap();
        let settings = read_electron_settings(&dir);
        assert_eq!(
            restored_campaign_folder(&settings).as_deref(),
            Some(campaign.as_path())
        );
        assert_eq!(
            restored_note_path(&campaign, &settings).as_deref(),
            Some("Sessions/Tonight.md")
        );
        assert_eq!(settings.table_mode.as_deref(), Some("vtt"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remembers_the_open_campaign_without_dropping_other_settings() {
        let dir = std::env::temp_dir().join(format!("tableside-remember-{}", std::process::id()));
        let campaign = dir.join("night");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&campaign).unwrap();
        fs::write(campaign.join("campaign.json"), "{\"name\":\"Night\"}").unwrap();
        fs::write(dir.join("settings.json"), r#"{"theme":"classic","tableMode":"vtt"}"#).unwrap();
        remember_open_campaign(&dir, &campaign, Some("Sessions/Tonight.md"));
        let settings = read_electron_settings(&dir);
        assert_eq!(settings.theme.as_deref(), Some("classic"));
        assert!(legend_play_enabled("classic"));
        assert!(legend_play_enabled("light"));
        assert!(legend_play_enabled("vampire"));
        assert!(!legend_play_enabled("scifi"));
        assert!(!legend_play_enabled("cyberpunk"));
        assert!(!legend_play_enabled("matrix"));
        assert_eq!(settings.table_mode.as_deref(), Some("vtt"));
        assert_eq!(
            restored_campaign_folder(&settings).as_deref(),
            Some(campaign.as_path())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_a_missing_campaign_and_a_path_that_walks_up() {
        let settings = ElectronSettings {
            campaign_folder: Some("/definitely/missing/campaign".into()),
            last_open_path: Some("../secret.md".into()),
            ..Default::default()
        };
        assert!(restored_campaign_folder(&settings).is_none());
        assert!(restored_note_path(Path::new("/tmp"), &settings).is_none());
    }
}

use serde::Serialize;
use serde_json::{json, Value};

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message.to_string())
}

pub fn read_object(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn patch_object(path: &Path, key: &str, value: Value) -> std::io::Result<()> {
    patch_objects(path, &[(key, value)])
}

pub fn patch_objects(path: &Path, changes: &[(&str, Value)]) -> std::io::Result<()> {
    let mut object = match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<Value>(&raw)
            .map_err(|e| invalid(&format!("Could not read {}: {e}", path.display())))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e),
    };
    let Some(map) = object.as_object_mut() else {
        return Err(invalid(&format!(
            "{} is not a settings object",
            path.display()
        )));
    };
    for (key, value) in changes {
        map.insert((*key).to_string(), value.clone());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        path,
        serde_json::to_vec_pretty(&object).map_err(std::io::Error::other)?,
    )
}

pub fn app_settings(data_dir: &Path) -> Value {
    read_object(&data_dir.join("settings.json"))
}

pub fn save_setting(data_dir: &Path, key: &str, value: Value) -> std::io::Result<()> {
    patch_object(&data_dir.join("settings.json"), key, value)
}

pub fn campaign_settings(folder: &Path) -> Value {
    read_object(&folder.join("campaign.json"))
}

pub fn save_campaign_setting(folder: &Path, key: &str, value: Value) -> std::io::Result<()> {
    patch_object(&folder.join("campaign.json"), key, value)
}

pub const THEMES: [(&str, &str, &str); 6] = [
    (
        "classic",
        "Classic fantasy",
        "Dark ink, parchment text, gold titles.",
    ),
    (
        "light",
        "Light",
        "Cream paper and dark text — daytime prep.",
    ),
    ("scifi", "Sci-fi", "Navy briefing panels and hologram cyan."),
    (
        "vampire",
        "Vampire",
        "Black and burgundy, blood-red accent.",
    ),
    (
        "cyberpunk",
        "Cyberpunk",
        "Charcoal, magenta accent, cyan muted.",
    ),
    (
        "matrix",
        "Digital rain",
        "Black canvas, phosphor green, faint falling code.",
    ),
];

pub fn is_theme(value: &str) -> bool {
    THEMES.iter().any(|(id, _, _)| *id == value)
}

/// Opening legend scroll on the player screen. Classic, Light, and Vampire looks.
pub fn legend_play_enabled(theme: &str) -> bool {
    matches!(theme, "classic" | "light" | "vampire")
}

pub fn resolve_theme(data_dir: &Path, campaign: Option<&Path>) -> String {
    let from_campaign = campaign.map(campaign_settings).and_then(|v| {
        v.get("theme")
            .and_then(Value::as_str)
            .filter(|t| is_theme(t))
            .map(str::to_string)
    });
    from_campaign
        .or_else(|| {
            app_settings(data_dir)
                .get("theme")
                .and_then(Value::as_str)
                .filter(|t| is_theme(t))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "classic".into())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentCampaign {
    pub folder: String,
    pub name: String,
}

pub fn same_folder(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(b)
}

pub fn recent_campaigns(data_dir: &Path) -> Vec<RecentCampaign> {
    app_settings(data_dir)
        .get("recentCampaigns")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| serde_json::from_value(row.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub fn remember_recent(data_dir: &Path, folder: &Path, name: &str) -> std::io::Result<()> {
    let folder = folder.to_string_lossy().into_owned();
    let mut list = recent_campaigns(data_dir);
    list.retain(|item| !same_folder(&item.folder, &folder));
    list.insert(
        0,
        RecentCampaign {
            folder,
            name: name.to_string(),
        },
    );
    list.truncate(8);
    save_setting(data_dir, "recentCampaigns", json!(list))
}

pub fn forget_recent(data_dir: &Path, folder: &str) -> std::io::Result<()> {
    let mut list = recent_campaigns(data_dir);
    list.retain(|item| !same_folder(&item.folder, folder));
    save_setting(data_dir, "recentCampaigns", json!(list))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Currency {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub abbr: String,
}

pub fn default_currencies() -> Vec<Currency> {
    [
        ("platinum", "Platinum", "pp"),
        ("gold", "Gold", "gp"),
        ("silver", "Silver", "sp"),
        ("copper", "Copper", "cp"),
    ]
    .into_iter()
    .map(|(id, label, abbr)| Currency {
        id: id.into(),
        label: label.into(),
        abbr: abbr.into(),
    })
    .collect()
}

pub fn normalize_currencies(raw: &Value) -> Vec<Currency> {
    let Some(rows) = raw.as_array() else {
        return default_currencies();
    };
    let mut out: Vec<Currency> = Vec::new();
    for row in rows {
        let field = |key: &str| {
            row.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let label = field("label");
        let mut abbr = field("abbr");
        let raw_id = field("id");
        if label.is_empty() && abbr.is_empty() {
            continue;
        }
        if abbr.is_empty() {
            abbr = label.chars().take(2).collect();
        }
        let abbr: String = abbr
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let source = if !raw_id.is_empty() {
            raw_id
        } else if !label.is_empty() {
            label.clone()
        } else {
            abbr.clone()
        };
        let mut id = String::new();
        for c in source.to_lowercase().chars() {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                id.push(c);
            } else if !id.ends_with('-') {
                id.push('-');
            }
        }
        let id = id.trim_matches('-').to_string();
        if id.is_empty() {
            continue;
        }
        let mut unique = id.clone();
        let mut n = 2;
        while out.iter().any(|c| c.id == unique) {
            unique = format!("{id}-{n}");
            n += 1;
        }
        out.push(Currency {
            id: unique.clone(),
            label: if label.is_empty() {
                abbr.to_uppercase()
            } else {
                label
            },
            abbr: if abbr.is_empty() {
                unique.chars().take(2).collect()
            } else {
                abbr
            },
        });
    }
    if out.is_empty() {
        default_currencies()
    } else {
        out
    }
}

pub fn campaign_currencies(folder: &Path) -> Vec<Currency> {
    normalize_currencies(
        campaign_settings(folder)
            .get("currencies")
            .unwrap_or(&Value::Null),
    )
}

/// Copy settings and books from the older table-dm installation.
pub fn migrate_legacy_user_data(data_dir: &Path) {
    let Some(parent) = data_dir.parent() else {
        return;
    };
    let legacy = parent.join("table-dm");
    if legacy == data_dir || data_dir.join("settings.json").exists() {
        return;
    }
    let settings = legacy.join("settings.json");
    let books = legacy.join("WOTC");
    if !settings.is_file() && !books.is_dir() {
        return;
    }
    let _ = fs::create_dir_all(data_dir);
    if settings.is_file() {
        let _ = fs::copy(settings, data_dir.join("settings.json"));
    }
    if books.is_dir() && !data_dir.join("Additional Books").exists() {
        let _ = crate::campaign::copy_dir(&books, &data_dir.join("Additional Books"));
    }
}
