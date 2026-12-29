use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::fog::DEFAULT_FOG_SIZE;

pub const TOKEN_SCALE_MIN: f32 = 0.008;
pub const TOKEN_SCALE_MAX: f32 = 0.5;
pub const TOKEN_SCALE_DEFAULT: f32 = 0.05;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MapKind {
    #[default]
    Battle,
    Region,
    World,
}

impl MapKind {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "region" | "regional" => Self::Region,
            "world" | "overworld" | "continent" => Self::World,
            _ => Self::Battle,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Battle => "battle",
            Self::Region => "region",
            Self::World => "world",
        }
    }

    pub fn is_battle(self) -> bool {
        matches!(self, Self::Battle)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CreatureSpace {
    Tiny,
    Small,
    #[default]
    Medium,
    Large,
    Huge,
    Gargantuan,
}

impl CreatureSpace {
    pub fn parse(value: &str) -> Self {
        let text = value.to_ascii_lowercase();
        if text.contains("gargantuan") || text == "4" {
            Self::Gargantuan
        } else if text.contains("huge") || text == "3" {
            Self::Huge
        } else if text.contains("large") || text == "2" {
            Self::Large
        } else if text.contains("tiny") || text == "0.5" || text == "½" {
            Self::Tiny
        } else if text.contains("small") {
            Self::Small
        } else {
            Self::Medium
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Huge => "huge",
            Self::Gargantuan => "gargantuan",
        }
    }

    pub fn squares(self) -> f32 {
        match self {
            Self::Tiny => 0.5,
            Self::Small | Self::Medium => 1.0,
            Self::Large => 2.0,
            Self::Huge => 3.0,
            Self::Gargantuan => 4.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapPin {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub label: String,
    pub heading: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Pc,
    Npc,
    Monster,
}

impl TokenKind {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "pc" | "player" | "party" => Self::Pc,
            "monster" | "bestiary" => Self::Monster,
            _ => Self::Npc,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Npc => "npc",
            Self::Monster => "monster",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapToken {
    pub id: String,
    pub kind: TokenKind,
    pub source: String,
    pub x: f32,
    pub y: f32,
    pub space: CreatureSpace,
    pub label: String,
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combatant_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapNoteData {
    pub image: String,
    pub kind: MapKind,
    pub pins: Vec<MapPin>,
    pub tokens: Vec<MapToken>,
    pub token_scale: f32,
    pub grid_x: f32,
    pub grid_y: f32,
    pub pins_locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_pins: Option<bool>,
    pub fog: String,
    pub fog_size: u32,
}

impl Default for MapNoteData {
    fn default() -> Self {
        Self {
            image: String::new(),
            kind: MapKind::Battle,
            pins: Vec::new(),
            tokens: Vec::new(),
            token_scale: TOKEN_SCALE_DEFAULT,
            grid_x: 0.0,
            grid_y: 0.0,
            pins_locked: true,
            show_pins: None,
            fog: String::new(),
            fog_size: DEFAULT_FOG_SIZE,
        }
    }
}

pub fn clamp01(value: f32) -> f32 {
    if !value.is_finite() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

pub fn clamp_token_scale(value: f32) -> f32 {
    if !value.is_finite() {
        TOKEN_SCALE_DEFAULT
    } else {
        value.clamp(TOKEN_SCALE_MIN, TOKEN_SCALE_MAX)
    }
}

pub fn token_diameter(token_scale: f32, space: CreatureSpace) -> f32 {
    (clamp_token_scale(token_scale) * space.squares()).clamp(0.01, 0.4)
}

pub fn image_aspect(width: u32, height: u32) -> f32 {
    if width == 0 || height == 0 {
        1.0
    } else {
        height as f32 / width as f32
    }
}

fn grid_step_y(cell: f32, aspect: f32) -> f32 {
    let safe = clamp_token_scale(cell);
    if aspect <= 0.0 {
        safe
    } else {
        safe / aspect
    }
}

fn grid_origin(value: f32, step: f32) -> f32 {
    if step <= 0.0 {
        return 0.0;
    }
    let offset = ((value % step) + step) % step;
    if offset < 1e-9 || (offset - step).abs() < 1e-9 {
        0.0
    } else {
        offset
    }
}

fn snap_to(value: f32, step: f32, offset: f32) -> f32 {
    ((value - offset) / step).round() * step + offset
}

pub fn snap_token_point(
    x: f32,
    y: f32,
    cell: f32,
    space: CreatureSpace,
    aspect: f32,
    origin_x: f32,
    origin_y: f32,
) -> (f32, f32) {
    let step_x = clamp_token_scale(cell);
    let step_y = grid_step_y(cell, aspect);
    if step_x <= 0.0 || step_y <= 0.0 {
        return (clamp01(x), clamp01(y));
    }
    let squares = if space.squares() >= 1.0 {
        space.squares()
    } else {
        1.0
    };
    let even = squares % 2.0 == 0.0;
    let base_x = grid_origin(origin_x, step_x);
    let base_y = grid_origin(origin_y, step_y);
    let offset_x = if even { base_x } else { base_x + step_x / 2.0 };
    let offset_y = if even { base_y } else { base_y + step_y / 2.0 };
    (
        clamp01(snap_to(x, step_x, offset_x)),
        clamp01(snap_to(y, step_y, offset_y)),
    )
}

fn map_fence_re() -> Regex {
    Regex::new(r"(?is)```map\r?\n(.*?)```").expect("map fence")
}

pub fn is_map_note(markdown: &str) -> bool {
    map_fence_re().is_match(markdown)
}

pub fn extract_map_note(markdown: &str) -> Option<MapNoteData> {
    let caps = map_fence_re().captures(markdown)?;
    Some(parse_map_yaml(caps.get(1)?.as_str()))
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_string()
}

pub fn parse_map_yaml(raw: &str) -> MapNoteData {
    let binding = raw.replace('\r', "");
    let lines: Vec<&str> = binding.split('\n').collect();
    let mut data = MapNoteData::default();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() || line.trim().starts_with('#') {
            i += 1;
            continue;
        }
        let Some((key, value)) = split_kv(line) else {
            i += 1;
            continue;
        };
        match key.as_str() {
            "image" => {
                data.image = unquote(&value).replace("[[", "").replace("]]", "");
                i += 1;
            }
            "kind" | "mapkind" | "type" => {
                data.kind = MapKind::parse(&unquote(&value));
                i += 1;
            }
            "showpins" | "playerpins" => {
                data.show_pins = Some(!matches!(
                    unquote(&value).to_ascii_lowercase().as_str(),
                    "false" | "no" | "0"
                ));
                i += 1;
            }
            "pins" => {
                if unquote(&value) == "[]" {
                    data.pins.clear();
                    i += 1;
                } else {
                    let (pins, next) = parse_pins(&lines, i + 1);
                    data.pins = pins;
                    i = next;
                }
            }
            "tokens" => {
                if unquote(&value) == "[]" {
                    data.tokens.clear();
                    i += 1;
                } else {
                    let (tokens, next) = parse_tokens(&lines, i + 1);
                    data.tokens = tokens;
                    i = next;
                }
            }
            "fog" => {
                data.fog = unquote(&value);
                i += 1;
            }
            "fogsize" => {
                data.fog_size = unquote(&value)
                    .parse::<f32>()
                    .ok()
                    .map(|n| n.round() as u32)
                    .filter(|n| *n >= 8)
                    .map(|n| n.min(256))
                    .unwrap_or(DEFAULT_FOG_SIZE);
                i += 1;
            }
            "tokenscale" => {
                data.token_scale =
                    clamp_token_scale(unquote(&value).parse().unwrap_or(TOKEN_SCALE_DEFAULT));
                i += 1;
            }
            "gridx" => {
                data.grid_x = clamp01(unquote(&value).parse().unwrap_or(0.0));
                i += 1;
            }
            "gridy" => {
                data.grid_y = clamp01(unquote(&value).parse().unwrap_or(0.0));
                i += 1;
            }
            "pinslocked" => {
                data.pins_locked = !matches!(
                    unquote(&value).to_ascii_lowercase().as_str(),
                    "false" | "no" | "0"
                );
                i += 1;
            }
            _ => i += 1,
        }
    }
    data
}

fn split_kv(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim_end();
    let (key, value) = trimmed.split_once(':')?;
    if key.chars().all(|c| c.is_ascii_alphabetic() || c == '_')
        && !key.is_empty()
        && !line.starts_with(' ')
    {
        Some((key.to_ascii_lowercase(), value.to_string()))
    } else if !line.starts_with(' ') && !line.starts_with('\t') {
        Some((key.trim().to_ascii_lowercase(), value.to_string()))
    } else {
        None
    }
}

fn parse_pins(lines: &[&str], start: usize) -> (Vec<MapPin>, usize) {
    let mut pins = Vec::new();
    let mut i = start;
    let mut current: Option<PartialPin> = None;
    while i < lines.len() {
        let line = lines[i];
        if !line.trim().is_empty() && !line.starts_with(' ') && !line.starts_with('\t') {
            break;
        }
        if let Some(rest) = list_item(line) {
            flush_pin(&mut pins, current.take());
            let mut pin = PartialPin::default();
            if let Some(id) = rest
                .strip_prefix("id:")
                .or_else(|| rest.strip_prefix("id: "))
            {
                pin.id = Some(unquote(id));
            } else if !rest.contains(':') && !rest.is_empty() {
                pin.id = Some(unquote(&rest));
            }
            current = Some(pin);
            i += 1;
            continue;
        }
        if let Some((key, value)) = indented_kv(line) {
            if let Some(pin) = current.as_mut() {
                match key.as_str() {
                    "id" => pin.id = Some(unquote(&value)),
                    "x" => pin.x = unquote(&value).parse().ok(),
                    "y" => pin.y = unquote(&value).parse().ok(),
                    "label" => pin.label = Some(unquote(&value)),
                    "heading" => pin.heading = Some(unquote(&value)),
                    "note" | "link" | "place" => {
                        pin.note = Some(unquote(&value).replace("[[", "").replace("]]", ""));
                    }
                    _ => {}
                }
            }
            i += 1;
            continue;
        }
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        break;
    }
    flush_pin(&mut pins, current.take());
    (pins, i)
}

fn parse_tokens(lines: &[&str], start: usize) -> (Vec<MapToken>, usize) {
    let mut tokens = Vec::new();
    let mut i = start;
    let mut current: Option<PartialToken> = None;
    while i < lines.len() {
        let line = lines[i];
        if !line.trim().is_empty() && !line.starts_with(' ') && !line.starts_with('\t') {
            break;
        }
        if let Some(rest) = list_item(line) {
            flush_token(&mut tokens, current.take());
            let mut token = PartialToken::default();
            if let Some(id) = rest
                .strip_prefix("id:")
                .or_else(|| rest.strip_prefix("id: "))
            {
                token.id = Some(unquote(id));
            } else if !rest.contains(':') && !rest.is_empty() {
                token.id = Some(unquote(&rest));
            }
            current = Some(token);
            i += 1;
            continue;
        }
        if let Some((key, value)) = indented_kv(line) {
            if let Some(token) = current.as_mut() {
                match key.as_str() {
                    "id" => token.id = Some(unquote(&value)),
                    "kind" => token.kind = Some(TokenKind::parse(&unquote(&value))),
                    "source" => token.source = Some(unquote(&value)),
                    "x" => token.x = unquote(&value).parse().ok(),
                    "y" => token.y = unquote(&value).parse().ok(),
                    "space" | "scale" => token.space = Some(CreatureSpace::parse(&unquote(&value))),
                    "size" if unquote(&value).chars().any(|c| c.is_ascii_alphabetic()) => {
                        token.space = Some(CreatureSpace::parse(&unquote(&value)));
                    }
                    "label" => token.label = Some(unquote(&value)),
                    "image" => token.image = Some(unquote(&value)),
                    "combatantid" => token.combatant_id = Some(unquote(&value)),
                    _ => {}
                }
            }
            i += 1;
            continue;
        }
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        break;
    }
    flush_token(&mut tokens, current.take());
    (tokens, i)
}

#[derive(Default)]
struct PartialPin {
    id: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    label: Option<String>,
    heading: Option<String>,
    note: Option<String>,
}

#[derive(Default)]
struct PartialToken {
    id: Option<String>,
    kind: Option<TokenKind>,
    source: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    space: Option<CreatureSpace>,
    label: Option<String>,
    image: Option<String>,
    combatant_id: Option<String>,
}

fn flush_pin(pins: &mut Vec<MapPin>, current: Option<PartialPin>) {
    let Some(current) = current else { return };
    let label = current
        .label
        .clone()
        .or(current.id.clone())
        .unwrap_or_else(|| format!("{}", pins.len() + 1));
    let id = current
        .id
        .unwrap_or_else(|| slug(&label))
        .trim()
        .to_string();
    pins.push(MapPin {
        id: if id.is_empty() { slug(&label) } else { id },
        x: clamp01(current.x.unwrap_or(0.5)),
        y: clamp01(current.y.unwrap_or(0.5)),
        label,
        heading: current.heading.unwrap_or_default(),
        note: current.note.filter(|n| !n.is_empty()),
    });
}

fn flush_token(tokens: &mut Vec<MapToken>, current: Option<PartialToken>) {
    let Some(current) = current else { return };
    let label = current
        .label
        .clone()
        .or(current.id.clone())
        .unwrap_or_else(|| "Token".into());
    let id = current
        .id
        .unwrap_or_else(|| slug(&label))
        .trim()
        .to_string();
    tokens.push(MapToken {
        id: if id.is_empty() { slug(&label) } else { id },
        kind: current.kind.unwrap_or(TokenKind::Npc),
        source: current.source.unwrap_or_default(),
        x: clamp01(current.x.unwrap_or(0.5)),
        y: clamp01(current.y.unwrap_or(0.5)),
        space: current.space.unwrap_or(CreatureSpace::Medium),
        label,
        image: current.image.unwrap_or_default(),
        combatant_id: current.combatant_id,
    });
}

fn list_item(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    trimmed
        .strip_prefix("- ")
        .map(|rest| rest.trim().to_string())
}

fn indented_kv(line: &str) -> Option<(String, String)> {
    if !(line.starts_with(' ') || line.starts_with('\t')) {
        return None;
    }
    let (key, value) = line.trim().split_once(':')?;
    Some((key.trim().to_ascii_lowercase(), value.to_string()))
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    for ch in value.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

pub fn serialize_map_yaml(data: &MapNoteData) -> String {
    let kind = data.kind;
    let mut lines = vec![format!("image: {}", data.image)];
    if !kind.is_battle() {
        lines.push(format!("kind: {}", kind.as_str()));
    }
    if data.pins.is_empty() {
        lines.push("pins: []".into());
    } else {
        lines.push("pins:".into());
        for pin in &data.pins {
            lines.push(format!("  - id: {}", pin.id));
            lines.push(format!("    x: {}", clamp01(pin.x)));
            lines.push(format!("    y: {}", clamp01(pin.y)));
            lines.push(format!("    label: {}", pin.label));
            if !pin.heading.is_empty() {
                lines.push(format!("    heading: {}", pin.heading));
            }
            if let Some(note) = &pin.note {
                lines.push(format!("    note: {note}"));
            }
        }
    }
    if kind.is_battle() {
        if data.tokens.is_empty() {
            lines.push("tokens: []".into());
        } else {
            lines.push("tokens:".into());
            for token in &data.tokens {
                lines.push(format!("  - id: {}", token.id));
                lines.push(format!("    kind: {}", token.kind.as_str()));
                if !token.source.is_empty() {
                    lines.push(format!("    source: {}", token.source));
                }
                lines.push(format!("    x: {}", clamp01(token.x)));
                lines.push(format!("    y: {}", clamp01(token.y)));
                if token.space != CreatureSpace::Medium {
                    lines.push(format!("    space: {}", token.space.as_str()));
                }
                lines.push(format!("    label: {}", token.label));
                if !token.image.is_empty() {
                    lines.push(format!("    image: {}", token.image));
                }
                if let Some(id) = &token.combatant_id {
                    lines.push(format!("    combatantId: {id}"));
                }
            }
        }
        lines.push(format!(
            "tokenScale: {}",
            clamp_token_scale(data.token_scale)
        ));
        if data.grid_x != 0.0 || data.grid_y != 0.0 {
            lines.push(format!("gridX: {}", clamp01(data.grid_x)));
            lines.push(format!("gridY: {}", clamp01(data.grid_y)));
        }
    }
    lines.push(format!(
        "pinsLocked: {}",
        if data.pins_locked { "true" } else { "false" }
    ));
    if let Some(show) = data.show_pins {
        let default_show = !kind.is_battle();
        if show != default_show {
            lines.push(format!("showPins: {}", if show { "true" } else { "false" }));
        }
    }
    if kind.is_battle() && !data.fog.is_empty() {
        lines.push(format!("fogSize: {}", data.fog_size.max(8)));
        lines.push(format!("fog: {}", data.fog));
    }
    format!("{}\n", lines.join("\n"))
}

pub fn replace_map_fence(markdown: &str, data: &MapNoteData) -> String {
    let block = format!("```map\n{}```", serialize_map_yaml(data));
    let re = map_fence_re();
    if re.is_match(markdown) {
        re.replace(markdown, regex::NoExpand(block.as_str()))
            .into_owned()
    } else {
        format!("{block}\n\n{markdown}")
    }
}

pub fn unique_map_id<'a>(ids: impl Iterator<Item = &'a str>, seed: &str) -> String {
    let ids: Vec<&str> = ids.collect();
    let mut base = slug(seed);
    if base.is_empty() {
        base = "item".into();
    }
    if !ids.contains(&base.as_str()) {
        return base;
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if !ids.contains(&candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

pub fn next_pin_label(pins: &[MapPin]) -> String {
    let tagged = pins.iter().rev().find_map(|pin| {
        let label = pin.label.trim().to_uppercase();
        let split = label.find(|c: char| c.is_ascii_digit())?;
        let (prefix, number) = label.split_at(split);
        if !prefix.is_empty()
            && prefix.chars().all(|c| c.is_ascii_uppercase())
            && number.chars().all(|c| c.is_ascii_digit())
        {
            Some((prefix.to_string(), number.parse::<u32>().unwrap_or(0)))
        } else {
            None
        }
    });
    let (prefix, mut n) = tagged
        .map(|(p, n)| (p, n.saturating_add(1)))
        .unwrap_or_else(|| ("A".to_string(), 1));
    loop {
        let label = format!("{prefix}{n}");
        if !pins
            .iter()
            .any(|p| p.label.trim().eq_ignore_ascii_case(&label))
        {
            return label;
        }
        n = n.saturating_add(1);
    }
}

pub fn span_width_fraction(a: (f32, f32), b: (f32, f32), aspect: f32) -> f32 {
    let dx = b.0 - a.0;
    let dy = (b.1 - a.1) * if aspect > 0.0 { aspect } else { 1.0 };
    let ax = dx.abs();
    let ay = dy.abs();
    if ax < 1e-9 && ay < 1e-9 {
        return 0.0;
    }
    let angle = ay.atan2(ax);
    let snap = 12f32.to_radians();
    if angle < snap {
        ax
    } else if angle > std::f32::consts::FRAC_PI_2 - snap {
        ay
    } else {
        dx.hypot(dy)
    }
}

pub fn cell_from_span(a: (f32, f32), b: (f32, f32), feet: i32, aspect: f32) -> f32 {
    let dist = span_width_fraction(a, b, aspect);
    if dist < 1e-6 {
        return TOKEN_SCALE_DEFAULT;
    }
    clamp_token_scale(dist / (feet.clamp(5, 200) as f32 / 5.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasureKind {
    Line,
    Cone,
    Round,
    Square,
}

impl MeasureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Cone => "Cone",
            Self::Round => "Round",
            Self::Square => "Square",
        }
    }
}

/// Outline of a measurement template in normalized image coordinates.
pub fn measure_polygon(
    kind: MeasureKind,
    origin: (f32, f32),
    aim: Option<(f32, f32)>,
    feet: i32,
    cell: f32,
    aspect: f32,
) -> Vec<(f32, f32)> {
    let cell = clamp_token_scale(cell);
    let sy = grid_step_y(cell, aspect);
    let length = feet.clamp(5, 120) as f32 / 5.0;
    let aim = aim.unwrap_or(origin);
    let dx = (aim.0 - origin.0) / cell;
    let dy = (aim.1 - origin.1) / sy;
    let angle = if dx.hypot(dy) < 1e-6 {
        0.0
    } else {
        dy.atan2(dx)
    };
    let local: Vec<(f32, f32)> = match kind {
        MeasureKind::Round => (0..48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                (a.cos() * length, a.sin() * length)
            })
            .collect(),
        MeasureKind::Square => {
            let h = length / 2.0;
            vec![(-h, -h), (h, -h), (h, h), (-h, h)]
        }
        MeasureKind::Line => {
            let (c, s) = (angle.cos(), angle.sin());
            vec![
                (-s * 0.5, c * 0.5),
                (c * length - s * 0.5, s * length + c * 0.5),
                (c * length + s * 0.5, s * length - c * 0.5),
                (s * 0.5, -c * 0.5),
            ]
        }
        MeasureKind::Cone => {
            let mut points = vec![(0.0, 0.0)];
            for i in 0..=20 {
                let a = angle - std::f32::consts::FRAC_PI_4
                    + i as f32 / 20.0 * std::f32::consts::FRAC_PI_2;
                points.push((a.cos() * length, a.sin() * length));
            }
            points
        }
    };
    local
        .into_iter()
        .map(|(x, y)| (origin.0 + x * cell, origin.1 + y * sy))
        .collect()
}

fn map_sections(markdown: &str) -> Vec<(usize, String, String)> {
    let without = map_fence_re().replace(markdown, "").to_string();
    let mut sections: Vec<(usize, String, String)> = vec![(0, String::new(), String::new())];
    let mut fenced = false;
    for line in without.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let heading = if fenced {
            None
        } else if let Some(h) = line.strip_prefix("## ") {
            Some((2, h.trim()))
        } else {
            line.strip_prefix("# ").map(|h| (1, h.trim()))
        };
        if let Some((level, h)) = heading {
            sections.push((level, h.to_string(), String::new()));
        }
        let current = sections.last_mut().unwrap();
        current.2.push_str(line);
        current.2.push('\n');
    }
    sections
}

pub fn map_headings(markdown: &str) -> Vec<String> {
    map_sections(markdown)
        .into_iter()
        .filter(|(level, h, _)| *level == 2 && !h.is_empty())
        .map(|(_, h, _)| h.trim_matches('*').trim().to_string())
        .collect()
}

pub fn map_overview(markdown: &str) -> String {
    map_sections(markdown)
        .into_iter()
        .filter(|(level, _, _)| *level <= 1)
        .map(|(_, _, text)| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn map_room(markdown: &str, heading: &str) -> Option<String> {
    let want = slug(heading);
    if want.is_empty() {
        return None;
    }
    let sections = map_sections(markdown);
    sections
        .iter()
        .find(|(_, h, _)| slug(h) == want)
        .or_else(|| {
            sections.iter().find(|(_, h, _)| {
                let id = slug(h);
                !id.is_empty() && (id.contains(&want) || want.contains(&id))
            })
        })
        .map(|(_, _, text)| text.trim().to_string())
}

pub fn creature_space_from_markdown(markdown: &str) -> CreatureSpace {
    let block = crate::combat_sheet::statblock_from_markdown(markdown, "");
    CreatureSpace::parse(block.get("size").and_then(|v| v.as_str()).unwrap_or(""))
}

/// Two initials for a token that has no portrait, matching Electron.
pub fn token_initials(label: &str) -> String {
    let parts: Vec<&str> = label
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() >= 2 {
        let initials: String = parts[..2]
            .iter()
            .filter_map(|part| part.chars().next())
            .flat_map(char::to_uppercase)
            .collect();
        if initials.is_empty() {
            "?".into()
        } else {
            initials
        }
    } else {
        let compact: String = parts
            .first()
            .copied()
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect();
        if compact.is_empty() {
            "?".into()
        } else {
            compact
        }
    }
}

/// Resolve a token's explicit image or the portrait belonging to its sheet.
pub fn token_portrait(
    campaign: &crate::campaign::Campaign,
    map_path: &str,
    token: &MapToken,
) -> Option<String> {
    use crate::campaign::resolve_map_image;
    if !token.image.is_empty() {
        if let Some(found) = resolve_map_image(
            campaign,
            if token.source.is_empty() {
                map_path
            } else {
                &token.source
            },
            &token.image,
        ) {
            return Some(found);
        }
    }
    let mut names = Vec::new();
    if !token.source.is_empty() {
        let stem = crate_file_stem(&token.source);
        names.push(stem.clone());
        let lower = stem.to_lowercase();
        if lower.starts_with("pc") {
            let rest = stem[2..].trim_start();
            if let Some(rest) = rest.strip_prefix(['—', '–', '-']) {
                names.push(rest.trim().to_string());
            }
        }
    }
    if !token.label.is_empty() {
        names.push(token.label.clone());
    }
    for name in names {
        let name = name.to_lowercase();
        let mut candidates: Vec<&String> = campaign
            .files
            .iter()
            .filter(|file| {
                let ext = std::path::Path::new(file)
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                crate::layout::is_image_ext(&ext) && crate_file_stem(file).to_lowercase() == name
            })
            .collect();
        let parent = token.source.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
        candidates.sort_by_key(|file| {
            if !parent.is_empty() && file.starts_with(&format!("{parent}/")) {
                0
            } else {
                1
            }
        });
        if let Some(found) = candidates.first() {
            return Some((*found).clone());
        }
    }
    None
}

fn crate_file_stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# Pale Well Caves

```map
image: Pale Well Caves.webp
pins:
  - id: a
    x: 0.48
    y: 0.9
    label: A
    heading: A — Mouth
tokens: []
tokenScale: 0.05
pinsLocked: false
```
"#;

    #[test]
    fn parses_greystead_map() {
        let data = extract_map_note(SAMPLE).unwrap();
        assert_eq!(data.image, "Pale Well Caves.webp");
        assert_eq!(data.pins.len(), 1);
        assert_eq!(data.pins[0].label, "A");
        assert!(!data.pins_locked);
        let round = parse_map_yaml(&serialize_map_yaml(&data));
        assert_eq!(round.pins[0].heading, "A — Mouth");
    }

    #[test]
    fn restores_map_scale_measurements_rooms_and_portraits() {
        let cell = cell_from_span((0.1, 0.1), (0.3, 0.1), 10, 0.5);
        assert!((cell - 0.1).abs() < 1e-5);
        let round = measure_polygon(MeasureKind::Round, (0.5, 0.5), None, 10, 0.1, 0.5);
        assert!((round[0].0 - 0.7).abs() < 1e-5);
        let square = measure_polygon(MeasureKind::Square, (0.5, 0.5), None, 10, 0.1, 0.5);
        assert!((square[0].1 - 0.3).abs() < 1e-5);

        let markdown = format!(
            "{SAMPLE}\nOverview.\n\n## A — Mouth\n\nA trip-line.\n\n## B — Camp\n\nCrates.\n"
        );
        assert_eq!(map_headings(&markdown), ["A — Mouth", "B — Camp"]);
        assert!(map_room(&markdown, "A — Mouth")
            .unwrap()
            .contains("trip-line"));
        assert!(!map_room(&markdown, "A — Mouth").unwrap().contains("Crates"));
        assert!(!map_overview(&markdown).contains("trip-line"));

        let campaign = crate::campaign::load_campaign(
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../examples/greystead"),
        )
        .unwrap();
        let token = MapToken {
            id: "bren".into(),
            kind: TokenKind::Pc,
            source: "Party/PC — Bren Oak.md".into(),
            x: 0.5,
            y: 0.5,
            space: CreatureSpace::Medium,
            label: "Bren Oak".into(),
            image: String::new(),
            combatant_id: None,
        };
        assert_eq!(
            token_portrait(&campaign, "Maps/Pale Well Caves.md", &token).as_deref(),
            Some("Party/Art/Bren Oak.webp")
        );
        assert_eq!(
            unique_map_id(["bren", "bren-2"].into_iter(), "Bren"),
            "bren-3"
        );

        let mut data = extract_map_note(SAMPLE).unwrap();
        data.tokens.push(MapToken {
            label: "$5".into(),
            ..token
        });
        let saved = replace_map_fence(SAMPLE, &data);
        assert_eq!(extract_map_note(&saved).unwrap().tokens[0].label, "$5");
    }

    #[test]
    fn token_initials_use_two_letters() {
        assert_eq!(token_initials("Bren Oak"), "BO");
        assert_eq!(token_initials("Lira"), "LI");
        assert_eq!(token_initials("$5"), "5");
        assert_eq!(token_initials("  "), "?");
    }
}
