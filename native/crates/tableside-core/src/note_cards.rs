//! Persistent edits to party and treasure cards in campaign notes.

use std::collections::{BTreeMap, HashSet};

use crate::campaign::{read_note, Campaign};
use crate::files::re;
use crate::settings::Currency;
use crate::wiki::{self, Note};

pub fn canonical(kind: &str) -> String {
    let kind = kind.trim().trim_end_matches(['+', '-']).to_lowercase();
    match kind.as_str() {
        "loot" | "hoard" => "treasure".into(),
        "roster" | "pcs" => "party".into(),
        "player" | "character" => "pc".into(),
        "creature" | "bestiary" => "monster".into(),
        "inn" | "store" => "shop".into(),
        "item" | "equipment" => "gear".into(),
        "location" | "site" => "place".into(),
        _ => kind,
    }
}

pub fn is_sheet(kind: &str) -> bool {
    matches!(
        kind,
        "pc" | "npc" | "monster" | "place" | "shop" | "faction" | "gear" | "spell" | "infobox"
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callout {
    pub kind: String,
    pub title: String,
    /// Zero-based opening line.
    pub start: usize,
    /// Exclusive end line.
    pub end: usize,
    /// Number of quote prefixes on the body's lines.
    pub body_quotes: usize,
    pub quoted: bool,
}

impl Callout {
    pub fn body_end(&self) -> usize {
        if self.quoted {
            self.end
        } else {
            self.end.saturating_sub(1)
        }
    }

    pub fn body(&self, source: &str) -> String {
        let lines: Vec<&str> = source.lines().collect();
        let end = self.body_end().min(lines.len());
        let start = (self.start + 1).min(end);
        lines[start..end]
            .iter()
            .map(|l| strip_quotes(l, self.body_quotes).1.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Remove up to `count` quote prefixes, returning the removed prefix and the remainder.
pub fn strip_quotes(line: &str, count: usize) -> (&str, &str) {
    let mut offset = 0;
    for _ in 0..count {
        let rest = &line[offset..];
        let trimmed = rest.trim_start();
        if let Some(after) = trimmed.strip_prefix('>') {
            let consumed = rest.len() - after.len();
            offset += consumed;
            if line[offset..].starts_with(' ') {
                offset += 1;
            }
        } else {
            break;
        }
    }
    line.split_at(offset)
}

fn valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn opening(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = &rest[..end];
    (valid_kind(kind) && !kind.to_lowercase().starts_with("end")).then(|| {
        (
            canonical(kind),
            rest[end + 1..]
                .trim_start_matches(['+', '-'])
                .trim()
                .to_string(),
        )
    })
}

pub fn closing(line: &str) -> Option<String> {
    let inner = line.trim().strip_prefix("[!")?.strip_suffix(']')?;
    if let Some(kind) = inner.strip_prefix('/') {
        return valid_kind(kind).then(|| canonical(kind));
    }
    let lower = inner.to_lowercase();
    let rest = lower.strip_prefix("end")?;
    if rest.is_empty() {
        Some(String::new())
    } else if rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Some(canonical(rest))
    } else {
        None
    }
}

/// Find callouts in document order, including nested and quoted callouts.
pub fn callouts(source: &str) -> Vec<Callout> {
    let lines: Vec<(usize, String)> = source
        .lines()
        .enumerate()
        .map(|(i, l)| (i, l.to_string()))
        .collect();
    let mut out = Vec::new();
    scan(&lines, 0, &mut out);
    out.sort_by_key(|c| c.start);
    out
}

fn scan(lines: &[(usize, String)], quotes: usize, out: &mut Vec<Callout>) {
    let mut i = 0;
    let mut fence = false;
    let mut comment = false;
    while i < lines.len() {
        let (index, line) = &lines[i];
        let t = line.trim();
        if comment {
            if t.contains("-->") {
                comment = false;
            }
            i += 1;
            continue;
        }
        if t.starts_with("```") {
            fence = !fence;
            i += 1;
            continue;
        }
        if fence {
            i += 1;
            continue;
        }
        if t.starts_with("<!--") {
            comment = !t.contains("-->");
            i += 1;
            continue;
        }
        if let Some((kind, title)) = opening(t) {
            let mut stack = vec![kind.clone()];
            let mut end = None;
            let mut inner_fence = false;
            for (j, (_, next)) in lines.iter().enumerate().skip(i + 1) {
                if next.trim().starts_with("```") {
                    inner_fence = !inner_fence;
                    continue;
                }
                if inner_fence {
                    continue;
                }
                if let Some(close) = closing(next) {
                    if stack
                        .last()
                        .is_some_and(|top| close.is_empty() || *top == close)
                    {
                        stack.pop();
                        if stack.is_empty() {
                            end = Some(j);
                            break;
                        }
                    }
                } else if let Some((nested, _)) = opening(next) {
                    stack.push(nested);
                }
            }
            if let Some(end) = end {
                out.push(Callout {
                    kind,
                    title,
                    start: *index,
                    end: lines[end].0 + 1,
                    body_quotes: quotes,
                    quoted: false,
                });
                scan(&lines[i + 1..end], quotes, out);
                i = end + 1;
                continue;
            }
        }
        if t.starts_with('>') {
            let (_, first) = strip_quotes(line, 1);
            if let Some((kind, title)) = opening(first) {
                let mut end = i + 1;
                while end < lines.len() && lines[end].1.trim_start().starts_with('>') {
                    end += 1;
                }
                out.push(Callout {
                    kind,
                    title,
                    start: *index,
                    end: lines[end - 1].0 + 1,
                    body_quotes: quotes + 1,
                    quoted: true,
                });
                let inner: Vec<_> = lines[i + 1..end]
                    .iter()
                    .map(|(n, l)| (*n, strip_quotes(l, 1).1.to_string()))
                    .collect();
                scan(&inner, quotes + 1, out);
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

pub fn newline(source: &str) -> &'static str {
    match source.find('\n') {
        Some(i) if i > 0 && source.as_bytes()[i - 1] == b'\r' => "\r\n",
        Some(_) => "\n",
        None => {
            if source.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            }
        }
    }
}

fn content(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn ending(line: &str) -> &str {
    &line[content(line).len()..]
}

/// Replace only the selected callout, retaining every byte outside it.
pub fn replace_callout(
    source: &str,
    card: &Callout,
    title: Option<&str>,
    body: &str,
) -> Option<String> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    if card.start >= lines.len() || card.end > lines.len() || card.end <= card.start {
        return None;
    }
    let open = lines[card.start];
    let (prefix, header) = strip_quotes(content(open), card.body_quotes);
    if opening(header)?.0 != card.kind {
        return None;
    }
    let nl = match ending(open) {
        "" => newline(source),
        e => e,
    };
    let body_start = card.start + 1;
    let body_end = card.body_end();
    let body_prefix = if card.body_quotes == 0 {
        String::new()
    } else {
        lines[body_start..body_end]
            .iter()
            .find_map(|l| {
                let (p, rest) = strip_quotes(content(l), card.body_quotes);
                (!p.is_empty() && !rest.is_empty()).then(|| p.to_string())
            })
            .unwrap_or_else(|| {
                if prefix.ends_with(' ') {
                    prefix.to_string()
                } else {
                    format!("{prefix} ")
                }
            })
    };

    let mut out = String::new();
    out.push_str(&lines[..card.start].concat());
    match title {
        Some(title) if title.trim() != card.title.trim() => {
            let close = header.find(']')? + 1;
            let mut marker_end = close;
            if header[close..].starts_with(['+', '-']) {
                marker_end += 1;
            }
            out.push_str(prefix);
            out.push_str(&header[..marker_end]);
            let title = title.replace(['\r', '\n'], " ");
            if !title.trim().is_empty() {
                out.push(' ');
                out.push_str(title.trim());
            }
            out.push_str(ending(open));
        }
        _ => out.push_str(open),
    }

    let new_lines: Vec<&str> = if body.is_empty() {
        Vec::new()
    } else {
        body.split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect()
    };
    let old_body = &lines[body_start..body_end];
    // Reuse unchanged original lines so mixed line endings and quote spacing survive.
    let old_content: Vec<String> = old_body
        .iter()
        .map(|l| strip_quotes(content(l), card.body_quotes).1.to_string())
        .collect();
    let mapping = align(&old_content, &new_lines);
    let last_body_is_eof = card.quoted && card.end == lines.len();
    let original_last_ending = ending(lines[card.end - 1]);

    if !new_lines.is_empty() && ending(open).is_empty() {
        out.push_str(nl);
    }
    for (i, line) in new_lines.iter().enumerate() {
        if let Some(old) = mapping[i] {
            out.push_str(old_body[old]);
        } else {
            if card.body_quotes > 0 {
                if line.is_empty() {
                    out.push_str(body_prefix.trim_end_matches(' '));
                } else {
                    out.push_str(&body_prefix);
                }
            }
            out.push_str(line);
            out.push_str(nl);
        }
        if i + 1 < new_lines.len() && !out.ends_with('\n') {
            out.push_str(nl);
        }
    }
    if card.quoted {
        if last_body_is_eof && original_last_ending.is_empty() {
            if out.ends_with("\r\n") {
                out.truncate(out.len() - 2);
            } else if out.ends_with('\n') {
                out.pop();
            }
        } else if !out.ends_with('\n') {
            out.push_str(nl);
        }
    } else {
        if !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str(lines[card.end - 1]);
    }
    out.push_str(&lines[card.end..].concat());
    Some(out)
}

/// Longest common subsequence alignment between old and new body lines.
fn align(old: &[String], new: &[&str]) -> Vec<Option<usize>> {
    let mut result = vec![None; new.len()];
    // Trim common prefix and suffix first; typical edits change only a small region.
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        result[prefix] = Some(prefix);
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        result[new.len() - 1 - suffix] = Some(old.len() - 1 - suffix);
        suffix += 1;
    }
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];
    if a.is_empty() || b.is_empty() || a.len().saturating_mul(b.len()) > 1_000_000 {
        return result;
    }
    let width = b.len() + 1;
    let mut dp = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            dp[i * width + j] = if a[i] == b[j] {
                dp[(i + 1) * width + j + 1] + 1
            } else {
                dp[(i + 1) * width + j].max(dp[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            result[prefix + j] = Some(prefix + i);
            i += 1;
            j += 1;
        } else if dp[(i + 1) * width + j] >= dp[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    result
}

/// Blank nested callout bodies and markers, preserving line counts.
pub fn mask_nested(markdown: &str) -> Vec<String> {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if let Some((kind, _)) = opening(t) {
            let mut stack = vec![kind];
            out[i].clear();
            i += 1;
            while i < lines.len() && !stack.is_empty() {
                let t = lines[i].trim();
                if let Some(close) = closing(t) {
                    if stack.last() == Some(&close) {
                        stack.pop();
                    }
                } else if let Some((kind, _)) = opening(t) {
                    stack.push(kind);
                }
                out[i].clear();
                i += 1;
            }
            continue;
        }
        if t.starts_with('>') {
            let (_, first) = strip_quotes(t, 1);
            if opening(first).is_some() {
                while i < lines.len() && lines[i].trim_start().starts_with('>') {
                    out[i].clear();
                    i += 1;
                }
                continue;
            }
        }
        i += 1;
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyLink {
    pub target: String,
    pub alias: String,
}

/// Extract wiki links, excluding image embeds.
pub fn wiki_links(text: &str) -> Vec<wiki::WikiLink> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut offset = 0;
    while let Some(start) = rest.find("[[") {
        let absolute = offset + start;
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        let raw = &after[..end];
        let embed = absolute > 0 && text.as_bytes()[absolute - 1] == b'!';
        if !embed && !raw.is_empty() && !raw.contains('\n') {
            out.push(wiki::parse(raw));
        }
        let consumed = start + 2 + end + 2;
        offset += consumed;
        rest = &rest[consumed..];
    }
    out
}

fn markdown_note_links(text: &str) -> Vec<(String, String)> {
    re(r"\[([^\]]+)\]\(#note:([^)]+)\)")
        .captures_iter(text)
        .map(|c| {
            let path = wiki::decode(&c[2]).replace('\\', "/");
            let stem = wiki::stem(&path).to_string();
            (
                if stem.is_empty() {
                    c[1].to_string()
                } else {
                    stem
                },
                c[1].to_string(),
            )
        })
        .collect()
}

pub fn party_links(body: &str) -> Vec<PartyLink> {
    let masked = mask_nested(body).join("\n");
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut add = |target: String, alias: String| {
        if target.is_empty() || crate::layout::is_image_ext(&wiki::extension(&target)) {
            return;
        }
        let key = wiki::fold_name(&target);
        if key.is_empty() || !seen.insert(key) {
            return;
        }
        let alias = if alias.is_empty() {
            target.clone()
        } else {
            alias
        };
        out.push(PartyLink { target, alias });
    };
    for link in wiki_links(&masked) {
        add(link.target, link.label);
    }
    for (target, alias) in markdown_note_links(&masked) {
        add(target, alias);
    }
    out
}

pub fn party_line_is_roster(line: &str) -> bool {
    re(r"^\s*[-*+]\s+.*\[\[[^\]]+\]\]|^\s*\[\[[^\]]+\]\]|^\s*[-*+]\s+.*\(#note:|^\s*\[[^\]]+\]\(#note:")
        .is_match(line)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartyRow {
    pub name: String,
    pub path: String,
    pub stem: String,
    pub companion: bool,
    pub race: String,
    pub class_name: String,
    pub ac: String,
    pub hp: String,
    pub pp: String,
    pub web_sheet: bool,
}

pub fn party_rows(body: &str, from: &str, campaign: &Campaign) -> Vec<PartyRow> {
    let notes = wiki::notes(campaign);
    let mut rows = Vec::new();
    for link in party_links(body) {
        let Some(path) = wiki::resolve_note_in(&notes, &link.target, from) else {
            continue;
        };
        let stem = wiki::stem(&path).to_string();
        if stem.to_lowercase().contains("roster") {
            continue;
        }
        let companion = wiki::path_has_folder(&path, "npcs");
        if !companion && !wiki::path_has_folder(&path, "party") {
            continue;
        }
        let sheet = read_note(&campaign.folder, &path).unwrap_or_default();
        let mut row = party_stats(&sheet);
        row.name = if link.alias.is_empty() {
            wiki::display_name(&path)
        } else {
            link.alias
        };
        row.path = path;
        row.stem = stem;
        row.companion = companion;
        rows.push(row);
    }
    rows
}

pub fn party_stats(sheet: &str) -> PartyRow {
    let mut fields = BTreeMap::new();
    for line in sheet.lines() {
        if let Some(c) = re(r"^\s*\|\s*\*\*(.+?)\*\*\s*\|\s*(.*?)\s*\|\s*$").captures(line) {
            let label = c[1]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let value = re(r"!\[\[[^\]]*\]\]").replace_all(&c[2], "");
            let value = re(r"\[\[[^\]|]+\|([^\]]+)\]\]").replace_all(&value, "$1");
            let value = re(r"\[\[([^\]]+)\]\]").replace_all(&value, "$1");
            let value = value.trim().to_string();
            if !label.is_empty() && !value.is_empty() {
                fields.insert(label, value);
            }
        }
    }
    let pick = |keys: &[&str]| -> String {
        keys.iter()
            .find_map(|k| fields.get(*k).filter(|v| !v.is_empty()))
            .cloned()
            .unwrap_or_default()
    };
    let yaml = |pattern: &str| -> String {
        re(pattern)
            .captures(sheet)
            .map(|c| {
                let v = c[1].trim();
                let v = v.strip_prefix(['"', '\'']).unwrap_or(v);
                v.strip_suffix(['"', '\'']).unwrap_or(v).to_string()
            })
            .unwrap_or_default()
    };
    let first = |values: Vec<String>| {
        values
            .into_iter()
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    };
    let passive = re(r"(?i)passive Perception\s+(\d+)")
        .captures(sheet)
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    let web_sheet = re(r"(?i)https?://(?:www\.)?(?:dndbeyond\.com|ddb\.ac)/[^\s)<>]+")
        .is_match(sheet)
        || fields.iter().any(|(k, v)| {
            re(r"(?i)^(?:beyond|web\s*sheet|live\s*sheet|sheet\s*link)$").is_match(k)
                && v.len() >= 2
                && v.chars().all(|c| c.is_ascii_digit())
        });
    PartyRow {
        race: pick(&["species", "ancestry", "clan"]),
        class_name: pick(&["class", "role", "predator"]),
        ac: first(vec![
            pick(&["ac"]),
            yaml(r"(?im)^ac:\s*(.+)$"),
            pick(&["health"]),
        ]),
        hp: first(vec![
            pick(&["hp"]),
            yaml(r"(?im)^hp:\s*(.+)$"),
            pick(&["health"]),
        ]),
        pp: first(vec![
            pick(&["passive perception", "pp", "passive perc"]),
            passive,
            pick(&["perception"]),
        ]),
        web_sheet,
        ..Default::default()
    }
}

pub fn npc_notes(notes: &[Note]) -> Vec<Note> {
    let mut out: Vec<Note> = notes
        .iter()
        .filter(|n| {
            wiki::path_has_folder(&n.path, "npcs")
                && !matches!(n.stem.to_lowercase().as_str(), "npcs" | "index" | "roster")
        })
        .cloned()
        .collect();
    out.sort_by_key(|n| wiki::display_name(&n.stem).to_lowercase());
    out
}

pub fn party_has_link(body: &str, stem: &str) -> bool {
    let key = wiki::fold_name(stem);
    !key.is_empty()
        && party_links(body)
            .iter()
            .any(|l| wiki::fold_name(&l.target) == key || wiki::fold_name(&l.alias) == key)
}

pub fn add_companion(body: &str, stem: &str) -> String {
    let stem = stem.trim();
    if stem.is_empty() || party_has_link(body, stem) {
        return body.to_string();
    }
    let title = wiki::display_name(stem);
    let link = if !title.is_empty() && title != stem {
        format!("- [[{stem}|{title}]]")
    } else {
        format!("- [[{stem}]]")
    };
    let normalized = body.replace("\r\n", "\n");
    let masked = mask_nested(&normalized);
    let mut lines: Vec<String> = Vec::new();
    for (i, line) in normalized.split('\n').enumerate() {
        let visible = masked.get(i).is_some_and(|m| !m.trim().is_empty());
        if visible && re(r"^\s*[-*+]\s+\[\[NPC Name\]\]").is_match(line) {
            continue;
        }
        lines.push(line.to_string());
    }
    let insert = lines
        .iter()
        .position(|l| {
            let t = l.trim_start();
            opening(t).is_some() || (t.starts_with('>') && opening(strip_quotes(t, 1).1).is_some())
        })
        .unwrap_or(lines.len());
    let mut at = insert;
    while at > 0 && lines[at - 1].trim().is_empty() {
        at -= 1;
    }
    if insert < lines.len() && at == insert {
        lines.insert(at, String::new());
    }
    lines.insert(at, link);
    lines.join("\n")
}

pub fn remove_companion(
    body: &str,
    stem: &str,
    resolved: Option<(&Campaign, &str, &str)>,
) -> String {
    let key = wiki::fold_name(stem);
    if key.is_empty() {
        return body.to_string();
    }
    let normalized = body.replace("\r\n", "\n");
    let masked = mask_nested(&normalized);
    let notes = resolved.map(|(c, _, _)| wiki::notes(c)).unwrap_or_default();
    normalized
        .split('\n')
        .enumerate()
        .filter(|(i, _)| {
            let Some(visible) = masked.get(*i).filter(|m| !m.trim().is_empty()) else {
                return true;
            };
            let links = wiki_links(visible);
            let direct = links
                .iter()
                .any(|l| wiki::fold_name(&l.target) == key || wiki::fold_name(&l.label) == key)
                || markdown_note_links(visible)
                    .iter()
                    .any(|(t, a)| wiki::fold_name(t) == key || wiki::fold_name(a) == key);
            let indirect = resolved.is_some_and(|(_, from, path)| {
                links.iter().any(|l| {
                    wiki::resolve_note_in(&notes, &l.target, from).as_deref() == Some(path)
                })
            });
            !(direct || indirect)
        })
        .map(|(_, l)| l)
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Treasure {
    pub title: String,
    pub coins: BTreeMap<String, String>,
    pub mundane: Vec<String>,
    pub magic: Vec<String>,
    pub hidden: String,
    pub notes: String,
}

pub fn is_placeholder_item(value: &str) -> bool {
    let t = value.trim();
    t.is_empty()
        || t == "…"
        || t == "..."
        || re(r"^\*\*[A-Za-z][^*]*:\*\*$").is_match(t)
        || t.eq_ignore_ascii_case("[[Item Name]]")
        || t.eq_ignore_ascii_case("Item Name")
        || re(r"(?i)^\[\[Magic Item\]\](?:\s*\([^)]*\))?(?:\s*[—–-].*)?$").is_match(t)
}

pub fn item_lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(|l| re(r"^\s*[-*]\s+").replace(l, "").trim().to_string())
        .filter(|l| !is_placeholder_item(l))
        .collect()
}

fn restore_links(text: &str) -> String {
    re(r"\[([^\]]+)\]\(#note:[^)]+\)")
        .replace_all(text, "[[$1]]")
        .into_owned()
}

fn split_items(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if re(r"(?m)^[-*]\s+").is_match(trimmed) || trimmed.contains('\n') {
        let mut out: Vec<String> = Vec::new();
        for line in trimmed.split('\n') {
            let cleaned = re(r"^\s*[-*]\s+").replace(line, "").trim().to_string();
            if cleaned.is_empty() || is_placeholder_item(&cleaned) {
                continue;
            }
            if cleaned.starts_with('(')
                && out
                    .last()
                    .is_some_and(|l| re(r"\[[^\]]+\]\s*$").is_match(l))
            {
                out.last_mut().unwrap().push_str(&cleaned);
                continue;
            }
            out.push(cleaned);
        }
        out.into_iter()
            .map(|l| restore_links(&l))
            .filter(|l| !is_placeholder_item(l))
            .collect()
    } else {
        trimmed
            .split('·')
            .map(|p| restore_links(p.trim()))
            .filter(|p| !is_placeholder_item(p))
            .collect()
    }
}

fn section_label(line: &str) -> Option<(String, &str)> {
    let t = line.trim_start_matches([' ', '\t']);
    let rest = t.strip_prefix("**")?;
    let first = rest.chars().next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let end = rest.find(":**")?;
    if rest[..end].contains('*') {
        return None;
    }
    Some((
        rest[..end].to_lowercase(),
        rest[end + 3..].trim_start_matches([' ', '\t']),
    ))
}

fn labeled(body: &str, label: &str) -> String {
    let lines: Vec<&str> = body.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        if let Some((name, value)) = section_label(line) {
            if name == label {
                let mut out = vec![value];
                for next in &lines[i + 1..] {
                    if section_label(next).is_some() {
                        break;
                    }
                    out.push(next);
                }
                return out.join("\n").trim().to_string();
            }
        }
    }
    String::new()
}

fn currencies_or_default(currencies: &[Currency]) -> Vec<Currency> {
    if currencies.is_empty() {
        crate::settings::default_currencies()
    } else {
        currencies.to_vec()
    }
}

/// Separate nested cards and author comments from treasure fields so edits retain them.
fn treasure_parts(body: &str) -> (String, Vec<String>) {
    let normalized = body.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let masked = mask_nested(&normalized);
    let mut fields = Vec::new();
    let mut preserved = Vec::new();
    let mut comment = false;
    for (i, line) in lines.iter().enumerate() {
        let nested = !line.trim().is_empty() && masked.get(i).is_some_and(|m| m.is_empty());
        let t = line.trim();
        let is_comment = comment || t.starts_with("<!--") || t.starts_with("//");
        if !comment && t.starts_with("<!--") && !t.contains("-->") {
            comment = true;
        } else if comment && t.contains("-->") {
            comment = false;
        }
        if nested || is_comment {
            preserved.push(line.to_string());
        } else {
            fields.push(*line);
        }
    }
    // Preserve additional labeled sections that the structured editor does not know.
    let mut known = Vec::new();
    let mut unknown = false;
    for line in fields {
        if let Some((label, _)) = section_label(line) {
            unknown = !matches!(
                label.as_str(),
                "coin" | "mundane" | "magic" | "hidden" | "notes"
            );
        }
        if unknown {
            preserved.push(line.to_string());
        } else {
            known.push(line);
        }
    }
    (known.join("\n"), preserved)
}

pub fn parse_treasure(title: &str, body: &str, currencies: &[Currency]) -> Treasure {
    let currencies = currencies_or_default(currencies);
    let (fields, _) = treasure_parts(body);
    let source = restore_links(&fields);
    let coin_raw = labeled(&source, "coin");
    let coin_source = if coin_raw.is_empty() {
        &source
    } else {
        &coin_raw
    };
    let mut coins: BTreeMap<String, String> = currencies
        .iter()
        .map(|c| (c.abbr.to_lowercase(), String::new()))
        .collect();
    let abbrs = currencies
        .iter()
        .map(|c| regex::escape(&c.abbr.to_lowercase()))
        .collect::<Vec<_>>()
        .join("|");
    let pattern = format!(r"(?i)(?:(\d+(?:[.,]\d+)?)|…|\.\.\.)\s*({abbrs})(?-u:\b)");
    if let Ok(regex) = regex::Regex::new(&pattern) {
        for c in regex.captures_iter(coin_source) {
            let abbr = c[2].to_lowercase();
            if let Some(slot) = coins.get_mut(&abbr) {
                *slot = c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
            }
        }
    }
    let hidden = labeled(&source, "hidden")
        .split('\n')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    let h = hidden.split_whitespace().collect::<Vec<_>>().join(" ");
    let hidden = if h.is_empty()
        || h == "…"
        || h == "..."
        || re(r"(?i)^perception\s*/\s*investigation\s*dc\s*(?:…|\.\.\.)?$").is_match(&h)
        || re(r"(?i)^(?:perception|investigation)\s*dc\s*(?:…|\.\.\.)$").is_match(&h)
    {
        String::new()
    } else {
        hidden
    };
    Treasure {
        title: title.to_string(),
        coins,
        mundane: split_items(&labeled(&source, "mundane")),
        magic: split_items(&labeled(&source, "magic")),
        hidden,
        notes: labeled(&source, "notes"),
    }
}

pub fn serialize_treasure(fields: &Treasure, currencies: &[Currency]) -> String {
    let currencies = currencies_or_default(currencies);
    let coins = currencies
        .iter()
        .map(|c| {
            let amount = fields
                .coins
                .get(&c.abbr.to_lowercase())
                .map(|s| s.trim())
                .unwrap_or("");
            format!(
                "{} {}",
                if amount.is_empty() { "…" } else { amount },
                c.abbr
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    let items = |label: &str, items: &[String]| {
        let mut out = format!("**{label}:**");
        for item in items.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            out.push_str(&format!("\n- {item}"));
        }
        out
    };
    let notes = fields.notes.replace("\r\n", "\n");
    [
        format!("**Coin:** {coins}"),
        items("Mundane", &fields.mundane),
        items("Magic", &fields.magic),
        format!("**Hidden:** {}", fields.hidden.trim()),
        if notes.trim().is_empty() {
            "**Notes:**".into()
        } else {
            format!("**Notes:**\n{}", notes.trim())
        },
    ]
    .join("\n")
}

pub fn update_treasure(
    source: &str,
    card: &Callout,
    fields: &Treasure,
    currencies: &[Currency],
) -> Option<String> {
    if card.kind != "treasure" {
        return None;
    }
    let original = card.body(source);
    let (known, preserved) = treasure_parts(&original);
    let mut body = serialize_treasure(fields, currencies);
    // Retain introductory prose that precedes the structured treasure fields.
    let mut preamble = Vec::new();
    for line in known.lines() {
        if section_label(line).is_some() {
            break;
        }
        if !line.trim().is_empty() {
            preamble.push(line);
        }
    }
    if !preamble.is_empty() {
        body = format!("{}\n{body}", preamble.join("\n"));
    }
    if !preserved.is_empty() {
        body.push('\n');
        body.push_str(preserved.join("\n").trim_end_matches('\n'));
    }
    replace_callout(source, card, Some(&fields.title), &body)
}

pub fn is_magic_gear(path: &str) -> bool {
    path.replace('\\', "/").split('/').any(|p| {
        matches!(
            crate::layout::fold_folder_name(p).as_str(),
            "magic items" | "magic item"
        )
    })
}

#[derive(Debug, Clone)]
pub struct TreasureHit {
    pub name: String,
    pub summary: String,
    pub magic: bool,
    pub record: Option<usize>,
    pub note_path: Option<String>,
}

pub fn search_treasure(
    query: &str,
    notes: &[Note],
    records: &[crate::lookup::LookupRecord],
) -> Vec<TreasureHit> {
    let q = query.trim().to_lowercase();
    let fq = wiki::fold_name(query);
    let mut hits: Vec<TreasureHit> = Vec::new();
    let mut index = std::collections::HashMap::<String, usize>::new();
    for note in notes
        .iter()
        .filter(|n| wiki::path_has_folder(&n.path, "gear"))
    {
        let folded = wiki::fold_name(&note.stem);
        if !q.is_empty() && !note.stem.to_lowercase().contains(&q) && !folded.contains(&fq) {
            continue;
        }
        if index.contains_key(&folded) {
            continue;
        }
        index.insert(folded, hits.len());
        hits.push(TreasureHit {
            name: note.stem.clone(),
            summary: note.path.clone(),
            magic: is_magic_gear(&note.path),
            record: None,
            note_path: Some(note.path.clone()),
        });
    }
    let mut order = std::collections::HashMap::new();
    if !q.is_empty() {
        for record in crate::lookup::search(records, query, "all") {
            if record.kind != "weapon" && record.kind != "gear" {
                continue;
            }
            let key = wiki::fold_name(&record.name);
            let position = order.len();
            order.entry(key.clone()).or_insert(position);
            let record_index = records.iter().position(|r| std::ptr::eq(r, record));
            if let Some(&i) = index.get(&key) {
                if hits[i].note_path.is_some() && hits[i].record.is_none() {
                    hits[i].record = record_index;
                }
            } else {
                index.insert(key, hits.len());
                hits.push(TreasureHit {
                    name: record.name.clone(),
                    summary: if record.summary.is_empty() {
                        record.source_label.clone()
                    } else {
                        record.summary.clone()
                    },
                    magic: record.gear_subfolder() == Some("Magic Items"),
                    record: record_index,
                    note_path: None,
                });
            }
        }
    }
    let rank = |h: &TreasureHit| {
        if fq.is_empty() {
            return if h.note_path.is_some() { 0 } else { 1 };
        }
        let name = wiki::fold_name(&h.name);
        let base = if name == fq {
            0
        } else if name.starts_with(&fq) {
            10
        } else if name.split_whitespace().any(|w| w.starts_with(&fq)) {
            20
        } else if name.contains(&fq) {
            30
        } else {
            40
        };
        base + i32::from(h.note_path.is_none())
    };
    hits.sort_by_cached_key(|h| {
        let key = wiki::fold_name(&h.name);
        (
            rank(h),
            order.get(&key).copied().unwrap_or(9999),
            h.name.to_lowercase(),
        )
    });
    hits.truncate(60);
    hits
}

pub fn treasure_item_line(hit: &TreasureHit, records: &[crate::lookup::LookupRecord]) -> String {
    let link = format!("[[{}]]", hit.name);
    let Some(record) = hit.record.and_then(|i| records.get(i)) else {
        return link;
    };
    if !hit.magic {
        return link;
    }
    let raw = record
        .data
        .get("Attunement")
        .filter(|v| !v.is_null())
        .or_else(|| record.data.get("attunement"))
        .map(crate::lookup::text)
        .unwrap_or_default();
    let raw = raw.trim();
    if raw.is_empty() || re(r"(?i)^no\b").is_match(raw) {
        link
    } else if re(r"(?i)^yes\b|^requires?\b").is_match(raw) {
        format!("{link} (attunement)")
    } else {
        format!("{link} ({raw})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_only_selected_nested_cards_and_preserves_crlf() {
        let source = "---\r\ntitle: Test\r\n---\r\n<!-- hidden -->\r\n[!scene] Outer\r\n[!party] First\r\n- [[PC — Bren Oak|Bren Oak]]\r\n- [[NPC Name]]\r\n[!party] Inner\r\n- [[Marta Fenn]]\r\n[!/party]\r\n[!/party]\r\n[!loot] Cache\r\n**Coin:** 2 gp\r\n**Mundane:**\r\n- [[Rope]]\r\n<!-- keep this -->\r\n[!treasure] Nested\r\n**Coin:** 1 cp\r\n[!/treasure]\r\n[!/loot]\r\n[!/scene]\r\nAfter";
        let cards = callouts(source);
        let inner = cards.iter().find(|c| c.title == "Inner").unwrap();
        let next = replace_callout(
            source,
            inner,
            None,
            &add_companion(&inner.body(source), "Alden"),
        )
        .unwrap();
        assert!(next.contains("[!party] Inner\r\n- [[Marta Fenn]]\r\n- [[Alden]]\r\n[!/party]"));
        assert!(next.contains("- [[NPC Name]]\r\n"));

        let first = cards.iter().find(|c| c.title == "First").unwrap();
        let next = replace_callout(
            source,
            first,
            None,
            &add_companion(&first.body(source), "PC — Lira"),
        )
        .unwrap();
        assert!(next.contains("- [[PC — Lira|Lira]]\r\n\r\n[!party] Inner"));
        assert!(!next.contains("NPC Name"));
        assert!(next.contains("[!party] Inner\r\n- [[Marta Fenn]]\r\n[!/party]"));

        let cache = cards.iter().find(|c| c.title == "Cache").unwrap();
        let currencies = crate::settings::default_currencies();
        let mut fields = parse_treasure(&cache.title, &cache.body(source), &currencies);
        assert_eq!(fields.coins["gp"], "2");
        fields.title = "Opened cache".into();
        fields.coins.insert("sp".into(), "3".into());
        fields.magic.push("[[Ring]] (attunement)".into());
        let next = update_treasure(source, cache, &fields, &currencies).unwrap();
        assert!(next.contains("[!loot] Opened cache\r\n**Coin:** … pp · 2 gp · 3 sp · … cp\r\n**Mundane:**\r\n- [[Rope]]\r\n**Magic:**\r\n- [[Ring]] (attunement)\r\n**Hidden:** \r\n**Notes:**\r\n"));
        assert!(next.contains("<!-- keep this -->\r\n[!treasure] Nested\r\n**Coin:** 1 cp\r\n[!/treasure]\r\n[!/loot]"));
        assert!(next.starts_with("---\r\ntitle: Test\r\n---\r\n<!-- hidden -->\r\n"));
        assert!(next.ends_with("[!/scene]\r\nAfter"));
        assert!(!next.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn edits_quoted_party_cards_without_touching_nested_companions() {
        let source =
            "> [!party]\n> - [[Marta Fenn]]\n> [!note]\n> - [[Marta Fenn]]\n> [!/note]\n\nTail\n";
        // A quoted callout ends at the first unquoted line; nested fenced content is masked.
        let card = callouts(source).remove(0);
        let body = card.body(source);
        let removed = remove_companion(&body, "Marta Fenn", None);
        assert_eq!(
            removed,
            "> [!note]\n> - [[Marta Fenn]]\n> [!/note]".replace("> ", "")
        );

        let source = "> [!party]\n\nTail";
        let card = callouts(source).remove(0);
        let next = replace_callout(source, &card, None, "- [[Alden]]").unwrap();
        assert_eq!(next, "> [!party]\n> - [[Alden]]\n\nTail");

        let source = "> [!party]\n> - [[Alden]]";
        let card = callouts(source).remove(0);
        let next = replace_callout(source, &card, None, "").unwrap();
        assert_eq!(next, "> [!party]");
    }

    #[test]
    fn builds_party_rows_and_finds_treasure_items() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/greystead");
        let campaign = crate::campaign::load_campaign(&root).unwrap();
        let body = "- [[Bren Oak]]\n- [[Marta Fenn]]\n- ![[Bren Oak.webp]]\n[!note]\n- [[Quill Venn]]\n[!/note]";
        let rows = party_rows(body, "Sessions/Session 1.md", &campaign);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].race, "Human (Medium)");
        assert_eq!(rows[0].class_name, "Fighter 1");
        assert_eq!(rows[0].hp, "12");
        assert_eq!(rows[0].pp, "13");
        assert!(!rows[0].companion);
        assert!(rows[1].companion);

        let notes = vec![
            Note {
                path: "Gear/Equipment/Rope.md".into(),
                name: "Rope.md".into(),
                stem: "Rope".into(),
            },
            Note {
                path: "Gear/Magic Items/Ring.md".into(),
                name: "Ring.md".into(),
                stem: "Ring".into(),
            },
        ];
        let records = vec![crate::lookup::LookupRecord {
            id: "cloak".into(),
            name: "Cloak of Elvenkind".into(),
            kind: "gear".into(),
            data: serde_json::json!({"Rarity": "Uncommon", "Attunement": "Yes"}),
            ..Default::default()
        }
        .indexed()];
        let hits = search_treasure("", &notes, &records);
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h.name == "Ring" && h.magic));
        let hits = search_treasure("cloak", &notes, &records);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].magic);
        assert_eq!(
            treasure_item_line(&hits[0], &records),
            "[[Cloak of Elvenkind]] (attunement)"
        );
    }

    #[test]
    fn parses_inline_treasure_and_custom_currencies() {
        let currencies = vec![Currency {
            id: "credits".into(),
            label: "Credits".into(),
            abbr: "cr".into(),
        }];
        let body = "**Coin:** 12 cr\n**Mundane:** Rope · [[Torch]]\n**Magic:** [[Magic Item]]\n**Hidden:** Perception / Investigation DC …\n**Notes:**\nUnder the hearth.";
        let t = parse_treasure("Cache", body, &currencies);
        assert_eq!(t.coins["cr"], "12");
        assert_eq!(t.mundane, vec!["Rope", "[[Torch]]"]);
        assert!(t.magic.is_empty());
        assert!(t.hidden.is_empty());
        assert_eq!(
            serialize_treasure(&t, &currencies),
            "**Coin:** 12 cr\n**Mundane:**\n- Rope\n- [[Torch]]\n**Magic:**\n**Hidden:** \n**Notes:**\nUnder the hearth."
        );
    }
}
