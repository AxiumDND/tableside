//! Web-sheet links stored on Party, NPC, and Bestiary notes.

use std::sync::OnceLock;

use regex::Regex;
use url::Url;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid web-sheet pattern"))
}

macro_rules! regex {
    ($pattern:expr) => {{
        static CELL: OnceLock<Regex> = OnceLock::new();
        re(&CELL, $pattern)
    }};
}

pub fn is_party_note(path: &str) -> bool {
    path.replace('\\', "/")
        .split('/')
        .any(|part| crate::layout::canonical_folder(part) == "party")
}

pub fn can_link_web_sheet(path: &str) -> bool {
    path.replace('\\', "/").split('/').any(|part| {
        matches!(
            crate::layout::canonical_folder(part).as_str(),
            "party" | "npcs" | "bestiary"
        )
    })
}

fn is_fact_label(label: &str) -> bool {
    let n = label.trim();
    if regex!(r"(?i)^(?:beyond|web\s*sheet|live\s*sheet|sheet\s*link)$").is_match(n) {
        return true;
    }
    let compact: String = n
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '*')
        .collect::<String>()
        .to_lowercase();
    compact == "d&dbeyond" || compact == "dndbeyond"
}

/// Accept a character URL, monster page, ddb.ac short link, or a bare character id.
pub fn parse_web_sheet_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return None;
    }
    if trimmed.len() >= 2 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("https://www.dndbeyond.com/characters/{trimmed}"));
    }
    let parsed = Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let hostname = parsed.host_str()?.to_ascii_lowercase();
    let host = hostname.strip_prefix("www.").unwrap_or(&hostname);
    if host != "dndbeyond.com" && host != "ddb.ac" {
        return None;
    }
    let path = parsed.path().trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    if let Some(c) = regex!(
        r"(?i)^(?:/profile/[^/]+)?/characters/([0-9]+)(?:-[a-z0-9-]+)?(?:/[A-Za-z0-9_-]+)?/?$"
    )
    .captures(path)
    {
        return Some(format!("https://www.dndbeyond.com/characters/{}", &c[1]));
    }
    let c =
        regex!(r"(?i)^/(?:homebrew/)?monsters/([A-Za-z0-9][A-Za-z0-9_-]*)(?:/[A-Za-z0-9_-]+)?/?$")
            .captures(path)?;
    let homebrew = path.to_ascii_lowercase().starts_with("/homebrew/monsters/");
    Some(if homebrew {
        format!("https://www.dndbeyond.com/homebrew/monsters/{}", &c[1])
    } else {
        format!("https://www.dndbeyond.com/monsters/{}", &c[1])
    })
}

pub fn web_sheet_url_from_markdown(markdown: &str) -> Option<String> {
    for c in regex!(r"\|\s*\*\*([^*]+)\*\*\s*\|\s*([^|]+)\|").captures_iter(markdown) {
        if is_fact_label(&c[1]) {
            if let Some(url) = parse_web_sheet_url(c[2].trim()) {
                return Some(url);
            }
        }
    }
    for m in
        regex!(r"(?i)https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+").find_iter(markdown)
    {
        if let Some(url) = parse_web_sheet_url(m.as_str().trim_end_matches(['.', ',', ';'])) {
            return Some(url);
        }
    }
    None
}

/// Insert or replace the web-sheet row on a PC, NPC, or monster sheet.
pub fn apply_web_sheet_url(markdown: &str, raw_url: &str) -> Option<String> {
    let url = parse_web_sheet_url(raw_url)?;
    let row = format!("| **Web sheet** | {url} |");
    let mut found = false;
    let replaced = regex!(r"(?im)^\|\s*\*\*([^*]+)\*\*\s*\|.*\|(\r?)$")
        .replace_all(markdown, |c: &regex::Captures<'_>| {
            if is_fact_label(&c[1]) {
                found = true;
                format!("{row}{}", &c[2])
            } else {
                c[0].to_string()
            }
        })
        .into_owned();
    if found {
        return Some(replaced);
    }
    if let Some(m) = regex!(r"(?m)^\|[-:| ]+\|[ \t]*\r?$").find(markdown) {
        let text = m.as_str();
        let (end, newline) = if text.ends_with('\r') {
            (m.end() - 1, "\r\n")
        } else {
            (m.end(), "\n")
        };
        return Some(format!(
            "{}{newline}{row}{}",
            &markdown[..end],
            &markdown[end..]
        ));
    }
    let newline = if markdown.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = format!("{newline}| | |{newline}|---|---|{newline}{row}{newline}");
    if let Some(m) =
        regex!(r"(?i)\[!(?:pc|npc|monster|creature|bestiary|player|character|infobox)\][^\n]*\n")
            .find(markdown)
    {
        return Some(format!(
            "{}{block}{}",
            &markdown[..m.end()],
            &markdown[m.end()..]
        ));
    }
    Some(format!("{}{newline}{block}", markdown.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_character_and_monster_pages() {
        for (input, expected) in [
            (
                "https://www.dndbeyond.com/characters/12345678-aria-vale",
                "https://www.dndbeyond.com/characters/12345678",
            ),
            (
                "https://www.dndbeyond.com/profile/Ada/characters/99",
                "https://www.dndbeyond.com/characters/99",
            ),
            (
                "https://ddb.ac/characters/99/AbCdEf",
                "https://www.dndbeyond.com/characters/99",
            ),
            ("44556677", "https://www.dndbeyond.com/characters/44556677"),
            (
                "https://www.dndbeyond.com/monsters/16780-goblin",
                "https://www.dndbeyond.com/monsters/16780-goblin",
            ),
            (
                "https://www.dndbeyond.com/homebrew/monsters/12345",
                "https://www.dndbeyond.com/homebrew/monsters/12345",
            ),
        ] {
            assert_eq!(
                parse_web_sheet_url(input).as_deref(),
                Some(expected),
                "{input}"
            );
        }
        for input in [
            "",
            "https://www.dndbeyond.com/spells/fireball",
            "https://example.com/characters/1",
            "https://dndbeyond.com.example.com/characters/1",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://www.dndbeyond.com/characters/1\nhttps://evil.test",
        ] {
            assert_eq!(parse_web_sheet_url(input), None, "{input}");
        }
    }

    #[test]
    fn adds_reads_and_updates_saved_links() {
        let base = "[!pc]\n| | |\n|---|---|\n| **Player** | Sam |\n[!/pc]\nSee https://www.dndbeyond.com/monsters/wolf.";
        assert_eq!(
            web_sheet_url_from_markdown(base).as_deref(),
            Some("https://www.dndbeyond.com/monsters/wolf")
        );
        let first = apply_web_sheet_url(base, "https://www.dndbeyond.com/characters/7").unwrap();
        assert_eq!(
            web_sheet_url_from_markdown(&first).as_deref(),
            Some("https://www.dndbeyond.com/characters/7")
        );
        let next = apply_web_sheet_url(&first, "88").unwrap();
        assert_eq!(next.matches("Web sheet").count(), 1);
        assert_eq!(
            web_sheet_url_from_markdown(&next).as_deref(),
            Some("https://www.dndbeyond.com/characters/88")
        );
        assert_eq!(apply_web_sheet_url(&next, "88").unwrap(), next);
        assert!(
            apply_web_sheet_url("# Aria", "https://www.dndbeyond.com/spells/fireball").is_none()
        );

        for base in [
            "# Aria\n",
            "[!npc] Hale\nA fence.\n",
            "# Wolf\r\n\r\n| | |\r\n|---|---|\r\n",
        ] {
            let saved =
                apply_web_sheet_url(base, "https://www.dndbeyond.com/monsters/scout").unwrap();
            let updated =
                apply_web_sheet_url(&saved, "https://www.dndbeyond.com/monsters/wolf").unwrap();
            assert_eq!(updated.matches("Web sheet").count(), 1);
            assert_eq!(
                web_sheet_url_from_markdown(&updated).as_deref(),
                Some("https://www.dndbeyond.com/monsters/wolf")
            );
        }
    }

    #[test]
    fn links_are_editable_on_character_and_monster_notes() {
        for path in ["Party/A.md", "PCs/A.md", "NPCs/A.md", "Bestiary/Wolf.md"] {
            assert!(can_link_web_sheet(path));
        }
        assert!(!can_link_web_sheet("Sessions/One.md"));
    }
}
