//! Quick links bar and in-world calendar controls.

use std::time::{Duration, Instant};

use super::*;
use tableside_core::calendar::{self, CalendarType, CampaignCalendar, QuickCondition};
use tableside_core::quick_links::{self as data};

#[derive(Default)]
pub(super) struct QuickState {
    folder: Option<PathBuf>,
    initialized: bool,
    refreshed: Option<Instant>,
    pub(in crate::app) calendar_path: String,
    pub(in crate::app) calendar: Option<CampaignCalendar>,
    pub(in crate::app) npc_query: String,
    pub(in crate::app) condition_query: String,
    pub(in crate::app) skill_query: String,
    pub(in crate::app) picked_condition: Option<String>,
    pub(in crate::app) picked_skill: Option<String>,
    pub(super) settings: Option<CalendarDraft>,
    pub(in crate::app) dice_open: bool,
    pub(in crate::app) timer_open: bool,
    timer_minutes: u32,
}

impl QuickState {
    pub(super) fn remap_path(&mut self, from: &str, to: &str) {
        if self.calendar_path == from {
            self.calendar_path = to.to_string();
        }
        if let Some(draft) = self.settings.as_mut() {
            if draft.path == from {
                draft.path = to.to_string();
            }
        }
    }
}

pub(super) struct CalendarDraft {
    folder: PathBuf,
    path: String,
    calendar: CampaignCalendar,
    weekdays: String,
    error: String,
}

#[derive(Clone, Copy)]
enum Shift {
    Hours(i64),
    Days(i64),
    Morning,
}

enum Change {
    Shift(Shift),
    Save(CampaignCalendar),
}

fn same_path(a: &str, b: &str) -> bool {
    let a = a.replace('\\', "/");
    let b = b.replace('\\', "/");
    if cfg!(windows) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

impl DmApp {
    fn quick_calendar_path(&self) -> String {
        self.campaign
            .as_ref()
            .map(|c| calendar::preferred_note_path(&data::campaign_notes(c)))
            .unwrap_or_else(|| calendar::CALENDAR_NOTE_PATH.to_string())
    }

    fn is_open_note(&self, path: &str) -> bool {
        self.open_path
            .as_deref()
            .is_some_and(|open| same_path(open, path))
    }

    fn refresh_quick_calendar(&mut self) {
        let folder = self.campaign.as_ref().map(|c| c.folder.clone());
        if self.quick.folder != folder {
            self.quick.folder = folder;
            self.quick.settings = None;
            self.quick.npc_query.clear();
        }
        let path = self.quick_calendar_path();
        self.quick.calendar = self.campaign.as_ref().and_then(|c| {
            if self.note_dirty && self.is_open_note(&path) {
                calendar::parse_note(&self.note_text)
            } else {
                read_note(&c.folder, &path)
                    .ok()
                    .and_then(|text| calendar::parse_note(&text))
            }
        });
        self.quick.calendar_path = path;
        self.quick.refreshed = Some(Instant::now());
        self.quick.initialized = true;
    }

    pub(super) fn sync_quick_calendar(&mut self, ctx: &egui::Context) {
        let folder = self.campaign.as_ref().map(|c| &c.folder);
        let stale = !self.quick.initialized
            || self.quick.folder.as_ref() != folder
            || self
                .quick
                .refreshed
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(500));
        if stale {
            self.refresh_quick_calendar();
        }
        let show = self.console.prefs["showCalendarLightToPlayers"]
            .as_bool()
            .unwrap_or(false);
        let mark = if show {
            self.quick
                .calendar
                .as_ref()
                .map(|c| calendar::player_mark(&c.definition, c.now))
        } else {
            None
        };
        let mut player = self.player.lock();
        if player.calendar_mark != mark {
            player.calendar_mark = mark;
            self.host.set_player_state(player.clone());
            ctx.request_repaint_of(egui::ViewportId::from_hash_of("tableside-tv"));
        }
    }

    pub(in crate::app) fn publish_quick_calendar(&mut self, ctx: &egui::Context) {
        self.refresh_quick_calendar();
        self.sync_quick_calendar(ctx);
    }

    pub(in crate::app) fn set_calendar_pref(&mut self, ctx: &egui::Context, key: &str, value: bool) {
        self.set_pref(key, serde_json::json!(value));
        self.publish_quick_calendar(ctx);
    }

    pub(in crate::app) fn shift_calendar_days(&mut self, days: i64) -> Result<(), String> {
        let path = self.quick.calendar_path.clone();
        self.change_calendar(&path, Change::Shift(Shift::Days(days)))
    }

    pub(in crate::app) fn shift_calendar_hours(&mut self, hours: i64) -> Result<(), String> {
        let path = self.quick.calendar_path.clone();
        self.change_calendar(&path, Change::Shift(Shift::Hours(hours)))
    }

    pub(in crate::app) fn shift_calendar_morning(&mut self) -> Result<(), String> {
        let path = self.quick.calendar_path.clone();
        self.change_calendar(&path, Change::Shift(Shift::Morning))
    }

    fn change_calendar(&mut self, path: &str, change: Change) -> Result<(), String> {
        let folder = self
            .campaign
            .as_ref()
            .map(|c| c.folder.clone())
            .ok_or_else(|| "Open a campaign to set its calendar.".to_string())?;
        let is_open = self.is_open_note(path);
        if is_open && self.note_dirty && !self.preserve_unsaved() {
            return Err("Could not save the open note. Save it before continuing.".into());
        }
        let full = tableside_core::files::checked_path(&folder, path).map_err(|e| e.to_string())?;
        let existing = match fs::read_to_string(&full) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("Could not read {path}: {e}")),
        };
        let next = match change {
            Change::Shift(shift) => {
                let text = existing
                    .as_deref()
                    .ok_or_else(|| format!("Could not read {path}."))?;
                let current = calendar::parse_note(text)
                    .ok_or_else(|| format!("{path} no longer contains a calendar."))?;
                let d = &current.definition;
                let now = match shift {
                    Shift::Hours(n) => calendar::add_hours(d, current.now, n),
                    Shift::Days(n) => calendar::add_days(d, current.now, n),
                    Shift::Morning => calendar::next_morning(d, current.now),
                };
                calendar::write_into_note(text, d, now)
            }
            Change::Save(saved) => {
                let base = existing
                    .clone()
                    .unwrap_or_else(|| calendar::note_template(&saved.definition, saved.now));
                calendar::write_into_note(&base, &saved.definition, saved.now)
            }
        };
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Could not write {path}: {e}"))?;
        }
        write_note(&folder, path, &next).map_err(|e| format!("Could not write {path}: {e}"))?;
        if is_open {
            self.note_text = next;
            // Undo history refers to the previous calendar and must not restore it.
            self.editor = note_editor::EditorState::default();
            self.record_note_disk();
        }
        if existing.is_none() {
            self.reload_campaign();
        } else {
            self.console.search_cache = None;
        }
        self.refresh_quick_calendar();
        Ok(())
    }

    pub(in crate::app) fn quick_open_note(&mut self, path: &str) {
        if self.is_open_note(path) {
            self.show_web = false;
            return;
        }
        if !self.preserve_unsaved() {
            return;
        }
        if !self
            .campaign
            .as_ref()
            .is_some_and(|c| c.folder.join(path).is_file())
        {
            self.status = format!("{path} does not exist yet. Save the calendar to create it.");
            return;
        }
        self.show_web = false;
        self.open_file(path);
    }

    pub(in crate::app) fn show_quick_portrait(&mut self, image: &str, title: &str) {
        {
            let mut player = self.player.lock();
            player.image_src = Some(tabledm_file_url(image));
            player.image_title = title.to_string();
            player.map_view = None;
            player.crawl = None;
            player.dice = None;
            player.clear_scenes();
            self.shown_map = None;
            self.host.set_player_state(player.clone());
        }
        self.show_tv = true;
        self.status = format!("Showing {title} to players.");
    }

    pub(in crate::app) fn open_calendar_settings(&mut self) {
        let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            self.status = "Open a campaign to set its calendar.".into();
            return;
        };
        self.refresh_quick_calendar();
        let mut path = self.quick.calendar_path.clone();
        if !folder.join(&path).exists() {
            // Reuse an existing calendar folder with different casing or an alias.
            if let Ok(entries) = fs::read_dir(&folder) {
                if !folder.join("Calendar").is_dir() {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if entry.path().is_dir()
                            && tableside_core::layout::canonical_folder(&name) == "calendar"
                        {
                            path = format!("{name}/Calendar.md");
                            break;
                        }
                    }
                }
            }
        }
        let current = self
            .quick
            .calendar
            .clone()
            .unwrap_or_else(|| calendar::preset(CalendarType::Gregorian));
        self.quick.settings = Some(CalendarDraft {
            folder,
            path,
            weekdays: current.definition.weekdays.join(", "),
            calendar: current,
            error: String::new(),
        });
    }

    pub(in crate::app) fn quick_conditions(&self) -> Vec<QuickCondition> {
        let system = self
            .campaign
            .as_ref()
            .map(|c| c.system)
            .unwrap_or(SystemId::Dnd5e);
        let mut conditions: Vec<QuickCondition> = self
            .lookup
            .iter()
            .filter(|r| r.kind == "condition")
            .map(|r| {
                let desc = match r.data.get("desc") {
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(serde_json::Value::Null) | None => r.summary.clone(),
                    Some(other) => tableside_core::lookup::text(other),
                };
                QuickCondition {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    desc: desc.trim().to_string(),
                }
            })
            .collect();
        if conditions.is_empty() {
            conditions = calendar::quick_data()
                .conditions
                .get(system.as_str())
                .cloned()
                .unwrap_or_default();
        }
        conditions.sort_by_key(|c| c.name.to_lowercase());
        conditions
    }

    pub(in crate::app) fn draw_quick_table_tools(&mut self, ctx: &egui::Context) {
        if self.quick.dice_open {
            let mut open = true;
            egui::Window::new("Dice")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(300.0)
                .show(ctx, |ui| {
                    self.box_of_doom_panel(ui);
                });
            self.quick.dice_open = open;
        }
        self.draw_box_of_doom_window(ctx);
        if self.quick.timer_open {
            if self.quick.timer_minutes == 0 {
                self.quick.timer_minutes = 5;
            }
            let mut open = true;
            egui::Window::new("Timer")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(300.0)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Hourglass 1 min").clicked() {
                            self.start_hourglass(60_000);
                        }
                        if ui.button("Hourglass 5 min").clicked() {
                            self.start_hourglass(300_000);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.quick.timer_minutes)
                                .range(1..=180)
                                .suffix(" min"),
                        );
                        if ui.button("Start timer").clicked() {
                            self.start_hourglass(self.quick.timer_minutes as i64 * 60_000);
                        }
                        if ui.button("Show timer").clicked() {
                            self.show_waiting_hourglass(self.quick.timer_minutes as i64 * 60_000);
                        }
                    });
                    let mut chime = self.console.prefs["hourglassSound"]
                        .as_bool()
                        .unwrap_or(true);
                    if ui.checkbox(&mut chime, "Chime at zero").changed() {
                        self.set_pref("hourglassSound", serde_json::json!(chime));
                    }
                    let glass = self.player.lock().hourglass.clone();
                    if let Some(glass) = glass {
                        let remaining = if glass.running {
                            self.hourglass_until
                                .map(|until| (until - now_ms()).max(0))
                                .unwrap_or(glass.remaining_ms)
                        } else {
                            glass.remaining_ms
                        };
                        let secs = (remaining.max(0) + 999) / 1000;
                        ui.label(format!("{}:{:02}", secs / 60, secs % 60));
                        ui.horizontal(|ui| {
                            let label = if glass.running {
                                "Pause"
                            } else if glass.remaining_ms == glass.duration_ms {
                                "Start"
                            } else {
                                "Resume"
                            };
                            if ui
                                .add_enabled(glass.remaining_ms > 0, egui::Button::new(label))
                                .clicked()
                            {
                                self.toggle_hourglass();
                            }
                            if ui.button("Reset").clicked() {
                                self.show_waiting_hourglass(glass.duration_ms);
                            }
                            if ui.button("Stop hourglass").clicked() {
                                self.hourglass_until = None;
                                self.player.lock().hourglass = None;
                                self.host.set_player_state(self.player.lock().clone());
                            }
                        });
                    }
                });
            self.quick.timer_open = open;
        }
    }

    pub(in crate::app) fn draw_calendar_settings(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.quick.settings.take() else {
            return;
        };
        if self.campaign.as_ref().map(|c| &c.folder) != Some(&draft.folder) {
            return;
        }
        let mut close = false;
        let mut save = false;
        let mut open_note = false;
        let mut bar = self.console.prefs["showQuickBarCalendar"]
            .as_bool()
            .unwrap_or(true);
        let mut players = self.console.prefs["showCalendarLightToPlayers"]
            .as_bool()
            .unwrap_or(false);
        let before = (bar, players);

        let modal = egui::Modal::new(egui::Id::unique("calendar-settings")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.0).clamp(320.0, 580.0));
            theme::heading(ui, "Calendar", 20.0);
            ui.label(
                egui::RichText::new(format!(
                    "Setup lives in {}. The session strip is the live clock. Show sun on TV puts a sunrise, sun, sunset, or moon on the TV.",
                    draft.path
                ))
                .small()
                .color(theme::muted()),
            );
            let live = calendar::normalize(&draft.calendar.definition, draft.calendar.now);
            ui.label(calendar::format(&draft.calendar.definition, live).full_label());
            ui.separator();
            let max_height = (ctx.content_rect().height() - 230.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .show(ui, |ui| {
                    ui.checkbox(&mut bar, "Show calendar chip");
                    ui.checkbox(&mut players, "Show sun on TV");
                    ui.separator();
                    ui.strong("Type");
                    for kind in CalendarType::ALL {
                        let selected = draft.calendar.definition.kind == kind;
                        if ui
                            .radio(selected, kind.label())
                            .on_hover_text(kind.hint())
                            .clicked()
                            && !selected
                        {
                            draft.calendar = calendar::preset(kind);
                            draft.weekdays = draft.calendar.definition.weekdays.join(", ");
                            draft.error.clear();
                        }
                    }
                    ui.separator();
                    draw_calendar_fields(ui, &mut draft);
                });
            if !draft.error.is_empty() {
                ui.colored_label(theme::blood(), &draft.error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Open note").clicked() {
                    open_note = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !draft.calendar.definition.units.is_empty(),
                            egui::Button::new("Save calendar"),
                        )
                        .clicked()
                    {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        if modal.should_close() {
            close = true;
        }
        if bar != before.0 {
            self.set_calendar_pref(ctx, "showQuickBarCalendar", bar);
        }
        if players != before.1 {
            self.set_calendar_pref(ctx, "showCalendarLightToPlayers", players);
        }
        if save {
            let d = &mut draft.calendar.definition;
            let invalid = d
                .units
                .iter()
                .any(|u| u.name.trim().is_empty() || u.name.contains(':') || u.name.contains('\n'));
            if invalid {
                draft.error = "Each month needs a name without a colon.".into();
            } else {
                draft.calendar.now = calendar::normalize(d, draft.calendar.now);
                let path = draft.path.clone();
                match self.change_calendar(&path, Change::Save(draft.calendar.clone())) {
                    Ok(()) => {
                        close = true;
                        self.publish_quick_calendar(ctx);
                    }
                    Err(error) => draft.error = error,
                }
            }
        }
        if open_note {
            close = true;
            self.quick_open_note(&draft.path);
        }
        if !close {
            self.quick.settings = Some(draft);
        }
    }
}

fn draw_calendar_fields(ui: &mut egui::Ui, draft: &mut CalendarDraft) {
    let d = &mut draft.calendar.definition;
    let mut live = calendar::normalize(d, draft.calendar.now);
    let year_units = calendar::units_for_year(d, live.year);

    egui::Grid::new("calendar-date-fields")
        .num_columns(4)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label("Year");
            ui.label("Month");
            ui.label("Day");
            ui.label("Hour");
            ui.end_row();

            let mut year_changed = false;
            if ui
                .add(
                    egui::DragValue::new(&mut live.year)
                        .range(-100_000..=1_000_000)
                        .clamp_existing_to_range(false),
                )
                .changed()
            {
                year_changed = true;
            }
            let current = usize::try_from(live.unit_index)
                .ok()
                .and_then(|i| year_units.get(i));
            egui::ComboBox::from_id_salt("calendar-month")
                .selected_text(current.map(|u| u.name.as_str()).unwrap_or(""))
                .show_ui(ui, |ui| {
                    for (index, unit) in year_units.iter().enumerate() {
                        let label = if unit.festival {
                            format!("{} (festival)", unit.name)
                        } else {
                            unit.name.clone()
                        };
                        if ui
                            .selectable_label(live.unit_index == index as i64, label)
                            .clicked()
                        {
                            live.unit_index = index as i64;
                        }
                    }
                });
            let days = usize::try_from(live.unit_index)
                .ok()
                .and_then(|i| year_units.get(i))
                .map(|u| u.days.max(1))
                .unwrap_or(1);
            ui.add(egui::DragValue::new(&mut live.day).range(1..=days));
            ui.add(
                egui::DragValue::new(&mut live.hour).range(0..=d.hours_per_day.clamp(4, 48) - 1),
            );
            ui.end_row();
            if year_changed {
                // Keep the selected month by name when a leap day appears or disappears.
                if let Some(previous) = usize::try_from(draft.calendar.now.unit_index)
                    .ok()
                    .and_then(|i| {
                        calendar::units_for_year(d, draft.calendar.now.year)
                            .get(i)
                            .cloned()
                    })
                {
                    let units = calendar::units_for_year(d, live.year);
                    if let Some(index) = units.iter().position(|u| u.name == previous.name) {
                        live.unit_index = index as i64;
                    }
                }
            }
        });
    ui.add_space(8.0);
    egui::Grid::new("calendar-day-fields")
        .num_columns(4)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label("Hours / day");
            ui.label("Dawn hour");
            ui.label("Dusk hour");
            ui.label("Era");
            ui.end_row();
            ui.add(egui::DragValue::new(&mut d.hours_per_day).range(4..=48));
            let last = d.hours_per_day.clamp(4, 48) - 1;
            ui.add(egui::DragValue::new(&mut d.dawn_hour).range(0..=last));
            ui.add(egui::DragValue::new(&mut d.dusk_hour).range(0..=last));
            ui.add(
                egui::TextEdit::singleline(&mut d.era)
                    .hint_text("DR, CY, AF…")
                    .desired_width(100.0),
            );
            ui.end_row();
        });
    ui.add_space(8.0);

    if d.kind == CalendarType::Custom {
        ui.label("Weekdays (comma-separated; leave blank for none)");
        if ui
            .add(egui::TextEdit::singleline(&mut draft.weekdays).desired_width(f32::INFINITY))
            .changed()
        {
            d.weekdays = calendar::parse_list(&draft.weekdays);
        }
        ui.add_space(8.0);
        ui.strong("Months and festivals");
        ui.label(
            egui::RichText::new(
                "Each row is a month or intercalary day. Festival days sit between months.",
            )
            .small()
            .color(theme::muted()),
        );
        let mut remove = None;
        egui::ScrollArea::vertical()
            .id_salt("calendar-months")
            .max_height(220.0)
            .show(ui, |ui| {
                for (index, unit) in d.units.iter_mut().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut unit.name).desired_width(220.0));
                            ui.add(
                                egui::DragValue::new(&mut unit.days)
                                    .range(1..=10_000)
                                    .clamp_existing_to_range(false)
                                    .suffix(" days"),
                            );
                            ui.checkbox(&mut unit.festival, "Fest");
                            if ui
                                .small_button("−")
                                .on_hover_text("Remove this month")
                                .clicked()
                            {
                                remove = Some(index);
                            }
                        });
                    });
                }
            });
        if let Some(index) = remove {
            d.units.remove(index);
        }
        if ui.button("Add month").clicked() {
            d.units.push(calendar::CalendarUnit {
                name: "New month".into(),
                days: 30,
                festival: false,
            });
        }
        ui.add_space(8.0);
        let mut every = d.leap.as_ref().map(|l| l.every_years).unwrap_or(0.0);
        egui::Grid::new("calendar-leap-fields")
            .num_columns(3)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                ui.label("Leap every (years)");
                ui.label("Leap day name");
                ui.label("After");
                ui.end_row();
                if ui
                    .add(egui::DragValue::new(&mut every).range(0.0..=10_000.0))
                    .on_hover_text("0 means no leap day")
                    .changed()
                {
                    if every < 1.0 {
                        d.leap = None;
                    } else if let Some(leap) = d.leap.as_mut() {
                        leap.every_years = every;
                    } else {
                        d.leap = Some(calendar::CalendarLeap {
                            every_years: every,
                            extra_unit_name: "Leap day".into(),
                            after_unit: d.units.first().map(|u| u.name.clone()).unwrap_or_default(),
                        });
                    }
                }
                if let Some(leap) = d.leap.as_mut() {
                    ui.add(
                        egui::TextEdit::singleline(&mut leap.extra_unit_name).desired_width(140.0),
                    );
                    ui.add(egui::TextEdit::singleline(&mut leap.after_unit).desired_width(140.0));
                } else {
                    ui.label("—");
                    ui.label("—");
                }
                ui.end_row();
            });
    } else {
        ui.label(
            egui::RichText::new(match d.kind {
                CalendarType::Harptos => {
                    "Twelve 30-day months, five festivals, tendays. Shieldmeet appears every 4 years after Midsummer. Month names are labels only."
                }
                CalendarType::Greyhawk => {
                    "Twelve 28-day months and four 7-day festival weeks (364 days). Seven named weekdays. Month names are labels only."
                }
                _ => "Earth year: 7-day week, 12 months, leap years on the 400-year rule, 24 hours.",
            })
            .small()
            .color(theme::muted()),
        );
    }
    draft.calendar.now = calendar::normalize(&draft.calendar.definition, live);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_settings_for_every_calendar_without_changing_values() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        for kind in CalendarType::ALL {
            let current = calendar::preset(kind);
            let mut draft = CalendarDraft {
                folder: PathBuf::new(),
                path: calendar::CALENDAR_NOTE_PATH.into(),
                weekdays: current.definition.weekdays.join(", "),
                calendar: current.clone(),
                error: String::new(),
            };
            let mut output = ctx.run_ui(Default::default(), |ui| {
                draw_calendar_fields(ui, &mut draft);
            });
            output.textures_delta.clear();
            assert_eq!(draft.calendar, current);
        }
    }
}
