//! In-world campaign calendar stored in a Markdown note.

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::Datelike;
use serde::{Deserialize, Serialize};

use crate::files::re;

pub const CALENDAR_NOTE_PATH: &str = "Calendar/Calendar.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CalendarType {
    Gregorian,
    Harptos,
    Greyhawk,
    Custom,
}

impl CalendarType {
    pub const ALL: [Self; 4] = [Self::Gregorian, Self::Harptos, Self::Greyhawk, Self::Custom];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gregorian => "gregorian",
            Self::Harptos => "harptos",
            Self::Greyhawk => "greyhawk",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gregorian => "Gregorian",
            Self::Harptos => "Forgotten Realms",
            Self::Greyhawk => "Greyhawk",
            Self::Custom => "Custom",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Gregorian => "Earth year — 7-day week, 12 months, 24 hours",
            Self::Harptos => "12×30 days, five festivals, tendays, Shieldmeet every 4 years",
            Self::Greyhawk => "12×28 days, four festival weeks, 7 named weekdays",
            Self::Custom => "Your weekdays, month lengths, and hours in a day",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarUnit {
    pub name: String,
    pub days: i64,
    #[serde(default)]
    pub festival: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarLeap {
    pub every_years: f64,
    pub extra_unit_name: String,
    pub after_unit: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDefinition {
    #[serde(rename = "type")]
    pub kind: CalendarType,
    pub era: String,
    pub weekdays: Vec<String>,
    pub units: Vec<CalendarUnit>,
    pub hours_per_day: i64,
    pub dawn_hour: i64,
    pub dusk_hour: i64,
    #[serde(default)]
    pub leap: Option<CalendarLeap>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInstant {
    pub year: i64,
    pub unit_index: i64,
    pub day: i64,
    pub hour: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CampaignCalendar {
    pub definition: CalendarDefinition,
    pub now: CalendarInstant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarLight {
    Dawn,
    Day,
    Dusk,
    Night,
}

impl CalendarLight {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dawn => "Dawn",
            Self::Day => "Day",
            Self::Dusk => "Dusk",
            Self::Night => "Night",
        }
    }
}

/// The only calendar information sent to players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerCalendarMark {
    Sunrise,
    Morning,
    Afternoon,
    Sunset,
    Night,
}

impl PlayerCalendarMark {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sunrise => "Sunrise",
            Self::Morning => "Morning",
            Self::Afternoon => "Afternoon",
            Self::Sunset => "Sunset",
            Self::Night => "Night",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarReadout {
    pub date: String,
    pub time: String,
    pub light: CalendarLight,
    pub weekday: String,
    pub unit_name: String,
    pub festival: bool,
}

impl CalendarReadout {
    pub fn short_label(&self) -> String {
        [
            self.weekday.as_str(),
            self.date.as_str(),
            self.time.as_str(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }

    pub fn full_label(&self) -> String {
        format!("{} · {}", self.short_label(), self.light.label())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuickCondition {
    pub id: String,
    pub name: String,
    pub desc: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickSkill {
    pub id: String,
    pub name: String,
    pub ability: String,
    pub used_for: String,
}

#[derive(Debug, Deserialize)]
pub struct QuickData {
    pub presets: HashMap<String, CampaignCalendar>,
    pub conditions: HashMap<String, Vec<QuickCondition>>,
    pub skills: Vec<QuickSkill>,
}

pub fn quick_data() -> &'static QuickData {
    static DATA: OnceLock<QuickData> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/calendar.json")).expect("bundled calendar data")
    })
}

pub fn preset(kind: CalendarType) -> CampaignCalendar {
    let mut calendar = quick_data().presets[kind.as_str()].clone();
    if kind == CalendarType::Gregorian {
        let today = chrono::Local::now();
        calendar.now = CalendarInstant {
            year: today.year() as i64,
            unit_index: today.month0() as i64,
            day: today.day() as i64,
            hour: 9,
        };
    }
    calendar
}

fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

pub fn clamp_hours_per_day(value: f64) -> i64 {
    if !value.is_finite() {
        return 24;
    }
    js_round(value).clamp(4.0, 48.0) as i64
}

pub fn clamp_hour(hour: f64, hours_per_day: i64) -> i64 {
    let span = hours_per_day.clamp(4, 48);
    if !hour.is_finite() {
        return 0;
    }
    js_round(hour).rem_euclid(span as f64) as i64
}

pub fn fold_name(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['\'', '’'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_gregorian_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn leap_applies(definition: &CalendarDefinition, year: i64) -> Option<&CalendarLeap> {
    let leap = definition.leap.as_ref()?;
    if leap.every_years < 1.0 {
        return None;
    }
    if (year as f64).rem_euclid(leap.every_years) != 0.0 {
        return None;
    }
    Some(leap)
}

pub fn units_for_year(definition: &CalendarDefinition, year: i64) -> Vec<CalendarUnit> {
    let mut units = definition.units.clone();
    if definition.kind == CalendarType::Gregorian {
        const DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (index, unit) in units.iter_mut().enumerate() {
            unit.days = if index == 1 && is_gregorian_leap(year) {
                29
            } else {
                DAYS.get(index).copied().unwrap_or(30)
            };
        }
        return units;
    }
    let Some(leap) = leap_applies(definition, year) else {
        return units;
    };
    let after = units
        .iter()
        .position(|u| fold_name(&u.name) == fold_name(&leap.after_unit));
    if let Some(after) = after {
        if !units
            .iter()
            .any(|u| fold_name(&u.name) == fold_name(&leap.extra_unit_name))
        {
            units.insert(
                after + 1,
                CalendarUnit {
                    name: leap.extra_unit_name.clone(),
                    days: 1,
                    festival: true,
                },
            );
        }
    }
    units
}

pub fn year_length(definition: &CalendarDefinition, year: i64) -> i64 {
    units_for_year(definition, year)
        .iter()
        .fold(0i64, |sum, u| sum.saturating_add(u.days))
}

fn unit_at(units: &[CalendarUnit], index: i64) -> Option<&CalendarUnit> {
    usize::try_from(index).ok().and_then(|i| units.get(i))
}

pub fn normalize(definition: &CalendarDefinition, instant: CalendarInstant) -> CalendarInstant {
    let mut next = instant;
    next.hour = instant
        .hour
        .rem_euclid(definition.hours_per_day.clamp(4, 48));
    let mut units = units_for_year(definition, next.year);
    if units.is_empty() {
        next.unit_index = 0;
        next.day = 1;
        return next;
    }
    while next.unit_index < 0 {
        next.year = next.year.saturating_sub(1);
        units = units_for_year(definition, next.year);
        next.unit_index += units.len() as i64;
    }
    while next.unit_index >= units.len() as i64 {
        next.unit_index -= units.len() as i64;
        next.year = next.year.saturating_add(1);
        units = units_for_year(definition, next.year);
    }
    let days = unit_at(&units, next.unit_index)
        .map(|u| u.days)
        .unwrap_or(1);
    next.day = next.day.max(1).min(days);
    next
}

pub fn add_days(
    definition: &CalendarDefinition,
    instant: CalendarInstant,
    days: i64,
) -> CalendarInstant {
    let mut next = normalize(definition, instant);
    if days == 0 || definition.units.is_empty() {
        return next;
    }
    let mut remaining = days;
    while remaining != 0 {
        let mut units = units_for_year(definition, next.year);
        let length = unit_at(&units, next.unit_index)
            .map(|u| u.days.max(1))
            .unwrap_or(1);
        // Skip whole stretches within the current month.
        if remaining > 0 {
            let left = (length - next.day).max(0);
            if remaining <= left {
                next.day += remaining;
                break;
            }
            remaining -= left + 1;
            next.unit_index += 1;
            next.day = 1;
            if next.unit_index >= units.len() as i64 {
                next.year = next.year.saturating_add(1);
                next.unit_index = 0;
            }
        } else {
            let left = (next.day - 1).max(0);
            if remaining.unsigned_abs() <= left as u64 {
                next.day += remaining;
                break;
            }
            remaining += left + 1;
            next.unit_index -= 1;
            if next.unit_index < 0 {
                next.year = next.year.saturating_sub(1);
                units = units_for_year(definition, next.year);
                next.unit_index = units.len() as i64 - 1;
            }
            next.day = unit_at(&units, next.unit_index)
                .map(|u| u.days)
                .unwrap_or(1);
        }
    }
    normalize(definition, next)
}

pub fn add_hours(
    definition: &CalendarDefinition,
    instant: CalendarInstant,
    hours: i64,
) -> CalendarInstant {
    let span = definition.hours_per_day.clamp(4, 48);
    let start = normalize(definition, instant);
    if hours == 0 {
        return start;
    }
    let total = start.hour as i128 + hours as i128;
    let days = total.div_euclid(span as i128) as i64;
    let mut dated = add_days(definition, start, days);
    dated.hour = total.rem_euclid(span as i128) as i64;
    dated
}

/// Before dawn stays on this date; at or after dawn goes to tomorrow.
pub fn next_morning(definition: &CalendarDefinition, instant: CalendarInstant) -> CalendarInstant {
    let start = normalize(definition, instant);
    let dawn = definition
        .dawn_hour
        .rem_euclid(definition.hours_per_day.clamp(4, 48));
    let mut next = if start.hour < dawn {
        start
    } else {
        add_days(definition, start, 1)
    };
    next.hour = dawn;
    next
}

pub fn light(definition: &CalendarDefinition, hour: i64) -> CalendarLight {
    let span = definition.hours_per_day.clamp(4, 48);
    let now = hour.rem_euclid(span);
    let dawn = definition.dawn_hour.rem_euclid(span);
    let dusk = definition.dusk_hour.rem_euclid(span);
    if now == dawn {
        CalendarLight::Dawn
    } else if now == dusk {
        CalendarLight::Dusk
    } else if dawn == dusk {
        CalendarLight::Day
    } else if dawn < dusk {
        if now > dawn && now < dusk {
            CalendarLight::Day
        } else {
            CalendarLight::Night
        }
    } else if now > dawn || now < dusk {
        CalendarLight::Day
    } else {
        CalendarLight::Night
    }
}

pub fn player_mark(
    definition: &CalendarDefinition,
    instant: CalendarInstant,
) -> PlayerCalendarMark {
    let now = normalize(definition, instant);
    match light(definition, now.hour) {
        CalendarLight::Dawn => PlayerCalendarMark::Sunrise,
        CalendarLight::Dusk => PlayerCalendarMark::Sunset,
        CalendarLight::Night => PlayerCalendarMark::Night,
        CalendarLight::Day => {
            if now.hour < definition.hours_per_day.clamp(4, 48) / 2 {
                PlayerCalendarMark::Morning
            } else {
                PlayerCalendarMark::Afternoon
            }
        }
    }
}

/// Count integers in [start, end) divisible by divisor.
fn count_multiples(start: i64, end: i64, divisor: i64) -> i128 {
    let before = |x: i64| (x as i128 - 1).div_euclid(divisor as i128) + 1;
    before(end) - before(start)
}

fn days_between_years(definition: &CalendarDefinition, start: i64, end: i64) -> i128 {
    let base: i128 = definition.units.iter().map(|u| u.days as i128).sum();
    let count = end as i128 - start as i128;
    if definition.kind == CalendarType::Gregorian {
        let common: i128 = (0..definition.units.len())
            .map(|i| {
                [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
                    .get(i)
                    .copied()
                    .unwrap_or(30) as i128
            })
            .sum();
        let leaps = if definition.units.len() > 1 {
            count_multiples(start, end, 4) - count_multiples(start, end, 100)
                + count_multiples(start, end, 400)
        } else {
            0
        };
        return common * count + leaps;
    }
    let mut total = base * count;
    if let Some(leap) = &definition.leap {
        let inserts = leap.every_years >= 1.0
            && definition
                .units
                .iter()
                .any(|u| fold_name(&u.name) == fold_name(&leap.after_unit))
            && !definition
                .units
                .iter()
                .any(|u| fold_name(&u.name) == fold_name(&leap.extra_unit_name));
        if inserts {
            if leap.every_years.fract() == 0.0 && leap.every_years < i64::MAX as f64 {
                total += count_multiples(start, end, leap.every_years as i64);
            } else {
                // A fractional interval can only match integers when the year is
                // a multiple of the numerator of that fraction.
                let period = fractional_period(leap.every_years);
                if let Some(period) = period {
                    total += count_multiples(start, end, period);
                } else {
                    for year in start..end {
                        if leap_applies(definition, year).is_some() {
                            total += 1;
                        }
                    }
                }
            }
        }
    }
    total
}

fn fractional_period(value: f64) -> Option<i64> {
    // Find a small integer number of leap intervals that is a whole number of years.
    for n in 1..=1024 {
        let years = value * n as f64;
        if years.fract() == 0.0 && years < 1e15 {
            return Some(years as i64);
        }
    }
    None
}

fn proleptic_days(year: i64) -> i128 {
    let (start, end, sign) = if year >= 1 {
        (1, year, 1)
    } else {
        (year, 1, -1)
    };
    let leaps = count_multiples(start, end, 4) - count_multiples(start, end, 100)
        + count_multiples(start, end, 400);
    sign * (365 * (end as i128 - start as i128) + leaps)
}

fn weekday_index(definition: &CalendarDefinition, instant: CalendarInstant) -> Option<usize> {
    let week = definition.weekdays.len() as i128;
    if week == 0 {
        return None;
    }
    let units = units_for_year(definition, instant.year);
    if definition.kind == CalendarType::Gregorian
        && unit_at(&units, instant.unit_index).is_some()
        && (-271_000..=275_000).contains(&instant.year)
    {
        // Electron uses Date.UTC, which maps years 0 through 99 to 1900 through 1999.
        let year = if (0..100).contains(&instant.year) {
            instant.year + 1900
        } else {
            instant.year
        };
        let months = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        let mut day = proleptic_days(year) + instant.day as i128 - 1;
        for i in 0..instant.unit_index.max(0) as usize {
            day += if i == 1 && is_gregorian_leap(year) {
                29
            } else {
                months.get(i).copied().unwrap_or(30) as i128
            };
        }
        // 1 January of year 1 was a Monday.
        return Some((day + 1).rem_euclid(7) as usize);
    }
    let mut days = if instant.year >= 1 {
        days_between_years(definition, 1, instant.year)
    } else {
        -days_between_years(definition, instant.year, 1)
    };
    for i in 0..instant.unit_index.max(0) {
        days += unit_at(&units, i).map(|u| u.days as i128).unwrap_or(0);
    }
    days += instant.day as i128 - 1;
    Some(days.rem_euclid(week) as usize)
}

fn ordinal(n: i64) -> String {
    let suffix = if (11..=13).contains(&(n % 100)) {
        "th"
    } else {
        match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

pub fn format_hour(hour: i64, hours_per_day: i64) -> String {
    let span = hours_per_day.clamp(4, 48);
    let h = hour.rem_euclid(span);
    if span == 24 {
        let period = if h < 12 { "am" } else { "pm" };
        let twelve = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{twelve}{period}")
    } else {
        format!("Hour {}/{}", h + 1, span)
    }
}

pub fn format(definition: &CalendarDefinition, instant: CalendarInstant) -> CalendarReadout {
    let now = normalize(definition, instant);
    let units = units_for_year(definition, now.year);
    let unknown = CalendarUnit {
        name: "Unknown".into(),
        days: 1,
        festival: false,
    };
    let unit = unit_at(&units, now.unit_index).unwrap_or(&unknown);
    let weekday = weekday_index(definition, now)
        .and_then(|i| definition.weekdays.get(i))
        .filter(|w| !w.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            if definition.kind == CalendarType::Harptos && !unit.festival {
                let which = ((now.day + 9) / 10).clamp(1, 3);
                format!("{} tenday", ordinal(which))
            } else {
                String::new()
            }
        });
    let mut date = if unit.festival {
        format!("{} {}", unit.name, now.year)
    } else {
        format!("{} {} {}", now.day, unit.name, now.year)
    };
    if !definition.era.is_empty() {
        date.push(' ');
        date.push_str(&definition.era);
    }
    CalendarReadout {
        date: date.trim().to_string(),
        time: format_hour(now.hour, definition.hours_per_day),
        light: light(definition, now.hour),
        weekday,
        unit_name: unit.name.clone(),
        festival: unit.festival,
    }
}

pub fn find_unit_index(definition: &CalendarDefinition, year: i64, name: &str) -> i64 {
    let folded = fold_name(name);
    if folded.is_empty() {
        return 0;
    }
    units_for_year(definition, year)
        .iter()
        .position(|u| fold_name(&u.name) == folded)
        .unwrap_or(0) as i64
}

pub fn parse_type(raw: &str) -> Option<CalendarType> {
    let lower = raw.to_lowercase();
    let folded = re(r"[_-]+").replace_all(&lower, " ");
    match folded.trim() {
        "gregorian" | "earth" | "modern" => Some(CalendarType::Gregorian),
        "harptos" | "realms" | "forgotten realms" | "faerun" => Some(CalendarType::Harptos),
        "greyhawk" | "flanaess" | "oerth" => Some(CalendarType::Greyhawk),
        "custom" | "homebrew" => Some(CalendarType::Custom),
        _ => None,
    }
}

fn parse_number(raw: Option<&String>, fallback: f64) -> f64 {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else {
        return fallback;
    };
    let text = raw.trim();
    if text.is_empty() {
        return 0.0;
    }
    let lower = text.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(digits) = lower.strip_prefix(prefix) {
            if digits.is_empty() {
                return fallback;
            }
            let mut value = 0.0;
            for c in digits.chars() {
                match c.to_digit(radix) {
                    Some(d) => value = value * radix as f64 + d as f64,
                    None => return fallback,
                }
            }
            return if value.is_finite() { value } else { fallback };
        }
    }
    if !re(r"^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$").is_match(text) {
        return fallback;
    }
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .unwrap_or(fallback)
}

pub fn parse_list(raw: &str) -> Vec<String> {
    raw.split([',', ';', '|'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn parse_block(body: &str) -> CampaignCalendar {
    let kind = re(r"(?im)^(?:type|kind|calendar)\s*:\s*(.+)$")
        .captures(body)
        .and_then(|c| parse_type(&c[1]))
        .unwrap_or(CalendarType::Custom);
    let base = preset(kind);
    let mut fields: HashMap<String, String> = HashMap::new();
    let mut custom_units = Vec::new();
    let unit_re = re(r"(?i)^\s*-\s*(.+?)\s*:\s*([0-9]+)\s*(festival|fest|intercalary)?\s*$");
    let field_re = re(
        r"(?i)^(era|year|month|unit|day|hour|hoursPerDay|hours|dawn|dusk|weekdays|leapEvery|leapDay|leapAfter)\s*:\s*(.+)$",
    );
    for line in body.replace('\r', "").split('\n') {
        if let Some(c) = unit_re.captures(line) {
            custom_units.push(CalendarUnit {
                name: c[1].trim().to_string(),
                days: c[2].parse::<i64>().unwrap_or(i64::MAX / 1024).max(1),
                festival: c.get(3).is_some(),
            });
            continue;
        }
        if let Some(c) = field_re.captures(line.trim()) {
            fields.insert(c[1].to_lowercase(), c[2].trim().to_string());
        }
    }
    let nonempty = |key: &str| fields.get(key).filter(|v| !v.is_empty());
    let hours_per_day = clamp_hours_per_day(parse_number(
        fields.get("hoursperday").or_else(|| fields.get("hours")),
        base.definition.hours_per_day as f64,
    ));
    let weekdays = nonempty("weekdays")
        .map(|v| parse_list(v))
        .unwrap_or_else(|| base.definition.weekdays.clone());
    let units = if custom_units.is_empty() {
        base.definition.units.clone()
    } else {
        custom_units
    };
    let base_leap = base.definition.leap.as_ref();
    let leap = if nonempty("leapevery").is_some() || nonempty("leapday").is_some() {
        Some(CalendarLeap {
            every_years: parse_number(
                fields.get("leapevery"),
                base_leap.map(|l| l.every_years).unwrap_or(4.0),
            )
            .max(1.0),
            extra_unit_name: fields
                .get("leapday")
                .cloned()
                .or_else(|| base_leap.map(|l| l.extra_unit_name.clone()))
                .unwrap_or_else(|| "Leap day".into()),
            after_unit: fields
                .get("leapafter")
                .cloned()
                .or_else(|| base_leap.map(|l| l.after_unit.clone()))
                .unwrap_or_else(|| units.first().map(|u| u.name.clone()).unwrap_or_default()),
        })
    } else {
        base.definition.leap.clone()
    };
    let definition = CalendarDefinition {
        kind,
        era: fields
            .get("era")
            .cloned()
            .unwrap_or_else(|| base.definition.era.clone()),
        weekdays,
        units,
        hours_per_day,
        dawn_hour: clamp_hour(
            parse_number(fields.get("dawn"), base.definition.dawn_hour as f64),
            hours_per_day,
        ),
        dusk_hour: clamp_hour(
            parse_number(fields.get("dusk"), base.definition.dusk_hour as f64),
            hours_per_day,
        ),
        leap,
    };
    let year = parse_number(fields.get("year"), base.now.year as f64).trunc() as i64;
    let unit_name = fields.get("month").or_else(|| fields.get("unit"));
    let unit_index = match unit_name.filter(|n| !n.is_empty()) {
        Some(name) => find_unit_index(&definition, year, name),
        None => base.now.unit_index,
    };
    let now = normalize(
        &definition,
        CalendarInstant {
            year,
            unit_index,
            day: parse_number(fields.get("day"), base.now.day as f64).trunc() as i64,
            hour: clamp_hour(
                parse_number(fields.get("hour"), base.now.hour as f64),
                hours_per_day,
            ),
        },
    );
    CampaignCalendar { definition, now }
}

fn callout_kind(kind: &str) -> String {
    let k = kind.to_lowercase();
    let groups: &[(&str, &[&str])] = &[
        (
            "readaloud",
            &["readaloud", "read-aloud", "read_aloud", "flavor"],
        ),
        ("gmonly", &["gmonly", "gm-only", "gm_only", "secret"]),
        ("crawl", &["crawl", "opening"]),
        ("legend", &["legend", "tale", "chronicle"]),
        ("gallery", &["gallery", "slides", "sequence"]),
        ("video", &["video", "clip", "film"]),
        ("phone", &["phone", "call", "incoming"]),
        ("hyperspace", &["hyperspace", "jump", "lightspeed"]),
        ("scene", &["scene", "beat"]),
        ("combat", &["combat", "encounter", "fight"]),
        ("party", &["party", "roster", "pcs"]),
        ("text", &["text", "body"]),
        ("abstract", &["abstract", "summary"]),
        ("links", &["links", "toc", "contents"]),
        ("treasure", &["treasure", "loot", "hoard"]),
        ("pc", &["pc", "player", "character"]),
        ("npc", &["npc"]),
        ("monster", &["monster", "creature", "bestiary"]),
        ("place", &["place", "location", "site"]),
        ("shop", &["shop", "inn", "store"]),
        ("faction", &["faction"]),
        ("gear", &["gear", "item", "equipment"]),
        ("spell", &["spell"]),
        ("infobox", &["infobox"]),
        ("calendar", &["calendar", "almanac", "datebook"]),
        (
            "simple",
            &[
                "tip", "warning", "example", "note", "danger", "success", "info",
            ],
        ),
    ];
    for (canonical, names) in groups {
        if names.contains(&k.as_str()) {
            return if *canonical == "simple" {
                k
            } else {
                (*canonical).to_string()
            };
        }
    }
    "other".into()
}

struct Close {
    kind: Option<String>,
}

fn parse_close(line: &str) -> Option<Close> {
    let c = re(r"(?i)^\s*\[!(?:/([a-z][a-z0-9_-]*)|end([a-z][a-z0-9_]*)?)\]\s*$").captures(line)?;
    Some(Close {
        kind: c
            .get(1)
            .or_else(|| c.get(2))
            .map(|m| m.as_str().to_lowercase()),
    })
}

fn parse_fence(line: &str) -> Option<(String, String)> {
    if parse_close(line).is_some() {
        return None;
    }
    let c = re(r"(?i)^\s*\[!([a-z][a-z0-9_-]*)\][+-]?\s*(.*)$").captures(line)?;
    let kind = c[1].to_lowercase();
    if kind.starts_with("end") {
        return None;
    }
    Some((kind, c[2].trim().to_string()))
}

fn parse_quote(line: &str) -> Option<(String, String)> {
    let c = re(r"(?i)^>\s*\[!([a-z][a-z0-9_-]*)\][+-]?\s*(.*)$").captures(line)?;
    Some((c[1].to_lowercase(), c[2].trim().to_string()))
}

fn close_matches(close: &Close, open: &str) -> bool {
    match &close.kind {
        None => true,
        Some(kind) => kind == open || callout_kind(kind) == callout_kind(open),
    }
}

fn is_calendar(kind: &str) -> bool {
    matches!(kind, "calendar" | "almanac" | "datebook")
}

fn strip_comments(markdown: &str) -> String {
    re(r"<!--[\s\S]*?-->")
        .replace_all(markdown, "")
        .replace('\r', "")
        .split('\n')
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Find the first top-level calendar callout and return its line range.
fn find_range(lines: &[&str]) -> Option<(usize, usize)> {
    find_range_closed(lines).map(|(from, to, _)| (from, to))
}

fn find_range_closed(lines: &[&str]) -> Option<(usize, usize, bool)> {
    let mut i = 0;
    while i < lines.len() {
        if let Some((kind, _)) = parse_fence(lines[i]) {
            let from = i;
            let mut stack = vec![kind.clone()];
            i += 1;
            while i < lines.len() {
                let line = lines[i];
                i += 1;
                if let Some(close) = parse_close(line) {
                    if stack.last().is_some_and(|top| close_matches(&close, top)) {
                        stack.pop();
                        if stack.is_empty() {
                            break;
                        }
                    }
                } else if let Some((nested, _)) = parse_fence(line) {
                    stack.push(nested);
                }
            }
            if is_calendar(&kind) {
                return Some((from, i, stack.is_empty()));
            }
            continue;
        }
        if let Some((kind, _)) = parse_quote(lines[i]) {
            let from = i;
            i += 1;
            while i < lines.len() && lines[i].starts_with('>') {
                i += 1;
            }
            if is_calendar(&kind) {
                return Some((from, i, false));
            }
            continue;
        }
        i += 1;
    }
    None
}

struct CalendarBlock {
    body: String,
    title: String,
}

fn extract(markdown: &str) -> Option<CalendarBlock> {
    let stripped = strip_comments(markdown);
    let lines: Vec<&str> = stripped.split('\n').collect();
    let (from, to, closed) = find_range_closed(&lines)?;
    let (title, body) = if let Some((_, title)) = parse_fence(lines[from]) {
        let end = if closed { to - 1 } else { to };
        (title, lines[from + 1..end].join("\n"))
    } else {
        let (_, title) = parse_quote(lines[from])?;
        let body = lines[from + 1..to]
            .iter()
            .map(|line| {
                let rest = &line[1..];
                match rest.chars().next() {
                    Some(c) if c.is_whitespace() => &rest[c.len_utf8()..],
                    _ => rest,
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        (title, body)
    };
    Some(CalendarBlock {
        body: body.trim_matches('\n').to_string(),
        title,
    })
}

pub fn parse_note(markdown: &str) -> Option<CampaignCalendar> {
    extract(markdown).map(|block| parse_block(&block.body))
}

pub fn serialize(definition: &CalendarDefinition, now: CalendarInstant) -> String {
    let instant = normalize(definition, now);
    let units = units_for_year(definition, instant.year);
    let month = unit_at(&units, instant.unit_index)
        .or_else(|| definition.units.first())
        .map(|u| u.name.as_str())
        .unwrap_or("Month");
    let mut lines = vec![
        format!("type: {}", definition.kind.as_str()),
        if definition.era.is_empty() {
            "era:".to_string()
        } else {
            format!("era: {}", definition.era)
        },
        format!("year: {}", instant.year),
        format!("month: {month}"),
        format!("day: {}", instant.day),
        format!("hour: {}", instant.hour),
        format!("hoursPerDay: {}", definition.hours_per_day.clamp(4, 48)),
        format!("dawn: {}", definition.dawn_hour),
        format!("dusk: {}", definition.dusk_hour),
    ];
    if !definition.weekdays.is_empty() {
        lines.push(format!("weekdays: {}", definition.weekdays.join(", ")));
    }
    if let Some(leap) = &definition.leap {
        lines.push(format!("leapEvery: {}", leap.every_years));
        lines.push(format!("leapDay: {}", leap.extra_unit_name));
        lines.push(format!("leapAfter: {}", leap.after_unit));
    }
    lines.push("months:".into());
    for unit in &definition.units {
        lines.push(format!(
            "- {}: {}{}",
            unit.name,
            unit.days,
            if unit.festival { " festival" } else { "" }
        ));
    }
    lines.join("\n")
}

fn fence(title: &str, body: &str) -> String {
    let head = if title.trim().is_empty() {
        "[!calendar]".to_string()
    } else {
        format!("[!calendar] {}", title.trim())
    };
    format!("{head}\n{body}\n[!/calendar]")
}

pub fn write_into_note(
    markdown: &str,
    definition: &CalendarDefinition,
    now: CalendarInstant,
) -> String {
    let body = serialize(definition, now);
    if let Some(existing) = extract(markdown) {
        let replacement = fence(&existing.title, &body);
        let normalized = markdown.replace('\r', "");
        let lines: Vec<&str> = normalized.split('\n').collect();
        let Some((from, to)) = find_range(&lines) else {
            return markdown.to_string();
        };
        let mut out: Vec<&str> = lines[..from].to_vec();
        out.extend(replacement.split('\n'));
        out.extend_from_slice(&lines[to..]);
        let mut result = out.join("\n");
        if markdown.ends_with('\n') && !result.ends_with('\n') {
            result.push('\n');
        }
        return result;
    }
    let replacement = fence("", &body);
    let trimmed = markdown.trim_end();
    if trimmed.is_empty() {
        format!("{replacement}\n")
    } else {
        format!("{trimmed}\n\n{replacement}\n")
    }
}

pub fn note_template(definition: &CalendarDefinition, now: CalendarInstant) -> String {
    format!(
        "# Calendar\n\nThe live date sits on the session strip. Advance hours and days there. This note is the setup — type, months, weekdays, and how long a day is.\n\n{}\n",
        fence("", &serialize(definition, now))
    )
}

pub fn preferred_note_path(paths: &[String]) -> String {
    let notes: Vec<String> = paths.iter().map(|p| p.replace('\\', "/")).collect();
    if let Some(exact) = notes
        .iter()
        .find(|p| p.to_lowercase() == "calendar/calendar.md")
    {
        return exact.clone();
    }
    notes
        .into_iter()
        .find(|p| {
            let lower = p.to_lowercase();
            (lower.starts_with("calendar/") || lower.contains("/calendar/"))
                && (lower.ends_with(".md")
                    || lower.ends_with(".markdown")
                    || lower.ends_with(".txt"))
        })
        .unwrap_or_else(|| CALENDAR_NOTE_PATH.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i64, unit_index: i64, day: i64, hour: i64) -> CalendarInstant {
        CalendarInstant {
            year,
            unit_index,
            day,
            hour,
        }
    }

    #[test]
    fn gregorian_leap_days_and_year_boundaries() {
        let d = preset(CalendarType::Gregorian).definition;
        assert_eq!(units_for_year(&d, 2024)[1].days, 29);
        assert_eq!(units_for_year(&d, 2023)[1].days, 28);
        assert_eq!(units_for_year(&d, 1900)[1].days, 28);
        assert_eq!(units_for_year(&d, 2000)[1].days, 29);
        let leap = add_days(&d, at(2024, 1, 28, 9), 1);
        assert_eq!(leap, at(2024, 1, 29, 9));
        assert_eq!(add_days(&d, leap, 1), at(2024, 2, 1, 9));
        assert_eq!(add_days(&d, at(2023, 1, 28, 9), 1), at(2023, 2, 1, 9));
        assert_eq!(add_days(&d, at(2024, 11, 31, 9), 1), at(2025, 0, 1, 9));
        assert_eq!(add_days(&d, at(2025, 0, 1, 9), -1), at(2024, 11, 31, 9));
        assert_eq!(format(&d, at(2026, 11, 28, 9)).weekday, "Monday");
        assert_eq!(format(&d, at(1969, 11, 31, 9)).weekday, "Wednesday");
        assert_eq!(year_length(&d, 2024), 366);
    }

    #[test]
    fn hours_wrap_and_morning_goes_to_next_dawn() {
        let d = preset(CalendarType::Gregorian).definition;
        assert_eq!(add_hours(&d, at(2026, 0, 1, 23), 1), at(2026, 0, 2, 0));
        assert_eq!(add_hours(&d, at(2026, 0, 1, 0), -1), at(2025, 11, 31, 23));
        assert_eq!(add_hours(&d, at(2026, 0, 1, 0), -49), at(2025, 11, 29, 23));
        assert_eq!(add_days(&d, at(2026, 5, 6, 14), 1), at(2026, 5, 7, 14));
        assert_eq!(next_morning(&d, at(2026, 0, 1, 9)), at(2026, 0, 2, 6));
        assert_eq!(next_morning(&d, at(2026, 0, 1, 2)), at(2026, 0, 1, 6));
        assert_eq!(next_morning(&d, at(2026, 0, 1, 6)), at(2026, 0, 2, 6));
        assert_eq!(format_hour(0, 24), "12am");
        assert_eq!(format_hour(12, 24), "12pm");
        assert_eq!(format_hour(14, 24), "2pm");
    }

    #[test]
    fn light_and_player_marks_follow_the_clock() {
        let mut d = preset(CalendarType::Gregorian).definition;
        use PlayerCalendarMark::*;
        for (hour, mark) in [
            (0, Night),
            (6, Sunrise),
            (9, Morning),
            (11, Morning),
            (12, Afternoon),
            (18, Sunset),
            (22, Night),
        ] {
            assert_eq!(player_mark(&d, at(2026, 0, 1, hour)), mark);
        }
        d.dawn_hour = 20;
        d.dusk_hour = 4;
        assert_eq!(light(&d, 22), CalendarLight::Day);
        assert_eq!(light(&d, 2), CalendarLight::Day);
        assert_eq!(light(&d, 10), CalendarLight::Night);
        d.dawn_hour = 6;
        d.dusk_hour = 6;
        assert_eq!(light(&d, 6), CalendarLight::Dawn);
        assert_eq!(light(&d, 10), CalendarLight::Day);
    }

    #[test]
    fn forgotten_realms_inserts_shieldmeet() {
        let c = preset(CalendarType::Harptos);
        let d = &c.definition;
        assert_eq!(year_length(d, 1491), 365);
        assert_eq!(year_length(d, 1492), 366);
        let midsummer = find_unit_index(d, 1492, "Midsummer");
        let shield = add_days(d, at(1492, midsummer, 1, 9), 1);
        assert_eq!(format(d, shield).date, "Shieldmeet 1492 DR");
        assert_eq!(format(d, add_days(d, shield, 1)).unit_name, "Eleasis");
        assert_eq!(format(d, add_days(d, shield, -1)).unit_name, "Midsummer");
        let common = add_days(d, at(1493, midsummer, 1, 9), 1);
        assert_eq!(format(d, common).unit_name, "Eleasis");
        assert_eq!(format(d, c.now).weekday, "1st tenday");
        assert_eq!(format(d, at(1492, 0, 21, 9)).weekday, "3rd tenday");
        let note = note_template(d, shield);
        assert_eq!(parse_note(&note).unwrap().now, shield);
    }

    #[test]
    fn greyhawk_and_custom_weekdays() {
        let g = preset(CalendarType::Greyhawk);
        assert_eq!(year_length(&g.definition, 576), 364);
        assert_eq!(g.definition.units.iter().filter(|u| u.festival).count(), 4);
        let read = format(&g.definition, g.now);
        assert_eq!(read.weekday, "Starday");
        assert_eq!(read.date, "1 Fireseek 576 CY");

        let c = preset(CalendarType::Custom);
        assert_eq!(c.definition.weekdays.len(), 8);
        assert_eq!(year_length(&c.definition, 412), 365);
        for kind in [CalendarType::Greyhawk, CalendarType::Custom] {
            let c = preset(kind);
            for year in [-5, -1, 0, 1, 2, 412] {
                let start = at(year, 0, 1, 9);
                let mut days = 0i64;
                if year >= 1 {
                    for y in 1..year {
                        days += year_length(&c.definition, y);
                    }
                } else {
                    for y in year..1 {
                        days -= year_length(&c.definition, y);
                    }
                }
                let expected = &c.definition.weekdays
                    [days.rem_euclid(c.definition.weekdays.len() as i64) as usize];
                assert_eq!(&format(&c.definition, start).weekday, expected);
            }
        }
    }

    #[test]
    fn all_presets_round_trip_through_notes() {
        for kind in CalendarType::ALL {
            let c = preset(kind);
            let note = note_template(&c.definition, c.now);
            assert!(note.starts_with("# Calendar\n"));
            assert_eq!(parse_note(&note).unwrap(), c);
        }
    }

    #[test]
    fn reads_custom_calendar_and_aliases() {
        for (alias, kind) in [
            ("Forgotten_Realms", CalendarType::Harptos),
            ("Flanaess", CalendarType::Greyhawk),
            ("earth", CalendarType::Gregorian),
            ("homebrew", CalendarType::Custom),
        ] {
            assert_eq!(parse_type(alias), Some(kind));
        }
        let c = parse_block(
            "type: custom\nera: AF\nyear: 412\nmonth: Highsun\nday: 12\nhour: 7\nhoursPerDay: 10\ndawn: 2\ndusk: 8\nweekdays: Moon; Tide | Ember\nmonths:\n- Seedmoon: 30\n- Thawmere: 28\n- Highsun: 30\n- Year-turn: 5 festival\nleapEvery: 3\nleapDay: Star\nleapAfter: Seedmoon",
        );
        assert_eq!(c.definition.hours_per_day, 10);
        assert_eq!(c.definition.weekdays, ["Moon", "Tide", "Ember"]);
        assert_eq!(c.definition.units[1].days, 28);
        assert_eq!(c.now, at(412, 2, 12, 7));
        assert_eq!(format(&c.definition, c.now).time, "Hour 8/10");
        assert_eq!(year_length(&c.definition, 411), 94);
        assert_eq!(year_length(&c.definition, 412), 93);
        assert_eq!(parse_block(&serialize(&c.definition, c.now)), c);
    }

    #[test]
    fn rewrites_only_the_calendar_block() {
        let c = preset(CalendarType::Custom);
        let start = "# Calendar\r\n\r\n<!-- keep this comment -->\r\n[!note]\r\nOther text\r\n[!/note]\r\n\r\n[!almanac] Millfire\r\ntype: custom\r\n[!/almanac]\r\n\r\nAfter.\r\n";
        let next = add_days(&c.definition, c.now, 1);
        let written = write_into_note(start, &c.definition, next);
        assert!(written.contains("<!-- keep this comment -->"));
        assert!(written.contains("[!note]\nOther text\n[!/note]"));
        assert!(written.contains("[!calendar] Millfire\n"));
        assert!(written.ends_with("[!/calendar]\n\nAfter.\n"));
        assert_eq!(parse_note(&written).unwrap().now, next);

        let quoted = "> [!datebook]\n> type: greyhawk\n> year: 600\n\nRest";
        let parsed = parse_note(quoted).unwrap();
        assert_eq!(parsed.definition.kind, CalendarType::Greyhawk);
        assert_eq!(parsed.now.year, 600);
        assert!(write_into_note(quoted, &parsed.definition, parsed.now).ends_with("\n\nRest"));

        let appended = write_into_note("Existing notes\n\n", &c.definition, c.now);
        assert!(appended.starts_with("Existing notes\n\n[!calendar]\n"));
        assert!(parse_note("No clock").is_none());
        assert!(parse_note("<!--\n[!calendar]\ntype: custom\n[!/calendar]\n-->").is_none());
    }

    #[test]
    fn normalizes_invalid_values_and_selects_notes() {
        let c = parse_block(
            "type: gregorian\nyear: 2023\nmonth: February\nday: 31\nhour: -1\nhoursPerDay: 99",
        );
        assert_eq!(c.definition.hours_per_day, 48);
        assert_eq!(c.now.day, 28);
        assert_eq!(c.now.hour, 47);
        let paths = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            preferred_note_path(&paths(&["Calendar/Other.md", "calendar/calendar.md"])),
            "calendar/calendar.md"
        );
        assert_eq!(
            preferred_note_path(&paths(&["Calendar/map.png", "Calendar/Other.txt"])),
            "Calendar/Other.txt"
        );
        assert_eq!(preferred_note_path(&[]), CALENDAR_NOTE_PATH);
        let sample = include_str!("../../../../examples/greystead/Calendar/Calendar.md");
        assert_eq!(parse_note(sample).unwrap().now, at(412, 0, 1, 9));
    }
}
