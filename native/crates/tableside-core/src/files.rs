//! Campaign file creation, import, duplication, deletion, and search.

use std::collections::HashSet;
use std::fs;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::campaign::{Campaign, CampaignTreeNode};
use crate::layout::{
    canonical_folder, is_image_ext, is_note_ext, should_skip_campaign_dir, SystemId,
};

pub fn bundled() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/console.json")).expect("bundled console data")
    })
}

pub(crate) fn re(pattern: &str) -> Regex {
    // Callers pass constant patterns; cache them because UI code runs every frame.
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    cache
        .entry(pattern.to_string())
        .or_insert_with(|| Regex::new(pattern).expect("valid regular expression"))
        .clone()
}

pub fn error(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidInput, message.into())
}

pub fn join_rel(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default()
}

pub fn stem(path: &str) -> String {
    let name = file_name(path);
    let ext = extension(name);
    if ext.is_empty() {
        name.to_string()
    } else {
        name[..name.len() - ext.len()].to_string()
    }
}

/// Resolve a campaign-relative path and refuse paths that leave the campaign.
pub fn checked_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let cleaned = relative.replace('\\', "/");
    let rel = Path::new(&cleaned);
    if cleaned.starts_with('/') || cleaned.contains('\0') {
        return Err(error("Invalid campaign path"));
    }
    let mut full = root.to_path_buf();
    let canonical_root = root.canonicalize()?;
    for component in rel.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_string_lossy();
                if text.contains(':') && cfg!(windows) {
                    return Err(error("Invalid campaign path"));
                }
                full.push(part);
                if let Ok(meta) = fs::symlink_metadata(&full) {
                    if meta.file_type().is_symlink() {
                        let target = full.canonicalize()?;
                        if !target.starts_with(&canonical_root) {
                            return Err(error("That path leaves the campaign folder"));
                        }
                    }
                }
            }
            Component::CurDir => {}
            _ => return Err(error("Invalid campaign path")),
        }
    }
    Ok(full)
}

pub fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control()
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "Untitled".into()
    } else {
        cleaned
    }
}

pub(crate) fn strip_md(name: &str) -> &str {
    if name.len() >= 3
        && name.is_char_boundary(name.len() - 3)
        && name[name.len() - 3..].eq_ignore_ascii_case(".md")
    {
        &name[..name.len() - 3]
    } else {
        name
    }
}

pub fn display_title(stem: &str) -> String {
    re(r"(?i)^pc\s*[—–-]\s*")
        .replace(stem, "")
        .trim()
        .to_string()
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn unique_name(dir: &Path, name: &str) -> String {
    if !exists(&dir.join(name)) {
        return name.to_string();
    }
    let ext = extension(name);
    let base = stem(name);
    let mut n = 2;
    loop {
        let candidate = format!("{base} {n}{ext}");
        if !exists(&dir.join(&candidate)) {
            return candidate;
        }
        n += 1;
    }
}

pub(crate) fn write_new(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(contents)
}

pub fn layout_folder(root: &Path, canonical: &str, fallback: &str) -> String {
    if let Ok(entries) = fs::read_dir(root) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        // Prefer the standard folder when a legacy alias also exists.
        names.sort_by_key(|n| canonical_folder(n) != canonical);
        if let Some(name) = names
            .into_iter()
            .find(|n| crate::layout::folder_matches_canonical(n, canonical))
        {
            return name;
        }
    }
    fallback.to_string()
}

pub fn art_folder(folder: &str) -> String {
    let folder = folder.trim_end_matches('/');
    if file_name(folder).eq_ignore_ascii_case("art") {
        folder.to_string()
    } else {
        join_rel(folder, "Art")
    }
}

pub fn folder_uses_art(folder: &str) -> bool {
    if file_name(folder).eq_ignore_ascii_case("print") {
        return false;
    }
    for part in folder.split('/').filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("art") {
            return true;
        }
        if matches!(
            canonical_folder(part).as_str(),
            "party"
                | "npcs"
                | "bestiary"
                | "places"
                | "factions"
                | "spells"
                | "sessions"
                | "maps"
                | "handouts"
        ) || crate::layout::gear_section_index(part) < 99
        {
            return true;
        }
    }
    false
}

pub const TEMPLATES: [(&str, &str); 13] = [
    ("blank", "New note"),
    ("player", "New player"),
    ("roster", "New party roster"),
    ("npc", "New NPC"),
    ("monster", "New monster"),
    ("spell", "New spell"),
    ("gear", "New gear"),
    ("nightsheet", "New game night sheet"),
    ("recap", "New session recap"),
    ("map", "New map"),
    ("place", "New place"),
    ("shop", "New shop"),
    ("faction", "New faction"),
];

pub fn folder_kind(path: &str) -> Option<String> {
    path.split('/')
        .map(|p| {
            if crate::layout::folder_matches_canonical(p, "gear") {
                "gear".to_string()
            } else {
                canonical_folder(p)
            }
        })
        .find(|k| {
            matches!(
                k.as_str(),
                "party"
                    | "npcs"
                    | "bestiary"
                    | "spells"
                    | "gear"
                    | "sessions"
                    | "maps"
                    | "places"
                    | "factions"
                    | "audio"
            )
        })
}

pub fn templates_for_folder(folder: &str) -> Vec<(&'static str, &'static str)> {
    let kind = folder_kind(folder);
    TEMPLATES
        .iter()
        .copied()
        .filter(|(template, _)| {
            let Some(kind) = kind.as_deref() else {
                return true;
            };
            let target = match *template {
                "blank" => return kind != "audio",
                "player" | "roster" => "party",
                "npc" => "npcs",
                "monster" => "bestiary",
                "spell" => "spells",
                "gear" => "gear",
                "nightsheet" | "recap" => "sessions",
                "map" => "maps",
                "place" | "shop" => "places",
                "faction" => "factions",
                _ => "",
            };
            target == kind
        })
        .collect()
}

pub fn accepts_portrait(template: &str) -> bool {
    matches!(
        template,
        "player" | "npc" | "monster" | "spell" | "gear" | "place" | "shop" | "faction"
    )
}

pub fn note_file_name(folder: &str, name: &str, template: &str) -> String {
    let sanitized = sanitize_name(name);
    let mut stem = strip_md(&sanitized).to_string();
    if template == "player"
        && folder.split('/').any(|p| canonical_folder(p) == "party")
        && !re(r"(?i)^pc\s*[—–-]").is_match(&stem)
    {
        stem = format!("PC — {stem}");
    }
    if template == "nightsheet" && !re(r"(?i)night\s*sheet").is_match(&stem) {
        stem = format!("{stem} — Game Night Sheet");
    }
    if template == "recap" && !re(r"(?i)recap$").is_match(&stem) {
        stem = format!("{stem} — Recap");
    }
    if template == "roster" && !re(r"(?i)^(party\s+)?roster$|roster$").is_match(&stem) {
        stem = format!("{stem} — Roster");
    }
    format!("{stem}.md")
}

pub(crate) fn find_template(root: &Path, system: SystemId, template: &str) -> String {
    let data = bundled();
    let wanted: Vec<&str> = data["templateFiles"][template]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let walker = walkdir::WalkDir::new(root)
        .max_depth(5)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !should_skip_campaign_dir(&e.file_name().to_string_lossy())
        });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy();
        if rel.to_lowercase().contains("templates")
            && wanted.contains(&entry.file_name().to_string_lossy().to_lowercase().as_str())
        {
            if let Ok(text) = fs::read_to_string(entry.path()) {
                return text;
            }
        }
    }
    data["systems"][system.as_str()]["templates"][template]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn party_stems(root: &Path) -> Vec<String> {
    let folder = layout_folder(root, "party", "Party");
    let dir = root.join(&folder);
    let mut stems = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file()
                && is_note_ext(&extension(&name))
                && !crate::layout::is_hidden_campaign_file(&name)
                && !name.to_lowercase().contains("roster")
            {
                let relative = format!("{folder}/{name}");
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                if crate::combat_sheet::is_pc_sheet(&text, &relative) {
                    stems.push(stem(&name));
                }
            }
        }
    }
    stems.sort_by_key(|s| display_title(s).to_lowercase());
    stems
}

pub fn fill_template(root: &Path, source: &str, template: &str, name: &str) -> String {
    let data = bundled();
    let placeholder = data["templatePlaceholders"][template]
        .as_str()
        .unwrap_or("");
    let title = display_title(name);
    let mut body = re(r"^<!--[\s\S]*?-->\s*").replace(source, "").into_owned();
    if !placeholder.is_empty() {
        body = body.replace(placeholder, &title);
    }
    if matches!(template, "nightsheet" | "recap" | "roster") {
        let stems = party_stems(root);
        let links = if stems.is_empty() {
            "- *(No Party sheets yet — right-click Party/ → New player…)*".to_string()
        } else {
            stems
                .iter()
                .map(|s| {
                    let title = display_title(s);
                    if title != *s {
                        format!("- [[{s}|{title}]]")
                    } else {
                        format!("- [[{s}]]")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        if body.contains("{{party}}") {
            body = body.replace("{{party}}", &links);
        } else if template == "nightsheet"
            && !stems.is_empty()
            && !stems.iter().any(|s| body.contains(&format!("[[{s}")))
        {
            body = insert_after_title(&body, &format!("## The characters\n\n{links}\n"));
        }
    }
    if template == "nightsheet" {
        let theme = crate::settings::campaign_settings(root)["theme"]
            .as_str()
            .unwrap_or("classic")
            .to_string();
        let crawl = if theme == "scifi" {
            data["crawl"].as_str().unwrap_or("")
        } else {
            ""
        };
        let legend = if matches!(theme.as_str(), "classic" | "light" | "vampire") {
            data["legend"].as_str().unwrap_or("")
        } else {
            ""
        };
        for (key, sample) in [("crawl", crawl), ("legend", legend)] {
            let marker = format!("{{{{{key}}}}}");
            if body.contains(&marker) {
                let replacement = if sample.is_empty() {
                    String::new()
                } else {
                    format!("{sample}\n")
                };
                body = body
                    .replace(&format!("{marker}\n"), &replacement)
                    .replace(&marker, sample);
                body = re(r"\n{3,}").replace_all(&body, "\n\n").into_owned();
            } else if !sample.is_empty() && !body.contains(&format!("[!{key}]")) {
                if let Some(index) = body.find("## 1. The Party") {
                    body.insert_str(index, &format!("{sample}\n\n"));
                } else {
                    body = insert_after_title(&body, sample);
                }
            }
        }
    }
    body
}

fn insert_after_title(body: &str, addition: &str) -> String {
    if let Some(m) = re(r"(?m)^# .+\n").find(body) {
        format!("{}\n{}\n{}", &body[..m.end()], addition, &body[m.end()..])
    } else {
        format!("{addition}\n\n{body}")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ArtChoice {
    #[default]
    Auto,
    None,
    Existing(String),
    Import(PathBuf),
    Stock(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct StockArt {
    pub id: String,
    pub title: String,
    pub group: String,
    pub aliases: Vec<String>,
}

pub fn stock_art(template: &str) -> Vec<StockArt> {
    let all: Vec<StockArt> =
        serde_json::from_value(bundled()["stockArt"].clone()).unwrap_or_default();
    all.into_iter()
        .filter(|item| {
            item.group == template
                || (template == "shop" && matches!(item.id.as_str(), "Forge" | "Market" | "Temple"))
        })
        .collect()
}

pub fn fold_art_name(name: &str) -> String {
    let folded = name
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .replace(['—', '–', '−'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match folded.rfind('.') {
        Some(i) if i + 1 < folded.len() => folded[..i].trim().to_string(),
        _ => folded,
    }
}

/// Locate a bundled resource folder in development and packaged builds.
pub fn resource_dir(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(name));
            candidates.push(dir.join("resources").join(name));
            candidates.push(dir.join("..").join("lib").join("Tableside").join(name));
            candidates.push(dir.join("..").join("lib").join(name));
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest.join("../../../resources").join(name));
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("resources").join(name));
        candidates.push(cwd.join("../resources").join(name));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

pub fn find_resource_art(folder: &str, name: &str) -> Option<PathBuf> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, HashMap<String, PathBuf>>>> = OnceLock::new();
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap();
    let entries = cache.entry(folder.to_string()).or_insert_with(|| {
        let mut map = HashMap::new();
        if let Some(dir) = resource_dir(folder) {
            if let Ok(read) = fs::read_dir(dir) {
                for entry in read.flatten() {
                    let file = entry.file_name().to_string_lossy().into_owned();
                    if is_image_ext(&extension(&file)) {
                        map.insert(fold_art_name(&file), entry.path());
                    }
                }
            }
        }
        map
    });
    entries.get(&fold_art_name(name)).cloned()
}

pub fn mark_bundled(markdown: &str, kind: &str) -> String {
    let marker = re(r"tablesidePortrait:\s*(bundled-ai|bundled-srd)");
    if marker.is_match(markdown) {
        return marker
            .replace(
                markdown,
                regex::NoExpand(&format!("tablesidePortrait: {kind}")),
            )
            .into_owned();
    }
    if let Some(rest) = markdown.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---") {
            return format!(
                "---\n{}\ntablesidePortrait: {kind}{}",
                rest[..end].trim_end(),
                &rest[end..]
            );
        }
    }
    format!("---\ntablesidePortrait: {kind}\n---\n\n{markdown}")
}

pub fn has_bundled_portrait(markdown: &str) -> bool {
    re(r"tablesidePortrait:\s*(bundled-ai|bundled-srd)").is_match(markdown)
}

pub fn set_portrait(markdown: &str, image: &str) -> String {
    let embed = format!("![[{image}]]");
    let existing = re(r"(?i)!\[\[[^\]\n]+\.(?:png|jpe?g|webp|gif|svg|bmp)\]\]");
    if existing.is_match(markdown) {
        return existing
            .replace(markdown, regex::NoExpand(&embed))
            .into_owned();
    }
    if let Some(m) =
        re(r"(?m)^\[!(?:pc|npc|monster|spell|gear|place|shop|faction|infobox)\][^\n]*\n")
            .find(markdown)
    {
        return format!(
            "{}{}\n\n{}",
            &markdown[..m.end()],
            embed,
            &markdown[m.end()..]
        );
    }
    if let Some(m) = re(r"(?m)^>\s*\[!infobox\][^\n]*\n").find(markdown) {
        return format!(
            "{}> {}\n>\n{}",
            &markdown[..m.end()],
            embed,
            &markdown[m.end()..]
        );
    }
    insert_after_title(markdown, &embed)
}

fn set_map_field(body: &str, field: &str, value: &str) -> String {
    let Some(start) = body.find("```map") else {
        return body.to_string();
    };
    let Some(newline) = body[start..].find('\n') else {
        return body.to_string();
    };
    let content = start + newline + 1;
    let end = body[content..]
        .find("```")
        .map(|i| content + i)
        .unwrap_or(body.len());
    let inner = &body[content..end];
    let mut found = false;
    let mut out = String::new();
    for line in inner.split_inclusive('\n') {
        if line.trim_start().starts_with(&format!("{field}:")) {
            if !value.is_empty() {
                out.push_str(&format!("{field}: {value}\n"));
            }
            found = true;
        } else {
            out.push_str(line);
        }
    }
    if !found && !value.is_empty() {
        out = format!("{field}: {value}\n{out}");
    }
    format!("{}{}{}", &body[..content], out, &body[end..])
}

pub struct NewNote<'a> {
    pub folder: &'a str,
    pub name: &'a str,
    pub template: &'a str,
    pub art: ArtChoice,
    pub map_kind: &'a str,
    pub hide_bundled: bool,
}

pub fn create_note(campaign: &Campaign, options: NewNote<'_>) -> Result<String> {
    create_note_with_shop(campaign, options, None)
}

/// Create a note, optionally choosing the type of a new D&D shop independently of its artwork.
pub fn create_note_with_shop(
    campaign: &Campaign,
    options: NewNote<'_>,
    shop_type: Option<&str>,
) -> Result<String> {
    let root = &campaign.folder;
    if options.name.trim().is_empty() {
        return Err(error("Enter a name for the note"));
    }
    let template = options.template;
    if !TEMPLATES.iter().any(|(id, _)| *id == template) {
        return Err(error("Unknown note template"));
    }
    let dir = checked_path(root, options.folder)?;
    fs::create_dir_all(&dir)?;
    let file = unique_name(
        &dir,
        &note_file_name(options.folder, options.name, template),
    );
    let sanitized = sanitize_name(options.name);
    let title = strip_md(&sanitized).to_string();
    if template == "nightsheet" {
        crate::template_upgrade::refresh_night_sheet(root)?;
    }
    let mut body = if template == "blank" {
        format!("# {}\n", display_title(&title))
    } else {
        fill_template(
            root,
            &find_template(root, campaign.system, template),
            template,
            &title,
        )
    };

    let mut art = options.art;
    if art == ArtChoice::Auto {
        art = ArtChoice::None;
        if matches!(template, "place" | "shop" | "faction") {
            let folded = fold_art_name(&title);
            if let Some(hit) = stock_art(template).into_iter().find(|item| {
                fold_art_name(&item.id) == folded
                    || fold_art_name(&item.title) == folded
                    || item.aliases.iter().any(|a| fold_art_name(a) == folded)
            }) {
                art = ArtChoice::Stock(hit.id);
            }
        }
    }

    if template == "map" || accepts_portrait(template) {
        let art_rel = if template == "map" && options.folder.is_empty() {
            "Maps/Art".to_string()
        } else {
            art_folder(options.folder)
        };
        let source = match &art {
            ArtChoice::Existing(rel) => Some(checked_path(root, rel)?),
            ArtChoice::Import(path) => Some(path.clone()),
            ArtChoice::Stock(id) => Some(
                find_resource_art("stock-art", id)
                    .ok_or_else(|| error(format!("Stock artwork was not found: {id}")))?,
            ),
            _ => None,
        };
        let mut image = None;
        if let ArtChoice::Existing(rel) = &art {
            if template == "map" {
                image = Some(rel.clone());
            }
        }
        if image.is_none() {
            if let Some(source) = source {
                let ext = extension(&source.to_string_lossy()).to_lowercase();
                if !source.is_file() || !is_image_ext(&ext) {
                    return Err(error("Choose an image file"));
                }
                let art_dir = checked_path(root, &art_rel)?;
                fs::create_dir_all(&art_dir)?;
                let name = unique_name(
                    &art_dir,
                    &format!("{}{ext}", sanitize_name(&display_title(&title))),
                );
                fs::copy(&source, art_dir.join(&name))?;
                image = Some(name);
            }
        }
        if let Some(image) = image {
            if template == "map" {
                body = set_map_field(&body, "image", &image);
            } else {
                body = set_portrait(&body, &image);
            }
        } else if campaign.system == SystemId::Dnd5e
            && !options.hide_bundled
            && matches!(template, "monster" | "gear")
        {
            let folder = if template == "monster" {
                "srd-portraits"
            } else {
                "srd-items"
            };
            let name = display_title(&title);
            if copy_bundled_art(root, options.folder, folder, &name)?.is_some() {
                body = mark_bundled(&body, "bundled-srd");
            }
        }
    }
    if template == "map" && matches!(options.map_kind, "region" | "world") {
        body = set_map_field(&body, "kind", options.map_kind);
    }
    if template == "shop" && campaign.system == SystemId::Dnd5e {
        let chosen = shop_type.filter(|s| !s.trim().is_empty()).or(match &art {
            ArtChoice::Stock(id) => Some(id.as_str()),
            _ => None,
        });
        body = crate::shop::initialize(&body, &title, chosen, &mut || rand::random::<f64>());
    }
    if template == "map" && matches!(options.map_kind, "region" | "world") {
        body = set_map_field(&body, "kind", options.map_kind);
    }
    write_new(&dir.join(&file), body.as_bytes())?;
    Ok(join_rel(options.folder, &file))
}

/// Stock artwork category for an existing place, shop, or faction sheet.
pub fn sheet_stock_group(path: &str, markdown: &str) -> Option<&'static str> {
    if !is_note_ext(&extension(path)) {
        return None;
    }
    if crate::wiki::path_has_folder(path, "factions") {
        return Some("faction");
    }
    if crate::wiki::path_has_folder(path, "places") {
        return Some(if crate::shop::looks_like_shop(markdown) {
            "shop"
        } else {
            "place"
        });
    }
    let kind = re(r"(?m)^\s*(?:>\s*)?\[!(place|location|site|shop|inn|store|faction)\]")
        .captures(&markdown.to_lowercase())?
        .get(1)?
        .as_str()
        .to_string();
    Some(match kind.as_str() {
        "faction" => "faction",
        "shop" | "inn" | "store" => "shop",
        _ => "place",
    })
}

/// Copy bundled stock artwork into the campaign and return the updated sheet.
pub fn apply_stock_art(
    root: &Path,
    system: SystemId,
    path: &str,
    markdown: &str,
    id: &str,
) -> Result<String> {
    let group = sheet_stock_group(path, markdown)
        .ok_or_else(|| error("This sheet does not use stock artwork"))?;
    if !stock_art(group).iter().any(|item| item.id == id) {
        return Err(error("Choose stock artwork for this type of sheet"));
    }
    let source = find_resource_art("stock-art", id)
        .ok_or_else(|| error(format!("Stock artwork was not found: {id}")))?;
    let bytes = fs::read(&source)?;
    let art_dir = checked_path(root, &art_folder(parent(path)))?;
    fs::create_dir_all(&art_dir)?;
    let base = format!(
        "{}{}",
        sanitize_name(&display_title(&stem(path))),
        extension(&source.to_string_lossy()).to_lowercase()
    );
    let existing = art_dir.join(&base);
    let name = if fs::read(&existing).ok().as_deref() == Some(bytes.as_slice()) {
        base
    } else {
        let name = unique_name(&art_dir, &base);
        write_new(&art_dir.join(&name), &bytes)?;
        name
    };
    let mut next = set_portrait(markdown, &name);
    if system == SystemId::Dnd5e && crate::shop::looks_like_shop(markdown) {
        let title = &crate::shop::catalog(id).title;
        next = re(r"(?i)(\|\s*\*\*Type\*\*\s*\|\s*)([^|]*)(\|)")
            .replace(&next, |caps: &regex::Captures<'_>| {
                format!("{}{} {}", &caps[1], title, &caps[3])
            })
            .into_owned();
    }
    Ok(next)
}

fn copy_bundled_art(
    root: &Path,
    folder: &str,
    resource: &str,
    name: &str,
) -> Result<Option<String>> {
    let Some(source) = find_resource_art(resource, name) else {
        return Ok(None);
    };
    let art_dir = checked_path(root, &art_folder(folder))?;
    fs::create_dir_all(&art_dir)?;
    let dest_name = format!(
        "{}{}",
        sanitize_name(name),
        extension(&source.to_string_lossy())
    );
    let dest = art_dir.join(&dest_name);
    if !exists(&dest) {
        fs::copy(source, dest)?;
    }
    Ok(Some(dest_name))
}

pub fn create_folder(root: &Path, folder: &str, name: &str) -> Result<String> {
    if name.trim().is_empty() {
        return Err(error("Enter a folder name"));
    }
    let clean = sanitize_name(name);
    if crate::layout::should_hide_from_file_tree(&clean) {
        return Err(error("That folder name is reserved"));
    }
    let rel = join_rel(folder, &clean);
    let path = checked_path(root, &rel)?;
    fs::create_dir_all(checked_path(root, folder)?)?;
    fs::create_dir(path)?;
    Ok(rel)
}

pub fn rewrite_duplicate(source: &str, from: &str, to: &str) -> String {
    let from = display_title(from);
    let to = display_title(to);
    if from.is_empty() || from == to {
        return source.to_string();
    }
    let escaped = regex::escape(&from);
    let mut out = source.to_string();
    let replacements = [
        (
            format!(r"(?m)^#\s+\*?{escaped}\*?\s*$"),
            format!("# *{to}*"),
        ),
        (
            format!(r"(?m)^name:\s*{escaped}\s*$"),
            format!("name: {to}"),
        ),
        (format!(r"\[\[{escaped}(\]\]|\|)"), format!("[[{to}$1")),
    ];
    // Keep embedded images attached to the original artwork unless the image itself was copied.
    for (pattern, replacement) in replacements {
        if let Ok(regex) = Regex::new(&pattern) {
            if pattern.starts_with(r"\[\[") {
                let mut result = String::new();
                let mut last = 0;
                for caps in regex.captures_iter(&out) {
                    let m = caps.get(0).unwrap();
                    result.push_str(&out[last..m.start()]);
                    if m.start() > 0 && out.as_bytes()[m.start() - 1] == b'!' {
                        result.push_str(m.as_str());
                    } else {
                        result.push_str(&format!("[[{to}{}", &caps[1]));
                    }
                    last = m.end();
                }
                result.push_str(&out[last..]);
                out = result;
            } else {
                out = regex
                    .replace_all(&out, regex::NoExpand(&replacement))
                    .into_owned();
            }
        }
    }
    out
}

pub fn duplicate(root: &Path, relative: &str, name: &str) -> Result<String> {
    let source = checked_path(root, relative)?;
    if !source.is_file() {
        return Err(error("Choose a file to duplicate"));
    }
    let dir = source.parent().ok_or_else(|| error("Invalid path"))?;
    let ext = extension(relative);
    let old = stem(relative);
    let mut wanted = if name.trim().is_empty() {
        format!("{old} copy")
    } else {
        sanitize_name(name)
    };
    if !ext.is_empty()
        && wanted.len() > ext.len()
        && wanted.is_char_boundary(wanted.len() - ext.len())
        && wanted[wanted.len() - ext.len()..].eq_ignore_ascii_case(&ext)
    {
        wanted.truncate(wanted.len() - ext.len());
    }
    let file = unique_name(dir, &format!("{wanted}{ext}"));
    let dest = dir.join(&file);
    if is_note_ext(&ext) {
        let text = fs::read_to_string(&source)?;
        let text = rewrite_duplicate(&text, &old, &stem(&file));
        write_new(&dest, text.as_bytes())?;
    } else {
        let bytes = fs::read(&source)?;
        write_new(&dest, &bytes)?;
    }
    Ok(join_rel(parent(relative), &file))
}

fn protected(relative: &str) -> bool {
    relative.is_empty() || crate::layout::is_hidden_campaign_file(file_name(relative))
}

pub fn rename(root: &Path, relative: &str, name: &str) -> Result<String> {
    if protected(relative) {
        return Err(error("This file cannot be renamed"));
    }
    if name.trim().is_empty() {
        return Err(error("Enter a new name"));
    }
    let source = checked_path(root, relative)?;
    let mut clean = sanitize_name(name);
    if source.is_file() {
        let ext = extension(relative);
        if !ext.is_empty() && !clean.to_lowercase().ends_with(&ext.to_lowercase()) {
            clean.push_str(&ext);
        }
    }
    if crate::layout::should_hide_from_file_tree(&clean) {
        return Err(error("That name is reserved"));
    }
    move_to(root, relative, &join_rel(parent(relative), &clean))
}

pub fn move_into(root: &Path, relative: &str, folder: &str) -> Result<String> {
    if protected(relative) {
        return Err(error("This file cannot be moved"));
    }
    if folder == parent(relative) {
        return Ok(relative.to_string());
    }
    if folder == relative || folder.starts_with(&format!("{relative}/")) {
        return Err(error("A folder cannot be moved into itself"));
    }
    if !checked_path(root, folder)?.is_dir() {
        return Err(error("The destination folder does not exist"));
    }
    move_to(root, relative, &join_rel(folder, file_name(relative)))
}

fn move_to(root: &Path, relative: &str, target: &str) -> Result<String> {
    let source = checked_path(root, relative)?;
    let dest = checked_path(root, target)?;
    if relative == target {
        return Ok(target.to_string());
    }
    let case_only = relative.to_lowercase() == target.to_lowercase();
    if exists(&dest) && !case_only {
        return Err(error(format!("{} already exists", file_name(target))));
    }
    fs::rename(&source, &dest)?;

    // Update wiki links that name the moved note or use its full path.
    let is_dir = dest.is_dir();
    let old_stem = stem(relative);
    let new_stem = stem(target);
    let link = re(r"(!?\[\[)([^\]\n|#]+)([^\]\n]*)(\]\])");
    let old_no_ext = relative
        .strip_suffix(&extension(relative))
        .unwrap_or(relative);
    let new_ext = extension(target);
    let new_no_ext = target.strip_suffix(&new_ext).unwrap_or(target);
    for entry in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_dir()
                || !should_skip_campaign_dir(&e.file_name().to_string_lossy())
        })
        .flatten()
    {
        if !entry.file_type().is_file() || !is_note_ext(&extension(&entry.path().to_string_lossy()))
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(entry.path()) else {
            continue;
        };
        let mut changed = false;
        let next = link.replace_all(&text, |caps: &regex::Captures<'_>| {
            let value = caps[2].trim();
            let replacement = if is_dir {
                value
                    .strip_prefix(&format!("{relative}/"))
                    .map(|rest| format!("{target}/{rest}"))
            } else if value == relative {
                Some(target.to_string())
            } else if value == old_no_ext && relative.contains('/') {
                Some(new_no_ext.to_string())
            } else if value == file_name(relative) {
                Some(file_name(target).to_string())
            } else if is_note_ext(&extension(relative)) && value == old_stem {
                Some(new_stem.clone())
            } else {
                None
            };
            match replacement {
                Some(replacement) => {
                    changed = true;
                    format!("{}{}{}{}", &caps[1], replacement, &caps[3], &caps[4])
                }
                None => caps[0].to_string(),
            }
        });
        if changed {
            fs::write(entry.path(), next.as_bytes())?;
        }
    }
    Ok(target.to_string())
}

pub fn delete(root: &Path, relative: &str) -> Result<()> {
    if protected(relative) {
        return Err(error("This file cannot be deleted"));
    }
    let path = checked_path(root, relative)?;
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file() && !meta.file_type().is_symlink() {
        return Err(error("Only files can be deleted"));
    }
    fs::remove_file(path)
}

pub fn import(root: &Path, folder: &str, sources: &[PathBuf], art: bool) -> Result<Vec<String>> {
    let folder = if art {
        art_folder(folder)
    } else {
        folder.to_string()
    };
    let dir = checked_path(root, &folder)?;
    fs::create_dir_all(&dir)?;
    let mut paths = Vec::new();
    for source in sources {
        if !source.is_file() {
            return Err(error(format!("{} is not a file", source.display())));
        }
        let original = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        if art && !is_image_ext(&extension(&original)) {
            return Err(error(format!("{original} is not an image")));
        }
        let mut name = sanitize_name(&original);
        if crate::layout::should_hide_from_file_tree(&name) {
            name = format!("Imported {name}");
        }
        let name = unique_name(&dir, &name);
        let bytes = fs::read(source)?;
        write_new(&dir.join(&name), &bytes)?;
        paths.push(join_rel(&folder, &name));
    }
    Ok(paths)
}

pub fn save_lookup(
    campaign: &Campaign,
    folder_key: &str,
    subfolder: Option<&str>,
    name: &str,
    contents: &str,
    school: &str,
    hide_bundled: bool,
) -> Result<(String, bool)> {
    let root = &campaign.folder;
    let fallback = match folder_key {
        "bestiary" => "Bestiary",
        "spells" => "Spells",
        "gear" => "Gear",
        "reference" => "Reference",
        _ => return Err(error("Unknown library folder")),
    };
    let mut folder = layout_folder(root, folder_key, fallback);
    if let Some(sub) = subfolder {
        folder = join_rel(&folder, sub);
    }
    let dir = checked_path(root, &folder)?;
    fs::create_dir_all(&dir)?;
    let file = note_file_name(&folder, name, "blank");
    let dest = checked_path(root, &join_rel(&folder, &file))?;
    let relative = join_rel(&folder, &file);
    if exists(&dest) {
        return Ok((relative, true));
    }
    let mut body = contents.trim().to_string();
    if body.is_empty() {
        return Err(error("This entry has no content to save"));
    }
    body.push('\n');
    if matches!(folder_key, "bestiary" | "spells" | "gear") {
        let (resource, art_name) = match folder_key {
            "bestiary" => ("srd-portraits", name),
            "spells" => ("srd-schools", school),
            _ => ("srd-items", name),
        };
        if !hide_bundled && !art_name.is_empty() {
            copy_bundled_art(root, &folder, resource, art_name)?;
        }
        body = mark_bundled(&body, "bundled-srd");
    }
    write_new(&dest, body.as_bytes())?;
    Ok((relative, false))
}

/// Prepare a folder chosen by the DM, preserving existing campaign metadata.
pub fn prepare_campaign(root: &Path, new: Option<(SystemId, &str, &str)>) -> Result<()> {
    if !root.is_dir() {
        return Err(error("That folder does not exist"));
    }
    let metadata = root.join("campaign.json");
    if metadata.is_file() {
        let raw = fs::read_to_string(&metadata)?;
        let value: Value = serde_json::from_str(&raw)
            .map_err(|e| error(format!("Could not read campaign.json: {e}")))?;
        if !value.is_object() {
            return Err(error("campaign.json is not an object"));
        }
    }
    let had_core = ["sessions", "party", "npcs", "bestiary"]
        .iter()
        .any(|key| root.join(layout_folder(root, key, "__missing__")).is_dir());
    crate::campaign::ensure_layout(root)?;
    let start = layout_folder(root, "start here", "Start Here");
    let overview = root.join(&start).join("Overview.md");
    if !overview.exists() && root.join("Overview.md").is_file() {
        fs::create_dir_all(root.join(&start))?;
        fs::rename(root.join("Overview.md"), &overview)?;
    }
    let folder_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Campaign")
        .to_string();
    let prior = crate::settings::campaign_settings(root);
    let system = new
        .map(|(system, _, _)| system)
        .unwrap_or_else(|| SystemId::parse(prior["system"].as_str()));
    if let Some((system, theme, name)) = new {
        let name = if name.trim().is_empty() {
            folder_name.as_str()
        } else {
            name.trim()
        };
        let mut changes = vec![
            ("system", Value::from(system.as_str())),
            ("theme", Value::from(theme)),
        ];
        if !name.is_empty() {
            changes.push(("name", Value::from(name)));
        }
        if theme == "scifi" {
            changes.push(("holoPortraits", Value::Bool(true)));
        }
        if theme == "matrix" {
            changes.push(("digitalRain", Value::Bool(true)));
        }
        crate::settings::patch_objects(&metadata, &changes)?;
    } else if !had_core || !metadata.is_file() {
        let name = prior["name"].as_str().unwrap_or(&folder_name).to_string();
        crate::settings::patch_objects(
            &metadata,
            &[
                ("name", Value::from(name)),
                ("system", Value::from(system.as_str())),
                (
                    "theme",
                    Value::from(prior["theme"].as_str().unwrap_or("classic")),
                ),
            ],
        )?;
    }
    if (new.is_some() || !had_core) && !overview.exists() {
        fs::create_dir_all(root.join(&start))?;
        let saved = crate::settings::campaign_settings(root);
        let name = saved["name"].as_str().unwrap_or(&folder_name);
        let text = bundled()["systems"][system.as_str()]["overview"]
            .as_str()
            .unwrap_or("# {{campaign}}\n")
            .replace("{{campaign}}", name);
        write_new(&overview, text.as_bytes())?;
    }
    crate::template_upgrade::upgrade(root)?;
    Ok(())
}

pub fn flatten_files(tree: &[CampaignTreeNode]) -> Vec<&CampaignTreeNode> {
    fn walk<'a>(nodes: &'a [CampaignTreeNode], out: &mut Vec<&'a CampaignTreeNode>) {
        for node in nodes {
            if node.kind == "dir" {
                if let Some(children) = &node.children {
                    walk(children, out);
                }
            } else {
                out.push(node);
            }
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out);
    out
}

pub fn flatten_folders(tree: &[CampaignTreeNode]) -> Vec<String> {
    let mut out = vec![String::new()];
    fn walk(nodes: &[CampaignTreeNode], out: &mut Vec<String>) {
        for node in nodes {
            if node.kind == "dir" {
                out.push(node.relative_path.clone());
                if let Some(children) = &node.children {
                    walk(children, out);
                }
            }
        }
    }
    walk(tree, &mut out);
    out
}

pub fn search_display_name(name: &str) -> String {
    let ext = extension(name).to_lowercase();
    let known = matches!(
        ext.as_str(),
        ".md"
            | ".markdown"
            | ".txt"
            | ".json"
            | ".png"
            | ".jpg"
            | ".jpeg"
            | ".webp"
            | ".gif"
            | ".svg"
            | ".bmp"
            | ".pdf"
            | ".mp3"
            | ".ogg"
            | ".wav"
            | ".m4a"
            | ".flac"
            | ".webm"
            | ".aac"
    );
    let base = if known { stem(name) } else { name.to_string() };
    base.replace(['-', '_'], " ")
}

fn fold_search(value: &str) -> String {
    let lower = value.to_lowercase().replace(['—', '–', '−'], "-");
    let lower = re(r"^pc\s*-+\s*").replace(&lower, "");
    lower
        .replace(['_', '/', '\\'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone)]
pub struct FileSearchHit {
    pub node: CampaignTreeNode,
    pub score: u32,
    pub snippet: Option<String>,
}

pub fn search_files(campaign: &Campaign, query: &str, include_content: bool) -> Vec<FileSearchHit> {
    let q = fold_search(query);
    if q.is_empty() {
        return Vec::new();
    }
    let parts: Vec<&str> = q.split(' ').collect();
    let mut hits = Vec::new();
    let mut seen = HashSet::new();
    for node in flatten_files(&campaign.tree) {
        let label = fold_search(&search_display_name(&node.name));
        let path = fold_search(&node.relative_path);
        let name = fold_search(&node.name);
        let mut score = if label == q || name == q {
            100
        } else if label.starts_with(&q) {
            80
        } else if label.contains(&q) {
            60
        } else if path.contains(&q) {
            40
        } else if parts.iter().all(|p| label.contains(p) || path.contains(p)) {
            30
        } else {
            0
        };
        let mut snippet = None;
        if score == 0 && include_content && is_note_ext(&extension(&node.name)) {
            if let Ok(text) = crate::campaign::read_note(&campaign.folder, &node.relative_path) {
                let folded = text.to_lowercase();
                if parts.iter().all(|p| folded.contains(p) || path.contains(p)) {
                    score = 10;
                    snippet = text
                        .lines()
                        .find(|line| {
                            let line = line.to_lowercase();
                            parts.iter().any(|p| line.contains(p))
                        })
                        .map(|line| excerpt(line, parts[0]));
                }
            }
        }
        if score > 0 && seen.insert(node.relative_path.clone()) {
            hits.push(FileSearchHit {
                node: node.clone(),
                score,
                snippet,
            });
        }
    }
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                let rank = |h: &FileSearchHit| {
                    if is_note_ext(&extension(&h.node.name)) {
                        0
                    } else {
                        1
                    }
                };
                rank(a).cmp(&rank(b))
            })
            .then_with(|| {
                a.node
                    .relative_path
                    .split('/')
                    .count()
                    .cmp(&b.node.relative_path.split('/').count())
            })
            .then_with(|| {
                search_display_name(&a.node.name)
                    .to_lowercase()
                    .cmp(&search_display_name(&b.node.name).to_lowercase())
            })
            .then_with(|| a.node.relative_path.cmp(&b.node.relative_path))
    });
    hits
}

fn excerpt(line: &str, term: &str) -> String {
    let line = line.trim().trim_start_matches(['#', '>', '-', '*', ' ']);
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= 100 {
        return line.to_string();
    }
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let term: Vec<char> = term.chars().collect();
    let at = lower
        .windows(term.len().max(1))
        .position(|w| w == term.as_slice())
        .unwrap_or(0);
    let start = at.saturating_sub(25);
    let end = (start + 100).min(chars.len());
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        chars[start..end].iter().collect::<String>(),
        if end < chars.len() { "…" } else { "" }
    )
}

pub fn next_file(campaign: &Campaign, current: &str) -> Option<String> {
    let folder = parent(current);
    let files: Vec<&CampaignTreeNode> = flatten_files(&campaign.tree)
        .into_iter()
        .filter(|n| parent(&n.relative_path) == folder)
        .collect();
    let index = files.iter().position(|n| n.relative_path == current)?;
    files.get(index + 1).map(|n| n.relative_path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::load_campaign;

    fn campaign() -> (tempfile::TempDir, Campaign) {
        let dir = tempfile::tempdir().unwrap();
        prepare_campaign(dir.path(), Some((SystemId::Pf2e, "light", "Night Watch"))).unwrap();
        let campaign = load_campaign(dir.path()).unwrap();
        (dir, campaign)
    }

    #[test]
    fn creates_templates_and_preserves_existing_notes() {
        let (dir, campaign) = campaign();
        assert_eq!(campaign.name, "Night Watch");
        assert_eq!(campaign.theme, "light");
        let make = |template: &str, folder: &str, name: &str| {
            create_note(
                &campaign,
                NewNote {
                    folder,
                    name,
                    template,
                    art: ArtChoice::None,
                    map_kind: "region",
                    hide_bundled: true,
                },
            )
            .unwrap()
        };
        let pc = make("player", "Party", "Mara");
        assert_eq!(pc, "Party/PC — Mara.md");
        assert_eq!(make("player", "Party", "Mara"), "Party/PC — Mara 2.md");
        let session = make("nightsheet", "Sessions", "Session 1");
        let text = fs::read_to_string(dir.path().join(session)).unwrap();
        assert!(text.contains("PC — Mara"));
        assert!(!text.contains("{{party}}"));
        let map = make("map", "Maps", "Valley");
        assert!(fs::read_to_string(dir.path().join(map))
            .unwrap()
            .contains("kind: region"));
    }

    #[test]
    fn creates_dnd_shops_with_selected_type_stock_and_services() {
        let (dir, mut campaign) = campaign();
        fn options<'a>(name: &'a str, art: ArtChoice) -> NewNote<'a> {
            NewNote {
                folder: "Places",
                name,
                template: "shop",
                art,
                map_kind: "",
                hide_bundled: true,
            }
        }
        let other = create_note(&campaign, options("Other system", ArtChoice::None)).unwrap();
        let other = fs::read_to_string(dir.path().join(other)).unwrap();
        assert!(other.contains("## Wares"));

        campaign.system = SystemId::Dnd5e;
        let mut checked = 0;
        for cat in crate::shop::catalogs() {
            let name = format!("Shop {checked}");
            let path =
                create_note_with_shop(&campaign, options(&name, ArtChoice::None), Some(&cat.id))
                    .unwrap();
            let text = fs::read_to_string(dir.path().join(path)).unwrap();
            assert_eq!(
                crate::shop::shop_type(&text).as_deref(),
                Some(cat.title.as_str())
            );
            let shops = crate::shop::shops(&text);
            let stock = crate::shop::parse_stock(&text, &shops[0]);
            assert!(!stock.is_empty(), "{text}");
            assert!(stock.iter().all(|s| s.name != "Item Name"), "{text}");
            assert!(!text.contains("What they will / will not do"), "{text}");
            assert!(text.contains(&cat.tagline), "{text}");
            assert!(text.contains("Real inventory"), "{text}");
            checked += 1;
        }
        assert!(checked > 1);

        let stock = create_note(
            &campaign,
            options("Stock choice", ArtChoice::Stock("Forge".into())),
        )
        .unwrap();
        let text = fs::read_to_string(dir.path().join(stock)).unwrap();
        assert_eq!(
            crate::shop::shop_type(&text).unwrap(),
            crate::shop::catalog("Forge").title
        );

        for (name, expected) in [("Forge", "Forge"), ("Unnamed business", "General Store")] {
            let path = create_note(&campaign, options(name, ArtChoice::None)).unwrap();
            let text = fs::read_to_string(dir.path().join(path)).unwrap();
            assert_eq!(
                crate::shop::shop_type(&text).unwrap(),
                crate::shop::catalog(expected).title
            );
        }
        let custom = crate::shop::initialize(
            "# Shop\n\n[!shop]\n[!/shop]\n",
            "Shop",
            Some("Forge"),
            &mut || 0.5,
        );
        assert_eq!(
            crate::shop::shop_type(&custom).unwrap(),
            crate::shop::catalog("Forge").title
        );
    }

    #[test]
    fn reuses_legacy_root_gear_folders() {
        for legacy in ["Equipment", "Magic Items", "Magic Item"] {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join(legacy)).unwrap();
            fs::write(dir.path().join(legacy).join("Rope.md"), "# Rope\n").unwrap();
            prepare_campaign(dir.path(), Some((SystemId::Dnd5e, "classic", "Old"))).unwrap();
            assert!(!dir.path().join("Gear").exists());
            assert_eq!(layout_folder(dir.path(), "gear", "Gear"), legacy);
            assert_eq!(folder_kind(legacy).as_deref(), Some("gear"));
            assert!(templates_for_folder(legacy)
                .iter()
                .any(|(id, _)| *id == "gear"));
            assert!(dir.path().join(legacy).join("Rope.md").is_file());

            let campaign = load_campaign(dir.path()).unwrap();
            let (saved, _) = save_lookup(
                &campaign,
                "gear",
                Some("Weapons"),
                "Sword",
                "# Sword",
                "",
                true,
            )
            .unwrap();
            assert_eq!(saved, format!("{legacy}/Weapons/Sword.md"));

            fs::create_dir(dir.path().join("Gear")).unwrap();
            assert_eq!(layout_folder(dir.path(), "gear", "Gear"), "Gear");
        }
    }

    #[test]
    fn duplicates_renames_moves_imports_and_deletes() {
        let (dir, _) = campaign();
        let root = dir.path();
        fs::write(root.join("Places/Tower.md"), "# Tower\n").unwrap();
        fs::write(root.join("Sessions/One.md"), "# One\n\n[[Tower]]\n").unwrap();
        let copy = duplicate(root, "Places/Tower.md", "Tower copy").unwrap();
        assert!(fs::read_to_string(root.join(&copy))
            .unwrap()
            .contains("Tower copy"));
        let renamed = rename(root, "Places/Tower.md", "Keep").unwrap();
        assert_eq!(renamed, "Places/Keep.md");
        assert!(fs::read_to_string(root.join("Sessions/One.md"))
            .unwrap()
            .contains("[[Keep]]"));
        let folder = create_folder(root, "", "Ruins").unwrap();
        let moved = move_into(root, &renamed, &folder).unwrap();
        assert_eq!(moved, "Ruins/Keep.md");
        assert!(move_into(root, "Ruins", "Ruins").is_err());
        let imported = import(root, "Ruins", &[root.join(&moved)], false).unwrap();
        assert_eq!(imported, vec!["Ruins/Keep 2.md"]);
        delete(root, &moved).unwrap();
        assert!(!root.join(moved).exists());
        assert!(delete(root, "../outside.md").is_err());
        assert!(delete(root, "campaign.json").is_err());
    }

    #[test]
    fn switches_existing_sheets_to_stock_artwork() {
        let (dir, campaign) = campaign();
        let root = dir.path();
        let path = "Places/Old Keep.md";
        let original = "# Old Keep\n[!place]\n![[Custom.png]]\n\nA quiet ruin.\n[!/place]\n";
        fs::write(root.join(path), original).unwrap();
        let first = apply_stock_art(root, campaign.system, path, original, "Castle").unwrap();
        assert!(!first.contains("Custom.png"));
        assert!(first.contains("![[Old Keep."));
        assert!(first.contains("A quiet ruin."));
        let second = apply_stock_art(root, campaign.system, path, &first, "Forest").unwrap();
        assert_ne!(first, second);
        assert!(
            root.join("Places/Art/Old Keep 2.webp").exists()
                || fs::read_dir(root.join("Places/Art")).unwrap().count() == 2
        );
        assert!(apply_stock_art(root, campaign.system, path, &second, "Cult").is_err());
    }

    #[test]
    fn ranks_visible_files_and_finds_note_text() {
        let (dir, _) = campaign();
        let root = dir.path();
        fs::write(
            root.join("Places/Old Well.md"),
            "# Old Well\nA silver lantern hangs here.\n",
        )
        .unwrap();
        fs::write(root.join("Places/Well.md"), "# Well\n").unwrap();
        fs::create_dir_all(root.join(".trash")).unwrap();
        fs::write(root.join(".trash/Well.md"), "hidden").unwrap();
        let campaign = load_campaign(root).unwrap();
        let hits = search_files(&campaign, "well", true);
        assert_eq!(hits[0].node.relative_path, "Places/Well.md");
        assert!(hits
            .iter()
            .all(|h| !h.node.relative_path.starts_with(".trash")));
        let content = search_files(&campaign, "silver lantern", true);
        assert_eq!(content.len(), 1);
        assert!(content[0]
            .snippet
            .as_deref()
            .unwrap()
            .contains("silver lantern"));
        assert!(search_files(&campaign, "silver lantern", false).is_empty());
    }
}
