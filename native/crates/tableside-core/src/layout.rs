use serde::{Deserialize, Serialize};

pub const SKIP_DIR_NAMES: &[&str] = &[
    ".git",
    ".obsidian",
    ".trash",
    "node_modules",
    ".DS_Store",
    "Thumbs.db",
    "out",
    "dist",
    "WOTC",
    "wotc",
    "WOTC Files",
    "Additional Books",
    "additional books",
];

pub const HIDDEN_FILE_NAMES: &[&str] = &["campaign.json", "combat.json", "audio.json", "readme.md"];

pub const FOLDER_ORDER: &[&str] = &[
    "start here",
    "sessions",
    "calendar",
    "party",
    "npcs",
    "bestiary",
    "places",
    "factions",
    "spells",
    "gear",
    "maps",
    "handouts",
    "audio",
    "reference",
    "archive",
];

pub const STANDARD_LAYOUT: &[(&str, &str, &[&str])] = &[
    ("sessions", "Sessions", &["Art"]),
    ("calendar", "Calendar", &[]),
    ("party", "Party", &["Art"]),
    ("npcs", "NPCs", &["Art"]),
    ("bestiary", "Bestiary", &["Art"]),
    ("places", "Places", &["Art"]),
    ("factions", "Factions", &["Art"]),
    ("spells", "Spells", &["Art"]),
    ("gear", "Gear", &["Weapons", "Armor", "Equipment", "Trade Goods", "Magic Items"]),
    ("maps", "Maps", &["Art", "Print"]),
    ("handouts", "Handouts", &["Art"]),
    ("audio", "Audio", &["Music", "Ambience", "Sfx"]),
    ("reference", "Reference", &[]),
    ("archive", "Archive", &[]),
];

pub fn fold_folder_name(name: &str) -> String {
    name.to_lowercase()
        .replace(['\'', '’'], "")
        .replace('&', "and")
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn canonical_folder(name: &str) -> String {
    let folded = fold_folder_name(name);
    match folded.as_str() {
        "start" | "starthere" | "getting started" => "start here".into(),
        "the party" | "pcs" | "pc" | "player characters" | "player character" => "party".into(),
        "npc" => "npcs".into(),
        "session notes" | "session" => "sessions".into(),
        "handouts and props" | "handouts props" => "handouts".into(),
        "assets" => "maps".into(),
        "z archive" => "archive".into(),
        "spell" => "spells".into(),
        "place" | "locations" | "location" | "world" | "setting" => "places".into(),
        "faction" => "factions".into(),
        "sounds" | "sound" => "audio".into(),
        "calendars" | "almanac" | "datebook" | "date book" => "calendar".into(),
        other => other.to_string(),
    }
}

pub fn should_skip_campaign_dir(name: &str) -> bool {
    if SKIP_DIR_NAMES.iter().any(|item| *item == name) || is_hidden_campaign_file(name) {
        return true;
    }
    let folded = name.to_lowercase();
    let folded = folded.trim();
    folded.starts_with("zz_") || folded.starts_with("zz ") || folded.starts_with("adventure book")
}

pub fn is_templates_folder_name(name: &str) -> bool {
    fold_folder_name(name) == "templates"
}

pub fn should_hide_from_file_tree(name: &str) -> bool {
    should_skip_campaign_dir(name) || is_templates_folder_name(name) || is_hidden_campaign_file(name)
}

pub fn is_hidden_campaign_file(name: &str) -> bool {
    HIDDEN_FILE_NAMES
        .iter()
        .any(|item| item.eq_ignore_ascii_case(name))
}

/// Notes under Start Here, Getting Started, or the Start alias.
pub fn is_start_here_path(path: &str) -> bool {
    let root = path
        .replace('\\', "/")
        .split('/')
        .find(|part| !part.is_empty())
        .unwrap_or("")
        .to_string();
    canonical_folder(&root) == "start here"
}

pub fn folder_matches_canonical(name: &str, canonical: &str) -> bool {
    if canonical == "gear" {
        matches!(
            fold_folder_name(name).as_str(),
            "gear" | "equipment" | "magic items" | "magic item"
        )
    } else {
        canonical_folder(name) == canonical
    }
}

pub fn folder_order_index(name: &str) -> usize {
    let canonical = canonical_folder(name);
    FOLDER_ORDER
        .iter()
        .position(|item| *item == canonical)
        .unwrap_or(99)
}

pub fn gear_section_index(name: &str) -> usize {
    match fold_folder_name(name).as_str() {
        "weapons" | "weapon" => 0,
        "armor" | "armour" => 1,
        "equipment" | "adventuring gear" => 2,
        "trade goods" | "trade good" => 3,
        "magic items" | "magic item" => 4,
        _ => 99,
    }
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        ".png" | ".jpg" | ".jpeg" | ".webp" | ".gif" | ".svg" | ".bmp"
    )
}

pub fn is_audio_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        ".mp3" | ".ogg" | ".wav" | ".m4a" | ".flac" | ".webm" | ".aac"
    )
}

pub fn is_note_ext(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), ".md" | ".markdown" | ".txt")
}

pub fn is_art_folder_name(name: &str) -> bool {
    fold_folder_name(name) == "art"
}

/// 0 = normal folder, 1 = file, 2 = Art (notes first, portraits last).
pub fn campaign_tree_group(kind: &str, name: &str) -> u8 {
    if kind != "dir" {
        1
    } else if is_art_folder_name(name) {
        2
    } else {
        0
    }
}

pub fn folder_contains_path(dir_path: &str, file_path: &str) -> bool {
    let dir = dir_path.replace('\\', "/");
    let file = file_path.replace('\\', "/");
    !file.is_empty() && (file == dir || file.starts_with(&format!("{dir}/")))
}

/// Art is a sidecar for portraits and maps. Keep it collapsed unless the DM opens it.
pub fn folder_reveals_open_file(dir_path: &str, dir_name: &str, open_path: Option<&str>) -> bool {
    if is_art_folder_name(dir_name) {
        return false;
    }
    open_path.is_some_and(|path| folder_contains_path(dir_path, path))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SystemId {
    Dnd5e,
    Pf2e,
    V5,
}

impl SystemId {
    pub fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or("dnd5e") {
            "pf2e" => Self::Pf2e,
            "v5" => Self::V5,
            _ => Self::Dnd5e,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dnd5e => "D&D 5e",
            Self::Pf2e => "Pathfinder 2e",
            Self::V5 => "Vampire 5th",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dnd5e => "dnd5e",
            Self::Pf2e => "pf2e",
            Self::V5 => "v5",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_party_and_maps() {
        assert_eq!(canonical_folder("PCs"), "party");
        assert_eq!(canonical_folder("Assets"), "maps");
        assert_eq!(canonical_folder("Start"), "start here");
        assert!(is_start_here_path("Start Here/Overview.md"));
        assert!(is_start_here_path("Getting Started/Welcome.md"));
        assert!(!is_start_here_path("Sessions/Night.md"));
        assert!(should_hide_from_file_tree("campaign.json"));
        assert!(should_hide_from_file_tree("Templates"));
    }

    #[test]
    fn art_folders_sort_after_notes_and_stay_collapsed() {
        assert!(is_art_folder_name("Art"));
        assert!(is_art_folder_name("art"));
        assert!(!is_art_folder_name("Bestiary"));
        assert_eq!(campaign_tree_group("dir", "Bestiary"), 0);
        assert_eq!(campaign_tree_group("file", "Ghoul.md"), 1);
        assert_eq!(campaign_tree_group("dir", "Art"), 2);
        assert!(folder_reveals_open_file(
            "Bestiary",
            "Bestiary",
            Some("Bestiary/Ghoul.md")
        ));
        assert!(!folder_reveals_open_file(
            "Bestiary/Art",
            "Art",
            Some("Bestiary/Art/Ghoul.webp")
        ));
        assert!(folder_reveals_open_file(
            "Bestiary",
            "Bestiary",
            Some("Bestiary/Art/Ghoul.webp")
        ));
    }
}
