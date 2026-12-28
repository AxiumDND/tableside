use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum RollMode {
    #[default]
    Normal,
    Advantage,
    Disadvantage,
}

#[derive(Clone)]
struct DoomSettings {
    dc: i32,
    modifier: i32,
    mode: RollMode,
    open: bool,
}

impl Default for DoomSettings {
    fn default() -> Self {
        Self {
            dc: 15,
            modifier: 0,
            mode: RollMode::Normal,
            open: false,
        }
    }
}

fn settings_id() -> egui::Id {
    egui::Id::unique("box-of-doom-settings")
}

fn resolve(dc: i32, modifier: i32, first: i32, second: Option<i32>, mode: RollMode) -> (i32, i32, bool) {
    let d20 = match (mode, second) {
        (RollMode::Advantage, Some(second)) => first.max(second),
        (RollMode::Disadvantage, Some(second)) => first.min(second),
        _ => first,
    };
    let total = d20 + modifier;
    (d20, total, d20 == 20 || (d20 != 1 && total >= dc))
}

impl DmApp {
    pub(super) fn open_box_of_doom(&mut self, ctx: &egui::Context) {
        ctx.data_mut(|d| {
            let mut settings = d
                .get_temp::<DoomSettings>(settings_id())
                .unwrap_or_default();
            settings.open = true;
            d.insert_temp(settings_id(), settings);
        });
    }

    pub(super) fn draw_box_of_doom_window(&mut self, ctx: &egui::Context) {
        let mut settings = ctx
            .data(|d| d.get_temp::<DoomSettings>(settings_id()))
            .unwrap_or_default();
        if !settings.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Box of Doom")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(320.0)
            .default_pos(ctx.content_rect().center() - egui::vec2(160.0, 100.0))
            .show(ctx, |ui| self.box_of_doom_controls(ui, &mut settings));
        settings.open = open;
        ctx.data_mut(|d| d.insert_temp(settings_id(), settings));
    }

    pub(super) fn box_of_doom_panel(&mut self, ui: &mut egui::Ui) {
        let mut settings = ui
            .ctx()
            .data(|d| d.get_temp::<DoomSettings>(settings_id()))
            .unwrap_or_default();
        self.box_of_doom_controls(ui, &mut settings);
        ui.ctx()
            .data_mut(|d| d.insert_temp(settings_id(), settings));
    }

    fn box_of_doom_controls(&mut self, ui: &mut egui::Ui, settings: &mut DoomSettings) {
        let current = self.player.lock().box_of_doom.clone();
        let rolled = current.as_ref().is_some_and(|d| d.d20.is_some());
        let mut changed = false;
        ui.add_enabled_ui(!rolled, |ui| {
            ui.horizontal(|ui| {
                ui.label("DC");
                changed |= ui
                    .add(egui::DragValue::new(&mut settings.dc).range(1..=40))
                    .changed();
                ui.label("Modifier");
                changed |= ui
                    .add(egui::DragValue::new(&mut settings.modifier).range(-20..=20))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut settings.mode, RollMode::Normal, "Normal");
                ui.selectable_value(&mut settings.mode, RollMode::Advantage, "Advantage");
                ui.selectable_value(
                    &mut settings.mode,
                    RollMode::Disadvantage,
                    "Disadvantage",
                );
            });
        });
        if changed && current.is_some() {
            let mut player = self.player.lock();
            if let Some(doom) = player.box_of_doom.as_mut() {
                doom.dc = settings.dc;
                doom.modifier = settings.modifier;
            }
            self.host.set_player_state(player.clone());
        }

        let mut sound = super::combat_panel::dice_sound_enabled(&self.console.prefs)
            && self.console.prefs["boxOfDoomSound"].as_bool().unwrap_or(true);
        if ui.checkbox(&mut sound, "Play sound on Roll").changed() {
            self.set_dice_sound(sound);
        }

        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(current.is_none(), egui::Button::new("Show"))
                .clicked()
            {
                {
                    let mut player = self.player.lock();
                    player.box_of_doom = Some(PlayerBoxOfDoom {
                        dc: settings.dc,
                        modifier: settings.modifier,
                        d20: None,
                        total: None,
                        success: None,
                        label: "Box of Doom".into(),
                        started_at: now_ms(),
                        second_d20: None,
                    });
                }
                self.host.set_player_state(self.player.lock().clone());
                self.show_tv = true;
            }
            let waiting = current.as_ref().is_some_and(|d| d.d20.is_none());
            if ui
                .add_enabled(waiting, egui::Button::new("Roll"))
                .clicked()
            {
                let first = rand::random_range(1..=20);
                let second = (settings.mode != RollMode::Normal)
                    .then(|| rand::random_range(1..=20));
                let (d20, total, success) =
                    resolve(settings.dc, settings.modifier, first, second, settings.mode);
                {
                    let mut player = self.player.lock();
                    if let Some(doom) = player.box_of_doom.as_mut() {
                        doom.dc = settings.dc;
                        doom.modifier = settings.modifier;
                        doom.d20 = Some(d20);
                        doom.total = Some(total);
                        doom.success = Some(success);
                        doom.started_at = now_ms();
                        doom.second_d20 = second.map(|s| if d20 == first { s } else { first });
                    }
                }
                self.host.set_player_state(self.player.lock().clone());
                let rolls = second
                    .map(|s| format!("{first}, {s}"))
                    .unwrap_or_else(|| first.to_string());
                self.dice_log.push(format!(
                    "Dice check DC {}: [{rolls}] {:+} = {total} — {}",
                    settings.dc,
                    settings.modifier,
                    if success { "success" } else { "failure" }
                ));
                if sound {
                    self.trigger_sfx(
                        display::dice_sound(if second.is_some() { 2 } else { 1 }),
                        false,
                    );
                }
            }
            if ui
                .add_enabled(current.is_some(), egui::Button::new("Clear Box of Doom"))
                .clicked()
            {
                self.player.lock().box_of_doom = None;
                self.host.set_player_state(self.player.lock().clone());
            }
        });
        if let Some(doom) = self.player.lock().box_of_doom.as_ref() {
            if let (Some(d20), Some(total)) = (doom.d20, doom.total) {
                let rolls = doom
                    .second_d20
                    .map(|other| format!("{d20} / {other} → {d20}"))
                    .unwrap_or_else(|| d20.to_string());
                ui.label(format!(
                    "{rolls} {:+} = {total} vs DC {} — {}",
                    doom.modifier,
                    doom.dc,
                    if doom.success == Some(true) {
                        "success"
                    } else {
                        "failure"
                    }
                ));
            }
        }
        ui.label(
            egui::RichText::new("Natural 20 always succeeds; natural 1 always fails.")
                .small()
                .color(theme::muted()),
        );
    }

    pub(super) fn show_waiting_hourglass(&mut self, duration_ms: i64) {
        {
            let mut player = self.player.lock();
            player.hourglass = Some(PlayerHourglass {
                duration_ms,
                remaining_ms: duration_ms,
                running: false,
            });
        }
        self.hourglass_until = None;
        self.host.set_player_state(self.player.lock().clone());
        self.show_tv = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_of_doom_applies_advantage_modifiers_and_natural_results() {
        assert_eq!(resolve(15, 3, 8, Some(14), RollMode::Advantage), (14, 17, true));
        assert_eq!(resolve(15, 3, 8, Some(14), RollMode::Disadvantage), (8, 11, false));
        assert_eq!(resolve(30, 0, 20, None, RollMode::Normal), (20, 20, true));
        assert_eq!(resolve(1, 20, 1, None, RollMode::Normal), (1, 21, false));
    }
}
