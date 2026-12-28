//! Wiki-link resolution and hover previews, following the Electron note renderer.

use crate::campaign::{Campaign, CampaignTreeNode};
use crate::files::re;
use crate::layout::{canonical_folder, fold_folder_name, is_audio_ext, is_image_ext, is_note_ext};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub path: String,
    pub name: String,
    pub stem: String,
}

pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn stem(path: &str) -> &str {
    let name = basename(path);
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => &name[..i],
        _ => name,
    }
}

pub fn extension(path: &str) -> String {
    let name = basename(path);
    match name.rfind('.') {
        Some(i) => name[i..].to_lowercase(),
        None => String::new(),
    }
}

pub fn parent(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(i) => &path[..i],
        None => "",
    }
}

pub fn fold_name(value: &str) -> String {
    let folded = value.to_lowercase().replace(['—', '–', '−'], "-");
    let stripped = re(r"^pc\s*[-—–]+\s*").replace(&folded, "");
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn display_name(path: &str) -> String {
    re(r"(?i)^pc\s*[—–-]\s*")
        .replace(stem(path), "")
        .trim()
        .to_string()
}

pub fn heading_id(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

pub fn path_has_folder(path: &str, kind: &str) -> bool {
    path.replace('\\', "/").split('/').any(|part| {
        if kind == "gear" {
            matches!(
                fold_folder_name(part).as_str(),
                "gear" | "equipment" | "magic items" | "magic item"
            )
        } else {
            canonical_folder(part) == kind
        }
    })
}

pub fn campaign_folder(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let idx = parts.iter().position(|p| {
        path_has_folder(p, "party")
            || path_has_folder(p, "npcs")
            || path_has_folder(p, "bestiary")
            || matches!(
                p.to_lowercase().as_str(),
                "sessions" | "maps" | "handouts" | "reference" | "archive" | "assets" | "templates"
            )
    });
    match idx {
        Some(i) if i > 0 => parts[..i].join("/"),
        _ => String::new(),
    }
}

pub fn tree_files(campaign: &Campaign) -> Vec<&CampaignTreeNode> {
    fn walk<'a>(nodes: &'a [CampaignTreeNode], out: &mut Vec<&'a CampaignTreeNode>) {
        for node in nodes {
            if node.kind == "file" {
                out.push(node);
            }
            if let Some(children) = &node.children {
                walk(children, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&campaign.tree, &mut out);
    out
}

pub fn notes(campaign: &Campaign) -> Vec<Note> {
    tree_files(campaign)
        .into_iter()
        .filter(|n| n.ext.as_deref().is_some_and(is_note_ext))
        .map(|n| Note {
            path: n.relative_path.clone(),
            name: n.name.clone(),
            stem: stem(&n.name).to_string(),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    pub target: String,
    pub heading: Option<String>,
    pub label: String,
}

pub fn parse(raw: &str) -> WikiLink {
    let raw = raw.replace("\\|", "|");
    let mut parts = raw.split('|');
    let left = parts.next().unwrap_or("");
    let alias = parts.next();
    let (target, heading) = match left.split_once('#') {
        Some((t, h)) => {
            let h = h.trim();
            (t.trim(), (!h.is_empty()).then(|| h.to_string()))
        }
        None => (left.trim(), None),
    };
    let label = match alias {
        Some(a) => a.trim().to_string(),
        None if target.is_empty() => heading.clone().unwrap_or_default(),
        None => target.to_string(),
    };
    WikiLink {
        target: target.to_string(),
        heading,
        label,
    }
}

/// Match Electron's `resolveNoteRef`.
pub fn resolve_ref(reference: &str, from: &str, notes: &[Note]) -> Option<String> {
    let parsed = parse(reference);
    let target = fold_name(&parsed.target);
    if target.is_empty() {
        return None;
    }
    let folded: Vec<String> = notes.iter().map(|n| fold_name(&n.stem)).collect();
    if let Some(i) = folded.iter().position(|s| *s == target) {
        return Some(notes[i].path.clone());
    }
    partial(&target, from, notes, &folded)
}

fn partial(target: &str, from: &str, notes: &[Note], folded: &[String]) -> Option<String> {
    let scoped: Vec<&Note> = notes
        .iter()
        .zip(folded)
        .filter(|(_, s)| s.contains(target) || target.contains(s.as_str()))
        .map(|(n, _)| n)
        .collect();
    if scoped.len() <= 1 {
        return scoped.first().map(|n| n.path.clone());
    }
    let root = campaign_folder(from);
    let prefix = if root.is_empty() {
        String::new()
    } else {
        format!("{root}/")
    };
    let local: Vec<&Note> = scoped
        .iter()
        .copied()
        .filter(|n| n.path.replace('\\', "/").starts_with(&prefix))
        .collect();
    let candidates = if local.is_empty() { &scoped } else { &local };
    candidates
        .iter()
        .find(|n| {
            ["npcs", "party", "bestiary"]
                .iter()
                .any(|k| path_has_folder(&n.path, k))
        })
        .or_else(|| local.first())
        .or_else(|| scoped.first())
        .map(|n| n.path.clone())
}

pub fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((a * 16 + b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_string())
}

fn join(dir: &str, rel: &str) -> Option<String> {
    let mut stack: Vec<&str> = dir.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    for part in rel.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            p => stack.push(p),
        }
    }
    Some(stack.join("/"))
}

fn same_path(a: &str, b: &str) -> bool {
    fold_name(&a.replace('\\', "/")) == fold_name(&b.replace('\\', "/"))
}

/// Resolve an explicit file path or filename, preferring relative syntax over root paths.
fn explicit_path<'a>(
    target: &str,
    from: &str,
    files: impl Iterator<Item = &'a str> + Clone,
    note_files: bool,
) -> Option<String> {
    let target = target.trim().replace('\\', "/");
    let relative = target.starts_with("./") || target.starts_with("../");
    let has_dir = target.contains('/');
    let root = join("", &target);
    let beside = join(parent(from), &target);
    let candidates = if relative {
        vec![beside, root]
    } else {
        vec![root, beside]
    };
    let matches = |file: &str, candidate: &str| {
        if same_path(file, candidate) {
            return true;
        }
        note_files && {
            let ext = extension(file);
            let without = &file[..file.len() - ext.len()];
            same_path(without, candidate)
        }
    };
    for candidate in candidates.into_iter().flatten() {
        if has_dir || is_note_ext(&extension(&target)) || !note_files {
            if let Some(file) = files.clone().find(|f| matches(f, &candidate)) {
                return Some(file.to_string());
            }
        }
    }
    if !has_dir && (!note_files || is_note_ext(&extension(&target))) {
        let dir = parent(from);
        return files
            .clone()
            .find(|f| same_path(basename(f), &target) && parent(f) == dir)
            .or_else(|| files.clone().find(|f| same_path(basename(f), &target)))
            .map(str::to_string);
    }
    None
}

/// Resolve a note link, accepting explicit paths in addition to Electron's stem matching.
pub fn resolve_note(campaign: &Campaign, reference: &str, from: &str) -> Option<String> {
    let parsed = parse(reference);
    if parsed.target.is_empty() {
        return (parsed.heading.is_some() && !from.is_empty()).then(|| from.to_string());
    }
    resolve_note_in(&notes(campaign), reference, from)
}

pub fn resolve_note_in(notes: &[Note], reference: &str, from: &str) -> Option<String> {
    let parsed = parse(reference);
    let target = fold_name(&parsed.target);
    if target.is_empty() {
        return None;
    }
    let folded: Vec<String> = notes.iter().map(|n| fold_name(&n.stem)).collect();
    if let Some(i) = folded.iter().position(|s| *s == target) {
        return Some(notes[i].path.clone());
    }
    if let Some(path) = explicit_path(
        &parsed.target,
        from,
        notes.iter().map(|n| n.path.as_str()),
        true,
    ) {
        return Some(path);
    }
    partial(&target, from, notes, &folded)
}

fn image_fold(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .replace(['—', '–', '−'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn resolve_image(campaign: &Campaign, from: &str, reference: &str) -> Option<String> {
    let first = reference.split('|').next().unwrap_or("").trim();
    let first = first.strip_prefix('<').unwrap_or(first);
    let first = first.strip_suffix('>').unwrap_or(first).trim();
    if first.starts_with("tabledm://file/") {
        return crate::paths::parse_tabledm_file(first)
            .filter(|p| campaign.files.iter().any(|f| f == p));
    }
    let normalized = first.replace('\\', "/");
    let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
    let mut cleaned = decode(normalized.trim_start_matches('/'));
    if cleaned.is_empty() {
        return None;
    }
    let lower = cleaned.to_lowercase();
    if lower.starts_with("file:///") || lower.starts_with("app://") {
        cleaned = decode(basename(&cleaned));
    }
    let images: Vec<&str> = tree_files(campaign)
        .into_iter()
        .filter(|n| n.ext.as_deref().is_some_and(is_image_ext))
        .map(|n| n.relative_path.as_str())
        .collect();
    let want = image_fold(&cleaned);
    if let Some(p) = images.iter().find(|p| image_fold(p) == want) {
        return Some((*p).to_string());
    }
    if let Some(beside) = join(parent(from), &cleaned) {
        let beside = image_fold(&beside);
        if let Some(p) = images.iter().find(|p| image_fold(p) == beside) {
            return Some((*p).to_string());
        }
    }
    let base = image_fold(basename(&cleaned));
    if let Some(p) = images.iter().find(|p| image_fold(basename(p)) == base) {
        return Some((*p).to_string());
    }
    let no_ext = stem(&base);
    images
        .iter()
        .find(|p| image_fold(stem(p)) == no_ext && parent(p) == parent(from))
        .or_else(|| images.iter().find(|p| image_fold(stem(p)) == no_ext))
        .map(|p| (*p).to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Note,
    Image,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub path: String,
    pub kind: LinkKind,
    pub heading: Option<String>,
}

pub fn resolve(campaign: &Campaign, reference: &str, from: &str) -> Option<Resolved> {
    let reference = reference.trim();
    if let Some(encoded) = reference.strip_prefix("#note:") {
        let decoded = decode(encoded);
        let (path, heading) = match decoded.split_once('#') {
            Some((p, h)) if !campaign.files.iter().any(|f| f == &decoded) => {
                (p.to_string(), Some(h.to_string()))
            }
            _ => (decoded.clone(), None),
        };
        if campaign.files.iter().any(|f| *f == path) {
            return Some(Resolved {
                path,
                kind: LinkKind::Note,
                heading,
            });
        }
        return resolve_note(campaign, &path, from).map(|path| Resolved {
            path,
            kind: LinkKind::Note,
            heading,
        });
    }
    let parsed = parse(reference);
    let ext = extension(&parsed.target);
    if is_image_ext(&ext) {
        if let Some(path) = resolve_image(campaign, from, &parsed.target) {
            return Some(Resolved {
                path,
                kind: LinkKind::Image,
                heading: None,
            });
        }
    }
    let other =
        ext == ".pdf" || is_audio_ext(&ext) || matches!(ext.as_str(), ".mp4" | ".mov" | ".m4v");
    if other {
        let files: Vec<&str> = tree_files(campaign)
            .into_iter()
            .map(|n| n.relative_path.as_str())
            .filter(|p| extension(p) == ext)
            .collect();
        if let Some(path) = explicit_path(&parsed.target, from, files.iter().copied(), false) {
            return Some(Resolved {
                path,
                kind: LinkKind::File,
                heading: None,
            });
        }
    }
    resolve_note(campaign, reference, from).map(|path| Resolved {
        path,
        kind: LinkKind::Note,
        heading: parsed.heading,
    })
}

/// Resolve a standard Markdown link, whose destination may be percent-encoded.
pub fn resolve_markdown(campaign: &Campaign, reference: &str, from: &str) -> Option<Resolved> {
    let reference = reference.trim();
    if reference.starts_with("#note:") {
        return resolve(campaign, reference, from);
    }
    let reference = reference.strip_prefix('<').unwrap_or(reference);
    let reference = reference.strip_suffix('>').unwrap_or(reference);
    let decoded = decode(reference);
    let parsed = parse(&decoded);
    // Standard relative links address files; prefer the file beside the current note.
    if !parsed.target.is_empty()
        && (parsed.target.starts_with("./")
            || parsed.target.starts_with("../")
            || is_note_ext(&extension(&parsed.target)))
    {
        if let Some(beside) = join(parent(from), &parsed.target) {
            let all = notes(campaign);
            if let Some(n) = all.iter().find(|n| {
                same_path(&n.path, &beside)
                    || same_path(&n.path[..n.path.len() - extension(&n.path).len()], &beside)
            }) {
                return Some(Resolved {
                    path: n.path.clone(),
                    kind: LinkKind::Note,
                    heading: parsed.heading,
                });
            }
        }
    }
    resolve(campaign, &decoded, from)
}

pub fn clean_wiki(value: &str) -> String {
    re(r"\[\[([^\]|]+)(?:\|([^\]]+))?\]\]")
        .replace_all(value, |c: &regex::Captures| {
            c.get(2)
                .filter(|m| !m.as_str().is_empty())
                .unwrap_or_else(|| c.get(1).unwrap())
                .as_str()
                .to_string()
        })
        .trim()
        .to_string()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preview {
    pub title: String,
    pub tagline: String,
    pub facts: Vec<(String, String)>,
    pub blurb: String,
    pub image: Option<String>,
}

fn placeholder(value: &str) -> bool {
    let cleaned = clean_wiki(value).to_lowercase();
    cleaned.is_empty()
        || matches!(
            cleaned.as_str(),
            "settlement / site / wilderness / dungeon"
                | "tavern / armorer / stables / weapons / store / apothecary"
                | "inn / stall / forge / temple"
                | "guild / church / house / cult"
                | "wary / helpful / greedy"
                | "liked / neutral / hated"
                | "unknown / friendly / hostile"
                | "patron / informant / obstacle"
                | "pressure / boss / minion"
                | "faction name"
                | "map name"
                | "npc name"
                | "place name"
                | "shop name"
                | "item name"
                | "character name"
        )
}

pub fn preview(campaign: &Campaign, path: &str, markdown: &str, hide_bundled: bool) -> Preview {
    let md = markdown.replace('\r', "");
    let title = re(r"(?m)^#\s+\*?(.+?)\*?\s*$")
        .captures(&md)
        .map(|c| c[1].replace('*', "").trim().to_string())
        .filter(|t| {
            !t.is_empty() && !re(r"(?i)!\[\[|\]\]|\.(png|jpe?g|webp|gif|svg)\b").is_match(t)
        })
        .unwrap_or_else(|| display_name(path));

    let mut tagline = re(r"(?m)^>\s*###\s+\*(.+)\*\s*$")
        .captures(&md)
        .or_else(|| re(r"(?m)^###\s+\*(.+)\*\s*$").captures(&md))
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default();
    if tagline.is_empty() {
        let after = re(r"(?m)^#.*$").replace(&md, "");
        tagline = after
            .lines()
            .map(|l| {
                let l = l.trim_start();
                l.strip_prefix('>').unwrap_or(l).trim()
            })
            .find(|l| {
                l.contains('·')
                    && !l.starts_with('|')
                    && !re(r"(?i)!?\[\[|\.(png|jpe?g|webp|gif|svg)\b").is_match(l)
                    && !re(r"(?i)^aliases|ancestry|player|species|class").is_match(l)
            })
            .unwrap_or("")
            .to_string();
    }
    if re(r"what this .+ is in one line|what they (sell|want) in one line|one-line tagline")
        .is_match(&tagline.to_lowercase())
    {
        tagline.clear();
    }
    tagline = clean_wiki(&tagline);

    let mut facts: Vec<(String, String)> = Vec::new();
    for c in re(r"\|\s*\*\*([^*]+)\*\*\s*\|\s*([^|]+)\|").captures_iter(&md) {
        let label = c[1].trim().to_string();
        if !facts.iter().any(|(l, _)| *l == label) {
            facts.push((label, c[2].trim().to_string()));
        }
    }
    for label in [
        "Aliases", "Ancestry", "Gender", "Age", "Role", "Faction", "Location", "Status", "CR",
    ] {
        if facts.iter().any(|(l, _)| l == label) {
            continue;
        }
        let pattern = format!(r"(?im)^\*{{0,2}}{label}\*{{0,2}}\s*[|:·\t]+\s*(.+)$");
        if let Some(c) = re(&pattern).captures(&md) {
            facts.push((label.to_string(), c[1].trim().to_string()));
        }
    }
    let mut facts: Vec<(String, String)> = facts
        .into_iter()
        .map(|(l, v)| (l, clean_wiki(&v)))
        .filter(|(_, v)| !placeholder(v))
        .collect();

    let labels = crate::lookup::ITEM_FIELDS
        .iter()
        .copied()
        .chain(["Type", "Casting Time", "Range", "Components", "Duration"])
        .collect::<Vec<_>>()
        .join("|");
    let extra = re(&format!(r"(?i)(?:^|\s)({labels}):\s*([^\n]+)"));
    let next_label = re(&format!(r"(?i)\s+(?:{labels}):"));
    for c in extra.captures_iter(&md) {
        let label: String = c[1]
            .split(' ')
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let raw = c[2].trim();
        let value = match next_label.find(raw) {
            Some(m) => raw[..m.start()].trim(),
            None => raw,
        };
        let value = clean_wiki(value);
        if !placeholder(&value)
            && !facts
                .iter()
                .any(|(l, _)| l.to_lowercase() == label.to_lowercase())
        {
            facts.push((label, value));
        }
    }
    facts.truncate(6);

    let mut lines: Vec<&str> = md.lines().collect();
    let cards = crate::note_cards::callouts(&md);
    if let Some(header) = cards.iter().find(|c| crate::note_cards::is_sheet(&c.kind)) {
        let mut end = header.end;
        while end < lines.len() && lines[end].trim().is_empty() {
            end += 1;
        }
        lines.drain(header.start..end.min(lines.len()));
    }
    let mut fenced = false;
    lines.retain(|line| {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            return false;
        }
        !fenced
    });
    let body = lines.join("\n");
    let body = re(r"(?m)^#\s+\*?.*$").replace(&body, "");
    let body = re(r"(?m)^(?:>\s*)?!?\[\[[^\]]+\]\]\s*$").replace_all(&body, "");
    let body = re(r"!\[\[[^\]]*\]\]").replace_all(&body, "");
    let body = re(r"!\[[^\]]*\]\([^)]+\)").replace_all(&body, "");
    let body = re(r"(?m)^\|.*\|\s*$").replace_all(&body, "");
    let body = re(r"(?m)^[-| :]+\s*$").replace_all(&body, "");
    let blurb = re(r"\n\s*\n")
        .split(body.trim())
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|p| !p.is_empty() && !re(r"^[-*]\s").is_match(p) && !p.starts_with("**"))
        .unwrap_or_default();
    let blurb = if blurb.chars().count() > 220 {
        format!("{}…", blurb.chars().take(217).collect::<String>().trim())
    } else {
        blurb
    };

    let image = if hide_bundled && crate::files::has_bundled_portrait(&md) {
        None
    } else {
        preview_image(campaign, path, &md)
    };
    Preview {
        title,
        tagline,
        facts,
        blurb: clean_wiki(&blurb),
        image,
    }
}

fn preview_image(campaign: &Campaign, path: &str, md: &str) -> Option<String> {
    let reference = if let Some(c) = re(r"!\[\[([^\]\n]+)\]\]").captures(md) {
        let raw = c[1].split('|').next().unwrap_or("").trim();
        let base = basename(raw).trim();
        if base.is_empty()
            || re(r"(?i)^(character name|npc name|monster name|item name|place name|shop name|faction name)(\.[a-z0-9]+)?$")
                .is_match(base)
        {
            None
        } else {
            Some(raw.to_string())
        }
    } else {
        re(r"!\[[^\]]*\]\(([^)]+)\)").captures(md).and_then(|c| {
            let raw = c[1].trim().trim_start_matches('<').trim_end_matches('>');
            (!raw.is_empty() && !raw.starts_with("http:") && !raw.starts_with("https:"))
                .then(|| raw.to_string())
        })
    };
    if let Some(reference) = reference {
        if let Some(found) = resolve_image(campaign, path, &reference) {
            return Some(found);
        }
        let file = basename(&reference).trim();
        if is_image_ext(&extension(file)) {
            let dir = parent(path);
            let fallback = if dir.is_empty() {
                format!("Art/{file}")
            } else {
                format!("{dir}/Art/{file}")
            };
            if campaign.files.contains(&fallback) {
                return Some(fallback);
            }
        }
    }
    let name = stem(path);
    let without = display_name(path);
    let mut candidates = vec![name.to_string()];
    if !without.is_empty() && without != name {
        candidates.push(without);
    }
    candidates
        .iter()
        .find_map(|c| resolve_image(campaign, path, c))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn campaign(files: &[&str]) -> Campaign {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/greystead");
        let mut c = crate::campaign::load_campaign(&root).unwrap();
        c.files = files.iter().map(|f| f.to_string()).collect();
        c.tree.clear();
        for file in files {
            let parts: Vec<&str> = file.split('/').collect();
            let mut nodes = &mut c.tree;
            for (i, part) in parts.iter().enumerate() {
                let path = parts[..=i].join("/");
                let pos = match nodes.iter().position(|n| n.relative_path == path) {
                    Some(p) => p,
                    None => {
                        let last = i + 1 == parts.len();
                        nodes.push(CampaignTreeNode {
                            name: part.to_string(),
                            relative_path: path,
                            kind: if last { "file" } else { "dir" }.into(),
                            ext: last.then(|| extension(part)),
                            children: (!last).then(Vec::new),
                        });
                        nodes.len() - 1
                    }
                };
                if i + 1 < parts.len() {
                    nodes = nodes[pos].children.as_mut().unwrap();
                }
            }
        }
        c
    }

    #[test]
    fn resolves_names_headings_aliases_and_partial_names() {
        let c = campaign(&[
            "Archive/Bren.md",
            "Party/PC — Bren Oak.md",
            "NPCs/Marta Fenn.md",
            "Places/Old Mill.txt",
            "Sessions/Session 3.md",
        ]);
        let r = |s: &str| resolve(&c, s, "Sessions/Session 3.md").map(|r| r.path);
        assert_eq!(r("Bren Oak").as_deref(), Some("Party/PC — Bren Oak.md"));
        assert_eq!(
            r("pc - bren oak").as_deref(),
            Some("Party/PC — Bren Oak.md")
        );
        assert_eq!(
            r("Marta|the innkeeper").as_deref(),
            Some("NPCs/Marta Fenn.md")
        );
        assert_eq!(r("bren").as_deref(), Some("Archive/Bren.md"));
        assert_eq!(r("Oak").as_deref(), Some("Party/PC — Bren Oak.md"));
        assert_eq!(
            r("Marta Fenn, innkeeper").as_deref(),
            Some("NPCs/Marta Fenn.md")
        );
        assert_eq!(r("Unknown person"), None);
        let heading = resolve(&c, "Session 3#The Offer|offer", "").unwrap();
        assert_eq!(heading.path, "Sessions/Session 3.md");
        assert_eq!(heading.heading.as_deref(), Some("The Offer"));
        assert_eq!(parse("Session 3#The Offer|offer").label, "offer");
        assert_eq!(r("#The Offer").as_deref(), Some("Sessions/Session 3.md"));
    }

    #[test]
    fn prefers_character_sheets_and_local_campaign_folders() {
        let c = campaign(&[
            "A/Places/Grey Tower.md",
            "A/NPCs/Grey Watch.md",
            "B/Places/Grey Keep.md",
        ]);
        assert_eq!(
            resolve_note(&c, "Grey", "A/Sessions/One.md").as_deref(),
            Some("A/NPCs/Grey Watch.md")
        );
        assert_eq!(
            resolve_note(&c, "Grey", "B/Sessions/One.md").as_deref(),
            Some("B/Places/Grey Keep.md")
        );
    }

    #[test]
    fn resolves_relative_paths_images_and_other_files() {
        let c = campaign(&[
            "A/One.md",
            "B/One.md",
            "B/Two.markdown",
            "A/Art/Map.png",
            "B/Map.png",
            "Handouts/Letter.pdf",
            "Audio/Music/Rain.ogg",
        ]);
        let r = |s: &str| resolve(&c, s, "B/Two.markdown").map(|r| r.path);
        assert_eq!(r("./One").as_deref(), Some("B/One.md"));
        assert_eq!(r("../A/One.md").as_deref(), Some("A/One.md"));
        assert_eq!(r("A/One#Start").as_deref(), Some("A/One.md"));
        assert_eq!(r("Two.markdown").as_deref(), Some("B/Two.markdown"));
        assert_eq!(r("Map.png|300").as_deref(), Some("B/Map.png"));
        assert_eq!(r("Letter.pdf").as_deref(), Some("Handouts/Letter.pdf"));
        assert_eq!(
            r("../Audio/Music/Rain.ogg").as_deref(),
            Some("Audio/Music/Rain.ogg")
        );
        assert_eq!(r("#note:A%2FOne.md").as_deref(), Some("A/One.md"));
        assert_eq!(
            resolve_markdown(&c, "../A/Art/Map.png", "B/Two.markdown")
                .unwrap()
                .kind,
            LinkKind::Image
        );
    }

    #[test]
    fn builds_character_preview() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/greystead");
        let c = crate::campaign::load_campaign(&root).unwrap();
        let path = "Party/PC — Bren Oak.md";
        let md = crate::campaign::read_note(&root, path).unwrap();
        let p = preview(&c, path, &md, false);
        assert_eq!(p.title, "Bren Oak");
        assert_eq!(p.tagline, "The hired sword · stands in the door");
        assert!(p.facts.iter().any(|(l, v)| l == "Player" && v == "Pregen"));
        assert!(p.blurb.contains("A farm-boy"));
        assert!(p.image.is_some());
    }
}
