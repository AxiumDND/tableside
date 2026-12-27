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
            body: scene_body(&block),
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
