//! Reference definitions and HTML image tags used in Markdown notes.

use std::collections::HashMap;

use crate::files::re;

fn normalize(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Split a Markdown destination from an optional title.
pub fn destination(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix('<') {
        if let Some(end) = rest.find('>') {
            return rest[..end].to_string();
        }
    }
    let titled = re(r##"^(.*?)\s+(?:"[^"]*"|'[^']*'|\([^)]*\))\s*$"##);
    if let Some(c) = titled.captures(raw) {
        return c[1].trim().to_string();
    }
    raw.to_string()
}

#[derive(Debug, Clone, Default)]
pub struct References {
    map: HashMap<String, String>,
}

impl References {
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn get(&self, label: &str) -> Option<&str> {
        self.map.get(&normalize(label)).map(String::as_str)
    }

    /// Collect definitions outside fenced code. The first definition of a label wins.
    pub fn collect<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let lines: Vec<&str> = lines.into_iter().collect();
        let mut map = HashMap::new();
        let mut fence = false;
        let mut i = 0;
        while i < lines.len() {
            let line = strip_quote(lines[i]);
            if line.trim_start().starts_with("```") {
                fence = !fence;
                i += 1;
                continue;
            }
            if !fence {
                if let Some((label, target)) = definition(line) {
                    let mut target = target.to_string();
                    if target.is_empty() && i + 1 < lines.len() {
                        let next = strip_quote(lines[i + 1]).trim();
                        if !next.is_empty() {
                            target = next.to_string();
                            i += 1;
                        }
                    }
                    if !target.is_empty() {
                        map.entry(normalize(label))
                            .or_insert_with(|| destination(&target));
                    }
                }
            }
            i += 1;
        }
        Self { map }
    }

    /// Parse a reference link or image at the beginning of `text`.
    /// Returns (consumed bytes, label, destination, is image).
    pub fn parse<'a>(&self, text: &'a str) -> Option<(usize, &'a str, String, bool)> {
        if self.map.is_empty() {
            return None;
        }
        let image = text.starts_with("![");
        let offset = usize::from(image);
        if !text[offset..].starts_with('[') || text[offset..].starts_with("[[") {
            return None;
        }
        let close = text[offset + 1..].find(']')? + offset + 1;
        let label = &text[offset + 1..close];
        if label.contains('[') {
            return None;
        }
        let after = &text[close + 1..];
        if after.starts_with('(') {
            return None;
        }
        if let Some(rest) = after.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                let reference = &rest[..end];
                let key = if reference.trim().is_empty() {
                    label
                } else {
                    reference
                };
                if let Some(target) = self.get(key) {
                    return Some((close + 1 + 1 + end + 1, label, target.to_string(), image));
                }
                return None;
            }
        }
        self.get(label)
            .map(|target| (close + 1, label, target.to_string(), image))
    }
}

fn strip_quote(mut line: &str) -> &str {
    while let Some(rest) = line.trim_start().strip_prefix('>') {
        line = rest;
    }
    line
}

pub fn definition(line: &str) -> Option<(&str, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = line[indent..].strip_prefix('[')?;
    if rest.starts_with('^') || rest.starts_with('[') {
        return None;
    }
    let end = rest.find("]:")?;
    let label = &rest[..end];
    if label.trim().is_empty() || label.contains(['[', ']']) {
        return None;
    }
    Some((label, rest[end + 2..].trim()))
}

/// HTML `<img>` at the start of `text`: (consumed bytes, source).
pub fn html_image(text: &str) -> Option<(usize, String)> {
    if !text.starts_with('<') {
        return None;
    }
    let end = text.find('>')?;
    let tag = &text[..=end];
    let start = re(r"(?i)^<img\b");
    if !start.is_match(tag) {
        return None;
    }
    let c = re(r#"(?i)\bsrc\s*=\s*["']([^"']+)["']"#).captures(tag)?;
    let src = c[1]
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    Some((end + 1, src))
}
