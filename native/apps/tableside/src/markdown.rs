use super::*;
use crate::theme::{blood, line, moss, muted, raised};

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Line(String),
    Callout {
        kind: String,
        title: String,
        body: Vec<Block>,
    },
    Code {
        lang: String,
        text: String,
    },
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
    let rest = line.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind = &rest[..end];
    if !valid_kind(kind) {
        return None;
    }
    let title = rest[end + 1..].trim_start_matches(['+', '-']).trim();
    Some((canonical(kind), title.to_string()))
}

fn close_marker(line: &str) -> Option<String> {
    let line = line.trim();
    let inner = line.strip_prefix("[!")?.strip_suffix(']')?;
    let kind = inner.strip_prefix('/')?;
    valid_kind(kind).then(|| canonical(kind))
}

fn unquote(line: &str) -> String {
    let line = line.trim_start();
    let rest = line.strip_prefix('>').unwrap_or(line);
    rest.strip_prefix(' ').unwrap_or(rest).to_string()
}

fn strip_comments(markdown: &str) -> Vec<String> {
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
    for line in &lines[start..] {
        if !comment && line.trim_start().starts_with("```") {
            fence = !fence;
            result.push((*line).to_string());
            continue;
        }
        if fence {
            result.push((*line).to_string());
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
        result.push(out);
    }
    result
}

fn parse(lines: &[String]) -> Vec<Block> {
    let mut index = 0;
    parse_until(lines, &mut index, None)
}

fn parse_until(lines: &[String], index: &mut usize, closing: Option<&str>) -> Vec<Block> {
    let mut blocks = Vec::new();
    while *index < lines.len() {
        let line = &lines[*index];
        let trimmed = line.trim();
        *index += 1;

        if trimmed.starts_with("```") {
            let lang = trimmed.trim_start_matches('`').trim().to_lowercase();
            let mut body = Vec::new();
            while *index < lines.len() {
                let next = &lines[*index];
                *index += 1;
                if next.trim().starts_with("```") {
                    break;
                }
                body.push(next.as_str());
            }
            blocks.push(Block::Code {
                lang,
                text: body.join("\n"),
            });
            continue;
        }

        if let Some(kind) = close_marker(trimmed) {
            if closing == Some(kind.as_str()) {
                return blocks;
            }
            continue;
        }

        if let Some((kind, title)) = open_marker(trimmed) {
            let has_close = lines[*index..]
                .iter()
                .any(|l| close_marker(l).as_deref() == Some(kind.as_str()));
            if has_close {
                let body = parse_until(lines, index, Some(&kind));
                blocks.push(Block::Callout { kind, title, body });
            } else {
                // Keep the remaining note readable if a closing marker is missing.
                if !title.is_empty() {
                    blocks.push(Block::Line(format!("**{title}**")));
                }
            }
            continue;
        }

        if trimmed.starts_with('>') {
            let first = unquote(trimmed);
            if let Some((kind, title)) = open_marker(&first) {
                let mut body = Vec::new();
                while *index < lines.len() && lines[*index].trim_start().starts_with('>') {
                    body.push(unquote(&lines[*index]));
                    *index += 1;
                }
                blocks.push(Block::Callout {
                    kind,
                    title,
                    body: parse(&body),
                });
                continue;
            }
            let mut body = vec![first];
            while *index < lines.len() && lines[*index].trim_start().starts_with('>') {
                let next = unquote(&lines[*index]);
                if open_marker(&next).is_some() {
                    break;
                }
                body.push(next);
                *index += 1;
            }
            blocks.push(Block::Callout {
                kind: "quote".into(),
                title: String::new(),
                body: parse(&body),
            });
            continue;
        }

        blocks.push(Block::Line(line.clone()));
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
    Url(String),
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
                let label = raw
                    .split('|')
                    .nth(1)
                    .unwrap_or_else(|| raw.split('|').next().unwrap_or(raw));
                out.push(Span {
                    text: label.trim().to_string(),
                    bold: format.bold,
                    italic: format.italic,
                    link: Some(Link::Note(raw.to_string())),
                    ..Default::default()
                });
                i = text.len() - after.len() + end + 2;
                continue;
            }
        }

        if rest.starts_with('[') || rest.starts_with("![") {
            let offset = usize::from(rest.starts_with('!'));
            if let Some(mid) = rest[offset + 1..].find("](") {
                let mid = mid + offset + 1;
                if let Some(end) = rest[mid + 2..].find(')') {
                    let label = &rest[offset + 1..mid];
                    let target = &rest[mid + 2..mid + 2 + end];
                    let link = if target.starts_with("https://") || target.starts_with("http://") {
                        Link::Url(target.to_string())
                    } else {
                        Link::Note(target.to_string())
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

fn heading_line(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let count = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&count) && line[count..].starts_with(' ') {
        Some((count, line[count..].trim()))
    } else {
        None
    }
}

fn standalone_image(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some(inner) = line.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")) {
        if !inner.contains("]]") {
            return Some(inner.split('|').next().unwrap_or(inner).trim().to_string());
        }
    }
    if let Some(inner) = line.strip_prefix("![").and_then(|s| s.strip_suffix(')')) {
        if let Some((_, target)) = inner.split_once("](") {
            return Some(target.trim().to_string());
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

struct Renderer<'a> {
    campaign: Option<&'a Campaign>,
    note_path: &'a str,
    textures: &'a mut TextureCache,
    selected: &'a mut Option<String>,
    follow: Option<String>,
    counter: usize,
    hide_bundled: bool,
    bundled_image: Option<String>,
}

impl Renderer<'_> {
    fn rich(&mut self, ui: &mut egui::Ui, text: &str, style: TextStyle) {
        let spans = inline(text);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 3.0);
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
                    Some(Link::Note(target)) => {
                        let resolved = self
                            .campaign
                            .and_then(|campaign| resolve_note_link(campaign, &target));
                        if let Some(path) = resolved {
                            if ui.link(rich.color(gold())).on_hover_text(&path).clicked() {
                                self.follow = Some(path);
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
        let resolved = resolve_map_image(campaign, self.note_path, name)
            .or_else(|| resolve_campaign_media(campaign, name));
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
                if response
                    .on_hover_text("Click to select this image for the players")
                    .clicked()
                {
                    *self.selected = Some(rel);
                }
                return;
            }
            ui.label(egui::RichText::new(rel).color(muted()));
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
        theme::card(line()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let lines: Vec<&str> = text.lines().collect();
            let mut section = String::new();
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
                                            ui.label(label);
                                        });
                                    }
                                });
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
                    ui.add_space(2.0);
                    self.rich(
                        ui,
                        &format!("**{}**", unquote_value(name)),
                        TextStyle::default(),
                    );
                } else if let Some(desc) = item.strip_prefix("desc:") {
                    self.rich(ui, &unquote_value(desc), TextStyle::default());
                } else if let Some((key, value)) = item.split_once(':') {
                    let value = unquote_value(value);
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
        });
        ui.add_space(8.0);
    }

    fn callout(&mut self, ui: &mut egui::Ui, kind: &str, title: &str, body: &[Block]) {
        if matches!(kind, "text" | "prose") {
            self.blocks(ui, body, false);
            return;
        }
        self.counter += 1;
        let id = (self.note_path.to_string(), self.counter);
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
                    } else {
                        self.blocks(ui, body, false);
                    }
                } else if kind == "gmonly" {
                    let label = if title.is_empty() {
                        "GM only".to_string()
                    } else {
                        format!("GM only · {}", plain(title))
                    };
                    egui::CollapsingHeader::new(egui::RichText::new(label).color(blood()))
                        .id_salt(&id)
                        .default_open(true)
                        .show(ui, |ui| self.blocks(ui, body, false));
                } else if kind == "quote" {
                    self.blocks(ui, body, true);
                } else {
                    let label = block_label(kind);
                    let color = if accent == line() { gold() } else { accent };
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
                    } else {
                        self.blocks(ui, body, kind == "readaloud");
                    }
                }
            });
        });
        ui.add_space(8.0);
    }

    fn blocks(&mut self, ui: &mut egui::Ui, blocks: &[Block], italic: bool) {
        let style = TextStyle {
            italic,
            ..Default::default()
        };
        let mut i = 0;
        while i < blocks.len() {
            let block = &blocks[i];
            i += 1;
            match block {
                Block::Callout { kind, title, body } => self.callout(ui, kind, title, body),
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
                    if let Some(image) = standalone_image(t) {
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
                            ui.separator();
                        }
                        continue;
                    }
                    if matches!(t, "---" | "***" | "___") {
                        ui.separator();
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

pub(super) fn draw(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    note_path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
) -> Option<String> {
    let blocks = parse(&strip_comments(markdown));
    let mut renderer = Renderer {
        campaign,
        note_path,
        textures,
        selected,
        follow: None,
        counter: 0,
        hide_bundled: theme::hide_bundled()
            && tableside_core::files::has_bundled_portrait(markdown),
        bundled_image: None,
    };
    ui.push_id(("note", note_path), |ui| {
        renderer.blocks(ui, &blocks, false);
    });
    renderer.follow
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
        assert!(blocks.contains(&Block::Line("Still visible".into())));
        assert!(!format!("{blocks:?}").contains("Hidden"));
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
}
