//! Player-facing details for the handout keyboard shortcut.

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
