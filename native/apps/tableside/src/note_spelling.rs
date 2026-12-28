//! Spell checking and editing context menus for note text.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
};

use super::*;

#[derive(Clone)]
struct CustomWords {
    file: PathBuf,
    words: Arc<HashSet<String>>,
}

#[derive(Clone)]
struct Checked {
    text: Arc<String>,
    custom: Arc<HashSet<String>>,
    /// Character ranges.
    errors: Arc<Vec<Range<usize>>>,
}

#[derive(Clone, Default)]
struct MenuState {
    selection: (usize, usize),
    misspelled: Option<(Range<usize>, String)>,
    suggestions: Vec<String>,
}

pub(super) struct EditOutput {
    pub response: egui::Response,
    /// Some(false) requests undo; Some(true) requests redo.
    pub history: Option<bool>,
}

fn custom_key() -> egui::Id {
    egui::Id::unique("note-custom-dictionary")
}

pub(super) fn configure(ctx: &egui::Context, data_dir: &Path) {
    let file = data_dir.join("spelling-dictionary.json");
    let current = ctx.data(|d| d.get_temp::<CustomWords>(custom_key()));
    if current.as_ref().is_some_and(|c| c.file == file) {
        return;
    }
    let words: HashSet<String> = fs::read_to_string(&file)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|w| w.replace('’', "'").to_lowercase())
        .collect();
    ctx.data_mut(|d| {
        d.insert_temp(
            custom_key(),
            CustomWords {
                file,
                words: Arc::new(words),
            },
        )
    });
}

fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(i, _)| i)
        .unwrap_or(text.len())
}

fn slice(text: &str, range: (usize, usize)) -> String {
    let start = byte_at(text, range.0);
    let end = byte_at(text, range.1).max(start);
    text[start..end].to_string()
}

fn replace(text: &mut String, range: (usize, usize), value: &str) -> usize {
    let start = byte_at(text, range.0);
    let end = byte_at(text, range.1).max(start);
    text.replace_range(start..end, value);
    range.0.min(text.chars().count()) + value.chars().count()
}

fn cursor_range(a: usize, b: usize) -> CCursorRange {
    CCursorRange::two(CCursor::new(a), CCursor::new(b))
}

fn checked(
    ctx: &egui::Context,
    id: egui::Id,
    text: &str,
    custom: &Arc<HashSet<String>>,
) -> Arc<Vec<Range<usize>>> {
    let key = id.with("spelling-cache");
    if let Some(cache) = ctx.data(|d| d.get_temp::<Checked>(key)) {
        if cache.text.as_str() == text && Arc::ptr_eq(&cache.custom, custom) {
            return cache.errors;
        }
    }
    let bytes = tableside_core::spelling::misspellings(text, custom);
    let mut errors = Vec::new();
    let mut char_index = 0;
    let mut byte_index = 0;
    for range in bytes {
        char_index += text[byte_index..range.start].chars().count();
        let start = char_index;
        char_index += text[range.clone()].chars().count();
        byte_index = range.end;
        errors.push(start..char_index);
    }
    let errors = Arc::new(errors);
    ctx.data_mut(|d| {
        d.insert_temp(
            key,
            Checked {
                text: Arc::new(text.to_string()),
                custom: custom.clone(),
                errors: errors.clone(),
            },
        )
    });
    errors
}

enum Command {
    Replace(Range<usize>, String),
    Learn(String),
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

pub(super) fn show(
    ui: &mut egui::Ui,
    text: &mut String,
    salt: &str,
    rows: usize,
    history: Option<(bool, bool)>,
) -> EditOutput {
    let id = ui.make_persistent_id(egui::Id::unique(("note-spelling-editor", salt)));
    let custom = ui
        .data(|d| d.get_temp::<CustomWords>(custom_key()))
        .unwrap_or_else(|| CustomWords {
            file: PathBuf::new(),
            words: Arc::new(HashSet::new()),
        });
    let previous = egui::text_edit::TextEditState::load(ui.ctx(), id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| {
            let r = r.as_sorted_char_range();
            (r.start.0, r.end.0)
        })
        .unwrap_or((0, 0));

    let insert_tab = ui.memory(|m| m.has_focus(id))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));

    let mut output = egui::TextEdit::multiline(text)
        .id(id)
        .desired_width(f32::INFINITY)
        .desired_rows(rows)
        .font(egui::TextStyle::Monospace)
        .lock_focus(true)
        .show(ui);
    if insert_tab {
        let next = replace(text, previous, "  ");
        output
            .state
            .cursor
            .set_char_range(Some(cursor_range(next, next)));
        output.state.clone().store(ui.ctx(), id);
        output.response.mark_changed();
        output.response.request_focus();
    }

    let errors = checked(ui.ctx(), id, text, &custom.words);
    let painter = ui
        .painter()
        .with_clip_rect(output.text_clip_rect.intersect(ui.clip_rect()));
    let color = theme::blood();
    let mut row_start = 0;
    for row in &output.galley.rows {
        let row_end = row_start + row.glyphs.len();
        let rect = row.rect().translate(output.galley_pos.to_vec2());
        if rect.intersects(painter.clip_rect()) {
            for error in errors
                .iter()
                .filter(|e| e.start < row_end && e.end > row_start)
            {
                let start = error.start.max(row_start) - row_start;
                let end = error.end.min(row_end) - row_start;
                if start >= end {
                    continue;
                }
                let first = &row.glyphs[start];
                let last = &row.glyphs[end - 1];
                let x0 = rect.left() + first.pos.x;
                let x1 = rect.left() + last.pos.x + last.advance_width;
                let y = (rect.top() + first.pos.y + 2.0).min(rect.bottom() - 1.0);
                let mut points = Vec::new();
                let mut x = x0;
                let mut up = false;
                while x < x1 {
                    points.push(Pos2::new(x, if up { y - 1.0 } else { y + 0.5 }));
                    x += 2.0;
                    up = !up;
                }
                points.push(Pos2::new(x1, y));
                painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
            }
        }
        row_start = row_end + usize::from(row.ends_with_newline);
    }

    let menu_key = id.with("editing-menu");
    if output.response.secondary_clicked() {
        let len = text.chars().count();
        let clicked = ui
            .input(|i| i.pointer.interact_pos())
            .map(|p| output.galley.cursor_from_pos(p - output.galley_pos).index.0)
            .unwrap_or(previous.0)
            .min(len);
        let selection =
            if previous.0 != previous.1 && previous.0 <= clicked && clicked <= previous.1 {
                (previous.0.min(len), previous.1.min(len))
            } else {
                (clicked, clicked)
            };
        output
            .state
            .cursor
            .set_char_range(Some(cursor_range(selection.0, selection.1)));
        output.state.clone().store(ui.ctx(), id);

        let misspelled = errors
            .iter()
            .find(|e| e.start <= clicked && clicked < e.end)
            .or_else(|| errors.iter().find(|e| e.end == clicked))
            .map(|e| (e.clone(), slice(text, (e.start, e.end))));
        let suggestions = misspelled
            .as_ref()
            .map(|(_, word)| tableside_core::spelling::suggestions(word, &custom.words))
            .unwrap_or_default();
        ui.data_mut(|d| {
            d.insert_temp(
                menu_key,
                MenuState {
                    selection,
                    misspelled,
                    suggestions,
                },
            )
        });
    }

    let local_history = history.is_none();
    let history = history.unwrap_or_else(|| {
        let current = (
            output
                .state
                .cursor
                .char_range()
                .unwrap_or_else(|| cursor_range(0, 0)),
            text.clone(),
        );
        let undoer = output.state.undoer();
        (undoer.has_undo(&current), undoer.has_redo(&current))
    });
    let mut command = None;
    output.response.context_menu(|ui| {
        let menu = ui
            .data(|d| d.get_temp::<MenuState>(menu_key))
            .unwrap_or_default();
        ui.set_min_width(160.0);
        for suggestion in &menu.suggestions {
            if ui.button(suggestion).clicked() {
                if let Some((range, word)) = &menu.misspelled {
                    if slice(text, (range.start, range.end)) == *word {
                        command = Some(Command::Replace(range.clone(), suggestion.clone()));
                    }
                }
                ui.close();
            }
        }
        if let Some((_, word)) = &menu.misspelled {
            if ui.button("Add to dictionary").clicked() {
                command = Some(Command::Learn(word.clone()));
                ui.close();
            }
            ui.separator();
        }
        let selected = menu.selection.0 != menu.selection.1;
        let items = [
            ("Undo", history.0),
            ("Redo", history.1),
            ("Cut", selected),
            ("Copy", selected),
            ("Paste", true),
            ("Select all", !text.is_empty()),
        ];
        for (index, (label, enabled)) in items.into_iter().enumerate() {
            if index == 2 {
                ui.separator();
            }
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                command = Some(match index {
                    0 => Command::Undo,
                    1 => Command::Redo,
                    2 => Command::Cut,
                    3 => Command::Copy,
                    4 => Command::Paste,
                    _ => Command::SelectAll,
                });
                ui.close();
            }
        }
    });

    let mut requested_history = None;
    if let Some(command) = command {
        let menu = ui
            .data(|d| d.get_temp::<MenuState>(menu_key))
            .unwrap_or_default();
        let len = text.chars().count();
        let selection = (menu.selection.0.min(len), menu.selection.1.min(len));
        let mut next_cursor = Some(selection);
        let mut changed = false;
        let before = (cursor_range(selection.0, selection.1), text.clone());
        match command {
            Command::Replace(range, value) => {
                let at = replace(text, (range.start, range.end), &value);
                next_cursor = Some((at, at));
                changed = true;
            }
            Command::Learn(word) => {
                let mut next = custom.clone();
                let mut words = (*next.words).clone();
                words.insert(word.replace('’', "'").to_lowercase());
                if !next.file.as_os_str().is_empty() {
                    let mut sorted: Vec<_> = words.iter().cloned().collect();
                    sorted.sort();
                    if let Ok(bytes) = serde_json::to_vec_pretty(&sorted) {
                        let _ = fs::create_dir_all(next.file.parent().unwrap_or(Path::new(".")));
                        if let Err(error) = fs::write(&next.file, bytes) {
                            tracing::warn!("Could not save spelling dictionary: {error}");
                        }
                    }
                }
                next.words = Arc::new(words);
                ui.data_mut(|d| d.insert_temp(custom_key(), next));
            }
            Command::Undo | Command::Redo if local_history => {
                let mut undoer = output.state.undoer();
                let next = if matches!(command, Command::Redo) {
                    undoer.redo(&before).cloned()
                } else {
                    undoer.undo(&before).cloned()
                };
                output.state.set_undoer(undoer);
                next_cursor = None;
                if let Some((cursor, value)) = next {
                    *text = value;
                    output.state.cursor.set_char_range(Some(cursor));
                    output.state.clone().store(ui.ctx(), id);
                    changed = true;
                }
            }
            Command::Undo => {
                requested_history = Some(false);
                next_cursor = None;
            }
            Command::Redo => {
                requested_history = Some(true);
                next_cursor = None;
            }
            Command::Cut => {
                ui.ctx().copy_text(slice(text, selection));
                let at = replace(text, selection, "");
                next_cursor = Some((at, at));
                changed = true;
            }
            Command::Copy => ui.ctx().copy_text(slice(text, selection)),
            Command::Paste => {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            Command::SelectAll => next_cursor = Some((0, len)),
        }
        if let Some((a, b)) = next_cursor {
            output.state.cursor.set_char_range(Some(cursor_range(a, b)));
            output.state.clone().store(ui.ctx(), id);
        }
        output.response.request_focus();
        if changed {
            output.response.mark_changed();
        }
        ui.ctx().request_repaint();
    }
    EditOutput {
        response: output.response.response,
        history: requested_history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &egui::Context,
        text: &mut String,
        events: Vec<egui::Event>,
    ) -> (egui::Rect, Vec<String>) {
        let mut rect = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                rect = show(ui, text, "test", 4, Some((false, false)))
                    .response
                    .rect;
            },
        );
        fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut labels = Vec::new();
        for shape in &output.shapes {
            collect(&shape.shape, &mut labels);
        }
        output.textures_delta.clear();
        (rect, labels)
    }

    #[test]
    fn right_click_opens_spelling_and_editing_menu() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let dir =
            std::env::temp_dir().join(format!("tableside-spelling-test-{}", std::process::id()));
        configure(&ctx, &dir);
        let mut text = "A mounatin rises.".to_string();
        let (rect, _) = frame(&ctx, &mut text, vec![]);
        let pos = rect.min + egui::vec2(30.0, 10.0);
        frame(&ctx, &mut text, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut text,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
        let (_, labels) = frame(&ctx, &mut text, vec![]);
        for expected in [
            "Add to dictionary",
            "mountain",
            "Cut",
            "Copy",
            "Paste",
            "Select all",
        ] {
            assert!(
                labels.iter().any(|l| l == expected),
                "missing {expected}: {labels:?}"
            );
        }
    }
}
