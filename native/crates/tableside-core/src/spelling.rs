//! Offline English spelling for the note editor.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::OnceLock;

use crate::files::re;

struct Dictionary {
    words: HashSet<String>,
    lower: HashSet<String>,
}

fn apply(
    word: &str,
    prefix: bool,
    strip: &str,
    add: &str,
    condition: &regex::Regex,
) -> Option<String> {
    if !condition.is_match(word) {
        return None;
    }
    let strip = if strip == "0" { "" } else { strip };
    let add = if add == "0" { "" } else { add };
    if prefix {
        word.strip_prefix(strip).map(|rest| format!("{add}{rest}"))
    } else {
        word.strip_suffix(strip).map(|rest| format!("{rest}{add}"))
    }
}

fn dictionary() -> &'static Dictionary {
    static DICT: OnceLock<Dictionary> = OnceLock::new();
    DICT.get_or_init(|| {
        type Rule = (&'static str, &'static str, regex::Regex);
        let mut rules: HashMap<(&str, char), Vec<Rule>> = HashMap::new();
        for line in include_str!("../data/spelling/en_US.aff").lines() {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 5 && matches!(p[0], "PFX" | "SFX") {
                let Some(flag) = p[1].chars().next() else {
                    continue;
                };
                let pattern = if p[0] == "PFX" {
                    format!("^{}", p[4])
                } else {
                    format!("{}$", p[4])
                };
                if let Ok(regex) = regex::Regex::new(&pattern) {
                    rules
                        .entry((p[0], flag))
                        .or_default()
                        .push((p[2], p[3], regex));
                }
            }
        }
        let mut words = HashSet::new();
        for line in include_str!("../data/spelling/en_US.dic").lines().skip(1) {
            let (word, flags) = line.split_once('/').unwrap_or((line, ""));
            if word.is_empty() || flags.contains('c') {
                continue;
            }
            words.insert(word.to_string());
            let mut suffixed = Vec::new();
            for flag in flags.chars() {
                if let Some(list) = rules.get(&("SFX", flag)) {
                    for (strip, add, condition) in list {
                        if let Some(next) = apply(word, false, strip, add, condition) {
                            suffixed.push(next);
                        }
                    }
                }
            }
            for flag in flags.chars() {
                if let Some(list) = rules.get(&("PFX", flag)) {
                    for (strip, add, condition) in list {
                        for base in std::iter::once(word).chain(suffixed.iter().map(String::as_str))
                        {
                            if let Some(next) = apply(base, true, strip, add, condition) {
                                words.insert(next);
                            }
                        }
                    }
                }
            }
            words.extend(suffixed);
        }
        let lower = words.iter().map(|w| w.to_lowercase()).collect();
        Dictionary { words, lower }
    })
}

fn normalize(word: &str) -> String {
    word.replace('’', "'")
}

pub fn is_correct(word: &str, custom: &HashSet<String>) -> bool {
    let word = normalize(word);
    let lower = word.to_lowercase();
    if custom.contains(&lower) {
        return true;
    }
    let dict = dictionary();
    if dict.words.contains(&word) {
        return true;
    }
    let mut chars = word.chars();
    let first_upper = chars.next().is_some_and(char::is_uppercase);
    if first_upper {
        if dict.words.contains(&lower) {
            return true;
        }
        if word.chars().all(|c| !c.is_lowercase()) && dict.lower.contains(&lower) {
            return true;
        }
    }
    if let Some(base) = word.strip_suffix("'s") {
        return is_correct(base, custom);
    }
    if let Some(base) = word.strip_suffix('\'') {
        return is_correct(base, custom);
    }
    false
}

/// Byte ranges of misspelled prose words. Markdown syntax, links, URLs, and code are skipped.
pub fn misspellings(text: &str, custom: &HashSet<String>) -> Vec<Range<usize>> {
    let ignored = re(
        r"(?s)```.*?```|`[^`\n]*`|<!--.*?-->|https?://\S+|www\.\S+|<[^>\n]+>|\[![^\]\n]*\]|\]\([^)\n]*\)",
    );
    let mut skip: Vec<Range<usize>> = ignored.find_iter(text).map(|m| m.range()).collect();
    // Embedded images and file names.
    skip.extend(
        re(r"\S+\.(?:png|jpe?g|webp|gif|svg|bmp|md|markdown|pdf|mp3|ogg|wav)\b")
            .find_iter(text)
            .map(|m| m.range()),
    );
    skip.sort_by_key(|r| r.start);

    let mut out = Vec::new();
    let mut checked: HashMap<&str, bool> = HashMap::new();
    for m in re(r"[\p{L}\p{N}_]+(?:['’][\p{L}]+)*").find_iter(text) {
        let word = m.as_str();
        if word.chars().any(|c| c.is_numeric() || c == '_')
            || word.chars().count() < 2 && word != "I" && word != "a" && word != "A"
        {
            continue;
        }
        if skip
            .iter()
            .take_while(|r| r.start < m.end())
            .any(|r| r.start <= m.start() && m.end() <= r.end)
        {
            continue;
        }
        // Skip callout markers and other unfinished fenced code handled above.
        let correct = *checked
            .entry(word)
            .or_insert_with(|| is_correct(word, custom));
        if !correct {
            out.push(m.range());
        }
    }
    out
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut before = prev.clone();
    for i in 1..=a.len() {
        let mut current = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            current[j] = (prev[j] + 1)
                .min(current[j - 1] + 1)
                .min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                current[j] = current[j].min(before[j - 2] + 1);
            }
        }
        before = prev;
        prev = current;
    }
    prev[b.len()]
}

pub fn suggestions(word: &str, custom: &HashSet<String>) -> Vec<String> {
    let normalized = normalize(word);
    let lower = normalized.to_lowercase();
    let target: Vec<char> = lower.chars().collect();
    if target.is_empty() || target.len() > 40 {
        return Vec::new();
    }
    let dict = dictionary();
    let limit = if target.len() <= 4 { 1 } else { 2 };
    let mut found: Vec<(usize, bool, String)> = Vec::new();
    let mut seen = HashSet::new();
    for candidate in dict.words.iter().chain(custom.iter()) {
        let folded = candidate.to_lowercase();
        let chars: Vec<char> = folded.chars().collect();
        if chars.len().abs_diff(target.len()) > limit {
            continue;
        }
        let d = distance(&target, &chars);
        if d <= limit && seen.insert(candidate.clone()) {
            let different_start = chars.first() != target.first();
            found.push((
                d * 2 + usize::from(different_start),
                candidate.contains('\''),
                candidate.clone(),
            ));
        }
    }
    found.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then_with(|| {
                let ac = a.2.chars().next().is_some_and(char::is_uppercase);
                let bc = b.2.chars().next().is_some_and(char::is_uppercase);
                ac.cmp(&bc)
            })
            .then(a.2.len().cmp(&b.2.len()))
            .then(a.2.cmp(&b.2))
    });
    let capitalized = word.chars().next().is_some_and(char::is_uppercase);
    let all_upper = word.chars().count() > 1 && word.chars().all(|c| !c.is_lowercase());
    let mut out = Vec::new();
    for (_, _, candidate) in found {
        let candidate = if all_upper {
            candidate.to_uppercase()
        } else if capitalized {
            let mut c = candidate.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => candidate,
            }
        } else {
            candidate
        };
        if candidate != word && !out.contains(&candidate) {
            out.push(candidate);
        }
        if out.len() == 6 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_inflections_custom_words_and_markdown() {
        let mut custom = HashSet::new();
        let text = "The dragons walked into Greystead and saw a mounatin.\n`coddeword` https://exampel.com [!readaloud]\n```\nzzhidden\n```";
        let words = |custom: &HashSet<String>| -> Vec<String> {
            misspellings(text, custom)
                .into_iter()
                .map(|r| text[r].to_string())
                .collect()
        };
        assert!(words(&custom).contains(&"mounatin".to_string()));
        custom.insert("greystead".into());
        assert_eq!(words(&custom), vec!["mounatin"]);
        assert!(suggestions("mounatin", &custom).contains(&"mountain".to_string()));
        assert!(is_correct("Dragon's", &custom));
    }
}
