//! Character sheets, conditions, and encounters used by the combat tracker.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use crate::campaign::{read_note, Campaign, Character};
use crate::combat::{Combatant, CombatantKind};
use crate::layout::SystemId;
use crate::map::MapToken;

fn re<'a>(cell: &'a OnceLock<Regex>, pattern: &str) -> &'a Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

macro_rules! regex {
    ($p:expr) => {{
        static CELL: OnceLock<Regex> = OnceLock::new();
        re(&CELL, $p)
    }};
}

pub fn ability_mod(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

fn unquote(value: &str) -> String {
    let v = value.trim();
    if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
        if let Ok(s) = serde_json::from_str::<String>(v) {
            return s;
        }
    }
    v.trim_matches(|c| c == '"' || c == '\'').to_string()
}

fn leading_number(value: &str) -> Option<i32> {
    regex!(r"-?\d+")
        .find(value)
        .and_then(|m| m.as_str().parse().ok())
}

const ABILITIES: [(&str, &str); 6] = [
    ("strength", "STR"),
    ("dexterity", "DEX"),
    ("constitution", "CON"),
    ("intelligence", "INT"),
    ("wisdom", "WIS"),
    ("charisma", "CHA"),
];

fn format_mods(items: &[(String, i32)]) -> String {
    items
        .iter()
        .map(|(k, v)| format!("{k} {v:+}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Convert a campaign sheet into the statblock stored in combat.json by Electron.
pub fn statblock_from_markdown(markdown: &str, fallback_name: &str) -> Value {
    let mut out = Map::new();
    out.insert("name".into(), json!(fallback_name));
    let fenced = regex!(r"(?is)```statblock\r?\n(.*?)```").captures(markdown);
    let raw = fenced.as_ref().map(|c| c[1].to_string()).or_else(|| {
        let start = regex!(r"(?im)^layout:\s*Basic (?:5e|PF2e|V5) Layout\s*$").find(markdown)?;
        let rest = &markdown[start.start()..];
        let end = regex!(r"\n#[a-z]")
            .find(rest)
            .map(|m| m.start())
            .unwrap_or(rest.len());
        Some(rest[..end].to_string())
    });

    if let Some(raw) = raw {
        let mut section = String::new();
        let mut saves: Vec<(String, i32)> = Vec::new();
        let mut skills: Vec<(String, i32)> = Vec::new();
        let mut scores = [10i32; 6];
        for line in raw.lines() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            if !line.starts_with(char::is_whitespace) {
                let Some((key, value)) = line.split_once(':') else {
                    continue;
                };
                let key = key.trim().to_lowercase();
                let value = unquote(value);
                section = match key.as_str() {
                    "skillsaves" | "skills" => "skills".into(),
                    "bonus_actions" | "bonusactions" => "bonusActions".into(),
                    "legendary_actions" | "legendaryactions" => "legendary".into(),
                    _ => key.clone(),
                };
                match key.as_str() {
                    "stats" => {
                        for (i, n) in value
                            .trim_matches(|c| c == '[' || c == ']')
                            .split(',')
                            .take(6)
                            .enumerate()
                        {
                            scores[i] = n.trim().parse().unwrap_or(10);
                        }
                    }
                    "ac" => {
                        out.insert("ac".into(), json!(leading_number(&value).unwrap_or(10)));
                    }
                    "hp" => {
                        out.insert("hp".into(), json!(leading_number(&value).unwrap_or(10)));
                    }
                    "initiative" | "perception" => {
                        if let Some(n) = leading_number(&value) {
                            out.insert("initiativeBonus".into(), json!(n));
                        }
                    }
                    "willpower" => {
                        let nums: Vec<i32> = regex!(r"\d+")
                            .find_iter(&value)
                            .filter_map(|m| m.as_str().parse().ok())
                            .collect();
                        if let Some(n) = nums.first() {
                            out.insert("willpower".into(), json!(n));
                            out.insert("maxWillpower".into(), json!(nums.get(1).unwrap_or(n)));
                        }
                    }
                    "hunger" => {
                        out.insert("hunger".into(), json!(leading_number(&value).unwrap_or(0)));
                    }
                    "name" | "size" | "type" | "alignment" | "speed" | "senses" | "languages"
                    | "cr" | "immunities" | "resistances" | "vulnerabilities" => {
                        out.insert(key, json!(value));
                    }
                    "hit_dice" => {
                        out.insert("hitDice".into(), json!(value));
                    }
                    "damage_immunities" => {
                        out.insert("immunities".into(), json!(value));
                    }
                    "damage_resistances" => {
                        out.insert("resistances".into(), json!(value));
                    }
                    "damage_vulnerabilities" => {
                        out.insert("vulnerabilities".into(), json!(value));
                    }
                    "condition_immunities" => {
                        out.insert("conditionImmunities".into(), json!(value));
                    }
                    _ => {}
                }
                continue;
            }
            let item = line.trim();
            if section == "saves" || section == "skills" {
                if let Some((k, v)) = item.strip_prefix("- ").unwrap_or(item).split_once(':') {
                    if let Some(n) = leading_number(v) {
                        let entry = (k.trim().to_lowercase(), n);
                        if section == "saves" {
                            saves.push(entry);
                        } else {
                            skills.push(entry);
                        }
                    }
                }
            } else if matches!(
                section.as_str(),
                "traits" | "actions" | "bonusActions" | "reactions" | "legendary"
            ) {
                if let Some(name) = item
                    .strip_prefix("- ")
                    .and_then(|s| s.strip_prefix("name:"))
                {
                    let list = out.entry(section.clone()).or_insert_with(|| json!([]));
                    if let Some(list) = list.as_array_mut() {
                        list.push(json!({"name": unquote(name), "desc": ""}));
                    }
                } else if let Some(desc) = item.strip_prefix("desc:") {
                    if let Some(last) = out
                        .get_mut(&section)
                        .and_then(|v| v.as_array_mut())
                        .and_then(|v| v.last_mut())
                    {
                        last["desc"] = json!(unquote(desc));
                    }
                }
            }
        }
        let mut score_map = Map::new();
        for (i, (name, _)) in ABILITIES.iter().enumerate() {
            score_map.insert((*name).into(), json!(scores[i]));
        }
        out.insert("scores".into(), Value::Object(score_map));
        out.entry("initiativeBonus")
            .or_insert_with(|| json!(ability_mod(scores[1])));
        if !saves.is_empty() {
            out.insert("saves".into(), json!(format_mods(&saves)));
        }
        if !skills.is_empty() {
            out.insert("skills".into(), json!(format_mods(&skills)));
        }
    } else {
        for c in regex!(r"\|\s*\*\*([^*]+)\*\*\s*\|\s*([^|]+)\|").captures_iter(markdown) {
            let label = c[1].trim().to_lowercase();
            let value = c[2].trim();
            match label.as_str() {
                "ac" => {
                    out.insert("ac".into(), json!(leading_number(value).unwrap_or(10)));
                }
                "hp" | "health" => {
                    out.insert("hp".into(), json!(leading_number(value).unwrap_or(10)));
                }
                "initiative" | "perception" => {
                    if let Some(n) = leading_number(value) {
                        out.insert("initiativeBonus".into(), json!(n));
                    }
                }
                "willpower" => {
                    let nums: Vec<i32> = regex!(r"\d+")
                        .find_iter(value)
                        .filter_map(|m| m.as_str().parse().ok())
                        .collect();
                    if let Some(n) = nums.first() {
                        out.insert("willpower".into(), json!(n));
                        out.insert("maxWillpower".into(), json!(nums.get(1).unwrap_or(n)));
                    }
                }
                "hunger" => {
                    out.insert("hunger".into(), json!(leading_number(value).unwrap_or(0)));
                }
                "size" => {
                    out.insert("size".into(), json!(value));
                }
                _ => {}
            }
        }
    }
    out.entry("ac").or_insert_with(|| json!(10));
    out.entry("hp").or_insert_with(|| json!(10));
    Value::Object(out)
}

pub fn characters(campaign: &Campaign) -> impl Iterator<Item = &Character> {
    campaign
        .party
        .iter()
        .chain(campaign.npcs.iter())
        .chain(campaign.bestiary.iter())
}

pub fn find_character<'a>(campaign: &'a Campaign, query: &str) -> Option<&'a Character> {
    let q = query.trim().trim_start_matches("[[").trim_end_matches("]]");
    let q = q.split('|').next().unwrap_or("").trim();
    if q.is_empty() {
        return None;
    }
    characters(campaign)
        .find(|c| c.relative_path.eq_ignore_ascii_case(q))
        .or_else(|| {
            characters(campaign).find(|c| {
                c.name.eq_ignore_ascii_case(q)
                    || crate_stem(&c.relative_path).eq_ignore_ascii_case(q)
            })
        })
}

fn crate_stem(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.rsplit_once('.').map(|(a, _)| a).unwrap_or(name);
    regex!(r"(?i)^pc\s*[—–-]\s*")
        .replace(stem, "")
        .trim()
        .to_string()
}

pub fn unique_id(existing: &[Combatant], seed: &str) -> String {
    let mut n = 1;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    loop {
        let id = format!("{seed}-{stamp:x}-{n}");
        if !existing.iter().any(|c| c.id == id) {
            return id;
        }
        n += 1;
    }
}

pub fn next_copy_name(base: &str, existing: &[Combatant]) -> String {
    if !existing.iter().any(|c| c.name == base) {
        return base.to_string();
    }
    let mut n = 2;
    while existing.iter().any(|c| c.name == format!("{base} {n}")) {
        n += 1;
    }
    format!("{base} {n}")
}

pub fn combatant_from_character(campaign: &Campaign, character: &Character) -> Combatant {
    let text = read_note(&campaign.folder, &character.relative_path).unwrap_or_default();
    let mut block = statblock_from_markdown(&text, &character.name);
    if !text.contains("statblock") && !text.contains("Layout") {
        // Keep the campaign loader's values for sheets without a statblock.
        block["hp"] = json!(character.hp);
        block["ac"] = json!(character.ac);
    }
    let legacy = character.relative_path.ends_with(".json");
    if legacy {
        block["ac"] = json!(character.ac);
        block["hp"] = json!(character.hp);
    }
    let hp = block["hp"]
        .as_i64()
        .map(|v| v as i32)
        .unwrap_or(character.hp);
    let mut c = Combatant {
        id: unique_id(&campaign.combat.combatants, "combatant"),
        name: character.name.clone(),
        kind: character.kind,
        initiative: 0,
        hp,
        max_hp: hp,
        ac: block["ac"]
            .as_i64()
            .map(|v| v as i32)
            .unwrap_or(character.ac),
        willpower: block["willpower"].as_i64().map(|v| v as i32),
        max_willpower: block["maxWillpower"].as_i64().map(|v| v as i32),
        hunger: block["hunger"].as_i64().map(|v| v as i32),
        source_id: Some(character.relative_path.clone()),
        stat_block: Some(block),
        ..Default::default()
    };
    if legacy {
        c.max_hp = character.max_hp;
        if let Ok(data) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
            c.notes = data
                .get("notes")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(block) = data.get("statBlock").filter(|v| v.is_object()) {
                c.stat_block = Some(block.clone());
            }
        }
    }
    if campaign.system == SystemId::V5 {
        c.willpower = Some(c.willpower.unwrap_or(4));
        c.max_willpower = Some(c.max_willpower.unwrap_or(4));
        c.hunger = Some(c.hunger.unwrap_or(1));
    }
    c
}

pub fn token_source_id(token: &MapToken) -> String {
    if token.source.is_empty() {
        format!("token:{}", token.id)
    } else {
        format!("{}#{}", token.source, token.id)
    }
}

pub fn combatant_for_token<'a>(
    combatants: &'a [Combatant],
    token: &MapToken,
) -> Option<&'a Combatant> {
    if let Some(id) = &token.combatant_id {
        if let Some(c) = combatants.iter().find(|c| &c.id == id) {
            return Some(c);
        }
    }
    let source = token_source_id(token);
    if let Some(c) = combatants
        .iter()
        .find(|c| c.source_id.as_deref() == Some(source.as_str()))
    {
        return Some(c);
    }
    if token.source.is_empty() {
        return None;
    }
    let mut matches = combatants
        .iter()
        .filter(|c| c.source_id.as_deref() == Some(token.source.as_str()));
    let first = matches.next()?;
    if matches.next().is_none() {
        Some(first)
    } else {
        None
    }
}

pub fn combatant_from_token(campaign: &Campaign, token: &MapToken) -> Combatant {
    let mut c = match find_character(campaign, &token.source) {
        Some(ch) => combatant_from_character(campaign, ch),
        None => {
            let text = if token.source.is_empty() {
                String::new()
            } else {
                read_note(&campaign.folder, &token.source).unwrap_or_default()
            };
            let block = statblock_from_markdown(&text, &token.label);
            let hp = block["hp"].as_i64().unwrap_or(10) as i32;
            Combatant {
                id: unique_id(&campaign.combat.combatants, "combatant"),
                hp,
                max_hp: hp,
                ac: block["ac"].as_i64().unwrap_or(10) as i32,
                stat_block: Some(block),
                ..Default::default()
            }
        }
    };
    c.name = token.label.clone();
    c.kind = match token.kind {
        crate::map::TokenKind::Pc => CombatantKind::Pc,
        crate::map::TokenKind::Npc => CombatantKind::Npc,
        crate::map::TokenKind::Monster => CombatantKind::Monster,
    };
    c.source_id = Some(token_source_id(token));
    c
}

pub fn source_path(c: &Combatant) -> Option<&str> {
    c.source_id
        .as_deref()
        .map(|s| s.split('#').next().unwrap_or(s))
        .filter(|s| !s.is_empty() && *s != "token")
}

/// Build a combatant from the bundled SRD monster list.
pub fn srd_monsters(dir: &std::path::Path) -> Vec<Combatant> {
    let Ok(raw) = std::fs::read_to_string(dir.join("monsters.json")) else {
        return Vec::new();
    };
    let Ok(rows) = serde_json::from_str::<Vec<Value>>(&raw) else {
        return Vec::new();
    };
    rows.into_iter()
        .filter_map(combatant_from_monster)
        .collect()
}

pub fn combatant_from_monster(row: Value) -> Option<Combatant> {
    let name = row.get("name")?.as_str()?.to_string();
    let num = |v: Option<&Value>| -> Option<i32> {
        let v = v?;
        v.as_i64()
            .map(|n| n as i32)
            .or_else(|| v.as_str().and_then(leading_number))
    };
    let hp = num(row.get("hp")).or_else(|| num(row.get("hit_points"))).unwrap_or(10);
    let ac = num(row.get("ac")).or_else(|| num(row.get("armor_class"))).unwrap_or(10);
    let mut block = Map::new();
    block.insert("name".into(), json!(name));
    block.insert("hp".into(), json!(hp));
    block.insert("ac".into(), json!(ac));
    for key in ["size", "type", "cr", "speed", "senses", "saves", "skills"] {
        if let Some(v) = row.get(key) {
            if !v.is_null() {
                let text = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                block.insert(key.into(), json!(text));
            }
        }
    }
    let mut scores = Map::new();
    for (ability, _) in ABILITIES {
        let score = num(row.get("scores").and_then(|s| s.get(ability)))
            .or_else(|| num(row.get("ability_scores").and_then(|s| s.get(ability))))
            .or_else(|| num(row.get(ability)))
            .unwrap_or(10);
        scores.insert(ability.into(), json!(score));
    }
    let dex = scores["dexterity"].as_i64().unwrap_or(10) as i32;
    let bonus = num(row.get("initiativeBonus"))
        .or_else(|| num(row.get("modifiers").and_then(|m| m.get("dexterity"))))
        .unwrap_or_else(|| ability_mod(dex));
    block.insert("scores".into(), Value::Object(scores));
    block.insert("initiativeBonus".into(), json!(bonus));
    for (from, to) in [
        ("traits", "traits"),
        ("special_abilities", "traits"),
        ("actions", "actions"),
        ("bonusActions", "bonusActions"),
        ("bonus_actions", "bonusActions"),
        ("reactions", "reactions"),
        ("legendary", "legendary"),
        ("legendary_actions", "legendary"),
    ] {
        if let Some(list) = row.get(from).and_then(|v| v.as_array()) {
            let items: Vec<Value> = list
                .iter()
                .map(|a| {
                    json!({
                        "name": a.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                        "desc": a.get("desc").or_else(|| a.get("description")).and_then(|v| v.as_str()).unwrap_or("")
                    })
                })
                .collect();
            block.insert(to.into(), Value::Array(items));
        }
    }
    let id = row
        .get("id")
        .or_else(|| row.get("slug"))
        .or_else(|| row.get("key"))
        .and_then(|v| v.as_str())
        .unwrap_or(&name)
        .to_string();
    Some(Combatant {
        id: id.clone(),
        name,
        kind: CombatantKind::Monster,
        hp,
        max_hp: hp,
        ac,
        source_id: Some(id),
        stat_block: Some(Value::Object(block)),
        ..Default::default()
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Encounter {
    pub title: String,
    pub include_party: bool,
    pub members: Vec<(String, usize)>,
}

fn roster_line(line: &str) -> Option<&str> {
    let t = line.trim();
    if t.starts_with('>') {
        return None;
    }
    regex!(r"(?i)^\*{0,2}Combatants:\*{0,2}\s*(.*)$")
        .captures(t)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
}

/// A roster line such as `**Combatants:** [[Wolf]] · party`.
pub fn is_combatants_roster_line(line: &str) -> bool {
    roster_line(line).is_some()
}

fn parse_encounter(title: &str, body: &str) -> Option<Encounter> {
    if title.to_lowercase().contains("no combat") {
        return None;
    }
    let roster = body.lines().find_map(roster_line);
    let mut encounter = Encounter {
        title: title.trim().to_string(),
        include_party: true,
        members: Vec::new(),
    };
    if let Some(roster) = roster {
        encounter.include_party = regex!(r"(?i)\bparty\b").is_match(roster);
        for part in roster.split(['·', '|', ',', ';']) {
            let part = part.trim();
            if part.is_empty() || part.eq_ignore_ascii_case("party") {
                continue;
            }
            let count_match = regex!(r"(?i)^(.*?)\s*[×x]\s*(\d+)\s*$").captures(part);
            let (name, count) = match count_match {
                Some(c) => (
                    c[1].trim().to_string(),
                    c[2].parse::<usize>().unwrap_or(1).clamp(1, 100),
                ),
                None => (part.to_string(), 1),
            };
            let name = match regex!(r"\[\[([^\]\n]+)\]\]").captures(&name) {
                Some(c) => c[1].split('|').next().unwrap_or("").trim().to_string(),
                None => name.replace('*', "").trim().to_string(),
            };
            if name.is_empty()
                || name.eq_ignore_ascii_case("monster name")
                || name.eq_ignore_ascii_case("npc name")
            {
                continue;
            }
            if let Some(existing) = encounter
                .members
                .iter_mut()
                .find(|(n, _)| n.eq_ignore_ascii_case(&name))
            {
                existing.1 = (existing.1 + count).min(100);
            } else {
                encounter.members.push((name, count));
            }
        }
    }
    if encounter.members.is_empty() {
        for c in regex!(r"\[\[([^\]\n|]+)(?:\|[^\]]*)?\]\]").captures_iter(body) {
            let name = c[1].trim().to_string();
            if !encounter.members.iter().any(|(n, _)| n == &name) {
                encounter.members.push((name, 1));
            }
        }
    }
    // A combat heading or empty combat block still loads the party.
    Some(encounter)
}

/// Parse a single combat callout body, for loading it directly from a note.
pub fn encounter_from_block(title: &str, body: &str) -> Option<Encounter> {
    let title = title.trim();
    parse_encounter(if title.is_empty() { "Combat" } else { title }, body)
}

fn strip_quote_levels(mut line: &str, levels: usize) -> Option<&str> {
    for _ in 0..levels {
        let rest = line.trim_start().strip_prefix('>')?;
        line = rest.strip_prefix(' ').unwrap_or(rest);
    }
    Some(line)
}

fn combat_opening(line: &str) -> Option<(usize, bool, String)> {
    let mut rest = line;
    let mut depth = 0;
    loop {
        let t = rest.trim();
        if let Some(c) = regex!(r"(?i)^\[!(?:combat|encounter|fight)\](.*)$").captures(t) {
            let title = c[1].trim().trim_start_matches(['+', '-']).trim();
            return Some((
                depth,
                depth > 0,
                if title.is_empty() {
                    "Combat".into()
                } else {
                    title.into()
                },
            ));
        }
        rest = strip_quote_levels(rest, 1)?;
        depth += 1;
    }
}

/// Find combat callouts and Combat / Encounter sections in a note.
pub fn parse_encounters(markdown: &str) -> Vec<Encounter> {
    let mut out: Vec<Encounter> = Vec::new();
    let mut active: Option<(String, String)> = None;
    let mut section: Option<(String, String)> = None;
    let mut active_quotes: Option<usize> = None;
    let flush = |item: Option<(String, String)>, out: &mut Vec<Encounter>| {
        if let Some((title, body)) = item {
            if let Some(e) = parse_encounter(&title, &body) {
                out.push(e);
            }
        }
    };
    for line in markdown.lines() {
        if let Some(depth) = active_quotes {
            if let Some(inner) = strip_quote_levels(line, depth) {
                if let Some((_, body)) = active.as_mut() {
                    body.push_str(inner);
                    body.push('\n');
                }
                continue;
            }
            flush(active.take(), &mut out);
            active_quotes = None;
        }
        let t = line.trim();
        if let Some((depth, quoted, title)) = combat_opening(t) {
            flush(active.take(), &mut out);
            active = Some((title, String::new()));
            active_quotes = quoted.then_some(depth);
            continue;
        }
        if regex!(r"(?i)^\[!/(?:combat|encounter|fight)\]$").is_match(t)
            || (active.is_some()
                && regex!(r"(?i)^\[!end(?:combat|encounter|fight)?\]$").is_match(t))
        {
            flush(active.take(), &mut out);
            continue;
        }
        if let Some((_, body)) = active.as_mut() {
            body.push_str(line);
            body.push('\n');
            continue;
        }
        if let Some(c) = regex!(r"^#{1,2}\s+(.+)$").captures(line) {
            flush(section.take(), &mut out);
            let heading = c[1].trim();
            if is_combat_heading(heading) {
                section = Some((heading.to_string(), String::new()));
            }
            continue;
        }
        if let Some((_, body)) = section.as_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(active.take(), &mut out);
    flush(section.take(), &mut out);
    out
}

/// Electron treats a heading as combat when it contains combat, encounter, or ⚔.
pub fn is_combat_heading(heading: &str) -> bool {
    if heading.to_lowercase().contains("no combat") {
        return false;
    }
    let lower = heading.to_lowercase();
    lower.contains("combat") || lower.contains("encounter") || heading.contains('⚔')
}

fn stem_of(path: &str) -> String {
    let name = path.replace('\\', "/");
    let file = name.rsplit('/').next().unwrap_or(&name);
    file.rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or_else(|| file.to_string())
}

pub fn has_statblock(markdown: &str) -> bool {
    regex!(r"(?i)```statblock").is_match(markdown)
        || regex!(r"(?i)layout:\s*Basic (?:5e|PF2e|V5) Layout").is_match(markdown)
}

/// Files-tree and sheet-view kinds for campaign notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Pc,
    Npc,
    Monster,
    Map,
    Note,
}

fn is_roster_path(path: &str) -> bool {
    regex!(r"(?i)roster").is_match(&stem_of(path))
}

fn excluded_sheet_folder(path: &str) -> bool {
    crate::wiki::path_has_folder(path, "gear")
        || crate::wiki::path_has_folder(path, "spells")
        || crate::wiki::path_has_folder(path, "places")
        || crate::wiki::path_has_folder(path, "factions")
}

fn pc_file_name(path: &str) -> bool {
    regex!(r"(?i)^pc\s*[—–-]").is_match(&stem_of(path))
}

fn sheet_callout_kind(markdown: &str, path: &str) -> Option<NoteKind> {
    if regex!(r"(?i)\[!(?:pc|player|character)\]").is_match(markdown) {
        return Some(NoteKind::Pc);
    }
    if regex!(r"(?i)\[!npc\]").is_match(markdown) {
        return Some(NoteKind::Npc);
    }
    if regex!(r"(?i)\[!(?:monster|creature|bestiary)\]").is_match(markdown) {
        return Some(NoteKind::Monster);
    }
    if regex!(r"(?i)\[!infobox\]").is_match(markdown) {
        return Some(folder_sheet_kind(path).unwrap_or(NoteKind::Npc));
    }
    None
}

fn folder_sheet_kind(path: &str) -> Option<NoteKind> {
    if crate::wiki::path_has_folder(path, "party") {
        Some(NoteKind::Pc)
    } else if crate::wiki::path_has_folder(path, "bestiary") {
        Some(NoteKind::Monster)
    } else if crate::wiki::path_has_folder(path, "npcs") {
        Some(NoteKind::Npc)
    } else {
        None
    }
}

fn has_sheet_facts(markdown: &str) -> bool {
    regex!(r"(?i)\|\s*\*\*(?:AC|HP|Health|Class|CR|Player)\*\*\s*\|").is_match(markdown)
}

/// Classify a campaign note. Folder alone does not make a file a sheet.
pub fn classify_note(markdown: &str, path: &str) -> NoteKind {
    if crate::wiki::path_has_folder(path, "maps") || crate::map::is_map_note(markdown) {
        return NoteKind::Map;
    }
    if is_roster_path(path) || excluded_sheet_folder(path) {
        return NoteKind::Note;
    }
    if let Some(kind) = sheet_callout_kind(markdown, path) {
        return kind;
    }
    if pc_file_name(path) {
        return NoteKind::Pc;
    }
    if has_statblock(markdown) || has_sheet_facts(markdown) {
        if let Some(kind) = folder_sheet_kind(path) {
            return kind;
        }
    }
    NoteKind::Note
}

/// Classify a campaign file for the Files tree, including legacy JSON characters.
pub fn classify_campaign_file(path: &str, text: &str) -> NoteKind {
    let lower = path.replace('\\', "/").to_ascii_lowercase();
    if lower.ends_with(".json") {
        if crate::wiki::path_has_folder(path, "party") {
            return NoteKind::Pc;
        }
        if crate::wiki::path_has_folder(path, "npcs") {
            return NoteKind::Npc;
        }
        if crate::wiki::path_has_folder(path, "bestiary") {
            return NoteKind::Monster;
        }
    }
    classify_note(text, path)
}

pub fn is_pc_sheet(markdown: &str, path: &str) -> bool {
    classify_note(markdown, path) == NoteKind::Pc
}

/// Party, NPC, and monster sheets. Notes in those folders stay notes.
pub fn is_npc_sheet(markdown: &str, path: &str) -> bool {
    if is_roster_path(path) || excluded_sheet_folder(path) {
        return false;
    }
    matches!(
        classify_note(markdown, path),
        NoteKind::Pc | NoteKind::Npc | NoteKind::Monster
    ) || has_statblock(markdown)
}

pub fn is_art_sheet(path: &str, markdown: &str) -> bool {
    if is_roster_path(path) {
        return false;
    }
    if ["places", "factions", "gear", "spells"]
        .iter()
        .any(|kind| crate::wiki::path_has_folder(path, kind))
    {
        return true;
    }
    matches!(
        classify_note(markdown, path),
        NoteKind::Pc | NoteKind::Npc | NoteKind::Monster
    )
}

pub fn can_add_sheet_to_combat(path: &str, markdown: &str) -> bool {
    matches!(
        classify_note(markdown, path),
        NoteKind::Pc | NoteKind::Npc | NoteKind::Monster
    )
}

fn sheet_facts(markdown: &str) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for c in regex!(r"\|\s*\*\*([^*]+)\*\*\s*\|\s*([^|]+)\|").captures_iter(markdown) {
        let label = c[1].trim().to_string();
        if seen.insert(label.to_lowercase()) {
            facts.push((label, c[2].trim().to_string()));
        }
    }
    for label in [
        "Aliases", "Ancestry", "Gender", "Age", "Role", "Faction", "Location", "Status", "CR", "AC",
        "HP", "Health", "Perception", "Willpower", "Hunger",
    ] {
        if seen.contains(&label.to_lowercase()) {
            continue;
        }
        let pattern = format!(r"(?im)^\*{{0,2}}{}\*{{0,2}}\s*[|:·\t]+\s*(.+)$", regex::escape(label));
        if let Ok(re) = Regex::new(&pattern) {
            if let Some(c) = re.captures(markdown) {
                seen.insert(label.to_lowercase());
                facts.push((label.to_string(), c[1].trim().to_string()));
            }
        }
    }
    facts
}

fn fact_value<'a>(facts: &'a [(String, String)], label: &str) -> Option<&'a str> {
    facts
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(label))
        .map(|(_, value)| value.as_str())
}

fn parse_pair(value: &str) -> Option<(i32, i32)> {
    let nums: Vec<i32> = regex!(r"\d+")
        .find_iter(value)
        .filter_map(|m| m.as_str().parse().ok())
        .collect();
    match nums.as_slice() {
        [current, max, ..] => Some((*current, *max)),
        [current] => Some((*current, *current)),
        _ => None,
    }
}

/// Roll block used when a Party or NPC sheet has no statblock fence.
pub fn fallback_statblock_markdown(path: &str, markdown: &str) -> String {
    let facts = sheet_facts(markdown);
    let heading = regex!(r"(?m)^#\s+\*?(.+?)\*?\s*$")
        .captures(markdown)
        .map(|c| c[1].replace('*', "").trim().to_string());
    let name = heading.filter(|n| !n.is_empty()).unwrap_or_else(|| {
        regex!(r"(?i)^pc\s*[—–-]\s*")
            .replace(&stem_of(path), "")
            .trim()
            .to_string()
    });
    let ac = fact_value(&facts, "AC")
        .and_then(leading_number)
        .unwrap_or(10);
    let hp = fact_value(&facts, "HP")
        .and_then(parse_pair)
        .or_else(|| fact_value(&facts, "Health").and_then(parse_pair))
        .map(|(current, _)| current)
        .unwrap_or(10);
    let mut out = format!("name: {name}\nac: {ac}\nhp: {hp}\nstats: [10, 10, 10, 10, 10, 10]");
    if let Some(perception) = fact_value(&facts, "Perception") {
        if let Some(n) = leading_number(perception) {
            out.push_str(&format!("\ninitiative: {n}"));
        }
    }
    if let Some(cr) = fact_value(&facts, "CR") {
        out.push_str(&format!("\ncr: {cr}"));
    }
    if let Some((will, max)) = fact_value(&facts, "Willpower").and_then(parse_pair) {
        out.push_str(&format!("\nwillpower: {will}/{max}"));
    }
    if let Some((hunger, _)) = fact_value(&facts, "Hunger").and_then(parse_pair) {
        out.push_str(&format!("\nhunger: {hunger}"));
    }
    out
}

fn combatants_roster_line(markdown: &str) -> Option<String> {
    markdown.lines().find_map(|line| {
        if line.trim_start().starts_with('>') {
            return None;
        }
        roster_line(line).map(str::to_string)
    })
}

/// Wikilink names on a Combatants line that are not Party / NPC / Bestiary sheets.
pub fn missing_combatant_sheets(campaign: &Campaign, body: &str) -> Vec<String> {
    let Some(roster) = combatants_roster_line(body) else {
        return Vec::new();
    };
    let mut missing = Vec::new();
    for part in roster.split(['·', '|', ',', ';']) {
        let raw = part.trim();
        if raw.is_empty() || raw.eq_ignore_ascii_case("party") {
            continue;
        }
        let stripped = regex!(r"(?i)\s*[×x]\s*\d+\s*$").replace(raw, "");
        let name = match regex!(r"\[\[([^\]\n]+)\]\]").captures(&stripped) {
            Some(c) => c[1].split('|').next().unwrap_or("").trim().to_string(),
            None => stripped.replace('*', "").trim().to_string(),
        };
        if name.is_empty()
            || name.eq_ignore_ascii_case("monster name")
            || name.eq_ignore_ascii_case("npc name")
        {
            continue;
        }
        if find_character(campaign, &name).is_none() && !missing.iter().any(|n| n == &name) {
            missing.push(name);
        }
    }
    missing
}

/// Fields shown by the structured combat block editor.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatFields {
    pub include_party: bool,
    pub foes: Vec<(String, usize)>,
    pub notes: String,
}

impl CombatFields {
    pub fn parse(body: &str) -> Self {
        let normalized = body.replace('\r', "");
        let lines: Vec<&str> = normalized.split('\n').collect();
        let index = lines.iter().position(|l| roster_line(l).is_some());
        let mut fields = Self {
            include_party: true,
            foes: Vec::new(),
            notes: normalized.trim().to_string(),
        };
        if let Some(index) = index {
            if let Some(e) = parse_encounter("Combat", lines[index]) {
                fields.include_party = e.include_party;
                fields.foes = e.members;
            }
            // Preserve any content written before the roster as notes.
            let before = lines[..index].join("\n");
            let after = lines[index + 1..].join("\n");
            fields.notes = [before.trim(), after.trim()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
        } else if let Some(e) = parse_encounter("Combat", body) {
            // Legacy blocks list their combatants as wikilinks.
            fields.foes = e.members;
        }
        fields.foes.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("monster name") && !name.eq_ignore_ascii_case("npc name")
        });
        fields
    }

    pub fn add(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some((_, count)) = self
            .foes
            .iter_mut()
            .find(|(n, _)| n.to_lowercase() == name.to_lowercase())
        {
            *count = (*count + 1).min(100);
        } else {
            self.foes.push((name.to_string(), 1));
        }
    }

    pub fn serialize(&self) -> String {
        let mut parts: Vec<String> = self
            .foes
            .iter()
            .filter(|(name, _)| {
                let name = name.trim();
                !name.is_empty()
                    && !name.eq_ignore_ascii_case("monster name")
                    && !name.eq_ignore_ascii_case("npc name")
            })
            .map(|(name, count)| {
                if *count > 1 {
                    format!("[[{}]] ×{count}", name.trim())
                } else {
                    format!("[[{}]]", name.trim())
                }
            })
            .collect();
        if self.include_party || self.foes.is_empty() {
            parts.push("party".into());
        }
        let line = format!("**Combatants:** {}", parts.join(" · "));
        let notes = self.notes.trim();
        if notes.is_empty() {
            line
        } else {
            format!("{line}\n\n{notes}")
        }
    }
}

/// All six saving throws. Abilities without an explicit save use their ability modifier.
pub fn saving_throws(block: &Value) -> Vec<(&'static str, i32)> {
    let explicit: Vec<(String, i32)> = match block.get("saves") {
        Some(Value::String(text)) => parse_mods(text),
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(k, v)| {
                let n = v
                    .as_i64()
                    .map(|n| n as i32)
                    .or_else(|| v.as_str().and_then(leading_number))?;
                Some((k.clone(), n))
            })
            .collect(),
        _ => Vec::new(),
    };
    ABILITIES
        .iter()
        .map(|(full, short)| {
            let saved = explicit
                .iter()
                .rev()
                .find(|(name, _)| {
                    name.eq_ignore_ascii_case(full) || name.eq_ignore_ascii_case(short)
                })
                .map(|(_, n)| *n);
            let score = block
                .get("scores")
                .and_then(|s| s.get(*full))
                .and_then(|v| v.as_f64())
                .map(|v| v as i32)
                .unwrap_or(10);
            (*short, saved.unwrap_or_else(|| ability_mod(score)))
        })
        .collect()
}

pub fn ability_scores(block: &Value) -> Vec<(&'static str, i32)> {
    ABILITIES
        .iter()
        .filter_map(|(key, short)| {
            block
                .get("scores")
                .and_then(|s| s.get(*key))
                .and_then(|v| v.as_f64())
                .map(|v| (*short, v as i32))
        })
        .collect()
}

pub fn parse_mods(text: &str) -> Vec<(String, i32)> {
    regex!(r"([A-Za-z_]+)\s*([+-]\d+)")
        .captures_iter(text)
        .filter_map(|c| Some((c[1].to_string(), c[2].parse().ok()?)))
        .collect()
}

const DND5E: &[(&str, &str)] = &[
    ("blinded", "Blinded"),
    ("charmed", "Charmed"),
    ("deafened", "Deafened"),
    ("exhaustion", "Exhaustion"),
    ("frightened", "Frightened"),
    ("grappled", "Grappled"),
    ("incapacitated", "Incapacitated"),
    ("invisible", "Invisible"),
    ("paralyzed", "Paralyzed"),
    ("petrified", "Petrified"),
    ("poisoned", "Poisoned"),
    ("prone", "Prone"),
    ("restrained", "Restrained"),
    ("stunned", "Stunned"),
    ("unconscious", "Unconscious"),
];

const PF2E: &[(&str, &str)] = &[
    ("pf2e-blinded", "Blinded"),
    ("pf2e-clumsy", "Clumsy"),
    ("pf2e-concealed", "Concealed"),
    ("pf2e-confused", "Confused"),
    ("pf2e-dazzled", "Dazzled"),
    ("pf2e-deafened", "Deafened"),
    ("pf2e-drained", "Drained"),
    ("pf2e-enfeebled", "Enfeebled"),
    ("pf2e-fascinated", "Fascinated"),
    ("pf2e-fatigued", "Fatigued"),
    ("pf2e-frightened", "Frightened"),
    ("pf2e-grabbed", "Grabbed"),
    ("pf2e-hidden", "Hidden"),
    ("pf2e-immobilized", "Immobilized"),
    ("pf2e-invisible", "Invisible"),
    ("pf2e-off-guard", "Off-Guard"),
    ("pf2e-paralyzed", "Paralyzed"),
    ("pf2e-petrified", "Petrified"),
    ("pf2e-prone", "Prone"),
    ("pf2e-sickened", "Sickened"),
    ("pf2e-slowed", "Slowed"),
    ("pf2e-stunned", "Stunned"),
    ("pf2e-stupefied", "Stupefied"),
    ("pf2e-unconscious", "Unconscious"),
];

const V5: &[(&str, &str)] = &[
    ("v5-hunger-frenzy", "Frenzy"),
    ("v5-impaired", "Impaired"),
    ("v5-immobilized", "Immobilized"),
    ("prone", "Prone"),
];

pub fn conditions_for(system: SystemId) -> &'static [(&'static str, &'static str)] {
    match system {
        SystemId::Dnd5e => DND5E,
        SystemId::Pf2e => PF2E,
        SystemId::V5 => V5,
    }
}

pub fn condition_label(system: SystemId, id: &str) -> String {
    if let Some((_, name)) = conditions_for(system).iter().find(|(key, _)| *key == id) {
        return (*name).to_string();
    }
    let text = id
        .strip_prefix("pf2e-")
        .or_else(|| id.strip_prefix("v5-"))
        .unwrap_or(id)
        .replace(['-', '_'], " ");
    text.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn toggle_condition(list: &mut Vec<String>, id: &str) {
    let id = id.trim().to_lowercase();
    if id.is_empty() {
        return;
    }
    if list.iter().any(|c| c.eq_ignore_ascii_case(&id)) {
        list.retain(|c| !c.eq_ignore_ascii_case(&id));
    } else {
        list.push(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_combat_aliases_and_quoted_encounters() {
        let text = concat!(
            "[!encounter] Ambush\n**Combatants:** [[Wolf]] ×2 · party\n[!/encounter]\n",
            "[!FIGHT] Gate\n**Combatants:** [[Cultist]]\n[!/combat]\n",
            "> [!combat] Quoted\n> **Combatants:** [[Wolf]]\n>\n> Notes\n",
            "After the quote [[Cultist]]\n",
            "> [!encounter] Quoted encounter\n> **Combatants:** [[Cultist]] ×3 · party\n",
            "\n",
            "> [!fight] Quoted fight\n> **Combatants:** [[Wolf]]\n",
            "\n",
            "> [!note] Not a fight\n> **Combatants:** [[Cultist]]\n",
            "\n## Combat — Legacy\n**Combatants:** [[Cultist]] · party\n"
        );
        let encounters = parse_encounters(text);
        let titles: Vec<&str> = encounters.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Ambush",
                "Gate",
                "Quoted",
                "Quoted encounter",
                "Quoted fight",
                "Combat — Legacy"
            ]
        );
        assert_eq!(encounters[0].members, vec![("Wolf".into(), 2)]);
        assert!(encounters[0].include_party);
        assert!(!encounters[1].include_party);
        assert_eq!(encounters[2].members, vec![("Wolf".into(), 1)]);
        assert!(!encounters[2].include_party);
        assert_eq!(encounters[3].members, vec![("Cultist".into(), 3)]);
        assert!(encounters[3].include_party);
    }

    #[test]
    fn edits_structured_combat_fields() {
        let mut fields = CombatFields::parse(
            "**Combatants:** [[Wolf]] ×2 · [[Cultist]] · party\r\n\r\n- Telegraph: howls",
        );
        assert!(fields.include_party);
        assert_eq!(
            fields.foes,
            vec![("Wolf".into(), 2), ("Cultist".into(), 1)]
        );
        assert_eq!(fields.notes, "- Telegraph: howls");
        fields.include_party = false;
        fields.add("wolf");
        fields.foes.remove(1);
        let saved = fields.serialize();
        assert_eq!(saved, "**Combatants:** [[Wolf]] ×3\n\n- Telegraph: howls");
        assert_eq!(CombatFields::parse(&saved), fields);

        let template = CombatFields::parse("**Combatants:** [[Monster Name]] · party");
        assert!(template.foes.is_empty());
        assert_eq!(template.serialize(), "**Combatants:** party");

        let legacy = CombatFields::parse("Intro\n\nCombatants: [[Wolf]], [[Cultist]]\n\nEnd");
        assert_eq!(legacy.foes.len(), 2);
        assert_eq!(legacy.notes, "Intro\n\nEnd");
        let linked = CombatFields::parse("Fight [[Wolf]] and [[Cultist]].");
        assert_eq!(linked.foes.len(), 2);
    }

    #[test]
    fn saving_throws_default_to_ability_modifiers() {
        let block = statblock_from_markdown(
            "```statblock\nname: Test\nstats: [16, 8, 12, 10, 14, 6]\nsaves:\n  - wis: 5\n  - strength: 0\n```",
            "Test",
        );
        assert_eq!(
            saving_throws(&block),
            vec![
                ("STR", 0),
                ("DEX", -1),
                ("CON", 1),
                ("INT", 0),
                ("WIS", 5),
                ("CHA", -2)
            ]
        );
        let object = json!({"scores": {"dexterity": 14}, "saves": {"DEX": 4, "charisma": 3}});
        assert_eq!(saving_throws(&object)[1], ("DEX", 4));
        assert_eq!(saving_throws(&object)[5], ("CHA", 3));
        assert_eq!(saving_throws(&json!({})).len(), 6);
    }

    #[test]
    fn reads_sheet_initiative_and_actions() {
        let campaign = crate::campaign::load_campaign(
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../examples/greystead"),
        )
        .unwrap();
        let wolf = find_character(&campaign, "Wolf").unwrap();
        let c = combatant_from_character(&campaign, wolf);
        assert_eq!((c.hp, c.ac, c.initiative_bonus()), (11, 12, 2));
        assert_eq!(c.stat_block.as_ref().unwrap()["actions"][0]["name"], "Bite");
        let text = read_note(&campaign.folder, "Sessions/Session 1 — Game Night Sheet.md").unwrap();
        let encounters = parse_encounters(&text);
        assert_eq!(encounters.len(), 2);
        assert_eq!(encounters[0].members, vec![("Cultist".to_string(), 2)]);
        assert!(encounters[0].include_party);
    }

    #[test]
    fn recognizes_legacy_combat_headings() {
        assert!(is_combat_heading("Night combat"));
        assert!(is_combat_heading("⚔️ Ambush"));
        assert!(is_combat_heading("Encounter — ambush"));
        assert!(!is_combat_heading("🕯 The passage (no combat)"));
        assert!(!is_combat_heading("Aftermath"));
        let empty = parse_encounters("## Night combat\nKeep moving.\n");
        assert_eq!(empty.len(), 1);
        assert!(empty[0].include_party);
        assert!(empty[0].members.is_empty());
        let empty_block = encounter_from_block("Ambush", "The door is barred.\n").unwrap();
        assert!(empty_block.include_party);
        assert!(empty_block.members.is_empty());
        let encounters = parse_encounters(
            "## Night combat\n**Combatants:** [[Wolf]]\n\n## ⚔️ Ambush\n**Combatants:** [[Cultist]]\n",
        );
        assert_eq!(
            encounters
                .iter()
                .map(|e| e.title.as_str())
                .collect::<Vec<_>>(),
            ["Night combat", "⚔️ Ambush"]
        );
    }

    #[test]
    fn party_npc_and_monster_notes_are_not_pc_sheets() {
        let greystead = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/greystead");
        let bren = std::fs::read_to_string(greystead.join("Party/PC — Bren Oak.md")).unwrap();
        let ash = std::fs::read_to_string(greystead.join("NPCs/Ash.md")).unwrap();
        let wolf = std::fs::read_to_string(greystead.join("Bestiary/Wolf.md")).unwrap();
        let caves = std::fs::read_to_string(greystead.join("Maps/Pale Well Caves.md")).unwrap();
        let overview = std::fs::read_to_string(greystead.join("Start Here/Overview.md")).unwrap();

        assert_eq!(classify_note(&bren, "Party/PC — Bren Oak.md"), NoteKind::Pc);
        assert!(is_pc_sheet(&bren, "Party/PC — Bren Oak.md"));
        assert_eq!(classify_note(&ash, "NPCs/Ash.md"), NoteKind::Npc);
        assert!(!is_pc_sheet(&ash, "NPCs/Ash.md"));
        assert_eq!(classify_note(&wolf, "Bestiary/Wolf.md"), NoteKind::Monster);
        assert!(!is_pc_sheet(&wolf, "Bestiary/Wolf.md"));
        assert_eq!(
            classify_note(&caves, "Maps/Pale Well Caves.md"),
            NoteKind::Map
        );
        assert_eq!(
            classify_note(&overview, "Start Here/Overview.md"),
            NoteKind::Note
        );

        let party_note = "# Party Notes\n\nThe party is short on torches.\n";
        let npc_note = "# Rumor Log\n\nPeople mention the mill at night.\n";
        let monster_note = "# Sightings\n\nTracks on the ridge road.\n";
        assert_eq!(
            classify_note(party_note, "Party/Party Notes.md"),
            NoteKind::Note
        );
        assert!(!is_npc_sheet(party_note, "Party/Party Notes.md"));
        assert!(!is_pc_sheet(party_note, "Party/Party Notes.md"));
        assert_eq!(classify_note(npc_note, "NPCs/Rumor Log.md"), NoteKind::Note);
        assert!(!is_pc_sheet(npc_note, "NPCs/Rumor Log.md"));
        assert_eq!(
            classify_note(monster_note, "Bestiary/Sightings.md"),
            NoteKind::Note
        );
        assert!(!is_pc_sheet(monster_note, "Bestiary/Sightings.md"));
        assert!(!is_npc_sheet(
            "[!party]\n- [[Mara]]\n",
            "Party/Party Roster.md"
        ));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for folder in ["Party", "NPCs", "Bestiary", "Maps"] {
            std::fs::create_dir(root.join(folder)).unwrap();
        }
        std::fs::write(root.join("campaign.json"), r#"{"name":"Notes"}"#).unwrap();
        std::fs::write(root.join("Party/PC — Bren Oak.md"), &bren).unwrap();
        std::fs::write(root.join("Party/Party Notes.md"), party_note).unwrap();
        std::fs::write(
            root.join("Party/Party Roster.md"),
            "# Party Roster\n[!party]\n- [[PC — Bren Oak]]\n[!/party]\n",
        )
        .unwrap();
        std::fs::write(root.join("NPCs/Ash.md"), &ash).unwrap();
        std::fs::write(root.join("NPCs/Rumor Log.md"), npc_note).unwrap();
        std::fs::write(root.join("Bestiary/Wolf.md"), &wolf).unwrap();
        std::fs::write(root.join("Bestiary/Sightings.md"), monster_note).unwrap();
        let campaign = crate::campaign::load_campaign(root).unwrap();
        assert_eq!(
            campaign
                .party
                .iter()
                .map(|c| c.relative_path.as_str())
                .collect::<Vec<_>>(),
            ["Party/PC — Bren Oak.md"]
        );
        assert_eq!(
            campaign
                .npcs
                .iter()
                .map(|c| c.relative_path.as_str())
                .collect::<Vec<_>>(),
            ["NPCs/Ash.md"]
        );
        assert_eq!(
            campaign
                .bestiary
                .iter()
                .map(|c| c.relative_path.as_str())
                .collect::<Vec<_>>(),
            ["Bestiary/Wolf.md"]
        );
        let party = crate::quick_links::party(&campaign);
        assert_eq!(
            party
                .iter()
                .map(|row| row.path.as_str())
                .collect::<Vec<_>>(),
            ["Party/PC — Bren Oak.md"]
        );
    }

    #[test]
    fn builds_fallback_blocks_for_sheets_without_a_statblock() {
        let ash = "# *Ash*\n\n[!npc]\n| **Role** | Minion |\n| **CR** | 1/8 |\n[!/npc]\n";
        assert!(is_npc_sheet(ash, "NPCs/Ash.md"));
        assert!(!has_statblock(ash));
        assert!(!is_npc_sheet(
            "[!party]\n- [[Mara]]\n",
            "Party/Party Roster.md"
        ));
        let block = fallback_statblock_markdown("NPCs/Ash.md", ash);
        assert!(block.contains("name: Ash"));
        assert!(block.contains("ac: 10"));
        assert!(block.contains("hp: 10"));
        assert!(block.contains("cr: 1/8"));
        let with_ac = fallback_statblock_markdown(
            "Party/PC — Test.md",
            "# *Bren*\n| **AC** | 16 |\n| **HP** | 12 |\n| **Perception** | +3 |\n",
        );
        assert!(with_ac.contains("name: Bren"));
        assert!(with_ac.contains("ac: 16"));
        assert!(with_ac.contains("hp: 12"));
        assert!(with_ac.contains("initiative: 3"));
    }

    #[test]
    fn lists_missing_combat_sheets() {
        let campaign = crate::campaign::load_campaign(
            &std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../examples/greystead"),
        )
        .unwrap();
        let missing = missing_combatant_sheets(
            &campaign,
            "**Combatants:** [[Cultist]] ×2 · [[No Such Beast]] · party\n",
        );
        assert_eq!(missing, vec!["No Such Beast".to_string()]);
        assert!(missing_combatant_sheets(&campaign, "Fight [[Wolf]]").is_empty());
    }
}
