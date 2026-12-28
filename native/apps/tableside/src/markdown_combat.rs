use super::*;
use tableside_core::combat_sheet::{ability_mod, saving_throws, Encounter};
use tableside_core::dice::{d20_expr, extract_rolls, DiceMode};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct NoteRoll {
    pub expr: String,
    pub mode: DiceMode,
    pub source: String,
    pub title: String,
    pub block: egui::Id,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum NoteAction {
    Roll(NoteRoll),
    Encounter(Encounter),
    AddSheet(String),
}

fn queue_id() -> egui::Id {
    egui::Id::unique("note-combat-actions")
}

pub(super) fn queue(ctx: &egui::Context, action: NoteAction) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<NoteAction>>(queue_id())
            .push(action)
    });
    ctx.request_repaint();
}

pub(in crate::app) fn take_actions(ctx: &egui::Context) -> Vec<NoteAction> {
    ctx.data_mut(|d| d.remove_temp::<Vec<NoteAction>>(queue_id()))
        .unwrap_or_default()
}

pub(in crate::app) fn store_result(ctx: &egui::Context, block: egui::Id, result: String) {
    ctx.data_mut(|d| d.insert_temp(block.with("last-roll"), result));
}

pub(super) struct StatRolls {
    id: egui::Id,
    name: String,
    block: serde_json::Value,
}

impl StatRolls {
    pub fn new(note_path: &str, index: usize, text: &str) -> Self {
        let normalized = text
            .lines()
            .map(|line| match line.strip_prefix("abilities:") {
                Some(rest) => format!("stats:{rest}"),
                None => line.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let block = tableside_core::combat_sheet::statblock_from_markdown(
            &format!("```statblock\n{normalized}\n```"),
            "Creature",
        );
        let name = block["name"].as_str().unwrap_or("Creature").to_string();
        let id = egui::Id::unique(("note-statblock", note_path, index, &name));
        Self { id, name, block }
    }

    fn roll(&self, ui: &egui::Ui, expr: String, mode: DiceMode, title: &str) {
        queue(
            ui.ctx(),
            NoteAction::Roll(NoteRoll {
                expr,
                mode,
                source: format!("{} · {title}", self.name),
                title: title.to_string(),
                block: self.id,
            }),
        );
    }

    pub fn d20_button(&self, ui: &mut egui::Ui, label: String, bonus: i32, title: &str) {
        if ui
            .small_button(label)
            .on_hover_text(format!("Roll {title}"))
            .clicked()
        {
            self.roll(ui, d20_expr(bonus), DiceMode::Normal, title);
        }
    }

    pub fn last_result(&self, ui: &mut egui::Ui) {
        if let Some(result) = ui.data(|d| d.get_temp::<String>(self.id.with("last-roll"))) {
            ui.label(egui::RichText::new(result).color(gold()));
        }
    }

    pub fn summary(&self, ui: &mut egui::Ui) {
        let initiative = self.block["initiativeBonus"]
            .as_i64()
            .map(|n| n as i32)
            .unwrap_or_else(|| {
                ability_mod(self.block["scores"]["dexterity"].as_i64().unwrap_or(10) as i32)
            });
        ui.horizontal_wrapped(|ui| {
            self.d20_button(
                ui,
                format!("Initiative {initiative:+}"),
                initiative,
                "Initiative",
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Saves").small().color(muted()));
            for (name, bonus) in saving_throws(&self.block) {
                self.d20_button(
                    ui,
                    format!("{name} save {bonus:+}"),
                    bonus,
                    &format!("{name} save"),
                );
            }
        });
    }

    pub fn ability(&self, ui: &mut egui::Ui, name: &str, score: i32, label: String) {
        self.d20_button(ui, label, ability_mod(score), &format!("{name} check"));
    }

    pub fn action(&self, ui: &mut egui::Ui, action: &str, desc: &str) {
        let rolls = extract_rolls(desc);
        if rolls.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for r in rolls {
                let title = if action.is_empty() {
                    r.label.clone()
                } else {
                    format!("{action} · {}", r.label)
                };
                if ui.small_button(format!("{} {}", r.label, r.expr)).clicked() {
                    self.roll(ui, r.expr.clone(), DiceMode::Normal, &title);
                }
                if r.is_damage()
                    && ui
                        .small_button("Crit")
                        .on_hover_text("Roll critical damage")
                        .clicked()
                {
                    self.roll(
                        ui,
                        r.expr.clone(),
                        DiceMode::Crit,
                        &format!(
                            "{}Critical {}",
                            if action.is_empty() {
                                String::new()
                            } else {
                                format!("{action} · ")
                            },
                            r.label
                        ),
                    );
                }
            }
        });
    }
}
