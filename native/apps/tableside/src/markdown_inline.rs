use super::*;

pub(in crate::app) struct InlineSegment {
    pub start: usize,
    pub end: usize,
    pub label: String,
    pub prose: bool,
    pub top_level: bool,
}

pub(in crate::app) struct InlineEditor<'a> {
    pub segments: Vec<InlineSegment>,
    pub selected: Option<usize>,
    pub reading: bool,
    pub requested: Option<usize>,
    pub seen: std::collections::HashSet<usize>,
    pub scroll_to_selected: bool,
    pub edit: Option<&'a mut dyn FnMut(&mut egui::Ui, usize, &mut TextureCache)>,
}

pub(super) fn prepare(lines: &[SourceLine], inline: &InlineEditor<'_>) -> Vec<Block> {
    group(parse_for_editing(lines), inline, true)
}

fn group(blocks: Vec<Block>, inline: &InlineEditor<'_>, root: bool) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut at = None;
    for mut block in blocks {
        if let Block::At(index) = block {
            at = Some(index);
            continue;
        }
        if let Block::Callout { body, .. } = &mut block {
            *body = group(std::mem::take(body), inline, false);
        }
        let segment = at.take().and_then(|index| {
            inline.segments.iter().find(|s| {
                if s.prose {
                    root && s.top_level && index >= s.start && index < s.end
                } else {
                    s.start == index
                }
            })
        });
        match segment {
            Some(s) if !(inline.reading && s.prose) => {
                if let Some(Block::Editable { start, body }) = out.last_mut() {
                    if *start == s.start {
                        body.push(block);
                        continue;
                    }
                }
                out.push(Block::Editable {
                    start: s.start,
                    body: vec![block],
                });
            }
            _ => out.push(block),
        }
    }
    out
}

impl Renderer<'_, '_, '_> {
    pub(super) fn editable_block(
        &mut self,
        ui: &mut egui::Ui,
        start: usize,
        body: &[Block],
        italic: bool,
    ) {
        let Some(inline) = self.inline.as_deref_mut() else {
            self.blocks(ui, body, italic);
            return;
        };
        inline.seen.insert(start);
        let reading = inline.reading;
        let label = inline
            .segments
            .iter()
            .find(|s| s.start == start)
            .map(|s| s.label.clone())
            .unwrap_or_default();
        ui.push_id(("inline-note-block", start), |ui| {
            let active = self
                .inline
                .as_ref()
                .is_some_and(|inline| inline.selected == Some(start));
            if active {
                let response = egui::Frame::new()
                    .fill(theme::panel_fill())
                    .stroke(egui::Stroke::new(1.0, gold()))
                    .corner_radius(6)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if let Some(inline) = self.inline.as_deref_mut() {
                            if let Some(edit) = inline.edit.as_mut() {
                                edit(ui, start, self.textures);
                            }
                        }
                    })
                    .response;
                if let Some(inline) = self.inline.as_deref_mut() {
                    if inline.scroll_to_selected {
                        response.scroll_to_me(None);
                        inline.scroll_to_selected = false;
                    }
                }
                ui.add_space(8.0);
                return;
            }

            let mut clicked = false;
            if reading {
                let response = ui.scope(|ui| self.blocks(ui, body, italic)).response;
                let rect = response.rect;
                if ui.rect_contains_pointer(rect) {
                    let size = Vec2::new(88.0, 22.0);
                    let button = Rect::from_min_size(
                        Pos2::new(
                            (rect.right() - size.x - 8.0).max(rect.left()),
                            rect.top() + 4.0,
                        ),
                        size,
                    );
                    clicked = ui
                        .put(
                            button,
                            egui::Button::new("Edit block")
                                .small()
                                .wrap_mode(egui::TextWrapMode::Extend),
                        )
                        .on_hover_text(format!("Edit {label}"))
                        .clicked();
                }
            } else {
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        clicked = ui
                            .small_button("Edit block")
                            .on_hover_text(format!("Edit {label}"))
                            .clicked();
                        ui.label(egui::RichText::new(&label).small().color(theme::muted()));
                    });
                });
                self.blocks(ui, body, italic);
            }
            if clicked {
                if let Some(inline) = self.inline.as_deref_mut() {
                    inline.requested = Some(start);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_nested_blocks_in_place_and_keeps_surrounding_content_rendered() {
        let text = "# Opening\n\nIntroduction.\n\n[!scene] Tavern\n[!readaloud]\n**Welcome** to the inn.\n[!/readaloud]\n```statblock\nname: Guard\n```\n[!/scene]\n\n[!gmonly] Secret\nHidden ending.\n[!/gmonly]\n";
        let all = note_editor_segments(text);
        let nested = text.lines().position(|l| l == "[!readaloud]").unwrap();
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut textures = TextureCache::new();
        let mut selected = None;
        let mut edited = Vec::new();
        let mut edit = |ui: &mut egui::Ui, start: usize, _: &mut TextureCache| {
            edited.push(start);
            ui.label("Inline editor");
        };
        let mut seen = std::collections::HashSet::new();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 1600.0))),
                ..Default::default()
            },
            |ui| {
                let mut inline = InlineEditor {
                    segments: note_editor_segments(text),
                    selected: Some(nested),
                    reading: false,
                    requested: None,
                    seen: Default::default(),
                    scroll_to_selected: false,
                    edit: Some(&mut edit),
                };
                draw_inline(
                    ui,
                    text,
                    None,
                    "Sessions/Test.md",
                    &mut textures,
                    &mut selected,
                    None,
                    &mut inline,
                );
                seen = inline.seen;
            },
        );
        output.textures_delta.clear();
        let mut labels = Vec::new();
        fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        for shape in &output.shapes {
            collect(&shape.shape, &mut labels);
        }
        assert_eq!(edited, vec![nested]);
        for expected in [
            "Opening",
            "Introduction.",
            "Inline editor",
            "Hidden ending.",
        ] {
            assert!(
                labels.iter().any(|l| l == expected),
                "{expected}: {labels:?}"
            );
        }
        assert!(!labels.iter().any(|l| l.contains("Welcome")), "{labels:?}");
        for segment in all {
            assert!(
                seen.contains(&segment.start),
                "missing block at {}",
                segment.start
            );
        }
    }

    fn note_editor_segments(text: &str) -> Vec<InlineSegment> {
        crate::app::note_editor::test_inline_segments(text)
    }
}
