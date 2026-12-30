use super::*;

#[path = "note_combat_editor.rs"]
mod combat_editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Blocks,
    Source,
    Preview,
}

#[derive(Default)]
pub(super) struct EditorState {
    path: Option<String>,
    mode: Mode,
    selected: Option<usize>,
    undo: Vec<String>,
    redo: Vec<String>,
    last_edit: Option<std::time::Instant>,
    confirm_delete: bool,
    scroll_to_selected: bool,
    return_to_reading: bool,
    pub(super) popup_open: bool,
    requested_history: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Prose,
    Callout,
    Quoted,
    Statblock,
    Code,
}

#[derive(Clone, Debug, PartialEq)]
struct Segment {
    start: usize,
    body_start: usize,
    body_end: usize,
    end: usize,
    kind: Kind,
    name: String,
    title: String,
    depth: usize,
}

struct Doc {
    lines: Vec<String>,
    newline: &'static str,
    trailing: bool,
}

impl Doc {
    fn new(text: &str) -> Self {
        Self {
            lines: text.lines().map(str::to_string).collect(),
            newline: if text.contains("\r\n") { "\r\n" } else { "\n" },
            trailing: text.ends_with('\n'),
        }
    }

    fn text(&self) -> String {
        let mut text = self.lines.join(self.newline);
        if self.trailing && !self.lines.is_empty() {
            text.push_str(self.newline);
        }
        text
    }
}

fn opening(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("[!")?;
    let end = rest.find(']')?;
    let name = &rest[..end];
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some((
        name.to_lowercase(),
        rest[end + 1..]
            .trim_start_matches(['+', '-'])
            .trim()
            .to_string(),
    ))
}

fn closing(line: &str) -> Option<String> {
    let inner = line
        .trim()
        .strip_prefix("[!")?
        .strip_suffix(']')?
        .to_lowercase();
    if let Some(name) = inner.strip_prefix('/') {
        return Some(name.to_string());
    }
    inner.strip_prefix("end").map(str::to_string)
}

fn canonical(name: &str) -> String {
    match name {
        "flavor" | "read-aloud" | "read_aloud" => "readaloud",
        "secret" | "gm-only" | "gm_only" => "gmonly",
        "beat" => "scene",
        "encounter" | "fight" => "combat",
        "loot" | "hoard" => "treasure",
        "opening" => "crawl",
        "player" | "character" => "pc",
        "creature" | "bestiary" => "monster",
        "call" | "incoming" => "phone",
        "jump" | "lightspeed" => "hyperspace",
        "slides" | "sequence" => "gallery",
        "roster" | "pcs" => "party",
        "item" | "equipment" => "gear",
        "location" | "site" => "place",
        "summary" => "abstract",
        "body" => "text",
        "toc" | "contents" => "links",
        _ => name,
    }
    .to_string()
}

fn unquote(line: &str) -> String {
    let t = line.trim_start();
    let rest = t.strip_prefix('>').unwrap_or(t);
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

fn segments(text: &str) -> Vec<Segment> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with("```") {
            let start = i;
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                i += 1;
            }
            let body_end = i;
            if i < lines.len() {
                i += 1;
            }
            let lang = t.trim_start_matches('`').trim().to_lowercase();
            out.push(Segment {
                start,
                body_start: start + 1,
                body_end,
                end: i,
                kind: if lang == "statblock" {
                    Kind::Statblock
                } else {
                    Kind::Code
                },
                name: lang,
                title: String::new(),
                depth: stack.len(),
            });
            continue;
        }
        if let Some(name) = closing(t) {
            if let Some(&index) = stack.last() {
                if name.is_empty()
                    || out[index].name == name
                    || canonical(&out[index].name) == canonical(&name)
                {
                    out[index].body_end = i;
                    out[index].end = i + 1;
                    stack.pop();
                    i += 1;
                    continue;
                }
            }
        }
        if let Some((name, title)) = opening(t).filter(|(name, _)| !name.starts_with("end")) {
            stack.push(out.len());
            out.push(Segment {
                start: i,
                body_start: i + 1,
                body_end: lines.len(),
                end: lines.len(),
                kind: Kind::Callout,
                name,
                title,
                depth: stack.len() - 1,
            });
            i += 1;
            continue;
        }
        if t.starts_with('>') {
            if let Some((name, title)) = opening(&unquote(t)) {
                let start = i;
                i += 1;
                while i < lines.len() && lines[i].trim_start().starts_with('>') {
                    i += 1;
                }
                out.push(Segment {
                    start,
                    body_start: start + 1,
                    body_end: i,
                    end: i,
                    kind: Kind::Quoted,
                    name,
                    title,
                    depth: stack.len(),
                });
                continue;
            }
        }
        if stack.is_empty() {
            let start = i;
            i += 1;
            while i < lines.len() {
                let next = lines[i].trim();
                if next.starts_with("```")
                    || opening(next).is_some()
                    || closing(next).is_some()
                    || (next.starts_with('>') && opening(&unquote(next)).is_some())
                    || next.starts_with("# ")
                    || next.starts_with("## ")
                {
                    break;
                }
                i += 1;
            }
            if lines[start..i].iter().any(|l| !l.trim().is_empty()) {
                out.push(Segment {
                    start,
                    body_start: start,
                    body_end: i,
                    end: i,
                    kind: Kind::Prose,
                    name: "text".into(),
                    title: String::new(),
                    depth: 0,
                });
            }
            continue;
        }
        i += 1;
    }
    out.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    out
}

fn body(text: &str, s: &Segment) -> String {
    let doc = Doc::new(text);
    let start = s.body_start.min(doc.lines.len());
    let end = s.body_end.min(doc.lines.len()).max(start);
    doc.lines[start..end]
        .iter()
        .map(|l| {
            if s.kind == Kind::Quoted {
                unquote(l)
            } else {
                l.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn split_body(body: &str) -> Vec<String> {
    if body.is_empty() {
        Vec::new()
    } else {
        body.split('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect()
    }
}

fn set_body(text: &str, s: &Segment, value: &str) -> String {
    let mut doc = Doc::new(text);
    let mut lines = split_body(value);
    if s.kind == Kind::Quoted {
        lines = lines
            .into_iter()
            .map(|l| {
                if l.is_empty() {
                    ">".into()
                } else {
                    format!("> {l}")
                }
            })
            .collect();
    }
    doc.lines.splice(s.body_start..s.body_end, lines);
    doc.text()
}

fn set_title(text: &str, s: &Segment, title: &str) -> String {
    if scene_editor::is_scene(s) {
        if let Some(mut scene) =
            tableside_core::scene_edit::SceneEdit::new(text, s.start, s.body_end)
        {
            scene.set_title(title);
            return scene.render();
        }
    }
    let mut doc = Doc::new(text);
    let original = doc.lines[s.start].clone();
    let marker = original.find("[!").unwrap_or(0);
    let end = original[marker..]
        .find(']')
        .map(|i| marker + i + 1)
        .unwrap_or(original.len());
    let mut end = end;
    if original[end..].starts_with(['+', '-']) {
        end += 1;
    }
    let suffix = if title.is_empty() {
        String::new()
    } else {
        format!(" {title}")
    };
    doc.lines[s.start] = format!("{}{suffix}", &original[..end]);
    doc.text()
}

/// Keep spaces and incomplete markup while the user is typing in a normalized field.
fn draft_field(
    ui: &mut egui::Ui,
    salt: &str,
    value: &str,
    width: f32,
    hint: &str,
    normalize: impl Fn(&str) -> String,
) -> Option<String> {
    let id = ui.make_persistent_id(("editor-field", salt));
    let mut text = value.to_string();
    if ui.memory(|m| m.has_focus(id)) {
        if let Some(draft) = ui.data(|d| d.get_temp::<String>(id)) {
            if normalize(&draft) == value {
                text = draft;
            }
        }
    }
    let response = ui.add(
        egui::TextEdit::singleline(&mut text)
            .id(id)
            .desired_width(width)
            .hint_text(hint),
    );
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
        Some(text)
    } else {
        None
    }
}

fn is_sheet(name: &str) -> bool {
    let canonical = canonical(name);
    let name = canonical.as_str();
    matches!(
        name,
        "pc" | "npc"
            | "monster"
            | "place"
            | "shop"
            | "faction"
            | "gear"
            | "spell"
            | "infobox"
            | "player"
            | "character"
            | "creature"
    )
}

fn label(s: &Segment) -> String {
    match s.kind {
        Kind::Prose => "Text".into(),
        Kind::Statblock => "Statblock".into(),
        Kind::Code => {
            if s.name.is_empty() {
                "Code".into()
            } else {
                s.name.clone()
            }
        }
        _ => match canonical(&s.name).as_str() {
            "pc" => "Player character".into(),
            "npc" => "NPC".into(),
            "gmonly" | "secret" => "GM only".into(),
            "readaloud" => "Read aloud".into(),
            "abstract" => "Summary".into(),
            "crawl" => "Opening crawl".into(),
            "legend" => "Campfire chronicle".into(),
            other => {
                let mut c = other.chars();
                match c.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                    None => String::new(),
                }
            }
        },
    }
}

fn block_summary(text: &str, s: &Segment) -> String {
    if !s.title.is_empty() {
        return format!("{} · {}", label(s), s.title.replace('*', ""));
    }
    if s.kind == Kind::Prose || matches!(s.kind, Kind::Callout | Kind::Quoted) {
        let content = body(text, s);
        let first = content
            .lines()
            .find(|l| {
                let t = l.trim();
                !t.is_empty() && (s.kind == Kind::Prose || !t.starts_with("!["))
            })
            .unwrap_or("")
            .trim_start_matches('#')
            .trim()
            .replace('*', "");
        let first: String = first.chars().take(36).collect();
        if s.kind == Kind::Prose {
            return first;
        }
        if !first.is_empty() {
            return format!("{} · {}", label(s), first);
        }
    }
    label(s)
}

const INSERTS: &[(&str, &str)] = &[
    ("Text", "New text."),
    ("Read aloud", "[!readaloud]\nSpoken text for the table.\n[!/readaloud]"),
    ("GM only", "[!gmonly] Only you\nHidden truth or rigged outcome.\n[!/gmonly]"),
    (
        "Scene",
        "[!scene] Scene — name the beat\nWhat could happen here.\n\n[!readaloud]\nOptional spoken text.\n[!/readaloud]\n[!/scene]",
    ),
    ("Note", "[!note] Note\n\n[!/note]"),
    ("Summary", "[!abstract] Tonight at a glance\n\n[!/abstract]"),
    (
        "Character sheet",
        "[!pc]\n### *Who they are in one line*\n\n| | |\n|---|---|\n| **Class** | |\n| **AC** | 10 |\n| **HP** | 10 |\n[!/pc]",
    ),
    (
        "Statblock",
        "```statblock\nlayout: Basic 5e Layout\nname: New character\nsize: Medium\ntype: humanoid\nalignment: neutral\nac: 10\nhp: 10\nspeed: 30 ft.\nstats: [10, 10, 10, 10, 10, 10]\ntraits:\nactions:\n```",
    ),
    (
        "Combat",
        "[!combat] Combat — name the encounter\n**Combatants:** party\n[!/combat]",
    ),
    (
        "Treasure",
        "[!treasure] Cache\n**Coin:** 0 gp\n**Mundane:**\n**Magic:**\n**Hidden:**\n**Notes:**\n[!/treasure]",
    ),
    ("Links", "[!links]\n\n[!/links]"),
    ("Gallery", "[!gallery] Gallery\ninterval: 8s\n[!/gallery]"),
    ("Campfire chronicle", "[!legend] Campfire chronicle\nlook: mist\n\nScroll text the player sees.\n[!/legend]"),
    ("Opening crawl", "[!crawl] Opening crawl\nCrawl text the player sees.\n[!/crawl]"),
    ("Video", "[!video] Video clip\nvideo: Handouts/clip.mp4\n[!/video]"),
    ("Phone", "[!phone]\n[[NPC Name]]\n[!/phone]"),
    ("Hyperspace", "[!hyperspace] Jump\n[!/hyperspace]"),
    ("Party", "[!party]\n- [[PC Name]]\n[!/party]"),
];

fn insert_menu(ui: &mut egui::Ui, title: &str, in_scene: bool) -> Option<String> {
    let mut chosen = None;
    ui.menu_button(title, |ui| {
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                for (name, content) in INSERTS {
                    if in_scene
                        && matches!(
                            *name,
                            "Scene" | "Campfire chronicle" | "Opening crawl" | "Party"
                        )
                    {
                        continue;
                    }
                    if ui.button(*name).clicked() {
                        chosen = Some((*content).to_string());
                        ui.close();
                    }
                }
            });
    });
    chosen
}

#[derive(Clone, Debug, PartialEq)]
struct Fact {
    key: String,
    value: String,
}

fn cells(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    // Preserve escaped pipes and wikilink aliases.
    let chars: Vec<char> = t.chars().collect();
    let mut result = Vec::new();
    let mut current = String::new();
    let mut wiki = 0;
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'|') {
            current.push('|');
            i += 2;
            continue;
        }
        if i + 1 < chars.len() && chars[i] == '[' && chars[i + 1] == '[' {
            wiki += 1;
        }
        if i + 1 < chars.len() && chars[i] == ']' && chars[i + 1] == ']' {
            wiki = (wiki - 1).max(0);
        }
        if chars[i] == '|' && wiki == 0 {
            result.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(chars[i]);
        }
        i += 1;
    }
    result.push(current.trim().to_string());
    Some(result)
}

fn separator(line: &str) -> bool {
    cells(line)
        .map(|c| {
            !c.is_empty()
                && c.iter().all(|v| {
                    let v = v.trim_matches(':').trim();
                    !v.is_empty() && v.chars().all(|ch| ch == '-')
                })
        })
        .unwrap_or(false)
}

fn clean_key(key: &str) -> String {
    key.trim().trim_matches('*').trim().to_string()
}

fn escape_cell(value: &str) -> String {
    let mut out = String::new();
    let mut wiki = false;
    let chars: Vec<char> = value.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i + 1 < chars.len() && *c == '[' && chars[i + 1] == '[' {
            wiki = true;
        }
        if i + 1 < chars.len() && *c == ']' && chars[i + 1] == ']' {
            wiki = false;
        }
        if *c == '|' && !wiki {
            out.push('\\');
        }
        out.push(*c);
    }
    out
}

/// Edit the first two-column facts table, leaving other content unchanged.
fn sheet_facts(body: &str) -> Option<(usize, usize, Vec<Fact>)> {
    let lines: Vec<&str> = body.lines().collect();
    for i in 0..lines.len().saturating_sub(1) {
        if let (Some(header), true) = (cells(lines[i]), separator(lines[i + 1])) {
            if header.len() == 2 {
                let start = i + 2;
                let mut end = start;
                let mut facts = Vec::new();
                while end < lines.len() {
                    let Some(row) = cells(lines[end]) else { break };
                    if row.len() != 2 {
                        break;
                    }
                    facts.push(Fact {
                        key: clean_key(&row[0]),
                        value: row[1].clone(),
                    });
                    end += 1;
                }
                return Some((start, end, facts));
            }
        }
    }
    None
}

fn write_facts(body: &str, facts: &[Fact]) -> String {
    let rows: Vec<String> = facts
        .iter()
        .map(|f| {
            format!(
                "| **{}** | {} |",
                escape_cell(&f.key),
                escape_cell(&f.value)
            )
        })
        .collect();
    if let Some((start, end, _)) = sheet_facts(body) {
        let mut lines: Vec<String> = body.lines().map(str::to_string).collect();
        lines.splice(start..end, rows);
        lines.join("\n")
    } else {
        let mut out = body.trim_end().to_string();
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str("| | |\n|---|---|\n");
        out.push_str(&rows.join("\n"));
        out
    }
}

fn unquote_yaml(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        serde_json::from_str::<String>(v).unwrap_or_else(|_| v[1..v.len() - 1].to_string())
    } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        v[1..v.len() - 1].replace("''", "'")
    } else {
        v.to_string()
    }
}

fn yaml_value(value: &str) -> String {
    let needs_quotes = value.is_empty()
        || value.contains(": ")
        || value.ends_with(':')
        || value.starts_with("- ")
        || value.contains(" #")
        || value.starts_with(['"', '\'', '[', '{', '#', '&', '*', '!', '>', '|', '@', '`'])
        || value.trim() != value;
    if needs_quotes && !value.is_empty() {
        serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
    } else {
        value.to_string()
    }
}

fn scalar(body: &str, key: &str) -> Option<String> {
    body.lines().find_map(|line| {
        if line.starts_with(char::is_whitespace) {
            return None;
        }
        let (k, v) = line.split_once(':')?;
        (k.trim() == key).then(|| unquote_yaml(v))
    })
}

fn set_scalar(body: &str, key: &str, value: &str, raw: bool) -> String {
    let mut lines: Vec<String> = body.lines().map(str::to_string).collect();
    let encoded = if raw {
        value.to_string()
    } else {
        yaml_value(value)
    };
    let line = format!("{key}: {encoded}");
    if let Some(index) = lines.iter().position(|l| {
        !l.starts_with(char::is_whitespace)
            && l.split_once(':')
                .map(|(k, _)| k.trim() == key)
                .unwrap_or(false)
    }) {
        lines[index] = line;
    } else {
        lines.push(line);
    }
    lines.join("\n")
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Entry {
    name: String,
    desc: String,
}

fn section_range(lines: &[&str], key: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| {
        !l.starts_with(char::is_whitespace)
            && l.split_once(':')
                .map(|(k, v)| k.trim() == key && v.trim().is_empty())
                .unwrap_or(false)
    })?;
    let mut end = start + 1;
    while end < lines.len()
        && (lines[end].trim().is_empty()
            || lines[end].starts_with(char::is_whitespace)
            || lines[end].starts_with("- "))
    {
        end += 1;
    }
    while end > start + 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    Some((start, end))
}

/// Only provide structured editing when every line is a simple name/description entry.
fn entries(body: &str, key: &str) -> Option<Vec<Entry>> {
    let lines: Vec<&str> = body.lines().collect();
    let Some((start, end)) = section_range(&lines, key) else {
        if lines.iter().any(|l| {
            !l.starts_with(char::is_whitespace)
                && l.split_once(':').map(|(k, _)| k == key).unwrap_or(false)
        }) {
            return None;
        }
        return Some(Vec::new());
    };
    let mut out: Vec<Entry> = Vec::new();
    for line in &lines[start + 1..end] {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(v) = t.strip_prefix("- name:") {
            out.push(Entry {
                name: unquote_yaml(v),
                desc: String::new(),
            });
        } else if let Some(v) = t.strip_prefix("desc:") {
            if matches!(v.trim(), "|" | ">" | "|-" | ">-" | "|+" | ">+") {
                return None;
            }
            out.last_mut()?.desc = unquote_yaml(v);
        } else {
            return None;
        }
    }
    Some(out)
}

fn set_entries(body: &str, key: &str, values: &[Entry]) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut replacement = vec![format!("{key}:")];
    for e in values {
        replacement.push(format!("  - name: {}", yaml_value(&e.name)));
        replacement.push(format!(
            "  desc: {}",
            serde_json::to_string(&e.desc).unwrap_or_default()
        ));
    }
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if let Some((start, end)) = section_range(&lines, key) {
        out.splice(start..end, replacement);
    } else {
        out.extend(replacement);
    }
    out.join("\n")
}

fn field_label(key: &str) -> String {
    match key {
        "ac" => "AC".into(),
        "hp" => "HP".into(),
        "cr" => "CR".into(),
        _ => {
            let s = key.replace('_', " ");
            let mut c = s.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
    }
}

fn portrait_index(lines: &[String]) -> Option<usize> {
    lines.iter().position(|l| {
        let t = l.trim();
        (t.starts_with("![[") && t.ends_with("]]"))
            || (t.starts_with("![") && t.contains("](") && t.ends_with(')'))
    })
}

fn set_portrait(body: &str, image: Option<&str>) -> String {
    let mut lines: Vec<String> = body.lines().map(str::to_string).collect();
    match (portrait_index(&lines), image) {
        (Some(index), Some(image)) => lines[index] = format!("![[{image}]]"),
        (Some(index), None) => {
            lines.remove(index);
        }
        (None, Some(image)) => {
            lines.insert(0, format!("![[{image}]]"));
            lines.insert(1, String::new());
        }
        (None, None) => {}
    }
    lines.join("\n")
}

fn tagline_index(body: &str) -> Option<usize> {
    body.lines()
        .position(|l| l.trim_start().starts_with("### "))
}

fn tagline(body: &str) -> String {
    let Some(index) = tagline_index(body) else {
        return String::new();
    };
    let line = body.lines().nth(index).unwrap_or("").trim_start();
    let value = line[4..].trim();
    if value.len() >= 2 && value.starts_with('*') && value.ends_with('*') {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

fn set_tagline(body: &str, value: &str) -> String {
    let mut lines: Vec<String> = body.lines().map(str::to_string).collect();
    let line = format!("### *{value}*");
    if let Some(index) = tagline_index(body) {
        if value.is_empty() {
            lines.remove(index);
        } else {
            lines[index] = line;
        }
    } else if !value.is_empty() {
        let at = portrait_index(&lines).map(|i| i + 1).unwrap_or(0);
        lines.splice(at..at, [String::new(), line, String::new()]);
    }
    lines.join("\n")
}

fn sheet_editor(
    ui: &mut egui::Ui,
    body: &str,
    images: &[String],
    import: &mut bool,
) -> Option<String> {
    let mut changed = None;
    let mut facts = sheet_facts(body).map(|(_, _, f)| f).unwrap_or_default();
    let mut remove = None;
    let mut facts_changed = false;
    let lines: Vec<String> = body.lines().map(str::to_string).collect();
    let portrait = portrait_index(&lines).map(|i| lines[i].trim().to_string());

    ui.horizontal_wrapped(|ui| {
        ui.label("Portrait");
        ui.menu_button("Choose image…", |ui| {
            let search_id = ui.make_persistent_id("portrait-search");
            let mut search = ui
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Search images")
                    .desired_width(240.0),
            );
            ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
            egui::ScrollArea::vertical()
                .max_height(300.0)
                .show(ui, |ui| {
                    let query = search.to_lowercase();
                    for image in images
                        .iter()
                        .filter(|image| image.to_lowercase().contains(&query))
                    {
                        let name = image.rsplit('/').next().unwrap_or(image);
                        if ui.button(name).on_hover_text(image).clicked() {
                            changed = Some(set_portrait(body, Some(image)));
                            ui.close();
                        }
                    }
                    if images.is_empty() {
                        ui.label("No images in this campaign.");
                    }
                });
        });
        if ui.button("Load image…").clicked() {
            *import = true;
        }
        if portrait.is_some() && ui.small_button("Remove portrait").clicked() {
            changed = Some(set_portrait(body, None));
        }
    });
    if let Some(portrait) = &portrait {
        let name = portrait
            .trim_start_matches("![[")
            .trim_end_matches("]]")
            .rsplit('/')
            .next()
            .unwrap_or(portrait);
        ui.label(egui::RichText::new(name).small().color(theme::muted()));
    }

    ui.add_space(4.0);
    let width = ui.available_width();
    let spacing = ui.spacing().item_spacing.x;
    let key_width = (width * 0.28).clamp(80.0, 170.0);
    let remove_width = 64.0;
    let value_width = (width - key_width - remove_width - spacing * 2.0 - 28.0).max(70.0);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(key_width, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(key_width + 8.0);
                ui.label("Tagline");
            },
        );
        if let Some(value) = draft_field(
            ui,
            "tagline",
            &tagline(body),
            value_width,
            "A short description",
            |v| v.trim().to_string(),
        ) {
            changed = Some(set_tagline(body, &value));
        }
    });
    ui.add_space(4.0);

    for (i, fact) in facts.iter_mut().enumerate() {
        ui.push_id(("fact", i), |ui| {
            ui.horizontal(|ui| {
                if let Some(key) = draft_field(ui, "key", &fact.key, key_width, "Field", clean_key)
                {
                    fact.key = key;
                    facts_changed = true;
                }
                if let Some(value) =
                    draft_field(ui, "value", &fact.value, value_width, "Value", |v| {
                        v.trim().to_string()
                    })
                {
                    fact.value = value;
                    facts_changed = true;
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        facts.remove(i);
        facts_changed = true;
    }
    if ui.button("Add field").clicked() {
        facts.push(Fact {
            key: "Field".into(),
            value: String::new(),
        });
        facts_changed = true;
    }
    if facts_changed {
        changed = Some(write_facts(body, &facts));
    }
    changed
}

fn bonuses(body: &str, key: &str) -> Option<Vec<Fact>> {
    let lines: Vec<&str> = body.lines().collect();
    let Some((start, end)) = section_range(&lines, key) else {
        if lines.iter().any(|l| {
            !l.starts_with(char::is_whitespace)
                && l.split_once(':')
                    .map(|(k, _)| k.trim() == key)
                    .unwrap_or(false)
        }) {
            return None;
        }
        return Some(Vec::new());
    };
    let mut out = Vec::new();
    for line in &lines[start + 1..end] {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let (key, value) = t.strip_prefix("- ")?.split_once(':')?;
        out.push(Fact {
            key: unquote_yaml(key),
            value: unquote_yaml(value),
        });
    }
    Some(out)
}

fn set_bonuses(body: &str, key: &str, values: &[Fact]) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut replacement = vec![format!("{key}:")];
    for fact in values {
        replacement.push(format!(
            "  - {}: {}",
            fact.key.replace(':', ""),
            yaml_value(&fact.value)
        ));
    }
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    if let Some((start, end)) = section_range(&lines, key) {
        out.splice(start..end, replacement);
    } else {
        out.extend(replacement);
    }
    out.join("\n")
}

fn bonus_editor(ui: &mut egui::Ui, body: &str) -> Option<String> {
    let mut changed = None;
    let mut sections = vec![("saves", "Saving throws")];
    if scalar(body, "skills").is_some() && scalar(body, "skillsaves").is_none() {
        sections.push(("skills", "Skills"));
    } else {
        sections.push(("skillsaves", "Skills"));
        if scalar(body, "skills").is_some() {
            sections.push(("skills", "Additional skills"));
        }
    }
    for (key, title) in sections {
        ui.push_id(("bonuses", key), |ui| {
            egui::CollapsingHeader::new(title)
                .id_salt(key)
                .default_open(true)
                .show(ui, |ui| {
                    let Some(mut list) = bonuses(body, key) else {
                        ui.label(
                            egui::RichText::new(
                                "This section uses custom formatting. Edit it in the block's Markdown below.",
                            )
                            .color(theme::muted()),
                        );
                        return;
                    };
                    let mut modified = false;
                    let mut remove = None;
                    for (i, fact) in list.iter_mut().enumerate() {
                        ui.push_id(i, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(value) = draft_field(
                                    ui,
                                    "bonus-name",
                                    &fact.key,
                                    (ui.available_width() - 180.0).clamp(80.0, 260.0),
                                    "Name",
                                    |v| v.trim().replace(':', ""),
                                ) {
                                    fact.key = value;
                                    modified = true;
                                }
                                if let Some(value) = draft_field(
                                    ui,
                                    "bonus-value",
                                    &fact.value,
                                    65.0,
                                    "Bonus",
                                    |v| v.trim().to_string(),
                                ) {
                                    fact.value = value;
                                    modified = true;
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(i);
                                }
                            });
                        });
                    }
                    if let Some(i) = remove {
                        list.remove(i);
                        modified = true;
                    }
                    if ui.small_button("Add").clicked() {
                        list.push(Fact {
                            key: if key == "saves" {
                                "str".into()
                            } else {
                                "perception".into()
                            },
                            value: "0".into(),
                        });
                        modified = true;
                    }
                    if modified {
                        changed = Some(set_bonuses(body, key, &list));
                    }
                });
        });
    }
    changed
}

fn treasure_sections(body: &str) -> Option<Vec<(String, String)>> {
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        let heading = t
            .strip_prefix("**")
            .and_then(|r| r.split_once(":**"))
            .filter(|(name, _)| {
                ["Coin", "Mundane", "Magic", "Hidden", "Notes"]
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(name))
            });
        if let Some((name, rest)) = heading {
            if sections
                .iter()
                .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
            {
                return None;
            }
            sections.push((name.to_string(), rest.trim_start().to_string()));
        } else if let Some((_, value)) = sections.last_mut() {
            if !value.is_empty() || !line.is_empty() {
                if !value.is_empty() {
                    value.push('\n');
                }
                value.push_str(line);
            }
        } else if !t.is_empty() {
            return None;
        }
    }
    (!sections.is_empty()).then_some(sections)
}

fn treasure_editor(ui: &mut egui::Ui, body: &str) -> Option<String> {
    let mut sections = treasure_sections(body)?;
    let mut changed = false;
    for (name, value) in &mut sections {
        ui.push_id(("treasure", name.clone()), |ui| {
            ui.label(egui::RichText::new(name.as_str()).color(theme::gold()));
            let id = ui.make_persistent_id("treasure-value");
            let mut text = value.clone();
            if ui.memory(|m| m.has_focus(id)) {
                if let Some(draft) = ui.data(|d| d.get_temp::<String>(id)) {
                    if draft.trim() == value.trim() {
                        text = draft;
                    }
                }
            }
            let edit = if name.eq_ignore_ascii_case("Coin") {
                egui::TextEdit::singleline(&mut text)
            } else {
                egui::TextEdit::multiline(&mut text).desired_rows(2)
            };
            if ui.add(edit.id(id).desired_width(f32::INFINITY)).changed() {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
                *value = text;
                changed = true;
            }
        });
    }
    changed.then(|| {
        sections
            .iter()
            .map(|(name, value)| {
                if value.is_empty() {
                    format!("**{name}:**")
                } else if name.eq_ignore_ascii_case("Coin")
                    || (name.eq_ignore_ascii_case("Hidden") && !value.contains('\n'))
                {
                    format!("**{name}:** {value}")
                } else {
                    format!("**{name}:**\n{value}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

const STAT_FIELDS: &[&str] = &[
    "name",
    "size",
    "type",
    "alignment",
    "ac",
    "hp",
    "hit_dice",
    "speed",
    "senses",
    "languages",
    "cr",
    "initiative",
    "damage_immunities",
    "damage_resistances",
    "damage_vulnerabilities",
    "condition_immunities",
];

fn statblock_editor(ui: &mut egui::Ui, body: &str) -> Option<String> {
    let mut changed = None;
    let mut keys: Vec<String> = body
        .lines()
        .filter_map(|line| {
            if line.starts_with(char::is_whitespace) || line.starts_with('-') {
                return None;
            }
            let (key, value) = line.split_once(':')?;
            let key = key.trim();
            if key.is_empty()
                || matches!(key, "layout" | "stats" | "abilities")
                || (value.trim().is_empty() && !STAT_FIELDS.iter().any(|field| *field == key))
                || matches!(value.trim(), "|" | ">" | "|-" | ">-")
            {
                return None;
            }
            Some(key.to_string())
        })
        .collect();
    keys.dedup();
    for key in ["name", "ac", "hp", "speed"] {
        if scalar(body, key).is_none() {
            keys.push(key.to_string());
        }
    }

    egui::Grid::new("statblock-fields")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            for key in &keys {
                ui.label(field_label(key));
                let value = scalar(body, key).unwrap_or_default();
                if let Some(value) =
                    draft_field(ui, &format!("stat-{key}"), &value, f32::INFINITY, "", |v| {
                        v.trim().to_string()
                    })
                {
                    changed = Some(set_scalar(body, key, &value, false));
                }
                ui.end_row();
            }
        });

    ui.menu_button("Add statblock field", |ui| {
        for key in STAT_FIELDS {
            if scalar(body, key).is_none() && ui.button(field_label(key)).clicked() {
                let initial = match *key {
                    "ac" | "hp" => "10",
                    "cr" | "initiative" => "0",
                    _ => "—",
                };
                changed = Some(set_scalar(body, key, initial, false));
                ui.close();
            }
        }
    });

    ui.add_space(6.0);
    let stats_key = if scalar(body, "abilities").is_some() {
        "abilities"
    } else {
        "stats"
    };
    let mut stats: Vec<i32> = scalar(body, stats_key)
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if stats.is_empty() {
        stats = vec![10; 6];
    }
    if stats.len() == 6 {
        let mut stats_changed = false;
        ui.columns(6, |cols| {
            for (i, name) in ["STR", "DEX", "CON", "INT", "WIS", "CHA"]
                .iter()
                .enumerate()
            {
                cols[i].vertical_centered(|ui| {
                    ui.label(egui::RichText::new(*name).color(theme::muted()));
                    stats_changed |= ui
                        .add(egui::DragValue::new(&mut stats[i]).range(0..=99))
                        .changed();
                    ui.label(
                        egui::RichText::new(format!("{:+}", (stats[i] - 10).div_euclid(2)))
                            .small()
                            .color(theme::muted()),
                    );
                });
            }
        });
        if stats_changed {
            let value = format!(
                "[{}]",
                stats
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            changed = Some(set_scalar(body, stats_key, &value, true));
        }
    }

    ui.add_space(6.0);
    if let Some(next) = bonus_editor(ui, body) {
        changed = Some(next);
    }

    for (key, title) in [
        ("traits", "Traits"),
        ("actions", "Actions"),
        ("bonus_actions", "Bonus actions"),
        ("reactions", "Reactions"),
        ("legendary", "Legendary actions"),
    ] {
        ui.push_id(key, |ui| {
            ui.add_space(6.0);
            let Some(mut list) = entries(body, key) else {
                theme::heading(ui, title, 17.0);
                ui.label(
                    egui::RichText::new(
                        "This section uses custom formatting. Edit it in the block's Markdown below.",
                    )
                    .color(theme::muted()),
                );
                return;
            };
            if list.is_empty() && matches!(key, "bonus_actions" | "reactions" | "legendary") {
                if ui
                    .small_button(format!("Add to {}", title.to_lowercase()))
                    .clicked()
                {
                    list.push(Entry::default());
                    changed = Some(set_entries(body, key, &list));
                }
                return;
            }
            theme::heading(ui, title, 17.0);
            let mut modified = false;
            let mut remove = None;
            for (i, entry) in list.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        modified |= ui
                            .add(
                                egui::TextEdit::singleline(&mut entry.name)
                                    .hint_text("Name")
                                    .desired_width((ui.available_width() - 80.0).max(100.0)),
                            )
                            .changed();
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    modified |= ui
                        .add(
                            egui::TextEdit::multiline(&mut entry.desc)
                                .hint_text("Description")
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        )
                        .changed();
                });
            }
            if let Some(i) = remove {
                list.remove(i);
                modified = true;
            }
            if ui.small_button(format!("Add to {}", title.to_lowercase())).clicked() {
                list.push(Entry::default());
                modified = true;
            }
            if modified {
                // Descriptions are stored on one YAML line.
                for entry in &mut list {
                    entry.desc = entry.desc.replace('\n', " ");
                }
                changed = Some(set_entries(body, key, &list));
            }
        });
    }
    changed
}

enum Action {
    Change(String),
    Delete,
    Duplicate,
    Move(isize),
    Insert(String),
    InsertAbove(String),
}

fn apply_action(
    text: &str,
    all: &[Segment],
    index: usize,
    action: Action,
) -> (String, Option<usize>) {
    let s = &all[index];
    let mut doc = Doc::new(text);
    let mut selected = Some(s.start);
    match action {
        Action::Change(next) => return (next, Some(s.start)),
        Action::Delete => {
            doc.lines.drain(s.start..s.end);
            selected = None;
        }
        Action::Duplicate => {
            let mut copy = vec![String::new()];
            copy.extend_from_slice(&doc.lines[s.start..s.end]);
            if doc
                .lines
                .get(s.end)
                .map(|l| !l.trim().is_empty())
                .unwrap_or(false)
            {
                copy.push(String::new());
            }
            selected = Some(s.end + 1);
            doc.lines.splice(s.end..s.end, copy);
        }
        Action::Move(direction) => {
            let parent = all
                .iter()
                .filter(|p| p.start < s.start && p.end >= s.end && p.depth < s.depth)
                .map(|p| p.start)
                .max();
            let parent_of = |other: &Segment| {
                all.iter()
                    .filter(|p| {
                        p.start < other.start && p.end >= other.end && p.depth < other.depth
                    })
                    .map(|p| p.start)
                    .max()
            };
            let sibling = if direction < 0 {
                all.iter()
                    .rev()
                    .find(|o| o.end <= s.start && o.depth == s.depth && parent_of(o) == parent)
            } else {
                all.iter()
                    .find(|o| o.start >= s.end && o.depth == s.depth && parent_of(o) == parent)
            };
            if let Some(other) = sibling {
                let (a, b) = if direction < 0 {
                    (other, s)
                } else {
                    (s, other)
                };
                let first = doc.lines[a.start..a.end].to_vec();
                let middle = doc.lines[a.end..b.start].to_vec();
                let second = doc.lines[b.start..b.end].to_vec();
                let new_start = if direction < 0 {
                    a.start
                } else {
                    a.start + second.len() + middle.len()
                };
                let mut replacement = second;
                replacement.extend(middle);
                replacement.extend(first);
                doc.lines.splice(a.start..b.end, replacement);
                selected = Some(new_start);
            }
        }
        Action::Insert(content) => {
            let at = s.end.min(doc.lines.len());
            let mut insert = vec![String::new()];
            insert.extend(content.lines().map(str::to_string));
            if doc
                .lines
                .get(at)
                .map(|l| !l.trim().is_empty())
                .unwrap_or(false)
            {
                insert.push(String::new());
            }
            selected = Some(at + 1);
            doc.lines.splice(at..at, insert);
        }
        Action::InsertAbove(content) => {
            let at = s.start.min(doc.lines.len());
            let mut insert: Vec<String> = content.lines().map(str::to_string).collect();
            insert.push(String::new());
            selected = Some(at);
            doc.lines.splice(at..at, insert);
        }
    }
    (doc.text(), selected)
}

fn append(text: &str, content: &str) -> (String, Option<usize>) {
    let mut doc = Doc::new(text);
    if !doc.lines.is_empty() {
        doc.lines.push(String::new());
    }
    let start = doc.lines.len();
    doc.lines.extend(content.lines().map(str::to_string));
    doc.trailing = true;
    (doc.text(), Some(start))
}

impl EditorState {
    fn record(&mut self, before: &str, coalesce: bool) {
        let now = std::time::Instant::now();
        let recent = self
            .last_edit
            .map(|t| now.duration_since(t).as_millis() < 800)
            .unwrap_or(false);
        if !coalesce || !recent || self.undo.is_empty() {
            self.undo.push(before.to_string());
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = Some(now);
    }
}

pub(in crate::app) fn import_portrait(folder: &Path, note: &str, source: &Path) -> std::io::Result<String> {
    use std::io::Write;
    let bytes = fs::read(source)?;
    tableside_core::images::decode(&bytes).map_err(std::io::Error::other)?;
    let parent = note.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    let relative_dir = if parent.is_empty() {
        "Art".to_string()
    } else {
        format!("{parent}/Art")
    };
    let dir = tableside_core::paths::safe_join(folder, &relative_dir)
        .ok_or_else(|| std::io::Error::other("Invalid campaign folder"))?;
    fs::create_dir_all(&dir)?;
    if !dir.canonicalize()?.starts_with(folder.canonicalize()?) {
        return Err(std::io::Error::other("Invalid campaign folder"));
    }
    let stem: String = source
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '|' | '#' | '\n' | '\r') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let ext = source
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    for n in 0..1000 {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(&name))
        {
            Ok(mut file) => {
                file.write_all(&bytes)?;
                return Ok(format!("{relative_dir}/{name}"));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("Too many images with the same name"))
}

#[cfg(test)]
pub(super) fn test_inline_segments(text: &str) -> Vec<markdown::InlineSegment> {
    inline_segments(&segments(text))
}

fn inline_segments(all: &[Segment]) -> Vec<markdown::InlineSegment> {
    all.iter()
        .map(|s| markdown::InlineSegment {
            start: s.start,
            end: s.end,
            label: label(s),
            prose: s.kind == Kind::Prose,
            top_level: s.depth == 0,
        })
        .collect()
}

impl DmApp {
    pub(super) fn record_editor_change(&mut self, before: &str) {
        self.editor.record(before, false);
    }

    fn editor_history(&mut self, redo: bool) {
        let next = if redo {
            self.editor.redo.pop()
        } else {
            self.editor.undo.pop()
        };
        if let Some(next) = next {
            let current = std::mem::replace(&mut self.note_text, next);
            if redo {
                self.editor.undo.push(current);
            } else {
                self.editor.redo.push(current);
            }
            self.note_dirty = true;
            self.editor.last_edit = None;
            self.editor.confirm_delete = false;
        }
    }

    pub(super) fn draw_note_editor(&mut self, ui: &mut egui::Ui) {
        note_spelling::configure(ui.ctx(), &self.data_dir);
        if self.editor.path != self.open_path {
            self.editor = EditorState {
                path: self.open_path.clone(),
                ..Default::default()
            };
        }
        let mut history: Option<bool> = None;
        ui.input_mut(|i| {
            let redo = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
            if i.consume_key(redo, egui::Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
            {
                history = Some(true);
            } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
                history = Some(false);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.editor.mode, Mode::Blocks, "Inline");
            ui.selectable_value(&mut self.editor.mode, Mode::Source, "Markdown");
            ui.selectable_value(&mut self.editor.mode, Mode::Preview, "Preview");
            ui.separator();
            if ui
                .add_enabled(!self.editor.undo.is_empty(), egui::Button::new("Undo"))
                .clicked()
            {
                history = Some(false);
            }
            if ui
                .add_enabled(!self.editor.redo.is_empty(), egui::Button::new("Redo"))
                .clicked()
            {
                history = Some(true);
            }
            if self.note_dirty {
                ui.label(
                    egui::RichText::new("Unsaved changes")
                        .small()
                        .color(theme::muted()),
                );
            }
        });
        ui.separator();

        if let Some(redo) = history {
            let next = if redo {
                self.editor.redo.pop()
            } else {
                self.editor.undo.pop()
            };
            if let Some(next) = next {
                let current = std::mem::replace(&mut self.note_text, next);
                if redo {
                    self.editor.undo.push(current);
                } else {
                    self.editor.redo.push(current);
                }
                self.note_dirty = true;
                self.editor.last_edit = None;
                self.editor.confirm_delete = false;
                if let Some(id) = ui.memory(|m| m.focused()) {
                    ui.data_mut(|d| d.remove::<String>(id));
                }
            }
        }

        match self.editor.mode {
            Mode::Source => {
                let before = self.note_text.clone();
                let mut requested = None;
                egui::ScrollArea::vertical()
                    .id_salt("editor-source")
                    .show(ui, |ui| {
                        let output = note_spelling::show(
                            ui,
                            &mut self.note_text,
                            "source",
                            30,
                            Some((!self.editor.undo.is_empty(), !self.editor.redo.is_empty())),
                        );
                        requested = output.history;
                        if output.response.changed() {
                            self.editor.record(&before, true);
                            self.note_dirty = true;
                        }
                    });
                if let Some(redo) = requested {
                    self.editor_history(redo);
                }
                return;
            }
            Mode::Preview => {
                let path = self.open_path.clone().unwrap_or_default();
                egui::ScrollArea::vertical()
                    .id_salt("editor-preview")
                    .show(ui, |ui| {
                        let _ = draw_markdown(
                            ui,
                            &self.note_text,
                            self.campaign.as_ref(),
                            &path,
                            &mut self.textures,
                            &mut self.selected_image,
                        );
                    });
                return;
            }
            Mode::Blocks => {}
        }

        let all = segments(&self.note_text);
        let images: Vec<String> = self
            .campaign
            .as_ref()
            .map(|c| {
                c.files
                    .iter()
                    .filter(|f| {
                        let ext = Path::new(f)
                            .extension()
                            .map(|e| format!(".{}", e.to_string_lossy()))
                            .unwrap_or_default();
                        is_image_ext(&ext)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let mut action: Option<(usize, Action)> = None;
        let mut added: Option<String> = None;
        let mut import = false;
        let mut done = false;
        let selected_index = self
            .editor
            .selected
            .and_then(|start| all.iter().position(|s| s.start == start));

        let path = self.open_path.clone().unwrap_or_default();
        let mut follow = None;
        let mut requested = None;
        let mut ensure_monster: Option<(usize, LookupRecord)> = None;
        if selected_index.is_some_and(|i| {
            let s = &all[i];
            matches!(s.kind, Kind::Callout | Kind::Quoted) && canonical(&s.name) == "combat"
        }) {
            if let Some(system) = self.campaign.as_ref().map(|c| c.system) {
                self.ensure_card_lookup(system);
            }
        }
        egui::ScrollArea::vertical()
            .id_salt(("editor-inline", &path))
                    .show(ui, |ui| {
                let editor = &mut self.editor;
                let note_text = self.note_text.as_str();
                let campaign = &self.campaign;
                let lookup = &self.lookup;
                let open_path = &self.open_path;
                let scroll_to_selected = std::mem::take(&mut editor.scroll_to_selected);
                let selected = editor.selected;
                let mut edit = |ui: &mut egui::Ui, start: usize, textures: &mut TextureCache| {
                    let Some(index) = all.iter().position(|s| s.start == start) else {
                            return;
                        };
                        let s = &all[index];
                        ui.horizontal_wrapped(|ui| {
                            theme::heading(ui, label(s), 18.0);
                        if ui.small_button("Done").clicked() {
                            done = true;
                        }
                            if ui.small_button("Move up").clicked() {
                                action = Some((index, Action::Move(-1)));
                            }
                            if ui.small_button("Move down").clicked() {
                                action = Some((index, Action::Move(1)));
                            }
                            if ui.small_button("Duplicate").clicked() {
                                action = Some((index, Action::Duplicate));
                            }
                        if !editor.confirm_delete && ui.small_button("Delete").clicked() {
                            editor.confirm_delete = true;
                            }
                        });
                    if editor.confirm_delete {
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(theme::blood(), "Delete this block?");
                                if ui.small_button("Yes, delete").clicked() {
                                    action = Some((index, Action::Delete));
                                editor.confirm_delete = false;
                                }
                                if ui.small_button("Keep block").clicked() {
                                editor.confirm_delete = false;
                                }
                            });
                        }
                        ui.separator();

                        if matches!(s.kind, Kind::Callout | Kind::Quoted) {
                            ui.horizontal(|ui| {
                                ui.label("Title");
                                if let Some(title) = draft_field(
                                    ui,
                                    &format!("title-{}", s.start),
                                    &s.title,
                                    f32::INFINITY,
                                    "Optional",
                                    |v| v.trim().to_string(),
                                ) {
                                action =
                                    Some((index, Action::Change(set_title(&note_text, s, &title))));
                                }
                            });
                        }

                    let mut content = body(&note_text, s);
                        let callout = matches!(s.kind, Kind::Callout | Kind::Quoted);
                        let sheet = callout && is_sheet(&s.name);
                        let treasure = callout
                            && canonical(&s.name) == "treasure"
                            && treasure_sections(&content).is_some();
                        let combat = callout && canonical(&s.name) == "combat";
                        let structured =
                            sheet || treasure || combat || s.kind == Kind::Statblock;
                        ui.push_id(("block-editor", s.start), |ui| {
                            if scene_editor::is_scene(s) {
                                if let Some(next) = scene_editor::draw(
                                    ui,
                                    note_text,
                                    s,
                                    campaign.as_ref(),
                                    open_path.as_deref().unwrap_or(""),
                                    textures,
                                ) {
                                    action = Some((index, Action::Change(next)));
                                }
                            } else if sheet {
                                let lines: Vec<String> =
                                    content.lines().map(str::to_string).collect();
                                if let (Some(i), Some(campaign)) =
                                (portrait_index(&lines), campaign.as_ref())
                                {
                                    let line = lines[i].trim();
                                    let name = if let Some(inner) =
                                        line.strip_prefix("![[").and_then(|l| l.strip_suffix("]]"))
                                    {
                                        inner.split('|').next().unwrap_or(inner)
                                    } else {
                                        line.split_once("](")
                                            .map(|(_, n)| n.trim_end_matches(')'))
                                            .unwrap_or("")
                                    };
                                let path = open_path.as_deref().unwrap_or("");
                                    if let Some(rel) = resolve_map_image(campaign, path, name)
                                        .or_else(|| resolve_campaign_media(campaign, name))
                                    {
                                        if let Some(tex) =
                                        textures.get(ui.ctx(), &campaign.folder.join(rel))
                                        {
                                            let size = tex.resolution_vec2();
                                            let scale = (110.0 / size.x).min(110.0 / size.y);
                                            ui.image((tex.id(), size * scale));
                                        }
                                    }
                                }
                                if let Some(next) = sheet_editor(ui, &content, &images, &mut import)
                                {
                                action =
                                    Some((index, Action::Change(set_body(&note_text, s, &next))));
                                }
                            } else if treasure {
                                if let Some(next) = treasure_editor(ui, &content) {
                                action =
                                    Some((index, Action::Change(set_body(&note_text, s, &next))));
                                }
                            } else if combat {
                                if let Some(next) = combat_editor::combat_editor(
                                    ui,
                                    &content,
                                    campaign.as_ref(),
                                    lookup,
                                ) {
                                    action = Some((
                                        index,
                                        Action::Change(set_body(&note_text, s, &next.body)),
                                    ));
                                    if let Some(record) = next.monster {
                                        ensure_monster = Some((index, record));
                                    }
                                }
                            } else if s.kind == Kind::Statblock {
                                if let Some(next) = statblock_editor(ui, &content) {
                                action =
                                    Some((index, Action::Change(set_body(&note_text, s, &next))));
                                }
                            }

                        let rows = if structured {
                            6
                        } else {
                            content.lines().count().clamp(3, 16)
                        };

                            let mut markdown_editor = |ui: &mut egui::Ui| {
                                let output = note_spelling::show(
                                    ui,
                                    &mut content,
                                    "block-markdown",
                                    rows,
                                    Some((!editor.undo.is_empty(), !editor.redo.is_empty())),
                                );
                                if let Some(redo) = output.history {
                                    editor.requested_history = Some(redo);
                                }
                                if output.response.changed() {
                                    action = Some((
                                        index,
                                    Action::Change(set_body(&note_text, s, &content)),
                                    ));
                                }
                            };
                            if structured || scene_editor::is_scene(s) {
                                ui.add_space(6.0);
                                egui::CollapsingHeader::new("Block Markdown")
                                    .id_salt("structured-markdown")
                                    .show(ui, |ui| markdown_editor(ui));
                            } else {
                                markdown_editor(ui);
                            }

                            ui.add_space(6.0);
                            let in_scene = all.iter().any(|parent| {
                                parent.start < s.start
                                    && parent.end >= s.end
                                    && parent.depth < s.depth
                                    && canonical(&parent.name) == "scene"
                            });
                            ui.horizontal_wrapped(|ui| {
                                if let Some(content) =
                                    insert_menu(ui, "Insert block above", in_scene)
                                {
                                    action = Some((index, Action::InsertAbove(content)));
                                }
                                if let Some(content) =
                                    insert_menu(ui, "Insert block below", in_scene)
                                {
                                    action = Some((index, Action::Insert(content)));
                                }
                            });
                        });
                };
                let mut inline = markdown::InlineEditor {
                    segments: inline_segments(&all),
                    selected,
                    reading: false,
                    requested: None,
                    seen: Default::default(),
                    scroll_to_selected,
                    edit: Some(&mut edit),
                };
                let output = markdown::draw_inline(
                    ui,
                    note_text,
                    campaign.as_ref(),
                    &path,
                    &mut self.textures,
                    &mut self.selected_image,
                    None,
                    &mut inline,
                );
                follow = output.follow;

                // Keep content hidden by the renderer, such as front matter, editable.
                for segment in all.iter().filter(|s| s.depth == 0) {
                    if inline.seen.contains(&segment.start) {
                        continue;
                    }
                    ui.push_id(("unrendered-block", segment.start), |ui| {
                        if selected == Some(segment.start) {
                            if let Some(edit) = inline.edit.as_mut() {
                                edit(ui, segment.start, &mut self.textures);
                            }
                        } else if ui
                            .small_button(format!("Edit {}", block_summary(note_text, segment)))
                            .clicked()
                        {
                            inline.requested = Some(segment.start);
                        }
                    });
                }
                requested = inline.requested;
                inline.edit = None;
                if self.note_text.trim().is_empty() {
                    ui.label(egui::RichText::new("This note is empty.").color(theme::muted()));
                }
                ui.add_space(8.0);
                added = insert_menu(ui, "Add block", false);
            });
        if done {
            self.editor.selected = None;
            self.editor.confirm_delete = false;
            self.editor.last_edit = None;
        }
        if let Some(start) = requested {
            self.editor.selected = Some(start);
            self.editor.confirm_delete = false;
            self.editor.last_edit = None;
            ui.ctx().request_repaint();
        }

        self.finish_scene_editor(ui, &all);
        if import {
            if let (Some(index), Some(campaign), Some(path)) = (
                selected_index,
                self.campaign.as_ref(),
                self.open_path.as_deref(),
            ) {
                if let Some(source) = rfd::FileDialog::new()
                    .add_filter(
                        "Images",
                        &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"],
                    )
                    .pick_file()
                {
                    match import_portrait(&campaign.folder, path, &source) {
                        Ok(image) => {
                            let s = &all[index];
                            let content = set_portrait(&body(&self.note_text, s), Some(&image));
                            action = Some((
                                index,
                                Action::Change(set_body(&self.note_text, s, &content)),
                            ));
                            self.reload_campaign();
                        }
                        Err(error) => {
                            self.status = format!("Could not load the portrait: {error}");
                        }
                    }
                }
            }
        }

        if let Some((index, record)) = ensure_monster {
            if let Some(campaign) = self.campaign.as_ref() {
                let result = tableside_core::files::save_lookup(
                    campaign,
                    "bestiary",
                    None,
                    &record.name,
                    &record.markdown(),
                    "",
                    theme::hide_bundled(),
                );
                match result {
                    Ok((saved, _)) => {
                        self.reload_campaign();
                        // Use the saved sheet's name when it differs from the lookup record.
                        if let Some(campaign) = self.campaign.as_ref() {
                            let resolved = tableside_core::combat_sheet::find_character(
                                campaign,
                                &record.name,
                            );
                            if resolved.is_none_or(|c| c.relative_path != saved) {
                                if let Some(c) = campaign
                                    .bestiary
                                    .iter()
                                    .find(|c| c.relative_path == saved)
                                {
                                    if let Some((_, Action::Change(text))) = action.as_mut() {
                                        let s = &all[index];
                                        let mut fields =
                                            tableside_core::combat_sheet::CombatFields::parse(
                                                &body(&self.note_text, s),
                                            );
                                        fields.add(&c.name);
                                        *text = set_body(&self.note_text, s, &fields.serialize());
                                    }
                                }
                            }
                        }
                    }
                    Err(error) => {
                        self.status = format!("Could not add {}: {error}", record.name);
                        action = None;
                    }
                }
            }
        }

        let next = if let Some(content) = added {
            Some((append(&self.note_text, &content), false))
        } else {
            action.map(|(index, action)| {
                let coalesce = matches!(action, Action::Change(_));
                (apply_action(&self.note_text, &all, index, action), coalesce)
            })
        };
        if let Some(((next, selected), coalesce)) = next {
            if next != self.note_text {
                self.editor.record(&self.note_text, coalesce);
                self.note_text = next;
                self.note_dirty = true;
            }
            self.editor.selected = selected;
            if !coalesce && self.editor.selected.is_some() {
                self.editor.scroll_to_selected = true;
        }
        }
        if let Some(redo) = self.editor.requested_history.take() {
            self.editor_history(redo);
        }
        if done && self.editor.return_to_reading {
            if self.note_dirty {
                self.save_note();
            } else {
                self.editing = false;
                self.editor = EditorState::default();
            }
        }
        if let Some(target) = follow {
            self.open_file(&target);
        }
    }

    fn draw_start_here_look(&mut self, ui: &mut egui::Ui) {
        theme::card(theme::line()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new("Campaign look").family(theme::bold()).color(theme::gold()));
            ui.label(
                egui::RichText::new(
                    "Saved in this folder and remembered when you open it. The player TV stays black. Treasure currencies are under Help & settings.",
                )
                .small()
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            let current = self.console_theme();
            ui.horizontal_wrapped(|ui| {
                for (id, label, blurb) in tableside_core::settings::THEMES {
                    if ui
                        .selectable_label(current == id, label)
                        .on_hover_text(blurb)
                        .clicked()
                    {
                        self.set_pref("theme", serde_json::json!(id));
                        if self.campaign.is_some() {
                            self.set_campaign_pref("theme", serde_json::json!(id));
                            if id == "scifi" {
                                self.set_campaign_pref("holoPortraits", serde_json::json!(true));
                            }
                            if id == "matrix" {
                                self.set_campaign_pref("digitalRain", serde_json::json!(true));
                            }
                        }
                    }
                }
            });
            if self.campaign.is_some() {
                let current = self.console_theme();
                if current == "scifi" {
                    let mut on =
                        self.console.campaign_prefs["holoPortraits"].as_bool() != Some(false);
                    if ui.checkbox(&mut on, "Hologram portraits").changed() {
                        self.set_campaign_pref("holoPortraits", serde_json::json!(on));
                    }
                    ui.label(
                        egui::RichText::new("Player, NPC, beast, and gear art as a projector plate.")
                            .small()
                            .color(theme::muted()),
                    );
                }
                if current == "matrix" {
                    let mut on = self.console.campaign_prefs["digitalRain"].as_bool() != Some(false);
                    if ui.checkbox(&mut on, "Falling code").changed() {
                        self.set_campaign_pref("digitalRain", serde_json::json!(on));
                    }
                    ui.label(
                        egui::RichText::new("Slow wallpaper in the file list and notes.")
                            .small()
                            .color(theme::muted()),
                    );
                }
            }
        });
        ui.add_space(8.0);
    }

    pub(super) fn draw_readable_note(&mut self, ui: &mut egui::Ui, path: &str) -> Option<String> {
        if tableside_core::layout::is_start_here_path(path) {
            self.draw_start_here_look(ui);
        }
        let sheet_art = tableside_core::combat_sheet::is_art_sheet(path, &self.note_text);
        let mut showed_art = false;
        if let Some(campaign) = self.campaign.as_ref() {
            use std::hash::{Hash, Hasher};
            let hide = theme::hide_bundled();
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (&campaign.folder, path, &self.note_text, &campaign.files, hide).hash(&mut hasher);
            let key = hasher.finish();
            let id = egui::Id::unique("automatic-note-artwork");
            let cached = ui
                .ctx()
                .data(|d| d.get_temp::<(u64, Option<String>)>(id))
                .filter(|(k, _)| *k == key);
            let art = match cached {
                Some((_, art)) => art,
                None => {
                    let art = tableside_core::artwork::automatic_note_artwork(
                        campaign,
                        path,
                        &self.note_text,
                        hide,
                    );
                    ui.ctx().data_mut(|d| d.insert_temp(id, (key, art.clone())));
                    art
                }
            };
            if let Some(art) = art {
                if let Some(tex) = self.textures.get(ui.ctx(), &campaign.folder.join(&art)) {
                    let size = tex.resolution_vec2();
                    let wide = path.split('/').any(|p| {
                        matches!(
                            tableside_core::layout::canonical_folder(p).as_str(),
                            "places" | "factions"
                        )
                    });
                    let (max_w, max_h): (f32, f32) = if wide { (560.0, 315.0) } else { (280.0, 320.0) };
                    let scale = (max_w.min(ui.available_width()) / size.x)
                        .min(max_h / size.y)
                        .min(1.0);
                    let response = ui.add(
                        egui::Image::new((tex.id(), size * scale))
                            .corner_radius(4)
                            .sense(egui::Sense::click()),
                    );
                    if self.selected_image.as_deref() == Some(art.as_str()) {
                        ui.painter().rect_stroke(
                            response.rect,
                            4,
                            egui::Stroke::new(2.0, theme::gold()),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let hover = if sheet_art {
                        "Click for art options or to select"
                    } else {
                        "Click to select this image for the players"
                    };
                    if response.on_hover_text(hover).clicked() {
                        self.selected_image = Some(art);
                        if sheet_art {
                            note_portrait::toggle(ui.ctx(), path);
                        }
                    }
                    ui.add_space(8.0);
                    showed_art = true;
                }
            }
        }
        if sheet_art && !showed_art {
            let has_embedded = self.note_text.lines().any(|line| {
                let t = line.trim();
                t.starts_with("![[") || t.starts_with("![") || t.to_lowercase().contains("<img")
            });
            if !has_embedded {
                let size = Vec2::new(160.0, 200.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                ui.painter().rect_filled(rect, 4.0, theme::raised());
                ui.painter().rect_stroke(
                    rect,
                    4.0,
                    egui::Stroke::new(1.0, theme::line()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Click to load art",
                    egui::FontId::proportional(12.0),
                    theme::muted(),
                );
                if response
                    .on_hover_text("Click the blank to load art or pick campaign art")
                    .clicked()
                {
                    note_portrait::toggle(ui.ctx(), path);
                }
                ui.add_space(8.0);
            }
        }
        let all = segments(&self.note_text);
        let mut inline = markdown::InlineEditor {
            segments: inline_segments(&all),
            selected: None,
            reading: true,
            requested: None,
            seen: Default::default(),
            scroll_to_selected: false,
            edit: None,
        };
        let output = markdown::draw_inline(
            ui,
            &self.note_text,
            self.campaign.as_ref(),
            path,
            &mut self.textures,
            &mut self.selected_image,
            Some(&self.lookup),
            &mut inline,
        );
        let requested = inline.requested;
        self.apply_note_output(path, output.change, output.load_lookup, ui.ctx());
        if let Some(start) = requested {
            self.editor = EditorState {
                path: self.open_path.clone(),
                selected: Some(start),
                return_to_reading: true,
                ..Default::default()
            };
            self.editing = true;
            ui.ctx().request_repaint();
        }
        output.follow
    }
}

#[path = "note_scene_editor.rs"]
mod scene_editor;

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "# *Torren*\n\n[!pc]\n![[Torren.webp]]\n\n| | |\n|---|---|\n| **AC** | 14 |\n| **Home** | [[The Mill|mill]] |\n[!/pc]\n\n```statblock\nname: Torren\nac: 14\nhp: 12\nstats: [13, 16, 14, 10, 14, 8]\ntraits:\n  - name: Favored Enemy\n    desc: \"Tracks humanoids.\"\n```\n\n[!scene] Door\n[!gmonly]\nSecret\n[!/gmonly]\n[!/scene]\n";

    #[test]
    fn edits_sheet_fields_without_changing_other_blocks() {
        let all = segments(SHEET);
        let pc = all.iter().find(|s| s.name == "pc").unwrap();
        let content = body(SHEET, pc);
        let mut facts = sheet_facts(&content).unwrap().2;
        assert_eq!(facts[1].value, "[[The Mill|mill]]");
        facts[0].value = "16".into();
        let next = set_body(SHEET, pc, &write_facts(&content, &facts));
        assert!(next.contains("| **AC** | 16 |"));
        assert!(next.contains("![[Torren.webp]]"));
        assert_eq!(
            &next[next.find("```statblock").unwrap()..],
            &SHEET[SHEET.find("```statblock").unwrap()..]
        );
    }

    #[test]
    fn edits_statblock_values_and_entries() {
        let all = segments(SHEET);
        let stat = all.iter().find(|s| s.kind == Kind::Statblock).unwrap();
        let content = body(SHEET, stat);
        let content = set_scalar(&content, "hp", "20", false);
        let mut list = entries(&content, "traits").unwrap();
        list.push(Entry {
            name: "Spellcasting".into(),
            desc: "Wisdom: DC 13".into(),
        });
        let content = set_entries(&content, "traits", &list);
        assert_eq!(scalar(&content, "hp").as_deref(), Some("20"));
        assert_eq!(entries(&content, "traits").unwrap(), list);
        let unusual = "traits:\n  - A plain trait\n";
        assert!(entries(unusual, "traits").is_none());
    }

    #[test]
    fn moves_duplicates_and_deletes_blocks() {
        let all = segments(SHEET);
        let pc = all.iter().position(|s| s.name == "pc").unwrap();
        let (moved, selected) = apply_action(SHEET, &all, pc, Action::Move(1));
        assert!(moved.find("```statblock").unwrap() < moved.find("[!pc]").unwrap());
        let moved_segments = segments(&moved);
        assert_eq!(
            moved_segments
                .iter()
                .find(|s| Some(s.start) == selected)
                .unwrap()
                .name,
            "pc"
        );

        let (duplicated, _) = apply_action(SHEET, &all, pc, Action::Duplicate);
        assert_eq!(duplicated.matches("[!pc]").count(), 2);
        let (deleted, _) = apply_action(SHEET, &all, pc, Action::Delete);
        assert!(!deleted.contains("[!pc]"));
        assert!(deleted.contains("[!gmonly]"));
    }

    #[test]
    fn preserves_windows_line_endings_and_quoted_callouts() {
        let text = "> [!readaloud] Enter\r\n> Cold air.\r\n\r\nAfter.\r\n";
        let all = segments(text);
        assert_eq!(all[0].kind, Kind::Quoted);
        let next = set_body(text, &all[0], "Warm air.");
        assert_eq!(
            next,
            "> [!readaloud] Enter\r\n> Warm air.\r\n\r\nAfter.\r\n"
        );
    }

    #[test]
    fn edits_taglines_portraits_and_bonuses() {
        let original = "![[Old.png]]\n\n### *Quiet guide*\n\n| | |\n|---|---|\n| **AC** | 12 |";
        assert_eq!(tagline(original), "Quiet guide");
        let next = set_tagline(original, "Brave guide");
        let next = set_portrait(&next, Some("Party/Art/New.png"));
        assert!(next.contains("![[Party/Art/New.png]]"));
        assert!(next.contains("### *Brave guide*"));
        assert!(next.contains("| **AC** | 12 |"));
        assert!(!set_portrait(&next, None).contains("![["));

        let stats = "name: Wolf\nsaves:\n  - str: 3\nactions:\n";
        let mut saves = bonuses(stats, "saves").unwrap();
        saves[0].value = "4".into();
        assert_eq!(
            set_bonuses(stats, "saves", &saves),
            "name: Wolf\nsaves:\n  - str: 4\nactions:"
        );
    }

    #[test]
    fn recognizes_aliases_and_preserves_sample_notes() {
        let text =
            "> [!infobox]+ Old\n> Text\n\n[!loot] Cache\n**Coin:** 2 gp\n[!/treasure]\nAfter";
        let all = segments(text);
        assert_eq!(all[1].name, "loot");
        assert_eq!(all[2].kind, Kind::Prose);
        assert!(set_title(text, &all[0], "New").starts_with("> [!infobox]+ New"));

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let campaign = load_campaign(&root).unwrap();
        for file in campaign.files.iter().filter(|f| f.ends_with(".md")) {
            let text = read_note(&root, file).unwrap();
            assert_eq!(Doc::new(&text).text(), text, "{file}");
            for segment in segments(&text) {
                let content = body(&text, &segment);
                assert_eq!(set_body(&text, &segment, &content), text, "{file}");
                if segment.kind == Kind::Statblock {
                    for key in ["traits", "actions", "saves", "skillsaves"] {
                        if key == "saves" || key == "skillsaves" {
                            assert!(bonuses(&content, key).is_some(), "{file}: {key}");
                        } else {
                            assert!(entries(&content, key).is_some(), "{file}: {key}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn imports_portraits_without_overwriting_existing_images() {
        let root = std::env::temp_dir().join(format!(
            "tableside-portrait-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resources/icon.png");
        let first = import_portrait(&root, "Party/Hero.md", &source).unwrap();
        let second = import_portrait(&root, "Party/Hero.md", &source).unwrap();
        assert_eq!(first, "Party/Art/icon.png");
        assert_eq!(second, "Party/Art/icon-1.png");
        assert_eq!(
            fs::read(root.join(first)).unwrap(),
            fs::read(&source).unwrap()
        );
        fs::remove_dir_all(root).unwrap();
    }
}
