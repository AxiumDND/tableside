//! Lossless structured editing of scene callouts.

use std::fs;
use std::io::Result;
use std::ops::Range;
use std::path::Path;

use crate::files::{
    self, art_folder, checked_path, error, extension, join_rel, parent, re, stem, unique_name,
};
use crate::layout::{is_audio_ext, is_image_ext};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub text: String,
    pub end: String,
}

pub(crate) fn split_lines(text: &str) -> Vec<Line> {
    text.split_inclusive('\n')
        .map(|raw| {
            let (text, end) = if let Some(t) = raw.strip_suffix("\r\n") {
                (t, "\r\n")
            } else if let Some(t) = raw.strip_suffix('\n') {
                (t, "\n")
            } else {
                (raw, "")
            };
            Line {
                text: text.to_string(),
                end: end.to_string(),
            }
        })
        .collect()
}

pub(crate) fn join_lines(lines: &[Line]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push_str(&line.text);
        out.push_str(&line.end);
    }
    out
}

pub(crate) fn newline(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

pub(crate) fn quote_prefix(line: &str) -> &str {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix('>') {
        let mut len = line.len() - rest.len();
        if rest.starts_with(' ') {
            len += 1;
        }
        &line[..len]
    } else {
        ""
    }
}

/// Insert lines before `at`, preserving the document's final line ending.
pub(crate) fn insert_lines(lines: &mut Vec<Line>, at: usize, mut added: Vec<Line>, nl: &str) {
    if added.is_empty() {
        return;
    }
    if at > 0 && at == lines.len() && lines[at - 1].end.is_empty() {
        lines[at - 1].end = nl.to_string();
        if let Some(last) = added.last_mut() {
            last.end.clear();
        }
    }
    lines.splice(at..at, added);
}

pub(crate) fn remove_line(lines: &mut Vec<Line>, at: usize) {
    let removed = lines.remove(at);
    if removed.end.is_empty() && at > 0 && at == lines.len() {
        lines[at - 1].end.clear();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Music,
    Sound,
    Video,
}

impl MediaKind {
    pub fn accepts(self, path: &str) -> bool {
        let ext = extension(path).to_ascii_lowercase();
        match self {
            Self::Image => is_image_ext(&ext),
            Self::Music | Self::Sound => is_audio_ext(&ext),
            Self::Video => is_video(path),
        }
    }

    pub fn folder(self, root: &Path, note: &str) -> String {
        match self {
            Self::Image => art_folder(parent(note)),
            Self::Music => join_rel(
                &join_rel(&files::layout_folder(root, "audio", "Audio"), "Music"),
                "Crawl",
            ),
            Self::Sound => join_rel(&files::layout_folder(root, "audio", "Audio"), "Sfx"),
            Self::Video => files::layout_folder(root, "handouts", "Handouts"),
        }
    }
}

/// Copy a user-selected file into the campaign without overwriting existing media.
pub fn import_media(root: &Path, note: &str, source: &Path, kind: MediaKind) -> Result<String> {
    let source_name = source
        .file_name()
        .ok_or_else(|| error("Choose a media file"))?
        .to_string_lossy()
        .into_owned();
    if !kind.accepts(&source_name) {
        return Err(error(format!("Unsupported media file: {source_name}")));
    }
    let folder = kind.folder(root, note);
    let dir = checked_path(root, &folder)?;
    fs::create_dir_all(&dir)?;
    let ext = extension(&source_name).to_ascii_lowercase();
    let base: String = stem(&source_name)
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '|' | '#' | '\n' | '\r' | '<' | '>') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let base = if base.trim().is_empty() {
        "Media".to_string()
    } else {
        base
    };
    for _ in 0..1000 {
        let name = unique_name(&dir, &format!("{base}{ext}"));
        let dest = dir.join(&name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
        {
            Ok(mut out) => {
                let copied = fs::File::open(source)
                    .and_then(|mut input| std::io::copy(&mut input, &mut out));
                if let Err(e) = copied {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                    return Err(e);
                }
                return Ok(join_rel(&folder, &name));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(error("Too many media files with the same name"))
}

pub fn scene_kind(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "crawl" | "opening" => "crawl",
        "legend" | "tale" | "chronicle" => "legend",
        "gallery" | "slides" | "sequence" => "gallery",
        "video" | "clip" | "film" => "video",
        "phone" | "call" | "incoming" => "phone",
        "hyperspace" | "jump" | "lightspeed" => "hyperspace",
        _ => return None,
    })
}

pub fn is_video(path: &str) -> bool {
    matches!(
        crate::wiki::extension(path).as_str(),
        ".mp4" | ".webm" | ".mov" | ".m4v"
    )
}

fn none(value: &str) -> bool {
    let v = value.trim();
    v.is_empty()
        || matches!(
            v.to_ascii_lowercase().as_str(),
            "none" | "-" | "off" | "skip"
        )
}

pub fn clean_ref(value: &str) -> String {
    let t = value.trim();
    if let Some(c) = re(r"^!?\[\[([^\]\n]+)\]\]$").captures(t) {
        return c[1].split('|').next().unwrap_or("").trim().to_string();
    }
    if t.starts_with("![") {
        if let Some(e) = embeds_in(t).into_iter().next() {
            return e.reference;
        }
    }
    t.trim_start_matches("[[")
        .trim_end_matches("]]")
        .trim()
        .to_string()
}

#[derive(Clone, Debug)]
struct Embed {
    line: usize,
    range: Range<usize>,
    value: Range<usize>,
    reference: String,
    wiki: bool,
}

fn embeds_in(text: &str) -> Vec<Embed> {
    let mut out = Vec::new();
    for c in re(r"!\[\[([^\]\n]+)\]\]").captures_iter(text) {
        let m = c.get(1).unwrap();
        let raw = m.as_str().split('|').next().unwrap_or("");
        let reference = raw.trim();
        if reference.is_empty() {
            continue;
        }
        let start = m.start() + (raw.len() - raw.trim_start().len());
        out.push(Embed {
            line: 0,
            range: c.get(0).unwrap().range(),
            value: start..start + reference.len(),
            reference: reference.to_string(),
            wiki: true,
        });
    }
    for c in re(r#"!\[[^\]\n]*\]\(\s*(?:<([^>\n]+)>|([^)\s]+))(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)"#)
        .captures_iter(text)
    {
        let m = c.get(1).or_else(|| c.get(2)).unwrap();
        out.push(Embed {
            line: 0,
            range: c.get(0).unwrap().range(),
            value: m.range(),
            reference: m.as_str().trim().to_string(),
            wiki: false,
        });
    }
    out.sort_by_key(|e| e.range.start);
    out
}

fn field_name(kind: &str, line: &str) -> Option<(&'static str, usize)> {
    let (key, _) = line.split_once(':')?;
    let key = key.trim().to_ascii_lowercase();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
    {
        return None;
    }
    let compact: String = key.chars().filter(|c| !c.is_whitespace()).collect();
    let k = compact.as_str();
    let name = match (kind, k) {
        ("crawl", "preface" | "ago") | ("legend", "preface" | "ago" | "opening") => "preface",
        ("crawl", "music" | "crawlmusic" | "theme")
        | ("legend", "music" | "legendmusic" | "crawlmusic" | "theme") => "music",
        ("crawl" | "legend", "end" | "endimage" | "finale") => "end",
        ("legend", "look" | "style" | "atmosphere") => "look",
        ("gallery", "interval" | "auto" | "delay" | "seconds") => "interval",
        ("gallery", "loop" | "repeat" | "cycle") => "loop",
        ("gallery", k)
            if re(r"^(?:show[-_]?title|title[-_]?on[-_]?player|player[-_]?title)$").is_match(k) =>
        {
            "showTitle"
        }
        ("video", "mute" | "muted" | "silent") => "mute",
        ("video", "video" | "clip" | "file") => "video",
        ("phone", "npc" | "caller" | "from") => "npc",
        ("phone", "ring" | "ringtone" | "tone" | "sound") => "ring",
        ("hyperspace", "ship" | "vessel" | "craft") => "ship",
        ("hyperspace", "planet" | "world" | "arrival" | "dest" | "destination") => "planet",
        ("hyperspace", "enter" | "entersound" | "jumpsound" | "whoosh") => "enter",
        ("hyperspace", "loop" | "ambient" | "ambience" | "cruise" | "insound" | "in") => "loop",
        ("hyperspace", "exit" | "exitsound" | "arrivesound") => "exit",
        _ => return None,
    };
    Some((name, line.find(':')? + 1))
}

pub fn legend_look(raw: &str) -> &'static str {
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

#[derive(Clone, Debug)]
pub struct SceneEdit {
    lines: Vec<Line>,
    start: usize,
    end: usize,
    quoted: bool,
    pub kind: &'static str,
    nl: &'static str,
}

impl SceneEdit {
    /// `start` is the opening line; `body_end` is the first line after the body.
    pub fn new(text: &str, start: usize, body_end: usize) -> Option<Self> {
        let lines = split_lines(text);
        let header = &lines.get(start)?.text;
        let quoted = header.trim_start().starts_with('>');
        let content = if quoted {
            &header[quote_prefix(header).len()..]
        } else {
            header.as_str()
        };
        let rest = content.trim().strip_prefix("[!")?;
        let kind = scene_kind(&rest[..rest.find(']')?])?;
        let mut end = body_end.min(lines.len()).max(start + 1);
        if quoted && end > start + 1 {
            let last = &lines[end - 1].text;
            let last = last[quote_prefix(last).len()..].trim().to_ascii_lowercase();
            if last.starts_with("[!/") || last.starts_with("[!end") {
                end -= 1;
            }
        }
        Some(Self {
            lines,
            start,
            end,
            quoted,
            kind,
            nl: newline(text),
        })
    }

    pub fn render(&self) -> String {
        join_lines(&self.lines)
    }

    fn prefix_len(&self, i: usize) -> usize {
        if self.quoted {
            quote_prefix(&self.lines[i].text).len()
        } else {
            0
        }
    }

    fn content(&self, i: usize) -> &str {
        &self.lines[i].text[self.prefix_len(i)..]
    }

    fn prefix(&self) -> String {
        if !self.quoted {
            return String::new();
        }
        for i in self.start + 1..self.end {
            if !self.content(i).trim().is_empty() {
                let p = quote_prefix(&self.lines[i].text);
                if !p.is_empty() {
                    return p.to_string();
                }
            }
        }
        let p = quote_prefix(&self.lines[self.start].text);
        if p.ends_with(' ') {
            p.to_string()
        } else {
            format!("{p} ")
        }
    }

    fn make_line(&self, content: &str) -> Line {
        let mut text = self.prefix();
        if self.quoted && content.is_empty() {
            text = text.trim_end_matches(' ').to_string();
        }
        text.push_str(content);
        Line {
            text,
            end: self.local_newline(),
        }
    }

    fn local_newline(&self) -> String {
        let header = &self.lines[self.start].end;
        if header.is_empty() {
            self.nl.to_string()
        } else {
            header.clone()
        }
    }

    fn insert(&mut self, at: usize, content: &[&str]) {
        let added = content
            .iter()
            .map(|c| self.make_line(c))
            .collect::<Vec<_>>();
        let count = added.len();
        let nl = self.local_newline();
        insert_lines(&mut self.lines, at, added, &nl);
        self.end += count;
    }

    fn remove(&mut self, at: usize) {
        remove_line(&mut self.lines, at);
        self.end -= 1;
    }

    fn set_content(&mut self, i: usize, content: &str) {
        let p = self.prefix_len(i);
        self.lines[i].text.truncate(p);
        self.lines[i].text.push_str(content);
    }

    /// Lines that are author comments remain untouched and are not read as fields.
    fn comments(&self) -> Vec<bool> {
        let mut out = vec![false; self.lines.len()];
        let mut inside = false;
        for i in self.start + 1..self.end {
            let t = self.content(i).trim();
            if inside {
                out[i] = true;
                if t.contains("-->") {
                    inside = false;
                }
                continue;
            }
            if t.starts_with("//") {
                out[i] = true;
            } else if t.starts_with("<!--") {
                out[i] = true;
                inside = !t[4..].contains("-->");
            }
        }
        out
    }

    fn active(&self) -> Vec<usize> {
        let comments = self.comments();
        (self.start + 1..self.end)
            .filter(|&i| !comments[i])
            .collect()
    }

    fn find_field(&self, name: &str) -> Option<(usize, usize)> {
        self.active().into_iter().find_map(|i| {
            let (found, colon) = field_name(self.kind, self.content(i))?;
            (found == name).then(|| (i, self.prefix_len(i) + colon))
        })
    }

    pub fn raw(&self, name: &str) -> Option<String> {
        self.find_field(name)
            .map(|(i, colon)| self.lines[i].text[colon..].trim().to_string())
    }

    fn explicit(&self, name: &str) -> Option<Option<String>> {
        self.raw(name).map(|v| {
            let cleaned = clean_ref(&v);
            (!none(&cleaned)).then_some(cleaned)
        })
    }

    fn write_field(&mut self, name: &str, value: Option<&str>) {
        if let Some((i, colon)) = self.find_field(name) {
            match value {
                Some(value) => {
                    self.lines[i].text.truncate(colon);
                    self.lines[i].text.push(' ');
                    self.lines[i].text.push_str(value);
                }
                None => self.remove(i),
            }
        } else if let Some(value) = value {
            self.insert(self.start + 1, &[&format!("{name}: {value}")]);
        }
    }

    fn embeds(&self) -> Vec<Embed> {
        let mut wiki = Vec::new();
        let mut md = Vec::new();
        for i in self.active() {
            if field_name(self.kind, self.content(i)).is_some() {
                continue;
            }
            for mut e in embeds_in(&self.lines[i].text) {
                e.line = i;
                if e.wiki {
                    wiki.push(e);
                } else {
                    md.push(e);
                }
            }
        }
        wiki.extend(md);
        wiki
    }

    fn hyper_images(&self) -> Vec<Embed> {
        self.embeds()
            .into_iter()
            .filter(|e| {
                let ext = crate::wiki::extension(&e.reference);
                crate::layout::is_image_ext(&ext)
                    || (e.wiki && !re(r"(?i)\.[a-z0-9]+$").is_match(&e.reference))
            })
            .collect()
    }

    fn video_embed(&self) -> Option<Embed> {
        let all = self.embeds();
        let first_wiki = all.iter().find(|e| e.wiki);
        if let Some(e) = first_wiki {
            if is_video(&e.reference) || !re(r"(?i)\.[a-z0-9]+$").is_match(&e.reference) {
                return Some(e.clone());
            }
        }
        if let Some(e) = all.iter().find(|e| !e.wiki) {
            if is_video(&e.reference) {
                return Some(e.clone());
            }
        }
        all.into_iter().find(|e| e.wiki && is_video(&e.reference))
    }

    fn phone_link(&self) -> Option<Embed> {
        for i in self.active() {
            let text = &self.lines[i].text;
            if field_name(self.kind, self.content(i)).is_some() {
                continue;
            }
            for c in re(r"\[\[([^\]|\n]+)(?:\|[^\]\n]+)?\]\]").captures_iter(text) {
                let whole = c.get(0).unwrap();
                if whole.start() > 0 && text.as_bytes()[whole.start() - 1] == b'!' {
                    continue;
                }
                let m = c.get(1).unwrap();
                let reference = m.as_str().trim();
                if !reference.is_empty() && !crate::audio::is_audio_path(reference) {
                    return Some(Embed {
                        line: i,
                        range: whole.range(),
                        value: m.range(),
                        reference: reference
                            .split('#')
                            .next()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(reference)
                            .trim()
                            .to_string(),
                        wiki: true,
                    });
                }
            }
        }
        for i in self.active() {
            let text = &self.lines[i].text;
            if let Some(c) = re(r"\[([^\]]+)\]\(#note:([^)]+)\)").captures(text) {
                let path = crate::wiki::decode(&c[2]);
                let file = path.rsplit(['/', '\\']).next().unwrap_or(&path);
                let reference = crate::files::strip_md(file).trim().to_string();
                return Some(Embed {
                    line: i,
                    range: c.get(0).unwrap().range(),
                    value: c.get(2).unwrap().range(),
                    reference,
                    wiki: false,
                });
            }
        }
        None
    }

    pub fn title(&self) -> String {
        let header = self.content(self.start);
        header
            .split_once(']')
            .map(|(_, t)| t.trim_start_matches(['+', '-']).trim().to_string())
            .unwrap_or_default()
    }

    pub fn set_title(&mut self, title: &str) {
        let header = &self.lines[self.start].text;
        let Some(marker) = header.find("[!") else {
            return;
        };
        let Some(close) = header[marker..].find(']') else {
            return;
        };
        let mut end = marker + close + 1;
        if header[end..].starts_with(['+', '-']) {
            end += 1;
        }
        let title = title.replace(['\r', '\n'], " ");
        let suffix = if title.is_empty() {
            String::new()
        } else {
            format!(" {title}")
        };
        self.lines[self.start].text = format!("{}{suffix}", &header[..end]);
    }

    /// Effective value of a media field or caller.
    pub fn get(&self, name: &str) -> Option<String> {
        match (self.kind, name) {
            ("crawl", "logo") => self.embeds().first().map(|e| e.reference.clone()),
            ("video", "video") => self
                .explicit("video")
                .unwrap_or_else(|| self.video_embed().map(|e| e.reference)),
            ("phone", "npc") => self.explicit("npc").unwrap_or_else(|| {
                self.phone_link().map(|e| e.reference).or_else(|| {
                    let title = self.title();
                    (!title.is_empty()).then_some(title)
                })
            }),
            ("phone", "ring") => self.explicit("ring").unwrap_or_else(|| {
                self.embeds()
                    .into_iter()
                    .find(|e| e.wiki && crate::audio::is_audio_path(&e.reference))
                    .map(|e| e.reference)
            }),
            ("hyperspace", "ship") => self
                .explicit("ship")
                .unwrap_or_else(|| self.hyper_images().first().map(|e| e.reference.clone())),
            ("hyperspace", "planet") => self.explicit("planet").unwrap_or_else(|| {
                let images = self.hyper_images();
                let index = usize::from(!matches!(self.explicit("ship"), Some(Some(_))));
                images.get(index).map(|e| e.reference.clone())
            }),
            _ => self.explicit(name).flatten(),
        }
    }

    fn standalone(&self, e: &Embed) -> bool {
        self.content(e.line).trim() == self.lines[e.line].text[e.range.clone()].trim()
    }

    fn replace_embed(&mut self, e: &Embed, value: &str) {
        if e.wiki {
            self.lines[e.line]
                .text
                .replace_range(e.value.clone(), value);
        } else {
            let original = &self.lines[e.line].text;
            let angled = e.value.start > 0 && original.as_bytes()[e.value.start - 1] == b'<';
            let replacement = if !angled && value.contains(char::is_whitespace) {
                format!("<{value}>")
            } else {
                value.to_string()
            };
            self.lines[e.line]
                .text
                .replace_range(e.value.clone(), &replacement);
        }
    }

    fn remove_embed(&mut self, e: &Embed) {
        if self.standalone(e) {
            self.remove(e.line);
        } else {
            self.lines[e.line].text.replace_range(e.range.clone(), "");
        }
    }

    /// Change one media field, leaving every other field and line as written.
    pub fn set_media(&mut self, name: &str, value: Option<&str>) {
        let value = value.map(str::trim).filter(|v| !v.is_empty());
        if self.get(name).as_deref() == value {
            return;
        }
        let wiki = value.map(|v| format!("![[{v}]]"));
        match (self.kind, name) {
            ("crawl", "logo") => {
                if let Some(e) = self.embeds().first().cloned() {
                    match value {
                        Some(v) => self.replace_embed(&e, v),
                        None => self.remove_embed(&e),
                    }
                } else if let Some(w) = wiki {
                    self.insert(self.start + 1, &[&w]);
                }
            }
            ("hyperspace", "ship" | "planet") => {
                let ship = self.get("ship");
                let planet = self.get("planet");
                // Positional images depend on each other; pin both before changing one.
                if !self.hyper_images().is_empty() {
                    for (key, current) in [("ship", ship), ("planet", planet)] {
                        if self.find_field(key).is_none() {
                            let v = current
                                .map(|c| format!("![[{c}]]"))
                                .unwrap_or_else(|| "none".into());
                            self.write_field(key, Some(&v));
                        }
                    }
                    self.write_field(name, Some(wiki.as_deref().unwrap_or("none")));
                } else {
                    self.write_field(name, wiki.as_deref());
                }
            }
            ("video", "video") => {
                if self.find_field("video").is_some() {
                    let fallback = self.video_embed().is_some();
                    match value {
                        Some(_) => self.write_field("video", wiki.as_deref()),
                        None if fallback => self.write_field("video", Some("none")),
                        None => self.write_field("video", None),
                    }
                } else if let Some(e) = self.video_embed() {
                    match value {
                        Some(v) => self.replace_embed(&e, v),
                        None => {
                            self.remove_embed(&e);
                            if self.video_embed().is_some() {
                                self.write_field("video", Some("none"));
                            }
                        }
                    }
                } else if let Some(w) = wiki {
                    self.insert(self.end, &[&w]);
                }
            }
            ("phone", "npc") => {
                let link = self.phone_link();
                if self.find_field("npc").is_none() {
                    if let Some(e) = link.as_ref().filter(|e| self.standalone(e)) {
                        match value {
                            Some(v) => self.set_content(e.line, &format!("[[{v}]]")),
                            None => self.remove(e.line),
                        }
                        if value.is_some() || self.get("npc").is_none() {
                            return;
                        }
                    }
                }
                match value {
                    Some(v) => {
                        let v = format!("[[{v}]]");
                        if self.find_field("npc").is_none() && link.is_none() {
                            self.insert(self.start + 1, &[&v]);
                        } else {
                            self.write_field("npc", Some(&v));
                        }
                    }
                    None => {
                        if link.is_some() || !self.title().is_empty() {
                            self.write_field("npc", Some("none"));
                        } else {
                            self.write_field("npc", None);
                        }
                    }
                }
            }
            ("phone", "ring") => {
                let fallback = self
                    .embeds()
                    .into_iter()
                    .any(|e| e.wiki && crate::audio::is_audio_path(&e.reference));
                if value.is_none() && fallback {
                    self.write_field("ring", Some("none"));
                } else {
                    self.write_field("ring", wiki.as_deref());
                }
            }
            ("crawl" | "legend", "music") => self.write_field("music", value),
            _ => self.write_field(name, wiki.as_deref()),
        }
    }

    pub fn preface(&self) -> Option<String> {
        match self.raw("preface") {
            Some(v) if none(&v) => None,
            Some(v) => Some(v.replace("\\n", "\n")),
            None if self.kind == "crawl" => Some(crate::crawl::DEFAULT_PREFACE.to_string()),
            None => None,
        }
    }

    pub fn set_preface(&mut self, value: Option<&str>) {
        let text = value
            .map(|v| {
                v.replace("\r\n", "\n")
                    .split('\n')
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        if value.is_none() || text.trim().is_empty() {
            self.write_field("preface", Some("none"));
        } else {
            self.write_field("preface", Some(&text));
        }
    }

    pub fn look(&self) -> &'static str {
        legend_look(&self.raw("look").unwrap_or_default())
    }

    pub fn set_look(&mut self, look: &str) {
        if self.look() != legend_look(look) {
            self.write_field("look", Some(legend_look(look)));
        }
    }

    pub fn interval(&self) -> Option<u32> {
        let raw = self.raw("interval")?.to_lowercase();
        let raw = raw.trim();
        let number: String = raw
            .chars()
            .enumerate()
            .take_while(|(i, c)| {
                c.is_ascii_digit() || *c == '.' || (*i == 0 && matches!(c, '+' | '-'))
            })
            .map(|(_, c)| c)
            .collect();
        let n: f64 = number.parse().ok()?;
        (n.is_finite() && n > 0.0).then(|| (n.round() as u32).clamp(1, 120))
    }

    pub fn set_interval(&mut self, seconds: Option<u32>) {
        if self.interval() != seconds {
            let value = seconds
                .filter(|s| *s > 0)
                .map(|s| format!("{s}s"))
                .unwrap_or_else(|| "manual".into());
            self.write_field("interval", Some(&value));
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        let default = self.kind == "gallery" && name == "loop";
        let Some(raw) = self.raw(name) else {
            return default;
        };
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "no" | "off" | "never" | "manual" | "skip" | "-" => false,
            "1" | "true" | "yes" | "on" | "always" | "loop" | "repeat" => true,
            "mute" | "muted" | "silent" if name == "mute" => true,
            _ => default,
        }
    }

    pub fn set_flag(&mut self, name: &str, value: bool) {
        if self.flag(name) != value {
            self.write_field(name, Some(if value { "true" } else { "false" }));
        }
    }

    pub fn slides(&self) -> Vec<String> {
        self.embeds().into_iter().map(|e| e.reference).collect()
    }

    pub fn add_slide(&mut self, image: &str) {
        let image = image.trim();
        if image.is_empty() || self.slides().iter().any(|s| s == image) {
            return;
        }
        let at = self
            .embeds()
            .iter()
            .map(|e| e.line + 1)
            .max()
            .unwrap_or(self.end);
        self.insert(at, &[&format!("![[{image}]]")]);
    }

    pub fn remove_slide(&mut self, index: usize) {
        if let Some(e) = self.embeds().get(index).cloned() {
            self.remove_embed(&e);
        }
    }

    pub fn move_slide(&mut self, index: usize, direction: isize) {
        let slides = self.embeds();
        let Some(other) = index.checked_add_signed(direction) else {
            return;
        };
        if index >= slides.len() || other >= slides.len() {
            return;
        }
        let mixed = slides.iter().any(|e| !e.wiki) && slides.iter().any(|e| e.wiki);
        let mut desired: Vec<String> = slides
            .iter()
            .map(|e| {
                let original = &self.lines[e.line].text[e.range.clone()];
                if mixed && !e.wiki {
                    // Gallery playback reads wiki embeds before Markdown embeds.
                    // Use one syntax when reordering a mixed gallery.
                    let alt = original
                        .strip_prefix("![")
                        .and_then(|s| s.split_once("]("))
                        .map(|(a, _)| a)
                        .unwrap_or("");
                    if alt.is_empty() {
                        format!("![[{}]]", e.reference)
                    } else {
                        format!("![[{}|{}]]", e.reference, alt.replace(['[', ']'], ""))
                    }
                } else {
                    original.to_string()
                }
            })
            .collect();
        desired.swap(index, other);

        // Slot order after converting a mixed gallery is document order.
        let mut slots: Vec<(usize, Embed)> = slides.into_iter().enumerate().collect();
        if mixed {
            slots.sort_by_key(|(_, e)| (e.line, e.range.start));
        }
        let mut writes: Vec<(Embed, String)> =
            slots.into_iter().map(|(_, e)| e).zip(desired).collect();
        writes.sort_by_key(|(e, _)| std::cmp::Reverse((e.line, e.range.start)));
        for (e, value) in writes {
            self.lines[e.line].text.replace_range(e.range, &value);
        }
    }

    fn narrative_lines(&self) -> Vec<usize> {
        let comments = self.comments();
        let mut out = Vec::new();
        for i in self.start + 1..self.end {
            if comments[i] {
                continue;
            }
            let t = self.content(i).trim();
            if field_name(self.kind, t).is_some() {
                continue;
            }
            let embeds = embeds_in(t);
            if embeds.len() == 1 && embeds[0].range == (0..t.len()) {
                continue;
            }
            // Keep author-defined metadata separate from the story text.
            if re(r"^[a-z][A-Za-z0-9_-]*\s*:\s+\S").is_match(t)
                || re(r"^[a-z][A-Za-z0-9_-]*\s*:$").is_match(t)
            {
                continue;
            }
            out.push(i);
        }
        while out
            .first()
            .is_some_and(|&i| self.content(i).trim().is_empty())
        {
            out.remove(0);
        }
        while out
            .last()
            .is_some_and(|&i| self.content(i).trim().is_empty())
        {
            out.pop();
        }
        out
    }

    pub fn narrative(&self) -> String {
        self.narrative_lines()
            .into_iter()
            .map(|i| self.content(i))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn set_narrative(&mut self, value: &str) {
        let old_indices = self.narrative_lines();
        let old: Vec<String> = old_indices
            .iter()
            .map(|&i| self.content(i).to_string())
            .collect();
        let value = value.replace("\r\n", "\n");
        let new: Vec<String> = if value.is_empty() {
            Vec::new()
        } else {
            value.split('\n').map(str::to_string).collect()
        };
        if old == new {
            return;
        }
        if old_indices.is_empty() {
            let added: Vec<&str> = new.iter().map(String::as_str).collect();
            self.insert(self.end, &added);
            return;
        }

        // Match unchanged lines so metadata and comments between paragraphs stay put.
        let pairs = matching_lines(&old, &new);
        let first = old_indices[0];
        let last = *old_indices.last().unwrap();
        let mut output: Vec<Line> = Vec::new();
        let mut old_pos = 0;
        let mut new_pos = 0;

        // Process the range, collecting visible segments between matched anchors.
        let mut anchors = pairs;
        anchors.push((old.len(), new.len()));
        let mut cursor = first;
        for (old_anchor, new_anchor) in anchors {
            let old_limit = if old_anchor < old_indices.len() {
                old_indices[old_anchor]
            } else {
                last + 1
            };
            let mut hidden_before = Vec::new();
            let mut hidden_after = Vec::new();
            let mut removed: Vec<Line> = Vec::new();
            let mut seen_visible = false;
            for i in cursor..old_limit {
                if old_indices[old_pos..old_anchor].contains(&i) {
                    removed.push(self.lines[i].clone());
                    seen_visible = true;
                } else if seen_visible {
                    hidden_after.push(self.lines[i].clone());
                } else {
                    hidden_before.push(self.lines[i].clone());
                }
            }
            output.extend(hidden_before);
            for (n, text) in new[new_pos..new_anchor].iter().enumerate() {
                let mut line = self.make_line(text);
                if let Some(previous) = removed.get(n).or_else(|| removed.last()) {
                    if !previous.end.is_empty() {
                        line.end = previous.end.clone();
                    }
                }
                output.push(line);
            }
            output.extend(hidden_after);
            if old_anchor < old_indices.len() {
                output.push(self.lines[old_indices[old_anchor]].clone());
                cursor = old_indices[old_anchor] + 1;
            }
            old_pos = old_anchor + 1;
            new_pos = new_anchor + 1;
        }

        // Preserve whether the document ended with a newline.
        let ended_without_newline = self.lines[last].end.is_empty();
        let nl = self.local_newline();
        let len = output.len();
        for (i, line) in output.iter_mut().enumerate() {
            if i + 1 < len && line.end.is_empty() {
                line.end = nl.clone();
            }
        }
        if ended_without_newline {
            if let Some(line) = output.last_mut() {
                line.end.clear();
            } else if first > 0 {
                self.lines[first - 1].end.clear();
            }
        } else if let Some(line) = output.last_mut() {
            if line.end.is_empty() {
                line.end = nl.clone();
            }
        }
        self.end = self.end - (last + 1 - first) + output.len();
        self.lines.splice(first..last + 1, output);
    }
}

fn matching_lines(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let mut out: Vec<_> = (0..prefix).map(|i| (i, i)).collect();
    let n = a.len() - prefix - suffix;
    let m = b.len() - prefix - suffix;
    if n > 0 && m > 0 && n.saturating_mul(m) <= 250_000 {
        let mut dp = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * (m + 1) + j] = if a[prefix + i] == b[prefix + j] {
                    dp[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if a[prefix + i] == b[prefix + j] {
                out.push((prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * (m + 1) + j] >= dp[i * (m + 1) + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..suffix).map(|k| (a.len() - suffix + k, b.len() - suffix + k)));
    out
}

#[cfg(test)]
#[path = "scene_edit_tests.rs"]
mod tests;
