//! Shop inventory, rerolls, and party standing stored in shop notes.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::files::re;
use crate::note_cards::{self, strip_quotes};

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub name: String,
    pub price: String,
    pub notes: String,
    pub link: bool,
    pub weight: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub min: usize,
    pub max: usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub id: String,
    pub title: String,
    pub tagline: String,
    pub pick: Pick,
    pub always: Vec<Offer>,
    pub stock: Vec<Offer>,
    pub services: Vec<String>,
    pub picks: Vec<Offer>,
}

#[derive(Debug, Clone, Deserialize)]
struct Art {
    id: String,
    title: String,
    group: String,
    aliases: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    catalogs: Vec<Catalog>,
    stock_art: Vec<Art>,
    trade_goods: Vec<String>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/shops.json")).expect("bundled shop catalogs")
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Standing {
    Liked,
    #[default]
    Neutral,
    Hated,
}

impl Standing {
    pub const ALL: [Standing; 3] = [Standing::Liked, Standing::Neutral, Standing::Hated];

    pub fn label(self) -> &'static str {
        match self {
            Self::Liked => "Liked",
            Self::Neutral => "Neutral",
            Self::Hated => "Hated",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Liked => "20% off list",
            Self::Neutral => "list price",
            Self::Hated => "half again",
        }
    }

    fn rate(self) -> f64 {
        match self {
            Self::Liked => 0.8,
            Self::Neutral => 1.0,
            Self::Hated => 1.5,
        }
    }
}

pub fn looks_like_shop(markdown: &str) -> bool {
    re(r"(?i)\|\s*\*\*Proprietor\*\*").is_match(markdown)
        || re(r"(?im)^## Stock\b").is_match(markdown)
        || shop_type(markdown).is_some()
}

pub fn is_shop_note(path: &str, markdown: &str) -> bool {
    (crate::wiki::path_has_folder(path, "places") && looks_like_shop(markdown))
        || note_cards::callouts(markdown)
            .iter()
            .any(|c| c.kind == "shop")
}

fn placeholder_type(value: &str) -> bool {
    value.contains('/')
}

pub fn shop_type(markdown: &str) -> Option<String> {
    let c = re(r"(?i)\|\s*\*\*Type\*\*\s*\|\s*([^|]+)\|").captures(markdown)?;
    let value = c[1].trim();
    (!value.is_empty() && !placeholder_type(value)).then(|| value.to_string())
}

fn fold_art(name: &str) -> String {
    let s = name
        .to_lowercase()
        .replace(['’', '‘', '`'], "'")
        .replace(['—', '–', '−'], "-");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = match s.rfind('.') {
        Some(i) if i + 1 < s.len() => s[..i].to_string(),
        _ => s,
    };
    s.trim().to_string()
}

fn match_art(name: &str) -> Option<&'static str> {
    let folded = fold_art(name);
    if folded.is_empty() {
        return None;
    }
    let arts = &data().stock_art;
    let pool = arts.iter().filter(|a| a.group == "shop").chain(
        ["Forge", "Market", "Temple"]
            .iter()
            .filter_map(|id| arts.iter().find(|a| a.id == *id)),
    );
    for item in pool {
        if fold_art(&item.id) == folded
            || fold_art(&item.title) == folded
            || item.aliases.iter().any(|a| fold_art(a) == folded)
        {
            return Some(item.id.as_str());
        }
    }
    None
}

fn catalog_by_id(id: &str) -> Option<&'static Catalog> {
    data().catalogs.iter().find(|c| c.id == id)
}

pub fn catalog(value: &str) -> &'static Catalog {
    let folded = value.trim();
    if !folded.is_empty() && !placeholder_type(folded) {
        if let Some(c) = catalog_by_id(folded) {
            return c;
        }
        if let Some(c) = match_art(folded).and_then(catalog_by_id) {
            return c;
        }
        if let Some(c) = data()
            .catalogs
            .iter()
            .find(|c| c.title.to_lowercase() == folded.to_lowercase())
        {
            return c;
        }
    }
    catalog_by_id("General Store").expect("general store catalog")
}

fn content(line: &str) -> &str {
    let l = line.strip_suffix('\n').unwrap_or(line);
    l.strip_suffix('\r').unwrap_or(l)
}

fn quote_count(line: &str) -> usize {
    let mut count = 0;
    let mut rest = line;
    while rest.trim_start().starts_with('>') {
        rest = strip_quotes(rest, 1).1;
        count += 1;
    }
    count
}

/// A stock or services section, expressed as byte offsets into the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub range: Range<usize>,
    pub start_line: usize,
    pub end_line: usize,
    pub quotes: usize,
}

fn sections(markdown: &str, heading: &str) -> Vec<Section> {
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0;
    for l in &lines {
        offsets.push(offset);
        offset += l.len();
    }
    offsets.push(offset);
    let mut out = Vec::new();
    let mut fence = false;
    let mut comment = false;
    let mut i = 0;
    while i < lines.len() {
        let raw = content(lines[i]);
        let t = raw.trim();
        if comment {
            if t.contains("-->") {
                comment = false;
            }
            i += 1;
            continue;
        }
        if t.starts_with("```") {
            fence = !fence;
        }
        if fence {
            i += 1;
            continue;
        }
        if t.starts_with("<!--") {
            comment = !t.contains("-->");
            i += 1;
            continue;
        }
        let quotes = quote_count(raw);
        let inner = strip_quotes(raw, quotes).1;
        let marker = format!("## {heading}");
        let found = inner
            .get(..marker.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(&marker));
        if !found {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < lines.len() {
            let next = content(lines[end]);
            let next_quotes = quote_count(next);
            if quotes > 0 && (next_quotes < quotes) {
                break;
            }
            let unquoted = strip_quotes(next, quotes).1;
            if unquoted.starts_with("## ")
                || unquoted.starts_with("[!")
                || re(r"^>\s*\[!").is_match(unquoted)
            {
                break;
            }
            end += 1;
        }
        out.push(Section {
            range: offsets[i]..offsets[end],
            start_line: i,
            end_line: end,
            quotes,
        });
        i = end;
    }
    out
}

pub fn stock_sections(markdown: &str) -> Vec<Section> {
    sections(markdown, "Stock")
}

/// The shop context surrounding a stock section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shop {
    pub stock: Option<Section>,
    /// Region containing this shop's metadata.
    pub scope: Range<usize>,
}

fn line_offsets(markdown: &str) -> Vec<usize> {
    let mut out = vec![0];
    for l in markdown.split_inclusive('\n') {
        out.push(out.last().unwrap() + l.len());
    }
    out
}

pub fn shops(markdown: &str) -> Vec<Shop> {
    let stocks = stock_sections(markdown);
    let cards = note_cards::callouts(markdown);
    let offsets = line_offsets(markdown);
    let shop_cards: Vec<_> = cards.iter().filter(|c| c.kind == "shop").collect();

    if stocks.is_empty() {
        if shop_cards.is_empty() {
            return vec![Shop {
                stock: None,
                scope: 0..markdown.len(),
            }];
        }
        // A single shop sheet commonly keeps its stock outside the shop infobox.
        if shop_cards.len() == 1 {
            return vec![Shop {
                stock: None,
                scope: 0..markdown.len(),
            }];
        }
        return shop_cards
            .iter()
            .map(|c| Shop {
                stock: None,
                scope: offsets[c.start]..offsets[c.end.min(offsets.len() - 1)],
            })
            .collect();
    }

    if stocks.len() == 1 {
        let stock = &stocks[0];
        // If the only stock section is nested in one of several shops, keep it scoped.
        let enclosing = cards
            .iter()
            .filter(|c| c.start < stock.start_line && c.end >= stock.end_line)
            .max_by_key(|c| c.start);
        if shop_cards.len() > 1 {
            if let Some(c) = enclosing.filter(|c| c.kind == "shop") {
                let mut result: Vec<Shop> = Vec::new();
                for card in &shop_cards {
                    let scope = offsets[card.start]..offsets[card.end.min(offsets.len() - 1)];
                    result.push(Shop {
                        stock: (card.start == c.start).then(|| stock.clone()),
                        scope,
                    });
                }
                return result;
            }
        }
        return vec![Shop {
            stock: Some(stock.clone()),
            scope: 0..markdown.len(),
        }];
    }

    let mut result: Vec<Shop> = Vec::new();
    for (i, stock) in stocks.iter().enumerate() {
        let enclosing = cards
            .iter()
            .filter(|c| c.start < stock.start_line && c.end >= stock.end_line)
            .max_by_key(|c| c.start);
        let scope = if let Some(c) = enclosing {
            let scope = offsets[c.start]..offsets[c.end.min(offsets.len() - 1)];
            let count = stocks
                .iter()
                .filter(|s| s.start_line > c.start && s.end_line <= c.end)
                .count();
            if count == 1 {
                scope
            } else {
                segment_scope(markdown, &stocks, i)
            }
        } else {
            // Associate a preceding top-level shop infobox with this stock section.
            let previous_end = if i == 0 { 0 } else { stocks[i - 1].end_line };
            let preceding = shop_cards
                .iter()
                .rev()
                .find(|c| c.start >= previous_end && c.end <= stock.start_line);
            if let Some(c) = preceding {
                let next_shop = shop_cards
                    .iter()
                    .find(|n| n.start >= stock.end_line)
                    .map(|n| offsets[n.start]);
                let end = next_shop.unwrap_or_else(|| {
                    stocks
                        .get(i + 1)
                        .map(|s| offsets[s.start_line])
                        .unwrap_or(markdown.len())
                });
                offsets[c.start]..end
            } else {
                segment_scope(markdown, &stocks, i)
            }
        };
        result.push(Shop {
            stock: Some(stock.clone()),
            scope,
        });
    }
    result
}

fn segment_scope(markdown: &str, stocks: &[Section], i: usize) -> Range<usize> {
    if i == 0 {
        0..stocks[1].range.start
    } else {
        let start = stocks[i].range.start;
        let end = stocks
            .get(i + 1)
            .map(|s| s.range.start)
            .unwrap_or(markdown.len());
        start..end
    }
}

fn unquoted(text: &str, quotes: usize) -> String {
    if quotes == 0 {
        return text.to_string();
    }
    text.split_inclusive('\n')
        .map(|l| {
            let c = content(l);
            format!("{}{}", strip_quotes(c, quotes).1, &l[c.len()..])
        })
        .collect()
}

fn parse_row(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    let inner = &t[1..];
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut previous = None;
    for c in inner.chars() {
        if c == '|' && previous != Some('\\') {
            cells.push(current.trim().replace("\\|", "|"));
            current.clear();
        } else {
            current.push(c);
        }
        previous = Some(c);
    }
    cells.push(current.trim().replace("\\|", "|"));
    Some(cells)
}

pub fn parse_section(markdown: &str, section: &Section) -> Vec<Offer> {
    let Some(text) = markdown.get(section.range.clone()) else {
        return Vec::new();
    };
    let text = unquoted(text, section.quotes);
    let mut rows = Vec::new();
    for line in text.lines().skip(1) {
        let Some(cells) = parse_row(line) else {
            continue;
        };
        if cells.len() < 2 {
            continue;
        }
        let item = &cells[0];
        let separator: String = item.chars().filter(|c| !c.is_whitespace()).collect();
        if item.is_empty()
            || item.eq_ignore_ascii_case("item")
            || re(r"^:?-+:?$").is_match(&separator)
        {
            continue;
        }
        let wiki = re(r"^\[\[([^\]|]+)(?:\|[^\]]+)?\]\]$").captures(item);
        let name = wiki
            .as_ref()
            .map(|c| c[1].to_string())
            .unwrap_or_else(|| item.clone())
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let link = wiki.is_some()
            || data()
                .trade_goods
                .iter()
                .any(|g| g.to_lowercase() == name.to_lowercase());
        rows.push(Offer {
            name,
            price: cells.get(1).cloned().unwrap_or_default(),
            notes: cells.get(2).cloned().unwrap_or_default(),
            link,
            weight: None,
        });
    }
    rows
}

pub fn parse_stock(markdown: &str, shop: &Shop) -> Vec<Offer> {
    shop.stock
        .as_ref()
        .map(|s| parse_section(markdown, s))
        .unwrap_or_default()
}

fn cell(value: &str) -> String {
    value.replace(['\r', '\n'], " ").replace('|', "\\|")
}

pub fn stock_table(stock: &[Offer]) -> String {
    let mut lines = vec![
        "| Item | Price | Notes |".to_string(),
        "|---|---|---|".to_string(),
    ];
    for row in stock {
        let item = if row.link {
            format!("[[{}]]", row.name.replace(['\r', '\n'], " "))
        } else {
            cell(&row.name)
        };
        lines.push(format!(
            "| {item} | {} | {} |",
            cell(&row.price),
            cell(&row.notes)
        ));
    }
    lines.join("\n")
}

fn local_newline(markdown: &str, at: usize) -> &'static str {
    let rest = &markdown[at.min(markdown.len())..];
    if rest.contains('\n') {
        note_cards::newline(rest)
    } else {
        note_cards::newline(markdown)
    }
}

fn replace_section(markdown: &str, section: &Section, heading: &str, body: &str) -> String {
    let original = &markdown[section.range.clone()];
    let nl = local_newline(markdown, section.range.start);
    let prefix = if section.quotes > 0 {
        let first = content(original.split_inclusive('\n').next().unwrap_or(""));
        strip_quotes(first, section.quotes).0.to_string()
    } else {
        String::new()
    };
    let mut lines = vec![format!("## {heading}"), String::new()];
    lines.extend(body.trim().split('\n').map(str::to_string));

    // Keep comments that the reader cannot see.
    let mut comment = false;
    for line in original.lines().skip(1) {
        let inner = strip_quotes(line, section.quotes).1;
        let t = inner.trim();
        if comment || t.starts_with("<!--") || t.starts_with("//") {
            if !comment && t.starts_with("<!--") && !t.contains("-->") {
                comment = true;
            } else if comment && t.contains("-->") {
                comment = false;
            }
            lines.push(inner.to_string());
        }
    }

    let mut replacement = String::new();
    for (i, line) in lines.iter().enumerate() {
        if !prefix.is_empty() {
            if line.is_empty() {
                replacement.push_str(prefix.trim_end());
            } else {
                replacement.push_str(&prefix);
            }
        }
        replacement.push_str(line);
        if i + 1 < lines.len() || original.ends_with('\n') {
            replacement.push_str(nl);
        }
    }
    // Separate the rewritten section from following content.
    if section.range.end < markdown.len() {
        replacement.push_str(if prefix.is_empty() {
            nl
        } else {
            // Keep the blank separator inside the same quote.
            ""
        });
        if !prefix.is_empty() {
            replacement.push_str(prefix.trim_end());
            replacement.push_str(nl);
        }
    }
    let mut out = String::with_capacity(markdown.len() + replacement.len());
    out.push_str(&markdown[..section.range.start]);
    out.push_str(&replacement);
    out.push_str(&markdown[section.range.end..]);
    out
}

/// Insert a new section at the end of the shop's scope.
fn append_section(markdown: &str, shop: &Shop, heading: &str, body: &str) -> String {
    let scope = shop.scope.clone();
    let text = &markdown[scope.clone()];
    let nl = local_newline(markdown, scope.start);
    let mut insert = scope.end;

    // Insert before the closing marker when the scope is a fenced callout.
    let first = text.lines().next().unwrap_or("");
    let quotes = quote_count(first);
    let first_inner = strip_quotes(first, quotes).1;
    if let Some((kind, _)) = note_cards::opening(first_inner) {
        let mut offset = scope.start;
        for line in text.split_inclusive('\n') {
            let inner = strip_quotes(content(line), quotes).1;
            if note_cards::closing(inner).as_deref() == Some(kind.as_str())
                && offset + line.len() == scope.end
            {
                insert = offset;
            }
            offset += line.len();
        }
    }

    let before = &markdown[..insert];
    let after = &markdown[insert..];
    let trimmed = before.trim_end_matches(['\r', '\n']);
    let mut out = trimmed.to_string();
    if !out.is_empty() {
        out.push_str(nl);
        out.push_str(nl);
    }
    out.push_str(&format!("## {heading}{nl}{nl}"));
    out.push_str(&body.trim().replace("\r\n", "\n").replace('\n', nl));
    out.push_str(nl);
    if !after.is_empty() {
        out.push_str(nl);
        out.push_str(after);
    }
    out
}

pub fn set_stock(markdown: &str, index: usize, stock: &[Offer]) -> Option<String> {
    let shop = shops(markdown).into_iter().nth(index)?;
    let table = stock_table(stock);
    Some(match &shop.stock {
        Some(section) => replace_section(markdown, section, "Stock", &table),
        None => append_section(markdown, &shop, "Stock", &table),
    })
}

pub fn parse_standing(markdown: &str) -> Standing {
    let value = re(r"(?i)\|\s*\*\*Standing\*\*\s*\|\s*([^|]+)\|")
        .captures(markdown)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default();
    if value.is_empty() || re(r"(?i)liked\s*/\s*neutral").is_match(&value) {
        return Standing::Neutral;
    }
    if re(r"(?i)hate|hostil|unfriend|ban(?:ned)?|barred|enemy").is_match(&value) {
        Standing::Hated
    } else if re(r"(?i)like|friend|favour|favor|welcome|loved|favou?red").is_match(&value) {
        Standing::Liked
    } else {
        Standing::Neutral
    }
}

pub fn standing(markdown: &str, shop: &Shop) -> Standing {
    parse_standing(markdown.get(shop.scope.clone()).unwrap_or(""))
}

fn apply_standing(markdown: &str, standing: Standing) -> String {
    let label = standing.label();
    let existing = re(r"(?i)(\|\s*\*\*Standing\*\*\s*\|\s*)([^|]*)(\|)");
    if let Some(c) = existing.captures(markdown) {
        let value = c.get(2).unwrap();
        let mut out = markdown.to_string();
        out.replace_range(value.start()..value.end(), &format!("{label} "));
        return out;
    }
    for field in ["Attitude", "Type"] {
        let pattern = format!(r"(?im)^([ \t>]*)\|\s*\*\*{field}\*\*\s*\|[^|\n]*\|[^\n]*");
        if let Some(c) = re(&pattern).captures(markdown) {
            let m = c.get(0).unwrap();
            let prefix = &c[1];
            let nl = local_newline(markdown, m.start());
            let mut out = markdown.to_string();
            let end = m.end();
            if end < markdown.len() && markdown.as_bytes()[end] == b'\n' {
                let at = end + 1;
                out.insert_str(at, &format!("{prefix}| **Standing** | {label} |{nl}"));
            } else {
                out.insert_str(end, &format!("{nl}{prefix}| **Standing** | {label} |"));
            }
            return out;
        }
    }
    markdown.to_string()
}

pub fn set_standing(markdown: &str, index: usize, value: Standing) -> Option<String> {
    let shop = shops(markdown).into_iter().nth(index)?;
    let mut out = markdown.to_string();
    let changed = apply_standing(&markdown[shop.scope.clone()], value);
    out.replace_range(shop.scope, &changed);
    Some(out)
}

pub fn adjust_price(text: &str, standing: Standing) -> String {
    let folded = text.trim().to_lowercase().replace(',', "");
    if folded.is_empty() || matches!(folded.as_str(), "—" | "-" | "ask") {
        return text.to_string();
    }
    let mut total = 0.0;
    let mut matched = false;
    for c in re(r"(\d+(?:\.\d+)?)\s*(pp|gp|ep|sp|cp)(?-u:\b)").captures_iter(&folded) {
        matched = true;
        let factor = match &c[2] {
            "pp" => 1000.0,
            "gp" => 100.0,
            "ep" => 50.0,
            "sp" => 10.0,
            _ => 1.0,
        };
        total += c[1].parse::<f64>().unwrap_or(0.0) * factor;
    }
    if !matched {
        return text.to_string();
    }
    if standing == Standing::Neutral {
        return text.trim().to_string();
    }
    let whole = (total * standing.rate()).round().max(0.0) as u64;
    if whole == 0 {
        return "1 cp".into();
    }
    let gp = whole / 100;
    let sp = (whole % 100) / 10;
    let cp = whole % 10;
    let mut parts = Vec::new();
    if gp > 0 {
        let digits = gp.to_string();
        let mut grouped = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(c);
        }
        parts.push(format!("{grouped} gp"));
    }
    if sp > 0 {
        parts.push(format!("{sp} sp"));
    }
    if cp > 0 {
        parts.push(format!("{cp} cp"));
    }
    parts.join(" ")
}

pub fn shop_catalog<'a>(markdown: &'a str, shop: &Shop) -> &'static Catalog {
    let scope = markdown.get(shop.scope.clone()).unwrap_or("");
    catalog(&shop_type(scope).unwrap_or_else(|| "General Store".into()))
}

fn unique(rows: Vec<Offer>) -> Vec<Offer> {
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter(|r| seen.insert(r.name.to_lowercase()))
        .collect()
}

pub fn catalogs() -> &'static [Catalog] {
    &data().catalogs
}

/// Save the chosen shop type and generate the initial stock and services.
pub fn initialize(
    markdown: &str,
    title: &str,
    chosen: Option<&str>,
    random: &mut dyn FnMut() -> f64,
) -> String {
    let kind = chosen
        .filter(|c| !c.trim().is_empty())
        .map(str::to_string)
        .or_else(|| match_art(title).map(str::to_string))
        .unwrap_or_else(|| "General Store".into());
    let mut initial = markdown.to_string();
    let cat = catalog(&kind);
    let type_re = re(r"(?i)(\|\s*\*\*Type\*\*\s*\|\s*)([^|]*)(\|)");
    if let Some(c) = type_re.captures(&initial) {
        let value = c.get(2).unwrap();
        initial.replace_range(value.start()..value.end(), &format!("{} ", cat.title));
    } else {
        // Custom templates may omit the type row.
        let nl = note_cards::newline(&initial);
        let row = format!("| | |{nl}|---|---|{nl}| **Type** | {} |{nl}", cat.title);
        let cards = note_cards::callouts(&initial);
        if let Some(card) = cards.iter().find(|c| c.kind == "shop") {
            let offsets = line_offsets(&initial);
            let at = offsets[(card.start + 1).min(offsets.len() - 1)];
            let prefix = "> ".repeat(card.body_quotes);
            let row = row
                .split_inclusive('\n')
                .map(|l| format!("{prefix}{l}"))
                .collect::<String>();
            let separator = if at > 0 && !initial[..at].ends_with('\n') {
                nl
            } else {
                ""
            };
            initial.insert_str(at, &format!("{separator}{row}"));
        } else {
            initial = format!("{}{nl}{nl}{row}", initial.trim_end());
        }
    }
    generate(&initial, 0, &kind, random).unwrap_or(initial)
}

pub fn reroll(
    markdown: &str,
    index: usize,
    path: &str,
    random: &mut dyn FnMut() -> f64,
) -> Option<String> {
    let shop = shops(markdown).into_iter().nth(index)?;
    let scope = &markdown[shop.scope.clone()];
    let kind = shop_type(scope)
        .or_else(|| match_art(crate::wiki::stem(path)).map(str::to_string))
        .unwrap_or_else(|| "General Store".into());
    generate(markdown, index, &kind, random)
}

fn generate(
    markdown: &str,
    index: usize,
    kind: &str,
    random: &mut dyn FnMut() -> f64,
) -> Option<String> {
    let shop = shops(markdown).into_iter().nth(index)?;
    let scope = &markdown[shop.scope.clone()];
    let cat = catalog(kind);
    let mut random_int = |min: usize, max: usize| -> usize {
        if max <= min {
            min
        } else {
            min + (random() * (max - min + 1) as f64).floor() as usize
        }
    };
    let count = random_int(cat.pick.min, cat.pick.max);
    let mut remaining = cat.stock.clone();
    let mut picked = Vec::new();
    for _ in 0..count {
        if remaining.is_empty() {
            break;
        }
        let total: f64 = remaining.iter().map(|r| r.weight.unwrap_or(1.0)).sum();
        let mut roll = random() * total;
        let mut chosen = remaining.len() - 1;
        for (j, row) in remaining.iter().enumerate() {
            roll -= row.weight.unwrap_or(1.0);
            if roll <= 0.0 {
                chosen = j;
                break;
            }
        }
        picked.push(remaining.remove(chosen));
    }
    let mut stock = cat.always.clone();
    stock.extend(picked);
    let stock = unique(stock);
    let service_count = cat
        .services
        .len()
        .min(2 + (random() * 2.0).floor() as usize);
    let mut services = cat.services.clone();
    for i in (1..services.len()).rev() {
        let j = (random() * (i + 1) as f64).floor() as usize;
        services.swap(i, j.min(i));
    }
    services.truncate(service_count);

    let mut scoped = scope.to_string();
    let type_re = re(r"(?i)(\|\s*\*\*Type\*\*\s*\|\s*)([^|]*)(\|)");
    if let Some(c) = type_re.captures(&scoped) {
        let value = c.get(2).unwrap();
        scoped.replace_range(value.start()..value.end(), &format!("{} ", cat.title));
    }
    let tagline_re = re(r"(?m)^(>[ \t]*)?###[ \t]+\*(.+)\*[ \t]*\r?$");
    if let Some(c) = tagline_re.captures(&scoped) {
        let text = c[2].trim();
        if text.to_lowercase().contains("what they sell in one line")
            || data().catalogs.iter().any(|item| item.tagline == text)
        {
            let value = c.get(2).unwrap();
            scoped.replace_range(value.start()..value.end(), &cat.tagline);
        }
    }
    let mut out = markdown.to_string();
    out.replace_range(shop.scope.clone(), &scoped);
    out = set_stock(&out, index, &stock)?;

    let shop = shops(&out).into_iter().nth(index)?;
    let service_lines = services
        .iter()
        .map(|s| format!("- {s}"))
        .collect::<Vec<_>>()
        .join("\n");
    let candidates: Vec<Section> = sections(&out, "Services")
        .into_iter()
        .filter(|s| s.range.start >= shop.scope.start && s.range.end <= shop.scope.end)
        .collect();
    let stock_start = shop.stock.as_ref().map(|s| s.range.start).unwrap_or(0);
    let service = candidates
        .iter()
        .find(|s| s.range.start >= stock_start)
        .or_else(|| candidates.first());
    out = match service {
        Some(s) => replace_section(&out, s, "Services", &service_lines),
        None => append_section(&out, &shop, "Services", &service_lines),
    };
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_stock_and_standing_preserving_crlf_and_surroundings() {
        let before = "# Shop\r\n\r\n\r\n[!shop]\r\n| **Type** | Tavern |\r\n[!/shop]\r\n\r\n";
        let after = "[!gmonly]\r\nSecret\r\n[!/gmonly]\r\n";
        let source = format!(
            "{before}## Stock\r\n\r\n| Item | Price | Notes |\r\n|---|---|---|\r\n| [[Rope]] | 1 gp | a\\|b |\r\n| Custom | 2 cp | |\r\n\r\n{after}"
        );
        let shop = &shops(&source)[0];
        let mut stock = parse_stock(&source, shop);
        assert_eq!(stock.len(), 2);
        assert_eq!(stock[0].notes, "a|b");
        stock.remove(1);
        let next = set_stock(&source, 0, &stock).unwrap();
        assert!(next.starts_with(before));
        assert!(next.ends_with(after));
        assert!(!next.replace("\r\n", "").contains('\n'));
        assert_eq!(parse_stock(&next, &shops(&next)[0]), stock);

        let liked = set_standing(&next, 0, Standing::Liked).unwrap();
        assert!(liked.contains("| **Standing** | Liked |\r\n"));
        let hated = set_standing(&liked, 0, Standing::Hated).unwrap();
        assert_eq!(standing(&hated, &shops(&hated)[0]), Standing::Hated);
        assert_eq!(adjust_price("10 gp", Standing::Liked), "8 gp");
        assert_eq!(adjust_price("1,000 gp", Standing::Hated), "1,500 gp");
        assert_eq!(adjust_price("Ask", Standing::Hated), "Ask");
    }

    #[test]
    fn rerolls_only_the_selected_nested_shop() {
        let source = "[!scene] Market\n[!shop] First\n| **Type** | Tavern |\n\n## Stock\n\n| Item | Price | Notes |\n|---|---|---|\n| Old one | 1 cp | |\n[!/shop]\n[!shop] Second\n| **Type** | Armorer |\n\n## Stock\n\n| Item | Price | Notes |\n|---|---|---|\n| Old two | 2 cp | |\n[!/shop]\n[!/scene]\n";
        let all = shops(source);
        assert_eq!(all.len(), 2);
        assert_eq!(shop_catalog(source, &all[1]).id, "Armorer");
        let next = reroll(source, 1, "Places/Market.md", &mut || 0.25).unwrap();
        let split = source.find("[!shop] Second").unwrap();
        assert!(next.starts_with(&source[..split]));
        assert!(next.contains("Old one"));
        assert!(!next.contains("Old two"));
        assert!(next.contains("## Services"));
        assert!(next.ends_with("[!/shop]\n[!/scene]\n"));
        let next = set_standing(&next, 1, Standing::Liked).unwrap();
        assert!(next.starts_with(&source[..split]));
    }

    #[test]
    fn creates_missing_stock_and_uses_catalog_aliases() {
        let source = "[!shop]\n| **Type** | Armor |\n[!/shop]\n";
        let stock = vec![Offer {
            name: "Shield".into(),
            price: "10 gp".into(),
            link: true,
            ..Default::default()
        }];
        let next = set_stock(source, 0, &stock).unwrap();
        assert!(next.contains("## Stock\n\n| Item | Price | Notes |"));
        assert_eq!(catalog("Armor").id, "Armorer");
        assert!(!catalog("Tavern").picks.is_empty());
    }
}
