//! Improvise reference, NPC generation, and curated links shared with the original console.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Result;
use std::path::PathBuf;
use std::sync::OnceLock;

use regex::NoExpand;
use serde::Deserialize;

use crate::campaign::Campaign;
use crate::files::{self, re};
use crate::layout::{canonical_folder, is_image_ext, SystemId};

#[derive(Debug, Deserialize)]
pub struct Data {
    pub improvise: Improvise,
    pub npc: NpcData,
    pub links: Vec<LinkCategory>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Improvise {
    pub potions: Vec<Potion>,
    pub damage: Vec<Damage>,
    pub severity: Vec<Severity>,
    pub falling_max: u32,
}

#[derive(Debug, Deserialize)]
pub struct Potion {
    pub id: String,
    pub rarity: String,
    pub dice: String,
    pub average: u32,
}

impl Potion {
    pub fn short_name(&self) -> String {
        let mut chars = self.id.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Damage {
    pub dice: String,
    pub average: u32,
    pub cue: String,
}

#[derive(Debug, Deserialize)]
pub struct Severity {
    pub levels: String,
    pub setback: String,
    pub dangerous: String,
    pub deadly: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NpcData {
    pub catalogs: BTreeMap<String, Catalog>,
    pub flavor_options: Vec<FlavorOption>,
    pub flavors: BTreeMap<String, NameList>,
    pub portrait_races: Vec<String>,
    pub stats: Vec<StatOption>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub picker_label: String,
    pub lists: Vec<NameList>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NameList {
    pub id: String,
    pub label: String,
    pub given_any: Vec<String>,
    #[serde(default)]
    pub given_feminine: Vec<String>,
    #[serde(default)]
    pub given_masculine: Vec<String>,
    #[serde(default)]
    pub family: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct FlavorOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Deserialize)]
pub struct StatOption {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub fence: Option<String>,
    pub cr: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LinkCategory {
    pub id: String,
    pub title: String,
    pub links: Vec<Link>,
}

#[derive(Debug, Deserialize)]
pub struct Link {
    pub id: String,
    pub title: String,
    pub url: String,
    pub blurb: String,
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/dm-tools.json")).expect("bundled DM tools data")
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Falling {
    pub expr: String,
    pub dice_count: u32,
    pub capped: bool,
    pub feet: f64,
}

pub fn falling_damage(feet: &str) -> Falling {
    let none = Falling {
        expr: String::new(),
        dice_count: 0,
        capped: false,
        feet: 0.0,
    };
    let Ok(n) = feet.trim().parse::<f64>() else {
        return none;
    };
    if !n.is_finite() || n <= 0.0 {
        return none;
    }
    // JavaScript rounds positive halfway values up, as does f64::round here.
    let rounded = n.round();
    let max = data().improvise.falling_max;
    let count = (rounded / 10.0).floor();
    let dice_count = count.min(f64::from(max)) as u32;
    Falling {
        expr: if dice_count > 0 {
            format!("{dice_count}d6")
        } else {
            String::new()
        },
        dice_count,
        capped: count > f64::from(max),
        feet: rounded,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NameStyle {
    #[default]
    Any,
    Feminine,
    Masculine,
}

impl NameStyle {
    pub const ALL: [NameStyle; 3] = [Self::Any, Self::Feminine, Self::Masculine];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Feminine => "Feminine",
            Self::Masculine => "Masculine",
        }
    }
}

pub fn catalog(system: SystemId) -> &'static Catalog {
    &data().npc.catalogs[system.as_str()]
}

pub fn name_list(system: SystemId, id: &str) -> &'static NameList {
    let catalog = catalog(system);
    catalog
        .lists
        .iter()
        .find(|list| list.id == id)
        .unwrap_or(&catalog.lists[0])
}

pub fn supports_flavors(system: SystemId) -> bool {
    system != SystemId::V5
}

pub fn flavored_list(list: &'static NameList, flavor: &str) -> &'static NameList {
    data().npc.flavors.get(flavor).unwrap_or(list)
}

impl NameList {
    pub fn has_style_splits(&self) -> bool {
        !self.given_feminine.is_empty() || !self.given_masculine.is_empty()
    }
}

fn unique<'a>(values: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for value in values {
        let value = value.trim();
        if !value.is_empty() && seen.insert(value.to_string()) {
            out.push(value.to_string());
        }
    }
    out
}

pub fn name_combinations(list: &NameList, style: NameStyle) -> Vec<String> {
    let givens = match style {
        NameStyle::Feminine if !list.given_feminine.is_empty() => unique(&list.given_feminine),
        NameStyle::Masculine if !list.given_masculine.is_empty() => unique(&list.given_masculine),
        _ => unique(
            list.given_any
                .iter()
                .chain(&list.given_feminine)
                .chain(&list.given_masculine),
        ),
    };
    let mut combinations = Vec::new();
    for given in &givens {
        if list.family.is_empty() {
            combinations.push(given.clone());
        } else {
            for family in &list.family {
                combinations.push(if family.is_empty() {
                    given.clone()
                } else {
                    format!("{given} {family}")
                });
            }
        }
    }
    unique(&combinations)
}

fn random_index(rng: &mut impl FnMut(usize) -> usize, len: usize) -> usize {
    rng(len).min(len - 1)
}

pub fn pick_names(
    list: &NameList,
    count: usize,
    style: NameStyle,
    mut rng: impl FnMut(usize) -> usize,
) -> Vec<String> {
    let pool = name_combinations(list, style);
    if pool.is_empty() {
        return Vec::new();
    }
    let mut remaining = pool.clone();
    let mut out = Vec::new();
    while out.len() < count {
        if remaining.is_empty() {
            remaining = pool.clone();
        }
        let index = random_index(&mut rng, remaining.len());
        out.push(remaining.remove(index));
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Portrait {
    pub race: String,
    pub gender: String,
    pub id: String,
}

impl Portrait {
    pub fn relative_path(&self) -> String {
        format!("{}/{}/{}.webp", self.race, self.gender, self.id)
    }

    pub fn path(&self) -> Option<PathBuf> {
        let root = portrait_root()?;
        let valid = data().npc.portrait_races.contains(&self.race)
            && matches!(self.gender.as_str(), "feminine" | "masculine")
            && self.id.len() == 2
            && self.id.chars().all(|c| c.is_ascii_digit());
        if !valid {
            return None;
        }
        let dir = root.join(&self.race).join(&self.gender);
        let webp = dir.join(format!("{}.webp", self.id));
        if webp.is_file() {
            return Some(webp);
        }
        fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
            let path = entry.path();
            (path.is_file()
                && path.file_stem().and_then(|s| s.to_str()) == Some(self.id.as_str())
                && is_image_ext(&files::extension(&path.to_string_lossy())))
            .then_some(path)
        })
    }
}

fn portrait_root() -> Option<&'static PathBuf> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| files::resource_dir("npc-portraits"))
        .as_ref()
}

pub fn portrait_race(list_id: &str) -> String {
    if data().npc.portrait_races.iter().any(|r| r == list_id) {
        list_id.to_string()
    } else {
        "other".to_string()
    }
}

pub fn pick_portraits(
    race: &str,
    style: NameStyle,
    count: usize,
    exclude: &[Portrait],
    mut rng: impl FnMut(usize) -> usize,
) -> Vec<Portrait> {
    let race = portrait_race(race);
    let genders: &[&str] = match style {
        NameStyle::Any => &["feminine", "masculine"],
        NameStyle::Feminine => &["feminine"],
        NameStyle::Masculine => &["masculine"],
    };
    let mut pool = Vec::new();
    for gender in genders {
        for i in 1..=8 {
            pool.push(Portrait {
                race: race.clone(),
                gender: (*gender).to_string(),
                id: format!("{i:02}"),
            });
        }
    }
    for i in (1..pool.len()).rev() {
        let j = random_index(&mut rng, i + 1);
        pool.swap(i, j);
    }
    pool.into_iter()
        .filter(|p| !exclude.contains(p))
        .take(count)
        .collect()
}

fn yaml_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "\"\"".into();
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || ":#[]{}&*!|>'\"%@`".contains(c))
        || trimmed.starts_with('-')
    {
        serde_json::to_string(trimmed).unwrap()
    } else {
        trimmed.to_string()
    }
}

/// Apply the original NPC generator's species, stat block, and challenge rating.
pub fn enrich_npc(markdown: &str, name: &str, species: &str, stat: Option<&str>) -> String {
    let mut next = markdown.to_string();
    let species = species.trim();
    if !species.is_empty() {
        let row = format!("| **Species** | {species} |");
        if re(r"(?m)^\|\s*\*\*Species\*\*\s*\|").is_match(&next) {
            next = re(r"(?m)^\|\s*\*\*Species\*\*\s*\|.*\|[ \t]*\r?$")
                .replace(&next, NoExpand(&row))
                .into_owned();
        } else if re(r"(?m)^\|\s*\*\*Role\*\*\s*\|").is_match(&next) {
            next = re(r"(?m)^(\|\s*\*\*Role\*\*\s*\|.*\|)([ \t]*)$")
                .replace(&next, |caps: &regex::Captures| {
                    format!("{}\n{}", &caps[1], row)
                })
                .into_owned();
        }
    }
    if let Some(stat) = stat.and_then(|id| data().npc.stats.iter().find(|s| s.id == id)) {
        if let Some(fence) = &stat.fence {
            let fence = fence.replace("{{npc-name}}", &yaml_name(name));
            let pattern = re(r"(?is)```statblock\r?\n.*?```");
            next = if pattern.is_match(&next) {
                pattern.replace(&next, NoExpand(fence.trim())).into_owned()
            } else {
                format!("{}\n\n{}\n", next.trim(), fence.trim())
            };
            if let Some(cr) = &stat.cr {
                next = re(r"(?m)^\|\s*\*\*CR\*\*\s*\|.*\|[ \t]*\r?$")
                    .replace(&next, NoExpand(&format!("| **CR** | {cr} |")))
                    .into_owned();
            }
        }
    }
    next
}

/// Create a generated NPC sheet and copy its selected portrait into the campaign.
pub fn create_npc(
    campaign: &Campaign,
    name: &str,
    species: &str,
    stat: Option<&str>,
    portrait: Option<&Portrait>,
) -> Result<String> {
    let portrait = match portrait {
        Some(portrait) => Some(
            portrait
                .path()
                .ok_or_else(|| files::error("The selected NPC portrait was not found"))?,
        ),
        None => None,
    };
    create_npc_with_file(campaign, name, species, stat, portrait)
}

fn create_npc_with_file(
    campaign: &Campaign,
    name: &str,
    species: &str,
    stat: Option<&str>,
    portrait: Option<PathBuf>,
) -> Result<String> {
    if name.trim().is_empty() {
        return Err(files::error("Enter a name for the NPC"));
    }
    let root = &campaign.folder;
    // The original generator always writes to the NPCs folder.
    let folder = "NPCs";
    let dir = files::checked_path(root, folder)?;
    fs::create_dir_all(&dir)?;
    let file = files::unique_name(&dir, &files::note_file_name(folder, name, "npc"));
    let sanitized = files::sanitize_name(name);
    let title = files::strip_md(&sanitized).to_string();
    let mut body = files::fill_template(
        root,
        &files::find_template(root, campaign.system, "npc"),
        "npc",
        &title,
    );

    let mut copied: Option<PathBuf> = None;
    if let Some(source) = portrait {
        let ext = files::extension(&source.to_string_lossy()).to_lowercase();
        if !source.is_file() || !is_image_ext(&ext) {
            return Err(files::error("The selected NPC portrait was not found"));
        }
        let art_dir = files::checked_path(root, &files::art_folder(folder))?;
        fs::create_dir_all(&art_dir)?;
        let image = files::unique_name(
            &art_dir,
            &format!(
                "{}{ext}",
                files::sanitize_name(&files::display_title(&files::stem(&file)))
            ),
        );
        let dest = art_dir.join(&image);
        let bytes = fs::read(&source)?;
        if let Err(error) = files::write_new(&dest, &bytes) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                let _ = fs::remove_file(&dest);
            }
            return Err(error);
        }
        copied = Some(dest);
        body = files::mark_bundled(&files::set_portrait(&body, &image), "bundled-ai");
    }
    let stat = if campaign.system == SystemId::Dnd5e {
        stat
    } else {
        None
    };
    body = enrich_npc(&body, name, species, stat);
    let dest = dir.join(&file);
    if let Err(error) = files::write_new(&dest, body.as_bytes()) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            let _ = fs::remove_file(&dest);
        }
        if let Some(copied) = copied {
            let _ = fs::remove_file(copied);
        }
        return Err(error);
    }
    Ok(files::join_rel(folder, &file))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedNpc {
    pub name: String,
    pub note: String,
    pub portrait: Option<String>,
}

fn fold(value: &str) -> String {
    value
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .replace(['—', '–', '−'], "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Saved campaign NPCs, with portraits resolved as in the original Quick bar.
pub fn saved_npcs(campaign: &Campaign, hide_bundled: bool) -> Vec<SavedNpc> {
    let mut files_sorted: Vec<&String> = campaign.files.iter().collect();
    files_sorted.sort();
    let images: Vec<&str> = files_sorted
        .iter()
        .map(|f| f.as_str())
        .filter(|f| is_image_ext(&files::extension(f)))
        .collect();
    let mut out = Vec::new();
    for path in files_sorted {
        let parts: Vec<&str> = path.split('/').collect();
        let in_npcs = parts[..parts.len() - 1]
            .iter()
            .any(|part| canonical_folder(part) == "npcs");
        let ext = files::extension(path).to_lowercase();
        if !in_npcs || !matches!(ext.as_str(), ".md" | ".markdown") {
            continue;
        }
        if parts
            .iter()
            .any(|part| crate::layout::should_skip_campaign_dir(part))
            || parts[..parts.len() - 1]
                .iter()
                .any(|part| crate::layout::is_templates_folder_name(part))
        {
            continue;
        }
        let stem = files::stem(path);
        if matches!(
            stem.to_lowercase().as_str(),
            "npcs" | "index" | "readme" | "roster"
        ) {
            continue;
        }
        let display = files::display_title(&stem);
        let mut candidates = vec![stem.as_str()];
        if !display.is_empty() && display != stem {
            candidates.push(display.as_str());
        }
        let mut portrait = None;
        for candidate in candidates {
            let base = fold(candidate);
            let no_ext = match base.rfind('.') {
                Some(i) => base[..i].to_string(),
                None => base.clone(),
            };
            let parent = files::parent(path);
            portrait = images
                .iter()
                .find(|img| fold(img) == base)
                .or_else(|| {
                    images
                        .iter()
                        .find(|img| fold(img) == fold(&files::join_rel(parent, candidate)))
                })
                .or_else(|| {
                    images
                        .iter()
                        .find(|img| fold(files::file_name(img)) == base)
                })
                .or_else(|| {
                    images.iter().find(|img| {
                        fold(&files::stem(img)) == no_ext && files::parent(img) == parent
                    })
                })
                .or_else(|| images.iter().find(|img| fold(&files::stem(img)) == no_ext))
                .map(|img| (*img).to_string());
            if portrait.is_some() {
                break;
            }
        }
        if hide_bundled && portrait.is_some() {
            if let Ok(markdown) = crate::campaign::read_note(&campaign.folder, path) {
                if files::has_bundled_portrait(&markdown) {
                    portrait = None;
                }
            }
        }
        out.push(SavedNpc {
            name: display,
            note: path.clone(),
            portrait,
        });
    }
    out.sort_by_key(|npc| npc.name.to_lowercase());
    out
}

/// Return a normalized URL only for links the original app allows the OS to open.
pub fn external_url(raw: &str) -> Option<String> {
    if raw.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    matches!(parsed.scheme(), "http" | "https" | "mailto").then(|| parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::{load_campaign, read_note};

    fn test_campaign(system: &str) -> (tempfile::TempDir, Campaign) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("campaign.json"),
            format!(r#"{{"name":"Test","system":"{system}"}}"#),
        )
        .unwrap();
        let campaign = load_campaign(dir.path()).unwrap();
        (dir, campaign)
    }

    #[test]
    fn calculates_falling_damage() {
        for input in ["", "abc", "-10", "0", "NaN", "inf"] {
            assert_eq!(falling_damage(input).expr, "");
        }
        assert_eq!(falling_damage("9").dice_count, 0);
        assert_eq!(falling_damage("9.5").expr, "1d6");
        assert_eq!(falling_damage("30").expr, "3d6");
        assert!(!falling_damage("200").capped);
        let capped = falling_damage("500");
        assert_eq!(capped.expr, "20d6");
        assert!(capped.capped);
        assert_eq!(falling_damage("1e100").dice_count, 20);
    }

    #[test]
    fn all_improvise_dice_can_be_rolled() {
        let d = &data().improvise;
        let mut expressions = Vec::new();
        expressions.extend(d.potions.iter().map(|p| p.dice.as_str()));
        expressions.extend(d.damage.iter().map(|p| p.dice.as_str()));
        for row in &d.severity {
            expressions.extend([
                row.setback.as_str(),
                row.dangerous.as_str(),
                row.deadly.as_str(),
            ]);
        }
        for expr in expressions {
            assert!(
                crate::dice::try_roll(expr, crate::dice::DiceMode::Normal).is_ok(),
                "{expr}"
            );
        }
    }

    #[test]
    fn generates_names_for_every_system_flavor_and_style() {
        for system in [SystemId::Dnd5e, SystemId::Pf2e, SystemId::V5] {
            for list in &catalog(system).lists {
                for flavor in &data().npc.flavor_options {
                    let roll = if supports_flavors(system) {
                        flavored_list(list, &flavor.id)
                    } else {
                        list
                    };
                    for style in NameStyle::ALL {
                        let names = pick_names(roll, 5, style, |_| 0);
                        assert_eq!(names.len(), 5, "{} {}", list.id, flavor.id);
                        assert_eq!(names.iter().collect::<HashSet<_>>().len(), 5);
                    }
                }
            }
        }
        assert_eq!(catalog(SystemId::Pf2e).picker_label, "Ancestry");
        assert_eq!(catalog(SystemId::V5).picker_label, "Name tradition");
        assert!(!supports_flavors(SystemId::V5));

        let human = name_list(SystemId::Dnd5e, "human");
        let norse = flavored_list(human, "norse");
        assert_eq!(
            pick_names(norse, 1, NameStyle::Feminine, |_| 0),
            vec!["Astrid Bloodaxe"]
        );
        assert_eq!(
            pick_names(norse, 1, NameStyle::Masculine, |_| 0),
            vec!["Bjorn Bloodaxe"]
        );
        let small = NameList {
            id: "small".into(),
            label: "Small".into(),
            given_any: vec![" One ".into(), "One".into(), "".into()],
            given_feminine: vec![],
            given_masculine: vec![],
            family: vec![],
        };
        assert_eq!(
            pick_names(&small, 3, NameStyle::Any, |_| 0),
            vec!["One", "One", "One"]
        );
    }

    #[test]
    fn picks_distinct_portraits_and_excludes_previous_picks() {
        for race in &data().npc.portrait_races {
            for style in NameStyle::ALL {
                let first = pick_portraits(race, style, 4, &[], |n| n - 1);
                let second = pick_portraits(race, style, 4, &first, |n| n - 1);
                assert_eq!(first.len(), 4);
                assert_eq!(second.len(), 4);
                assert_eq!(first.iter().collect::<HashSet<_>>().len(), 4);
                for portrait in first.iter().chain(&second) {
                    assert!(portrait.path().is_some(), "{}", portrait.relative_path());
                    if style != NameStyle::Any {
                        assert_eq!(portrait.gender, style.label().to_lowercase());
                    }
                }
                assert!(second.iter().all(|p| !first.contains(p)));
            }
        }
        assert_eq!(portrait_race("french"), "other");
    }

    #[test]
    fn saves_npcs_and_portraits_without_overwriting_existing_files() {
        let (dir, campaign) = test_campaign("dnd5e");
        let portrait = pick_portraits("elf", NameStyle::Feminine, 1, &[], |_| 0).remove(0);
        let first = create_npc(
            &campaign,
            "Mara Hale",
            "Elf",
            Some("srd-2024_guard"),
            Some(&portrait),
        )
        .unwrap();
        assert_eq!(first, "NPCs/Mara Hale.md");
        let text = read_note(dir.path(), &first).unwrap();
        assert!(text.starts_with("---\ntablesidePortrait: bundled-ai\n---\n"));
        assert!(text.contains("![[Mara Hale.webp]]"));
        assert!(text.contains("| **Species** | Elf |"));
        assert!(text.contains("| **CR** | 0.125 |"));
        assert!(text.contains("name: \"Mara Hale\""));

        let second = create_npc(
            &campaign,
            "Mara Hale",
            "Human",
            Some("srd-2024_commoner"),
            Some(&portrait),
        )
        .unwrap();
        assert_eq!(second, "NPCs/Mara Hale 2.md");
        assert_eq!(read_note(dir.path(), &first).unwrap(), text);
        assert!(read_note(dir.path(), &second)
            .unwrap()
            .contains("![[Mara Hale 2.webp]]"));
        assert_eq!(
            fs::read(dir.path().join("NPCs/Art/Mara Hale.webp")).unwrap(),
            fs::read(portrait.path().unwrap()).unwrap()
        );

        let campaign = load_campaign(dir.path()).unwrap();
        let saved = saved_npcs(&campaign, false);
        assert_eq!(saved.len(), 2);
        assert!(saved
            .iter()
            .any(|n| n.portrait.as_deref() == Some("NPCs/Art/Mara Hale.webp")));
        assert!(saved_npcs(&campaign, true)
            .iter()
            .all(|n| n.portrait.is_none()));
    }

    #[test]
    fn saves_system_specific_npcs_using_custom_templates() {
        for system in ["pf2e", "v5"] {
            let (dir, campaign) = test_campaign(system);
            let path =
                create_npc(&campaign, "Aoife", "Other", Some("srd-2024_guard"), None).unwrap();
            let text = read_note(dir.path(), &path).unwrap();
            assert!(text.contains("| **Species** | Other |"));
            assert!(!text.contains("tablesidePortrait"));
            assert!(!text.contains("Basic 5e Layout"));
            assert!(!dir.path().join("NPCs/Art").exists());
        }
        let (dir, campaign) = test_campaign("dnd5e");
        fs::create_dir(dir.path().join("Templates")).unwrap();
        let template_name = files::bundled()["templateFiles"]["npc"][0]
            .as_str()
            .unwrap();
        fs::write(
            dir.path().join("Templates").join(template_name),
            "# Custom\n\n| **Role** | Guide |\n",
        )
        .unwrap();
        let path = create_npc(&campaign, "Kit", "Gnome", Some("srd-2024_thug"), None).unwrap();
        let text = read_note(dir.path(), &path).unwrap();
        assert_eq!(
            text,
            "# Custom\n\n| **Role** | Guide |\n| **Species** | Gnome |\n"
        );
    }

    #[test]
    fn enriches_custom_sheets_and_quotes_names() {
        let text = enrich_npc("# Kit\n", "Kit", "Gnome", Some("srd-2024_noble"));
        assert!(text.starts_with("# Kit\n\n```statblock\n"));
        assert!(text.contains("name: Kit\n"));
        assert!(!text.contains("{{npc-name}}"));
        assert_eq!(yaml_name("Aoife 'Test'"), "\"Aoife 'Test'\"");
        for stat in &data().npc.stats {
            let text = enrich_npc("# Kit\n", "Kit", "Gnome", Some(&stat.id));
            assert!(!text.contains("ZZTABLESIDENPCNAMEZZ"));
            assert!(!text.contains("{{npc-name}}"));
        }
    }

    #[test]
    fn allows_only_safe_external_links() {
        assert_eq!(data().links.len(), 7);
        for category in &data().links {
            assert!(!category.links.is_empty());
            for link in &category.links {
                assert!(external_url(&link.url).is_some(), "{}", link.url);
            }
        }
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/plain,hello",
            "https://example.com/\n",
            "not a url",
        ] {
            assert!(external_url(bad).is_none(), "{bad}");
        }
        assert!(external_url("mailto:dm@example.com").is_some());
    }
}
