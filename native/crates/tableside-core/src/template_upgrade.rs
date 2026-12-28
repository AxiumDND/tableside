//! Upgrade stock campaign templates while preserving customized templates.

use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};

use crate::files::{self, bundled};
use crate::layout::{canonical_folder, SystemId};

fn template(system: SystemId, kind: &str) -> Result<&'static str> {
    bundled()["systems"][system.as_str()]["templates"][kind]
        .as_str()
        .ok_or_else(|| files::error(format!("Bundled template was not found: {kind}")))
}

fn entries(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn matches(entries: &[String], kind: &str) -> Vec<String> {
    let wanted: Vec<&str> = bundled()["templateFiles"][kind]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    entries
        .iter()
        .filter(|name| wanted.contains(&name.to_lowercase().as_str()))
        .cloned()
        .collect()
}

fn write_if_changed(path: &Path, contents: &str) -> Result<()> {
    if fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(());
    }
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(files::error("Cannot replace a linked template"));
    }
    fs::write(path, contents)
}

fn directory(root: &Path) -> Result<Option<PathBuf>> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.path().is_dir()
            && canonical_folder(&entry.file_name().to_string_lossy()) == "templates"
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            return files::checked_path(root, &name).map(Some);
        }
    }
    Ok(None)
}

fn current_name<'a>(matches: &'a [String], preferred: &str) -> Option<&'a String> {
    matches
        .iter()
        .find(|name| name.to_lowercase() == preferred.to_lowercase())
        .or_else(|| matches.first())
}

pub fn refresh_night_sheet(root: &Path) -> Result<()> {
    let Some(dir) = directory(root)? else {
        return Ok(());
    };
    let system = crate::campaign::load_campaign(root)?.system;
    night_sheet(&dir, system)
}

fn night_sheet(dir: &Path, system: SystemId) -> Result<()> {
    let matches = matches(&entries(dir)?, "nightsheet");
    let dest = dir.join("Game Night Sheet.md");
    let Some(name) = current_name(&matches, "Game Night Sheet.md") else {
        return write_if_changed(&dest, template(system, "nightsheet")?);
    };
    let current_path = dir.join(name);
    let current = fs::read_to_string(&current_path)?;
    let already_current = [
        "{{party}}",
        "{{crawl}}",
        "{{legend}}",
        "# Session Name — Game Night Sheet",
        "## 1. The Party",
        "[!party]",
        "[!scene]",
        "[!combat]",
    ]
    .iter()
    .all(|s| current.contains(s))
        && ![
            "What this page does",
            "## 4. NPCs",
            "## 3. Secrets and clues",
            "## 3. From last time",
            "## 4. Likely endings",
        ]
        .iter()
        .any(|s| current.contains(s))
        && current.contains("**At the table**");

    let common = |text: &str| {
        [
            "{{party}}",
            "Numbers and cues for behind the screen",
            "Combat 1 — name the encounter",
            "## 1. The characters",
            "## 5. Locations",
            "## 4. NPCs",
            "## 3. Secrets and clues",
            "## 4. Treasure",
            "## 3. From last time",
            "## 4. Likely endings",
        ]
        .iter()
        .any(|s| text.contains(s))
            || (text.contains("[!scene]") && !text.contains("**At the table**"))
            || (text.contains("## 1. The Party") && !text.contains("[!party]"))
    };

    if !already_current {
        let stock = common(&current)
            || current.contains("## ⚔️ Combat 1")
            || current.contains("**Combat in this scene**")
            || (current.contains("[!scene]") && !current.contains("[!combat]"));
        if stock {
            write_if_changed(&dest, template(system, "nightsheet")?)?;
        }
    } else if current_path != dest {
        write_if_changed(&dest, &current)?;
    }
    for extra in &matches {
        if extra.to_lowercase() == "game night sheet.md" {
            continue;
        }
        let path = dir.join(extra);
        let text = if &path == &current_path {
            current.clone()
        } else {
            fs::read_to_string(&path)?
        };
        if common(&text) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Refresh all stock templates in an existing campaign.
pub fn upgrade(root: &Path) -> Result<()> {
    let Some(dir) = directory(root)? else {
        return Ok(());
    };
    let system = SystemId::parse(crate::settings::campaign_settings(root)["system"].as_str());
    night_sheet(&dir, system)?;
    let entries = entries(&dir)?;
    let jobs = [
        ("player", "Player.md", "# *Character Name*"),
        ("npc", "NPC.md", "# *NPC Name*"),
        ("monster", "Monster.md", "# Monster Name"),
        ("gear", "Gear.md", "# Item Name"),
        ("spell", "Spell.md", "# Spell Name"),
        ("place", "Place.md", "# Place Name"),
        ("shop", "Shop.md", "# Shop Name"),
        ("faction", "Faction.md", "# Faction Name"),
        ("recap", "Session Recap.md", "# Session Name — Recap"),
        ("roster", "Party Roster.md", "# Party Roster"),
    ];
    for (kind, dest_name, stock) in jobs {
        let matches = matches(&entries, kind);
        let dest = dir.join(dest_name);
        let Some(name) = current_name(&matches, dest_name) else {
            write_if_changed(&dest, template(system, kind)?)?;
            continue;
        };
        let current_path = dir.join(name);
        let current = fs::read_to_string(&current_path)?;
        if current.contains(stock) {
            write_if_changed(&dest, template(system, kind)?)?;
            if current_path != dest {
                // On case-insensitive filesystems both names refer to the same file.
                let same = current_path
                    .canonicalize()
                    .ok()
                    .zip(dest.canonicalize().ok())
                    .is_some_and(|(a, b)| a == b);
                if !same {
                    fs::remove_file(current_path)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_stock_templates_and_keeps_custom_ones() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("Templates")).unwrap();
        fs::write(root.join("campaign.json"), r#"{"system":"pf2e"}"#).unwrap();
        fs::write(
            root.join("Templates/Night Sheet.md"),
            "# Session Name\n## 1. The characters\n",
        )
        .unwrap();
        fs::write(root.join("Templates/NPC.md"), "# *NPC Name*\nOld template").unwrap();
        fs::write(root.join("Templates/Player.md"), "# My custom hero\n").unwrap();
        upgrade(root).unwrap();
        let read = |name: &str| fs::read_to_string(root.join("Templates").join(name)).unwrap();
        assert_eq!(
            read("Game Night Sheet.md"),
            template(SystemId::Pf2e, "nightsheet").unwrap()
        );
        assert!(!root.join("Templates/Night Sheet.md").exists());
        assert_eq!(read("NPC.md"), template(SystemId::Pf2e, "npc").unwrap());
        assert_eq!(read("Player.md"), "# My custom hero\n");
        assert!(root.join("Templates/Monster.md").is_file());
        upgrade(root).unwrap();
        assert_eq!(read("Player.md"), "# My custom hero\n");
    }
}
