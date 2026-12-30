//! Link, open, and unlink the web sheet belonging to the open character.

use tableside_core::web_sheet;

use super::*;

#[derive(Clone, Default)]
struct Draft {
    url: String,
    error: String,
}

fn web_icon_button(ui: &mut egui::Ui, linked: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    let color = if linked {
        theme::gold()
    } else {
        theme::muted()
    };
    let stroke = egui::Stroke::new(1.3, color);
    let center = rect.center();
    ui.painter().circle_stroke(center, 7.0, stroke);
    ui.painter()
        .hline((center.x - 7.0)..=(center.x + 7.0), center.y, stroke);
    ui.painter()
        .vline(center.x, (center.y - 7.0)..=(center.y + 7.0), stroke);
    ui.painter().circle_stroke(center, 3.4, stroke);
    if response.hovered() {
        ui.painter().rect_stroke(
            rect,
            3.0,
            egui::Stroke::new(1.0, theme::line()),
            egui::StrokeKind::Inside,
        );
    }
    response
}

impl DmApp {
    pub(super) fn current_web_sheet(&self) -> Option<String> {
        let path = self.open_path.as_deref()?;
        if !is_note_ext(&tableside_core::files::extension(path)) {
            return None;
        }
        web_sheet::from_markdown(&self.note_text)
    }

    fn open_character_web_sheet(&mut self, url: &str) {
        self.web.go(url);
        self.show_web = true;
    }

    pub(in crate::app) fn toggle_web_sheet(&mut self) {
        self.show_web = !self.show_web;
        if self.show_web {
            if let Some(url) = self.current_web_sheet() {
                self.web.go(&url);
            }
        }
    }

    pub(super) fn draw_web_sheet_controls(&mut self, ui: &mut egui::Ui, path: &str) {
        if self.editing || self.map_data.is_some() {
            return;
        }
        let url = self.current_web_sheet();
        let can_link = web_sheet::can_link(path, &self.note_text);
        if url.is_none() && !can_link {
            return;
        }
        let key = egui::Id::unique(("web-sheet-draft", path));
        let open_key = egui::Id::unique(("web-sheet-box", path));
        let mut box_open = ui.data(|d| d.get_temp::<bool>(open_key)).unwrap_or(false);
        let hint = match &url {
            Some(url) => format!("Load web sheet\n{url}\nRight-click to edit the link"),
            None => "Add a web sheet link".into(),
        };
        let response = web_icon_button(ui, url.is_some()).on_hover_text(hint);
        if response.clicked() {
            if let Some(url) = &url {
                self.open_character_web_sheet(url);
            } else {
                box_open = true;
            }
        }
        if response.secondary_clicked() {
            box_open = true;
        }
        let mut action: Option<Option<String>> = None;
        ui.data_mut(|d| d.insert_temp(open_key, box_open));
        if box_open {
            let mut draft = ui
                .data(|d| d.get_temp::<Draft>(key))
                .unwrap_or_else(|| Draft {
                    url: url.clone().unwrap_or_default(),
                    error: String::new(),
                });
            let party = tableside_core::wiki::path_has_folder(path, "party");
            ui.separator();
            ui.label(if url.is_some() {
                "Web sheet link"
            } else {
                "Add web sheet"
            });
            let response = ui.add(
                egui::TextEdit::singleline(&mut draft.url)
                    .desired_width(280.0)
                    .hint_text(if party {
                        "https://www.dndbeyond.com/characters/…"
                    } else {
                        "https://www.dndbeyond.com/monsters/…"
                    }),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let parsed = web_sheet::parse(&draft.url);
            let unchanged = url.is_some() && parsed == url;
            let submit = ui
                .add_enabled(
                    !draft.url.trim().is_empty() && !unchanged,
                    egui::Button::new(if url.is_some() {
                        "Update link"
                    } else {
                        "Add link"
                    }),
                )
                .clicked();
            if submit || (enter && !unchanged) {
                if parsed.is_some() {
                    action = Some(Some(draft.url.clone()));
                    draft.error.clear();
                    box_open = false;
                } else {
                    draft.error = if party {
                        "Paste a character sheet link (…/characters/…)."
                    } else {
                        "Paste a monster page link (…/monsters/…)."
                    }
                    .into();
                }
            }
            if url.is_some() && ui.button("Unlink").clicked() {
                action = Some(None);
                box_open = false;
            }
            if ui.small_button("Close").clicked() {
                box_open = false;
            }
            if !draft.error.is_empty() {
                ui.colored_label(theme::blood(), &draft.error);
            }
            ui.data_mut(|d| d.insert_temp(key, draft));
            ui.data_mut(|d| d.insert_temp(open_key, box_open));
        }
        if let Some(action) = action {
            self.change_web_sheet(path, action.as_deref());
            ui.data_mut(|d| d.remove::<Draft>(key));
            ui.data_mut(|d| d.insert_temp(open_key, false));
        }
    }

    fn change_web_sheet(&mut self, path: &str, url: Option<&str>) {
        if self.editing || self.note_dirty || self.open_path.as_deref() != Some(path) {
            self.status =
                "Save or cancel your note edits before changing the web sheet link.".into();
            return;
        }
        if self.detect_note_conflict() {
            return;
        }
        let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        match read_note(&folder, path) {
            Ok(disk) if disk == self.note_text => {}
            Ok(_) => {
                self.status = "Could not save the web sheet link: the note changed on disk. Reopen the note and try again.".into();
                return;
            }
            Err(error) => {
                self.status = format!("Could not save the note: {error}");
                return;
            }
        }
        let next = match url {
            Some(url) => match web_sheet::apply(&self.note_text, url) {
                Some(next) => next,
                None => {
                    self.status = "Paste a character or monster page link.".into();
                    return;
                }
            },
            None => web_sheet::unlink(&self.note_text),
        };
        match write_note(&folder, path, &next) {
            Ok(()) => {
                self.note_text = next;
                self.record_note_disk();
                if let Some(url) = url.and_then(web_sheet::parse) {
                    self.open_character_web_sheet(&url);
                    self.status = "Linked web sheet.".into();
                } else {
                    self.show_web = false;
                    self.web.go(tableside_core::beyond::BEYOND_HOME);
                    self.status = "Unlinked web sheet.".into();
                }
            }
            Err(error) => self.status = format!("Could not save the note: {error}"),
        }
    }

    pub(super) fn draw_web_sheet_toolbar(&mut self, ui: &mut egui::Ui) {
        let Some(path) = self.open_path.clone() else {
            return;
        };
        let Some(url) = self.current_web_sheet() else {
            return;
        };
        ui.label(tableside_core::files::display_title(
            &tableside_core::files::stem(&path),
        ));
        if ui.button("Show note").clicked() {
            self.show_web = false;
        }
        if self.web.url != url && ui.button("Open saved link").on_hover_text(&url).clicked() {
            self.web.go(&url);
        }
        if ui.button("Unlink").clicked() {
            self.change_web_sheet(&path, None);
        }
    }
}
