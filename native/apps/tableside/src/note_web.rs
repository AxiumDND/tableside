//! Add, update, and open the web sheet saved in a character or monster note.

use super::*;
use tableside_core::beyond::BEYOND_HOME;
use tableside_core::web_sheet::{
    apply_web_sheet_url, can_link_web_sheet, is_party_note, parse_web_sheet_url,
    web_sheet_url_from_markdown,
};

impl DmApp {
    fn current_web_note(&self) -> Option<(PathBuf, String)> {
        let campaign = self.campaign.as_ref()?;
        let path = self.open_path.as_ref()?;
        let ext = Path::new(path).extension()?.to_string_lossy();
        if !is_note_ext(&format!(".{ext}")) || self.map_data.is_some() {
            return None;
        }
        Some((campaign.folder.clone(), path.clone()))
    }

    pub(super) fn sync_note_web(&mut self) {
        let note = self.current_web_note();
        let saved = note
            .as_ref()
            .and_then(|_| web_sheet_url_from_markdown(&self.note_text));
        let state = &mut self.web.note;
        if state.initialized && state.note == note && state.saved == saved {
            return;
        }
        let note_changed = state.note != note;
        let was_initialized = state.initialized;
        state.initialized = true;
        state.note = note;
        state.saved = saved.clone();
        state.draft = saved.clone().unwrap_or_default();
        state.error = None;

        self.web.go(saved.as_deref().unwrap_or(BEYOND_HOME));
        if was_initialized && note_changed && self.show_web && saved.is_none() {
            self.show_web = false;
        }
    }

    fn save_web_sheet_link(&mut self, path: &str) -> Result<(), String> {
        let draft = self.web.note.draft.clone();
        let url = parse_web_sheet_url(&draft).ok_or_else(|| {
            if is_party_note(path) {
                "Paste a character sheet link (…/characters/…)."
            } else {
                "Paste a monster page link (…/monsters/…)."
            }
            .to_string()
        })?;
        if self.editing || self.note_dirty || self.open_path.as_deref() != Some(path) {
            return Err(
                "Save or cancel your note edits before changing the web sheet link.".into(),
            );
        }
        let campaign = self
            .campaign
            .as_ref()
            .ok_or_else(|| "No campaign is open.".to_string())?;
        let disk = read_note(&campaign.folder, path)
            .map_err(|error| format!("Could not save the note: {error}"))?;
        if disk != self.note_text {
            return Err(
                "Could not save the web sheet link: the note changed on disk. Reopen the note and try again."
                    .into(),
            );
        }
        let patched = apply_web_sheet_url(&self.note_text, &url)
            .ok_or_else(|| "Paste a character or monster page link.".to_string())?;
        write_note(&campaign.folder, path, &patched)
            .map_err(|error| format!("Could not save the note: {error}"))?;
        self.note_text = patched;
        self.record_note_disk();
        self.console.search_cache = None;
        self.status = "Saved.".into();
        self.sync_note_web();
        self.open_note_web_sheet();
        Ok(())
    }

    pub(super) fn open_note_web_sheet(&mut self) {
        self.sync_note_web();
        let url = self
            .web
            .note
            .saved
            .clone()
            .unwrap_or_else(|| BEYOND_HOME.to_string());
        // Reopening returns to the page saved in the note.
        self.web.go(&url);
        self.show_web = true;
    }

    pub(super) fn draw_note_web_controls(&mut self, ui: &mut egui::Ui, path: &str) {
        if self.editing || self.current_web_note().is_none() {
            return;
        }
        let saved = self.web.note.saved.clone();
        let can_link = can_link_web_sheet(path);
        if !can_link && saved.is_none() {
            return;
        }
        let mut submit = false;
        ui.horizontal_wrapped(|ui| {
            if can_link {
                let label = ui.label(if saved.is_some() {
                    "Web sheet link"
                } else {
                    "Add web sheet"
                });
                let hint = if is_party_note(path) {
                    "https://www.dndbeyond.com/characters/…"
                } else {
                    "https://www.dndbeyond.com/monsters/…"
                };
                let input = ui
                    .add(
                        egui::TextEdit::singleline(&mut self.web.note.draft)
                            .id_salt(("web-sheet-link", path))
                            .desired_width(320.0)
                            .hint_text(hint),
                    )
                    .labelled_by(label.id);
                if input.changed() {
                    self.web.note.error = None;
                }
                let draft = self.web.note.draft.trim();
                let unchanged = saved.is_some() && parse_web_sheet_url(draft) == saved;
                let enabled = !draft.is_empty() && !unchanged;
                let clicked = ui
                    .add_enabled(
                        enabled,
                        egui::Button::new(if saved.is_some() {
                            "Update link"
                        } else {
                            "Add link"
                        }),
                    )
                    .clicked();
                let entered = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                submit = clicked || (entered && enabled);
            }
            if saved.is_some() && ui.button("Show web sheet").clicked() {
                self.open_note_web_sheet();
            }
        });
        if submit {
            self.web.note.error = self.save_web_sheet_link(path).err();
        }
        if let Some(error) = &self.web.note.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        ui.separator();
    }
}
