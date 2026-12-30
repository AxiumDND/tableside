use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::combat::{CombatantKind, CombatState};
use crate::layout::{
    campaign_tree_group, folder_order_index, gear_section_index, is_hidden_campaign_file, is_image_ext,
    is_note_ext, should_hide_from_file_tree, SystemId, STANDARD_LAYOUT,
};
use crate::map::extract_map_note;
use crate::paths::safe_join;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignTreeNode {
    pub name: String,
    pub relative_path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<CampaignTreeNode>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub id: String,
    pub name: String,
    pub ac: i32,
    pub hp: i32,
    pub max_hp: i32,
    pub relative_path: String,
    pub kind: CombatantKind,
}

#[derive(Debug, Clone)]
pub struct Campaign {
    pub folder: PathBuf,
    pub name: String,
    pub system: SystemId,
    pub theme: String,
    pub sample_revision: u32,
    pub tree: Vec<CampaignTreeNode>,
    pub party: Vec<Character>,
    pub npcs: Vec<Character>,
    pub bestiary: Vec<Character>,
    pub combat: CombatState,
    pub files: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CampaignJson {
    name: Option<String>,
    system: Option<String>,
    theme: Option<String>,
    #[serde(rename = "sampleRevision")]
    sample_revision: Option<u32>,
}

pub fn load_campaign(folder: &Path) -> std::io::Result<Campaign> {
    let json_path = folder.join("campaign.json");
    let parsed: CampaignJson = fs::read_to_string(&json_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or(CampaignJson {
            name: None,
            system: None,
            theme: None,
            sample_revision: None,
        });
    let files = walk_files(folder);
    let tree = list_tree(folder, folder, 0)?;
    let combat = read_combat(folder);
    let party = load_sheets(folder, &files, "party", CombatantKind::Pc);
    let npcs = load_sheets(folder, &files, "npcs", CombatantKind::Npc);
    let bestiary = load_sheets(folder, &files, "bestiary", CombatantKind::Monster);
    Ok(Campaign {
        folder: folder.to_path_buf(),
        name: parsed
            .name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                folder
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Campaign")
                    .to_string()
            }),
        system: SystemId::parse(parsed.system.as_deref()),
        theme: parsed.theme.unwrap_or_else(|| "classic".into()),
        sample_revision: parsed.sample_revision.unwrap_or(0),
        tree,
        party,
        npcs,
        bestiary,
        combat,
        files,
    })
}

fn read_combat(folder: &Path) -> CombatState {
    fs::read_to_string(folder.join("combat.json"))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_combat(folder: &Path, combat: &CombatState) -> std::io::Result<()> {
    fs::write(
        folder.join("combat.json"),
        serde_json::to_string_pretty(combat).unwrap_or_else(|_| "{}".into()),
    )
}

pub fn read_note(folder: &Path, relative: &str) -> std::io::Result<String> {
    let path = safe_join(folder, relative).ok_or_else(|| std::io::Error::other("Invalid path"))?;
    fs::read_to_string(path)
}

pub fn write_note(folder: &Path, relative: &str, markdown: &str) -> std::io::Result<()> {
    let path = safe_join(folder, relative).ok_or_else(|| std::io::Error::other("Invalid path"))?;
    fs::write(path, markdown)
}

fn walk_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(rel) = entry.path().strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    out
}

fn list_tree(root: &Path, dir: &Path, depth: usize) -> std::io::Result<Vec<CampaignTreeNode>> {
    if depth > 6 || !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut nodes = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if should_hide_from_file_tree(&name) || is_hidden_campaign_file(&name) {
            continue;
        }
        let full = entry.path();
        let relative = full
            .strip_prefix(root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/");
        if full.is_dir() {
            nodes.push(CampaignTreeNode {
                name: name.clone(),
                relative_path: relative,
                kind: "dir".into(),
                ext: None,
                children: Some(list_tree(root, &full, depth + 1)?),
            });
        } else {
            let ext = Path::new(&name)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()));
            nodes.push(CampaignTreeNode {
                name,
                relative_path: relative,
                kind: "file".into(),
                ext,
                children: None,
            });
        }
    }
    sort_nodes(&mut nodes);
    Ok(nodes)
}

fn sort_nodes(nodes: &mut [CampaignTreeNode]) {
    nodes.sort_by(|a, b| {
        campaign_tree_group(&a.kind, &a.name)
            .cmp(&campaign_tree_group(&b.kind, &b.name))
            .then(folder_order_index(&a.name).cmp(&folder_order_index(&b.name)))
            .then(gear_section_index(&a.name).cmp(&gear_section_index(&b.name)))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

fn load_sheets(folder: &Path, files: &[String], canonical: &str, kind: CombatantKind) -> Vec<Character> {
    let mut out = Vec::new();
    for file in files {
        if !file.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let top = file.split('/').next().unwrap_or("");
        if crate::layout::canonical_folder(top) != canonical {
            continue;
        }
        let Ok(markdown) = read_note(folder, file) else {
            continue;
        };
        if let Some(character) = parse_sheet(file, &markdown, kind) {
            out.push(character);
        }
    }
    if matches!(canonical, "party" | "npcs") {
        let mut legacy: Vec<&String> = files
            .iter()
            .filter(|file| {
                file.ends_with(".json")
                    && file.split_once('/').is_some_and(|(top, rest)| {
                        !rest.contains('/') && crate::layout::canonical_folder(top) == canonical
                    })
            })
            .collect();
        legacy.sort();
        for file in legacy {
            let Ok(text) = read_note(folder, file) else {
                continue;
            };
            if let Some(character) = parse_legacy_character(file, &text, kind) {
                // A Markdown sheet with the same name takes precedence.
                if !out
                    .iter()
                    .any(|c| c.name.eq_ignore_ascii_case(&character.name))
                {
                    out.push(character);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

fn parse_legacy_character(path: &str, text: &str, kind: CombatantKind) -> Option<Character> {
    let data: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let name = data.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let number = |key: &str| -> Option<i32> {
        let value = data.get(key)?;
        let n = value
            .as_f64()
            .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()))?;
        n.is_finite().then_some(n as i32)
    };
    let hp = number("hp").or_else(|| number("maxHp")).unwrap_or(10);
    let stem = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".json");
    let id = data
        .get("id")
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .unwrap_or_else(|| stem.to_string());
    Some(Character {
        id,
        name: name.to_string(),
        ac: number("ac").unwrap_or(10),
        hp,
        max_hp: number("maxHp").unwrap_or(hp),
        relative_path: path.to_string(),
        kind,
    })
}

fn parse_sheet(path: &str, markdown: &str, kind: CombatantKind) -> Option<Character> {
    let sheet = crate::combat_sheet::classify_note(markdown, path);
    let allowed = match kind {
        CombatantKind::Pc => sheet == crate::combat_sheet::NoteKind::Pc,
        CombatantKind::Npc => matches!(
            sheet,
            crate::combat_sheet::NoteKind::Npc | crate::combat_sheet::NoteKind::Pc
        ),
        CombatantKind::Monster => sheet == crate::combat_sheet::NoteKind::Monster,
    };
    if !allowed {
        return None;
    }
    let name = sheet_name(path, markdown);
    let (ac, hp) = parse_stat_numbers(markdown);
    Some(Character {
        id: path.to_string(),
        name,
        ac,
        hp,
        max_hp: hp,
        relative_path: path.to_string(),
        kind,
    })
}

fn sheet_name(path: &str, markdown: &str) -> String {
    if let Some(line) = markdown.lines().find(|l| l.starts_with("# ")) {
        return line
            .trim_start_matches("# ")
            .trim()
            .trim_matches('*')
            .to_string();
    }
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .trim_start_matches("PC — ")
        .to_string()
}

fn parse_stat_numbers(markdown: &str) -> (i32, i32) {
    let mut ac = 10;
    let mut hp = 10;
    let mut in_stat = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```statblock") {
            in_stat = true;
            continue;
        }
        if in_stat && trimmed.starts_with("```") {
            break;
        }
        if in_stat {
            if let Some(value) = trimmed.strip_prefix("ac:") {
                ac = value.trim().parse().unwrap_or(ac);
            }
            if let Some(value) = trimmed.strip_prefix("hp:") {
                hp = value.trim().parse().unwrap_or(hp);
            }
        }
        if let Some(rest) = trimmed.strip_prefix("| **AC** |") {
            ac = rest
                .split('|')
                .next()
                .unwrap_or("")
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(ac);
        }
        if let Some(rest) = trimmed.strip_prefix("| **HP** |") {
            hp = rest
                .split('|')
                .next()
                .unwrap_or("")
                .trim()
                .parse()
                .unwrap_or(hp);
        }
    }
    (ac, hp)
}

pub fn resolve_campaign_file(folder: &Path, relative: &str) -> Option<PathBuf> {
    if let Some(bundled) = crate::artwork::resolve_bundled(relative) {
        return Some(bundled);
    }
    let path = safe_join(folder, relative)?;
    path.is_file().then_some(path)
}

pub fn resolve_map_image(campaign: &Campaign, note_path: &str, image: &str) -> Option<String> {
    let cleaned = image.replace("[[", "").replace("]]", "").replace('\\', "/");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return None;
    }
    let images: Vec<&String> = campaign
        .files
        .iter()
        .filter(|file| {
            Path::new(file)
                .extension()
                .map(|e| is_image_ext(&format!(".{}", e.to_string_lossy())))
                .unwrap_or(false)
        })
        .collect();
    let fold = |value: &str| value.replace('\\', "/").trim_start_matches("./").to_ascii_lowercase();
    if let Some(found) = images.iter().find(|file| fold(file) == fold(cleaned)) {
        return Some((*found).clone());
    }
    let parent = note_path.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    let beside = if parent.is_empty() {
        cleaned.to_string()
    } else {
        format!("{parent}/{cleaned}")
    };
    if let Some(found) = images.iter().find(|file| fold(file) == fold(&beside)) {
        return Some((*found).clone());
    }
    let base = cleaned.rsplit('/').next().unwrap_or(cleaned);
    let art = if parent.is_empty() {
        format!("Art/{base}")
    } else {
        format!("{parent}/Art/{base}")
    };
    if let Some(found) = images.iter().find(|file| fold(file) == fold(&art)) {
        return Some((*found).clone());
    }
    images
        .iter()
        .find(|file| fold(file.rsplit('/').next().unwrap_or(file)) == fold(base))
        .map(|file| (*file).clone())
}

pub fn find_map_note_for_image(campaign: &Campaign, image_rel: &str) -> Option<(String, crate::map::MapNoteData)> {
    for file in &campaign.files {
        if !file.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let Ok(markdown) = read_note(&campaign.folder, file) else {
            continue;
        };
        let Some(data) = extract_map_note(&markdown) else {
            continue;
        };
        if let Some(path) = resolve_map_image(campaign, file, &data.image) {
            if path.eq_ignore_ascii_case(image_rel) {
                return Some((file.clone(), data));
            }
        }
    }
    None
}

pub fn resolve_wikilink_image(campaign: &Campaign, note_path: &str, image: &str) -> Option<String> {
    resolve_map_image(campaign, note_path, image)
}

pub fn resolve_note_link(campaign: &Campaign, target: &str) -> Option<String> {
    crate::wiki::resolve_note(campaign, target, "")
}

pub fn create_campaign(
    folder: &Path,
    name: &str,
    system: SystemId,
    theme: &str,
) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    ensure_layout(folder)?;
    fs::create_dir_all(folder.join("Start Here"))?;
    let json = serde_json::json!({
        "name": name,
        "system": system.as_str(),
        "theme": theme,
    });
    fs::write(
        folder.join("campaign.json"),
        serde_json::to_string_pretty(&json).map_err(std::io::Error::other)?,
    )?;
    let overview = folder.join("Start Here").join("Overview.md");
    if !overview.is_file() {
        fs::write(
            overview,
            format!("# {name}\n\nA new {} campaign.\n", system.label()),
        )?;
    }
    Ok(())
}

pub fn first_note(campaign: &Campaign) -> Option<String> {
    campaign
        .files
        .iter()
        .find(|file| file.eq_ignore_ascii_case("Start Here/Overview.md"))
        .cloned()
        .or_else(|| {
            campaign.files.iter().find(|file| {
                Path::new(file)
                    .extension()
                    .map(|e| is_note_ext(&format!(".{}", e.to_string_lossy())))
                    .unwrap_or(false)
            }).cloned()
        })
}

pub fn ensure_layout(folder: &Path) -> std::io::Result<()> {
    for (canonical, name, extras) in STANDARD_LAYOUT {
        let dir = existing_canonical_dir(folder, canonical)?.unwrap_or_else(|| folder.join(name));
        fs::create_dir_all(&dir)?;
        for extra in *extras {
            fs::create_dir_all(dir.join(extra))?;
            if *canonical == "gear" {
                fs::create_dir_all(dir.join(extra).join("Art"))?;
            }
        }
        if *canonical == "audio" {
            for mood in ["Combat", "Creepy", "General"] {
                fs::create_dir_all(dir.join("Music").join(mood))?;
            }
        }
    }
    Ok(())
}

fn existing_canonical_dir(root: &Path, canonical: &str) -> std::io::Result<Option<PathBuf>> {
    if !root.is_dir() {
        return Ok(None);
    }
    let mut legacy = None;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.path().is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if crate::layout::canonical_folder(&name) == canonical {
                return Ok(Some(entry.path()));
            }
            if crate::layout::folder_matches_canonical(&name, canonical)
                && legacy.as_ref().is_none_or(|p: &PathBuf| entry.path() < *p)
            {
                legacy = Some(entry.path());
            }
        }
    }
    Ok(legacy)
}

pub fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(from).unwrap_or(entry.path());
        let dest = to.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&dest)?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

pub fn sample_revision(folder: &Path) -> u32 {
    fs::read_to_string(folder.join("campaign.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<CampaignJson>(&raw).ok())
        .and_then(|json| json.sample_revision)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn greystead() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead")
    }

    #[test]
    fn opens_greystead_without_conversion() {
        let campaign = load_campaign(&greystead()).expect("greystead");
        assert!(campaign.name.contains("Greystead"));
        assert_eq!(campaign.system, SystemId::Dnd5e);
        assert!(!campaign.party.is_empty());
        assert!(campaign.files.iter().any(|f| f.contains("Pale Well Caves.md")));
        assert!(first_note(&campaign).unwrap().contains("Overview"));
    }

    #[test]
    fn resolves_greystead_wikilinks_and_creates_a_campaign() {
        let campaign = load_campaign(&greystead()).expect("greystead");
        assert_eq!(
            resolve_note_link(&campaign, "Pale Well Caves").as_deref(),
            Some("Maps/Pale Well Caves.md")
        );
        assert_eq!(
            resolve_note_link(&campaign, "PC — Bren Oak|Bren Oak").as_deref(),
            Some("Party/PC — Bren Oak.md")
        );
        let dir = std::env::temp_dir().join(format!(
            "tableside-new-campaign-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        create_campaign(&dir, "Night Watch", SystemId::Pf2e, "classic").expect("create");
        let created = load_campaign(&dir).expect("open created");
        assert_eq!(created.name, "Night Watch");
        assert_eq!(created.system, SystemId::Pf2e);
        assert!(created.files.iter().any(|file| file == "Start Here/Overview.md"));
        assert!(dir.join("Maps").is_dir());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_legacy_json_party_and_npcs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for folder in ["Party", "NPCs", "Bestiary"] {
            fs::create_dir(root.join(folder)).unwrap();
        }
        let mara =
            r#"{"id":"mara","name":"Mara","ac":"15","hp":7,"maxHp":12,"notes":"Carries the key"}"#;
        fs::write(root.join("Party/Mara.json"), mara).unwrap();
        fs::write(root.join("Party/Broken.json"), "{").unwrap();
        fs::write(root.join("Party/Unnamed.json"), "{}").unwrap();
        fs::write(root.join("NPCs/Pell.json"), r#"{"name":"Pell","maxHp":9}"#).unwrap();
        fs::write(root.join("Bestiary/Other.json"), r#"{"name":"Other"}"#).unwrap();
        fs::write(root.join("NPCs/Alden.md"), "# Alden\n[!npc]\nA local guide.\n[!/npc]\n").unwrap();
        fs::write(root.join("NPCs/Alden.json"), r#"{"name":"Alden","hp":1}"#).unwrap();
        fs::write(root.join("NPCs/Rumor Log.md"), "# Rumor Log\n\nThe mill is quiet.\n").unwrap();
        fs::write(root.join("Party/Party Notes.md"), "# Party Notes\n\nNeed torches.\n").unwrap();

        let campaign = load_campaign(root).unwrap();
        assert_eq!(campaign.party.len(), 1);
        assert!(!campaign
            .party
            .iter()
            .any(|c| c.relative_path == "Party/Party Notes.md"));
        let c = &campaign.party[0];
        assert_eq!(
            (c.id.as_str(), c.name.as_str(), c.ac, c.hp, c.max_hp),
            ("mara", "Mara", 15, 7, 12)
        );
        assert_eq!(campaign.npcs.len(), 2);
        assert!(campaign.bestiary.is_empty());
        let pell = campaign.npcs.iter().find(|c| c.name == "Pell").unwrap();
        assert_eq!((pell.id.as_str(), pell.ac, pell.hp), ("Pell", 10, 9));
        assert!(campaign
            .npcs
            .iter()
            .any(|c| c.relative_path == "NPCs/Alden.md"));
        assert!(!campaign
            .npcs
            .iter()
            .any(|c| c.relative_path == "NPCs/Rumor Log.md"));

        let combatant = crate::combat_sheet::combatant_from_character(&campaign, c);
        assert_eq!((combatant.hp, combatant.max_hp, combatant.ac), (7, 12, 15));
        assert_eq!(combatant.notes.as_deref(), Some("Carries the key"));
        assert_eq!(
            fs::read_to_string(root.join("Party/Mara.json")).unwrap(),
            mara
        );
    }

    #[test]
    fn art_folder_sorts_after_notes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Bestiary/Art")).unwrap();
        fs::write(root.join("Bestiary/Ghoul.md"), "# Ghoul\n").unwrap();
        fs::write(root.join("Bestiary/Zombie.md"), "# Zombie\n").unwrap();
        fs::write(root.join("Bestiary/Art/Ghoul.webp"), b"art").unwrap();
        let campaign = load_campaign(root).unwrap();
        let bestiary = campaign
            .tree
            .iter()
            .find(|node| node.name == "Bestiary")
            .unwrap();
        let children = bestiary.children.as_ref().unwrap();
        assert_eq!(
            children
                .iter()
                .map(|node| node.name.as_str())
                .collect::<Vec<_>>(),
            ["Ghoul.md", "Zombie.md", "Art"]
        );
    }
}
