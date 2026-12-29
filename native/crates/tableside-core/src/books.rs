//! User-provided additional books for the Lookup panel.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::files::{bundled, extension, re, stem};
use crate::lookup::{join_nonempty, LookupRecord};

pub fn ensure_home(data_dir: &Path) -> std::io::Result<PathBuf> {
    let home = data_dir.join("Additional Books");
    fs::create_dir_all(&home)?;
    let legacy = data_dir.join("WOTC");
    if legacy.is_dir() {
        for entry in fs::read_dir(&legacy)?.flatten() {
            let dest = home.join(entry.file_name());
            if !dest.exists() {
                let _ = fs::rename(entry.path(), dest);
            }
        }
        let _ = fs::remove_dir(&legacy);
    }
    let readme = home.join("README.txt");
    if !readme.exists() {
        fs::write(readme, bundled()["booksReadme"].as_str().unwrap_or(""))?;
    }
    Ok(home)
}

pub fn load(data_dir: &Path) -> Vec<LookupRecord> {
    let mut folders = Vec::new();
    if let Ok(home) = ensure_home(data_dir) {
        folders.push(home);
    }
    folders.push(data_dir.join("WOTC"));
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
        }
    }
    if cfg!(debug_assertions) {
        if let Ok(cwd) = std::env::current_dir() {
            roots.push(cwd);
        }
    }
    for root in roots {
        for name in ["Additional Books", "WOTC", "WOTC Files", "WOTC FIles"] {
            folders.push(root.join(name));
        }
    }
    if std::env::var_os("TABLESIDE_USER_DATA").is_none() {
        if let Some(parent) = data_dir.parent() {
            folders.push(parent.join("table-dm").join("WOTC"));
        }
    }
    let mut seen_files = HashSet::new();
    let mut files = Vec::new();
    for folder in folders {
        let Ok(entries) = fs::read_dir(folder) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if !entry.path().is_file()
                || lower == "readme.txt"
                || lower == "readme.md"
                || !matches!(
                    extension(&name).to_lowercase().as_str(),
                    ".txt" | ".md" | ".text"
                )
                || seen_files.contains(&lower)
            {
                continue;
            }
            if let Ok(text) = fs::read_to_string(entry.path()) {
                if !text.trim().is_empty() {
                    seen_files.insert(lower);
                    files.push((name, text.trim_start_matches('\u{feff}').to_string()));
                }
            }
        }
    }
    parse_files(&files)
}

fn slug(value: &str) -> String {
    let value = value.to_lowercase().replace(['\'', '’'], "");
    re(r"[^a-z0-9]+")
        .replace_all(&value, "-")
        .trim_matches('-')
        .to_string()
}

fn matches(pattern: &str, value: &str) -> bool {
    re(pattern).is_match(value)
}

struct Source {
    id: String,
    label: String,
}

impl Source {
    fn new(file: &str) -> Self {
        let name = stem(file);
        let manual = matches(r"(?i)monster\s*manual|\bmm\b", &name);
        let ravenloft = matches(r"(?i)ravenloft", &name);
        let id = if manual {
            "monster-manual".into()
        } else if ravenloft {
            "ravenloft".into()
        } else {
            let s = slug(&name);
            if s.is_empty() {
                "book".into()
            } else {
                s
            }
        };
        let label = if matches(r"(?i)equipment|gear", &name) {
            "PHB Gear".into()
        } else if matches(r"(?i)magic item|dungeon master", &name) {
            "DMG Items".into()
        } else if matches(r"(?i)player'?s?\s*handbook|phb", &name) && matches(r"(?i)spell", &name) {
            "PHB 2024".into()
        } else if ravenloft {
            "Ravenloft".into()
        } else if manual {
            "MM2024".into()
        } else if matches(r"(?i)bestiary|beastry", &name) {
            "Bestiary".into()
        } else {
            let label = name.split_whitespace().collect::<Vec<_>>().join(" ");
            if label.is_empty() {
                "Book".into()
            } else {
                label
            }
        };
        Self { id, label }
    }

    fn record(
        &self,
        name: &str,
        kind: &str,
        summary: String,
        search: &str,
        data: Value,
    ) -> LookupRecord {
        LookupRecord {
            id: format!("{}_{}", self.id, slug(name)),
            name: name.to_string(),
            kind: kind.to_string(),
            search_text: format!("{name} {search} {}", self.label),
            summary: if summary.is_empty() {
                self.label.clone()
            } else {
                summary
            },
            data,
            source: self.id.clone(),
            source_label: self.label.clone(),
            ..Default::default()
        }
        .indexed()
    }
}

fn blocks(text: &str) -> Vec<(String, Vec<&str>)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<(String, Vec<&str>)> = Vec::new();
    for line in lines {
        if let Some(name) = line.strip_prefix("## ") {
            out.push((name.trim_start_matches('#').trim().to_string(), Vec::new()));
        } else if let Some((_, body)) = out.last_mut() {
            body.push(line.trim());
        }
    }
    out.retain(|(name, _)| !name.is_empty());
    out
}

fn equipment(text: &str, source: &Source, magic: bool) -> Vec<LookupRecord> {
    let field = re(
        r"(?i)^(Damage|Properties|Mastery|Weight|Cost|Armor Class|Strength|Stealth|Don|Ability|Utilize|Craft|Variants|Carrying Capacity|Speed|Crew|Passengers|Cargo \(Tons\)|AC|HP|Damage Threshold|Rarity|Attunement):\s*(.*)$",
    );
    let mut out = Vec::new();
    for (name, lines) in blocks(text) {
        let mut category = String::new();
        let mut fields: BTreeMap<String, String> = BTreeMap::new();
        let mut body = Vec::new();
        let mut started = false;
        for line in lines {
            if line.is_empty() {
                if !fields.is_empty() || !category.is_empty() {
                    started = true;
                }
                continue;
            }
            if !started {
                if let Some(c) = field.captures(line) {
                    let key = c[1].to_string();
                    let canonical = [
                        "Damage",
                        "Properties",
                        "Mastery",
                        "Weight",
                        "Cost",
                        "Armor Class",
                        "Strength",
                        "Stealth",
                        "Don",
                        "Ability",
                        "Utilize",
                        "Craft",
                        "Variants",
                        "Carrying Capacity",
                        "Speed",
                        "Crew",
                        "Passengers",
                        "Cargo (Tons)",
                        "AC",
                        "HP",
                        "Damage Threshold",
                        "Rarity",
                        "Attunement",
                    ]
                    .into_iter()
                    .find(|k| k.eq_ignore_ascii_case(&key))
                    .unwrap_or(&key);
                    fields.insert(canonical.to_string(), c[2].trim().to_string());
                    continue;
                }
                if category.is_empty()
                    && !line.starts_with('|')
                    && (line.chars().count() <= 90
                        || matches(
                            r"(?i)^(Wondrous Item|Armor|Weapon|Potion|Ring|Rod|Staff|Wand|Scroll|Simple|Martial|Light|Medium|Heavy)\b",
                            line,
                        ))
                {
                    category = line.to_string();
                    continue;
                }
            }
            started = true;
            body.push(line);
        }
        let get = |key: &str| fields.get(key).cloned().unwrap_or_default();
        let desc = body.join("\n");
        let kind = if magic {
            "gear"
        } else if !get("Damage").is_empty() || category.to_lowercase().contains("weapon") {
            "weapon"
        } else if category == "Rule" || category == "Lifestyle" {
            "rule"
        } else {
            "gear"
        };
        let mut summary = if magic {
            join_nonempty(&[category.clone(), get("Rarity"), get("Attunement")], " · ")
        } else {
            String::new()
        };
        if summary.is_empty() {
            summary = join_nonempty(
                &[
                    category.clone(),
                    get("Damage"),
                    get("Armor Class"),
                    get("Cost"),
                    get("Weight"),
                ],
                " · ",
            );
        }
        let mut data = Map::new();
        data.insert("name".into(), json!(name));
        data.insert("category".into(), json!(category));
        data.insert("desc".into(), json!(desc));
        for (key, value) in &fields {
            data.insert(key.clone(), json!(value));
        }
        let search = format!(
            "{category} {desc} {}",
            fields.values().cloned().collect::<Vec<_>>().join(" ")
        );
        out.push(source.record(&name, kind, summary, &search, Value::Object(data)));
    }
    out
}

fn signed(value: &str) -> Option<i32> {
    let value = value.trim().replace(['−', '–'], "-");
    re(r"^[+\-]?\d+").find(&value)?.as_str().parse().ok()
}

fn named_bits(lines: &[&str]) -> Vec<Value> {
    let mut bits: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some(c) = re(r"^([A-Z][^.]{0,80}?)\.\s+(.+)$").captures(line) {
            bits.push((c[1].trim().to_string(), c[2].trim().to_string()));
        } else if let Some(last) = bits.last_mut() {
            last.1.push(' ');
            last.1.push_str(line);
        }
    }
    bits.into_iter()
        .map(|(name, desc)| json!({"name": name, "desc": desc}))
        .collect()
}

fn bestiary(text: &str, source: &Source) -> Vec<LookupRecord> {
    let size_line = re(
        r"^(Tiny|Small|Medium|Large|Huge|Gargantuan)(?: or (?:Tiny|Small|Medium|Large|Huge|Gargantuan))?(?: Swarm of Tiny \w+)? .+,",
    );
    let monster_field = re(
        r"(?i)^(Habitat|Treasure|AC|Initiative|HP|Speed|STR|DEX|CON|INT|WIS|CHA|Skills|Senses|Languages|CR|Challenge|Gear|Resistances|Immunities|Vulnerabilities):\s*(.*)$",
    );
    let mut out = Vec::new();
    for (name, lines) in blocks(text) {
        let type_at = lines.iter().position(|l| size_line.is_match(l));
        let type_line = type_at.map(|i| lines[i]).unwrap_or("");
        let (left, alignment) = match type_line.rsplit_once(',') {
            Some((l, r)) => (l.trim(), r.trim()),
            None => (type_line, ""),
        };
        let size = re(r"^(Tiny|Small|Medium|Large|Huge|Gargantuan)(?: or (?:Tiny|Small|Medium|Large|Huge|Gargantuan))?")
            .find(left)
            .map(|m| m.as_str())
            .unwrap_or("");
        let kind = left[size.len()..].trim();
        let mut fields: BTreeMap<String, String> = BTreeMap::new();
        let mut body = Vec::new();
        let mut sections: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        let mut section = String::new();
        let start = type_at.map(|i| i + 1).unwrap_or(0);
        for line in lines.iter().skip(start) {
            if line.is_empty() {
                continue;
            }
            if let Some(c) = re(r"^###\s+(.+)$").captures(line) {
                section = c[1].trim().to_lowercase();
                continue;
            }
            if section.is_empty() {
                if let Some(c) = monster_field.captures(line) {
                    let key = c[1].to_string();
                    let key = if matches!(
                        key.to_uppercase().as_str(),
                        "AC" | "HP" | "STR" | "DEX" | "CON" | "INT" | "WIS" | "CHA" | "CR"
                    ) {
                        key.to_uppercase()
                    } else {
                        let lower = key.to_lowercase();
                        let mut chars = lower.chars();
                        chars
                            .next()
                            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                            .unwrap_or_default()
                    };
                    fields.insert(key, c[2].trim().to_string());
                    continue;
                }
            }
            if matches!(
                section.as_str(),
                "traits"
                    | "actions"
                    | "bonus actions"
                    | "reactions"
                    | "legendary actions"
                    | "lair actions"
            ) {
                sections.entry(section.clone()).or_default().push(line);
            } else {
                body.push(*line);
            }
        }
        let get = |key: &str| fields.get(key).cloned().unwrap_or_default();
        let mut scores = Map::new();
        let mut saves = Vec::new();
        for (short, long) in [
            ("STR", "strength"),
            ("DEX", "dexterity"),
            ("CON", "constitution"),
            ("INT", "intelligence"),
            ("WIS", "wisdom"),
            ("CHA", "charisma"),
        ] {
            let value = get(short);
            if value.is_empty() {
                continue;
            }
            if let Some(score) = signed(&value) {
                scores.insert(long.into(), json!(score));
                if let Some(c) = re(r"(?i)save\s+([+\-−–]?\d+)").captures(&value) {
                    if let Some(save) = signed(&c[1]) {
                        saves.push(format!("{} {:+}", short.to_lowercase(), save));
                    }
                }
            }
        }
        let hp_text = get("HP");
        let hp_caps = re(r"^(\d+)\s*(?:\((.+)\))?").captures(&hp_text);
        let hp = hp_caps.as_ref().and_then(|c| c[1].parse::<i32>().ok());
        let hit_dice = hp_caps
            .as_ref()
            .and_then(|c| c.get(2))
            .map(|m| m.as_str().replace(' ', ""));
        let cr_text = if !get("CR").is_empty() {
            get("CR")
        } else {
            get("Challenge")
        };
        let cr = re(r"^(?:\d+/\d+|\d+)")
            .find(&cr_text)
            .map(|m| m.as_str().to_string())
            .unwrap_or(cr_text);
        let immunities = get("Immunities");
        let (immunities, condition_immunities) = match immunities.split_once(';') {
            Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
            None => {
                let conditions = re(
                    r"(?i)^(Blinded|Charmed|Deafened|Exhaustion|Frightened|Grappled|Incapacitated|Invisible|Paralyzed|Petrified|Poisoned|Prone|Restrained|Stunned|Unconscious)$",
                );
                if !immunities.is_empty()
                    && immunities.split(',').all(|p| conditions.is_match(p.trim()))
                {
                    (String::new(), immunities)
                } else {
                    (immunities, String::new())
                }
            }
        };
        let ac = signed(&get("AC"));
        let desc = body.join("\n");
        let summary = join_nonempty(
            &[
                size.to_string(),
                kind.to_string(),
                if cr.is_empty() {
                    String::new()
                } else {
                    format!("CR {cr}")
                },
                ac.map(|v| format!("AC {v}")).unwrap_or_default(),
                hp.map(|v| format!("HP {v}")).unwrap_or_default(),
            ],
            " · ",
        );
        let section = |key: &str| named_bits(sections.get(key).map(Vec::as_slice).unwrap_or(&[]));
        let data = json!({
            "name": name, "size": size, "type": kind, "alignment": alignment,
            "cr": if cr.is_empty() { Value::Null } else { json!(cr) },
            "ac": ac, "hp": hp, "hitDice": hit_dice, "speed": get("Speed"),
            "scores": scores, "initiativeBonus": signed(&get("Initiative")),
            "saves": saves.join(", "), "skills": get("Skills"), "senses": get("Senses"),
            "languages": get("Languages"), "immunities": immunities,
            "conditionImmunities": condition_immunities,
            "resistances": get("Resistances"), "vulnerabilities": get("Vulnerabilities"),
            "desc": desc, "traits": section("traits"), "actions": section("actions"),
            "bonusActions": section("bonus actions"), "reactions": section("reactions"),
            "legendary": section("legendary actions"), "lair": section("lair actions")
        });
        let search = format!("{kind} {alignment} {desc} {}", get("Habitat"));
        out.push(source.record(&name, "monster", summary, &search, data));
    }
    out
}

fn spell_type(line: &str) -> Option<(i64, String, Vec<String>)> {
    let classes = |s: &str| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    };
    if let Some(c) = re(r"^(?:([A-Za-z]+)\s+)?Cantrip\s+\((.+)\)\s*$").captures(line) {
        return Some((
            0,
            c.get(1).map(|m| m.as_str()).unwrap_or("").to_string(),
            classes(&c[2]),
        ));
    }
    let c = re(r"^Level\s+(\d+)\s+([A-Za-z]+)\s+\((.+)\)\s*$").captures(line)?;
    Some((c[1].parse().ok()?, c[2].to_string(), classes(&c[3])))
}

fn artist_credit(line: &str) -> bool {
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.len() == 1 {
        return line.len() >= 6
            && line.chars().all(|c| c.is_ascii_uppercase())
            && !matches!(
                line,
                "CONCENTRATION"
                    | "INSTANTANEOUS"
                    | "UNALIGNED"
                    | "CONSTRUCT"
                    | "HUMANOID"
                    | "UNDEAD"
            );
    }
    if words.len() < 2 || words.len() > 4 || line.chars().count() > 42 {
        return false;
    }
    if matches(r"^(AC|HP|CR|DC|STR|DEX|CON|INT|WIS|CHA)\b", line) {
        return false;
    }
    words.iter().all(|w| matches(r"^[A-Z][A-Z.'’-]*$", w))
}

fn join_spell(lines: &[&str]) -> String {
    let compact = |l: &str| {
        l.contains('\t')
            || matches(
                r"^(AC|HP|Speed|Mod|STR|DEX|CON|INT|WIS|CHA|Immunities|Senses|Languages|CR|Actions)\b",
                l,
            )
            || (l.chars().count() < 70 && !l.ends_with(['.', '!', '?']))
    };
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push_str(if compact(line) && compact(lines[i - 1]) {
                "\n"
            } else {
                "\n\n"
            });
        }
        out.push_str(line);
    }
    out
}

fn spells(text: &str, source: &Source) -> Vec<LookupRecord> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let heading = re(r"^#{1,3}\s+(.+)$");
    let section = re(r"(?i)^Spells\s+\([A-Z0-9]\)$");
    let field =
        re(r"(?i)^(?:[-*]\s+)?(?:\*\*)?(Casting Time|Range|Components|Duration)(?:\*\*)?:\s*(.*)$");
    let mut starts = Vec::new();
    for (i, raw) in lines.iter().enumerate() {
        let caps = heading.captures(raw);
        let name = caps.as_ref().map(|c| c[1].trim()).unwrap_or(raw);
        if name.is_empty()
            || raw.starts_with("# ")
            || section.is_match(name)
            || field.is_match(name)
            || spell_type(name).is_some()
        {
            continue;
        }
        if let Some(next) = (i + 1..lines.len()).find(|&j| !lines[j].is_empty()) {
            if spell_type(lines[next]).is_some() {
                starts.push((i, next));
            }
        }
    }
    let mut out = Vec::new();
    for (s, &(name_at, type_at)) in starts.iter().enumerate() {
        let caps = heading.captures(lines[name_at]);
        let name = caps.as_ref().map(|c| c[1].trim()).unwrap_or(lines[name_at]);
        let Some((level, school, classes)) = spell_type(lines[type_at]) else {
            continue;
        };
        let end = starts.get(s + 1).map(|x| x.0).unwrap_or(lines.len());
        let (mut casting, mut range, mut components, mut duration) =
            (String::new(), String::new(), String::new(), String::new());
        let mut body = Vec::new();
        let mut previous_artist = false;
        for line in &lines[type_at + 1..end] {
            if line.is_empty() || section.is_match(line) {
                continue;
            }
            if let Some(c) = field.captures(line) {
                let value = c[2].trim().to_string();
                match c[1].to_lowercase().as_str() {
                    "casting time" => casting = value,
                    "range" => range = value,
                    "components" => components = value,
                    _ => duration = value,
                }
                previous_artist = false;
                continue;
            }
            if artist_credit(line) {
                previous_artist = true;
                continue;
            }
            if line.to_lowercase().contains("affected by the spell") {
                previous_artist = false;
                continue;
            }
            if previous_artist
                && line.chars().count() <= 180
                && !matches(
                    r"(?i)\b(AC|HP|DC|damage|saving throw|spell slot|hit points|creature|target|duration)\b",
                    line,
                )
            {
                previous_artist = false;
                continue;
            }
            previous_artist = false;
            body.push(*line);
        }
        let higher_re = re(r"(?i)^(?:\*\*)?Using a Higher-Level Spell Slot\.(?:\*\*)?\s*");
        let higher_at = body
            .iter()
            .position(|l| higher_re.is_match(l))
            .unwrap_or(body.len());
        let desc = join_spell(&body[..higher_at]);
        let higher = higher_re
            .replace(&join_spell(&body[higher_at..]), "")
            .into_owned();
        let summary = join_nonempty(
            &[
                if level == 0 {
                    "Cantrip".into()
                } else {
                    format!("Level {level}")
                },
                school.clone(),
                casting.clone(),
                range.clone(),
            ],
            " · ",
        );
        let search = format!("{school} {desc} {}", classes.join(" "));
        let data = json!({
            "name": name, "level": level, "school": school,
            "concentration": duration.to_lowercase().contains("concentration"),
            "ritual": casting.to_lowercase().contains("ritual"),
            "castingTime": casting, "range": range, "components": components,
            "duration": duration, "desc": desc, "higherLevel": higher, "classes": classes
        });
        out.push(source.record(name, "spell", summary, &search, data));
    }
    out
}

fn generic(text: &str, source: &Source) -> Vec<LookupRecord> {
    let mut out = Vec::new();
    for block in re(r"\n\s*\n").split(text) {
        let block = block.trim();
        let mut lines = block.lines();
        let Some(first) = lines.next() else { continue };
        let heading = first.trim_start_matches('#').trim();
        let desc = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        if heading.is_empty() || heading.chars().count() > 80 || desc.is_empty() {
            continue;
        }
        out.push(source.record(
            heading,
            "book",
            source.label.clone(),
            &desc,
            json!({"name": heading, "desc": desc}),
        ));
    }
    out
}

pub fn parse_files(files: &[(String, String)]) -> Vec<LookupRecord> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (file, text) in files {
        let text = text.replace("\r\n", "\n");
        let source = Source::new(file);
        let headed = matches(r"(?m)^## ", &text);
        let monster_lines = re(r"(?m)^(Tiny|Small|Medium|Large|Huge|Gargantuan)\b.+,")
            .find_iter(&text)
            .count();
        let records = if matches(
            r"(?i)bestiary|beastry|monster\s*manual|\bmm\b|ravenloft",
            file,
        ) || (monster_lines >= 3
            && matches(r"(?m)^(AC|HP):", &text)
            && matches(r"(?m)^(CR|Challenge):", &text))
        {
            bestiary(&text, &source)
        } else if matches(r"(?i)spell", file)
            || (matches(r"(?i)Casting Time:", &text)
                && text.lines().any(|l| spell_type(l.trim()).is_some()))
        {
            spells(&text, &source)
        } else if matches(r"(?i)magic item|dungeon master", file) {
            equipment(&text, &source, true)
        } else if matches(r"(?i)equipment|gear", file)
            || (headed && matches(r"(?m)^(Damage|Armor Class|Cost):", &text))
        {
            equipment(&text, &source, false)
        } else if headed && matches(r"(?m)^Rarity:", &text) {
            equipment(&text, &source, true)
        } else {
            generic(&text, &source)
        };
        for record in records {
            if seen.insert(record.id.clone()) {
                out.push(record);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_supported_book_formats() {
        let files = vec![
            ("Players Handbook Spell List.md".into(), "# Spells\n\n## Moon Spark\nEvocation Cantrip (Wizard)\nCasting Time: Action\nRange: 30 feet\n\nA silver spark.\n".into()),
            ("Test Bestiary.md".into(), "## Ash Husk\nMedium Undead, Neutral Evil\nAC: 11\nHP: 18 (4d8)\nSTR: 12 (+1)\nCR: 1/4\n\n### Actions\nGrasp. Melee attack.\n".into()),
            ("Dungeon Masters Guide Magic Items.md".into(), "## Moon Ring\nRing\nRarity: Rare\n\nGlows at night.\n".into()),
            ("House Rules.txt".into(), "Weather\nRain falls every evening.\n".into()),
        ];
        let records = parse_files(&files);
        assert_eq!(records.len(), 4);
        assert_eq!(records[0].kind, "spell");
        assert_eq!(records[0].source_label, "PHB 2024");
        assert_eq!(records[1].data["hp"], 18);
        assert_eq!(records[1].data["actions"][0]["name"], "Grasp");
        assert_eq!(records[2].gear_subfolder(), Some("Magic Items"));
        assert_eq!(records[3].kind, "book");
    }
}
