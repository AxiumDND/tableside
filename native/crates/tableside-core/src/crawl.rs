use regex::Regex;

use crate::scenes::{extract_scenes, scene_body, scene_field};

#[derive(Debug, Clone)]
pub struct CrawlBlock {
    pub title: String,
    pub body: String,
    pub preface: Option<String>,
}

pub fn extract_crawl(markdown: &str) -> Option<CrawlBlock> {
    if let Some(block) = extract_scenes(markdown)
        .into_iter()
        .find(|scene| scene.kind == "crawl" || scene.kind == "opening")
    {
        return Some(CrawlBlock {
            title: block.title.clone(),
            body: clean_crawl_body(&scene_body(&block)),
            preface: scene_field(&block, "preface").or_else(|| scene_field(&block, "ago")),
        });
    }
    let re = Regex::new(r"(?is)>\s*\[!(?:crawl|opening)\]\s*([^\n]*)\n((?:>.*\n?)*)").ok()?;
    let caps = re.captures(markdown)?;
    let title = caps.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
    let raw = caps.get(2).map(|m| m.as_str()).unwrap_or("");
    let mut body_lines = Vec::new();
    let mut preface = None;
    for line in raw.lines() {
        let text = line.trim_start_matches('>').trim();
        if let Some(value) = text.strip_prefix("preface:").or_else(|| text.strip_prefix("ago:")) {
            let value = value.trim();
            preface = if value.is_empty() || matches!(value.to_ascii_lowercase().as_str(), "none" | "-" | "off" | "skip")
            {
                None
            } else {
                Some(value.replace("\\n", "\n"))
            };
            continue;
        }
        if text.to_ascii_lowercase().starts_with("music:")
            || text.to_ascii_lowercase().starts_with("end:")
        {
            continue;
        }
        body_lines.push(text.to_string());
    }
    Some(CrawlBlock {
        title,
        body: body_lines.join("\n").trim().to_string(),
        preface,
    })
}

fn clean_crawl_body(body: &str) -> String {
    body.lines()
        .filter(|line| {
            let key = line
                .split_once(':')
                .map(|(k, _)| k.trim().to_lowercase())
                .unwrap_or_default();
            !matches!(
                key.as_str(),
                "theme" | "crawl music" | "end image" | "finale"
            )
        })
        .map(|line| crate::handout::plain(line))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

pub const DEFAULT_PREFACE: &str = "In an age before memory,\nbeyond the rim of charted stars.";

#[derive(Debug, Clone, Default)]
pub struct CrawlDetails {
    pub preface: Option<String>,
    pub music: Option<String>,
    pub end: Option<String>,
    pub logo: Option<String>,
}

/// Read the opening crawl's presentation fields, including the default opening line.
pub fn crawl_details(markdown: &str) -> CrawlDetails {
    let mut lines: Vec<String> = Vec::new();
    if let Some(block) = extract_scenes(markdown)
        .into_iter()
        .find(|scene| scene.kind == "crawl" || scene.kind == "opening")
    {
        lines = block.lines;
    }
    let mut details = CrawlDetails {
        preface: Some(DEFAULT_PREFACE.to_string()),
        ..Default::default()
    };
    let mut seen_preface = false;
    let clean = |v: &str| -> Option<String> {
        let mut v = v.trim();
        if let (Some(a), Some(b)) = (v.find("[["), v.rfind("]]")) {
            if a + 2 <= b {
                v = &v[a + 2..b];
            }
        }
        let v = v.split('|').next().unwrap_or(v).trim();
        if v.is_empty() || matches!(v.to_lowercase().as_str(), "none" | "-" | "off" | "skip") {
            None
        } else {
            Some(v.to_string())
        }
    };
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            match key.trim().to_lowercase().as_str() {
                "preface" | "ago" => {
                    if !seen_preface {
                        seen_preface = true;
                        details.preface = clean(value).map(|v| v.replace("\\n", "\n"));
                    }
                    continue;
                }
                "music" | "crawl music" | "theme" => {
                    details.music = clean(value);
                    continue;
                }
                "end" | "end image" | "finale" => {
                    details.end = clean(value);
                    continue;
                }
                _ => {}
            }
        }
        if details.logo.is_none() {
            if let Some(a) = line.find("![[") {
                if let Some(b) = line[a + 3..].find("]]") {
                    details.logo = clean(&line[a + 3..a + 3 + b]);
                }
            }
        }
    }
    details
}

pub fn crawl_music_delay(preface: Option<&str>) -> i64 {
    let preface = if preface.map(|p| !p.is_empty()).unwrap_or(false) {
        8000
    } else {
        0
    };
    2000 + preface - 500
}

pub fn crawl_end_at(preface: Option<&str>) -> i64 {
    crawl_music_delay(preface) + 92_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_crawl_callout() {
        let md = "> [!crawl] The Siege of Kestrel\n> preface: Far off.\n> The outer colonies have gone silent.\n";
        let crawl = extract_crawl(md).unwrap();
        assert_eq!(crawl.title, "The Siege of Kestrel");
        assert!(crawl.body.contains("colonies"));
        assert_eq!(crawl.preface.as_deref(), Some("Far off."));
    }

    #[test]
    fn reads_unquoted_greystead_crawl() {
        let md = "[!crawl] The Pale Well\npreface: Far off, the ridge is quiet.\nThe mill wheel turns.\n[!/crawl]\n";
        let crawl = extract_crawl(md).unwrap();
        assert_eq!(crawl.title, "The Pale Well");
        assert!(crawl.body.contains("mill wheel"));
        assert_eq!(crawl.preface.as_deref(), Some("Far off, the ridge is quiet."));
    }
}
