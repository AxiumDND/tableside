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
                data.token_scale = clamp_token_scale(unquote(&value).parse().unwrap_or(TOKEN_SCALE_DEFAULT));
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
    if key.chars().all(|c| c.is_ascii_alphabetic() || c == '_') && !key.is_empty() && !line.starts_with(' ')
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
            if let Some(id) = rest.strip_prefix("id:").or_else(|| rest.strip_prefix("id: ")) {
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
            if let Some(id) = rest.strip_prefix("id:").or_else(|| rest.strip_prefix("id: ")) {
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
    trimmed.strip_prefix("- ").map(|rest| rest.trim().to_string())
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
        lines.push(format!("tokenScale: {}", clamp_token_scale(data.token_scale)));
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
        re.replace(markdown, block.as_str()).into_owned()
    } else {
        format!("{block}\n\n{markdown}")
    }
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
}
