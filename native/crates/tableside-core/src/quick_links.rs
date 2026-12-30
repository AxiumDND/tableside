//! Campaign sheets and portraits listed by the Quick links bar.

use std::collections::HashMap;

use crate::campaign::{read_note, Campaign, CampaignTreeNode};
use crate::files::re;
use crate::layout::{canonical_folder, is_image_ext, is_note_ext};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSheet {
    pub name: String,
    pub path: String,
    pub ac: String,
    pub save_dc: String,
    pub passive_perception: String,
    pub portrait: Option<String>,
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

fn strip_ext(path: &str) -> &str {
    match path.rfind('.') {
        Some(i) if i + 1 < path.len() => &path[..i],
        _ => path,
    }
}

fn extension(path: &str) -> String {
    let name = basename(path);
    name.rfind('.')
        .map(|i| name[i..].to_lowercase())
        .unwrap_or_default()
}

pub fn tree_files(tree: &[CampaignTreeNode]) -> Vec<String> {
    fn walk(nodes: &[CampaignTreeNode], out: &mut Vec<String>) {
        for node in nodes {
            if node.kind == "file" {
                out.push(node.relative_path.clone());
            }
            if let Some(children) = &node.children {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out);
    out
}

pub fn campaign_notes(campaign: &Campaign) -> Vec<String> {
    tree_files(&campaign.tree)
        .into_iter()
        .filter(|p| is_note_ext(&extension(p)))
        .collect()
}

fn without_pc_prefix(stem: &str) -> String {
    re(r"(?i)^pc\s*[—–-]\s*")
        .replace(stem, "")
        .trim()
        .to_string()
}

pub fn display_name(path: &str) -> String {
    let path = path.replace('\\', "/");
    without_pc_prefix(strip_ext(basename(&path)))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GlanceStats {
    pub ac: String,
    pub save_dc: String,
    pub passive_perception: String,
}

pub fn glance_stats(markdown: &str) -> GlanceStats {
    let mut fields: HashMap<String, String> = HashMap::new();
    let row = re(r"^\s*\|\s*\*\*(.+?)\*\*\s*\|\s*(.*?)\s*\|\s*$");
    for line in markdown.replace('\r', "").split('\n') {
        let Some(c) = row.captures(line) else {
            continue;
        };
        let label = c[1]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let value = re(r"!\[\[[^\]]*\]\]").replace_all(&c[2], "");
        let value = re(r"\[\[[^\]|]+\|([^\]]+)\]\]").replace_all(&value, "${1}");
        let value = re(r"\[\[([^\]]+)\]\]").replace_all(&value, "${1}");
        let value = value.trim().to_string();
        if !label.is_empty() && !value.is_empty() {
            fields.insert(label, value);
        }
    }
    let pick = |keys: &[&str]| -> String {
        keys.iter()
            .find_map(|k| fields.get(*k).filter(|v| !v.is_empty()))
            .cloned()
            .unwrap_or_default()
    };
    let first = |values: Vec<String>| {
        values
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    };
    let ac = re(r"(?im)^ac:\s*(.+)$")
        .captures(markdown)
        .map(|c| {
            let mut v = c[1].trim();
            if let Some(rest) = v.strip_prefix(['"', '\'']) {
                v = rest;
            }
            if let Some(rest) = v.strip_suffix(['"', '\'']) {
                v = rest;
            }
            v.to_string()
        })
        .unwrap_or_default();
    let passive = re(r"(?i)passive Perception\s+([0-9]+)")
        .captures(markdown)
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    GlanceStats {
        ac: first(vec![pick(&["ac"]), ac, pick(&["health"])]),
        save_dc: pick(&["save dc", "spell save dc", "spell dc", "spell save"]),
        passive_perception: first(vec![
            pick(&["passive perception", "pp", "passive perc"]),
            passive,
            pick(&["perception"]),
        ]),
    }
}

fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .replace(['—', '–', '−'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.strip_prefix("./").unwrap_or(&path);
    path.trim_start_matches('/').to_string()
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return value.to_string();
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) else {
                return value.to_string();
            };
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

fn resolve_image(reference: &str, note: &str, images: &[String]) -> Option<String> {
    let mut cleaned = reference.split('|').next().unwrap_or("");
    cleaned = cleaned.strip_prefix('<').unwrap_or(cleaned);
    cleaned = cleaned.strip_suffix('>').unwrap_or(cleaned);
    let mut cleaned = decode(&normalize(cleaned.trim()));
    if cleaned.is_empty() {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("file:///") || lower.starts_with("app://") {
        cleaned = decode(basename(&cleaned));
    }
    let find = |f: &dyn Fn(&String) -> bool| images.iter().find(|i| f(i)).cloned();
    let target = fold(&cleaned);
    if let Some(found) = find(&|i| fold(i) == target) {
        return Some(found);
    }
    let mut stack: Vec<&str> = Vec::new();
    let dir = parent(note);
    for part in dir
        .split('/')
        .chain(cleaned.split('/'))
        .filter(|p| !p.is_empty() && *p != ".")
    {
        if part == ".." {
            stack.pop();
        } else {
            stack.push(part);
        }
    }
    let beside = fold(&stack.join("/"));
    if let Some(found) = find(&|i| fold(i) == beside) {
        return Some(found);
    }
    let base = fold(basename(&cleaned));
    if let Some(found) = find(&|i| fold(basename(i)) == base) {
        return Some(found);
    }
    let no_ext = strip_ext(&base);
    if let Some(found) =
        find(&|i| fold(strip_ext(basename(i))) == no_ext && parent(i) == parent(note))
    {
        return Some(found);
    }
    find(&|i| fold(strip_ext(basename(i))) == no_ext)
}

pub fn portrait_for_note(note: &str, images: &[String]) -> Option<String> {
    let note = normalize(note);
    let stem = strip_ext(basename(&note));
    let without_pc = without_pc_prefix(stem);
    if let Some(found) = resolve_image(stem, &note, images) {
        return Some(found);
    }
    if !without_pc.is_empty() && without_pc != stem {
        return resolve_image(&without_pc, &note, images);
    }
    None
}

fn in_folder(path: &str, folder: &str) -> bool {
    path.replace('\\', "/")
        .split('/')
        .any(|part| canonical_folder(part) == folder)
}

fn sheet(path: &str) -> QuickSheet {
    QuickSheet {
        name: display_name(strip_ext(basename(path))),
        path: path.to_string(),
        ac: String::new(),
        save_dc: String::new(),
        passive_perception: String::new(),
        portrait: None,
    }
}

pub fn party(campaign: &Campaign) -> Vec<QuickSheet> {
    let mut rows: Vec<QuickSheet> = campaign_notes(campaign)
        .into_iter()
        .filter(|p| {
            in_folder(p, "party")
                && crate::combat_sheet::is_pc_sheet(
                    &read_note(&campaign.folder, p).unwrap_or_default(),
                    p,
                )
        })
        .map(|p| {
            let mut row = sheet(&p);
            let stats = glance_stats(&read_note(&campaign.folder, &p).unwrap_or_default());
            row.ac = stats.ac;
            row.save_dc = stats.save_dc;
            row.passive_perception = stats.passive_perception;
            row
        })
        .collect();
    rows.sort_by_key(|r| r.name.to_lowercase());
    rows
}

pub fn npcs(campaign: &Campaign) -> Vec<QuickSheet> {
    let files = tree_files(&campaign.tree);
    let images: Vec<String> = files
        .iter()
        .filter(|p| is_image_ext(&extension(p)))
        .cloned()
        .collect();
    let mut rows: Vec<QuickSheet> = files
        .iter()
        .filter(|p| is_note_ext(&extension(p)) && in_folder(p, "npcs"))
        .filter(|p| {
            !matches!(
                strip_ext(basename(p)).to_lowercase().as_str(),
                "npcs" | "index" | "readme" | "roster"
            )
        })
        .filter(|p| {
            crate::combat_sheet::classify_note(
                &read_note(&campaign.folder, p).unwrap_or_default(),
                p,
            ) == crate::combat_sheet::NoteKind::Npc
        })
        .map(|p| {
            let mut row = sheet(p);
            row.portrait = portrait_for_note(p, &images);
            row
        })
        .collect();
    rows.sort_by_key(|r| r.name.to_lowercase());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_infobox_and_fallback_stats() {
        let stats = glance_stats(
            "| **AC** | 16 |\n| **Spell Save DC** | 14 |\n| **Passive Perception** | [[Skills|13]] |",
        );
        assert_eq!(stats.ac, "16");
        assert_eq!(stats.save_dc, "14");
        assert_eq!(stats.passive_perception, "13");
        let fallback = glance_stats("---\nac: \"12\"\n---\nsenses: passive Perception 11");
        assert_eq!(fallback.ac, "12");
        assert_eq!(fallback.passive_perception, "11");
        assert_eq!(fallback.save_dc, "");
    }

    #[test]
    fn lists_sample_party_and_npc_portraits() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let campaign = crate::campaign::load_campaign(&folder).unwrap();
        let party = party(&campaign);
        assert!(!party.is_empty());
        assert!(party
            .iter()
            .all(|p| !p.name.starts_with("PC — ") && !p.path.to_lowercase().contains("roster")));
        let npcs = npcs(&campaign);
        let alden = npcs.iter().find(|n| n.name == "Alden Crowe").unwrap();
        assert_eq!(alden.portrait.as_deref(), Some("NPCs/Art/Alden Crowe.webp"));
        assert!(npcs.iter().any(|n| n.portrait.is_none()));
    }
}
