//! Rename saved notes to match their titles and keep references working.

use std::fs;
use std::io::Result;
use std::path::Path;

use crate::files::{self, re};
use crate::layout::{canonical_folder, is_note_ext, should_skip_campaign_dir};
use crate::wiki;

fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control()
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        "Untitled".into()
    } else {
        cleaned
    }
}

fn clean_stem(name: &str) -> String {
    files::strip_md(&sanitize(name)).to_string()
}

pub fn desired_stem(relative: &str, markdown: &str) -> Option<String> {
    let heading = re(r"(?m)^#\s+\*?(.+?)\*?\s*$").captures(markdown)?;
    let title = heading[1].replace('*', "").trim().to_string();
    if title.is_empty() || re(r"(?i)!\[\[|\]\]|\.(png|jpe?g|webp|gif|svg)\b").is_match(&title) {
        return None;
    }
    let placeholders = [
        "character name",
        "npc name",
        "monster name",
        "spell name",
        "item name",
        "session name",
        "party roster",
        "map name",
        "place name",
        "shop name",
        "faction name",
    ];
    let folded = title.to_lowercase();
    let stripped = re(r"(?i)\s*[—–-]\s*(?:game\s*night\s*sheet|recap|roster)$")
        .replace(&folded, "")
        .trim()
        .to_string();
    if folded.is_empty()
        || placeholders.contains(&folded.as_str())
        || placeholders.contains(&stripped.as_str())
    {
        return None;
    }
    let current = files::stem(relative);
    let mut stem = clean_stem(&title);
    if stem.is_empty() {
        return None;
    }
    let pc = re(r"(?i)^pc\s*[—–-]");
    if pc.is_match(&current) && !pc.is_match(&stem) {
        stem = format!("PC — {stem}");
    }
    let has = |pattern: &str, value: &str| re(pattern).is_match(value);
    if has(r"(?i)night\s*sheet", &current) {
        stem = clean_stem(&stem);
        if !has(r"(?i)game\s*night\s*sheet", &stem) {
            if has(r"(?i)night\s*sheet", &stem) {
                stem = re(r"(?i)night\s*sheet")
                    .replace_all(&stem, "Game Night Sheet")
                    .into_owned();
            } else {
                stem = format!("{stem} — Game Night Sheet");
            }
        }
    }
    if has(r"(?i)\s*[—–-]\s*recap$", &current)
        || (has(r"(?i)\brecap$", &current) && !has(r"(?i)game\s*night", &current))
    {
        stem = clean_stem(&stem);
        if has(r"(?i)(?:\s*[—–-]\s*|\s+)recap$", &stem) {
            stem = re(r"(?i)(?:\s*[—–-]\s*|\s+)recap$")
                .replace(&stem, " — Recap")
                .into_owned();
        } else {
            stem = format!("{stem} — Recap");
        }
    }
    if has(r"(?i)roster", &current) && !has(r"(?i)game\s*night", &current) {
        stem = clean_stem(&stem);
        if has(r"(?i)^party\s+roster$", &stem) {
            stem = "Party Roster".into();
        } else if has(r"(?i)(?:\s*[—–-]\s*|\s+)roster$", &stem) {
            stem = re(r"(?i)(?:\s*[—–-]\s*|\s+)roster$")
                .replace(&stem, " — Roster")
                .into_owned();
        } else {
            stem = format!("{stem} — Roster");
        }
    }
    Some(stem)
}

fn split_fragment(value: &str) -> (&str, &str) {
    match value.find('#') {
        Some(i) => value.split_at(i),
        None => (value, ""),
    }
}

fn normalize(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

struct Rename<'a> {
    from: &'a str,
    to: &'a str,
    notes: Vec<wiki::Note>,
}

impl Rename<'_> {
    fn wiki_target(&self, value: &str, source: &str, embed: bool) -> Option<String> {
        let value = value.trim();
        let (target, fragment) = split_fragment(value);
        let target = target.trim();
        if target.is_empty() {
            return None;
        }
        let old_stem = files::stem(self.from);
        let new_stem = files::stem(self.to);
        let old_ext = files::extension(self.from);
        let new_ext = files::extension(self.to);
        let old_no_ext = self.from.strip_suffix(&old_ext).unwrap_or(self.from);
        let new_no_ext = self.to.strip_suffix(&new_ext).unwrap_or(self.to);

        let replacement = if target == self.from {
            Some(self.to.to_string())
        } else if target == old_no_ext && self.from.contains('/') {
            Some(new_no_ext.to_string())
        } else if target == files::file_name(self.from) {
            Some(files::file_name(self.to).to_string())
        } else if wiki::fold_name(target) == wiki::fold_name(&old_stem) {
            if embed && target != old_stem {
                None
            } else if target != old_stem
                && wiki::fold_name(target) == wiki::fold_name(&files::display_title(&old_stem))
                && files::display_title(&old_stem) != old_stem
            {
                Some(files::display_title(&new_stem))
            } else {
                Some(new_stem)
            }
        } else {
            None
        }?;

        // Leave links alone when another note with the same name is their target.
        if let Some(resolved) = wiki::resolve_note_in(&self.notes, target, source) {
            if resolved != self.from {
                return None;
            }
        }
        Some(format!("{replacement}{fragment}"))
    }

    fn markdown_target(&self, value: &str, source: &str) -> Option<String> {
        let (target, fragment) = split_fragment(value);
        if target.is_empty()
            || target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with("mailto:")
        {
            return None;
        }
        let raw = target;
        let decoded = wiki::decode(raw).replace('\\', "/");
        let beside = normalize(files::parent(source), &decoded);
        let root = normalize("", decoded.trim_start_matches('/'));
        let old_ext = files::extension(self.from);
        let old_no_ext = self.from.strip_suffix(&old_ext).unwrap_or(self.from);
        let new_ext = files::extension(self.to);
        let new_no_ext = self.to.strip_suffix(&new_ext).unwrap_or(self.to);

        let matches = |candidate: &Option<String>| -> Option<bool> {
            let c = candidate.as_deref()?;
            if c == self.from {
                Some(true)
            } else if c == old_no_ext && decoded.contains('/') {
                Some(false)
            } else {
                None
            }
        };
        let with_ext = matches(&beside).or_else(|| matches(&root))?;
        let replacement_name = if with_ext {
            files::file_name(self.to).to_string()
        } else {
            files::file_name(new_no_ext).to_string()
        };
        let cut = decoded.rfind('/').map(|i| i + 1).unwrap_or(0);
        let mut replacement = format!("{}{}", &decoded[..cut], replacement_name);
        if raw.contains('%') {
            replacement = replacement
                .replace('%', "%25")
                .replace(' ', "%20")
                .replace('#', "%23")
                .replace('(', "%28")
                .replace(')', "%29");
        } else if replacement.contains([' ', '(', ')']) {
            replacement = replacement
                .replace(' ', "%20")
                .replace('(', "%28")
                .replace(')', "%29");
        }
        Some(format!("{replacement}{fragment}"))
    }

    fn rewrite(&self, text: &str, source: &str) -> String {
        let wiki_links = re(r"(!?)\[\[([^\]\n]+)\]\]");
        let mut out = wiki_links
            .replace_all(text, |caps: &regex::Captures<'_>| {
                let inner = &caps[2];
                let split = inner.find('|').unwrap_or(inner.len());
                let mut end = split;
                if end > 0 && inner.as_bytes()[end - 1] == b'\\' {
                    end -= 1;
                }
                let (target, suffix) = inner.split_at(end);
                match self.wiki_target(target, source, &caps[1] == "!") {
                    Some(next) => format!("{}[[{}{}]]", &caps[1], next, suffix),
                    None => caps[0].to_string(),
                }
            })
            .into_owned();

        let markdown = re(r#"(\]\()(<[^>\n]+>|[^)\s]+)((?:\s+"[^"\n]*")?\))"#);
        out = markdown
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let raw = &caps[2];
                let angled = raw.starts_with('<') && raw.ends_with('>');
                let target = if angled { &raw[1..raw.len() - 1] } else { raw };
                match self.markdown_target(target, source) {
                    Some(next) if angled => format!("{}<{}>{}", &caps[1], next, &caps[3]),
                    Some(next) => format!("{}{}{}", &caps[1], next, &caps[3]),
                    None => caps[0].to_string(),
                }
            })
            .into_owned();

        let definitions = re(r"(?m)^(\s{0,3}\[[^\]\n]+\]:[ \t]*)(<[^>\n]+>|[^\s]+)");
        out = definitions
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let raw = &caps[2];
                let angled = raw.starts_with('<') && raw.ends_with('>');
                let target = if angled { &raw[1..raw.len() - 1] } else { raw };
                match self.markdown_target(target, source) {
                    Some(next) if angled => format!("{}<{}>", &caps[1], next),
                    Some(next) => format!("{}{}", &caps[1], next),
                    None => caps[0].to_string(),
                }
            })
            .into_owned();

        let internal = re(r"#note:([^\s)<>]+)");
        out = internal
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let (target, fragment) = split_fragment(&caps[1]);
                if wiki::decode(target) == self.from {
                    format!(
                        "#note:{}{}",
                        self.to.replace(' ', "%20").replace('#', "%23"),
                        fragment
                    )
                } else {
                    caps[0].to_string()
                }
            })
            .into_owned();

        // Map pins store their linked note as a plain value.
        if out.contains("```map") {
            let pin =
                re(r#"(?m)^(\s+(?:note|link|place):[ \t]*)(["']?)([^\[\]\r\n"']+?)(["']?)(\r?)$"#);
            out = pin
                .replace_all(&out, |caps: &regex::Captures<'_>| {
                    let value = caps[3].trim();
                    if value == self.from {
                        format!(
                            "{}{}{}{}{}",
                            &caps[1], &caps[2], self.to, &caps[4], &caps[5]
                        )
                    } else if value == files::stem(self.from)
                        && self.wiki_target(value, source, false).is_some()
                    {
                        format!(
                            "{}{}{}{}{}",
                            &caps[1],
                            &caps[2],
                            files::stem(self.to),
                            &caps[4],
                            &caps[5]
                        )
                    } else {
                        caps[0].to_string()
                    }
                })
                .into_owned();
        }
        out
    }
}

/// Rename an already written note if its title calls for a different filename.
/// Returns the current path and any error encountered while updating references.
pub fn rename_to_title(
    root: &Path,
    relative: &str,
    markdown: &str,
) -> Result<(String, Option<std::io::Error>)> {
    let relative = relative.replace('\\', "/");
    let ext = files::extension(&relative);
    let first = relative.split('/').find(|p| !p.is_empty()).unwrap_or("");
    if !is_note_ext(&ext)
        || canonical_folder(first) == "start here"
        || files::file_name(&relative)
            .to_lowercase()
            .ends_with("overview.md")
    {
        return Ok((relative, None));
    }
    let Some(wanted) = desired_stem(&relative, markdown) else {
        return Ok((relative, None));
    };
    let current = files::stem(&relative);
    // Electron treats names that differ only in case as the same path.
    if wanted.to_lowercase() == current.to_lowercase() {
        return Ok((relative, None));
    }
    let source = files::checked_path(root, &relative)?;
    let dir = source
        .parent()
        .ok_or_else(|| files::error("Invalid path"))?;
    let base = format!("{wanted}{ext}");
    if dir.join(&base).exists() {
        // Keep a previously assigned collision suffix when the title is unchanged.
        if let Some(suffix) = current.strip_prefix(&format!("{wanted} ")) {
            if !suffix.is_empty()
                && suffix.chars().all(|c| c.is_ascii_digit())
                && suffix.parse::<u32>().is_ok_and(|n| n >= 2)
            {
                return Ok((relative, None));
            }
        }
    }
    let dest_name = files::unique_name(dir, &base);
    let next = files::join_rel(files::parent(&relative), &dest_name);
    let dest = files::checked_path(root, &next)?;
    let campaign = crate::campaign::load_campaign(root)?;
    let rename = Rename {
        from: &relative,
        to: &next,
        notes: wiki::notes(&campaign),
    };
    fs::rename(&source, &dest)?;

    let mut failure = None;
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !should_skip_campaign_dir(&e.file_name().to_string_lossy())
        })
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if is_note_ext(&files::extension(&rel)) {
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            // Relative links resolve from the file's original location; the folder is unchanged.
            let updated = rename.rewrite(&text, if rel == next { &relative } else { &rel });
            if updated != text {
                if let Err(e) = fs::write(entry.path(), updated) {
                    failure.get_or_insert(e);
                }
            }
        } else if matches!(rel.as_str(), "campaign.json" | "combat.json") {
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            if replace_json(&mut value, &relative, &next) {
                let result = serde_json::to_vec_pretty(&value)
                    .map_err(std::io::Error::other)
                    .and_then(|bytes| fs::write(entry.path(), bytes));
                if let Err(e) = result {
                    failure.get_or_insert(e);
                }
            }
        }
    }
    Ok((next, failure))
}

fn replace_json(value: &mut serde_json::Value, from: &str, to: &str) -> bool {
    match value {
        serde_json::Value::String(s) if s == from => {
            *s = to.to_string();
            true
        }
        serde_json::Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= replace_json(item, from, to);
            }
            changed
        }
        serde_json::Value::Object(map) => {
            let mut changed = false;
            for item in map.values_mut() {
                changed |= replace_json(item, from, to);
            }
            changed
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(root: &Path, path: &str, text: &str) -> String {
        fs::write(root.join(path), text).unwrap();
        let (next, error) = rename_to_title(root, path, text).unwrap();
        assert!(error.is_none());
        next
    }

    #[test]
    fn renames_saved_notes_and_updates_references() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Party")).unwrap();
        fs::create_dir_all(root.join("Sessions")).unwrap();
        fs::write(
            root.join("Sessions/One.md"),
            "[[PC — Mara|Mara]] [[Mara]] [[Party/PC — Mara.md#Gear]]\n[go](../Party/PC%20%E2%80%94%20Mara.md)\n![[Mara.png]]\n```map\npins:\n  - id: a\n    note: Party/PC — Mara.md\n```\n",
        )
        .unwrap();
        fs::write(
            root.join("combat.json"),
            r#"{"combatants":[{"sourceId":"Party/PC — Mara.md"}]}"#,
        )
        .unwrap();
        let next = save(
            root,
            "Party/PC — Mara.md",
            "# *Mara Stone*\n\n[[PC — Mara]]\n",
        );
        assert_eq!(next, "Party/PC — Mara Stone.md");
        assert!(!root.join("Party/PC — Mara.md").exists());
        let other = fs::read_to_string(root.join("Sessions/One.md")).unwrap();
        assert!(other.contains("[[PC — Mara Stone|Mara]]"), "{other}");
        assert!(other.contains("[[Mara Stone]]"), "{other}");
        assert!(
            other.contains("[[Party/PC — Mara Stone.md#Gear]]"),
            "{other}"
        );
        assert!(other.contains("../Party/PC%20"), "{other}");
        assert!(other.contains("Stone.md)"), "{other}");
        assert!(other.contains("![[Mara.png]]"));
        assert!(other.contains("note: Party/PC — Mara Stone.md"), "{other}");
        assert!(fs::read_to_string(root.join(&next))
            .unwrap()
            .contains("[[PC — Mara Stone]]"));
        assert!(fs::read_to_string(root.join("combat.json"))
            .unwrap()
            .contains("Party/PC — Mara Stone.md"));
    }

    #[test]
    fn preserves_conventions_collisions_and_overview_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Sessions")).unwrap();
        fs::create_dir_all(root.join("Start Here")).unwrap();
        fs::write(root.join("Tower.md"), "# Tower").unwrap();
        let duplicate = save(root, "Old.md", "# Tower");
        assert_eq!(duplicate, "Tower 2.md");
        assert_eq!(save(root, &duplicate, "# Tower\nMore"), "Tower 2.md");
        assert_eq!(
            save(root, "Start Here/Intro.md", "# Changed"),
            "Start Here/Intro.md"
        );
        assert_eq!(save(root, "Overview.md", "# Changed"), "Overview.md");
        assert_eq!(save(root, "Draft.md", "# NPC Name"), "Draft.md");
        assert_eq!(
            save(root, "Sessions/One — Recap.md", "# Two"),
            "Sessions/Two — Recap.md"
        );
        assert_eq!(
            save(root, "Sessions/One — Game Night Sheet.md", "# Two"),
            "Sessions/Two — Game Night Sheet.md"
        );
    }
}
