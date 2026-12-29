use rand::Rng;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiceResult {
    pub expr: String,
    pub total: i32,
    pub detail: String,
    pub faces: Vec<(u32, i32)>,
}

pub fn roll_expr(expr: &str) -> DiceResult {
    let cleaned: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let re = Regex::new(r"([+-]?)(\d*)d(\d+)").unwrap();
    let mut faces = Vec::new();
    let mut dice_sum = 0;
    let mut dice_count = 0;
    for caps in re.captures_iter(&cleaned) {
        let sign = if caps.get(1).map(|m| m.as_str()) == Some("-") {
            -1
        } else {
            1
        };
        let count = caps
            .get(2)
            .map(|m| m.as_str())
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .max(1);
        let sides = caps
            .get(3)
            .and_then(|m| m.as_str().parse::<u32>().ok())
            .unwrap_or(1)
            .max(1);
        let n = count.min(40u32.saturating_sub(dice_count));
        for _ in 0..n {
            let face = roll_die(sides) as i32 * sign;
            dice_sum += face;
            faces.push((sides, face));
        }
        dice_count += n;
    }
    let stripped = re.replace_all(&cleaned, "");
    let mut bonus = 0;
    let bonus_re = Regex::new(r"[+-]\d+").unwrap();
    for m in bonus_re.find_iter(&stripped) {
        bonus += m.as_str().parse::<i32>().unwrap_or(0);
    }
    if bonus == 0
        && stripped.chars().all(|c| c.is_ascii_digit() || c == '-')
        && !stripped.is_empty()
    {
        bonus = stripped.parse().unwrap_or(0);
    }
    let total = dice_sum + bonus;
    let detail = if faces.is_empty() {
        format!("{total}")
    } else {
        let list = faces
            .iter()
            .map(|(_, face)| face.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        if bonus != 0 {
            format!("[{list}] {:+}", bonus)
        } else {
            format!("[{list}]")
        }
    };
    DiceResult {
        expr: expr.to_string(),
        total,
        detail,
        faces,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiceMode {
    #[default]
    Normal,
    Advantage,
    Disadvantage,
    Crit,
}

pub fn modifier(value: i32) -> String {
    format!("{value:+}")
}

pub fn d20_expr(bonus: i32) -> String {
    if bonus == 0 {
        "1d20".into()
    } else {
        format!("1d20{bonus:+}")
    }
}

/// Roll a user-entered expression, rejecting malformed input.
pub fn try_roll(expr: &str, mode: DiceMode) -> Result<DiceResult, String> {
    let cleaned: String = expr
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    let cleaned = cleaned.replace('−', "-");
    if cleaned.is_empty() {
        return Err("Enter a dice expression such as 2d6+3.".into());
    }
    let re = Regex::new(r"([+-]?)(\d*)(?:d(\d+))?").unwrap();
    let mut pos = 0;
    let mut terms: Vec<(i32, u32, Option<u32>)> = Vec::new();
    while pos < cleaned.len() {
        let caps = re.captures(&cleaned[pos..]).unwrap();
        let whole = caps.get(0).unwrap().as_str();
        if whole.is_empty() {
            return Err(format!("Invalid dice expression: {}", expr.trim()));
        }
        let sign_text = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if pos > 0 && sign_text.is_empty() {
            return Err(format!("Invalid dice expression: {}", expr.trim()));
        }
        let sign = if sign_text == "-" { -1 } else { 1 };
        let count_text = caps.get(2).map(|m| m.as_str()).unwrap_or("");
        if let Some(sides) = caps.get(3) {
            let count = if count_text.is_empty() {
                1
            } else {
                count_text
                    .parse::<u32>()
                    .map_err(|_| "Too many dice.".to_string())?
            };
            let sides = sides
                .as_str()
                .parse::<u32>()
                .map_err(|_| "Invalid die size.".to_string())?;
            if count == 0 || count > 40 {
                return Err("Roll between 1 and 40 dice.".into());
            }
            if !(1..=1000).contains(&sides) {
                return Err("Dice must have between 1 and 1000 sides.".into());
            }
            terms.push((sign, count, Some(sides)));
        } else {
            if count_text.is_empty() {
                return Err(format!("Invalid dice expression: {}", expr.trim()));
            }
            let value = count_text
                .parse::<u32>()
                .map_err(|_| "Modifier is too large.".to_string())?;
            if value > 100_000 {
                return Err("Modifier is too large.".into());
            }
            terms.push((sign, value, None));
        }
        pos += whole.len();
    }
    let total_dice: u32 = terms.iter().filter(|t| t.2.is_some()).map(|t| t.1).sum();
    if total_dice > 40 {
        return Err("Roll between 1 and 40 dice.".into());
    }

    let mut faces = Vec::new();
    let mut total = 0i32;
    let mut bonus = 0i32;
    let mut shown = String::new();
    let mut groups = Vec::new();
    let single_d20 = Regex::new(r"^1?d20(?:[+-]\d+)?$")
        .unwrap()
        .is_match(&cleaned);
    let advantage = single_d20 && matches!(mode, DiceMode::Advantage | DiceMode::Disadvantage);
    let mut kept = None;
    let mut used = 0u32;
    for (sign, count, sides) in terms {
        match sides {
            Some(sides) => {
                let mut count = count;
                if mode == DiceMode::Crit {
                    count = (count * 2).min(40u32.saturating_sub(used)).max(1);
                }
                if advantage {
                    count = 2;
                }
                used += count;
                let rolls: Vec<i32> = (0..count).map(|_| roll_die(sides) as i32 * sign).collect();
                if advantage {
                    let a = rolls[0];
                    let b = rolls[1];
                    let k = if mode == DiceMode::Advantage {
                        a.max(b)
                    } else {
                        a.min(b)
                    };
                    kept = Some(k);
                    total += k;
                } else {
                    total += rolls.iter().sum::<i32>();
                }
                faces.extend(rolls.iter().map(|r| (sides, *r)));
                groups.push(format!(
                    "{}[{}]",
                    if sign < 0 { "-" } else { "" },
                    rolls
                        .iter()
                        .map(|r| r.abs().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                if sign < 0 {
                    shown.push('-');
                } else if !shown.is_empty() {
                    shown.push('+');
                }
                shown.push_str(&format!("{count}d{sides}"));
            }
            None => {
                let value = sign * count as i32;
                bonus += value;
                if sign < 0 {
                    shown.push_str(&format!("-{count}"));
                } else if !shown.is_empty() {
                    shown.push_str(&format!("+{count}"));
                } else {
                    shown.push_str(&count.to_string());
                }
            }
        }
    }
    total += bonus;
    let mut detail = if groups.is_empty() {
        format!("{total}")
    } else {
        groups.join(" + ")
    };
    if let Some(k) = kept {
        detail.push_str(&format!(
            " ({}: keep {k})",
            if mode == DiceMode::Advantage {
                "advantage"
            } else {
                "disadvantage"
            }
        ));
    }
    if bonus != 0 && !groups.is_empty() {
        detail.push_str(&format!(" {bonus:+}"));
    }
    if mode != DiceMode::Crit && faces.len() > 0 {
        let natural = kept.or_else(|| {
            if faces.len() == 1 && faces[0].0 == 20 {
                Some(faces[0].1)
            } else {
                None
            }
        });
        match natural {
            Some(20) => detail.push_str(" · Crit success"),
            Some(1) => detail.push_str(" · Crit fail"),
            _ => {}
        }
    }
    Ok(DiceResult {
        expr: if mode == DiceMode::Crit {
            shown
        } else {
            expr.trim().to_string()
        },
        total,
        detail,
        faces,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetRoll {
    pub label: String,
    pub expr: String,
}

impl SheetRoll {
    pub fn is_damage(&self) -> bool {
        self.label.starts_with("Damage")
    }
}

/// Extract attack, damage, and saving throw rolls from a statblock action.
pub fn extract_rolls(text: &str) -> Vec<SheetRoll> {
    let mut found: Vec<SheetRoll> = Vec::new();
    let mut add = |label: String, expr: String| {
        let roll = SheetRoll { label, expr };
        if !found.contains(&roll) {
            found.push(roll);
        }
    };
    for pattern in [
        r"(?i)([+-]\d+)\s*to hit",
        r"(?i)Attack Roll:\s*([+-]\d+)",
        r"(?i)(?:Melee|Ranged)\s+(?:Weapon\s+)?Attack:\s*([+-]\d+)",
    ] {
        if let Some(c) = Regex::new(pattern).unwrap().captures(text) {
            add("To hit".into(), format!("1d20{}", &c[1]));
            break;
        }
    }
    let damage = Regex::new(r"(?i)(\d+)d(\d+)([+-]\d+)?").unwrap();
    let types = Regex::new(
        r"(?i)^\s*\)?\s*(Bludgeoning|Piercing|Slashing|Fire|Cold|Lightning|Acid|Poison|Psychic|Necrotic|Radiant|Force|Thunder)\b",
    )
    .unwrap();
    let mut damages = Vec::new();
    for c in damage.captures_iter(text) {
        let whole = c.get(0).unwrap();
        if (c[1] == *"1") && (c[2] == *"20") {
            continue;
        }
        let kind = types.captures(&text[whole.end()..]).map(|t| {
            let s = t[1].to_lowercase();
            let mut chars = s.chars();
            chars
                .next()
                .map(|f| f.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        });
        damages.push((whole.as_str().to_lowercase(), kind));
    }
    let n = damages.len();
    for (i, (expr, kind)) in damages.into_iter().enumerate() {
        let mut label = if n == 1 {
            "Damage".to_string()
        } else {
            format!("Damage {}", i + 1)
        };
        if let Some(kind) = kind {
            label.push_str(&format!(" ({kind})"));
        }
        add(label, expr);
    }
    if let Some(c) = Regex::new(r"(?i)DC\s+(\d+)").unwrap().captures(text) {
        add(format!("Save DC {}", &c[1]), "1d20".into());
    }
    found
}

fn roll_die(sides: u32) -> u32 {
    rand::rng().random_range(1..=sides.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_keep_requested_dice() {
        let result = roll_expr("2d6+3");
        assert_eq!(result.faces.len(), 2);
        assert!(result.total >= 5 && result.total <= 15);
    }

    #[test]
    fn supports_advantage_disadvantage_and_critical_damage() {
        for _ in 0..30 {
            let a = try_roll("1d20+3", DiceMode::Advantage).unwrap();
            assert_eq!(a.faces.len(), 2);
            assert_eq!(a.total, a.faces[0].1.max(a.faces[1].1) + 3);
            let d = try_roll("d20-1", DiceMode::Disadvantage).unwrap();
            assert_eq!(d.total, d.faces[0].1.min(d.faces[1].1) - 1);
            let c = try_roll("2D6+3", DiceMode::Crit).unwrap();
            assert_eq!(c.faces.len(), 4);
            assert!((7..=27).contains(&c.total));
        }
        assert_eq!(try_roll("3+2-1", DiceMode::Normal).unwrap().total, 4);
        let mixed = try_roll("1d6 + 1d4 - 2", DiceMode::Advantage).unwrap();
        assert_eq!(mixed.faces.len(), 2);
        for bad in ["", "hello", "2d6+", "0d6", "1d0", "50d6", "1d20abc"] {
            assert!(try_roll(bad, DiceMode::Normal).is_err(), "{bad}");
        }
    }

    #[test]
    fn extracts_attack_and_damage_rolls() {
        let rolls = extract_rolls("+4 to hit, reach 5 ft. Hit: 5 (1d6+2) piercing.");
        assert_eq!(rolls[0].expr, "1d20+4");
        assert_eq!(rolls[1].expr, "1d6+2");
        assert_eq!(rolls[1].label, "Damage (Piercing)");
    }
}
