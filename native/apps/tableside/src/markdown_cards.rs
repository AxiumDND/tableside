use super::*;
use std::collections::BTreeMap;
use tableside_core::note_cards::{self as nc, Callout, Treasure};
use tableside_core::settings::Currency;
use tableside_core::shop::{self, Offer, Standing};
use tableside_core::wiki::{self, LinkKind, Resolved};

#[derive(Debug, Clone)]
pub(in crate::app) struct Change {
    pub markdown: String,
    pub gear: Option<LookupRecord>,
}

#[derive(Clone)]
struct PendingHeading {
    path: String,
    heading: String,
    fresh: bool,
}

fn pending_id() -> egui::Id {
    egui::Id::unique("markdown-pending-heading")
}

pub(super) fn clear_pending_heading(ctx: &egui::Context, path: &str) {
    ctx.data_mut(|d| {
        if let Some(mut pending) = d.get_temp::<PendingHeading>(pending_id()) {
            if pending.path == path {
                if pending.fresh {
                    pending.fresh = false;
                    d.insert_temp(pending_id(), pending);
                    ctx.request_repaint();
                } else {
                    d.remove::<PendingHeading>(pending_id());
                }
            }
        }
    });
}

pub(super) fn structured_treasure(body: &str) -> bool {
    body.lines().any(|line| {
        let t = line.trim().to_lowercase();
        ["coin", "mundane", "magic", "hidden", "notes"]
            .iter()
            .any(|label| t.starts_with(&format!("**{label}:**")))
    }) || body.trim().is_empty()
}

#[derive(Clone, Default)]
struct PartyState {
    editing: bool,
    picker: bool,
    query: String,
}

#[derive(Clone, Default)]
struct TreasureState {
    editing: bool,
    picker: bool,
    query: String,
    base: String,
    base_title: String,
    title: String,
    coins: BTreeMap<String, String>,
    mundane: String,
    magic: String,
    hidden: String,
    notes: String,
}

impl TreasureState {
    fn reset(&mut self, title: &str, body: &str, currencies: &[Currency]) {
        let t = nc::parse_treasure(title, body, currencies);
        self.base = body.to_string();
        self.base_title = title.to_string();
        self.title = t.title;
        self.coins = t.coins;
        self.mundane = t.mundane.join("\n");
        self.magic = t.magic.join("\n");
        self.hidden = t.hidden;
        self.notes = t.notes;
    }

    fn fields(&self) -> Treasure {
        Treasure {
            title: self.title.clone(),
            coins: self.coins.clone(),
            mundane: nc::item_lines(&self.mundane),
            magic: nc::item_lines(&self.magic),
            hidden: self.hidden.clone(),
            notes: self.notes.clone(),
        }
    }
}

#[derive(Clone, Default)]
struct ShopState {
    open: bool,
    query: String,
    name: String,
    price: String,
}

#[derive(Clone)]
struct Cached<T> {
    time: f64,
    value: T,
}

fn cached<T: Clone + Send + Sync + 'static>(
    ui: &egui::Ui,
    id: egui::Id,
    load: impl FnOnce() -> T,
) -> T {
    let now = ui.input(|i| i.time);
    if let Some(c) = ui.data(|d| d.get_temp::<Cached<T>>(id)) {
        if now >= c.time && now - c.time < 1.0 {
            return c.value;
        }
    }
    let value = load();
    ui.data_mut(|d| {
        d.insert_temp(
            id,
            Cached {
                time: now,
                value: value.clone(),
            },
        )
    });
    value
}

fn load<T: Clone + Default + Send + Sync + 'static>(ui: &egui::Ui, id: egui::Id) -> T {
    ui.data(|d| d.get_temp::<T>(id)).unwrap_or_default()
}

fn store<T: Clone + Send + Sync + 'static>(ui: &egui::Ui, id: egui::Id, value: T) {
    ui.data_mut(|d| d.insert_temp(id, value));
}

fn small_label(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).small().color(muted()));
}

fn dash(value: &str) -> &str {
    if value.is_empty() {
        "—"
    } else {
        value
    }
}

impl Renderer<'_> {
    pub(super) fn scroll_to_heading(&mut self, ui: &mut egui::Ui, title: &str) {
        let Some(pending) = ui.data(|d| d.get_temp::<PendingHeading>(pending_id())) else {
            return;
        };
        if pending.path != self.note_path {
            return;
        }
        let wanted = wiki::heading_id(&pending.heading);
        let actual = wiki::heading_id(&plain(title));
        if !wanted.is_empty() && wanted == actual {
            let rect = ui.available_rect_before_wrap();
            let rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 24.0));
            ui.scroll_to_rect(rect, Some(egui::Align::TOP));
            ui.data_mut(|d| d.remove::<PendingHeading>(pending_id()));
        }
    }

    pub(super) fn note_link(&mut self, ui: &mut egui::Ui, rich: egui::RichText, target: Resolved) {
        let response = ui.link(rich.color(gold()));
        let response = response.on_hover_ui(|ui| {
            let Some(campaign) = self.campaign else {
                return;
            };
            if target.kind != LinkKind::Note {
                ui.label(&target.path);
                if target.kind == LinkKind::Image {
                    if let Some(tex) = self
                        .textures
                        .get(ui.ctx(), &campaign.folder.join(&target.path))
                    {
                        let size = tex.resolution_vec2();
                        let scale = (288.0 / size.x).min(144.0 / size.y).min(1.0);
                        ui.image((tex.id(), size * scale));
                    }
                }
                return;
            }
            let hide = theme::hide_bundled();
            let id = egui::Id::unique(("wiki-preview", &campaign.folder, &target.path, hide));
            let preview = cached(ui, id, || {
                read_note(&campaign.folder, &target.path)
                    .ok()
                    .map(|text| wiki::preview(campaign, &target.path, &text, hide))
            });
            ui.set_max_width(288.0);
            if let Some(preview) = preview {
                let image = preview
                    .image
                    .as_ref()
                    .map(|p| campaign.folder.join(p))
                    .or_else(|| {
                        if hide {
                            None
                        } else if wiki::path_has_folder(&target.path, "bestiary") {
                            tableside_core::files::find_resource_art(
                                "srd-portraits",
                                wiki::stem(&target.path),
                            )
                        } else if wiki::path_has_folder(&target.path, "gear") {
                            tableside_core::files::find_resource_art(
                                "srd-items",
                                wiki::stem(&target.path),
                            )
                        } else {
                            None
                        }
                    });
                if let Some(image) = image {
                    if let Some(tex) = self.textures.get(ui.ctx(), &image) {
                        let size = tex.resolution_vec2();
                        let scale = (288.0 / size.x).min(144.0 / size.y).min(1.0);
                        ui.image((tex.id(), size * scale));
                    }
                }
                ui.label(
                    egui::RichText::new(&preview.title)
                        .family(theme::display())
                        .size(15.0)
                        .color(gold()),
                );
                if !preview.tagline.is_empty() {
                    small_label(ui, &preview.tagline);
                }
                for (label, value) in &preview.facts {
                    ui.horizontal_wrapped(|ui| {
                        small_label(ui, label);
                        ui.label(egui::RichText::new(value).small());
                    });
                }
                if !preview.blurb.is_empty() {
                    ui.label(egui::RichText::new(&preview.blurb).size(12.0));
                }
                if preview.tagline.is_empty()
                    && preview.facts.is_empty()
                    && preview.blurb.is_empty()
                {
                    small_label(ui, "Open to view this sheet.");
                }
                small_label(ui, &target.path);
            } else {
                ui.label(&target.path);
                small_label(ui, "Open to view this sheet.");
            }
        });
        if response.clicked() {
            if let Some(heading) = target.heading {
                ui.data_mut(|d| {
                    d.insert_temp(
                        pending_id(),
                        PendingHeading {
                            path: target.path.clone(),
                            heading,
                            fresh: true,
                        },
                    )
                });
            } else {
                ui.data_mut(|d| d.remove::<PendingHeading>(pending_id()));
            }
            self.follow = Some(target.path);
        }
    }

    fn direct_link(&mut self, ui: &mut egui::Ui, path: &str, label: &str) {
        self.note_link(
            ui,
            egui::RichText::new(label),
            Resolved {
                path: path.to_string(),
                kind: LinkKind::Note,
                heading: None,
            },
        );
    }

    fn card_id(&self, card: &Callout) -> egui::Id {
        egui::Id::unique((
            "interactive-card",
            self.campaign.map(|c| c.folder.clone()),
            self.note_path,
            card.start,
            &card.kind,
            self.editable,
        ))
    }

    fn emit(&mut self, markdown: Option<String>, gear: Option<LookupRecord>) {
        if !self.editable || self.change.is_some() {
            return;
        }
        if let Some(markdown) = markdown {
            if markdown != self.source || gear.is_some() {
                self.change = Some(Change { markdown, gear });
            }
        }
    }

    fn card_header(&mut self, ui: &mut egui::Ui, card: &Callout, editing: &mut bool) -> bool {
        let mut toggled = false;
        ui.horizontal_wrapped(|ui| {
            let color = if card.kind == "treasure" {
                moss()
            } else {
                gold()
            };
            ui.label(
                egui::RichText::new(block_label(&card.kind).to_uppercase())
                    .family(theme::bold())
                    .size(12.0)
                    .color(color),
            );
            if !card.title.is_empty() {
                self.rich(
                    ui,
                    &card.title,
                    TextStyle {
                        size: 18.0,
                        color: gold(),
                        display: true,
                        ..Default::default()
                    },
                );
            }
            if self.editable {
                let label = if *editing { "Done" } else { "Edit" };
                if ui.small_button(label).clicked() {
                    *editing = !*editing;
                    toggled = true;
                }
            }
        });
        ui.add_space(3.0);
        toggled
    }

    pub(super) fn special_card(&mut self, ui: &mut egui::Ui, card: &Callout, body: &[Block]) {
        if card.kind == "party" {
            self.party_card(ui, card, body);
        } else {
            self.treasure_card(ui, card, body);
        }
    }

    fn party_card(&mut self, ui: &mut egui::Ui, card: &Callout, body: &[Block]) {
        let Some(campaign) = self.campaign else {
            return;
        };
        let id = self.card_id(card);
        let mut state: PartyState = load(ui, id);
        self.card_header(ui, card, &mut state.editing);
        let text = card.body(self.source);
        let from = self.note_path;
        let cache_id = egui::Id::unique(("party-rows", id, &text, campaign.files.len()));
        let rows = cached(ui, cache_id, || nc::party_rows(&text, from, campaign));

        let pcs: Vec<_> = rows.iter().filter(|r| !r.companion).collect();
        if !pcs.is_empty() {
            egui::ScrollArea::horizontal()
                .id_salt((id, "party-table"))
                .show(ui, |ui| {
                    egui::Grid::new((id, "party-grid"))
                        .striped(true)
                        .spacing([12.0, 5.0])
                        .show(ui, |ui| {
                            for label in ["Name", "Race", "Class", "AC", "HP", "PP"] {
                                let response = ui.label(
                                    egui::RichText::new(label)
                                        .small()
                                        .family(theme::bold())
                                        .color(muted()),
                                );
                                if label == "PP" {
                                    response.on_hover_text("Passive Perception");
                                }
                            }
                            ui.end_row();
                            for row in &pcs {
                                ui.horizontal(|ui| {
                                    self.direct_link(ui, &row.path, &row.name);
                                    if row.web_sheet
                                        && ui
                                            .small_button("Web")
                                            .on_hover_text(
                                                "Open the character sheet with its web link",
                                            )
                                            .clicked()
                                    {
                                        self.follow = Some(row.path.clone());
                                    }
                                });
                                ui.label(dash(&row.race));
                                ui.label(dash(&row.class_name));
                                ui.label(dash(&row.ac));
                                ui.label(dash(&row.hp));
                                ui.label(dash(&row.pp));
                                ui.end_row();
                            }
                        });
                });
        }

        let editing = self.editable && state.editing;
        let companions: Vec<_> = rows.iter().filter(|r| r.companion).collect();
        if !companions.is_empty() || editing {
            ui.add_space(4.0);
            small_label(ui, "TRAVELLING WITH");
            if companions.is_empty() {
                small_label(ui, "No companions linked yet.");
            }
            for (i, row) in companions.iter().enumerate() {
                ui.push_id((id, "companion", i), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        self.direct_link(ui, &row.path, &row.name);
                        if editing && ui.small_button("Remove").clicked() {
                            let next = nc::remove_companion(
                                &text,
                                &row.stem,
                                Some((campaign, from, &row.path)),
                            );
                            self.emit(nc::replace_callout(self.source, card, None, &next), None);
                        }
                    });
                });
            }
        }

        if editing {
            ui.horizontal_wrapped(|ui| {
                small_label(ui, "COMPANIONS");
                let label = if state.picker {
                    "Close lookup"
                } else {
                    "Add NPC…"
                };
                if ui.small_button(label).clicked() {
                    state.picker = !state.picker;
                }
            });
            if state.picker {
                ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .id(id.with("npc-search"))
                        .hint_text("Search NPCs…")
                        .desired_width(f32::INFINITY),
                );
                let q = state.query.trim().to_lowercase();
                let hits: Vec<_> = nc::npc_notes(&wiki::notes(campaign))
                    .into_iter()
                    .filter(|n| {
                        !nc::party_has_link(&text, &n.stem)
                            && !rows.iter().any(|r| r.path == n.path)
                            && (q.is_empty()
                                || wiki::display_name(&n.stem).to_lowercase().contains(&q))
                    })
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt((id, "npc-list"))
                    .max_height(192.0)
                    .show(ui, |ui| {
                        if hits.is_empty() {
                            small_label(
                                ui,
                                if q.is_empty() {
                                    "No NPC sheets left to add."
                                } else {
                                    "No matching NPCs."
                                },
                            );
                        }
                        for note in hits {
                            let label = format!("{}    NPC", wiki::display_name(&note.stem));
                            if ui
                                .push_id(&note.path, |ui| ui.button(label))
                                .inner
                                .on_hover_text(&note.path)
                                .clicked()
                            {
                                let next = nc::add_companion(&text, &note.stem);
                                self.emit(
                                    nc::replace_callout(self.source, card, None, &next),
                                    None,
                                );
                                state.query.clear();
                            }
                        }
                    });
            }
        } else {
            state.picker = false;
        }

        let remainder: Vec<Block> = body
            .iter()
            .filter(|b| match b {
                Block::Line(line) => !nc::party_line_is_roster(line),
                _ => true,
            })
            .cloned()
            .collect();
        if remainder
            .iter()
            .any(|b| !matches!(b, Block::Line(l) if l.trim().is_empty()))
        {
            ui.add_space(4.0);
            self.blocks(ui, &remainder, false);
        }
        store(ui, id, state);
    }

    fn currencies(&self) -> Vec<Currency> {
        self.currencies
            .get_or_init(|| {
                self.campaign
                    .map(|c| tableside_core::settings::campaign_currencies(&c.folder))
                    .unwrap_or_else(tableside_core::settings::default_currencies)
            })
            .clone()
    }

    fn save_treasure(
        &mut self,
        card: &Callout,
        state: &TreasureState,
        currencies: &[Currency],
        gear: Option<LookupRecord>,
    ) {
        let fields = state.fields();
        let original = nc::parse_treasure(&state.base_title, &state.base, currencies);
        if fields == original && gear.is_none() {
            return;
        }
        let next = nc::update_treasure(self.source, card, &fields, currencies);
        self.emit(next, gear);
    }

    fn treasure_card(&mut self, ui: &mut egui::Ui, card: &Callout, body: &[Block]) {
        let Some(campaign) = self.campaign else {
            return;
        };
        let id = self.card_id(card);
        let mut state: TreasureState = load(ui, id);
        let currencies = {
            let cid = egui::Id::unique(("treasure-currencies", &campaign.folder));
            cached(ui, cid, || self.currencies())
        };
        let text = card.body(self.source);
        if state.base != text || state.base_title != card.title || !state.editing {
            state.reset(&card.title, &text, &currencies);
        }
        let was_editing = state.editing;
        let toggled = self.card_header(ui, card, &mut state.editing);
        if toggled && was_editing {
            self.save_treasure(card, &state, &currencies, None);
            state.picker = false;
        }

        if self.editable && state.editing {
            let mut commit = false;
            let mut field = |ui: &mut egui::Ui,
                             key: &str,
                             label: &str,
                             value: &mut String,
                             multiline: bool,
                             hint: &str| {
                small_label(ui, label);
                let edit = if multiline {
                    egui::TextEdit::multiline(value).desired_rows(3)
                } else {
                    egui::TextEdit::singleline(value)
                };
                let response = ui.add(
                    edit.id(id.with(key))
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                );
                commit |= response.lost_focus();
            };
            field(ui, "title", "Title", &mut state.title, false, "");

            small_label(ui, "Coin");
            ui.horizontal_wrapped(|ui| {
                for currency in &currencies {
                    ui.vertical(|ui| {
                        small_label(ui, &format!("{} ({})", currency.label, currency.abbr));
                        let value = state.coins.entry(currency.abbr.to_lowercase()).or_default();
                        let response = ui.add(
                            egui::TextEdit::singleline(value)
                                .id(id.with(("coin", &currency.id)))
                                .desired_width(90.0)
                                .hint_text("0"),
                        );
                        commit |= response.lost_focus();
                    });
                }
            });

            let mut picked: Option<(String, bool, Option<LookupRecord>)> = None;
            ui.horizontal_wrapped(|ui| {
                small_label(ui, "Items");
                let label = if state.picker {
                    "Close lookup"
                } else {
                    "Add item…"
                };
                if ui.small_button(label).clicked() {
                    state.picker = !state.picker;
                }
            });
            if state.picker {
                if self.lookup.is_empty() {
                    self.load_lookup = true;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut state.query)
                        .id(id.with("item-search"))
                        .hint_text("Search Gear, SRD, and books…")
                        .desired_width(f32::INFINITY),
                );
                let notes = wiki::notes(campaign);
                let hits = nc::search_treasure(&state.query, &notes, self.lookup);
                egui::ScrollArea::vertical()
                    .id_salt((id, "item-list"))
                    .max_height(192.0)
                    .show(ui, |ui| {
                        if hits.is_empty() {
                            small_label(
                                ui,
                                if state.query.trim().is_empty() {
                                    "No Gear notes yet — type to search the SRD and books."
                                } else {
                                    "No matching items."
                                },
                            );
                        }
                        for (i, hit) in hits.iter().enumerate() {
                            let kind = if hit.magic { "Magic" } else { "Mundane" };
                            let origin = if hit.note_path.is_some() {
                                " · Gear"
                            } else {
                                ""
                            };
                            let response = ui
                                .push_id((id, "item", i), |ui| {
                                    ui.button(format!("{}    {kind}{origin}", hit.name))
                                })
                                .inner;
                            let response = if hit.summary.is_empty() {
                                response
                            } else {
                                response.on_hover_text(&hit.summary)
                            };
                            if response.clicked() {
                                let record = hit
                                    .record
                                    .and_then(|r| self.lookup.get(r))
                                    .filter(|_| hit.note_path.is_none())
                                    .cloned();
                                picked = Some((
                                    nc::treasure_item_line(hit, self.lookup),
                                    hit.magic,
                                    record,
                                ));
                            }
                        }
                    });
            }

            let mut commit2 = false;
            for (key, label, value, multiline, hint) in [
                ("mundane", "Mundane items", &mut state.mundane, true, ""),
                ("magic", "Magic items", &mut state.magic, true, ""),
                (
                    "hidden",
                    "Hidden",
                    &mut state.hidden,
                    false,
                    "Perception / Investigation DC …",
                ),
                ("notes", "Notes", &mut state.notes, true, ""),
            ] {
                small_label(ui, label);
                let edit = if multiline {
                    egui::TextEdit::multiline(value).desired_rows(2)
                } else {
                    egui::TextEdit::singleline(value)
                };
                let response = ui.add(
                    edit.id(id.with(key))
                        .desired_width(f32::INFINITY)
                        .hint_text(hint),
                );
                commit2 |= response.lost_focus();
            }

            if let Some((line, magic, record)) = picked {
                let list = if magic {
                    &mut state.magic
                } else {
                    &mut state.mundane
                };
                let mut items = nc::item_lines(list);
                items.push(line);
                *list = items.join("\n");
                self.save_treasure(card, &state, &currencies, record);
                state.query.clear();
            } else if commit || commit2 {
                self.save_treasure(card, &state, &currencies, None);
            }
        } else if !structured_treasure(&text) {
            self.blocks(ui, body, false);
        } else {
            let t = nc::parse_treasure(&card.title, &text, &currencies);
            let coins: Vec<_> = currencies
                .iter()
                .filter_map(|c| {
                    t.coins
                        .get(&c.abbr.to_lowercase())
                        .filter(|v| !v.trim().is_empty())
                        .map(|v| (v.trim().to_string(), c.abbr.clone()))
                })
                .collect();
            if coins.is_empty() {
                small_label(ui, "No coin listed.");
            } else {
                ui.horizontal_wrapped(|ui| {
                    for (amount, abbr) in &coins {
                        egui::Frame::new()
                            .fill(raised())
                            .corner_radius(4)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(format!("{amount} {abbr}"))
                                        .color(gold())
                                        .family(theme::bold()),
                                );
                            });
                    }
                });
            }
            ui.add_space(4.0);
            let render_list =
                |this: &mut Self, ui: &mut egui::Ui, label: &str, items: &[String]| {
                    small_label(ui, &label.to_uppercase());
                    if items.is_empty() {
                        small_label(ui, "None");
                    }
                    for item in items {
                        this.rich(ui, item, TextStyle::default());
                    }
                };
            if ui.available_width() >= 480.0 {
                ui.columns(2, |cols| {
                    render_list(self, &mut cols[0], "Mundane", &t.mundane);
                    render_list(self, &mut cols[1], "Magic", &t.magic);
                });
            } else {
                render_list(self, ui, "Mundane", &t.mundane);
                render_list(self, ui, "Magic", &t.magic);
            }
            if !t.hidden.trim().is_empty() {
                ui.add_space(4.0);
                self.rich(
                    ui,
                    &format!("**Hidden:** {}", t.hidden.trim()),
                    TextStyle::default(),
                );
            }
            if !t.notes.trim().is_empty() {
                ui.add_space(4.0);
                self.rich(
                    ui,
                    t.notes.trim(),
                    TextStyle {
                        color: muted(),
                        ..Default::default()
                    },
                );
            }
            if coins.is_empty()
                && t.mundane.is_empty()
                && t.magic.is_empty()
                && t.hidden.is_empty()
                && t.notes.is_empty()
            {
                small_label(ui, "No loot listed yet.");
            }

            // Show any introductory text and nested cards that are outside the standard fields.
            let mut extra = Vec::new();
            let mut in_preamble = true;
            for block in body {
                match block {
                    Block::Line(line) if in_preamble => {
                        let l = line.trim().to_lowercase();
                        if ["coin", "mundane", "magic", "hidden", "notes"]
                            .iter()
                            .any(|label| l.starts_with(&format!("**{label}:**")))
                        {
                            in_preamble = false;
                        } else {
                            extra.push(block.clone());
                        }
                    }
                    Block::Callout { .. } | Block::Shop(_) => extra.push(block.clone()),
                    _ => {}
                }
            }
            if !extra.is_empty() {
                self.blocks(ui, &extra, false);
            }
        }
        store(ui, id, state);
    }

    pub(super) fn shop_card(&mut self, ui: &mut egui::Ui, index: usize) {
        let Some(shop_info) = self.shops.get(index).cloned() else {
            return;
        };
        let id = egui::Id::unique((
            "interactive-shop",
            self.campaign.map(|c| c.folder.clone()),
            self.note_path,
            index,
            self.editable,
        ));
        let mut state: ShopState = load(ui, id);
        let source = self.source;
        let stock = shop::parse_stock(source, &shop_info);
        let standing = shop::standing(source, &shop_info);
        let catalog = shop::shop_catalog(source, &shop_info);
        self.scroll_to_heading(ui, "Stock");

        ui.push_id(id, |ui| {
            theme::card(line()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    theme::heading(ui, "Stock", 20.0);
                    if self.editable {
                        let label = if state.open {
                            "Close picker"
                        } else {
                            "Add item…"
                        };
                        if ui.button(label).clicked() {
                            state.open = !state.open;
                        }
                        if ui.button("Reroll stock").clicked() {
                            let next = shop::reroll(source, index, self.note_path, &mut || {
                                rand::random::<f64>()
                            });
                            self.emit(next, None);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    small_label(ui, "Party");
                    for option in Standing::ALL {
                        let response = ui.add_enabled(
                            self.editable,
                            egui::Button::selectable(standing == option, option.label()),
                        );
                        if response.clicked() && standing != option {
                            self.emit(shop::set_standing(source, index, option), None);
                        }
                    }
                    small_label(ui, standing.blurb());
                });

                let mut added: Option<Offer> = None;
                if self.editable && state.open {
                    ui.separator();
                    ui.add(
                        egui::TextEdit::singleline(&mut state.query)
                            .id(id.with("search"))
                            .hint_text("Search this shop’s goods…")
                            .desired_width(f32::INFINITY),
                    );
                    let q = state.query.trim().to_lowercase();
                    let picks: Vec<_> = catalog
                        .picks
                        .iter()
                        .filter(|row| {
                            !stock
                                .iter()
                                .any(|s| s.name.to_lowercase() == row.name.to_lowercase())
                                && (q.is_empty()
                                    || format!("{} {} {}", row.name, row.price, row.notes)
                                        .to_lowercase()
                                        .contains(&q))
                        })
                        .collect();
                    egui::ScrollArea::vertical()
                        .id_salt((id, "picks"))
                        .max_height(192.0)
                        .show(ui, |ui| {
                            if picks.is_empty() {
                                small_label(ui, "Nothing left that matches.");
                            }
                            for row in picks {
                                if ui
                                    .button(format!("{}    {}", row.name, row.price))
                                    .clicked()
                                {
                                    added = Some(row.clone());
                                }
                            }
                        });
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.name)
                                .id(id.with("custom-name"))
                                .hint_text("Other item")
                                .desired_width(180.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut state.price)
                                .id(id.with("custom-price"))
                                .hint_text("Price")
                                .desired_width(90.0),
                        );
                        if ui
                            .add_enabled(!state.name.trim().is_empty(), egui::Button::new("Add"))
                            .clicked()
                        {
                            let name = state.name.trim().to_string();
                            if !stock
                                .iter()
                                .any(|s| s.name.to_lowercase() == name.to_lowercase())
                            {
                                added = Some(Offer {
                                    name,
                                    price: state.price.trim().to_string(),
                                    link: false,
                                    ..Default::default()
                                });
                            }
                        }
                    });
                }
                if let Some(offer) = added {
                    let mut next = stock.clone();
                    next.push(offer);
                    self.emit(shop::set_stock(source, index, &next), None);
                    state.query.clear();
                    state.name.clear();
                    state.price.clear();
                }

                ui.add_space(4.0);
                if stock.is_empty() {
                    small_label(
                        ui,
                        if self.editable {
                            "No stock yet. Add an item or reroll."
                        } else {
                            "No stock yet."
                        },
                    );
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt((id, "stock-scroll"))
                        .show(ui, |ui| {
                            egui::Grid::new((id, "stock-grid"))
                                .striped(true)
                                .spacing([14.0, 5.0])
                                .show(ui, |ui| {
                                    for label in [
                                        "Item",
                                        if standing == Standing::Neutral {
                                            "Price"
                                        } else {
                                            "They pay"
                                        },
                                        "Notes",
                                        "",
                                    ] {
                                        small_label(ui, label);
                                    }
                                    ui.end_row();
                                    for (i, row) in stock.iter().enumerate() {
                                        ui.label(wiki::clean_wiki(&row.name));
                                        ui.horizontal(|ui| {
                                            let paid = shop::adjust_price(&row.price, standing);
                                            ui.label(egui::RichText::new(&paid).color(muted()));
                                            if paid != row.price.trim() {
                                                ui.label(
                                                    egui::RichText::new(&row.price)
                                                        .small()
                                                        .color(muted())
                                                        .strikethrough(),
                                                );
                                            }
                                        });
                                        ui.label(egui::RichText::new(&row.notes).color(muted()));
                                        if self.editable {
                                            if ui
                                                .push_id((id, "remove", i), |ui| {
                                                    ui.small_button("Remove")
                                                })
                                                .inner
                                                .clicked()
                                            {
                                                let mut next = stock.clone();
                                                next.remove(i);
                                                self.emit(
                                                    shop::set_stock(source, index, &next),
                                                    None,
                                                );
                                            }
                                        } else {
                                            ui.label("");
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
            ui.add_space(8.0);
        });
        store(ui, id, state);
    }
}

impl DmApp {
    pub(in crate::app) fn draw_interactive_note(
        &mut self,
        ui: &mut egui::Ui,
        path: &str,
    ) -> Option<String> {
        let output = draw_interactive(
            ui,
            &self.note_text,
            self.campaign.as_ref(),
            path,
            &mut self.textures,
            &mut self.selected_image,
            &self.lookup,
        );
        if output.load_lookup {
            if let Some(system) = self.campaign.as_ref().map(|c| c.system) {
                self.ensure_card_lookup(system);
            }
        }
        if let Some(change) = output.change {
            self.persist_card_change(path, change);
            ui.ctx().request_repaint();
        }
        output.follow
    }

    fn persist_card_change(&mut self, path: &str, change: Change) {
        if self.editing || self.note_dirty || self.open_path.as_deref() != Some(path) {
            return;
        }
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        match read_note(&campaign.folder, path) {
            Ok(disk) if disk == self.note_text => {}
            Ok(_) => {
                self.status =
                    "Could not save the card: the note changed on disk. Reopen the note and try again."
                        .into();
                return;
            }
            Err(error) => {
                self.status = format!("Could not save the note: {error}");
                return;
            }
        }
        let mut created = false;
        if let Some(record) = &change.gear {
            match tableside_core::files::save_lookup(
                campaign,
                "gear",
                record.gear_subfolder(),
                &record.name,
                &record.markdown(),
                &record.field("school"),
                theme::hide_bundled(),
            ) {
                Ok((_, existed)) => created = !existed,
                Err(error) => {
                    self.status = format!("Could not add the item to Gear: {error}");
                    return;
                }
            }
        }
        match write_note(&campaign.folder, path, &change.markdown) {
            Ok(()) => {
                self.note_text = change.markdown;
                self.record_note_disk();
                self.status = "Saved.".into();
                if created {
                    self.reload_campaign();
                }
            }
            Err(error) => {
                self.status = format!("Could not save the note: {error}");
                if created {
                    self.reload_campaign();
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_interactive(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
    lookup: &[LookupRecord],
) -> DrawOutput {
    draw_with(
        ui,
        markdown,
        campaign,
        path,
        textures,
        selected,
        Some(lookup),
    )
}
