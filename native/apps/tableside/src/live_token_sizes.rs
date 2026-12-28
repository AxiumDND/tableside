//! Update open and displayed maps when a creature sheet changes.

use std::collections::BTreeSet;

use tableside_core::map::{creature_space_from_markdown, CreatureSpace};

use super::*;

impl DmApp {
    pub(super) fn sync_changed_token_sizes(&mut self, folder: &Path, changes: &BTreeSet<String>) {
        let mut paths: Vec<String> = Vec::new();
        for path in [self.open_path.as_ref(), self.shown_map.as_ref()]
            .into_iter()
            .flatten()
        {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        for path in paths {
            let open = self.open_path.as_deref() == Some(path.as_str()) && self.map_data.is_some();
            let unsaved = open
                && (self.editing
                    || self.note_dirty
                    || self.map_editor.dirty
                    || self.file_sync.conflict);
            let disk = match read_note(folder, &path) {
                Ok(text) => text,
                Err(_) => continue,
            };
            let mut data = match if open {
                self.map_data.clone()
            } else {
                extract_map_note(&disk)
            } {
                Some(data) => data,
                None => continue,
            };
            let mut sizes: HashMap<String, Option<CreatureSpace>> = HashMap::new();
            let mut changed = false;
            for token in &mut data.tokens {
                if token.source.is_empty() || !changes.contains(&token.source) {
                    continue;
                }
                let space = *sizes.entry(token.source.clone()).or_insert_with(|| {
                    read_note(folder, &token.source)
                        .ok()
                        .map(|text| creature_space_from_markdown(&text))
                });
                if let Some(space) = space {
                    if token.space != space {
                        token.space = space;
                        changed = true;
                    }
                }
            }
            if !changed {
                continue;
            }
            if open {
                if unsaved {
                    self.map_data = Some(data);
                    self.map_editor.dirty = true;
                } else {
                    if self.detect_note_conflict() {
                        continue;
                    }
                    self.map_data = Some(data);
                    self.map_editor.dirty = true;
                    self.save_map_changes();
                }
            } else {
                let text = replace_map_fence(&disk, &data);
                if let Err(error) = write_note(folder, &path, &text) {
                    self.status = format!("Could not save the map: {error}");
                    continue;
                }
            }
            if self.shown_map.as_deref() == Some(path.as_str()) {
                self.publish_changed_map(folder, &path);
            }
        }
    }
}
