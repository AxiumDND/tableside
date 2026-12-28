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
        .filter_map(|row| {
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
        })
        .collect()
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
    if encounter.members.is_empty() && roster.is_none() {
        return None;
    }
    Some(encounter)
}

/// Find combat callouts and Combat / Encounter sections in a note.
pub fn parse_encounters(markdown: &str) -> Vec<Encounter> {
    let mut out: Vec<Encounter> = Vec::new();
    let mut active: Option<(String, String)> = None;
    let mut section: Option<(String, String)> = None;
    let flush = |item: Option<(String, String)>, out: &mut Vec<Encounter>| {
        if let Some((title, body)) = item {
            if let Some(e) = parse_encounter(&title, &body) {
                out.push(e);
            }
        }
    };
    for line in markdown.lines() {
        let t = line.trim();
        let lower = t.to_lowercase();
        if lower.starts_with("[!combat]") {
            flush(active.take(), &mut out);
            let title = t["[!combat]".len()..].trim();
            active = Some((
                if title.is_empty() {
                    "Combat".into()
                } else {
                    title.into()
                },
                String::new(),
            ));
            continue;
        }
        if lower == "[!/combat]" {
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
            if regex!(r"(?i)^(combat|encounter|battle|fight)\b").is_match(heading) {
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
}
