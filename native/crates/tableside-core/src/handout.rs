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
    matches!(
        k,
        "readaloud"
            | "note"
            | "tip"
            | "warning"
            | "example"
            | "abstract"
            | "info"
            | "success"
            | "danger"
            | "text"
            | "gear"
            | "spell"
            | "place"
            | "shop"
            | "faction"
    )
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
                    if !title.is_empty() && k != "readaloud" {
                        out.push(title.to_string());
                    }
                    out.extend(safe_lines(&inner.join("\n"), include_secrets));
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
            if visible && !title.is_empty() && k != "readaloud" {
                out.push(title.to_string());
            }
            stack.push((k, visible));
            continue;
        }
        if stack.iter().all(|(_, v)| *v) {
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
}

mod keyboard {

use crate::files::re;
use crate::layout::canonical_folder;

const SAFE: &[&str] = &[
    "readaloud",
    "note",
    "tip",
    "warning",
    "example",
    "abstract",
    "info",
    "success",
    "danger",
    "text",
    "gear",
    "spell",
    "place",
    "shop",
    "faction",
];

fn canonical(kind: &str) -> String {
    match kind
        .trim()
        .trim_end_matches(['+', '-'])
        .to_lowercase()
        .as_str()
    {
        "secret" | "gm-only" | "gm_only" | "gm" => "gmonly".into(),
        "flavor" | "read-aloud" | "read_aloud" => "readaloud".into(),
        "item" | "equipment" => "gear".into(),
        "location" | "site" => "place".into(),
        "summary" => "abstract".into(),
        other => other.to_string(),
    }
}

pub fn build(path: &str, markdown: &str, include_secrets: bool) -> Option<(String, String)> {
    let folders: Vec<&str> = path.split('/').collect();
    let allowed = folders[..folders.len().saturating_sub(1)].iter().any(|p| {
        matches!(
            canonical_folder(p).as_str(),
            "gear" | "spells" | "places" | "factions"
        )
    });
    if !allowed {
        return None;
    }
    let mut text = re(r"(?s)<!--.*?(-->|$)")
        .replace_all(markdown, "")
        .into_owned();
    if text.starts_with("---\n") || text.starts_with("---\r\n") {
        let lines: Vec<&str> = text.lines().collect();
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            text = lines[end + 2..].join("\n");
        }
    }
    let title = re(r"(?m)^#\s+(.+)$")
        .captures(&text)
        .map(|c| c[1].replace('*', "").trim().to_string())
        .unwrap_or_else(|| crate::files::stem(path));

    let mut out: Vec<String> = Vec::new();
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut quote_stack: Vec<(String, bool)> = Vec::new();
    let mut fence = false;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with("```") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        let quoted = trimmed.starts_with('>');
        let mut line = trimmed;
        while let Some(rest) = line.strip_prefix('>') {
            line = rest.trim_start();
        }
        if !quoted {
            quote_stack.clear();
        }
        if let Some(c) = re(r"^\[!/([^\]]+)\]$").captures(line) {
            let kind = canonical(&c[1]);
            if let Some(i) = stack.iter().rposition(|(k, _)| *k == kind) {
                stack.truncate(i);
            }
            continue;
        }
        if let Some(c) = re(r"^\[!([^\]/]+)\]\s*(.*)$").captures(line) {
            let kind = canonical(&c[1]);
            let visible = SAFE.contains(&kind.as_str()) || (include_secrets && kind == "gmonly");
            let hidden = stack.iter().chain(quote_stack.iter()).any(|(_, v)| !v);
            if visible && !hidden && !c[2].trim().is_empty() && kind != "readaloud" {
                out.push(c[2].trim().to_string());
            }
            if quoted {
                quote_stack.push((kind, visible));
            } else {
                stack.push((kind, visible));
            }
            continue;
        }
        if stack.iter().chain(quote_stack.iter()).any(|(_, v)| !v) {
            continue;
        }
        if line.starts_with("# ") {
            continue;
        }
        if let Some(c) = re(r"^\|\s*\*\*(.+?)\*\*\s*\|\s*(.*?)\s*\|\s*$").captures(line) {
            let label = c[1].trim();
            let value = c[2].trim();
            if !value.is_empty() && !label.eq_ignore_ascii_case("standing") {
                out.push(format!("{label}: {value}"));
            }
            continue;
        }
        if line.starts_with('|') {
            continue;
        }
        out.push(line.to_string());
    }
    let mut body = out.join("\n");
    for (pattern, replacement) in [
        (r"!\[\[[^\]]+\]\]", ""),
        (r"!\[[^\]]*\]\([^)]+\)", ""),
        (r"\[\[[^\]|]+\|([^\]]+)\]\]", "$1"),
        (r"\[\[([^\]]+)\]\]", "$1"),
        (r"\[([^\]]+)\]\([^)]+\)", "$1"),
        (r"(?m)^#{1,6}\s+", ""),
        (r"\*\*|__", ""),
        (r"\*([^*\n]+)\*", "$1"),
        (r"`", ""),
        (r"\n{3,}", "\n\n"),
    ] {
        body = re(pattern).replace_all(&body, replacement).into_owned();
    }
    Some((title, body.trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_secrets_unless_requested() {
        let note = "# Tower\nA tall tower.\n\n[!note]\n[!gmonly]\nThe king is a ghost.\n[!/gmonly]\n[!/note]\n\n> [!secret]\n> Hidden door.\n\n```statblock\nhp: 10\n```\n";
        let (title, body) = build("Places/Tower.md", note, false).unwrap();
        assert_eq!(title, "Tower");
        assert!(body.contains("A tall tower."));
        assert!(!body.contains("ghost"));
        assert!(!body.contains("Hidden door"));
        assert!(!body.contains("hp:"));
        let (_, all) = build("Places/Tower.md", note, true).unwrap();
        assert!(all.contains("ghost"));
        assert!(build("Sessions/One.md", note, false).is_none());
    }
}

}

pub use keyboard::build;
