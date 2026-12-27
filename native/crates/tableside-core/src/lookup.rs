use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct LookupHit {
    pub kind: String,
    pub name: String,
    pub detail: String,
    pub text: String,
}

#[derive(Debug, Deserialize)]
struct Named {
    name: Option<String>,
    kind: Option<String>,
    desc: Option<String>,
    level: Option<serde_json::Value>,
    school: Option<String>,
    cr: Option<serde_json::Value>,
    ac: Option<serde_json::Value>,
    hp: Option<serde_json::Value>,
}

pub fn load_srd(dir: &Path) -> Vec<LookupHit> {
    let mut hits = Vec::new();
    for (file, fallback_kind) in [
        ("monsters.json", "monster"),
        ("spells.json", "spell"),
        ("conditions.json", "condition"),
        ("weapons.json", "weapon"),
        ("items.json", "item"),
        ("rules.json", "rule"),
    ] {
        let Ok(raw) = fs::read_to_string(dir.join(file)) else {
            continue;
        };
        let Ok(rows) = serde_json::from_str::<Vec<Named>>(&raw) else {
            continue;
        };
        for row in rows {
            let Some(name) = row.name.filter(|n| !n.is_empty()) else {
                continue;
            };
            let kind = row.kind.unwrap_or_else(|| fallback_kind.to_string());
            let mut bits = Vec::new();
            if let Some(level) = row.level {
                bits.push(format!("level {level}"));
            }
            if let Some(school) = row.school {
                bits.push(school);
            }
            if let Some(cr) = row.cr {
                bits.push(format!("CR {cr}"));
            }
            if let Some(ac) = row.ac {
                bits.push(format!("AC {ac}"));
            }
            if let Some(hp) = row.hp {
                bits.push(format!("HP {hp}"));
            }
            let text = row.desc.unwrap_or_default();
            if !text.is_empty() {
                bits.push(text.chars().take(180).collect());
            }
            hits.push(LookupHit {
                kind,
                name,
                detail: bits.join(" · "),
                text,
            });
        }
    }
    hits
}

pub fn search<'a>(hits: &'a [LookupHit], query: &str, kind: Option<&str>) -> Vec<&'a LookupHit> {
    let q = query.trim().to_ascii_lowercase();
    hits.iter()
        .filter(|hit| kind.map(|k| hit.kind == k).unwrap_or(true))
        .filter(|hit| q.is_empty() || hit.name.to_ascii_lowercase().contains(&q) || hit.detail.to_ascii_lowercase().contains(&q))
        .take(80)
        .collect()
}
