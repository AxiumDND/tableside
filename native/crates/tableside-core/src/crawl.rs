use regex::Regex;

use crate::scenes::{extract_scenes, scene_body, scene_field};

#[derive(Debug, Clone)]
pub struct CrawlBlock {
    pub title: String,
    pub body: String,
    pub preface: Option<String>,
}

fn is_crawl(scene: &crate::scenes::SceneBlock) -> bool {
    scene.kind == "crawl" || scene.kind == "opening"
}

fn crawl_from_scene(block: &crate::scenes::SceneBlock) -> CrawlBlock {
    CrawlBlock {
        title: block.title.clone(),
        body: clean_crawl_body(&scene_body(block)),
        preface: scene_field(block, "preface").or_else(|| scene_field(block, "ago")),
    }
}

pub fn extract_crawl(markdown: &str) -> Option<CrawlBlock> {
    if let Some(block) = extract_scenes(markdown).iter().find(|scene| is_crawl(scene)) {
        return Some(crawl_from_scene(block));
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

/// All playable crawls in document order, each with its own presentation fields.
pub fn extract_crawls(markdown: &str) -> Vec<(CrawlBlock, CrawlDetails)> {
    let crawls: Vec<_> = extract_scenes(markdown)
        .into_iter()
        .filter(is_crawl)
        .map(|scene| {
            let block = crawl_from_scene(&scene);
            (block, details_from_lines(scene.lines))
        })
        .collect();
    if crawls.is_empty() {
        return extract_crawl(markdown)
            .map(|block| vec![(block, crawl_details(markdown))])
            .unwrap_or_default();
    }
    crawls
}

/// Read the opening crawl's presentation fields, including the default opening line.
pub fn crawl_details(markdown: &str) -> CrawlDetails {
    let lines = extract_scenes(markdown)
        .into_iter()
        .find(is_crawl)
        .map(|block| block.lines)
        .unwrap_or_default();
    details_from_lines(lines)
}

fn details_from_lines(lines: Vec<String>) -> CrawlDetails {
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
    for line in &lines {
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
                    details.end = markdown_image(value).or_else(|| clean(value));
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
    if details.logo.is_none() {
        details.logo = markdown_logo(&lines);
    }
    details
}

fn markdown_logo(lines: &[String]) -> Option<String> {
    lines.iter().find_map(|line| {
        let key = line
            .split_once(':')
            .map(|(key, _)| key.trim().to_lowercase())
            .unwrap_or_default();
        if matches!(
            key.as_str(),
            "end" | "end image" | "finale" | "music" | "crawl music" | "theme" | "preface" | "ago"
        ) {
            None
        } else {
            markdown_image(line)
        }
    })
}

fn markdown_image(line: &str) -> Option<String> {
    let start = line.find("![")?;
    let rest = &line[start + 2..];
    let mid = rest.find("](")?;
    let target = &rest[mid + 2..];
    let end = target.find(')')?;
    let target = target[..end].trim();
    let target = if let Some(inner) = target.strip_prefix('<') {
        inner.split('>').next()?
    } else {
        target.split_whitespace().next()?
    };
    (!target.is_empty()).then(|| target.to_string())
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

    #[test]
    fn reads_every_crawl_with_its_own_presentation_fields() {
        let md = concat!(
            "[!crawl] First\npreface: none\nmusic: first.mp3\n![[first.png]]\nFirst story.\n[!/crawl]\n",
            "[!legend] Tale\nA legend.\n[!/legend]\n",
            "> [!opening] Second\n> preface: Later.\n> music: second.mp3\n> ![[second.png]]\n> end: final.png\n> Second story.\n\n",
            "Private notes.\n",
            "<!-- [!crawl] Hidden\nSecret\n[!/crawl] -->\n",
            "[!crawl] Third\nThird story.\n[!/crawl]\n"
        );
        let crawls = extract_crawls(md);
        assert_eq!(crawls.len(), 3);
        assert_eq!(crawls[0].0.title, "First");
        assert_eq!(crawls[0].1.preface, None);
        assert_eq!(crawls[0].1.music.as_deref(), Some("first.mp3"));
        assert_eq!(crawls[1].0.title, "Second");
        assert_eq!(crawls[1].0.body, "Second story.");
        assert_eq!(crawls[1].1.preface.as_deref(), Some("Later."));
        assert_eq!(crawls[1].1.music.as_deref(), Some("second.mp3"));
        assert_eq!(crawls[1].1.logo.as_deref(), Some("second.png"));
        assert_eq!(crawls[1].1.end.as_deref(), Some("final.png"));
        assert_eq!(crawls[2].0.title, "Third");
        assert_eq!(crawls[2].1.music, None);
        assert_eq!(crawls[2].1.logo, None);
        assert!(extract_crawls("No scenes here.").is_empty());
    }
}
