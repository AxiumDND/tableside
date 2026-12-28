use super::*;
use tableside_core::combat_sheet::{find_character, CombatFields};

pub(super) struct CombatEdit {
    pub body: String,
    pub monster: Option<LookupRecord>,
}

struct Hit<'a> {
    name: String,
    summary: &'a str,
    category: &'static str,
    record: Option<&'a LookupRecord>,
}

fn character_link(campaign: &Campaign, c: &tableside_core::campaign::Character) -> String {
    let usable = !c.name.contains(['[', ']', '|', '·', ',', ';', '\n']);
    if usable
        && find_character(campaign, &c.name)
            .is_some_and(|found| found.relative_path == c.relative_path)
    {
        return c.name.clone();
    }
    let file = c
        .relative_path
        .rsplit('/')
        .next()
        .unwrap_or(&c.relative_path);
    let stem = file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file);
    if find_character(campaign, stem).is_some_and(|found| found.relative_path == c.relative_path) {
        stem.to_string()
    } else {
        c.relative_path.clone()
    }
}

fn hits<'a>(
    campaign: Option<&'a Campaign>,
    lookup: &'a [LookupRecord],
    query: &str,
) -> Vec<Hit<'a>> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<Hit<'a>> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(campaign) = campaign {
        for (list, category) in [(&campaign.npcs, "NPC"), (&campaign.bestiary, "Monster")] {
            for c in list {
                let name = character_link(campaign, c);
                if !q.is_empty()
                    && !c.name.to_lowercase().contains(&q)
                    && !name.to_lowercase().contains(&q)
                {
                    continue;
                }
                seen.insert(c.name.to_lowercase());
                seen.insert(name.to_lowercase());
                out.push(Hit {
                    name,
                    summary: &c.relative_path,
                    category,
                    record: None,
                });
            }
        }
    }
    if !q.is_empty() {
        for r in lookup {
            if r.kind != "monster" || !r.name.to_lowercase().contains(&q) {
                continue;
            }
            if !seen.insert(r.name.to_lowercase()) {
                continue;
            }
            out.push(Hit {
                name: r.name.clone(),
                summary: &r.summary,
                category: if r.source == "srd" {
                    "Monster · SRD"
                } else {
                    "Monster · Lookup"
                },
                record: Some(r),
            });
        }
    }
    out.sort_by_key(|h| {
        let name = h.name.to_lowercase();
        let rank = if q.is_empty() {
            0
        } else if name == q {
            0
        } else if name.starts_with(&q) {
            10
        } else if name.split_whitespace().any(|w| w.starts_with(&q)) {
            20
        } else {
            30
        };
        (rank, h.record.is_some())
    });
    out.truncate(60);
    out
}

pub(super) fn combat_editor(
    ui: &mut egui::Ui,
    body: &str,
    campaign: Option<&Campaign>,
    lookup: &[LookupRecord],
) -> Option<CombatEdit> {
    let mut fields = CombatFields::parse(body);
    let mut changed = false;
    let mut monster = None;

    ui.horizontal_wrapped(|ui| {
        changed |= ui
            .checkbox(&mut fields.include_party, "Include party")
            .changed();
        ui.label(
            egui::RichText::new("Party is added to initiative automatically.")
                .small()
                .color(theme::muted()),
        );
    });

    ui.label(egui::RichText::new("Combatants").color(theme::gold()));
    let mut remove = None;
    for (i, (name, count)) in fields.foes.iter_mut().enumerate() {
        ui.push_id(("combat-foe", i), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(name.as_str());
                changed |= ui
                    .add(egui::DragValue::new(count).range(1..=100).prefix("×"))
                    .changed();
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        });
    }
    if let Some(i) = remove {
        fields.foes.remove(i);
        changed = true;
    }
    if fields.foes.is_empty() {
        ui.label(egui::RichText::new("No monsters or NPCs yet.").color(theme::muted()));
    }

    egui::CollapsingHeader::new("Add combatant…")
        .id_salt("combat-add-combatant")
        .default_open(false)
        .show(ui, |ui| {
            let query_id = ui.make_persistent_id("combat-combatant-query");
            let mut query = ui
                .data(|d| d.get_temp::<String>(query_id))
                .unwrap_or_default();
            ui.add(
                egui::TextEdit::singleline(&mut query)
                    .hint_text("Search NPCs, Bestiary, SRD, and books…")
                    .desired_width(f32::INFINITY),
            );
            let found = hits(campaign, lookup, &query);
            let mut picked = None;
            egui::ScrollArea::vertical()
                .id_salt("combat-combatant-results")
                .max_height(220.0)
                .show(ui, |ui| {
                    if found.is_empty() {
                        ui.label(if query.trim().is_empty() {
                            "No NPC or Bestiary notes yet. Type to search the SRD and books."
                        } else {
                            "No matching combatants."
                        });
                    }
                    for (i, hit) in found.iter().enumerate() {
                        ui.push_id(i, |ui| {
                            if ui
                                .button(format!("{}    {}", hit.name, hit.category))
                                .on_hover_text(hit.summary)
                                .clicked()
                            {
                                picked = Some(i);
                            }
                        });
                    }
                });
            if let Some(i) = picked {
                fields.add(&found[i].name);
                monster = found[i].record.cloned();
                query.clear();
                changed = true;
            }
            ui.data_mut(|d| d.insert_temp(query_id, query));
        });

    ui.add_space(6.0);
    ui.label(egui::RichText::new("Notes").color(theme::gold()));
    let notes_id = ui.make_persistent_id("combat-block-notes");
    let mut notes = fields.notes.clone();
    if ui.memory(|m| m.has_focus(notes_id)) {
        if let Some(draft) = ui.data(|d| d.get_temp::<String>(notes_id)) {
            if draft.trim() == fields.notes.trim() {
                notes = draft;
            }
        }
    }
    if ui
        .add(
            egui::TextEdit::multiline(&mut notes)
                .id(notes_id)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("Telegraph, quarry, cut if running long…"),
        )
        .changed()
    {
        ui.data_mut(|d| d.insert_temp(notes_id, notes.clone()));
        fields.notes = notes;
        changed = true;
    }

    changed.then(|| CombatEdit {
        body: fields.serialize(),
        monster,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct EditorTest {
        ctx: egui::Context,
        campaign: Campaign,
        lookup: Vec<LookupRecord>,
        text: String,
        labels: Vec<(String, Pos2)>,
    }

    impl EditorTest {
        fn frame(&mut self, events: Vec<egui::Event>) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 1600.0))),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| {
                if let Some(edit) =
                    combat_editor(ui, &self.text, Some(&self.campaign), &self.lookup)
                {
                    self.text = edit.body;
                }
            });
            output.textures_delta.clear();
            self.labels.clear();
            fn collect(shape: &egui::Shape, labels: &mut Vec<(String, Pos2)>) {
                match shape {
                    egui::Shape::Text(t) => labels.push((
                        t.galley.text().to_string(),
                        t.pos + t.galley.rect.center().to_vec2(),
                    )),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, labels)),
                    _ => {}
                }
            }
            for clipped in &output.shapes {
                collect(&clipped.shape, &mut self.labels);
            }
        }

        fn click(&mut self, label: &str) {
            let pos = self
                .labels
                .iter()
                .find(|(l, _)| l == label)
                .unwrap_or_else(|| panic!("missing {label:?}; labels: {:?}", self.labels))
                .1;
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }]);
            }
            self.frame(vec![egui::Event::PointerGone]);
            self.frame(Vec::new());
        }
    }

    #[test]
    fn edits_party_and_combatants_through_the_ui() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/greystead");
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut dragon = LookupRecord::default();
        dragon.name = "Test Dragon".into();
        dragon.kind = "monster".into();
        dragon.source = "srd".into();
        let mut t = EditorTest {
            ctx,
            campaign: load_campaign(&root).unwrap(),
            lookup: vec![dragon],
            text: "**Combatants:** [[Cultist]] ×2 · party\n\nHold the gate.".into(),
            labels: Vec::new(),
        };
        t.frame(Vec::new());
        t.frame(Vec::new());
        t.click("Include party");
        assert_eq!(t.text, "**Combatants:** [[Cultist]] ×2\n\nHold the gate.");
        t.click("Add combatant…");
        for _ in 0..2 {
            t.click("Search NPCs, Bestiary, SRD, and books…");
            t.frame(vec![egui::Event::Text("Wolf".into())]);
            t.click("Wolf    Monster");
        }
        assert_eq!(
            CombatFields::parse(&t.text).foes,
            vec![("Cultist".into(), 2), ("Wolf".into(), 2)]
        );
        t.click("Remove");
        assert_eq!(t.text, "**Combatants:** [[Wolf]] ×2\n\nHold the gate.");

        let found = hits(Some(&t.campaign), &t.lookup, "dragon");
        assert_eq!(found.len(), 1);
        assert!(found[0].record.is_some());
        assert!(hits(Some(&t.campaign), &t.lookup, "")
            .iter()
            .all(|h| h.record.is_none()));
    }
}
