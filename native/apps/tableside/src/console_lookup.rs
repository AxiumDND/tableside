use tableside_core::files;
use tableside_core::lookup::{self, LookupRecord, ITEM_FIELDS};

use super::super::*;

pub(super) struct LookupState {
    system: Option<SystemId>,
    books: Vec<LookupRecord>,
    filter: String,
    selected: Option<String>,
    cache: Option<(String, String, Vec<usize>)>,
    saved: Option<(String, bool)>,
}

impl Default for LookupState {
    fn default() -> Self {
        Self {
            system: None,
            books: Vec::new(),
            filter: "all".into(),
            selected: None,
            cache: None,
            saved: None,
        }
    }
}

impl DmApp {
    pub(in crate::app) fn load_lookup(&mut self, system: SystemId) {
        if self.console.lookup.system == Some(system) {
            self.console.lookup.saved = None;
            return;
        }
        self.lookup = lookup::load_system(system);
        self.console.lookup.system = Some(system);
        self.console.lookup.filter = "all".into();
        self.console.lookup.selected = None;
        self.console.lookup.saved = None;
        self.console.lookup.cache = None;
        if system == SystemId::Dnd5e {
            self.reload_books();
        } else {
            self.console.lookup.books.clear();
        }
    }

    pub(in crate::app) fn ensure_card_lookup(&mut self, system: SystemId) {
        if self.console.lookup.system != Some(system) {
            self.load_lookup(system);
        }
    }

    pub(in crate::app) fn reload_books(&mut self) {
        self.lookup.retain(|r| {
            // Bundled records are identified by their system source.
            matches!(r.source.as_str(), "srd" | "axium" | "pf2e" | "v5")
        });
        let system = self.console.lookup.system.unwrap_or(SystemId::Dnd5e);
        self.console.lookup.books = if system == SystemId::Dnd5e {
            tableside_core::books::load(&self.data_dir)
        } else {
            Vec::new()
        };
        self.lookup
            .extend(self.console.lookup.books.iter().cloned());
        self.console.lookup.cache = None;
        if let Some(selected) = &self.console.lookup.selected {
            if !self.lookup.iter().any(|r| &r.id == selected) {
                self.console.lookup.selected = None;
            }
        }
    }

    fn open_books_folder(&mut self) {
        let result = tableside_core::books::ensure_home(&self.data_dir)
            .and_then(|p| super::open_os_path(&p));
        if let Err(error) = result {
            self.status = format!("Could not open Additional books: {error}");
        }
    }

    pub(in crate::app) fn draw_lookup(&mut self, ui: &mut egui::Ui) {
        let system = self
            .campaign
            .as_ref()
            .map(|c| c.system)
            .unwrap_or(SystemId::Dnd5e);
        if self.console.lookup.system != Some(system) {
            self.load_lookup(system);
        }
        let pack = lookup::system_pack(system);
        ui.horizontal(|ui| {
            theme::heading(ui, "Lookup", 20.0);
            {
                let count = |kind: &str| {
                    self.lookup
                        .iter()
                        .filter(|r| r.kind == kind && r.source == "srd")
                        .count()
                };
                let text = if system == SystemId::Dnd5e {
                    format!("{} spells · {} monsters", count("spell"), count("monster"))
                } else {
                    format!(
                        "{} · {} entries",
                        pack["sourceLabel"].as_str().unwrap_or(""),
                        self.lookup.len()
                    )
                };
                ui.label(egui::RichText::new(text).small().color(theme::muted()));
            }
        });
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.lookup_query)
                .id(egui::Id::unique("lookup-search"))
                .hint_text("Poisoned, fireball, cover…")
                .desired_width(f32::INFINITY),
        );
        if self.console.lookup_focus {
            response.request_focus();
            self.console.lookup_focus = false;
        }
        if response.changed() {
            self.console.lookup.selected = None;
        }
        let mut filters: Vec<(String, String)> = pack["filters"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|r| {
                        (
                            r["id"].as_str().unwrap_or("").to_string(),
                            r["label"].as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (id, label, _) in lookup::extra_sources(&self.console.lookup.books) {
            filters.push((format!("source:{id}"), label));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            ui.spacing_mut().button_padding = Vec2::new(7.0, 2.0);
            for (id, label) in filters {
                let selected = self.console.lookup.filter == id;
                if ui
                    .add(
                        egui::Button::selectable(selected, egui::RichText::new(label).small())
                            .corner_radius(10),
                    )
                    .clicked()
                {
                    self.console.lookup.filter = id;
                    self.console.lookup.selected = None;
                }
            }
        });
        ui.separator();

        egui::Panel::bottom("lookup-footer")
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 4)))
            .show(ui, |ui| {
                if system == SystemId::Dnd5e {
                    ui.horizontal_wrapped(|ui| {
                        let count = self.console.lookup.books.len();
                        let label = if count == 0 {
                            "Open Additional books".to_string()
                        } else {
                            format!("Additional books ({count})")
                        };
                        if ui.small_button(label).clicked() {
                            self.open_books_folder();
                        }
                        if ui.small_button("Reload books").clicked() {
                            self.reload_books();
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(pack["disclaimer"].as_str().unwrap_or(""))
                            .small()
                            .color(theme::muted()),
                    );
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(pack["attribution"].as_str().unwrap_or(""))
                            .size(10.0)
                            .color(theme::muted()),
                    )
                    .wrap(),
                );
            });

        let selected = self
            .console
            .lookup
            .selected
            .as_ref()
            .and_then(|id| self.lookup.iter().find(|r| &r.id == id))
            .cloned();
        if let Some(record) = selected {
            egui::ScrollArea::vertical()
                .id_salt(("lookup-detail", &record.id))
                .auto_shrink([false, false])
                .show(ui, |ui| self.draw_lookup_detail(ui, &record));
            return;
        }

        let valid =
            self.console.lookup.cache.as_ref().is_some_and(|(q, f, _)| {
                *q == self.lookup_query && *f == self.console.lookup.filter
            });
        if !valid {
            let positions: HashMap<*const LookupRecord, usize> = self
                .lookup
                .iter()
                .enumerate()
                .map(|(i, r)| (r as *const LookupRecord, i))
                .collect();
            let indices = lookup::search(
                &self.lookup,
                &self.lookup_query,
                &self.console.lookup.filter,
            )
            .into_iter()
            .filter_map(|r| positions.get(&(r as *const LookupRecord)).copied())
            .collect();
            self.console.lookup.cache = Some((
                self.lookup_query.clone(),
                self.console.lookup.filter.clone(),
                indices,
            ));
        }
        let indices = self
            .console
            .lookup
            .cache
            .as_ref()
            .map(|c| c.2.clone())
            .unwrap_or_default();
        if indices.is_empty() {
            ui.add_space(12.0);
            ui.label(if self.lookup.is_empty() {
                "The bundled lookup data was not found."
            } else {
                "No matches"
            });
            return;
        }
        ui.label(
            egui::RichText::new(format!(
                "{} {}",
                indices.len(),
                if indices.len() == 1 {
                    "result"
                } else {
                    "results"
                }
            ))
            .small()
            .color(theme::muted()),
        );
        let hide = theme::hide_bundled();
        let mut clicked = None;
        egui::ScrollArea::vertical()
            .id_salt("lookup-results")
            .auto_shrink([false, false])
            .show_rows(ui, 44.0, indices.len(), |ui, range| {
                for &index in &indices[range] {
                    let Some(record) = self.lookup.get(index) else {
                        continue;
                    };
                    let art = if hide { None } else { record.artwork() };
                    let name = record.name.clone();
                    let summary = record.summary.clone();
                    let kind = record.kind.clone();
                    let source = if record.source != "srd" {
                        record.source_label.clone()
                    } else {
                        String::new()
                    };
                    let id = record.id.clone();
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                    if response.hovered() {
                        ui.painter().rect_filled(rect, 3, theme::raised());
                    }
                    let mut left = rect.left() + 4.0;
                    if let Some(art) = art {
                        if let Some(tex) = self.art_texture(ui.ctx(), &art, 64) {
                            let image = Rect::from_min_size(
                                Pos2::new(left, rect.top() + 2.0),
                                Vec2::new(30.0, 40.0),
                            );
                            ui.painter().image(
                                tex.id(),
                                image,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            left += 38.0;
                        }
                    }
                    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                    let badge = if source.is_empty() {
                        kind.to_uppercase()
                    } else {
                        format!("{} · {}", kind.to_uppercase(), source)
                    };
                    let badge_color = match kind.as_str() {
                        "monster" => theme::blood(),
                        "weapon" | "gear" => theme::moss(),
                        "condition" | "book" => theme::gold(),
                        _ => theme::muted(),
                    };
                    let badge_rect = painter.text(
                        Pos2::new(rect.right() - 4.0, rect.top() + 4.0),
                        egui::Align2::RIGHT_TOP,
                        badge,
                        egui::FontId::proportional(10.0),
                        badge_color,
                    );
                    let name_clip = Rect::from_min_max(
                        Pos2::new(left, rect.top()),
                        Pos2::new((badge_rect.left() - 6.0).max(left), rect.bottom()),
                    );
                    painter
                        .with_clip_rect(name_clip.intersect(ui.clip_rect()))
                        .text(
                            Pos2::new(left, rect.top() + 3.0),
                            egui::Align2::LEFT_TOP,
                            name,
                            egui::FontId::proportional(14.0),
                            theme::ink(),
                        );
                    painter.text(
                        Pos2::new(left, rect.top() + 23.0),
                        egui::Align2::LEFT_TOP,
                        summary,
                        egui::FontId::proportional(11.5),
                        theme::muted(),
                    );
                    painter.hline(
                        rect.x_range(),
                        rect.bottom(),
                        egui::Stroke::new(1.0, theme::line()),
                    );
                    if response.clicked() {
                        clicked = Some(id);
                    }
                }
            });
        if let Some(id) = clicked {
            self.console.lookup.selected = Some(id);
            self.console.lookup.saved = None;
        }
    }

    fn draw_lookup_detail(&mut self, ui: &mut egui::Ui, record: &LookupRecord) {
        if ui.button("← Results").clicked() {
            self.console.lookup.selected = None;
            self.console.lookup.saved = None;
            return;
        }
        ui.add_space(4.0);
        theme::heading(ui, &record.name, 22.0);
        ui.label(
            egui::RichText::new(&record.summary)
                .small()
                .color(theme::muted()),
        );
        if !theme::hide_bundled() {
            if let Some(path) = record.artwork() {
                if let Some(tex) = self.art_texture(ui.ctx(), &path, 512) {
                    let size = tex.resolution_vec2();
                    let max_height = if record.kind == "monster" {
                        260.0
                    } else {
                        170.0
                    };
                    let scale = (ui.available_width() / size.x).min(max_height / size.y);
                    ui.image((tex.id(), size * scale));
                }
            }
        }
        ui.add_space(4.0);

        match record.kind.as_str() {
            "monster" => {
                let markdown = record.markdown();
                let start = markdown.find("```statblock").unwrap_or(0);
                let end = markdown[start + 3..]
                    .find("```")
                    .map(|i| start + 3 + i + 3)
                    .unwrap_or(markdown.len());
                let mut selected = None;
                let _ = draw_markdown(
                    ui,
                    &markdown[start..end],
                    None,
                    "",
                    &mut self.textures,
                    &mut selected,
                );
                let desc = record.field("desc");
                if !desc.is_empty() {
                    ui.label(desc);
                }
            }
            "spell" => {
                for (label, key) in [
                    ("Casting Time", "castingTime"),
                    ("Range", "range"),
                    ("Components", "components"),
                    ("Duration", "duration"),
                ] {
                    let mut value = record.field(key);
                    if value.is_empty() {
                        value = "—".into();
                    }
                    if key == "duration" {
                        if record.data["concentration"].as_bool() == Some(true) {
                            value.push_str(" (Concentration)");
                        }
                        if record.data["ritual"].as_bool() == Some(true) {
                            value.push_str(" · Ritual");
                        }
                    }
                    detail_field(ui, label, &value);
                }
                let classes = record.field("classes");
                if !classes.is_empty() {
                    detail_field(ui, "Lists", &classes);
                }
                prose(ui, &record.field("desc"));
                let higher = record.field("higherLevel");
                if !higher.is_empty() {
                    prose(ui, &format!("Using a Higher-Level Spell Slot. {higher}"));
                }
            }
            _ => {
                for key in ITEM_FIELDS {
                    let value = record.field(key);
                    if !value.is_empty() {
                        detail_field(ui, key, &value);
                    }
                }
                prose(ui, &record.field("desc"));
            }
        }

        ui.add_space(6.0);
        if record.kind == "monster" {
            if ui
                .add_enabled(
                    self.campaign.is_some(),
                    egui::Button::new("Add to combat")
                        .min_size(Vec2::new(ui.available_width(), 28.0)),
                )
                .clicked()
            {
                self.add_lookup_monster(record);
            }
        }
        if let Some(folder) = record.library_folder() {
            let label = match folder {
                "bestiary" => "Bestiary",
                "spells" => "Spells",
                _ => "Gear",
            };
            let status = self
                .console
                .lookup
                .saved
                .as_ref()
                .filter(|(id, _)| *id == record.id)
                .map(|(_, existed)| *existed);
            let text = match status {
                Some(true) => format!("Already in {label}"),
                Some(false) => format!("Added to {label}"),
                None => format!("Add to {label}"),
            };
            if ui
                .add_enabled(
                    self.campaign.is_some(),
                    egui::Button::new(text).min_size(Vec2::new(ui.available_width(), 28.0)),
                )
                .clicked()
                && self.preserve_unsaved()
            {
                if let Some(campaign) = &self.campaign {
                    let result = files::save_lookup(
                        campaign,
                        folder,
                        record.gear_subfolder(),
                        &record.name,
                        &record.markdown(),
                        &record.field("school"),
                        theme::hide_bundled(),
                    );
                    match result {
                        Ok((path, existed)) => {
                            self.reload_campaign();
                            self.console.search_cache = None;
                            self.open_file(&path);
                            self.console.lookup.saved = Some((record.id.clone(), existed));
                            self.status = if existed {
                                format!("{path} already exists.")
                            } else {
                                format!("Added {path} to the campaign.")
                            };
                        }
                        Err(error) => self.status = format!("Could not add this entry: {error}"),
                    }
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Copy text").clicked() {
                ui.ctx().copy_text(record.markdown());
                self.status = format!("Copied {}.", record.name);
            }
            if record.kind == "monster" {
                let initiative = record.data["initiativeBonus"].as_i64().unwrap_or(0);
                if ui.button("Roll initiative").clicked() {
                    let expr = if initiative == 0 {
                        "1d20".to_string()
                    } else {
                        format!("1d20{initiative:+}")
                    };
                    self.roll(&expr, true);
                }
            }
        });
        if !record.source_label.is_empty() {
            let source = if matches!(record.source.as_str(), "srd" | "pf2e" | "v5" | "axium") {
                record.source_label.clone()
            } else {
                format!("From your {} file", record.source_label)
            };
            ui.label(egui::RichText::new(source).small().color(theme::muted()));
        }
    }

    fn add_lookup_monster(&mut self, record: &LookupRecord) {
        let Some(campaign) = self.campaign.as_mut() else {
            return;
        };
        let hp = record.data["hp"].as_i64().unwrap_or(10) as i32;
        let ac = record.data["ac"].as_i64().unwrap_or(10) as i32;
        let mut n = 1;
        let mut id = format!("lookup-{}-{n}", record.id);
        while campaign.combat.combatants.iter().any(|c| c.id == id) {
            n += 1;
            id = format!("lookup-{}-{n}", record.id);
        }
        let same = campaign
            .combat
            .combatants
            .iter()
            .filter(|c| c.name == record.name || c.name.starts_with(&format!("{} ", record.name)))
            .count();
        let name = if same == 0 {
            record.name.clone()
        } else {
            format!("{} {}", record.name, same + 1)
        };
        let stat_block = tableside_core::combat_sheet::combatant_from_monster(record.data.clone())
            .and_then(|c| c.stat_block);
        campaign.combat.combatants.push(Combatant {
            id,
            name: name.clone(),
            kind: CombatantKind::Monster,
            initiative: 0,
            hp,
            max_hp: hp,
            ac,
            willpower: None,
            max_willpower: None,
            hunger: None,
            notes: None,
            source_id: None,
            conditions: Vec::new(),
            stat_block,
            ..Default::default()
        });
        self.persist_combat();
        self.status = format!("Added {name} to combat.");
    }
}

fn detail_field(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(label).color(theme::muted()));
        ui.label(value);
    });
}

fn prose(ui: &mut egui::Ui, text: &str) {
    for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        ui.add(egui::Label::new(paragraph).wrap());
    }
}
