use super::*;
use tableside_core::combat_sheet::{
    ability_mod, ability_scores, combatant_for_token, combatant_from_character,
    combatant_from_token, condition_label, conditions_for, find_character, next_copy_name,
    parse_encounters, parse_mods, source_path, srd_monsters, toggle_condition, unique_id,
};
use tableside_core::dice::{d20_expr, extract_rolls, try_roll, DiceMode, DiceResult};

#[derive(Clone)]
pub(super) struct DiceEntry {
    source: String,
    result: DiceResult,
}

pub(super) struct CombatUi {
    manual: Combatant,
    query: String,
    srd: Option<Vec<Combatant>>,
    srd_query: String,
    viewed: Option<String>,
    hp_edit: Option<String>,
    hp_amount: String,
    init_edit: Option<String>,
    confirm_end: bool,
    confirm_remove: Option<String>,
    custom_condition: String,
    pub(super) dice_mode: DiceMode,
    dice_error: String,
    pub(super) dice: Vec<DiceEntry>,
    dice_log_open: bool,
    critical: bool,
}

impl Default for CombatUi {
    fn default() -> Self {
        Self {
            manual: Combatant {
                kind: CombatantKind::Npc,
                ..Default::default()
            },
            query: String::new(),
            srd: None,
            srd_query: String::new(),
            viewed: None,
            hp_edit: None,
            hp_amount: String::new(),
            init_edit: None,
            confirm_end: false,
            confirm_remove: None,
            custom_condition: String::new(),
            dice_mode: DiceMode::Normal,
            dice_error: String::new(),
            dice: Vec::new(),
            dice_log_open: false,
            critical: false,
        }
    }
}

enum CombatAction {
    Roll(Vec<String>),
    AddParty,
    AddCharacter(String),
    AddSrd(Box<Combatant>),
    AddManual,
    AddEncounter(usize),
    LoadEncounter(tableside_core::combat_sheet::Encounter),
    Remove(String),
}

/// Previous rolls shown under the latest result in the tray, matching Electron.
pub(super) const DICE_TRAY_HISTORY: usize = 4;

pub(super) fn dice_tray_reserved_height(has_roll: bool, has_error: bool) -> f32 {
    // Tray chrome plus four previous-roll lines.
    let mut height = 328.0;
    if has_roll {
        height += 30.0;
    }
    if has_error {
        height += 22.0;
    }
    height
}

fn entry_summary(entry: &DiceEntry) -> String {
    if entry.source.is_empty() || entry.source == "Dice tray" {
        entry.result.expr.clone()
    } else {
        format!("{} · {}", entry.source, entry.result.expr)
    }
}

fn draw_faces(ui: &mut egui::Ui, result: &DiceResult) {
    for (sides, face) in &result.faces {
        let color = if *sides == 20 && *face == 20 {
            theme::moss()
        } else if *sides == 20 && *face == 1 {
            theme::blood()
        } else {
            theme::gold()
        };
        egui::Frame::new()
            .fill(theme::raised())
            .stroke(egui::Stroke::new(1.0, theme::line()))
            .corner_radius(3)
            .inner_margin(egui::Margin::symmetric(4, 1))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(face.to_string()).small().color(color));
            });
    }
}

pub(super) fn dice_sound_enabled(prefs: &serde_json::Value) -> bool {
    prefs["diceCheckSound"].as_bool().unwrap_or(true)
}

impl DmApp {
    pub(super) fn set_dice_sound(&mut self, enabled: bool) {
        self.set_pref("diceCheckSound", serde_json::json!(enabled));
        if self.console.prefs.get("boxOfDoomSound").is_some() {
            self.set_pref("boxOfDoomSound", serde_json::json!(enabled));
        }
    }

    pub(super) fn roll(&mut self, expr: &str, show: bool) {
        self.roll_with(expr, DiceMode::Normal, "", show);
    }

    pub(super) fn roll_with(&mut self, expr: &str, mode: DiceMode, source: &str, show: bool) {
        match try_roll(expr, mode) {
            Ok(result) => {
                self.combat_ui.dice_error.clear();
                self.record_roll(result.clone(), source);
                // Dice remain on the DM console and local TV.
                if dice_sound_enabled(&self.console.prefs) {
                    self.trigger_sfx(super::display::dice_sound(result.faces.len()), false);
                }
                let show = show
                    && self.console.prefs["showDiceToPlayers"]
                        .as_bool()
                        .unwrap_or(true);
                if show {
                    let dropped = crate::dice3d::dropped_faces(&result.faces, &result.detail);
                    let mode = match mode {
                        DiceMode::Normal => None,
                        DiceMode::Advantage if result.detail.contains("(advantage:") => {
                            Some("advantage".to_string())
                        }
                        DiceMode::Disadvantage if result.detail.contains("(disadvantage:") => {
                            Some("disadvantage".to_string())
                        }
                        DiceMode::Crit => Some("crit".to_string()),
                        _ => None,
                    };
                    let mut player = self.player.lock();
                    player.dice = Some(DiceThrow {
                        expr: result.expr,
                        total: result.total,
                        detail: result.detail,
                        faces: result.faces,
                        started_at: now_ms(),
                        look_preset: Some(
                            self.console.prefs["diceLookPreset"]
                                .as_str()
                                .unwrap_or("ivory")
                                .to_string(),
                        ),
                        dropped,
                        mode,
                        source: source.to_string(),
                    });
                    self.host.set_player_state(player.clone());
                    self.show_tv = true;
                }
            }
            Err(error) => self.combat_ui.dice_error = error,
        }
    }

    fn record_roll(&mut self, result: DiceResult, source: &str) {
        let entry = DiceEntry {
            source: source.to_string(),
            result,
        };
        self.dice_log.insert(
            0,
            format!(
                "{} → {} {}",
                entry_summary(&entry),
                entry.result.total,
                entry.result.detail
            ),
        );
        self.dice_log.truncate(200);
        self.combat_ui.dice.insert(0, entry);
        self.combat_ui.dice.truncate(200);
    }

    fn tray_roll(&mut self, expr: &str) {
        let mode = if self.combat_ui.critical {
            DiceMode::Crit
        } else {
            self.combat_ui.dice_mode
        };
        self.roll_with(expr, mode, "Dice tray", true);
    }

    fn roll_from_note(&mut self, ctx: &egui::Context, roll: super::markdown::combat_rolls::NoteRoll) {
        self.roll_with(&roll.expr, roll.mode, &roll.source, true);
        let text = if !self.combat_ui.dice_error.is_empty() {
            self.combat_ui.dice_error.clone()
        } else if let Some(entry) = self.combat_ui.dice.first() {
            format!(
                "{}: {} {}",
                roll.title, entry.result.total, entry.result.detail
            )
        } else {
            return;
        };
        super::markdown::combat_rolls::store_result(ctx, roll.block, text);
        ctx.request_repaint();
    }

    pub(super) fn apply_note_combat_actions(&mut self, ctx: &egui::Context) {
        use super::markdown::combat_rolls::{take_actions, NoteAction, NoteRoll};

        let pending_id = egui::Id::unique("note-pending-d20");
        for action in take_actions(ctx) {
            match action {
                NoteAction::Roll(roll) => {
                    let cleaned: String =
                        roll.expr.chars().filter(|c| !c.is_whitespace()).collect();
                    let cleaned = cleaned.to_lowercase();
                    if roll.mode != DiceMode::Crit
                        && (cleaned.starts_with("1d20") || cleaned.starts_with("d20"))
                    {
                        ctx.data_mut(|d| d.insert_temp(pending_id, roll));
                    } else {
                        self.roll_from_note(ctx, roll);
                    }
                }
                NoteAction::Encounter(encounter) => {
                    if self.campaign.is_some() {
                        self.apply_combat_action(CombatAction::LoadEncounter(encounter));
                        self.right = RightPanel::Combat;
                        self.show_right = true;
                        ctx.request_repaint();
                    }
                }
                NoteAction::AddSheet(path) => {
                    if self.campaign.is_some() {
                        self.apply_combat_action(CombatAction::AddCharacter(path));
                        self.right = RightPanel::Combat;
                        self.show_right = true;
                        ctx.request_repaint();
                    }
                }
            }
        }

        let Some(pending) = ctx.data(|d| d.get_temp::<NoteRoll>(pending_id)) else {
            return;
        };
        let mut open = true;
        let mut chosen = None;
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new("Roll d20")
            .id(pending_id.with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(&pending.source).family(theme::bold()));
                ui.label(&pending.expr);
                ui.horizontal(|ui| {
                    for (mode, label) in [
                        (DiceMode::Normal, "Normal"),
                        (DiceMode::Advantage, "Advantage"),
                        (DiceMode::Disadvantage, "Disadvantage"),
                    ] {
                        if ui.button(label).clicked() {
                            chosen = Some(mode);
                        }
                    }
                });
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        if let Some(mode) = chosen {
            ctx.data_mut(|d| d.remove::<NoteRoll>(pending_id));
            let mut roll = pending;
            roll.mode = mode;
            self.roll_from_note(ctx, roll);
        } else if cancel || !open {
            ctx.data_mut(|d| d.remove::<NoteRoll>(pending_id));
        }
    }

    pub(in crate::app) fn dice_panel_height(&self) -> f32 {
        dice_tray_reserved_height(!self.combat_ui.dice.is_empty(), !self.combat_ui.dice_error.is_empty())
    }

    pub(in crate::app) fn last_roll_label(&self) -> String {
        match self.combat_ui.dice.first() {
            Some(entry) => format!("{} = {}", entry.result.expr, entry.result.total),
            None => "Dice".into(),
        }
    }

    pub(in crate::app) fn draw_dice_tray(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            ui.spacing_mut().button_padding = Vec2::new(7.0, 4.0);
            ui.horizontal(|ui| {
                theme::heading(ui, "Dice tray", 18.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.combat_ui.dice.is_empty(),
                            egui::Button::new("Clear log").small(),
                        )
                        .clicked()
                    {
                        self.combat_ui.dice.clear();
                        self.dice_log.clear();
                    }
                    if ui.small_button("View log").clicked() {
                        self.combat_ui.dice_log_open = true;
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                let mut show_dice = self.console.prefs["showDiceToPlayers"]
                    .as_bool()
                    .unwrap_or(true);
                if ui.checkbox(&mut show_dice, "Show rolls to players").changed() {
                    self.set_pref("showDiceToPlayers", serde_json::json!(show_dice));
                }
                let mut sound = dice_sound_enabled(&self.console.prefs);
                if ui.checkbox(&mut sound, "Play roll sound").changed() {
                    self.set_dice_sound(sound);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.combat_ui.dice_mode, DiceMode::Normal, "Normal");
                ui.selectable_value(&mut self.combat_ui.dice_mode, DiceMode::Advantage, "Adv")
                    .on_hover_text("Roll d20 with advantage");
                ui.selectable_value(&mut self.combat_ui.dice_mode, DiceMode::Disadvantage, "Dis")
                    .on_hover_text("Roll d20 with disadvantage");
                ui.checkbox(&mut self.combat_ui.critical, "Crit")
                    .on_hover_text("Double the number of dice for critical damage");
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = Vec2::new(4.0, 4.0);
                ui.spacing_mut().item_spacing.x = 4.0;
                let gap = ui.spacing().item_spacing.x;
                let width = ((ui.available_width() - gap * 6.0) / 7.0).max(26.0);
                for sides in [4, 6, 8, 10, 12, 20, 100] {
                    if ui
                        .add_sized(
                            [width, 26.0],
                            egui::Button::new(egui::RichText::new(format!("d{sides}")).size(12.0)),
                        )
                        .on_hover_text(format!("Roll 1d{sides}"))
                        .clicked()
                    {
                        self.tray_roll(&format!("1d{sides}"));
                    }
                }
            });
            ui.horizontal(|ui| {
                let input_width = (ui.available_width() - 55.0).max(60.0);
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.dice_expr)
                        .hint_text("2d6+3")
                        .desired_width(input_width),
                );
                let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Roll").clicked() || enter {
                    let expr = if self.dice_expr.trim().is_empty() {
                        "1d20".to_string()
                    } else {
                        self.dice_expr.clone()
                    };
                    self.tray_roll(&expr);
                }
            });
            if !self.combat_ui.dice_error.is_empty() {
                ui.colored_label(theme::blood(), &self.combat_ui.dice_error);
            }
            match self.combat_ui.dice.first() {
                Some(entry) => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(entry_summary(entry))
                                    .small()
                                    .color(theme::muted()),
                            )
                            .truncate(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(entry.result.total.to_string())
                                    .family(theme::display())
                                    .size(20.0)
                                    .color(theme::gold()),
                            );
                        });
                    });
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&entry.result.detail)
                                .small()
                                .color(theme::muted()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&entry.result.detail);
                }
                None => {
                    ui.label(
                        egui::RichText::new("Roll a die, or use a combatant's statblock.")
                            .small()
                            .color(theme::muted()),
                    );
                }
            }
            for entry in self.combat_ui.dice.iter().skip(1).take(DICE_TRAY_HISTORY) {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(entry_summary(entry)).small())
                            .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.small(entry.result.total.to_string());
                    });
                });
            }
        });
    }

    pub(super) fn draw_dice_log(&mut self, ctx: &egui::Context) {
        if !self.combat_ui.dice_log_open {
            return;
        }
        let mut open = true;
        let mut reroll = None;
        egui::Window::new("Dice log")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let n = self.combat_ui.dice.len();
                ui.horizontal(|ui| {
                    ui.label(if n == 0 {
                        "No rolls yet.".to_string()
                    } else {
                        format!("{n} roll{} this session", if n == 1 { "" } else { "s" })
                    });
                    if n > 0 && ui.button("Clear log").clicked() {
                        self.combat_ui.dice.clear();
                        self.dice_log.clear();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(450.0)
                    .show(ui, |ui| {
                        for (i, entry) in self.combat_ui.dice.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(entry_summary(entry))
                                            .family(theme::bold()),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(entry.result.total.to_string())
                                                    .size(20.0)
                                                    .color(theme::gold()),
                                            );
                                            if ui.small_button("Reroll").clicked() {
                                                reroll = Some(entry.clone());
                                            }
                                        },
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(&entry.result.detail)
                                        .monospace()
                                        .color(theme::muted()),
                                );
                                if !entry.result.faces.is_empty() {
                                    ui.horizontal_wrapped(|ui| draw_faces(ui, &entry.result));
                                }
                                ui.separator();
                            });
                        }
                    });
            });
        if let Some(entry) = reroll {
            let mode = if entry.result.detail.contains("(advantage:") {
                DiceMode::Advantage
            } else if entry.result.detail.contains("(disadvantage:") {
                DiceMode::Disadvantage
            } else {
                DiceMode::Normal
            };
            self.roll_with(&entry.result.expr, mode, &entry.source, true);
        }
        if !open {
            self.combat_ui.dice_log_open = false;
        }
    }

    fn add_party_to_combat(&mut self) {
        let Some(campaign) = self.campaign.as_mut() else {
            return;
        };
        let party = campaign.party.clone();
        for pc in party {
            let exists = campaign.combat.combatants.iter().any(|c| {
                c.kind == CombatantKind::Pc
                    && (source_path(c) == Some(pc.relative_path.as_str())
                        || c.name.eq_ignore_ascii_case(&pc.name))
            });
            if !exists {
                let c = combatant_from_character(campaign, &pc);
                campaign.combat.combatants.push(c);
            }
        }
    }

    fn roll_unrolled_npcs(&mut self) {
        let Some(campaign) = self.campaign.as_mut() else {
            return;
        };
        let mut rolls = Vec::new();
        for c in &mut campaign.combat.combatants {
            if c.kind != CombatantKind::Pc && c.initiative == 0 {
                if let Ok(r) = try_roll(&d20_expr(c.initiative_bonus()), DiceMode::Normal) {
                    c.initiative = r.total;
                    rolls.push((r, format!("{} · Init", c.name)));
                }
            }
        }
        for (r, source) in rolls {
            self.record_roll(r, &source);
        }
    }

    pub(super) fn add_tokens_to_combat(&mut self, ids: &[String]) {
        let before = self.map_data.clone();
        let (Some(campaign), Some(map)) = (self.campaign.as_mut(), self.map_data.as_mut()) else {
            return;
        };
        for token in &mut map.tokens {
            if !ids.contains(&token.id) {
                continue;
            }
            if let Some(existing) = combatant_for_token(&campaign.combat.combatants, token) {
                token.combatant_id = Some(existing.id.clone());
                continue;
            }
            let mut c = combatant_from_token(campaign, token);
            if c.kind != CombatantKind::Pc {
                c.name = next_copy_name(&c.name, &campaign.combat.combatants);
            }
            token.combatant_id = Some(c.id.clone());
            campaign.combat.combatants.push(c);
        }
        self.roll_unrolled_npcs();
        if let Some(campaign) = self.campaign.as_mut() {
            campaign.combat.sort();
        }
        self.persist_combat();
        if before != self.map_data {
            self.commit_map();
        }
        self.right = RightPanel::Combat;
        self.show_right = true;
    }

    fn apply_combat_action(&mut self, action: CombatAction) {
        match action {
            CombatAction::Roll(ids) => {
                let mut rolls = Vec::new();
                if let Some(campaign) = self.campaign.as_mut() {
                    for c in &mut campaign.combat.combatants {
                        if ids.contains(&c.id) {
                            if let Ok(r) =
                                try_roll(&d20_expr(c.initiative_bonus()), DiceMode::Normal)
                            {
                                c.initiative = r.total;
                                rolls.push((r, format!("{} · Init", c.name)));
                            }
                        }
                    }
                }
                for (r, source) in rolls {
                    self.record_roll(r, &source);
                }
            }
            CombatAction::AddParty => self.add_party_to_combat(),
            CombatAction::AddCharacter(path) => {
                if let Some(campaign) = self.campaign.as_mut() {
                    if let Some(ch) = find_character(campaign, &path).cloned() {
                        let mut c = combatant_from_character(campaign, &ch);
                        let existing = campaign.combat.combatants.iter().any(|row| {
                            source_path(row) == Some(ch.relative_path.as_str())
                                || (ch.kind != CombatantKind::Monster
                                    && row.name.eq_ignore_ascii_case(&ch.name))
                        });
                        if ch.kind == CombatantKind::Monster {
                            c.name = next_copy_name(&c.name, &campaign.combat.combatants);
                            c.source_id = Some(format!("{}#{}", ch.relative_path, c.name));
                            campaign.combat.combatants.push(c);
                        } else if existing {
                            self.status = format!("{} is already in combat.", ch.name);
                        } else {
                            campaign.combat.combatants.push(c);
                        }
                    }
                }
                self.roll_unrolled_npcs();
            }
            CombatAction::AddSrd(template) => {
                if let Some(campaign) = self.campaign.as_mut() {
                    let mut c = *template;
                    c.id = unique_id(&campaign.combat.combatants, "combatant");
                    c.name = next_copy_name(&c.name, &campaign.combat.combatants);
                    c.source_id = c.source_id.map(|s| format!("{s}#{}", c.id));
                    campaign.combat.combatants.push(c);
                }
                self.roll_unrolled_npcs();
            }
            CombatAction::AddManual => {
                if let Some(campaign) = self.campaign.as_mut() {
                    let mut c = self.combat_ui.manual.clone();
                    c.name = c.name.trim().to_string();
                    if !c.name.is_empty() {
                        c.id = unique_id(&campaign.combat.combatants, "combatant");
                        c.max_hp = c.hp;
                        if campaign.system == SystemId::V5 {
                            c.willpower = Some(c.willpower.unwrap_or(4));
                            c.max_willpower = c.willpower;
                            c.hunger = Some(c.hunger.unwrap_or(1));
                        }
                        campaign.combat.combatants.push(c);
                        self.combat_ui.manual = Combatant {
                            kind: CombatantKind::Npc,
                            ..Default::default()
                        };
                    }
                }
            }
            CombatAction::AddEncounter(index) => {
                let encounters = parse_encounters(&self.note_text);
                let Some(encounter) = encounters.into_iter().nth(index) else {
                    return;
                };
                self.apply_combat_action(CombatAction::LoadEncounter(encounter));
                return;
            }
            CombatAction::LoadEncounter(encounter) => {
                if encounter.include_party {
                    self.add_party_to_combat();
                }
                let mut missing = Vec::new();
                if let Some(campaign) = self.campaign.as_mut() {
                    for (name, count) in &encounter.members {
                        let Some(ch) = find_character(campaign, name).cloned() else {
                            missing.push(name.clone());
                            continue;
                        };
                        for i in 1..=*count {
                            let source = if *count > 1 {
                                format!("{}#{i}", ch.relative_path)
                            } else {
                                ch.relative_path.clone()
                            };
                            let exists = campaign.combat.combatants.iter().any(|c| {
                                c.source_id.as_deref() == Some(source.as_str())
                                    || (ch.kind != CombatantKind::Monster
                                        && c.name.eq_ignore_ascii_case(&ch.name))
                            });
                            if exists {
                                continue;
                            }
                            let mut c = combatant_from_character(campaign, &ch);
                            c.source_id = Some(source);
                            if *count > 1 {
                                c.name = format!("{} {i}", ch.name);
                                if campaign.combat.combatants.iter().any(|r| r.name == c.name) {
                                    c.name = next_copy_name(&ch.name, &campaign.combat.combatants);
                                }
                            }
                            campaign.combat.combatants.push(c);
                        }
                    }
                }
                self.roll_unrolled_npcs();
                if !missing.is_empty() {
                    self.status = format!("Could not find combatants: {}", missing.join(", "));
                }
            }
            CombatAction::Remove(id) => {
                if let Some(campaign) = self.campaign.as_mut() {
                    campaign.combat.remove(&id);
                }
            }
        }
        if let Some(campaign) = self.campaign.as_mut() {
            campaign.combat.sort();
        }
        self.persist_combat();
    }

    pub(in crate::app) fn draw_combat(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, "Combat", 20.0);
        let mut actions: Vec<CombatAction> = Vec::new();
        let mut dirty = false;
        let encounters = parse_encounters(&self.note_text);

        let Some(campaign) = self.campaign.as_mut() else {
            ui.label("Open a campaign to track combat.");
            return;
        };
        campaign.combat.sort();
        let system = campaign.system;
        let v5 = system == SystemId::V5;
        let empty = campaign.combat.combatants.is_empty();

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
            let combat = &mut campaign.combat;
            if empty {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if combat.round == 0 {
                    if ui.button("Start combat").clicked() {
                        combat.start();
                        dirty = true;
                    }
                } else {
                    if ui
                        .add_enabled(combat.round > 1, egui::Button::new("−"))
                        .on_hover_text("Previous round")
                        .clicked()
                    {
                        combat.round -= 1;
                        dirty = true;
                    }
                    ui.label(egui::RichText::new(format!("Round {}", combat.round)).color(theme::gold()));
                    if ui.button("+").on_hover_text("Next round").clicked() {
                        combat.round = combat.round.saturating_add(1);
                        dirty = true;
                    }
                }
                if ui
                    .add_enabled(!empty, egui::Button::new("Roll all"))
                    .clicked()
                {
                    actions.push(CombatAction::Roll(
                        combat.combatants.iter().map(|c| c.id.clone()).collect(),
                    ));
                }
                if ui
                    .add_enabled(!empty, egui::Button::new("Roll NPCs"))
                    .clicked()
                {
                    actions.push(CombatAction::Roll(
                        combat
                            .combatants
                            .iter()
                            .filter(|c| c.kind != CombatantKind::Pc)
                            .map(|c| c.id.clone())
                            .collect(),
                    ));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        combat.can_previous_turn(),
                        egui::Button::new("Previous turn"),
                    )
                    .clicked()
                {
                    combat.previous_turn();
                    self.combat_ui.viewed = None;
                    dirty = true;
                }
                if ui
                    .add_enabled(!empty, egui::Button::new("Next turn"))
                    .on_hover_text("Alt+T")
                    .clicked()
                {
                    combat.next_turn();
                    self.combat_ui.viewed = None;
                    dirty = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !empty || combat.show_order_to_players,
                        egui::Button::selectable(
                            combat.show_order_to_players,
                            if combat.show_order_to_players {
                                "Showing to players"
                            } else {
                                "Show to players"
                            },
                        ),
                    )
                    .on_hover_text("Show initiative on the player TV")
                    .clicked()
                {
                    combat.show_order_to_players = !combat.show_order_to_players;
                    dirty = true;
                }
                if ui
                    .add_enabled(!empty, egui::Button::new("End combat"))
                    .clicked()
                {
                    self.combat_ui.confirm_end = true;
                }
            });
            if combat.round > 0 {
                if let Some(current) = combat
                    .combatants
                    .iter()
                    .find(|c| Some(&c.id) == combat.active_id.as_ref())
                {
                    ui.label(
                        egui::RichText::new(format!("Turn: {}", current.name))
                            .family(theme::display())
                            .size(17.0)
                            .color(theme::gold()),
                    );
                }
            }
        });
        ui.separator();

        let mut sheet_roll: Option<(String, DiceMode, String)> = None;
        let mut open_sheet = None;

        egui::ScrollArea::vertical()
            .id_salt("combat-list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                if campaign.combat.combatants.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Add all players").clicked() {
                            actions.push(CombatAction::AddParty);
                        }
                    });
                    if !encounters.is_empty() {
                        ui.label(egui::RichText::new("Encounters in this note").color(theme::gold()));
                        for (i, encounter) in encounters.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&encounter.title);
                                if ui.small_button("Add to initiative").clicked() {
                                    actions.push(CombatAction::AddEncounter(i));
                                }
                            });
                        }
                    }
                }
                let active_id = campaign.combat.active_id.clone();
                let started = campaign.combat.round > 0;
                for row in &mut campaign.combat.combatants {
                    let active = started && active_id.as_deref() == Some(row.id.as_str());
                    let viewed = self.combat_ui.viewed.as_deref() == Some(row.id.as_str());
                    let condition = campaign_condition(row, system);
                    let row_id = row.id.clone();
                    ui.push_id(row_id, |ui| {
                        let painted = egui::Frame::new()
                            .fill(if active || viewed {
                                theme::raised()
                            } else {
                                theme::panel_fill()
                            })
                            .stroke(egui::Stroke::new(
                                1.0,
                                if active {
                                    theme::selected_accent()
                                } else if theme::ornate() {
                                    theme::frame_color()
                                } else {
                                    theme::line()
                                },
                            ))
                            .corner_radius(if theme::active() == "cyberpunk" { 0 } else { 5 })
                            .inner_margin(6)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_sized(
                                            [32.0, 24.0],
                                            egui::Button::new(row.initiative.to_string()),
                                        )
                                        .on_hover_text("Edit or roll initiative")
                                        .clicked()
                                    {
                                        self.combat_ui.init_edit = Some(row.id.clone());
                                    }
                                    let mut name = egui::RichText::new(&row.name)
                                        .family(theme::bold())
                                        .color(if active || viewed {
                                            if theme::ornate() {
                                                theme::selected_accent()
                                            } else {
                                                theme::gold()
                                            }
                                        } else {
                                            theme::ink()
                                        });
                                    if row.hp <= 0 {
                                        name = name.strikethrough();
                                    }
                                    if ui
                                        .add(egui::Button::new(name).frame(false).truncate())
                                        .on_hover_text(&row.name)
                                        .clicked()
                                    {
                                        self.combat_ui.viewed = Some(row.id.clone());
                                    }
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if !v5 {
                                        ui.label(
                                            egui::RichText::new(format!("AC {}", row.ac))
                                                .small()
                                                .color(theme::muted()),
                                        );
                                    }
                                    if ui
                                        .small_button(format!(
                                            "{} {}/{}",
                                            if v5 { "Health" } else { "HP" },
                                            row.hp,
                                            row.max_hp
                                        ))
                                        .on_hover_text("Apply damage or healing")
                                        .clicked()
                                    {
                                        self.combat_ui.hp_edit = Some(row.id.clone());
                                        self.combat_ui.hp_amount.clear();
                                    }
                                    ui.menu_button("Cnd", |ui| {
                                        ui.label(format!("Conditions for {}", row.name));
                                        egui::ScrollArea::vertical().max_height(320.0).show(
                                            ui,
                                            |ui| {
                                                for (id, name) in conditions_for(system) {
                                                    let mut on =
                                                        row.conditions.iter().any(|c| c == id);
                                                    if ui.checkbox(&mut on, *name).changed() {
                                                        toggle_condition(&mut row.conditions, id);
                                                        dirty = true;
                                                    }
                                                }
                                            },
                                        );
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.combat_ui.custom_condition,
                                                )
                                                .hint_text("Custom condition")
                                                .desired_width(120.0),
                                            );
                                            if ui.button("Add").clicked()
                                                && !self
                                                    .combat_ui
                                                    .custom_condition
                                                    .trim()
                                                    .is_empty()
                                            {
                                                let id = self
                                                    .combat_ui
                                                    .custom_condition
                                                    .trim()
                                                    .to_lowercase()
                                                    .replace(' ', "-");
                                                if !row.conditions.contains(&id) {
                                                    row.conditions.push(id);
                                                    dirty = true;
                                                }
                                                self.combat_ui.custom_condition.clear();
                                            }
                                        });
                                    })
                                    .response
                                    .on_hover_text("Conditions");
                                    ui.menu_button("…", |ui| {
                                        if started && ui.button("Set as current turn").clicked() {
                                            // Applied below through the active id marker.
                                            self.combat_ui.viewed = Some(row.id.clone());
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(
                                                    egui::Id::unique("combat-set-turn"),
                                                    row.id.clone(),
                                                )
                                            });
                                            ui.close();
                                        }
                                        if let Some(path) = source_path(row) {
                                            if campaign.files.iter().any(|f| f == path)
                                                && ui.button("Open sheet").clicked()
                                            {
                                                open_sheet = Some(path.to_string());
                                                ui.close();
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label("Name");
                                            dirty |=
                                                ui.text_edit_singleline(&mut row.name).changed();
                                        });
                                        ui.horizontal(|ui| {
                                            dirty |= ui
                                                .add(
                                                    egui::DragValue::new(&mut row.hp)
                                                        .range(0..=100_000)
                                                        .prefix("Current "),
                                                )
                                                .changed();
                                            dirty |= ui
                                                .add(
                                                    egui::DragValue::new(&mut row.max_hp)
                                                        .range(0..=100_000)
                                                        .prefix("Max "),
                                                )
                                                .changed();
                                        });
                                        if !v5 {
                                            dirty |= ui
                                                .add(
                                                    egui::DragValue::new(&mut row.ac)
                                                        .range(0..=100)
                                                        .prefix("AC "),
                                                )
                                                .changed();
                                        }
                                        ui.separator();
                                        if ui.button("Remove from combat").clicked() {
                                            self.combat_ui.confirm_remove = Some(row.id.clone());
                                            ui.close();
                                        }
                                    });
                                });
                                if v5 {
                                    ui.horizontal_wrapped(|ui| {
                                        let max = row.max_willpower.unwrap_or(4);
                                        let mut wp = row.willpower.unwrap_or(max);
                                        let mut hunger = row.hunger.unwrap_or(0);
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut wp)
                                                    .range(0..=max.max(0))
                                                    .prefix("WP "),
                                            )
                                            .changed()
                                        {
                                            row.willpower = Some(wp);
                                            dirty = true;
                                        }
                                        ui.small(format!("/ {max}"));
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut hunger)
                                                    .range(0..=5)
                                                    .prefix("Hunger "),
                                            )
                                            .changed()
                                        {
                                            row.hunger = Some(hunger);
                                            dirty = true;
                                        }
                                    });
                                }
                                let fraction = if row.max_hp > 0 {
                                    (row.hp as f32 / row.max_hp as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                ui.add(egui::ProgressBar::new(fraction).desired_height(3.0).fill(
                                    if fraction > 0.5 {
                                        theme::moss()
                                    } else {
                                        theme::blood()
                                    },
                                ));
                                if condition.is_some() || !row.conditions.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(condition) = &condition {
                                            ui.colored_label(
                                                theme::blood(),
                                                egui::RichText::new(condition_label(
                                                    system, condition,
                                                ))
                                                .small(),
                                            );
                                        }
                                        let mut remove = None;
                                        for id in &row.conditions {
                                            if ui
                                                .small_button(condition_label(system, id))
                                                .on_hover_text("Remove condition")
                                                .clicked()
                                            {
                                                remove = Some(id.clone());
                                            }
                                        }
                                        if let Some(id) = remove {
                                            row.conditions.retain(|c| c != &id);
                                            dirty = true;
                                        }
                                    });
                                }
                            });
                        if active || viewed {
                            theme::paint_selected_rail(
                                ui.painter(),
                                painted.response.rect,
                                theme::selected_accent(),
                            );
                        }
                    });
                }

                if let Some(id) = ui
                    .ctx()
                    .data_mut(|d| d.remove_temp::<String>(egui::Id::unique("combat-set-turn")))
                {
                    campaign.combat.active_id = Some(id);
                    dirty = true;
                }

                ui.add_space(4.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if !campaign.combat.combatants.is_empty()
                        && ui.button("Add all players").clicked()
                    {
                        actions.push(CombatAction::AddParty);
                    }
                    if let Some(map) = self.map_data.as_ref() {
                        if map.kind.is_battle()
                            && !map.tokens.is_empty()
                            && ui.button("Add map tokens").clicked()
                        {
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(egui::Id::unique("combat-add-map"), true)
                            });
                        }
                    }
                });

                if !encounters.is_empty() && !campaign.combat.combatants.is_empty() {
                    ui.label(egui::RichText::new("Encounters in this note").color(theme::gold()));
                    for (i, encounter) in encounters.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(&encounter.title);
                            if ui.small_button("Add to initiative").clicked() {
                                actions.push(CombatAction::AddEncounter(i));
                            }
                        });
                    }
                }

                egui::CollapsingHeader::new("Add from campaign")
                    .id_salt("combat-add-campaign")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.combat_ui.query)
                                .hint_text("Filter creatures…")
                                .desired_width(f32::INFINITY),
                        );
                        let q = self.combat_ui.query.trim().to_lowercase();
                        egui::ScrollArea::vertical()
                            .id_salt("combat-campaign-list")
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for (title, list) in [
                                    ("Bestiary", &campaign.bestiary),
                                    ("NPCs", &campaign.npcs),
                                    ("Party", &campaign.party),
                                ] {
                                    let filtered: Vec<_> = list
                                        .iter()
                                        .filter(|c| {
                                            q.is_empty() || c.name.to_lowercase().contains(&q)
                                        })
                                        .collect();
                                    if filtered.is_empty() {
                                        continue;
                                    }
                                    ui.label(
                                        egui::RichText::new(title).small().color(theme::muted()),
                                    );
                                    for c in filtered {
                                        if ui
                                            .add(
                                                egui::Button::new(format!("+ {}", c.name))
                                                    .frame(false)
                                                    .truncate(),
                                            )
                                            .clicked()
                                        {
                                            actions.push(CombatAction::AddCharacter(
                                                c.relative_path.clone(),
                                            ));
                                        }
                                    }
                                }
                            });
                    });

                egui::CollapsingHeader::new("Add from SRD")
                    .id_salt("combat-add-srd")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.combat_ui.srd_query)
                                .hint_text("Filter SRD monsters…")
                                .desired_width(f32::INFINITY),
                        );
                        if self.combat_ui.srd.is_none() {
                            let mut list =
                                tableside_core::paths::find_srd_dir().map(|d| srd_monsters(&d)).unwrap_or_default();
                            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                            self.combat_ui.srd = Some(list);
                        }
                        let q = self.combat_ui.srd_query.trim().to_lowercase();
                        egui::ScrollArea::vertical()
                            .id_salt("combat-srd-list")
                            .max_height(220.0)
                            .show(ui, |ui| {
                                let list = self.combat_ui.srd.as_deref().unwrap_or(&[]);
                                if list.is_empty() {
                                    ui.label("The bundled SRD pack was not found.");
                                }
                                for c in list
                                    .iter()
                                    .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                                    .take(80)
                                {
                                    if ui
                                        .add(
                                            egui::Button::new(format!("+ {}", c.name))
                                                .frame(false)
                                                .truncate(),
                                        )
                                        .clicked()
                                    {
                                        actions.push(CombatAction::AddSrd(Box::new(c.clone())));
                                    }
                                }
                            });
                    });

                egui::CollapsingHeader::new("Add custom combatant")
                    .id_salt("combat-add-custom")
                    .default_open(false)
                    .show(ui, |ui| {
                        let m = &mut self.combat_ui.manual;
                        ui.add(
                            egui::TextEdit::singleline(&mut m.name)
                                .hint_text("Name")
                                .desired_width(f32::INFINITY),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.add(egui::DragValue::new(&mut m.initiative).prefix("Init "));
                            ui.add(
                                egui::DragValue::new(&mut m.hp)
                                    .range(0..=100_000)
                                    .prefix(if v5 { "Health " } else { "HP " }),
                            );
                            if !v5 {
                                ui.add(
                                    egui::DragValue::new(&mut m.ac).range(0..=100).prefix("AC "),
                                );
                            }
                        });
                        if v5 {
                            let mut wp = m.willpower.unwrap_or(4);
                            let mut hunger = m.hunger.unwrap_or(1);
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(&mut wp).range(0..=20).prefix("WP "));
                                ui.add(
                                    egui::DragValue::new(&mut hunger)
                                        .range(0..=5)
                                        .prefix("Hunger "),
                                );
                            });
                            m.willpower = Some(wp);
                            m.hunger = Some(hunger);
                        }
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut m.kind, CombatantKind::Pc, "Player");
                            ui.selectable_value(&mut m.kind, CombatantKind::Npc, "NPC");
                            ui.selectable_value(&mut m.kind, CombatantKind::Monster, "Monster");
                        });
                        if ui
                            .add_enabled(
                                !m.name.trim().is_empty(),
                                egui::Button::new("Add combatant"),
                            )
                            .clicked()
                        {
                            actions.push(CombatAction::AddManual);
                        }
                    });

                // Details of the selected combatant, or the one whose turn it is.
                let viewed = self
                    .combat_ui
                    .viewed
                    .as_ref()
                    .and_then(|id| campaign.combat.combatants.iter().find(|c| &c.id == id))
                    .or_else(|| {
                        active_id
                            .as_ref()
                            .and_then(|id| campaign.combat.combatants.iter().find(|c| &c.id == id))
                    })
                    .or_else(|| campaign.combat.combatants.first())
                    .cloned();
                if let Some(viewed) = viewed {
                    ui.separator();
                    let block = viewed.stat_block.clone().or_else(|| {
                        source_path(&viewed)
                            .and_then(|p| read_note(&campaign.folder, p).ok())
                            .map(|text| {
                                tableside_core::combat_sheet::statblock_from_markdown(
                                    &text,
                                    &viewed.name,
                                )
                            })
                    });
                    ui.label(
                        egui::RichText::new(&viewed.name)
                            .family(theme::display())
                            .size(17.0)
                            .color(theme::gold()),
                    );
                    if let Some(block) = block {
                        let mode = self.combat_ui.dice_mode;
                        let summary: Vec<String> = ["size", "type", "alignment", "cr"]
                            .iter()
                            .filter_map(|k| {
                                block.get(*k).and_then(|v| {
                                    let s = v
                                        .as_str()
                                        .map(str::to_string)
                                        .unwrap_or_else(|| v.to_string());
                                    (!s.is_empty() && s != "null").then(|| {
                                        if *k == "cr" {
                                            format!("CR {s}")
                                        } else {
                                            s
                                        }
                                    })
                                })
                            })
                            .collect();
                        if !summary.is_empty() {
                            ui.label(
                                egui::RichText::new(summary.join(" · "))
                                    .small()
                                    .color(theme::muted()),
                            );
                        }
                        if let Some(speed) = block.get("speed").and_then(|v| v.as_str()) {
                            ui.small(format!("Speed {speed}"));
                        }
                        let scores = ability_scores(&block);
                        if !scores.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for (name, score) in scores {
                                    let bonus = ability_mod(score);
                                    if ui
                                        .small_button(format!("{name} {score} ({bonus:+})"))
                                        .on_hover_text(format!("Roll {name} check"))
                                        .clicked()
                                    {
                                        sheet_roll = Some((
                                            d20_expr(bonus),
                                            mode,
                                            format!("{} · {name}", viewed.name),
                                        ));
                                    }
                                }
                            });
                        }
                        ui.label(egui::RichText::new("Saves").small().color(theme::muted()));
                        ui.horizontal_wrapped(|ui| {
                            let mut saves: Vec<(String, i32)> =
                                tableside_core::combat_sheet::saving_throws(&block)
                                    .into_iter()
                                    .map(|(name, bonus)| (name.to_string(), bonus))
                                    .collect();
                            if let Some(text) = block.get("saves").and_then(|v| v.as_str()) {
                                for (name, bonus) in parse_mods(text) {
                                    let lower = name.to_lowercase();
                                    if !matches!(
                                        lower.as_str(),
                                        "str"
                                            | "dex"
                                            | "con"
                                            | "int"
                                            | "wis"
                                            | "cha"
                                            | "strength"
                                            | "dexterity"
                                            | "constitution"
                                            | "intelligence"
                                            | "wisdom"
                                            | "charisma"
                                    ) {
                                        saves.push((name, bonus));
                                    }
                                }
                            }
                            for (name, bonus) in saves {
                                if ui
                                    .small_button(format!("{name} {bonus:+}"))
                                    .on_hover_text(format!("Roll {name} save"))
                                    .clicked()
                                {
                                    sheet_roll = Some((
                                        d20_expr(bonus),
                                        mode,
                                        format!("{} · {name} save", viewed.name),
                                    ));
                                }
                            }
                        });
                        if let Some(text) = block.get("skills").and_then(|v| v.as_str()) {
                            let mods = parse_mods(text);
                            if !mods.is_empty() {
                                ui.label(
                                    egui::RichText::new("Skills").small().color(theme::muted()),
                                );
                                ui.horizontal_wrapped(|ui| {
                                    for (name, bonus) in mods {
                                        if ui
                                            .small_button(format!("{name} {bonus:+}"))
                                            .clicked()
                                        {
                                            sheet_roll = Some((
                                                d20_expr(bonus),
                                                mode,
                                                format!("{} · {name}", viewed.name),
                                            ));
                                        }
                                    }
                                });
                            }
                        }
                        for (key, title) in [
                            ("traits", "Traits"),
                            ("actions", "Actions"),
                            ("bonusActions", "Bonus actions"),
                            ("reactions", "Reactions"),
                            ("legendary", "Legendary actions"),
                        ] {
                            let Some(items) = block.get(key).and_then(|v| v.as_array()) else {
                                continue;
                            };
                            if items.is_empty() {
                                continue;
                            }
                            ui.add_space(3.0);
                            ui.label(egui::RichText::new(title).color(theme::gold()));
                            for item in items {
                                let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                                let desc = item.get("desc").and_then(|v| v.as_str()).unwrap_or("");
                                ui.label(egui::RichText::new(name).family(theme::bold()));
                                if !desc.is_empty() {
                                    ui.label(egui::RichText::new(desc).small());
                                }
                                let rolls = extract_rolls(desc);
                                if !rolls.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for r in rolls {
                                            if ui
                                                .small_button(format!("{} {}", r.label, r.expr))
                                                .clicked()
                                            {
                                                sheet_roll = Some((
                                                    r.expr.clone(),
                                                    if r.label == "To hit" {
                                                        mode
                                                    } else {
                                                        DiceMode::Normal
                                                    },
                                                    format!(
                                                        "{} · {name} · {}",
                                                        viewed.name, r.label
                                                    ),
                                                ));
                                            }
                                            if r.is_damage()
                                                && ui
                                                    .small_button("Crit")
                                                    .on_hover_text("Roll critical damage")
                                                    .clicked()
                                            {
                                                sheet_roll = Some((
                                                    r.expr.clone(),
                                                    DiceMode::Crit,
                                                    format!(
                                                        "{} · {name} · Critical {}",
                                                        viewed.name, r.label
                                                    ),
                                                ));
                                            }
                                        }
                                    });
                                }
                            }
                        }
                    }
                    if let Some(row) = campaign
                        .combat
                        .combatants
                        .iter_mut()
                        .find(|c| c.id == viewed.id)
                    {
                        let mut notes = row.notes.clone().unwrap_or_default();
                        ui.add_space(3.0);
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut notes)
                                    .id_salt(("combat-notes", &row.id))
                                    .hint_text("Combat notes")
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            row.notes = (!notes.is_empty()).then_some(notes);
                            dirty = true;
                        }
                    }
                }
            });

        let ctx = ui.ctx().clone();
        dirty |= self.draw_combat_dialogs(&ctx, &mut actions);

        if dirty {
            self.persist_combat();
        }
        for action in actions {
            self.apply_combat_action(action);
        }
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("combat-add-map")))
            .unwrap_or(false)
        {
            let ids: Vec<String> = self
                .map_data
                .as_ref()
                .map(|m| m.tokens.iter().map(|t| t.id.clone()).collect())
                .unwrap_or_default();
            self.add_tokens_to_combat(&ids);
        }
        if let Some((expr, mode, source)) = sheet_roll {
            self.roll_with(&expr, mode, &source, true);
        }
        if let Some(path) = open_sheet {
            self.open_file(&path);
        }
    }

    fn draw_combat_dialogs(
        &mut self,
        ctx: &egui::Context,
        actions: &mut Vec<CombatAction>,
    ) -> bool {
        let mut dirty = false;
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            self.combat_ui.hp_edit = None;
            self.combat_ui.init_edit = None;
            self.combat_ui.confirm_end = false;
            self.combat_ui.confirm_remove = None;
        }

        if let Some(id) = self.combat_ui.hp_edit.clone() {
            let mut close = false;
            if let Some(row) = self
                .campaign
                .as_mut()
                .and_then(|c| c.combat.combatants.iter_mut().find(|c| c.id == id))
            {
                egui::Window::new("Damage or healing")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(&row.name).family(theme::bold()));
                        ui.label(format!("HP {}/{}", row.hp, row.max_hp));
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.combat_ui.hp_amount)
                                .hint_text("Amount"),
                        );
                        if !input.has_focus() && self.combat_ui.hp_amount.is_empty() {
                            input.request_focus();
                        }
                        let amount = self.combat_ui.hp_amount.trim().parse::<i32>().unwrap_or(0);
                        let (enter, shift) =
                            ui.input(|i| (i.key_pressed(egui::Key::Enter), i.modifiers.shift));
                        ui.horizontal(|ui| {
                            let damage = ui
                                .add_enabled(amount > 0, egui::Button::new("Damage"))
                                .clicked();
                            let heal = ui
                                .add_enabled(amount > 0, egui::Button::new("Heal"))
                                .clicked();
                            if amount > 0 && (damage || heal || enter) {
                                if heal || (enter && shift) {
                                    row.heal(amount);
                                } else {
                                    row.damage(amount);
                                }
                                dirty = true;
                                close = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
            } else {
                close = true;
            }
            if close {
                self.combat_ui.hp_edit = None;
            }
        }

        if let Some(id) = self.combat_ui.init_edit.clone() {
            let mut close = false;
            if let Some(row) = self
                .campaign
                .as_mut()
                .and_then(|c| c.combat.combatants.iter_mut().find(|c| c.id == id))
            {
                egui::Window::new("Initiative")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .show(ctx, |ui| {
                        ui.label(egui::RichText::new(&row.name).family(theme::bold()));
                        ui.horizontal(|ui| {
                            if ui.button("−").clicked() {
                                row.initiative = row.initiative.saturating_sub(1);
                                dirty = true;
                            }
                            dirty |= ui.add(egui::DragValue::new(&mut row.initiative)).changed();
                            if ui.button("+").clicked() {
                                row.initiative = row.initiative.saturating_add(1);
                                dirty = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Bonus");
                            let mut bonus = row.initiative_bonus();
                            if ui
                                .add(egui::DragValue::new(&mut bonus).range(-100..=100))
                                .changed()
                            {
                                row.set_initiative_bonus(bonus);
                                dirty = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            let bonus = row.initiative_bonus();
                            let label = if bonus == 0 {
                                "Roll 1d20".to_string()
                            } else {
                                format!("Roll 1d20{bonus:+}")
                            };
                            if ui.button(label).clicked() {
                                actions.push(CombatAction::Roll(vec![row.id.clone()]));
                            }
                            if ui.button("Done").clicked() {
                                close = true;
                            }
                        });
                    });
            } else {
                close = true;
            }
            if close {
                self.combat_ui.init_edit = None;
            }
        }

        if self.combat_ui.confirm_end {
            egui::Window::new("End combat?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("This removes everyone from the initiative tracker.");
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.combat_ui.confirm_end = false;
                        }
                        if ui.button("End combat").clicked() {
                            if let Some(c) = self.campaign.as_mut() {
                                c.combat = Default::default();
                            }
                            self.combat_ui.confirm_end = false;
                            self.combat_ui.viewed = None;
                            dirty = true;
                        }
                    });
                });
        }

        if let Some(id) = self.combat_ui.confirm_remove.clone() {
            let name = self
                .campaign
                .as_ref()
                .and_then(|c| c.combat.combatants.iter().find(|c| c.id == id))
                .map(|c| c.name.clone())
                .unwrap_or_default();
            egui::Window::new("Remove combatant?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(format!("Remove {name} from the initiative tracker?"));
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.combat_ui.confirm_remove = None;
                        }
                        if ui.button("Remove").clicked() {
                            actions.push(CombatAction::Remove(id.clone()));
                            self.combat_ui.confirm_remove = None;
                        }
                    });
                });
        }
        dirty
    }
}

fn campaign_condition(row: &Combatant, system: SystemId) -> Option<String> {
    if row.hp <= 0 {
        return Some(
            match (row.kind, system) {
                (CombatantKind::Pc, SystemId::Pf2e) => "Dying",
                (CombatantKind::Pc, _) => "Unconscious",
                _ => "Dead",
            }
            .into(),
        );
    }
    if row.kind != CombatantKind::Pc && row.max_hp > 0 && row.hp * 2 < row.max_hp {
        return match system {
            SystemId::Dnd5e => Some("Bloodied".into()),
            SystemId::Pf2e => Some("Wounded".into()),
            SystemId::V5 => None,
        };
    }
    None
}

#[cfg(test)]
mod dice_sound_tests {
    use super::*;

    #[test]
    fn dice_sound_preference_is_persisted_independently() {
        let dir = std::env::temp_dir().join(format!(
            "tableside-dice-sound-{}-{}",
            std::process::id(),
            now_ms()
        ));
        fs::create_dir_all(&dir).unwrap();
        let settings = tableside_core::settings::app_settings(&dir);
        assert!(dice_sound_enabled(&settings));
        tableside_core::settings::save_setting(&dir, "diceCheckSound", serde_json::json!(false))
            .unwrap();
        tableside_core::settings::save_setting(
            &dir,
            "showDiceToPlayers",
            serde_json::json!(true),
        )
        .unwrap();
        let settings = tableside_core::settings::app_settings(&dir);
        assert!(!dice_sound_enabled(&settings));
        assert_eq!(settings["showDiceToPlayers"], serde_json::json!(true));
        tableside_core::settings::save_setting(&dir, "diceCheckSound", serde_json::json!(true))
            .unwrap();
        assert!(dice_sound_enabled(&tableside_core::settings::app_settings(
            &dir
        )));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dice_tray_keeps_four_previous_rolls() {
        assert_eq!(DICE_TRAY_HISTORY, 4);
    }

    #[test]
    fn dice_panel_reserves_room_for_the_tray() {
        assert_eq!(dice_tray_reserved_height(false, false), 328.0);
        assert_eq!(dice_tray_reserved_height(true, false), 358.0);
        assert_eq!(dice_tray_reserved_height(true, true), 380.0);
    }
}
