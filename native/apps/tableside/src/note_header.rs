//! Note header actions and state updates after saving.

use super::*;

impl DmApp {
    /// Follow a filename change caused by saving a note with a different title.
    pub(super) fn follow_saved_title(&mut self) {
        let (Some(campaign), Some(from)) = (&self.campaign, self.open_path.clone()) else {
            return;
        };
        let folder = campaign.folder.clone();
        match tableside_core::note_save::rename_to_title(&folder, &from, &self.note_text) {
            Ok((to, link_error)) => {
                if to == from {
                    return;
                }
                let remap = |p: &mut String| {
                    if *p == from {
                        *p = to.clone();
                    }
                };
                self.open_path = Some(to.clone());
                self.note_history.iter_mut().for_each(remap);
                let shown = self.shown_map.as_deref() == Some(from.as_str());
                if let Some(p) = self.shown_map.as_mut() {
                    remap(p);
                }
                self.quick.remap_path(&from, &to);
                if let Ok(disk) = read_note(&folder, &to) {
                    if disk != self.note_text {
                        if self.map_data.is_some() {
                            self.map_data = extract_map_note(&disk);
                        }
                        self.note_text = disk;
                    }
                }
                remember_open_campaign(&self.data_dir, &folder, Some(&to));
                if shown {
                    if let Some(data) = self.map_data.clone() {
                        self.host.set_live_map(to.clone(), data);
                    }
                }
                self.status = match link_error {
                    Some(error) => {
                        format!("Renamed to {to}, but some links could not be updated: {error}")
                    }
                    None => format!("Saved and renamed to {to}."),
                };
            }
            Err(error) => {
                self.status = format!("Saved the note, but could not rename its file: {error}");
            }
        }
    }
}

impl DmApp {
    fn headings_available(&self, path: &str) -> bool {
        !self.editing
            && self.map_data.is_none()
            && is_note_ext(&tableside_core::files::extension(path))
    }

    pub(super) fn draw_heading_toggle(&mut self, ui: &mut egui::Ui, path: &str) {
        if !self.headings_available(path) || markdown::headings(&self.note_text).is_empty() {
            return;
        }
        let key = egui::Id::unique(("note-heading-list", path));
        let mut open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        if ui.selectable_label(open, "Links").clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(key, open));
        }
    }

    pub(super) fn draw_heading_list(&mut self, ui: &mut egui::Ui, path: &str) {
        if !self.headings_available(path) {
            return;
        }
        let key = egui::Id::unique(("note-heading-list", path));
        if !ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
            return;
        }
        let headings = markdown::headings(&self.note_text);
        egui::ScrollArea::vertical()
            .id_salt(("note-heading-scroll", path))
            .max_height(112.0)
            .show(ui, |ui| {
                for (index, heading) in headings.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space((heading.level - 1) as f32 * 10.0);
                        let button = egui::Button::new(
                            egui::RichText::new(&heading.text)
                                .small()
                                .color(theme::muted()),
                        )
                        .frame(false)
                        .truncate();
                        if ui.add(button).clicked() {
                            markdown::request_heading_jump(ui.ctx(), path, &headings, index);
                        }
                    });
                }
            });
        ui.separator();
    }
}

impl DmApp {
    pub(super) fn draw_stock_art_menu(&mut self, ui: &mut egui::Ui, path: &str) {
        let Some(group) = tableside_core::files::sheet_stock_group(path, &self.note_text) else {
            return;
        };
        let mut chosen = None;
        ui.menu_button("Stock artwork", |ui| {
            ui.label(match group {
                "shop" => "Shop type",
                "faction" => "Emblem",
                _ => "Place type",
            });
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    let items = tableside_core::files::stock_art(group);
                    for row in items.chunks(3) {
                        ui.horizontal(|ui| {
                            for item in row {
                                ui.vertical(|ui| {
                                    ui.set_width(112.0);
                                    let texture = tableside_core::files::find_resource_art(
                                        "stock-art",
                                        &item.id,
                                    )
                                    .and_then(|p| self.textures.get(ui.ctx(), &p));
                                    let clicked = if let Some(tex) = texture {
                                        let image = ui.add(
                                            egui::Image::new((tex.id(), Vec2::new(108.0, 61.0)))
                                                .sense(Sense::click()),
                                        );
                                        let label = ui.add(
                                            egui::Button::new(
                                                egui::RichText::new(&item.title).small(),
                                            )
                                            .frame(false)
                                            .truncate(),
                                        );
                                        image.clicked() || label.clicked()
                                    } else {
                                        ui.button(&item.title).clicked()
                                    };
                                    if clicked {
                                        chosen = Some(item.id.clone());
                                        ui.close();
                                    }
                                });
                            }
                        });
                    }
                });
        });
        if let Some(id) = chosen {
            self.change_stock_art(path, &id);
        }
    }

    fn change_stock_art(&mut self, path: &str, id: &str) {
        if self.open_path.as_deref() != Some(path) {
            return;
        }
        if self.detect_note_conflict() {
            return;
        }
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        let folder = campaign.folder.clone();
        let result = tableside_core::files::apply_stock_art(
            &folder,
            campaign.system,
            path,
            &self.note_text,
            id,
        );
        match result {
            Ok(next) if self.editing || self.note_dirty => {
                self.record_editor_change(&self.note_text.clone());
                self.note_text = next;
                self.note_dirty = true;
                self.reload_campaign();
            }
            Ok(next) => match write_note(&folder, path, &next) {
                Ok(()) => {
                    self.note_text = next;
                    self.record_note_disk();
                    self.reload_campaign();
                    self.status = "Changed artwork.".into();
                }
                Err(error) => self.status = format!("Could not save the note: {error}"),
            },
            Err(error) => self.status = format!("Could not change artwork: {error}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct LegacyCharacter {
    name: String,
    ac: String,
    hp: f64,
    max_hp: f64,
    passive_perception: Option<String>,
    class_level: Option<String>,
    notes: Option<String>,
}

fn legacy_character_path(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let Some((folder, _)) = path.split_once('/') else {
        return false;
    };
    path.to_lowercase().ends_with(".json")
        && matches!(
            tableside_core::layout::canonical_folder(folder).as_str(),
            "party" | "npcs"
        )
}

fn parse_legacy_character(path: &str, text: &str) -> Option<LegacyCharacter> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let scalar = |key: &str| -> Option<String> {
        match object.get(key)? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    };
    let number = |key: &str| -> Option<f64> {
        match object.get(key)? {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    };
    let hp = number("hp").or_else(|| number("maxHp")).unwrap_or(10.0);
    let max_hp = number("maxHp").or_else(|| number("hp")).unwrap_or(10.0);
    Some(LegacyCharacter {
        name: scalar("name")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| tableside_core::files::stem(path)),
        ac: number("ac").unwrap_or(10.0).to_string(),
        hp,
        max_hp,
        passive_perception: scalar("passivePerception"),
        class_level: scalar("classLevel").filter(|s| !s.is_empty()),
        notes: scalar("notes").filter(|s| !s.is_empty()),
    })
}

#[derive(Clone)]
struct LegacyCache {
    modified: Option<std::time::SystemTime>,
    text: Result<String, String>,
}

impl DmApp {
    pub(super) fn draw_legacy_character(&mut self, ui: &mut egui::Ui, path: &str) -> bool {
        if !legacy_character_path(path) {
            return false;
        }
        let Some(campaign) = &self.campaign else {
            return false;
        };
        let Some(full) = tableside_core::paths::safe_join(&campaign.folder, path) else {
            return false;
        };
        let modified = fs::metadata(&full).and_then(|m| m.modified()).ok();
        let key = egui::Id::unique(("legacy-character", &full));
        let cached = ui
            .data(|d| d.get_temp::<LegacyCache>(key))
            .filter(|c| c.modified == modified && modified.is_some());
        let cache = cached.unwrap_or_else(|| {
            let cache = LegacyCache {
                modified,
                text: fs::read_to_string(&full).map_err(|e| e.to_string()),
            };
            ui.data_mut(|d| d.insert_temp(key, cache.clone()));
            cache
        });
        egui::ScrollArea::vertical()
            .id_salt(("legacy-character-scroll", path))
            .show(ui, |ui| match &cache.text {
                Err(error) => {
                    ui.colored_label(
                        theme::blood(),
                        format!("Could not open this character: {error}"),
                    );
                }
                Ok(text) => match parse_legacy_character(path, text) {
                    Some(character) => {
                        let width = ui.available_width().min(384.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                theme::card(theme::line()).show(ui, |ui| {
                                    ui.set_width((width - 24.0).max(100.0));
                                    ui.horizontal(|ui| {
                                        theme::heading(ui, character.name.clone(), 18.0);
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "AC {}",
                                                        character.ac
                                                    ))
                                                    .color(theme::muted()),
                                                );
                                            },
                                        );
                                    });
                                    if let Some(class) = &character.class_level {
                                        ui.label(
                                            egui::RichText::new(class)
                                                .small()
                                                .color(theme::muted()),
                                        );
                                    }
                                    let ratio = if character.max_hp > 0.0 {
                                        (character.hp / character.max_hp).clamp(0.0, 1.0) as f32
                                    } else {
                                        0.0
                                    };
                                    ui.add(egui::ProgressBar::new(ratio).desired_height(6.0).fill(
                                        if ratio <= 0.3 {
                                            theme::blood()
                                        } else {
                                            theme::moss()
                                        },
                                    ));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "HP {}/{}",
                                                character.hp, character.max_hp
                                            ))
                                            .color(theme::muted()),
                                        );
                                        if let Some(pp) = &character.passive_perception {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!("PP {pp}"))
                                                            .color(theme::muted()),
                                                    );
                                                },
                                            );
                                        }
                                    });
                                });
                                if let Some(notes) = &character.notes {
                                    ui.add_space(8.0);
                                    ui.label(notes);
                                }
                            },
                        );
                    }
                    None => {
                        ui.label(egui::RichText::new(text).monospace());
                    }
                },
            });
        true
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;

    #[test]
    fn reads_legacy_character_files() {
        assert!(legacy_character_path("Party/Mara.json"));
        assert!(legacy_character_path("npcs/Pell.json"));
        assert!(!legacy_character_path("campaign.json"));
        assert!(!legacy_character_path("Maps/data.json"));
        let c = parse_legacy_character(
            "Party/Mara.json",
            r#"{"name":"Mara","ac":15,"hp":8,"maxHp":12,"passivePerception":13,"classLevel":"Ranger 2","notes":"Keeps the key."}"#,
        )
        .unwrap();
        assert_eq!(c.name, "Mara");
        assert_eq!((c.hp, c.max_hp), (8.0, 12.0));
        assert_eq!(c.passive_perception.as_deref(), Some("13"));
        assert_eq!(c.notes.as_deref(), Some("Keeps the key."));
        assert!(parse_legacy_character("Party/Bad.json", "{").is_none());
    }
}
