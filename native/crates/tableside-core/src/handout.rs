use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::layout::canonical_folder;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerHandout {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub facts: Vec<(String, String)>,
    #[serde(default)]
    pub body: String,
}

pub fn is_handout_sheet(path: &str) -> bool {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    parts.len() > 1
        && parts[..parts.len() - 1].iter().any(|p| {
            matches!(
                canonical_folder(p).as_str(),
                "gear" | "spells" | "places" | "factions"
            )
        })
}

fn kind(raw: &str) -> String {
    let k = raw.trim().to_lowercase();
    match k.as_str() {
        "gm-only" | "gm_only" | "gmonly" | "secret" => "gmonly".into(),
        "read-aloud" | "read_aloud" | "flavor" => "readaloud".into(),
        "location" | "site" => "place".into(),
        "inn" | "store" => "shop".into(),
        "item" | "equipment" => "gear".into(),
        "body" => "text".into(),
        "summary" => "abstract".into(),
        _ => k,
    }
}

fn safe(k: &str) -> bool {
    // Custom callouts are player-facing; known DM and scene blocks are not.
    !matches!(
        k,
        "gmonly"
            | "crawl"
            | "opening"
            | "legend"
            | "tale"
            | "chronicle"
            | "gallery"
            | "slides"
            | "sequence"
            | "video"
            | "clip"
            | "film"
            | "phone"
            | "call"
            | "incoming"
            | "hyperspace"
            | "jump"
            | "lightspeed"
            | "scene"
            | "beat"
            | "combat"
            | "encounter"
            | "fight"
            | "party"
            | "roster"
            | "pcs"
            | "links"
            | "toc"
            | "contents"
            | "treasure"
            | "loot"
            | "hoard"
            | "pc"
            | "player"
            | "character"
            | "npc"
            | "monster"
            | "creature"
            | "bestiary"
            | "calendar"
            | "almanac"
            | "datebook"
    )
}

/// Infoboxes contribute facts and subtitles, while their other text stays out of the handout.
fn infobox_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|')
        || t.starts_with("## ")
        || t.starts_with("### ")
        || crate::files::re(
            r"(?i)^(Weight|Cost|Rarity|Attunement|Damage|Properties|Type|School|Level|Range|Components|Duration|Casting Time|Armor Class|Category)\s*:",
        )
        .is_match(t)
}

fn strip_comments(markdown: &str) -> String {
    let mut out = String::new();
    let mut rest = markdown;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(end) => rest = &rest[start + 4 + end + 3..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.replace('\r', "")
}

/// Keep only player-facing lines. Hidden blocks remain hidden until their matching close.
fn safe_lines(markdown: &str, include_secrets: bool) -> Vec<String> {
    let open = Regex::new(r"^\[!([A-Za-z][\w-]*)\][+-]?\s*(.*)$").unwrap();
    let close = Regex::new(r"^\[!(?:/([A-Za-z][\w-]*)|[Ee][Nn][Dd]([A-Za-z]*))\]\s*$").unwrap();
    let mut out = Vec::new();
    // (kind, visible)
    let mut stack: Vec<(String, bool)> = Vec::new();
    let text = strip_comments(markdown);
    let mut lines = text.lines().peekable();

    if lines.peek().map(|l| l.trim() == "---").unwrap_or(false) {
        lines.next();
        for line in lines.by_ref() {
            if line.trim() == "---" {
                break;
            }
        }
    }

    while let Some(raw) = lines.next() {
        let trimmed = raw.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('>') {
            if let Some(caps) = open.captures(rest.trim()) {
                let k = kind(&caps[1]);
                let mut inner = Vec::new();
                while let Some(next) = lines.peek() {
                    if let Some(rest) = next.trim_start().strip_prefix('>') {
                        inner.push(rest.trim_start_matches(' '));
                        lines.next();
                    } else {
                        break;
                    }
                }
                if stack.iter().all(|(_, v)| *v) && (safe(&k) || (include_secrets && k == "gmonly")) {
                    let title = caps[2].trim();
                    let in_infobox = k == "infobox" || stack.iter().any(|(k, _)| k == "infobox");
                    if !title.is_empty() && k != "readaloud" && !in_infobox {
                        out.push(title.to_string());
                    }
                    let nested = safe_lines(&inner.join("\n"), include_secrets);
                    out.extend(
                        nested
                            .into_iter()
                            .filter(|line| !in_infobox || infobox_line(line)),
                    );
                    out.push(String::new());
                }
                continue;
            }
        }
        if let Some(caps) = close.captures(trimmed) {
            let name = caps
                .get(1)
                .or_else(|| caps.get(2))
                .map(|m| kind(m.as_str()))
                .unwrap_or_default();
            if let Some((top, _)) = stack.last() {
                if name.is_empty() || *top == name {
                    stack.pop();
                    out.push(String::new());
                }
            }
            continue;
        }
        if let Some(caps) = open.captures(trimmed) {
            let k = kind(&caps[1]);
            let visible = stack.iter().all(|(_, v)| *v) && (safe(&k) || (include_secrets && k == "gmonly"));
            let title = caps[2].trim();
            if visible
                && !title.is_empty()
                && k != "readaloud"
                && k != "infobox"
                && !stack.iter().any(|(k, _)| k == "infobox")
            {
                out.push(title.to_string());
            }
            stack.push((k, visible));
            continue;
        }
        if stack.iter().all(|(_, v)| *v)
            && (!stack.iter().any(|(k, _)| k == "infobox") || infobox_line(raw))
        {
            out.push(raw.to_string());
        }
    }
    out
}

pub fn plain(markdown: &str) -> String {
    let replacements: &[(&str, &str)] = &[
        (r"!\[\[[^\]]*\]\]", ""),
        (r"!\[[^\]]*\]\([^)]*\)", ""),
        (r"\[\[[^\]|]+\|([^\]]+)\]\]", "$1"),
        (r"\[\[([^\]]+)\]\]", "$1"),
        (r"\[([^\]]+)\]\([^)]*\)", "$1"),
        (r"(?m)^#{1,6}\s+", ""),
        (r"\*\*(.*?)\*\*", "$1"),
        (r"__(.*?)__", "$1"),
        (r"\*(.*?)\*", "$1"),
        (r"_(.*?)_", "$1"),
        (r"`([^`]*)`", "$1"),
        (r"(?m)^>\s?", ""),
        (r"\n{3,}", "\n\n"),
    ];
    let mut text = markdown.to_string();
    for (pattern, replacement) in replacements {
        text = Regex::new(pattern)
            .unwrap()
            .replace_all(&text, *replacement)
            .into_owned();
    }
    text.trim().to_string()
}

pub fn build_handout(path: &str, markdown: &str) -> Option<PlayerHandout> {
    build_handout_with_secrets(path, markdown, false)
}

pub fn build_handout_with_secrets(
    path: &str,
    markdown: &str,
    include_secrets: bool,
) -> Option<PlayerHandout> {
    if !is_handout_sheet(path) {
        return None;
    }
    let lines = safe_lines(markdown, include_secrets);
    let shop = markdown.to_lowercase().contains("[!shop]")
        || markdown.to_lowercase().contains("**proprietor**")
        || lines.iter().any(|l| l.trim().starts_with("## Stock"));
    let fact = Regex::new(r"^\|\s*\*\*(.+?)\*\*\s*\|\s*(.*?)\s*\|\s*$").unwrap();
    let line_fact = Regex::new(
        r"(?i)^(Weight|Cost|Rarity|Attunement|Damage|Properties|Type|School|Level|Range|Components|Duration|Casting Time|Armor Class|Category)\s*:\s*(.+)$",
    )
    .unwrap();
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let gazetteer = parts[..parts.len().saturating_sub(1)]
        .iter()
        .any(|p| matches!(canonical_folder(p).as_str(), "places" | "factions"));

    let mut handout = PlayerHandout::default();
    let mut body = Vec::new();
    let mut skipping_stock = false;
    for line in &lines {
        let t = line.trim();
        if shop && t.starts_with("## Stock") {
            skipping_stock = true;
            continue;
        }
        if skipping_stock {
            if t.starts_with('#') {
                skipping_stock = false;
            } else {
                continue;
            }
        }
        if let Some(h) = t.strip_prefix("# ") {
            if handout.title.is_empty() {
                handout.title = plain(h);
            }
            continue;
        }
        if handout.subtitle.is_empty() && (t.starts_with("## ") || t.starts_with("### ")) {
            handout.subtitle = plain(t);
            continue;
        }
        if let Some(c) = fact.captures(t) {
            let label = c[1].trim();
            let value = plain(&c[2]);
            if !value.is_empty()
                && value != "—"
                && value != "-"
                && !label.eq_ignore_ascii_case("standing")
            {
                handout.facts.push((label.to_string(), value));
            }
            continue;
        }
        if t.starts_with('|') {
            continue;
        }
        if !gazetteer {
            if let Some(c) = line_fact.captures(t) {
                handout.facts.push((c[1].to_string(), plain(&c[2])));
                continue;
            }
        }
        body.push(line.as_str());
    }
    if handout.title.is_empty() {
        let file = parts.last().copied().unwrap_or(path);
        handout.title = file
            .rsplit_once('.')
            .map(|(a, _)| a)
            .unwrap_or(file)
            .to_string();
    }
    handout.body = plain(&body.join("\n"));
    Some(handout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handouts_hide_secrets_and_shop_stock() {
        let md = include_str!("../../../../examples/greystead/Places/The Grey Mare.md");
        let h = build_handout("Places/The Grey Mare.md", md).unwrap();
        assert_eq!(h.title, "The Grey Mare");
        assert!(h.body.contains("Smoke, wet wool"));
        assert!(!h.body.contains("Grey-cloak"));
        assert!(!h.body.contains("Small Ale"));
        assert!(h.facts.iter().any(|(k, v)| k == "Type" && v == "Tavern"));
        assert!(!h.facts.iter().any(|(k, _)| k == "Standing"));

        let h = build_handout(
            "Gear/Item.md",
            "# Item\n[!note]\nPublic text\n[!secret]\n## Hidden subtitle\n| **Type** | Hidden |\n[!/secret]\n[!/note]\n> [!gmonly]\n> Quoted secret\n<!-- comment -->\n[!combat]\nFight\n[!/combat]",
        )
        .unwrap();
        assert_eq!(h.body, "Public text");
        assert!(h.subtitle.is_empty());
        assert!(h.facts.is_empty());
        assert!(build_handout("Sessions/Session 1.md", "# Session").is_none());
    }
    #[test]
    fn handouts_include_legacy_infobox_facts_and_custom_callouts() {
        let md = "# Tower\n[!infobox] Details\n### An old tower\n| **Type** | Ruin |\nInternal description\n[!gmonly]\n| **Owner** | Hidden villain |\n[!/gmonly]\n[!/infobox]\n[!rumor] Rumor\nThe bell rings at night.\n[!/rumor]\n> [!infobox]\n> | **Region** | North |\n\n> [!custom] Sign\n> Keep out.\n\n[!encounter]\nAmbush\n[!/encounter]";
        let h = build_handout("Places/Tower.md", md).unwrap();
        assert_eq!(h.subtitle, "An old tower");
        assert_eq!(
            h.facts,
            vec![
                ("Type".to_string(), "Ruin".to_string()),
                ("Region".to_string(), "North".to_string())
            ]
        );
        assert!(h.body.contains("The bell rings at night."));
        assert!(h.body.contains("Keep out."));
        for hidden in ["Internal description", "Hidden villain", "Ambush", "Details"] {
            assert!(!h.body.contains(hidden), "{hidden}");
        }
    }

    #[test]
    fn handouts_include_gm_notes_only_when_requested() {
        let md = "# Tower\nPublic text\n[!gmonly]\nThe king is a ghost.\n[!combat]\nHidden combat\n[!/combat]\n[!/gmonly]\n> [!secret]\n> Hidden door.\n";
        let safe = build_handout("Places/Tower.md", md).unwrap();
        assert!(!safe.body.contains("ghost"));
        assert!(!safe.body.contains("Hidden door"));
        let all = build_handout_with_secrets("Places/Tower.md", md, true).unwrap();
        assert!(all.body.contains("Public text"));
        assert!(all.body.contains("ghost"));
        assert!(all.body.contains("Hidden door"));
        assert!(!all.body.contains("Hidden combat"));
    }
}
