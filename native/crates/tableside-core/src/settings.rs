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
