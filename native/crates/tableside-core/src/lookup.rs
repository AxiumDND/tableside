//! System-specific rules lookup, filtering, and campaign note conversion.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::files::{bundled, find_resource_art, re};
use crate::layout::SystemId;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LookupRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub search_text: String,
    pub summary: String,
    pub data: Value,
    pub source: String,
    pub source_label: String,
    #[serde(skip)]
    pub(crate) index: String,
    #[serde(skip)]
    pub(crate) words: Vec<String>,
}

pub fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Array(a) => a
            .iter()
            .map(text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(o) => {
            if let Some(p) = o.get("property").filter(|p| p.is_object()) {
                text(&p["name"])
            } else {
                text(
                    o.get("name")
                        .or_else(|| o.get("desc"))
                        .unwrap_or(&Value::Null),
                )
            }
        }
    }
}

pub fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn words(value: &str) -> Vec<String> {
    value
        .split(|c: char| !c.is_alphanumeric() && c != '/')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub const ITEM_FIELDS: [&str; 16] = [
    "Damage",
    "Properties",
    "Mastery",
    "Armor Class",
    "Strength",
    "Stealth",
    "Don",
    "Ability",
    "Utilize",
    "Craft",
    "Variants",
    "Weight",
    "Cost",
    "Carrying Capacity",
    "Rarity",
    "Attunement",
];

pub const MONSTER_SECTIONS: [(&str, &str, &str); 6] = [
    ("traits", "Traits", "traits"),
    ("actions", "Actions", "actions"),
    ("bonusActions", "Bonus Actions", "bonus_actions"),
    ("reactions", "Reactions", "reactions"),
    ("legendary", "Legendary Actions", "legendary_actions"),
    ("lair", "Lair Actions", "lair_actions"),
];

impl LookupRecord {
    pub fn indexed(mut self) -> Self {
        self.index = fold(&format!(
            "{} {} {} {}",
            self.name, self.search_text, self.kind, self.summary
        ));
        let mut unique = HashSet::new();
        self.words = words(&self.index)
            .into_iter()
            .filter(|w| unique.insert(w.clone()))
            .collect();
        self
    }

    pub fn field(&self, key: &str) -> String {
        let value = self
            .data
            .get(key)
            .filter(|v| !v.is_null())
            .or_else(|| self.data.get(key.to_lowercase()))
            .unwrap_or(&Value::Null);
        let value = text(value);
        if value.contains("[object") {
            String::new()
        } else {
            value
        }
    }

    pub fn library_folder(&self) -> Option<&'static str> {
        match self.kind.as_str() {
            "monster" => Some("bestiary"),
            "spell" => Some("spells"),
            "weapon" | "gear" => Some("gear"),
            _ => None,
        }
    }

    fn is_magic(&self) -> bool {
        re(r"(?i)^(Wondrous Item|Potion|Ring|Rod|Staff|Wand|Scroll)\b")
            .is_match(&self.field("category"))
            || !self.field("Rarity").is_empty()
            || !self.field("Attunement").is_empty()
            || self.source_label.to_lowercase().contains("dmg items")
    }

    pub fn gear_subfolder(&self) -> Option<&'static str> {
        if self.library_folder() != Some("gear") {
            return None;
        }
        let category = self.field("category").to_lowercase();
        Some(if self.is_magic() {
            "Magic Items"
        } else if self.source == "axium"
            || category.contains("trade goods")
            || category.contains("temple goods")
        {
            "Trade Goods"
        } else if self.kind == "weapon" || category.contains("weapon") {
            "Weapons"
        } else if category.contains("armor")
            || category.contains("armour")
            || !self.field("Armor Class").is_empty()
        {
            "Armor"
        } else {
            "Equipment"
        })
    }

    pub fn matches_filter(&self, filter: &str) -> bool {
        if filter.is_empty() || filter == "all" {
            return true;
        }
        if let Some(source) = filter.strip_prefix("source:") {
            return self.source == source;
        }
        if let Some(topic) = filter.strip_prefix("topic:") {
            return self.field("topic") == topic;
        }
        let category = self.field("category");
        let shop = match filter {
            "trade" => Some("Trade Goods"),
            "temple" => Some("Temple Goods"),
            "armorer" => Some("Armorer Goods"),
            "arms" => Some("Weapon Goods"),
            "stables" => Some("Stable Goods"),
            "store" => Some("Store Goods"),
            "apothecary" => Some("Apothecary Goods"),
            "forge" => Some("Forge Goods"),
            "market" => Some("Market Goods"),
            _ => None,
        };
        if let Some(shop) = shop {
            return self.source == "axium" && category == shop;
        }
        match filter {
            "armor" => {
                let c = category.to_lowercase();
                self.kind == "gear"
                    && (c.contains("armor")
                        || c.contains("armour")
                        || !self.field("Armor Class").is_empty())
            }
            "magic" => self.kind == "gear" && self.is_magic(),
            other => self.kind == other,
        }
    }

    pub fn artwork(&self) -> Option<PathBuf> {
        match self.kind.as_str() {
            "monster" => find_resource_art("srd-portraits", &self.name),
            "spell" => {
                let school = self.field("school");
                if school.is_empty() {
                    None
                } else {
                    find_resource_art("srd-schools", &school)
                }
            }
            "weapon" | "gear" => find_resource_art("srd-items", &self.name),
            _ => None,
        }
    }

    pub fn markdown(&self) -> String {
        if self.kind == "monster" {
            return self.monster_markdown();
        }
        let mut body = Vec::new();
        let (kind, rows, tagline, image) = match self.kind.as_str() {
            "spell" => {
                let level = self.data["level"].as_i64().unwrap_or(0);
                let school = self.field("school");
                let classes = text(&self.data["classes"]);
                let classes = if classes.is_empty() {
                    String::new()
                } else {
                    format!("({classes})")
                };
                let tagline = if level == 0 {
                    join_nonempty(&[school.clone(), "Cantrip".into(), classes], " ")
                } else {
                    join_nonempty(&[format!("Level {level}"), school.clone(), classes], " ")
                };
                let pretty = |s: String| match s.as_str() {
                    "action" => "Action".to_string(),
                    "instantaneous" => "Instantaneous".to_string(),
                    _ => s,
                };
                let mut casting = pretty(self.field("castingTime"));
                if self.data["ritual"].as_bool() == Some(true)
                    && !casting.is_empty()
                    && !casting.to_lowercase().contains("ritual")
                {
                    casting.push_str(" (Ritual)");
                }
                let mut duration = pretty(self.field("duration"));
                if self.data["concentration"].as_bool() == Some(true)
                    && !duration.is_empty()
                    && !duration.to_lowercase().contains("concentration")
                {
                    duration.push_str(" (Concentration)");
                }
                let rows = vec![
                    ("Casting Time".to_string(), casting),
                    ("Range".to_string(), self.field("range")),
                    ("Components".to_string(), self.field("components")),
                    ("Duration".to_string(), duration),
                ];
                let image = if school.is_empty() {
                    String::new()
                } else {
                    format!("{school}.webp")
                };
                ("spell", rows, tagline, image)
            }
            "weapon" | "gear" => {
                let mut rows = Vec::new();
                for key in ITEM_FIELDS.iter().copied().chain(["Type"]) {
                    let value = self.field(key);
                    if !value.is_empty() {
                        rows.push((key.to_string(), value));
                    }
                }
                (
                    "gear",
                    rows,
                    self.field("category"),
                    format!("{}.webp", self.name),
                )
            }
            _ => ("note", Vec::new(), self.summary.clone(), String::new()),
        };
        if !image.is_empty() {
            body.push(format!("![[{image}]]"));
            body.push(String::new());
        }
        if !tagline.is_empty() {
            body.push(format!("### *{tagline}*"));
            body.push(String::new());
        }
        let rows: Vec<_> = rows.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        if !rows.is_empty() {
            body.push("| | |".into());
            body.push("|---|---|".into());
            for (label, value) in rows {
                body.push(format!("| **{label}** | {} |", value.replace('|', "\\|")));
            }
        }
        let mut out = format!(
            "# {}\n\n[!{kind}]\n{}\n[!/{kind}]\n",
            self.name,
            body.join("\n")
        );
        let desc = self.field("desc");
        if !desc.is_empty() {
            out.push_str(&format!("\n{desc}\n"));
        }
        let higher = self.field("higherLevel");
        if self.kind == "spell" && !higher.is_empty() {
            if higher.to_lowercase().contains("using a higher-level") {
                out.push_str(&format!("\n{higher}\n"));
            } else {
                out.push_str(&format!("\nUsing a Higher-Level Spell Slot. {higher}\n"));
            }
        }
        if !self.source_label.is_empty() {
            out.push_str(&format!(
                "\n*From {}. Edit this campaign copy.*\n",
                self.source_label
            ));
        }
        out
    }

    fn monster_markdown(&self) -> String {
        let or = |value: String, fallback: &str| {
            if value.is_empty() {
                fallback.to_string()
            } else {
                value
            }
        };
        let size = or(self.field("size"), "Medium");
        let mut kind = or(self.field("type"), "creature");
        if let Some(first) = kind.chars().next() {
            kind = first.to_lowercase().collect::<String>() + &kind[first.len_utf8()..];
        }
        let alignment = or(self.field("alignment"), "unaligned");
        let cr = or(self.field("cr"), "—");
        let layout = match self.source.as_str() {
            "pf2e" => "Basic PF2e Layout",
            "v5" => "Basic V5 Layout",
            _ => "Basic 5e Layout",
        };
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_default();
        let mut yaml = vec![
            format!("layout: {layout}"),
            format!("name: {}", quote(&self.name)),
            format!("size: {}", quote(&size)),
            format!("type: {}", quote(&kind)),
            format!("alignment: {}", quote(&alignment)),
        ];
        for (key, output) in [
            ("ac", "ac"),
            ("hp", "hp"),
            ("hitDice", "hit_dice"),
            ("speed", "speed"),
        ] {
            let value = self.field(key);
            if !value.is_empty() {
                if key == "speed" {
                    yaml.push(format!("{output}: {}", quote(&value)));
                } else {
                    yaml.push(format!("{output}: {value}"));
                }
            }
        }
        let stats = [
            "strength",
            "dexterity",
            "constitution",
            "intelligence",
            "wisdom",
            "charisma",
        ]
        .iter()
        .map(|a| self.data["scores"][*a].as_i64().unwrap_or(10).to_string())
        .collect::<Vec<_>>()
        .join(", ");
        yaml.push(format!("stats: [{stats}]"));
        let initiative = self.field("initiativeBonus");
        if !initiative.is_empty() {
            yaml.push(format!("initiative: {initiative}"));
        }
        for (key, output) in [("saves", "saves"), ("skills", "skillsaves")] {
            let value = self.field(key);
            if value.is_empty() {
                continue;
            }
            let pairs: Vec<(String, String)> = value
                .split(',')
                .filter_map(|part| {
                    let part = part.trim();
                    let (name, number) = part.rsplit_once(' ')?;
                    let number = number.trim_start_matches('+').parse::<i32>().ok()?;
                    Some((name.trim().to_lowercase(), number.to_string()))
                })
                .collect();
            if pairs.is_empty() {
                yaml.push(format!("{output}: {}", quote(&value)));
            } else {
                yaml.push(format!("{output}:"));
                for (name, number) in pairs {
                    yaml.push(format!("  - {name}: {number}"));
                }
            }
        }
        for (key, output) in [
            ("immunities", "damage_immunities"),
            ("resistances", "damage_resistances"),
            ("vulnerabilities", "damage_vulnerabilities"),
            ("conditionImmunities", "condition_immunities"),
            ("senses", "senses"),
            ("languages", "languages"),
        ] {
            let value = self.field(key);
            if !value.is_empty() {
                yaml.push(format!("{output}: {}", quote(&value)));
            }
        }
        yaml.push(format!("cr: {cr}"));
        for (key, _, output) in MONSTER_SECTIONS {
            if let Some(items) = self.data[key].as_array().filter(|a| !a.is_empty()) {
                yaml.push(format!("{output}:"));
                for item in items {
                    yaml.push(format!("  - name: {}", quote(&text(&item["name"]))));
                    yaml.push(format!("    desc: {}", quote(&text(&item["desc"]))));
                }
            }
        }
        let source = if self.source_label.is_empty() {
            "SRD 5.2"
        } else {
            &self.source_label
        };
        let mut out = format!(
            "# {name}\n\n[!monster]\n![[{name}.webp]]\n\n| | |\n|---|---|\n| **CR** | {cr} |\n| **Role** |  |\n| **Source** | {source} |\n[!/monster]\n\n```statblock\n{}\n```\n\n{size} {kind} · {alignment} · CR {cr}\n",
            yaml.join("\n"),
            name = self.name
        );
        let desc = self.field("desc");
        if !desc.is_empty() {
            out.push_str(&format!("\n{desc}\n"));
        }
        out.push_str("\n## Notes\n");
        out
    }
}

pub fn join_nonempty(parts: &[String], separator: &str) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(separator)
}

pub fn system_pack(system: SystemId) -> &'static Value {
    &bundled()["systems"][system.as_str()]
}

pub fn load_system(system: SystemId) -> Vec<LookupRecord> {
    let records: Vec<LookupRecord> =
        serde_json::from_value(system_pack(system)["records"].clone()).unwrap_or_default();
    let mut records = records;
    if system == SystemId::Dnd5e {
        if let Some(custom) = std::env::var_os("TABLESIDE_SRD").map(PathBuf::from) {
            if custom.join("monsters.json").is_file() {
                records = load_custom(&custom);
            }
        }
    }
    records.into_iter().map(LookupRecord::indexed).collect()
}

fn load_custom(dir: &Path) -> Vec<LookupRecord> {
    let mut out = Vec::new();
    for (file, kind) in [
        ("spells.json", "spell"),
        ("monsters.json", "monster"),
        ("conditions.json", "condition"),
        ("weapons.json", "weapon"),
        ("items.json", "gear"),
        ("rules.json", "rule"),
    ] {
        let Some(rows) = fs::read_to_string(dir.join(file))
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<Value>>(&raw).ok())
        else {
            continue;
        };
        for (i, mut row) in rows.into_iter().enumerate() {
            let name = text(&row["name"]);
            if name.is_empty() {
                continue;
            }
            for key in ["damage", "properties"] {
                if row.get(key).is_some() {
                    row[key] = json!(text(&row[key]));
                }
            }
            let summary = match kind {
                "spell" => join_nonempty(
                    &[
                        if row["level"].as_i64() == Some(0) {
                            "Cantrip".into()
                        } else {
                            format!("Level {}", text(&row["level"]))
                        },
                        text(&row["school"]),
                    ],
                    " · ",
                ),
                "monster" => join_nonempty(
                    &[
                        text(&row["size"]),
                        text(&row["type"]),
                        format!("CR {}", text(&row["cr"])),
                        format!("AC {}", text(&row["ac"])),
                        format!("HP {}", text(&row["hp"])),
                    ],
                    " · ",
                ),
                _ => join_nonempty(&[text(&row["category"]), text(&row["tags"])], " · "),
            };
            out.push(LookupRecord {
                id: format!("custom-{kind}-{i}"),
                search_text: row.to_string(),
                name,
                kind: kind.into(),
                summary,
                data: row,
                source: "srd".into(),
                source_label: "SRD 5.2.1".into(),
                ..Default::default()
            });
        }
    }
    out
}

/// Edit distance with an early exit, used for small typing errors.
fn within_distance(a: &[char], b: &[char], limit: usize) -> bool {
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut current = vec![i + 1; b.len() + 1];
        let mut best = current[0];
        for (j, cb) in b.iter().enumerate() {
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + usize::from(ca != cb));
            best = best.min(current[j + 1]);
        }
        if best > limit {
            return false;
        }
        previous = current;
    }
    previous[b.len()] <= limit
}

pub fn search<'a>(records: &'a [LookupRecord], query: &str, filter: &str) -> Vec<&'a LookupRecord> {
    let q = fold(query);
    if q.is_empty() {
        if filter.is_empty() || filter == "all" {
            let seed: Vec<_> = records
                .iter()
                .filter(|r| r.kind == "condition" || r.kind == "rule")
                .collect();
            let mut seed = group(seed);
            seed.truncate(12);
            return seed;
        }
        let mut seed: Vec<_> = records
            .iter()
            .filter(|r| r.matches_filter(filter))
            .collect();
        seed.sort_by_cached_key(|r| r.name.to_lowercase());
        return group(seed);
    }
    let terms = words(&q);
    let term_chars: Vec<Vec<char>> = terms.iter().map(|t| t.chars().collect()).collect();
    let mut scored: Vec<(i32, &LookupRecord)> = Vec::new();
    for record in records.iter().filter(|r| r.matches_filter(filter)) {
        let name = fold(&record.name);
        let mut score = 0;
        if name == q {
            score += 1000;
        } else if name.starts_with(&q) {
            score += 500;
        } else if name.contains(&q) {
            score += 300;
        }
        let mut matched = 0;
        for (term, chars) in terms.iter().zip(&term_chars) {
            if name.contains(term.as_str()) {
                score += 100;
                matched += 1;
            } else if record.index.contains(term.as_str()) {
                score += if record.kind == *term { 40 } else { 20 };
                matched += 1;
            } else if chars.len() >= 5 {
                let limit = (chars.len() as f32 * 0.2).round().max(1.0) as usize;
                if record.words.iter().any(|w| {
                    let w: Vec<char> = w.chars().collect();
                    within_distance(chars, &w, limit)
                }) {
                    score += 5;
                    matched += 1;
                }
            }
        }
        if score > 0 {
            // Prefer records matching every term, while retaining partial matches.
            if matched == terms.len() {
                score += 150;
            }
            scored.push((score, record));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    group(scored.into_iter().map(|(_, r)| r).collect())
}

fn group(records: Vec<&LookupRecord>) -> Vec<&LookupRecord> {
    let mut groups: Vec<Vec<&LookupRecord>> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    for record in records {
        let key = format!("{}:{}", record.kind, fold(&record.name));
        let source = |r: &LookupRecord| {
            if r.source.is_empty() {
                "srd".to_string()
            } else {
                r.source.clone()
            }
        };
        if let Some(&i) = positions.get(&key) {
            if !groups[i]
                .iter()
                .any(|r| r.id == record.id || source(r) == source(record))
            {
                groups[i].push(record);
            }
        } else {
            positions.insert(key, groups.len());
            groups.push(vec![record]);
        }
    }
    let mut out = Vec::new();
    for mut group in groups {
        group.sort_by(|a, b| {
            let rank = |r: &LookupRecord| {
                if r.source.is_empty() || r.source == "srd" {
                    0
                } else {
                    1
                }
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.source_label.cmp(&b.source_label))
        });
        out.extend(group);
    }
    out
}

pub fn extra_sources(records: &[LookupRecord]) -> Vec<(String, String, usize)> {
    let mut out: Vec<(String, String, usize)> = Vec::new();
    for record in records {
        if record.source.is_empty() {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|(id, _, _)| *id == record.source) {
            existing.2 += 1;
        } else {
            out.push((
                record.source.clone(),
                if record.source_label.is_empty() {
                    record.source.clone()
                } else {
                    record.source_label.clone()
                },
                1,
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_each_system_and_filters_results() {
        let dnd = load_system(SystemId::Dnd5e);
        assert!(dnd.len() > 1000);
        let hits = search(&dnd, "fireball", "spell");
        assert_eq!(hits[0].name, "Fireball");
        assert!(hits[0].markdown().contains("**Casting Time**"));
        let fuzzy = search(&dnd, "firebal", "spell");
        assert!(fuzzy.iter().any(|r| r.name == "Fireball"));
        let armor = search(&dnd, "", "armor");
        assert!(!armor.is_empty());
        assert!(armor.iter().any(|r| r.gear_subfolder() == Some("Armor")));
        let goblin = search(&dnd, "goblin warrior", "monster");
        assert!(goblin[0].markdown().contains("```statblock"));
        let pf = load_system(SystemId::Pf2e);
        assert!(!pf.is_empty() && pf.iter().all(|r| r.source == "pf2e"));
        let v5 = load_system(SystemId::V5);
        assert!(!search(&v5, "", "topic:hunger").is_empty());
    }
}
