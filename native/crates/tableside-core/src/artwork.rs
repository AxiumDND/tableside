//! Automatic artwork for notes, tokens, and scenes.

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::campaign::Campaign;
use crate::files::{
    find_resource_art, fold_art_name, has_bundled_portrait, re, resource_dir, stock_art,
};
use crate::layout::canonical_folder;
use crate::wiki::{resolve_image, stem};

static HIDE_BUNDLED: AtomicBool = AtomicBool::new(false);

pub fn set_hide_bundled(hide: bool) {
    HIDE_BUNDLED.store(hide, Ordering::Relaxed);
}

pub fn hide_bundled() -> bool {
    HIDE_BUNDLED.load(Ordering::Relaxed)
}

fn normalized(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn bundled(path: PathBuf) -> Option<String> {
    normalized(&path).to_str().map(str::to_string)
}

fn hyperspace_dir() -> PathBuf {
    crate::paths::user_data_dir().join("bundled-hyperspace")
}

pub fn default_hyperspace(planet: bool) -> Option<String> {
    let (name, bytes): (&str, &[u8]) = if planet {
        (
            "hyperspace-planet.webp",
            include_bytes!("../../../../src/renderer/src/assets/hyperspace-planet.webp"),
        )
    } else {
        (
            "hyperspace-ship.webp",
            include_bytes!("../../../../src/renderer/src/assets/hyperspace-ship.webp"),
        )
    };
    let dir = hyperspace_dir();
    let path = dir.join(name);
    if std::fs::read(&path).ok().as_deref() != Some(bytes) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    bundled(path)
}

/// Resolve an absolute path only when it names an image bundled with Tableside.
pub fn resolve_bundled(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    if !crate::layout::is_image_ext(&ext) {
        return None;
    }
    let full = path.canonicalize().ok()?;
    let allowed = [
        "srd-portraits",
        "srd-items",
        "srd-schools",
        "stock-art",
        "npc-portraits",
    ]
    .iter()
    .filter_map(|name| resource_dir(name))
    .chain(std::iter::once(hyperspace_dir()))
    .filter_map(|dir| dir.canonicalize().ok())
    .any(|dir| full.starts_with(dir));
    allowed.then_some(full)
}

pub fn title(path: &str, markdown: &str) -> String {
    re(r"(?m)^#\s+\*?(.+?)\*?\s*$")
        .captures(markdown)
        .map(|c| c[1].replace('*', "").trim().to_string())
        .filter(|t| {
            !t.is_empty()
                && !t.contains("![[")
                && !re(r"(?i)\.(png|jpe?g|webp|gif|svg)\b").is_match(t)
        })
        .unwrap_or_else(|| crate::wiki::display_name(path))
}

fn folder_is(path: &str, folder: &str) -> bool {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    parts[..parts.len().saturating_sub(1)]
        .iter()
        .any(|p| canonical_folder(p) == folder)
}

fn matching(campaign: &Campaign, path: &str) -> Option<String> {
    let file = stem(path);
    let without_pc = re(r"(?i)^pc\s*[—–-]\s*")
        .replace(file, "")
        .trim()
        .to_string();
    resolve_image(campaign, path, file).or_else(|| {
        (!without_pc.is_empty() && without_pc != file)
            .then(|| resolve_image(campaign, path, &without_pc))
            .flatten()
    })
}

/// Artwork matched by the note's file name, used for callers and quick links.
pub fn portrait_for_note(
    campaign: &Campaign,
    path: &str,
    markdown: &str,
    hide: bool,
) -> Option<String> {
    if !(hide && has_bundled_portrait(markdown)) {
        if let Some(found) = matching(campaign, path) {
            return Some(found);
        }
    }
    if hide {
        return None;
    }
    let name = stem(path);
    if folder_is(path, "bestiary") {
        find_resource_art("srd-portraits", name).and_then(bundled)
    } else if folder_is(path, "gear") {
        find_resource_art("srd-items", name).and_then(bundled)
    } else {
        None
    }
}

pub fn explicit_image(campaign: &Campaign, path: &str, markdown: &str) -> Option<String> {
    let text = re(r"(?s)<!--.*?-->").replace_all(markdown, "");
    if let Some(front) = re(r"\A---\r?\n([\s\S]*?)\r?\n---").captures(&text) {
        if let Some(c) = re(r"(?im)^(?:image|cover|portrait|banner|photo|picture|img):\s*(.+)$")
            .captures(&front[1])
        {
            let value = c[1]
                .trim()
                .trim_matches(['"', '\''])
                .trim_start_matches('!')
                .trim_start_matches("[[")
                .trim_end_matches("]]");
            if let Some(found) = resolve_art_ref(campaign, path, value) {
                return Some(found);
            }
        }
    }
    for pattern in [
        r"!\[\[([^\]\n]+)\]\]",
        r"!\[[^\]]*\]\(([^)\n]+)\)",
        r#"(?i)<img\b[^>]*\bsrc\s*=\s*["']([^"']+)["'][^>]*>"#,
    ] {
        for c in re(pattern).captures_iter(&text) {
            if let Some(found) = resolve_art_ref(campaign, path, &c[1]) {
                return Some(found);
            }
        }
    }
    None
}

fn resolve_art_ref(campaign: &Campaign, path: &str, reference: &str) -> Option<String> {
    crate::remote_images::register(reference).or_else(|| resolve_image(campaign, path, reference))
}

pub fn spell_school(markdown: &str) -> Option<String> {
    re(r"(?i)!\[\[(Abjuration|Conjuration|Divination|Enchantment|Evocation|Illusion|Necromancy|Transmutation)\.[^\]]+\]\]")
        .captures(markdown)
        .or_else(|| {
            re(r"(?i)(?:Cantrip|Level\s+\d+)\s+(Abjuration|Conjuration|Divination|Enchantment|Evocation|Illusion|Necromancy|Transmutation)\b")
                .captures(markdown)
        })
        .map(|c| c[1].to_string())
}

/// The image Electron shows for a note: embedded art, matching campaign art, then bundled art.
pub fn note_artwork(campaign: &Campaign, path: &str, markdown: &str, hide: bool) -> Option<String> {
    if hide && has_bundled_portrait(markdown) {
        return None;
    }
    if let Some(found) = explicit_image(campaign, path, markdown) {
        return Some(found);
    }
    let title = title(path, markdown);
    if let Some(found) =
        matching(campaign, path).or_else(|| matching(campaign, &format!("{title}.md")))
    {
        return Some(found);
    }
    if hide {
        return None;
    }
    let find = |folder: &str, name: &str| find_resource_art(folder, name).and_then(bundled);
    if folder_is(path, "bestiary") {
        return find("srd-portraits", &title);
    }
    if folder_is(path, "spells") {
        return spell_school(markdown).and_then(|school| find("srd-schools", &school));
    }
    if folder_is(path, "places") || folder_is(path, "factions") {
        let groups: &[&str] = if folder_is(path, "factions") {
            &["faction"]
        } else {
            &["shop", "place"]
        };
        let folded = fold_art_name(&title);
        for group in groups {
            for item in stock_art(group) {
                if std::iter::once(&item.id)
                    .chain(std::iter::once(&item.title))
                    .chain(item.aliases.iter())
                    .any(|name| fold_art_name(name) == folded)
                {
                    if let Some(found) = find("stock-art", &item.id) {
                        return Some(found);
                    }
                }
            }
        }
        return None;
    }
    if folder_is(path, "gear") {
        return find("srd-items", &title);
    }
    None
}

/// Artwork to add to a rendered note when the note itself contains no image.
pub fn automatic_note_artwork(
    campaign: &Campaign,
    path: &str,
    markdown: &str,
    hide: bool,
) -> Option<String> {
    if hide && has_bundled_portrait(markdown) {
        return None;
    }
    let text = re(r"(?s)<!--.*?-->").replace_all(markdown, "");
    let rendered = [
        r"!\[\[([^\]\n]+)\]\]",
        r"!\[[^\]]*\]\(([^)\n]+)\)",
        r#"(?i)<img\b[^>]*\bsrc\s*=\s*["']([^"']+)["'][^>]*>"#,
    ]
    .iter()
    .any(|pattern| {
        re(pattern)
            .captures_iter(&text)
            .any(|c| resolve_image(campaign, path, &c[1]).is_some())
    });
    if rendered {
        return None;
    }
    note_artwork(campaign, path, markdown, hide)
}

pub fn monster_portrait(label: &str) -> Option<String> {
    if hide_bundled() || label.trim().is_empty() {
        return None;
    }
    find_resource_art("srd-portraits", label)
        .or_else(|| {
            let base = re(r"\s+(?:\d+|[A-Z])$").replace(label.trim(), "");
            (base != label.trim())
                .then(|| find_resource_art("srd-portraits", &base))
                .flatten()
        })
        .and_then(bundled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_use_matching_and_bundled_artwork() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["Bestiary", "Gear", "Spells", "Places", "NPCs", "Art"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        std::fs::write(dir.path().join("Art/Mara.png"), b"image").unwrap();
        let campaign = crate::campaign::load_campaign(dir.path()).unwrap();
        assert_eq!(
            note_artwork(&campaign, "NPCs/PC — Mara.md", "# Mara", false).as_deref(),
            Some("Art/Mara.png")
        );
        for (path, text, file) in [
            ("Bestiary/Monster.md", "# Aboleth", "Aboleth.webp"),
            ("Gear/Abacus.md", "# Abacus", "Abacus.webp"),
            (
                "Spells/Fireball.md",
                "# Fireball\nLevel 3 Evocation",
                "Evocation.webp",
            ),
            ("Places/Old.md", "# Tavern", "Tavern.webp"),
        ] {
            let found = note_artwork(&campaign, path, text, false).unwrap();
            assert!(found.ends_with(file), "{path}: {found}");
            assert!(resolve_bundled(&found).is_some());
            assert_eq!(note_artwork(&campaign, path, text, true), None);
        }
        assert_eq!(
            automatic_note_artwork(&campaign, "NPCs/Mara.md", "![[Mara.png]]", false),
            None
        );
        assert_eq!(
            resolve_bundled(dir.path().join("Art/Mara.png").to_str().unwrap()),
            None
        );
        let remote = explicit_image(
            &campaign,
            "NPCs/Mara.md",
            "# Mara\n\n![portrait](https://example.com/mara.png)\n",
        )
        .unwrap();
        assert_eq!(
            crate::remote_images::url_for_path(std::path::Path::new(&remote)).as_deref(),
            Some("https://example.com/mara.png")
        );
    }
}
