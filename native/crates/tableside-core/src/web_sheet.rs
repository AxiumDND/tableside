//! Web-sheet links stored on character and monster notes.

use crate::files::re;

pub fn can_link(path: &str, markdown: &str) -> bool {
    crate::layout::is_note_ext(&crate::files::extension(path))
        && matches!(
            crate::combat_sheet::classify_note(markdown, path),
            crate::combat_sheet::NoteKind::Pc
                | crate::combat_sheet::NoteKind::Npc
                | crate::combat_sheet::NoteKind::Monster
        )
}

fn is_label(label: &str) -> bool {
    let n = label.trim();
    if re(r"(?i)^(?:beyond|web\s*sheet|live\s*sheet|sheet\s*link)$").is_match(n) {
        return true;
    }
    let compact: String = n
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '*')
        .collect::<String>()
        .to_lowercase();
    compact == "d&dbeyond" || compact == "dndbeyond"
}

/// Canonical URL for a supported character or monster page, or a bare character ID.
pub fn parse(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return None;
    }
    if trimmed.len() >= 2 && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("https://www.dndbeyond.com/characters/{trimmed}"));
    }
    let url = url::Url::parse(trimmed).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if host != "dndbeyond.com" && host != "ddb.ac" {
        return None;
    }
    let path = url.path().trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    if let Some(c) =
        re(r"(?i)^(?:/profile/[^/]+)?/characters/([0-9]+)(?:-[a-z0-9-]+)?(?:/[A-Za-z0-9_-]+)?/?$")
            .captures(path)
    {
        return Some(format!("https://www.dndbeyond.com/characters/{}", &c[1]));
    }
    let c = re(r"(?i)^/(?:homebrew/)?monsters/([A-Za-z0-9][A-Za-z0-9_-]*)(?:/[A-Za-z0-9_-]+)?/?$")
        .captures(path)?;
    let homebrew = if path.to_lowercase().contains("/homebrew/monsters/") {
        "homebrew/"
    } else {
        ""
    };
    Some(format!(
        "https://www.dndbeyond.com/{homebrew}monsters/{}",
        &c[1]
    ))
}

pub fn from_markdown(markdown: &str) -> Option<String> {
    for c in re(r"\|\s*\*\*([^*]+)\*\*\s*\|\s*([^|]+)\|").captures_iter(markdown) {
        if is_label(&c[1]) {
            if let Some(url) = parse(c[2].trim()) {
                return Some(url);
            }
        }
    }
    for m in re(r"(?i)https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+").find_iter(markdown)
    {
        if let Some(url) = parse(m.as_str().trim_end_matches(['.', ',', ';'])) {
            return Some(url);
        }
    }
    None
}

fn web_row(line: &str) -> bool {
    let line = line.trim_end_matches(['\r', '\n']);
    re(r"(?i)^\|\s*\*\*([^*]+)\*\*\s*\|.*\|$")
        .captures(line)
        .is_some_and(|c| is_label(&c[1]))
}

/// Insert or replace the web-sheet row, preserving line endings.
pub fn apply(markdown: &str, raw: &str) -> Option<String> {
    let url = parse(raw)?;
    let row = format!("| **Web sheet** | {url} |");
    let mut replaced = String::new();
    let mut found = false;
    for line in markdown.split_inclusive('\n') {
        if web_row(line) {
            found = true;
            let content = line.trim_end_matches(['\r', '\n']);
            replaced.push_str(&row);
            replaced.push_str(&line[content.len()..]);
        } else {
            replaced.push_str(line);
        }
    }
    if found {
        return Some(replaced);
    }
    let nl = crate::note_cards::newline(markdown);
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        if re(r"^\|[-:| ]+\|\s*$").is_match(content) {
            let end = offset + content.len();
            return Some(format!(
                "{}{}{}{}",
                &markdown[..end],
                nl,
                row,
                &markdown[end..]
            ));
        }
        offset += line.len();
    }
    if let Some(m) =
        re(r"(?i)\[!(?:pc|npc|monster|creature|bestiary|player|character|infobox)\][^\n]*\n")
            .find(markdown)
    {
        let at = m.end();
        return Some(format!(
            "{}{nl}| | |{nl}|---|---|{nl}{row}{nl}{}",
            &markdown[..at],
            &markdown[at..]
        ));
    }
    Some(format!(
        "{}{nl}{nl}| | |{nl}|---|---|{nl}{row}{nl}",
        markdown.trim_end()
    ))
}

/// Remove stored web-sheet links so the note no longer opens a remote sheet.
pub fn unlink(markdown: &str) -> String {
    let mut out = String::new();
    for line in markdown.split_inclusive('\n') {
        if web_row(line) {
            continue;
        }
        let linked =
            re(r"(?i)\[([^\]\n]*)\]\((https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+)\)");
        let next = linked.replace_all(line, |c: &regex::Captures<'_>| {
            if parse(&c[2]).is_some() {
                c[1].to_string()
            } else {
                c[0].to_string()
            }
        });
        let bare = re(
            r"(?i)<https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+>|https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+",
        );
        let next = bare.replace_all(&next, |c: &regex::Captures<'_>| {
            let raw = &c[0];
            let inner = raw
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .unwrap_or(raw);
            let trimmed = inner.trim_end_matches(['.', ',', ';']);
            if parse(trimmed).is_some() {
                inner[trimmed.len()..].to_string()
            } else {
                raw.to_string()
            }
        });
        out.push_str(&next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_updates_and_unlinks_character_sheets() {
        let note = "# Mara\n[!pc]\n| | |\n|---|---|\n| **AC** | 14 |\n[!/pc]\n";
        let linked = apply(note, "https://www.dndbeyond.com/characters/12345-mara").unwrap();
        assert_eq!(
            from_markdown(&linked).as_deref(),
            Some("https://www.dndbeyond.com/characters/12345")
        );
        let updated = apply(&linked, "https://dndbeyond.com/monsters/16965-goblin").unwrap();
        assert_eq!(updated.matches("**Web sheet**").count(), 1);
        assert_eq!(
            from_markdown(&updated).as_deref(),
            Some("https://www.dndbeyond.com/monsters/16965-goblin")
        );
        assert_eq!(unlink(&updated), note);
        let bare = "# Mara\nSee [her sheet](https://ddb.ac/characters/99).\nhttps://example.com\n";
        let removed = unlink(bare);
        assert_eq!(from_markdown(&removed), None);
        assert!(removed.contains("See her sheet."));
        assert!(removed.contains("https://example.com"));
        assert!(parse("https://example.com/characters/123").is_none());
        assert!(can_link(
            "Party/PC — Mara.md",
            "# Mara\n[!pc]\n| **AC** | 14 |\n[!/pc]\n"
        ));
        assert!(!can_link(
            "Party/Party Notes.md",
            "# Party Notes\n\nNeed torches.\n"
        ));
        assert!(!can_link("Places/Tower.md", "# Tower\n"));
    }
}
