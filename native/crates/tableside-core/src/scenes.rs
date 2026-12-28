//! Player-TV callouts used by the local screen: legend, gallery, video, phone, hyperspace.

#[derive(Debug, Clone)]
pub struct SceneBlock {
    pub kind: String,
    pub title: String,
    pub lines: Vec<String>,
}

pub fn extract_scenes(markdown: &str) -> Vec<SceneBlock> {
    let mut scenes = Vec::new();
    let mut current: Option<SceneBlock> = None;
    let mut quoted = false;
    let comments = regex::Regex::new(r"(?s)<!--.*?-->").unwrap();
    let markdown = comments.replace_all(markdown, "");
    for raw in markdown.lines() {
        if quoted && !raw.trim_start().starts_with('>') {
            if let Some(block) = current.take() {
                scenes.push(block);
            }
            quoted = false;
        }
        let line = raw.trim().trim_start_matches('>').trim();
        if line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("[!") {
            if let Some(end) = rest.find(']') {
                let raw_kind = rest[..end]
                    .trim()
                    .trim_start_matches('/')
                    .to_ascii_lowercase();
                let kind = match raw_kind.as_str() {
                    "tale" | "chronicle" => "legend".to_string(),
                    "slides" | "sequence" => "gallery".to_string(),
                    "clip" | "film" => "video".to_string(),
                    "call" | "incoming" => "phone".to_string(),
                    "jump" | "lightspeed" => "hyperspace".to_string(),
                    _ => raw_kind,
                };
                let title = rest[end + 1..].trim().to_string();
                let legacy_close = line.eq_ignore_ascii_case("[!end]")
                    || current.as_ref().is_some_and(|block| {
                        line.eq_ignore_ascii_case(&format!("[!end{}]", block.kind))
                    });
                if rest.starts_with('/') || legacy_close {
                    if let Some(block) = current.take() {
                        scenes.push(block);
                    }
                    quoted = false;
                    continue;
                }
                if matches!(
                    kind.as_str(),
                    "legend" | "gallery" | "video" | "phone" | "hyperspace" | "crawl" | "opening"
                ) {
                    if let Some(block) = current.take() {
                        scenes.push(block);
                    }
                    current = Some(SceneBlock {
                        kind,
                        title,
                        lines: Vec::new(),
                    });
                    quoted = raw.trim_start().starts_with('>');
                    continue;
                }
            }
        }
        if let Some(block) = current.as_mut() {
            if line.eq_ignore_ascii_case(&format!("[!/{}]", block.kind)) {
                scenes.push(current.take().unwrap());
                continue;
            }
            if !line.is_empty() {
                block.lines.push(line.to_string());
            } else if block.kind == "legend"
                && block.lines.last().map(|l| !l.is_empty()).unwrap_or(false)
            {
                block.lines.push(String::new());
            }
        }
    }
    if let Some(block) = current {
        scenes.push(block);
    }
    scenes
}

pub fn parse_legend_look(raw: &str) -> &'static str {
    let key: String = raw
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .collect();
    match key.as_str() {
        "embers" | "ember" | "fire" | "campfire" | "sparks" => "embers",
        "crimson" | "blood" | "vampire" | "vitae" => "crimson",
        "neon" | "cyber" | "cyberpunk" | "holo" | "scifi" | "sci-fi" | "void" => "neon",
        _ => "mist",
    }
}

pub fn legend_look(scene: &SceneBlock) -> &'static str {
    scene
        .lines
        .iter()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            matches!(
                key.trim().to_ascii_lowercase().as_str(),
                "look" | "style" | "atmosphere"
            )
            .then(|| parse_legend_look(value))
        })
        .unwrap_or("mist")
}

pub fn scene_body(block: &SceneBlock) -> String {
    block
        .lines
        .iter()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            !(lower.starts_with("look:")
                || lower.starts_with("interval:")
                || lower.starts_with("loop:")
                || lower.starts_with("showtitle:")
                || lower.starts_with("mute:")
                || lower.starts_with("ring:")
                || lower.starts_with("preface:")
                || lower.starts_with("music:")
                || lower.starts_with("end:")
                || lower.starts_with("theme:")
                || lower.starts_with("end image:")
                || lower.starts_with("finale:")
                || lower.starts_with("legend music:")
                || lower.starts_with("style:")
                || (block.kind == "legend" && lower.starts_with("atmosphere:"))
                || line.starts_with("![["))
        })
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Convert a legend to the plain text shown to players, matching Electron.
pub fn legend_plain_text(markdown: &str) -> String {
    use regex::{Captures, Regex};
    use std::sync::OnceLock;

    static RULES: OnceLock<Vec<Regex>> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        [
            r"(?im)^(?:preface|ago|opening)\s*:.*$",
            r"(?im)^(?:music|legend\s*music|theme|crawl\s*music)\s*:.*$",
            r"(?im)^(?:end|end\s*image|finale)\s*:.*$",
            r"(?im)^(?:look|style|atmosphere)\s*:.*$",
            r"!\[\[[^\]]*\]\]",
            r"!\[[^\]]*\]\([^)]+\)",
            r"\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]",
            r"\[([^\]]+)\]\([^)]+\)",
            r"[*_~`]+",
            r"(?m)^#{1,6}\s+",
            r"(?m)^\s*>\s?",
            r"[ \t]+\n",
            r"\n{3,}",
        ]
        .into_iter()
        .map(|pattern| Regex::new(pattern).expect("legend pattern"))
        .collect()
    });
    let mut text = markdown.replace('\r', "");
    for (index, rule) in rules.iter().enumerate() {
        text = match index {
            6 => rule
                .replace_all(&text, |caps: &Captures<'_>| {
                    caps.get(2)
                        .unwrap_or_else(|| caps.get(1).unwrap())
                        .as_str()
                        .trim()
                        .to_string()
                })
                .into_owned(),
            7 => rule.replace_all(&text, "${1}").into_owned(),
            12 => rule.replace_all(&text, "\n\n").into_owned(),
            _ => rule.replace_all(&text, "").into_owned(),
        };
    }
    text.trim().to_string()
}

pub fn scene_images(block: &SceneBlock) -> Vec<String> {
    block
        .lines
        .iter()
        .filter_map(|line| wiki_target(line))
        .collect()
}

pub fn scene_field(block: &SceneBlock, key: &str) -> Option<String> {
    let prefix = format!("{}:", key.to_ascii_lowercase());
    block.lines.iter().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with(&prefix) {
            Some(line[prefix.len()..].trim().to_string())
        } else {
            None
        }
    })
}

fn wiki_target(line: &str) -> Option<String> {
    let start = line.find("![[")? + 3;
    let end = line[start..].find("]]")? + start;
    Some(line[start..end].split('|').next()?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_scenes_end_before_private_notes_and_omit_comments() {
        let md = "> [!legend] Tale\n> Public story.\n> // author note\n> <!-- hidden\n> secret -->\n\nGM only: the mayor did it.\n\n> [!gallery] Art\n> ![[One.png]]\n![[Secret.png]]\n\n[!crawl] Opening\nStart.\n[!end]\nPrivate ending.";
        let scenes = extract_scenes(md);
        assert_eq!(scenes.len(), 3);
        assert_eq!(scene_body(&scenes[0]).trim(), "Public story.");
        assert_eq!(scene_images(&scenes[1]), vec!["One.png"]);
        assert_eq!(scene_body(&scenes[2]).trim(), "Start.");
    }

    #[test]
    fn reads_legend_style_aliases() {
        let cases: [(&str, &[&str]); 4] = [
            ("mist", &["mist", "smoke", "fog", "gothic", "strahd", "unknown", ""]),
            ("embers", &["embers", "ember", "fire", "campfire", "sparks", "camp_fire"]),
            ("crimson", &["crimson", "blood", "vampire", "vitae"]),
            ("neon", &["neon", "cyber", "cyberpunk", "holo", "scifi", "sci-fi", "void", " SCI - FI "]),
        ];
        for (expected, aliases) in cases {
            for alias in aliases {
                let md = format!("[!legend] Tale\natmosphere: {alias}\nA story.\n[!/legend]");
                let scene = &extract_scenes(&md)[0];
                assert_eq!(legend_look(scene), expected, "{alias}");
                assert_eq!(scene_body(scene), "A story.");
            }
        }
        let scene = &extract_scenes("[!legend] Tale\nstyle: blood\nlook: fire\n[!/legend]")[0];
        assert_eq!(legend_look(scene), "crimson");
        let scene = &extract_scenes("[!legend] Tale\nA story.\n[!/legend]")[0];
        assert_eq!(legend_look(scene), "mist");
    }

    #[test]
    fn legend_body_removes_markdown_and_metadata() {
        let md = r#"[!legend] Secret DM label
look: embers
atmosphere: mist
# The old well
> **Long ago**, _Lira_ met [[NPCs/Bren|the keeper]] and [[Mara]].
![[well.webp]] ![map](map.png)

Read [the tale](https://example.com) with `care` and ~~doubt~~.
[!/legend]"#;
        let scenes = extract_scenes(md);
        assert_eq!(scenes[0].title, "Secret DM label");
        assert_eq!(
            legend_plain_text(&scenes[0].lines.join("\n")),
            "The old well\nLong ago, Lira met the keeper and Mara.\n\nRead the tale with care and doubt."
        );
    }

    #[test]
    fn reads_greystead_style_legend_and_gallery() {
        let md = "[!legend] The Pale Well\nlook: mist\nA girl vanishes.\n[!/legend]\n\n[!gallery] Faces\ninterval: manual\n![[Alden Crowe.webp]]\n![[Lira Crowe.webp]]\n[!/gallery]\n";
        let scenes = extract_scenes(md);
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[0].title, "The Pale Well");
        assert!(scene_body(&scenes[0]).contains("vanishes"));
        assert_eq!(scene_images(&scenes[1]).len(), 2);
    }
}
