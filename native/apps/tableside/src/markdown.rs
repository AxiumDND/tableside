use super::*;

#[path = "markdown_cards.rs"]
mod cards;
#[path = "markdown_combat.rs"]
pub(super) mod combat_rolls;
#[path = "markdown_inline.rs"]
mod inline_edit;
use crate::theme::{blood, line, moss, muted, raised};
pub(super) use inline_edit::{InlineEditor, InlineSegment};

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Line(String),
    Callout {
        kind: String,
        title: String,
        body: Vec<Block>,
        source: Option<tableside_core::note_cards::Callout>,
    },
    Code {
        lang: String,
        text: String,
    },
    Shop(usize),
    /// Source position used only to build the inline editor.
    At(usize),
    Editable {
        start: usize,
        body: Vec<Block>,
    },
}

thread_local! {
    static TRACK_SOURCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn parse_for_editing(lines: &[SourceLine]) -> Vec<Block> {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACK_SOURCE.with(|t| t.set(self.0));
        }
    }
    let _reset = Reset(TRACK_SOURCE.with(|t| t.replace(true)));
    parse_source(lines)
}

fn push_block(blocks: &mut Vec<Block>, start: usize, block: Block) {
    if TRACK_SOURCE.with(|t| t.get()) {
        blocks.push(Block::At(start));
    }
    blocks.push(block);
}

fn canonical(kind: &str) -> String {
    let kind = kind.trim().trim_end_matches(['+', '-']).to_lowercase();
    match kind.as_str() {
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
        "calendar" | "almanac" | "datebook" => "calendar",
        "inn" | "store" => "shop",
        "tale" | "chronicle" => "legend",
        "body" => "text",
        "toc" | "contents" => "links",
        _ => return kind,
    }
    .to_string()
}

fn valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn open_marker(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if close_marker(line).is_some() {
        return None;
    }
    let rest = line.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = &rest[..end];
    if !valid_kind(kind) || kind.to_lowercase().starts_with("end") {
        return None;
    }
    let title = rest[end + 1..].trim_start_matches(['+', '-']).trim();
    Some((canonical(kind), title.to_string()))
}

/// Closing marker type. An empty type is the legacy `[!end]` marker,
/// which closes the innermost callout.
fn close_marker(line: &str) -> Option<String> {
    let line = line.trim();
    let inner = line.strip_prefix("[!")?.strip_suffix(']')?;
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

fn closes(line: &str, kind: &str) -> bool {
    close_marker(line).is_some_and(|close| close.is_empty() || close == kind)
}

fn unquote(line: &str) -> String {
    let line = line.trim_start();
    let rest = line.strip_prefix('>').unwrap_or(line);
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

#[cfg(test)]
fn strip_comments(markdown: &str) -> Vec<String> {
    source_lines(markdown).into_iter().map(|l| l.text).collect()
}

fn source_lines(markdown: &str) -> Vec<SourceLine> {
    let mut result = Vec::new();
    let mut fence = false;
    let mut comment = false;
    let lines: Vec<&str> = markdown.lines().collect();
    let mut start = 0;
    if lines.first().map(|l| l.trim()) == Some("---") {
        if let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            start = end + 2;
        }
    }
    for (index, line) in lines.iter().enumerate().skip(start) {
        if !comment && line.trim_start().starts_with("```") {
            fence = !fence;
            result.push(SourceLine {
                text: (*line).to_string(),
                index,
                quotes: 0,
                shop: ShopMark::None,
            });
            continue;
        }
        if fence {
            result.push(SourceLine {
                text: (*line).to_string(),
                index,
                quotes: 0,
                shop: ShopMark::None,
            });
            continue;
        }
        let mut rest = *line;
        let mut out = String::new();
        let mut removed = false;
        loop {
            if comment {
                if let Some(end) = rest.find("-->") {
                    rest = &rest[end + 3..];
                    comment = false;
                } else {
                    break;
                }
            } else if let Some(begin) = rest.find("<!--") {
                out.push_str(&rest[..begin]);
                rest = &rest[begin + 4..];
                comment = true;
                removed = true;
            } else {
                out.push_str(rest);
                break;
            }
        }
        if removed && out.trim().is_empty() {
            continue;
        }
        if out.trim_start().starts_with("//") {
            continue;
        }
        result.push(SourceLine {
            text: out,
            index,
            quotes: 0,
            shop: ShopMark::None,
        });
    }
    result
}

#[derive(Debug, Clone)]
struct SourceLine {
    text: String,
    index: usize,
    quotes: usize,
    shop: ShopMark,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum ShopMark {
    #[default]
    None,
    Start(usize),
    Skip,
}

impl std::ops::Deref for SourceLine {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl SourceLine {
    fn unquoted(&self) -> Self {
        Self {
            text: unquote(&self.text),
            index: self.index,
            quotes: self.quotes + 1,
            shop: self.shop,
        }
    }
}

#[cfg(test)]
fn parse(lines: &[String]) -> Vec<Block> {
    let lines: Vec<SourceLine> = lines
        .iter()
        .enumerate()
        .map(|(index, text)| SourceLine {
            text: text.clone(),
            index,
            quotes: 0,
            shop: ShopMark::None,
        })
        .collect();
    parse_source(&lines)
}

fn parse_source(lines: &[SourceLine]) -> Vec<Block> {
    let mut index = 0;
    parse_until(lines, &mut index, None)
}

fn parse_until(lines: &[SourceLine], index: &mut usize, closing: Option<&str>) -> Vec<Block> {
    parse_until_closed(lines, index, closing, &mut false)
}

fn parse_until_closed(
    lines: &[SourceLine],
    index: &mut usize,
    closing: Option<&str>,
    was_closed: &mut bool,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    while *index < lines.len() {
        let line = &lines[*index];
        let trimmed = line.trim();
        let start_index = line.index;
        *index += 1;

        match line.shop {
            ShopMark::Start(shop) => {
                push_block(&mut blocks, start_index, Block::Shop(shop));
                continue;
            }
            ShopMark::Skip => continue,
            ShopMark::None => {}
        }

        if statblock_layout(trimmed) {
            let mut body = vec![line.text.trim().to_string()];
            while *index < lines.len() {
                let next = &lines[*index];
                let t = next.trim();
                if t.starts_with("```")
                    || open_marker(t).is_some()
                    || close_marker(t).is_some()
                    || heading_line(t).is_some()
                    || (!t.is_empty() && !statblock_line(next))
                {
                    break;
                }
                body.push(next.text.to_string());
                *index += 1;
            }
            while body.last().is_some_and(|l| l.trim().is_empty()) {
                body.pop();
            }
            blocks.push(Block::Code {
                lang: "statblock".into(),
                text: body.join("\n"),
            });
            continue;
        }

        if trimmed.starts_with("```") {
            let lang = trimmed.trim_start_matches('`').trim().to_lowercase();
            let mut body = Vec::new();
            while *index < lines.len() {
                let next = &lines[*index];
                *index += 1;
                if next.trim().starts_with("```") {
                    break;
                }
                body.push(next.text.as_str());
            }
            push_block(
                &mut blocks,
                start_index,
                Block::Code {
                    lang,
                    text: body.join("\n"),
                },
            );
            continue;
        }

        if close_marker(trimmed).is_some() {
            if closing.is_some_and(|kind| closes(trimmed, kind)) {
                *was_closed = true;
                return blocks;
            }
            continue;
        }

        if let Some((kind, title)) = open_marker(trimmed) {
            // An unclosed callout contains the rest of the note, as in Electron.
            let mut closed = false;
            let body = parse_until_closed(lines, index, Some(&kind), &mut closed);
            let last = &lines[*index - 1];
            let source = closed.then(|| tableside_core::note_cards::Callout {
                kind: kind.clone(),
                title: title.clone(),
                start: start_index,
                end: last.index + 1,
                body_quotes: line.quotes,
                quoted: false,
            });
            push_block(
                &mut blocks,
                start_index,
                Block::Callout {
                    kind,
                    title,
                    body,
                    source,
                },
            );
            continue;
        }

        if trimmed.starts_with('>') {
            let first = unquote(trimmed);
            if let Some((kind, title)) = open_marker(&first) {
                let mut body = Vec::new();
                while *index < lines.len() && lines[*index].trim_start().starts_with('>') {
                    body.push(lines[*index].unquoted());
                    *index += 1;
                }
                let source = Some(tableside_core::note_cards::Callout {
                    kind: kind.clone(),
                    title: title.clone(),
                    start: start_index,
                    end: lines[*index - 1].index + 1,
                    body_quotes: line.quotes + 1,
                    quoted: true,
                });
                push_block(
                    &mut blocks,
                    start_index,
                    Block::Callout {
                        kind,
                        title,
                        body: parse_source(&body),
                        source,
                    },
                );
                continue;
            }
            let mut body = vec![line.unquoted()];
            while *index < lines.len() && lines[*index].trim_start().starts_with('>') {
                let next = lines[*index].unquoted();
                if open_marker(&next).is_some() {
                    break;
                }
                body.push(next);
                *index += 1;
            }
            push_block(
                &mut blocks,
                start_index,
                Block::Callout {
                    kind: "quote".into(),
                    title: String::new(),
                    body: parse_source(&body),
                    source: None,
                },
            );
            continue;
        }

        push_block(&mut blocks, start_index, Block::Line(line.text.clone()));
    }
    blocks
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: Option<Link>,
}

#[derive(Debug, Clone, PartialEq)]
enum Link {
    Note(String),
    Markdown(String),
    Embed(String),
    Image(String),
    HtmlImage(String),
    Url(String),
}

thread_local! {
    static REFERENCES: std::cell::RefCell<tableside_core::note_markup::References> =
        std::cell::RefCell::new(Default::default());
}

fn reference(text: &str) -> Option<(usize, &str, String, bool)> {
    REFERENCES.with(|r| r.borrow().parse(text))
}

#[derive(Debug, Clone, Copy, Default)]
struct Format {
    bold: bool,
    italic: bool,
    strike: bool,
}

fn inline(text: &str) -> Vec<Span> {
    let mut out = Vec::new();
    parse_inline(text, Format::default(), &mut out);
    out
}

fn push_text(out: &mut Vec<Span>, text: &str, format: Format) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.link.is_none()
            && !last.code
            && last.bold == format.bold
            && last.italic == format.italic
            && last.strike == format.strike
        {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Span {
        text: text.to_string(),
        bold: format.bold,
        italic: format.italic,
        strike: format.strike,
        ..Default::default()
    });
}

fn parse_inline(text: &str, format: Format, out: &mut Vec<Span>) {
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];

        if let Some(after) = rest.strip_prefix("![[").or_else(|| rest.strip_prefix("[[")) {
            if let Some(end) = after.find("]]") {
                let raw = &after[..end];
                let parsed = tableside_core::wiki::parse(raw);
                let embed = rest.starts_with("![[");
                out.push(Span {
                    text: parsed.label,
                    bold: format.bold,
                    italic: format.italic,
                    strike: format.strike,
                    link: Some(if embed {
                        Link::Embed(raw.to_string())
                    } else {
                        Link::Note(raw.to_string())
                    }),
                    ..Default::default()
                });
                i = text.len() - after.len() + end + 2;
                continue;
            }
        }

        if let Some((len, src)) = tableside_core::note_markup::html_image(rest) {
            out.push(Span {
                text: src.clone(),
                link: Some(Link::HtmlImage(src)),
                ..Default::default()
            });
            i += len;
            continue;
        }

        if let Some((len, label, target, image)) = reference(rest) {
            let link = if image {
                Link::Image(target)
            } else if target.starts_with("https://") || target.starts_with("http://") {
                Link::Url(target)
            } else {
                Link::Markdown(target)
            };
            out.push(Span {
                text: plain(label),
                bold: format.bold,
                italic: format.italic,
                strike: format.strike,
                link: Some(link),
                ..Default::default()
            });
            i += len;
            continue;
        }

        if rest.starts_with('[') || rest.starts_with("![") {
            let offset = usize::from(rest.starts_with('!'));
            if let Some(mid) = rest[offset + 1..].find("](") {
                let mid = mid + offset + 1;
                if let Some(end) = rest[mid + 2..].find(')') {
                    let label = &rest[offset + 1..mid];
                    let raw_target = &rest[mid + 2..mid + 2 + end];
                    let cleaned = tableside_core::note_markup::destination(raw_target);
                    let target = cleaned.as_str();
                    let link = if offset == 1 {
                        Link::Image(target.to_string())
                    } else if target.starts_with("https://") || target.starts_with("http://") {
                        Link::Url(target.to_string())
                    } else {
                        Link::Markdown(target.to_string())
                    };
                    out.push(Span {
                        text: plain(label),
                        bold: format.bold,
                        italic: format.italic,
                        link: Some(link),
                        ..Default::default()
                    });
                    i += mid + 2 + end + 1;
                    continue;
                }
            }
        }

        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                out.push(Span {
                    text: after[..end].to_string(),
                    code: true,
                    ..Default::default()
                });
                i += end + 2;
                continue;
            }
        }

        let mut matched = false;
        for delimiter in ["***", "**", "~~", "*", "__", "_"] {
            if let Some(after) = rest.strip_prefix(delimiter) {
                if delimiter.starts_with('_') {
                    let previous = text[..i].chars().next_back();
                    if previous.map(|c| c.is_alphanumeric()).unwrap_or(false) {
                        continue;
                    }
                }
                if after.starts_with(char::is_whitespace) || after.is_empty() {
                    continue;
                }
                let mut search = 0;
                let mut closing = None;
                while let Some(found) = after[search..].find(delimiter) {
                    let pos = search + found;
                    let next = after[pos + delimiter.len()..].chars().next();
                    let word_ok = !delimiter.starts_with('_')
                        || !next.map(|c| c.is_alphanumeric()).unwrap_or(false);
                    if pos > 0 && word_ok {
                        closing = Some(pos);
                        break;
                    }
                    search = pos + delimiter.len();
                }
                if let Some(end) = closing {
                    let mut nested = format;
                    match delimiter {
                        "***" => {
                            nested.bold = true;
                            nested.italic = true;
                        }
                        "**" | "__" => nested.bold = true,
                        "~~" => nested.strike = true,
                        _ => nested.italic = true,
                    }
                    parse_inline(&after[..end], nested, out);
                    i += delimiter.len() * 2 + end;
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }

        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '<' || c == '>' || c == '|')
                .unwrap_or(rest.len());
            let url = &rest[..end];
            out.push(Span {
                text: url.to_string(),
                link: Some(Link::Url(url.to_string())),
                ..Default::default()
            });
            i += end;
            continue;
        }

        if let Some(after) = rest.strip_prefix('\\') {
            if let Some(c) = after.chars().next() {
                if c.is_ascii_punctuation() {
                    push_text(out, &c.to_string(), format);
                    i += 1 + c.len_utf8();
                    continue;
                }
            }
        }

        let c = rest.chars().next().unwrap();
        push_text(out, &rest[..c.len_utf8()], format);
        i += c.len_utf8();
    }
}

fn plain(text: &str) -> String {
    // Used only for markdown link labels.
    text.replace("**", "").replace('*', "").replace('`', "")
}

fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut wiki = false;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'|') {
            current.push('|');
            i += 2;
            continue;
        }
        if chars[i] == '[' && chars.get(i + 1) == Some(&'[') {
            wiki = true;
        }
        if chars[i] == ']' && chars.get(i + 1) == Some(&']') {
            wiki = false;
        }
        if chars[i] == '|' && !wiki {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(chars[i]);
        }
        i += 1;
    }
    if !current.trim().is_empty() || !line.ends_with('|') {
        cells.push(current.trim().to_string());
    }
    cells
}

fn is_table_separator(line: &str) -> bool {
    let cells = table_cells(line);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let c = c.trim().trim_start_matches(':').trim_end_matches(':');
            !c.is_empty() && c.chars().all(|ch| ch == '-')
        })
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Heading {
    pub text: String,
    pub level: usize,
}

pub(super) fn headings(markdown: &str) -> Vec<Heading> {
    source_lines(markdown)
        .iter()
        .scan(false, |fence, line| {
            if line.trim_start().starts_with("```") {
                *fence = !*fence;
                return Some(None);
            }
            Some((!*fence).then_some(line))
        })
        .flatten()
        .filter_map(|line| {
            let (level, title) = heading_line(line)?;
            if level > 3 {
                return None;
            }
            let text: String = title
                .chars()
                .filter(|c| !matches!(c, '#' | '*' | '_' | '`'))
                .collect();
            Some(Heading {
                text: text.trim().to_string(),
                level,
            })
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct HeadingJump {
    pub path: String,
    pub id: String,
    pub occurrence: usize,
}

pub(super) fn request_heading_jump(
    ctx: &egui::Context,
    path: &str,
    headings: &[Heading],
    index: usize,
) {
    let id = tableside_core::wiki::heading_id(&headings[index].text);
    let occurrence = headings[..index]
        .iter()
        .filter(|h| tableside_core::wiki::heading_id(&h.text) == id)
        .count();
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("note-header-heading-jump"),
            HeadingJump {
                path: path.to_string(),
                id,
                occurrence,
            },
        )
    });
    ctx.request_repaint();
}

fn statblock_layout(line: &str) -> bool {
    let Some((key, value)) = line.split_once(':') else {
        return false;
    };
    key.trim().eq_ignore_ascii_case("layout")
        && matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "basic 5e layout" | "basic pf2e layout" | "basic v5 layout"
        )
}

fn statblock_line(line: &str) -> bool {
    let indented = line.starts_with(' ') || line.starts_with('\t');
    let t = line.trim();
    if indented {
        return t.starts_with("- ")
            || t.starts_with("name:")
            || t.starts_with("desc:")
            || t.contains(':');
    }
    t.split_once(':').is_some_and(|(key, _)| {
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

fn heading_line(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let count = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&count) && line[count..].starts_with(' ') {
        Some((count, line[count..].trim()))
    } else {
        None
    }
}

fn block_heading(block: &Block) -> Option<(usize, String)> {
    match block {
        Block::Line(line) => {
            heading_line(line.trim()).map(|(level, title)| (level, title.to_string()))
        }
        Block::Editable { body, .. } => body.iter().find_map(block_heading),
        _ => None,
    }
}

fn block_plain_line(block: &Block) -> Option<&str> {
    match block {
        Block::Line(line) => Some(line.as_str()),
        Block::Editable { body, .. } => {
            let mut found = None;
            for inner in body {
                if matches!(inner, Block::At(_)) {
                    continue;
                }
                if found.is_some() {
                    return None;
                }
                found = block_plain_line(inner);
            }
            found
        }
        _ => None,
    }
}

fn append_block_markdown(block: &Block, out: &mut String) {
    match block {
        Block::Line(line) => {
            out.push_str(line);
            out.push('\n');
        }
        Block::At(_) => {}
        Block::Editable { body, .. } => {
            for inner in body {
                append_block_markdown(inner, out);
            }
        }
        Block::Callout {
            kind, title, body, ..
        } => {
            out.push_str("[!");
            out.push_str(kind);
            if !title.is_empty() {
                out.push(' ');
                out.push_str(title);
            }
            out.push('\n');
            for inner in body {
                append_block_markdown(inner, out);
            }
            out.push_str("[!/");
            out.push_str(kind);
            out.push_str("]\n");
        }
        Block::Code { lang, text } => {
            out.push_str("```");
            out.push_str(lang);
            out.push('\n');
            out.push_str(text);
            out.push_str("\n```\n");
        }
        Block::Shop(_) => {}
    }
}

fn starts_legacy_combat(block: &Block) -> Option<String> {
    let Block::Line(line) = block else {
        return None;
    };
    let (level, title) = heading_line(line.trim())?;
    (level <= 2 && tableside_core::combat_sheet::is_combat_heading(title))
        .then(|| title.to_string())
}

fn next_section_heading(block: &Block) -> bool {
    block_heading(block).is_some_and(|(level, _)| level <= 2)
}

fn standalone_image(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some((len, src)) = tableside_core::note_markup::html_image(line) {
        if len == line.len() {
            return Some(src);
        }
    }
    if let Some(inner) = line.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")) {
        if !inner.contains("]]") {
            return Some(inner.split('|').next().unwrap_or(inner).trim().to_string());
        }
    }
    if line.starts_with("![") {
        if let Some((len, _, target, true)) = reference(line) {
            if len == line.len() {
                return Some(target);
            }
        }
    }
    if let Some(inner) = line.strip_prefix("![").and_then(|s| s.strip_suffix(')')) {
        if let Some((_, target)) = inner.split_once("](") {
            return Some(tableside_core::note_markup::destination(target));
        }
    }
    None
}

fn is_sheet(kind: &str) -> bool {
    matches!(
        kind,
        "pc" | "npc" | "monster" | "place" | "shop" | "faction" | "gear" | "spell" | "infobox"
    )
}

fn block_label(kind: &str) -> String {
    match kind {
        "readaloud" => "Read aloud".into(),
        "gmonly" => "GM only".into(),
        "abstract" => "Summary".into(),
        "crawl" => "Opening crawl".into(),
        "legend" => "Campfire chronicle".into(),
        "pc" => "Player character".into(),
        "npc" => "NPC".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TextStyle {
    size: f32,
    color: Color32,
    italic: bool,
    display: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 15.0,
            color: ink(),
            italic: false,
            display: false,
        }
    }
}

struct Renderer<'a, 'b, 'c> {
    campaign: Option<&'a Campaign>,
    note_path: &'a str,
    textures: &'a mut TextureCache,
    selected: &'a mut Option<String>,
    follow: Option<String>,
    counter: usize,
    statblock_counter: usize,
    hide_bundled: bool,
    bundled_image: Option<String>,
    source: &'a str,
    editable: bool,
    lookup: &'a [LookupRecord],
    change: Option<cards::Change>,
    load_lookup: bool,
    shops: Vec<tableside_core::shop::Shop>,
    currencies: std::cell::OnceCell<Vec<tableside_core::settings::Currency>>,
    links: HashMap<(bool, String), Option<tableside_core::wiki::Resolved>>,
    images: HashMap<String, Option<String>>,
    inline: Option<&'b mut inline_edit::InlineEditor<'c>>,
    portrait_click: bool,
}

impl Renderer<'_, '_, '_> {
    fn rich(&mut self, ui: &mut egui::Ui, text: &str, style: TextStyle) {
        let spans = inline(text);
        // `horizontal_wrapped` starts at interact_size.y (26). Display headings
        // are taller than that, so raise the row minimum to fit the type size.
        let row_height = (style.size * 1.45).max(ui.spacing().interact_size.y);
        ui.horizontal_wrapped(|ui| {
            ui.set_min_height(row_height);
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 4.0);
            for span in spans {
                let mut rich = egui::RichText::new(&span.text)
                    .size(style.size)
                    .color(style.color);
                if style.display {
                    rich = rich.family(theme::display());
                } else if span.bold {
                    rich = rich.family(theme::bold());
                }
                if span.bold && !style.display {
                    rich = rich.color(theme::bold_text());
                }
                if span.italic || style.italic {
                    rich = rich.italics();
                }
                if span.strike {
                    rich = rich.strikethrough();
                }
                if span.code {
                    rich = rich.monospace().background_color(raised());
                }
                match span.link {
                    Some(Link::Image(target)) => {
                        self.image(ui, &target, 160.0, 160.0);
                    }
                    Some(Link::HtmlImage(target)) => {
                        let found = self.campaign.is_some_and(|c| {
                            tableside_core::remote_images::register(&target)
                                .or_else(|| {
                                    tableside_core::wiki::resolve_image(c, self.note_path, &target)
                                })
                                .or_else(|| resolve_map_image(c, self.note_path, &target))
                                .or_else(|| resolve_campaign_media(c, &target))
                                .is_some()
                        });
                        if found {
                            self.image(ui, &target, 160.0, 160.0);
                        }
                    }
                    Some(Link::Embed(target)) => {
                        let image = self.campaign.and_then(|c| {
                            tableside_core::remote_images::register(&target).or_else(|| {
                                tableside_core::wiki::resolve_image(c, self.note_path, &target)
                            })
                        });
                        if image.is_some() {
                            self.image(ui, &target, 160.0, 160.0);
                        } else {
                            let resolved = self.campaign.and_then(|c| {
                                tableside_core::wiki::resolve(c, &target, self.note_path)
                            });
                            if let Some(resolved) = resolved {
                                self.note_link(ui, rich, resolved);
                            } else {
                                ui.label(rich.color(muted()));
                            }
                        }
                    }
                    Some(link @ (Link::Note(_) | Link::Markdown(_))) => {
                        let (markdown, target) = match link {
                            Link::Markdown(t) => (true, t),
                            Link::Note(t) => (false, t),
                            _ => unreachable!(),
                        };
                        let campaign = self.campaign;
                        let from = self.note_path;
                        let resolved = self
                            .links
                            .entry((markdown, target.clone()))
                            .or_insert_with(|| {
                                campaign.and_then(|c| {
                                    if markdown {
                                        tableside_core::wiki::resolve_markdown(c, &target, from)
                                    } else {
                                        tableside_core::wiki::resolve(c, &target, from)
                                    }
                                })
                            })
                            .clone();
                        if let Some(resolved) = resolved {
                            if resolved.kind == tableside_core::wiki::LinkKind::Image && !markdown {
                                let name = resolved.path.clone();
                                self.image(ui, &name, 160.0, 160.0);
                            } else {
                                self.note_link(ui, rich, resolved);
                            }
                        } else {
                            ui.label(rich.color(gold()));
                        }
                    }
                    Some(Link::Url(url)) => {
                        ui.hyperlink_to(rich.color(gold()), url);
                    }
                    None => {
                        ui.add(egui::Label::new(rich).wrap());
                    }
                }
            }
        });
    }

    fn image(&mut self, ui: &mut egui::Ui, name: &str, max_width: f32, max_height: f32) {
        let Some(campaign) = self.campaign else {
            return;
        };
        if self.hide_bundled && self.bundled_image.is_none() {
            self.bundled_image = Some(name.to_string());
        }
        if self.hide_bundled && self.bundled_image.as_deref() == Some(name) {
            return;
        }
        let from = self.note_path;
        let resolved = self
            .images
            .entry(name.to_string())
            .or_insert_with(|| {
                tableside_core::remote_images::register(name)
                    .or_else(|| tableside_core::wiki::resolve_image(campaign, from, name))
                    .or_else(|| resolve_map_image(campaign, from, name))
                    .or_else(|| resolve_campaign_media(campaign, name))
            })
            .clone();
        if let Some(rel) = resolved {
            if let Some(tex) = self.textures.get(ui.ctx(), &campaign.folder.join(&rel)) {
                let size = tex.resolution_vec2();
                let scale = (max_width.min(ui.available_width()) / size.x)
                    .min(max_height / size.y)
                    .min(1.0);
                let holo = theme::holo()
                    && self.note_path.split('/').any(|part| {
                        matches!(
                            tableside_core::layout::canonical_folder(part).as_str(),
                            "party" | "npcs" | "bestiary" | "gear"
                        )
                    });
                let mut image = egui::Image::new((tex.id(), size * scale)).corner_radius(4);
                if holo {
                    image = image.tint(Color32::from_rgb(0xA8, 0xE8, 0xFF));
                }
                let response = ui.add(image.sense(Sense::click()));
                if self.selected.as_deref() == Some(rel.as_str()) {
                    ui.painter().rect_stroke(
                        response.rect,
                        4,
                        egui::Stroke::new(2.0, gold()),
                        egui::StrokeKind::Inside,
                    );
                }
                let portrait = self.portrait_click;
                let hover = if portrait {
                    "Click for art options or to select"
                } else {
                    "Click to select this image for the players"
                };
                if response.on_hover_text(hover).clicked() {
                    *self.selected = Some(rel.clone());
                    if portrait {
                        super::note_portrait::toggle(ui.ctx(), self.note_path);
                    }
                }
                return;
            }
            if let Some(url) = tableside_core::remote_images::url_for_path(Path::new(&rel)) {
                let text = if tableside_core::remote_images::failed(&url) {
                    format!("Could not load image: {url}")
                } else {
                    "Loading image…".to_string()
                };
                ui.label(egui::RichText::new(text).color(muted()));
            } else {
                ui.label(egui::RichText::new(rel).color(muted()));
            }
        } else {
            ui.label(egui::RichText::new(name).color(muted()));
        }
    }

    fn table(&mut self, ui: &mut egui::Ui, rows: &[Vec<String>]) {
        if rows.is_empty() {
            return;
        }
        let columns = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let facts = rows[0].iter().all(|c| c.trim().is_empty()) && columns == 2;
        let body = if facts { &rows[1..] } else { rows };
        let width = ui.available_width();
        let padding = 8.0;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (r, row) in body.iter().enumerate() {
                let header = !facts && r == 0;
                let fill = if header {
                    raised()
                } else if r % 2 == 0 {
                    if theme::active() == "classic" {
                        Color32::from_rgb(0x18, 0x1D, 0x26)
                    } else {
                        theme::panel_fill()
                    }
                } else {
                    Color32::TRANSPARENT
                };
                egui::Frame::new()
                    .fill(fill)
                    .inner_margin(egui::Margin::symmetric(0, 5))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for c in 0..columns {
                                let fraction = if facts {
                                    if c == 0 {
                                        0.34
                                    } else {
                                        0.66
                                    }
                                } else {
                                    1.0 / columns as f32
                                };
                                let cell_width = (width * fraction).max(20.0);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(cell_width, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(cell_width);
                                        egui::Frame::new()
                                            .inner_margin(egui::Margin::symmetric(padding as i8, 0))
                                            .show(ui, |ui| {
                                                ui.set_width(
                                                    (cell_width - padding * 2.0).max(10.0),
                                                );
                                                let value =
                                                    row.get(c).map(String::as_str).unwrap_or("");
                                                self.rich(
                                                    ui,
                                                    value,
                                                    TextStyle {
                                                        size: 14.0,
                                                        color: if header { gold() } else { ink() },
                                                        ..Default::default()
                                                    },
                                                );
                                            });
                                    },
                                );
                            }
                        });
                    });
                let (line, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                ui.painter().hline(
                    line.x_range(),
                    line.center().y,
                    egui::Stroke::new(1.0, theme::line()),
                );
            }
        });
        ui.add_space(8.0);
    }

    fn statblock(&mut self, ui: &mut egui::Ui, text: &str) {
        self.statblock_counter += 1;
        let rolls = combat_rolls::StatRolls::new(self.note_path, self.statblock_counter, text);
        theme::card(line()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.campaign.is_some()
                && tableside_core::combat_sheet::can_add_sheet_to_combat(
                    self.note_path,
                    self.source,
                )
            {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("Add to combat").clicked() {
                        combat_rolls::queue(
                            ui.ctx(),
                            combat_rolls::NoteAction::AddSheet(self.note_path.to_string()),
                        );
                    }
                });
            }
            rolls.last_result(ui);
            let lines: Vec<&str> = text.lines().collect();
            let mut section = String::new();
            let mut action = String::new();
            let mut summary_shown = false;
            for line in lines {
                if line.trim().is_empty() {
                    continue;
                }
                let indented = line.starts_with(' ') || line.starts_with('\t');
                let t = line.trim();
                if !indented {
                    if let Some((key, value)) = t.split_once(':') {
                        let key = key.trim();
                        let value = unquote_value(value);
                        section = key.to_lowercase();
                        match key {
                            "layout" => {}
                            "name" => {
                                theme::heading(ui, value, 22.0);
                            }
                            "stats" | "abilities" => {
                                let values: Vec<&str> = value
                                    .trim_matches(['[', ']'])
                                    .split(',')
                                    .map(str::trim)
                                    .collect();
                                let names = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
                                ui.columns(6, |cols| {
                                    for (i, col) in cols.iter_mut().enumerate() {
                                        col.vertical_centered(|ui| {
                                            ui.label(
                                                egui::RichText::new(names[i])
                                                    .small()
                                                    .color(muted()),
                                            );
                                            let raw = values.get(i).copied().unwrap_or("—");
                                            let label = match raw.parse::<i32>() {
                                                Ok(n) => {
                                                    let modifier = (n - 10).div_euclid(2);
                                                    format!("{n} ({modifier:+})")
                                                }
                                                Err(_) => raw.to_string(),
                                            };
                                            match raw.parse::<i32>() {
                                                Ok(n) => rolls.ability(ui, names[i], n, label),
                                                Err(_) => {
                                                    ui.label(label);
                                                }
                                            }
                                        });
                                    }
                                });
                                if !summary_shown {
                                    rolls.summary(ui);
                                    summary_shown = true;
                                }
                            }
                            _ if value.is_empty() => {
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(field_name(key))
                                        .family(theme::bold())
                                        .color(gold()),
                                );
                            }
                            _ => {
                                let label = match key {
                                    "ac" => "AC".to_string(),
                                    "hp" => "HP".to_string(),
                                    "cr" => "CR".to_string(),
                                    _ => field_name(key),
                                };
                                self.rich(
                                    ui,
                                    &format!("**{label}:** {value}"),
                                    TextStyle::default(),
                                );
                            }
                        }
                        continue;
                    }
                }
                let item = t.strip_prefix("- ").unwrap_or(t);
                if let Some(name) = item.strip_prefix("name:") {
                    action = unquote_value(name);
                    ui.add_space(2.0);
                    self.rich(
                        ui,
                        &format!("**{}**", unquote_value(name)),
                        TextStyle::default(),
                    );
                } else if let Some(desc) = item.strip_prefix("desc:") {
                    let desc = unquote_value(desc);
                    self.rich(ui, &desc, TextStyle::default());
                    if matches!(
                        section.as_str(),
                        "traits"
                            | "actions"
                            | "bonus_actions"
                            | "bonusactions"
                            | "reactions"
                            | "legendary"
                            | "legendary_actions"
                            | "legendaryactions"
                            | "lair_actions"
                    ) {
                        rolls.action(ui, &action, &desc);
                    }
                } else if let Some((key, value)) = item.split_once(':') {
                    let value = unquote_value(value);
                    if matches!(section.as_str(), "saves" | "skills" | "skillsaves") {
                        if let Ok(bonus) = value.trim_start_matches('+').parse::<i32>() {
                            let name = field_name(key);
                            let title = if section == "saves" {
                                format!("{name} save")
                            } else {
                                name.clone()
                            };
                            rolls.d20_button(ui, format!("{name} {bonus:+}"), bonus, &title);
                            continue;
                        }
                    }
                    let value = if matches!(section.as_str(), "saves" | "skills" | "skillsaves") {
                        value
                            .parse::<i32>()
                            .map(|n| format!("{n:+}"))
                            .unwrap_or(value)
                    } else {
                        value
                    };
                    self.rich(
                        ui,
                        &format!("**{}:** {value}", field_name(key)),
                        TextStyle::default(),
                    );
                } else {
                    self.rich(ui, item, TextStyle::default());
                }
            }
            if !summary_shown {
                rolls.summary(ui);
            }
        });
        ui.add_space(8.0);
    }

    fn links_card(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        source: Option<&tableside_core::note_cards::Callout>,
    ) {
        fn collect(blocks: &[Block], depth: usize, out: &mut Vec<(usize, String, usize)>) {
            for block in blocks {
                match block {
                    Block::Callout {
                        kind,
                        title,
                        body,
                        source: Some(source),
                    } => {
                        if !matches!(kind.as_str(), "links" | "toc" | "contents") {
                            let label = block_label(kind);
                            let title = plain(title);
                            let label = if title.trim().is_empty() {
                                label
                            } else {
                                format!("{label} — {}", title.trim())
                            };
                            out.push((source.start, label, depth));
                        }
                        collect(body, depth + 1, out);
                    }
                    Block::Editable { body, .. } => collect(body, depth, out),
                    _ => {}
                }
            }
        }
        let mut entries = Vec::new();
        collect(&parse_source(&source_lines(self.source)), 0, &mut entries);
        theme::card(line()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("LINKS")
                        .family(theme::bold())
                        .size(12.0)
                        .color(gold()),
                );
                if !title.is_empty() {
                    ui.label(egui::RichText::new(plain(title)).italics().color(muted()));
                }
            });
            entries.retain(|(start, _, _)| source.is_none_or(|s| s.start != *start));
            if entries.is_empty() {
                ui.label(egui::RichText::new("No other blocks on this sheet yet.").color(muted()));
            }
            for (start, label, depth) in entries {
                ui.horizontal(|ui| {
                    ui.add_space(depth as f32 * 12.0);
                    if ui.link(label).clicked() {
                        let jump = egui::Id::unique(("note-block-jump", self.note_path));
                        ui.data_mut(|d| d.insert_temp(jump, start));
                        ui.ctx().request_repaint();
                    }
                });
            }
        });
        ui.add_space(8.0);
    }

    fn callout(
        &mut self,
        ui: &mut egui::Ui,
        kind: &str,
        title: &str,
        body: &[Block],
        source: Option<&tableside_core::note_cards::Callout>,
    ) {
        if matches!(kind, "text" | "prose") {
            self.blocks(ui, body, false);
            return;
        }
        self.counter += 1;
        let id = (self.note_path.to_string(), self.counter);
        if !title.is_empty() {
            self.scroll_to_heading(ui, title);
        }
        if let Some(source) = source {
            let jump = egui::Id::unique(("note-block-jump", self.note_path));
            if ui.data(|d| d.get_temp::<usize>(jump)) == Some(source.start) {
                let rect = ui.available_rect_before_wrap();
                ui.scroll_to_rect(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), 24.0)),
                    Some(egui::Align::TOP),
                );
                ui.data_mut(|d| d.remove::<usize>(jump));
            }
        }
        if matches!(kind, "links" | "toc" | "contents") {
            self.links_card(ui, title, source);
            return;
        }
        if kind == "calendar" {
            fn collect<'x>(blocks: &'x [Block], out: &mut Vec<&'x str>) {
                for block in blocks {
                    match block {
                        Block::Line(line) => out.push(line),
                        Block::Editable { body, .. } => collect(body, out),
                        _ => {}
                    }
                }
            }
            let mut lines = Vec::new();
            collect(body, &mut lines);
            let text = lines.join("\n");
            let calendar = tableside_core::calendar::parse_block(&text);
            let label =
                tableside_core::calendar::format(&calendar.definition, calendar.now).full_label();
            theme::card(line()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("CALENDAR")
                        .family(theme::bold())
                        .size(12.0)
                        .color(gold()),
                );
                ui.label(
                    egui::RichText::new(if title.is_empty() {
                        "Campaign calendar".to_string()
                    } else {
                        plain(title)
                    })
                    .family(theme::bold())
                    .color(gold()),
                );
                ui.add_space(3.0);
                ui.label(egui::RichText::new(label).size(16.0).color(ink()));
                ui.label(
                    egui::RichText::new(
                        "Advance hours and days from the session-strip calendar chip. This block is the in-world clock.",
                    )
                    .size(13.0)
                    .color(muted()),
                );
            });
            ui.add_space(8.0);
            return;
        }
        let accent = match kind {
            "gmonly" | "danger" => blood(),
            "combat" | "warning" => Color32::from_rgb(0xD9, 0x9A, 0x55),
            "success" | "treasure" => moss(),
            "readaloud" => gold(),
            _ => line(),
        };
        ui.push_id(id.clone(), |ui| {
            theme::card(if is_sheet(kind) { line() } else { accent }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if is_sheet(kind) {
                    if !title.is_empty() {
                        theme::heading(ui, plain(title), 20.0);
                    }
                    let image_index = body.iter().position(|b| match b {
                        Block::Line(line) => standalone_image(line).is_some(),
                        _ => false,
                    });
                    if let Some(image_index) = image_index {
                        let image = match &body[image_index] {
                            Block::Line(line) => standalone_image(line).unwrap_or_default(),
                            _ => String::new(),
                        };
                        let rest: Vec<Block> = body
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != image_index)
                            .map(|(_, b)| b.clone())
                            .collect();
                        let width = ui.available_width();
                        self.portrait_click = true;
                        if width >= 560.0 {
                            let image_width = (width * 0.42).min(380.0);
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(image_width, 0.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(image_width);
                                        self.image(ui, &image, image_width, 380.0);
                                    },
                                );
                                ui.vertical(|ui| {
                                    self.blocks(ui, &rest, false);
                                });
                            });
                        } else {
                            self.image(ui, &image, width, 300.0);
                            self.blocks(ui, &rest, false);
                        }
                        self.portrait_click = false;
                    } else {
                        self.blocks(ui, body, false);
                    }
                } else if kind == "gmonly" {
                    let label = if title.is_empty() {
                        "GM only".to_string()
                    } else {
                        format!("GM only · {}", plain(title))
                    };
                    egui::CollapsingHeader::new(
                        egui::RichText::new(label)
                            .color(theme::callout_label_color("gmonly", blood())),
                    )
                    .id_salt(&id)
                    .default_open(true)
                    .show(ui, |ui| self.blocks(ui, body, false));
                } else if kind == "quote" {
                    self.blocks(ui, body, true);
                } else {
                    let special = source.filter(|c| {
                        self.campaign.is_some() && matches!(c.kind.as_str(), "party" | "treasure")
                    });
                    if let Some(card) = special {
                        self.special_card(ui, card, body);
                        return;
                    }
                    let label = block_label(kind);
                    let color = theme::callout_label_color(
                        kind,
                        if accent == line() { gold() } else { accent },
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(label.to_uppercase())
                                .family(theme::bold())
                                .size(12.0)
                                .color(color),
                        );
                        if !title.is_empty() {
                            self.rich(
                                ui,
                                title,
                                TextStyle {
                                    size: 18.0,
                                    color: gold(),
                                    display: true,
                                    ..Default::default()
                                },
                            );
                        }
                    });
                    ui.add_space(3.0);
                    if kind == "gallery" {
                        ui.horizontal_wrapped(|ui| {
                            for block in body {
                                if let Block::Line(line) = block {
                                    if let Some(image) = standalone_image(line) {
                                        self.image(ui, &image, 150.0, 150.0);
                                    } else if !line.trim().is_empty() {
                                        self.rich(ui, line, TextStyle::default());
                                    }
                                } else {
                                    self.blocks(ui, std::slice::from_ref(block), false);
                                }
                            }
                        });
                    } else if kind == "scene" {
                        self.scene_body(ui, body);
                    } else {
                        self.blocks(ui, body, kind == "readaloud");
                    }
                    if kind == "combat" && self.campaign.is_some() {
                        let body_text = source.map(|c| c.body(self.source)).unwrap_or_default();
                        let title = source.map(|c| c.title.as_str()).unwrap_or(title);
                        self.combat_note_actions(ui, title, &body_text);
                    }
                }
            });
        });
        ui.add_space(10.0);
    }

    fn scene_body(&mut self, ui: &mut egui::Ui, body: &[Block]) {
        let start = body
            .iter()
            .position(|block| !matches!(block, Block::Line(line) if line.trim().is_empty()))
            .unwrap_or(body.len());
        let art = body.get(start).and_then(|block| match block {
            Block::Line(line) => standalone_image(line),
            _ => None,
        });
        if let Some(image) = art {
            let rest: Vec<Block> = body
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != start)
                .map(|(_, block)| block.clone())
                .collect();
            let width = ui.available_width();
            if width >= 420.0 {
                let art_width = 160.0;
                let body_width = (width - art_width - ui.spacing().item_spacing.x).max(160.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(body_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(body_width);
                            self.blocks(ui, &rest, false);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        Vec2::new(art_width, 0.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(art_width);
                            self.image(ui, &image, art_width, 213.0);
                        },
                    );
                });
            } else {
                self.blocks(ui, &rest, false);
                self.image(ui, &image, width, 213.0);
            }
        } else {
            self.blocks(ui, body, false);
        }
    }

    fn combat_note_actions(&self, ui: &mut egui::Ui, title: &str, body_text: &str) {
        let Some(campaign) = self.campaign else {
            return;
        };
        let missing = tableside_core::combat_sheet::missing_combatant_sheets(campaign, body_text);
        if !missing.is_empty() {
            ui.add_space(3.0);
            ui.label(
                egui::RichText::new(format!(
                    "Missing sheets: {} — create them under Party / NPCs / Bestiary or fix the wikilink names.",
                    missing
                        .iter()
                        .map(|name| format!("[[{name}]]"))
                        .collect::<Vec<_>>()
                        .join(" · ")
                ))
                .small()
                .color(blood()),
            );
        }
        if let Some(encounter) =
            tableside_core::combat_sheet::encounter_from_block(title, body_text)
        {
            ui.add_space(3.0);
            if ui
                .small_button("Add to initiative")
                .on_hover_text("Load this encounter into combat. Anyone already listed is skipped.")
                .clicked()
            {
                combat_rolls::queue(ui.ctx(), combat_rolls::NoteAction::Encounter(encounter));
            }
        }
    }

    fn legacy_combat_section(
        &mut self,
        ui: &mut egui::Ui,
        heading: &str,
        section: &[Block],
        italic: bool,
    ) {
        let mut card: Vec<Block> = Vec::new();
        let mut rest_at = section.len();
        let mut saw_roster = false;
        for (index, block) in section.iter().enumerate() {
            if matches!(block, Block::At(_)) {
                if rest_at == section.len() {
                    card.push(block.clone());
                }
                continue;
            }
            if let Some(line) = block_plain_line(block) {
                if line.trim().is_empty() {
                    if rest_at == section.len() {
                        card.push(block.clone());
                    }
                    continue;
                }
                if tableside_core::combat_sheet::is_combatants_roster_line(line) {
                    card.push(block.clone());
                    saw_roster = true;
                    continue;
                }
            }
            rest_at = index;
            break;
        }
        let rest = &section[rest_at..];
        let mut body = String::new();
        for block in section {
            append_block_markdown(block, &mut body);
        }
        ui.add_space(8.0);
        self.scroll_to_heading(ui, heading);
        self.counter += 1;
        let id = (self.note_path.to_string(), self.counter);
        ui.push_id(id, |ui| {
            theme::card(Color32::from_rgb(0xD9, 0x9A, 0x55)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("COMBAT")
                            .family(theme::bold())
                            .size(12.0)
                            .color(Color32::from_rgb(0xD9, 0x9A, 0x55)),
                    );
                    if !heading.is_empty() {
                        self.rich(
                            ui,
                            heading,
                            TextStyle {
                                size: 18.0,
                                color: gold(),
                                display: true,
                                ..Default::default()
                            },
                        );
                    }
                });
                ui.add_space(3.0);
                if saw_roster || !card.is_empty() {
                    self.blocks(ui, &card, italic);
                }
                self.combat_note_actions(ui, heading, &body);
            });
        });
        ui.add_space(8.0);
        if !rest.is_empty() {
            self.blocks(ui, rest, italic);
        }
    }

    fn blocks(&mut self, ui: &mut egui::Ui, blocks: &[Block], italic: bool) {
        let style = TextStyle {
            italic,
            ..Default::default()
        };
        let mut i = 0;
        while i < blocks.len() {
            if let Some(heading) = starts_legacy_combat(&blocks[i]) {
                let mut end = i + 1;
                while end < blocks.len() && !next_section_heading(&blocks[end]) {
                    end += 1;
                }
                self.legacy_combat_section(ui, &heading, &blocks[i + 1..end], italic);
                i = end;
                continue;
            }
            let block = &blocks[i];
            i += 1;
            match block {
                Block::Callout {
                    kind,
                    title,
                    body,
                    source,
                } => self.callout(ui, kind, title, body, source.as_ref()),
                Block::Shop(index) => self.shop_card(ui, *index),
                Block::At(_) => {}
                Block::Editable { start, body } => {
                    self.editable_block(ui, *start, body, italic);
                }
                Block::Code { lang, text } => {
                    if lang == "statblock" {
                        self.statblock(ui, text);
                    } else {
                        egui::Frame::new()
                            .fill(raised())
                            .corner_radius(4)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(egui::RichText::new(text).monospace()).wrap(),
                                );
                            });
                    }
                }
                Block::Line(line) => {
                    let t = line.trim();
                    if t.is_empty() {
                        ui.add_space(3.0);
                        continue;
                    }
                    if let Some((label, target)) = tableside_core::note_markup::definition(line) {
                        if REFERENCES.with(|r| r.borrow().get(label).is_some()) {
                            if target.is_empty() && matches!(blocks.get(i), Some(Block::Line(_))) {
                                i += 1;
                            }
                            continue;
                        }
                    }
                    if let Some(image) = standalone_image(t) {
                        if tableside_core::note_markup::html_image(t).is_some() {
                            let found = self.campaign.is_some_and(|c| {
                                tableside_core::wiki::resolve_image(c, self.note_path, &image)
                                    .or_else(|| resolve_map_image(c, self.note_path, &image))
                                    .or_else(|| resolve_campaign_media(c, &image))
                                    .is_some()
                            });
                            if !found {
                                continue;
                            }
                        }
                        let width = ui.available_width();
                        self.image(ui, &image, width, 420.0);
                        ui.add_space(4.0);
                        continue;
                    }
                    if t.starts_with('|')
                        || (t.contains('|')
                            && matches!(blocks.get(i), Some(Block::Line(next)) if is_table_separator(next)))
                    {
                        let mut rows = vec![table_cells(t)];
                        while let Some(Block::Line(next)) = blocks.get(i) {
                            if !next.trim().contains('|') || next.trim().is_empty() {
                                break;
                            }
                            if !is_table_separator(next) {
                                rows.push(table_cells(next));
                            }
                            i += 1;
                        }
                        self.table(ui, &rows);
                        continue;
                    }
                    if let Some((level, title)) = heading_line(t) {
                        ui.add_space(if level <= 2 { 8.0 } else { 4.0 });
                        self.scroll_to_heading(ui, title);
                        if self.editable && level <= 3 {
                            let key = egui::Id::unique("note-header-heading-jump");
                            if let Some(mut jump) = ui.data(|d| d.get_temp::<HeadingJump>(key)) {
                                let cleaned: String = title
                                    .chars()
                                    .filter(|c| !matches!(c, '#' | '*' | '_' | '`'))
                                    .collect();
                                if jump.path == self.note_path
                                    && jump.id == tableside_core::wiki::heading_id(cleaned.trim())
                                {
                                    if jump.occurrence == 0 {
                                        let rect = ui.available_rect_before_wrap();
                                        ui.scroll_to_rect(
                                            Rect::from_min_size(
                                                rect.min,
                                                Vec2::new(rect.width(), 24.0),
                                            ),
                                            Some(egui::Align::TOP),
                                        );
                                        ui.data_mut(|d| d.remove::<HeadingJump>(key));
                                    } else {
                                        jump.occurrence -= 1;
                                        ui.data_mut(|d| d.insert_temp(key, jump));
                                    }
                                }
                            }
                        }
                        self.rich(
                            ui,
                            title,
                            TextStyle {
                                size: match level {
                                    1 => 28.0,
                                    2 => 22.0,
                                    3 => 18.0,
                                    _ => 16.0,
                                },
                                color: gold(),
                                display: true,
                                italic: false,
                            },
                        );
                        if level <= 2 {
                            theme::note_rule(ui);
                        }
                        continue;
                    }
                    if matches!(t, "---" | "***" | "___") {
                        theme::note_rule(ui);
                        continue;
                    }
                    let indent = line.len() - line.trim_start().len();
                    let bullet = t
                        .strip_prefix("- ")
                        .or_else(|| t.strip_prefix("* "))
                        .or_else(|| t.strip_prefix("+ "));
                    let numbered = t.find(". ").and_then(|pos| {
                        (pos > 0 && t[..pos].chars().all(|c| c.is_ascii_digit()))
                            .then(|| (&t[..pos + 1], &t[pos + 2..]))
                    });
                    if bullet.is_some() || numbered.is_some() {
                        let (marker, content) = if let Some(content) = bullet {
                            if let Some(rest) = content.strip_prefix("[ ] ") {
                                ("☐".to_string(), rest)
                            } else if let Some(rest) = content
                                .strip_prefix("[x] ")
                                .or_else(|| content.strip_prefix("[X] "))
                            {
                                ("☑".to_string(), rest)
                            } else {
                                ("•".to_string(), content)
                            }
                        } else {
                            let (n, content) = numbered.unwrap();
                            (n.to_string(), content)
                        };
                        ui.horizontal_top(|ui| {
                            ui.add_space(6.0 + (indent.min(8) as f32) * 6.0);
                            ui.label(egui::RichText::new(marker).size(15.0).color(gold()));
                            ui.vertical(|ui| self.rich(ui, content, style));
                        });
                        continue;
                    }
                    self.rich(ui, t, style);
                }
            }
        }
    }
}

fn unquote_value(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value[1..value.len() - 1].replace("\\\"", "\"")
    } else {
        value.to_string()
    }
}

fn field_name(key: &str) -> String {
    if key.trim() == "skillsaves" {
        return "Skills".into();
    }
    let key = key.trim().replace('_', " ");
    let mut chars = key.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

type LinkCache = (
    HashMap<(bool, String), Option<tableside_core::wiki::Resolved>>,
    HashMap<String, Option<String>>,
);

pub(super) struct DrawOutput {
    pub follow: Option<String>,
    pub change: Option<cards::Change>,
    pub load_lookup: bool,
}

pub(super) fn draw(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    note_path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
) -> Option<String> {
    draw_with(ui, markdown, campaign, note_path, textures, selected, None).follow
}

pub(super) fn draw_with(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    note_path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
    editable_lookup: Option<&[LookupRecord]>,
) -> DrawOutput {
    draw_internal(
        ui,
        markdown,
        campaign,
        note_path,
        textures,
        selected,
        editable_lookup,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_inline(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    note_path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
    editable_lookup: Option<&[LookupRecord]>,
    inline: &mut InlineEditor<'_>,
) -> DrawOutput {
    draw_internal(
        ui,
        markdown,
        campaign,
        note_path,
        textures,
        selected,
        editable_lookup,
        Some(inline),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_internal<'a, 'b, 'c>(
    ui: &mut egui::Ui,
    markdown: &'a str,
    campaign: Option<&'a Campaign>,
    note_path: &'a str,
    textures: &'a mut TextureCache,
    selected: &'a mut Option<String>,
    editable_lookup: Option<&'a [LookupRecord]>,
    inline: Option<&'b mut InlineEditor<'c>>,
) -> DrawOutput {
    let mut lines = source_lines(markdown);
    let mut shops = Vec::new();
    if let Some(c) = campaign {
        if c.system == SystemId::Dnd5e && tableside_core::shop::is_shop_note(note_path, markdown) {
            shops = tableside_core::shop::shops(markdown);
            for (index, shop) in shops.iter().enumerate() {
                if let Some(section) = &shop.stock {
                    for line in &mut lines {
                        if line.index == section.start_line {
                            line.shop = ShopMark::Start(index);
                        } else if line.index > section.start_line && line.index < section.end_line {
                            line.shop = ShopMark::Skip;
                        }
                    }
                }
            }
        }
    }
    let mut blocks = match inline.as_deref() {
        Some(inline) => inline_edit::prepare(&lines, inline),
        None => parse_source(&lines),
    };
    for (index, shop) in shops.iter().enumerate() {
        if shop.stock.is_none() {
            blocks.push(Block::Shop(index));
        }
    }
    let editable = editable_lookup.is_some();
    let cache_id = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        note_path.hash(&mut h);
        if let Some(c) = campaign {
            c.folder.hash(&mut h);
            c.files.hash(&mut h);
            fn hash_tree(
                nodes: &[CampaignTreeNode],
                h: &mut std::collections::hash_map::DefaultHasher,
            ) {
                for n in nodes {
                    n.relative_path.hash(h);
                    if let Some(children) = &n.children {
                        hash_tree(children, h);
                    }
                }
            }
            hash_tree(&c.tree, &mut h);
        }
        egui::Id::unique(("markdown-link-cache", h.finish()))
    };
    let (links, images) = ui
        .data(|d| d.get_temp::<LinkCache>(cache_id))
        .unwrap_or_default();
    let mut renderer = Renderer {
        campaign,
        note_path,
        textures,
        selected,
        follow: None,
        counter: 0,
        statblock_counter: 0,
        hide_bundled: theme::hide_bundled()
            && tableside_core::files::has_bundled_portrait(markdown),
        bundled_image: None,
        source: markdown,
        editable,
        lookup: editable_lookup.unwrap_or(&[]),
        change: None,
        load_lookup: false,
        shops,
        currencies: std::cell::OnceCell::new(),
        links,
        images,
        inline,
        portrait_click: false,
    };
    let references = tableside_core::note_markup::References::collect(
        lines.iter().map(|line| line.text.as_str()),
    );
    struct RestoreReferences(Option<tableside_core::note_markup::References>);
    impl Drop for RestoreReferences {
        fn drop(&mut self) {
            if let Some(previous) = self.0.take() {
                REFERENCES.with(|r| *r.borrow_mut() = previous);
            }
        }
    }
    let _restore = RestoreReferences(Some(
        REFERENCES.with(|r| std::mem::replace(&mut *r.borrow_mut(), references)),
    ));
    ui.push_id(("note", note_path, editable), |ui| {
        if tableside_core::combat_sheet::is_npc_sheet(markdown, note_path)
            && !tableside_core::combat_sheet::has_statblock(markdown)
        {
            let fallback =
                tableside_core::combat_sheet::fallback_statblock_markdown(note_path, markdown);
            renderer.statblock(ui, &fallback);
        }
        renderer.blocks(ui, &blocks, false);
        if let Some(campaign) = campaign {
            super::note_portrait::draw_picker(ui, campaign, note_path, markdown, renderer.textures);
        }
    });
    ui.data_mut(|d| {
        d.insert_temp(
            cache_id,
            (
                std::mem::take(&mut renderer.links),
                std::mem::take(&mut renderer.images),
            ) as LinkCache,
        )
    });
    cards::clear_pending_heading(ui.ctx(), note_path);
    if editable {
        ui.data_mut(|d| d.remove::<HeadingJump>(egui::Id::unique("note-header-heading-jump")));
    }
    DrawOutput {
        follow: renderer.follow,
        change: renderer.change,
        load_lookup: renderer.load_lookup,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_character_sheets_and_nested_callouts_as_blocks() {
        let text = "# *Torren Vale*\n[!pc]\n![[Torren Vale.webp]]\n### *Ranger*\n| | |\n|---|---|\n| **AC** | 14 |\n[!/pc]\n[!scene] Door\n[!gmonly]\nSecret\n[!/gmonly]\n[!/scene]\n> [!readaloud] Enter\n> A cold room.";
        let blocks = parse(&strip_comments(text));
        match &blocks[1] {
            Block::Callout { kind, body, .. } => {
                assert_eq!(kind, "pc");
                assert_eq!(body.len(), 5);
            }
            other => panic!("expected character sheet, got {other:?}"),
        }
        match &blocks[2] {
            Block::Callout { kind, body, .. } => {
                assert_eq!(kind, "scene");
                assert!(matches!(&body[0], Block::Callout { kind, .. } if kind == "gmonly"));
            }
            other => panic!("expected scene, got {other:?}"),
        }
        assert!(matches!(&blocks[3], Block::Callout { kind, .. } if kind == "readaloud"));
    }

    #[test]
    fn formats_unfenced_statblocks_and_keeps_following_prose() {
        let text = "# Wolf\n\nlayout: Basic 5e Layout\nname: Wolf\nac: 12\nhp: 11\nstats: [14, 15, 12, 3, 12, 6]\nactions:\n  - name: Bite\n    desc: \"+4 to hit\"\n\n*Swap for the ridge lookouts.*\n";
        let blocks = parse(&strip_comments(text));
        match blocks
            .iter()
            .find(|b| matches!(b, Block::Code { lang, .. } if lang == "statblock"))
        {
            Some(Block::Code { text, .. }) => {
                assert!(text.starts_with("layout: Basic 5e Layout"));
                assert!(text.contains("name: Bite"));
                assert!(!text.contains("ridge lookouts"));
            }
            other => panic!("expected unfenced statblock, got {other:?}"),
        }
        assert!(blocks
            .iter()
            .any(|b| matches!(b, Block::Line(line) if line.contains("ridge lookouts"))));
    }

    #[test]
    fn formats_inline_text_and_preserves_links() {
        let spans = inline("**AC** *quiet* [[Brother Pell|the priest]] and `code` snake_case");
        assert!(spans.iter().any(|s| s.text == "AC" && s.bold));
        assert!(spans.iter().any(|s| s.text == "quiet" && s.italic));
        assert!(spans.iter().any(|s| s.text == "the priest"
            && s.link == Some(Link::Note("Brother Pell|the priest".into()))));
        assert!(spans.iter().any(|s| s.text == "code" && s.code));
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, "AC quiet the priest and code snake_case");
        assert_eq!(
            table_cells("| **Place** | [[The Mill|mill]] |"),
            vec!["**Place**", "[[The Mill|mill]]"]
        );
    }

    #[test]
    fn keeps_code_and_unclosed_content_readable() {
        let text = "---\ntitle: Hidden\n---\n<!-- hidden -->\n```text\n[!pc]\n**literal**\n```\n[!note] Missing end\nStill visible";
        let blocks = parse(&strip_comments(text));
        assert_eq!(
            blocks[0],
            Block::Code {
                lang: "text".into(),
                text: "[!pc]\n**literal**".into()
            }
        );
        assert!(matches!(
            &blocks[1],
            Block::Callout { kind, title, body, source: None }
                if kind == "note" && title == "Missing end"
                    && body == &vec![Block::Line("Still visible".into())]
        ));
        assert!(!format!("{blocks:?}").contains("Hidden"));
    }

    #[test]
    fn renders_legacy_callout_closings_and_unclosed_outer_blocks() {
        let text = "[!scene] Inn\n[!readaloud]\nWelcome\n[!end]\n[!gmonly]\nSecret\n[!endsecret]\n[!end]\nAfter";
        let blocks = parse(&strip_comments(text));
        match &blocks[0] {
            Block::Callout {
                kind, body, source, ..
            } => {
                assert_eq!(kind, "scene");
                assert_eq!(body.len(), 2);
                assert!(source.is_some());
            }
            other => panic!("expected scene, got {other:?}"),
        }
        assert_eq!(blocks[1], Block::Line("After".into()));

        let unclosed = parse(&strip_comments("[!scene]\n[!note]\nInner\n[!end]"));
        assert!(matches!(
            &unclosed[0],
            Block::Callout { kind, source: None, .. } if kind == "scene"
        ));
    }

    #[test]
    fn renders_calendar_html_images_and_reference_links() {
        let mut test = UiTest::new(
            "Sessions/Test.md",
            "[!calendar]\ntype: gregorian\nyear: 2024\nmonth: March\nday: 5\nhour: 9\n[!/calendar]\n\nSee [the rules][Rules] and [rules][].\n\n[rules]: https://example.com/rules \"Rules\"",
            false,
        );
        test.frame(Vec::new());
        assert!(test.labels.iter().any(|(l, _)| l == "Campaign calendar"));
        assert!(test
            .labels
            .iter()
            .any(|(l, _)| l.contains("March 2024") || l.contains("March")));
        assert!(test.labels.iter().any(|(l, _)| l == "the rules"));
        assert!(!test.labels.iter().any(|(l, _)| l.contains("[rules]:")));

        let image = test
            .campaign
            .files
            .iter()
            .find(|f| f.to_lowercase().ends_with(".png") || f.to_lowercase().ends_with(".webp"))
            .cloned()
            .expect("sample image");
        let refs = tableside_core::note_markup::References::collect([
            "[pic]: <Art/Picture.png>",
            "```",
            "[hidden]: nowhere",
            "```",
        ]);
        assert_eq!(refs.get("PIC"), Some("Art/Picture.png"));
        assert_eq!(refs.get("hidden"), None);
        REFERENCES.with(|r| *r.borrow_mut() = refs);
        assert_eq!(
            standalone_image("![Picture][pic]"),
            Some("Art/Picture.png".into())
        );
        assert_eq!(
            inline("[pic]")[0].link,
            Some(Link::Markdown("Art/Picture.png".into()))
        );
        REFERENCES.with(|r| *r.borrow_mut() = Default::default());
        let html = format!("<img src=\"{image}\" alt=\"Art\">");
        assert_eq!(standalone_image(&html), Some(image.clone()));
        assert_eq!(
            inline(&format!("Look {html}"))[1].link,
            Some(Link::HtmlImage(image))
        );
    }

    #[test]
    fn lists_headings_for_navigation() {
        let list = headings("# Cave\n## **Mouth**\n#### Deep\n```\n## Code\n```\n### Trap");
        let texts: Vec<_> = list.iter().map(|h| (h.level, h.text.as_str())).collect();
        assert_eq!(texts, vec![(1, "Cave"), (2, "Mouth"), (3, "Trap")]);
    }

    #[test]
    fn draws_every_sample_note() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let campaign = load_campaign(&root).expect("sample campaign");
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut textures = TextureCache::new();
        let mut selected = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for file in campaign.files.iter().filter(|f| f.ends_with(".md")) {
                let text = read_note(&campaign.folder, file).unwrap_or_default();
                draw(
                    ui,
                    &text,
                    Some(&campaign),
                    file,
                    &mut textures,
                    &mut selected,
                );
            }
        });
        output.textures_delta.clear();
    }

    struct UiTest {
        ctx: egui::Context,
        campaign: Campaign,
        path: String,
        text: String,
        editable: bool,
        textures: TextureCache,
        selected: Option<String>,
        labels: Vec<(String, Pos2)>,
        follow: Option<String>,
        changes: usize,
    }

    impl UiTest {
        fn new(path: &str, text: &str, editable: bool) -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let mut test = Self {
                ctx,
                campaign: load_campaign(&root).unwrap(),
                path: path.into(),
                text: text.into(),
                editable,
                textures: TextureCache::new(),
                selected: None,
                labels: Vec::new(),
                follow: None,
                changes: 0,
            };
            test.frame(Vec::new());
            test.frame(Vec::new());
            test
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 2400.0))),
                events,
                ..Default::default()
            };
            let lookup: Vec<LookupRecord> = Vec::new();
            let mut output = self.ctx.run_ui(input, |ui| {
                let out = draw_with(
                    ui,
                    &self.text,
                    Some(&self.campaign),
                    &self.path,
                    &mut self.textures,
                    &mut self.selected,
                    self.editable.then_some(lookup.as_slice()),
                );
                if let Some(change) = out.change {
                    self.text = change.markdown;
                    self.changes += 1;
                }
                if out.follow.is_some() {
                    self.follow = out.follow;
                }
            });
            output.textures_delta.clear();
            self.labels.clear();
            fn collect(shape: &egui::Shape, labels: &mut Vec<(String, Pos2)>) {
                match shape {
                    egui::Shape::Text(t) => {
                        let center = t.pos + t.galley.rect.center().to_vec2();
                        labels.push((t.galley.text().to_string(), center));
                    }
                    egui::Shape::Vec(v) => {
                        for s in v {
                            collect(s, labels);
                        }
                    }
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut self.labels);
            }
        }

        fn has(&self, label: &str) -> bool {
            self.labels.iter().any(|(l, _)| l == label)
        }

        fn click(&mut self, label: &str, nth: usize) {
            let pos = self
                .labels
                .iter()
                .filter(|(l, _)| l == label)
                .nth(nth)
                .unwrap_or_else(|| panic!("missing {label:?} #{nth}; labels: {:?}", self.labels))
                .1;
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
            self.frame(vec![egui::Event::PointerGone]);
        }
    }

    #[test]
    fn follows_wiki_links_to_notes_and_headings() {
        let mut t = UiTest::new(
            "Sessions/Test.md",
            "[[Bren Oak|the fighter]] and [[#Ending]]\n\n## Ending",
            true,
        );
        t.click("the fighter", 0);
        assert_eq!(t.follow.as_deref(), Some("Party/PC — Bren Oak.md"));
    }

    #[test]
    fn edits_the_selected_party_card_through_the_ui() {
        let source = "[!party] First\r\n- [[Marta Fenn]]\r\n[!party] Second\r\n- [[Bren Oak]]\r\n[!/party]\r\n[!/party]\r\n";
        let mut t = UiTest::new("Sessions/Test.md", source, true);
        assert!(t.has("Human (Medium)"), "{:?}", t.labels);
        t.click("Edit", 1);
        t.click("Add NPC…", 0);
        let npc = tableside_core::note_cards::npc_notes(&tableside_core::wiki::notes(&t.campaign))
            .into_iter()
            .next()
            .unwrap();
        t.click(
            &format!("{}    NPC", tableside_core::wiki::display_name(&npc.stem)),
            0,
        );
        assert_eq!(t.changes, 1);
        assert!(t
            .text
            .starts_with("[!party] First\r\n- [[Marta Fenn]]\r\n[!party] Second\r\n"));
        let second = t.text.split("[!party] Second").nth(1).unwrap();
        assert!(second.contains(&npc.stem), "{}", t.text);

        t.click("Edit", 0);
        t.click("Remove", 0);
        assert!(!t.text.starts_with("[!party] First\r\n- [[Marta Fenn]]"));
    }

    #[test]
    fn adds_treasure_items_and_changes_shop_stock_through_the_ui() {
        let source = "[!treasure] One\n**Coin:** 1 gp\n[!/treasure]\n[!treasure] Two\n**Coin:** 2 gp\n[!/treasure]\n";
        let mut t = UiTest::new("Sessions/Test.md", source, true);
        t.click("Edit", 1);
        t.click("Add item…", 0);
        t.campaign.tree.push(CampaignTreeNode {
            name: "Test Rope.md".into(),
            relative_path: "Gear/Equipment/Test Rope.md".into(),
            kind: "file".into(),
            ext: Some(".md".into()),
            children: None,
        });
        t.frame(Vec::new());
        let hits = tableside_core::note_cards::search_treasure(
            "",
            &tableside_core::wiki::notes(&t.campaign),
            &[],
        );
        let first = &hits[0];
        let label = format!(
            "{}    {} · Gear",
            first.name,
            if first.magic { "Magic" } else { "Mundane" }
        );
        t.click(&label, 0);
        let (one, two) = t.text.split_once("[!treasure] Two").unwrap();
        assert!(!one.contains(&format!("[[{}]]", first.name)));
        assert!(two.contains(&format!("[[{}]]", first.name)), "{}", t.text);

        let mut shop = UiTest::new(
            "Places/The Grey Mare.md",
            "[!shop]\n| **Type** | Tavern |\n| **Standing** | Neutral |\n[!/shop]\n\n## Stock\n\n| Item | Price | Notes |\n|---|---|---|\n| Rope | 1 gp | |\n| Torch | 1 cp | |\n",
            true,
        );
        shop.click("Remove", 0);
        assert!(!shop.text.contains("| Rope |"));
        assert!(shop.text.contains("| Torch |"));
        shop.click("Liked", 0);
        assert!(shop.text.contains("| **Standing** | Liked |"));
        shop.click("Reroll stock", 0);
        assert!(shop.text.contains("## Services"));
        assert_eq!(shop.changes, 3);
    }

    #[test]
    fn previews_render_cards_without_mutating_controls() {
        let source = "[!party]\n- [[Marta Fenn]]\n[!/party]\n[!treasure]\n**Coin:** 1 gp\n[!/treasure]\n## Stock\n| Item | Price | Notes |\n|---|---|---|\n| Rope | 1 gp | |\n";
        let mut t = UiTest::new("Places/Shop.md", source, false);
        assert!(t.has("Marta Fenn"));
        assert!(t.has("Rope"));
        for control in ["Edit", "Remove", "Reroll stock", "Add item…"] {
            assert!(!t.has(control), "unexpected control {control}");
        }
        t.click("Liked", 0);
        assert_eq!(t.changes, 0);
        assert_eq!(t.text, source);
    }

    #[test]
    fn rolls_from_note_and_lookup_statblocks() {
        use combat_rolls::{take_actions, NoteAction};
        use tableside_core::dice::DiceMode;

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let text = read_note(&root, "Bestiary/Cultist.md").unwrap();
        let mut t = UiTest::new("Bestiary/Cultist.md", &text, false);
        for name in ["STR", "DEX", "CON", "INT", "WIS", "CHA"] {
            assert!(
                t.labels
                    .iter()
                    .any(|(l, _)| l.starts_with(&format!("{name} save "))),
                "missing {name}: {:?}",
                t.labels
            );
        }
        t.click("12 (+1)", 0);
        t.click("WIS save +2", 0);
        t.click("Initiative +1", 0);
        t.click("Deception +2", 0);
        t.click("To hit 1d20+3", 0);
        t.click("Crit", 0);
        let actions = take_actions(&t.ctx);
        let rolls: Vec<_> = actions
            .into_iter()
            .map(|a| match a {
                NoteAction::Roll(r) => r,
                other => panic!("unexpected action {other:?}"),
            })
            .collect();
        assert_eq!(
            rolls
                .iter()
                .map(|r| (r.expr.as_str(), r.source.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("1d20+1", "Cultist · DEX check"),
                ("1d20+2", "Cultist · WIS save"),
                ("1d20+1", "Cultist · Initiative"),
                ("1d20+2", "Cultist · Deception"),
                ("1d20+3", "Cultist · Ritual Sickle · To hit"),
                (
                    "1d4+1",
                    "Cultist · Ritual Sickle · Critical Damage (Slashing)"
                ),
            ]
        );
        assert_eq!(rolls[5].mode, DiceMode::Crit);
        combat_rolls::store_result(&t.ctx, rolls[0].block, "DEX check: 17 [16] +1".into());
        t.frame(Vec::new());
        assert!(t.has("DEX check: 17 [16] +1"));

        let mut record = LookupRecord::default();
        record.name = "Test Dragon".into();
        record.kind = "monster".into();
        record.data = serde_json::json!({
            "name": "Test Dragon",
            "scores": {"strength": 20},
            "actions": [{"name": "Bite", "desc": "+8 to hit. Hit: 10 (2d6+3) piercing."}]
        });
        let mut lookup = UiTest::new("", &record.markdown(), false);
        lookup.click("20 (+5)", 0);
        lookup.click("Damage (Piercing) 2d6+3", 0);
        let actions = take_actions(&lookup.ctx);
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            NoteAction::Roll(r) if r.expr == "1d20+5" && r.source == "Test Dragon · STR check"
        ));
    }

    #[test]
    fn loads_alias_and_quoted_combat_blocks_from_notes() {
        use combat_rolls::{take_actions, NoteAction};

        let mut t = UiTest::new(
            "Sessions/Test.md",
            "[!encounter] Ambush\n**Combatants:** [[Wolf]] ×2 · party\n[!/encounter]\n\n> [!fight] Gate\n> **Combatants:** [[Cultist]]\n",
            true,
        );
        t.click("Add to initiative", 0);
        t.click("Add to initiative", 1);
        let actions = take_actions(&t.ctx);
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            NoteAction::Encounter(e) if e.title == "Ambush" && e.include_party && e.members == vec![("Wolf".to_string(), 2)]
        ));
        assert!(matches!(
            &actions[1],
            NoteAction::Encounter(e) if e.title == "Gate" && !e.include_party && e.members == vec![("Cultist".to_string(), 1)]
        ));
    }

    #[test]
    fn shows_fallback_rolls_and_add_to_combat_on_sheets() {
        use combat_rolls::{take_actions, NoteAction};

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let ash = read_note(&root, "NPCs/Ash.md").unwrap();
        let mut sheet = UiTest::new("NPCs/Ash.md", &ash, false);
        assert!(sheet.has("Ash") || sheet.labels.iter().any(|(l, _)| l.contains("Ash")));
        assert!(sheet.has("Add to combat"), "{:?}", sheet.labels);
        assert!(
            sheet
                .labels
                .iter()
                .any(|(l, _)| l.starts_with("Initiative")),
            "{:?}",
            sheet.labels
        );
        sheet.click("Add to combat", 0);
        let actions = take_actions(&sheet.ctx);
        assert!(matches!(
            &actions[..],
            [NoteAction::AddSheet(path)] if path == "NPCs/Ash.md"
        ));

        let cultist = read_note(&root, "Bestiary/Cultist.md").unwrap();
        let monster = UiTest::new("Bestiary/Cultist.md", &cultist, false);
        assert!(monster.has("Add to combat"));
    }

    #[test]
    fn lists_missing_sheets_on_combat_cards() {
        let t = UiTest::new(
            "Sessions/Test.md",
            "[!combat] Ambush\n**Combatants:** [[Cultist]] · [[No Such Beast]] · party\n[!/combat]\n",
            false,
        );
        assert!(
            t.labels
                .iter()
                .any(|(l, _)| l.contains("Missing sheets:") && l.contains("[[No Such Beast]]")),
            "{:?}",
            t.labels
        );
        assert!(t.has("Add to initiative"));
    }

    #[test]
    fn legacy_combat_headings_show_initiative_and_missing_sheets() {
        use combat_rolls::{take_actions, NoteAction};

        let mut t = UiTest::new(
            "Sessions/Test.md",
            "## Night combat\n**Combatants:** [[Cultist]] · [[No Such Beast]]\n\nKeep moving.\n\n## ⚔️ Ambush\n**Combatants:** [[Wolf]]\n",
            false,
        );
        assert!(t.has("Add to initiative"), "{:?}", t.labels);
        assert!(
            t.labels
                .iter()
                .any(|(l, _)| l.contains("Missing sheets:") && l.contains("[[No Such Beast]]")),
            "{:?}",
            t.labels
        );
        assert!(
            t.labels.iter().any(|(l, _)| l.contains("Keep moving.")),
            "{:?}",
            t.labels
        );
        t.click("Add to initiative", 0);
        t.click("Add to initiative", 1);
        let actions = take_actions(&t.ctx);
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            NoteAction::Encounter(e) if e.title == "Night combat" && e.members == vec![("Cultist".to_string(), 1), ("No Such Beast".to_string(), 1)]
        ));
        assert!(matches!(
            &actions[1],
            NoteAction::Encounter(e) if e.title == "⚔️ Ambush" && e.members == vec![("Wolf".to_string(), 1)]
        ));
    }

    #[test]
    fn empty_combat_heading_and_block_still_add_the_party() {
        use combat_rolls::{take_actions, NoteAction};

        let mut t = UiTest::new(
            "Sessions/Test.md",
            "## Night combat\nKeep moving.\n\n[!combat] Ambush\nThe door is barred.\n[!/combat]\n",
            false,
        );
        assert!(t.has("Add to initiative"), "{:?}", t.labels);
        t.click("Add to initiative", 0);
        t.click("Add to initiative", 1);
        let actions = take_actions(&t.ctx);
        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            NoteAction::Encounter(e) if e.title == "Night combat" && e.include_party && e.members.is_empty()
        ));
        assert!(matches!(
            &actions[1],
            NoteAction::Encounter(e) if e.title == "Ambush" && e.include_party && e.members.is_empty()
        ));
    }

    #[test]
    fn places_scene_art_beside_the_opening_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let text = read_note(&root, "Sessions/Session 1 — Game Night Sheet.md").unwrap();
        let t = UiTest::new("Sessions/Session 1 — Game Night Sheet.md", &text, false);
        let woke = t
            .labels
            .iter()
            .find(|(l, _)| l.contains("They woke here"))
            .map(|(_, p)| *p);
        assert!(
            woke.is_some(),
            "{:?}",
            t.labels.iter().map(|(l, _)| l).collect::<Vec<_>>()
        );
    }
}
