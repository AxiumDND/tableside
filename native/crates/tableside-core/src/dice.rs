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
    if bonus == 0 && stripped.chars().all(|c| c.is_ascii_digit() || c == '-') && !stripped.is_empty()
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
}
