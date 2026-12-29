//! Save pending edits and keep the console in sync with the campaign folder.

use std::collections::BTreeSet;
use std::time::Duration;

use tableside_core::watch::Watcher;

use super::*;

#[derive(Default)]
pub(super) struct FileSync {
    watcher: Option<Watcher>,
    baseline: Option<Baseline>,
    pub(super) conflict: bool,
    pub(super) close_failed: bool,
    pub(super) allow_close: bool,
    pending: BTreeSet<String>,
}

struct Baseline {
    folder: PathBuf,
    path: String,
    disk: Option<String>,
}

fn is_note(path: &str) -> bool {
    Path::new(path)
        .extension()
        .map(|e| is_note_ext(&format!(".{}", e.to_string_lossy())))
        .unwrap_or(false)
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
        .unwrap_or_default()
}

impl DmApp {
    pub(in crate::app) fn record_note_disk(&mut self) {
        self.file_sync.conflict = false;
        if self.status
            == "This note changed on disk. Choose which version to keep before saving."
        {
            self.status.clear();
        }
        self.file_sync.baseline = match (&self.campaign, &self.open_path) {
            (Some(campaign), Some(path)) if is_note(path) => Some(Baseline {
                folder: campaign.folder.clone(),
                path: path.clone(),
                disk: read_note(&campaign.folder, path).ok(),
            }),
            _ => None,
        };
    }

    /// True when saving the open note would overwrite a change made on disk.
    pub(in crate::app) fn detect_note_conflict(&mut self) -> bool {
        let (Some(campaign), Some(path), Some(base)) =
            (&self.campaign, &self.open_path, &self.file_sync.baseline)
        else {
            return false;
        };
        if &base.folder != &campaign.folder || &base.path != path {
            return false;
        }
        let conflict = match read_note(&campaign.folder, path) {
            Ok(disk) => {
                base.disk.as_deref() != Some(disk.as_str())
                    && !(self.map_data.is_none() && disk == self.note_text)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => base.disk.is_some(),
            Err(_) => false,
        };
        self.file_sync.conflict = conflict;
        if conflict {
            self.status =
                "This note changed on disk. Choose which version to keep before saving.".into();
        }
        conflict
    }

    pub(super) fn save_before_leaving(&mut self) -> bool {
        self.save_map_changes();
        if self.map_editor.dirty {
            return false;
        }
        self.preserve_unsaved()
    }

    pub(super) fn discard_and_reopen(&mut self, path: &str) {
        self.note_dirty = false;
        self.map_editor.dirty = false;
        self.file_sync.conflict = false;
        self.editor = note_editor::EditorState::default();
        let history = self.navigating_history;
        self.navigating_history = true;
        self.open_file(path);
        self.navigating_history = history;
    }

    pub(super) fn handle_close_request(&mut self, ctx: &egui::Context) {
        let root_close = ctx.viewport_id() == egui::ViewportId::ROOT
            && ctx.input(|i| i.viewport().close_requested());
        if !root_close || self.file_sync.allow_close {
            return;
        }
        if !self.save_before_leaving() {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
            self.file_sync.close_failed = true;
        }
    }

    pub(super) fn draw_close_failure(&mut self, ctx: &egui::Context) {
        if !self.file_sync.close_failed {
            return;
        }
        egui::Modal::new(egui::Id::unique("close-save-failed")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Could not save the open note");
            ui.label(&self.status);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Try saving again").clicked() {
                    if self.save_before_leaving() {
                        self.file_sync.close_failed = false;
                        self.file_sync.allow_close = true;
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Close,
                        );
                    }
                }
                if ui.button("Keep editing").clicked() {
                    self.file_sync.close_failed = false;
                }
                if ui.button("Discard edits and close").clicked() {
                    self.note_dirty = false;
                    self.map_editor.dirty = false;
                    self.file_sync.close_failed = false;
                    self.file_sync.allow_close = true;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            });
        });
    }

    pub(super) fn draw_note_conflict(&mut self, ui: &mut egui::Ui) {
        if !self.file_sync.conflict {
            return;
        }
        let Some(path) = self.open_path.clone() else {
            return;
        };
        let exists = self
            .campaign
            .as_ref()
            .is_some_and(|c| c.folder.join(&path).is_file());
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.colored_label(
                theme::gold(),
                if exists {
                    "This note was changed outside Tableside while you had unsaved edits."
                } else {
                    "This note was deleted or moved outside Tableside while you had unsaved edits."
                },
            );
            ui.horizontal_wrapped(|ui| {
                if exists {
                    if ui.button("Load disk version").clicked() {
                        self.discard_and_reopen(&path);
                    }
                } else if ui.button("Close note").clicked() {
                    self.clear_open_file();
                    self.record_note_disk();
                }
                let keep = if exists {
                    "Overwrite with my edits"
                } else {
                    "Restore with my edits"
                };
                if ui.button(keep).clicked() {
                    self.record_note_disk();
                    if self.map_editor.dirty && !self.editing {
                        self.save_map_changes();
                    } else {
                        self.note_dirty = true;
                        self.save_note();
                    }
                }
            });
        });
    }

    pub(super) fn tick_file_sync(&mut self, ctx: &egui::Context) {
        let folder = self.campaign.as_ref().map(|c| c.folder.clone());
        if self.file_sync.watcher.as_ref().map(|w| &w.folder) != folder.as_ref() {
            self.file_sync.pending.clear();
            self.file_sync.watcher = folder.clone().map(|folder| {
                let ctx = ctx.clone();
                Watcher::start(folder, Duration::from_millis(400), move || {
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                })
            });
        }
        if let Some(watcher) = &self.file_sync.watcher {
            let changes = watcher.take_changes();
            self.file_sync.pending.extend(changes);
        }
        if self.file_sync.pending.is_empty() {
            return;
        }
        // Don't interrupt a map gesture.
        if (self.map_editor.dirty || self.map_data.is_some())
            && ctx.input(|i| i.pointer.any_down())
        {
            return;
        }
        let Some(folder) = folder else {
            return;
        };
        let changes = std::mem::take(&mut self.file_sync.pending);

        let mut changes = changes;
        for name in ["campaign.json", "combat.json", "audio.json"] {
            if changes.contains(name) {
                if let Ok(raw) = fs::read_to_string(folder.join(name)) {
                    if serde_json::from_str::<serde_json::Value>(&raw).is_err() {
                        // Keep the last valid settings if an external edit left invalid JSON.
                        changes.remove(name);
                        self.status = format!("Could not read {name}: the file is not valid JSON.");
                    }
                }
            }
        }
        self.apply_disk_changes(&changes);
    }

    fn apply_disk_changes(&mut self, changes: &BTreeSet<String>) {
        let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        let Ok(mut campaign) = load_campaign(&folder) else {
            return;
        };
        let previous_system = self.campaign.as_ref().map(|c| c.system);
        if !changes.contains("campaign.json") {
            if let Some(previous) = &self.campaign {
                campaign.name = previous.name.clone();
                campaign.system = previous.system;
                campaign.theme = previous.theme.clone();
                campaign.sample_revision = previous.sample_revision;
            }
        }
        if !changes.contains("combat.json") {
            if let Some(previous) = &self.campaign {
                campaign.combat = previous.combat.clone();
            }
        }
        let system = campaign.system;
        self.console.search_cache = None;
        self.audio_lib = scan_audio(&folder);
        self.host.set_campaign(Some(folder.clone()));
        self.campaign = Some(campaign);

        for changed in changes {
            let full = folder.join(changed);
            self.textures.inner.remove(&full);
            self.tv_textures.inner.remove(&full);
            self.console.art_textures.remove(&full);
        }
        if changes.iter().any(|p| is_image_ext(&extension(p))) {
            self.map_editor.clear_portraits();
        }

        if changes.contains("campaign.json") {
            self.console.campaign_prefs = tableside_core::settings::campaign_settings(&folder);
            self.console.currencies = tableside_core::settings::campaign_currencies(&folder);
            if let Some(campaign) = &self.campaign {
                self.console.campaign_name = campaign.name.clone();
                let mut player = self.player.lock();
                player.campaign_title = campaign.name.clone();
                self.host.set_player_state(player.clone());
            }
        }
        if previous_system != Some(system) {
            self.load_lookup(system);
        }
        if changes.contains("combat.json") {
            if let Some(campaign) = &self.campaign {
                let mut player = self.player.lock();
                player.apply_combat(&campaign.combat, campaign.system);
                self.host.set_player_state(player.clone());
            }
        }
        if changes.contains("audio.json") {
            self.load_audio_prefs(&folder);
        }
        if changes
            .iter()
            .any(|p| p == "audio.json" || tableside_core::layout::is_audio_ext(&extension(p)))
        {
            self.publish_mixer();
        }

        // Prune navigation history for files that no longer exist.
        let current_history = self.note_history.get(self.history_index).cloned();
        let before = self
            .note_history
            .iter()
            .take(self.history_index)
            .filter(|p| folder.join(p).exists())
            .count();
        self.note_history.retain(|p| {
            folder.join(p).exists()
                || (self.open_path.as_ref() == Some(p)
                    && (self.note_dirty || self.map_editor.dirty))
        });
        self.history_index = current_history
            .and_then(|p| {
                self.note_history
                    .iter()
                    .enumerate()
                    .skip(before)
                    .find(|(_, item)| **item == p)
                    .map(|(i, _)| i)
            })
            .unwrap_or_else(|| before.min(self.note_history.len().saturating_sub(1)));

        if let Some(path) = self.open_path.clone() {
            if changes.contains(&path) {
                self.sync_open_file(&folder, &path);
            }
        }

        self.sync_changed_token_sizes(&folder, changes);

        if let Some(shown) = self.shown_map.clone() {
            let image_changed = changes.iter().any(|p| is_image_ext(&extension(p)));
            if changes.contains(&shown) || image_changed {
                self.publish_changed_map(&folder, &shown);
            }
        }
    }

    pub(super) fn refresh_open_file(&mut self, folder: &Path, path: &str) {
        self.sync_open_file(folder, path);
    }

    fn sync_open_file(&mut self, folder: &Path, path: &str) {
        let full = folder.join(path);
        let dirty = self.note_dirty || self.map_editor.dirty;
        if !full.exists() {
            if dirty {
                self.file_sync.conflict = true;
            } else {
                self.clear_open_file();
                self.map_editor.reset();
                self.editor = note_editor::EditorState::default();
                self.record_note_disk();
                self.status = format!(
                    "{} was removed from the campaign folder.",
                    display_file_name(path)
                );
            }
            return;
        }
        if !is_note(path) {
            return;
        }
        let Ok(disk) = read_note(folder, path) else {
            return;
        };
        if dirty {
            if self.map_data.is_none() && disk == self.note_text {
                self.record_note_disk();
                self.note_dirty = false;
                return;
            }
            let unchanged = self.file_sync.baseline.as_ref().is_some_and(|base| {
                base.folder == folder
                    && base.path == path
                    && base.disk.as_deref() == Some(disk.as_str())
            });
            self.file_sync.conflict = !unchanged;
            return;
        }
        if disk == self.note_text {
            self.record_note_disk();
            return;
        }
        self.reload_open_note(disk);
    }

    fn reload_open_note(&mut self, disk: String) {
        let map = extract_map_note(&disk);
        self.fog_cells = map
            .as_ref()
            .map(|m| decode_fog(&m.fog, m.fog_size))
            .unwrap_or_default();
        if self.map_data.is_some() != map.is_some()
            || self.map_data.as_ref().map(|m| &m.image) != map.as_ref().map(|m| &m.image)
        {
            self.map_editor.reset();
        } else {
            self.map_editor.clear_history();
        }
        self.map_data = map;
        self.note_text = disk;
        self.note_dirty = false;
        self.editor = note_editor::EditorState::default();
        self.record_note_disk();
    }

    pub(super) fn publish_changed_map(&mut self, folder: &Path, shown: &str) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        let data = if self.open_path.as_deref() == Some(shown) && self.map_data.is_some() {
            self.live_map()
        } else {
            read_note(folder, shown)
                .ok()
                .and_then(|text| extract_map_note(&text))
        };
        let Some(data) = data else {
            return;
        };
        let camera = {
            let player = self.player.lock();
            let Some(view) = player.map_view.as_ref() else {
                return;
            };
            (view.zoom, view.center_x, view.center_y)
        };
        let Some(state) = show_map_data(campaign, shown, &data, camera) else {
            return;
        };
        {
            let mut player = self.player.lock();
            player.image_src = state.image_src;
            player.image_title = state.image_title;
            player.map_view = state.map_view;
        }
        self.host.set_live_map(shown.to_string(), data);
        self.host.set_player_state(self.player.lock().clone());
    }
}
