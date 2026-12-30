// Slim header, session strip, three-pane workspace, command palette, and pane persistence.

use tableside_core::calendar;
use tableside_core::files;

pub(super) const RAIL: f32 = 28.0;
pub(super) const LIB_MIN: f32 = 200.0;
pub(super) const INSP_MIN: f32 = 240.0;
pub(super) const LIB_DEFAULT: f32 = 264.0;
pub(super) const INSP_DEFAULT: f32 = 320.0;
const SPLIT: f32 = 6.0;
const PANE_HEADER: f32 = 32.0;
/// Tall enough for the app name, version, and ornate title-bar frames.
const TITLE_BAR: f32 = 48.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SessionMode {
    Prep,
    Session,
    Map,
    Custom,
}

impl SessionMode {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Prep => "prep",
            Self::Session => "session",
            Self::Map => "map",
            Self::Custom => "custom",
        }
    }

    pub(super) fn from_id(id: &str) -> Self {
        match id {
            "session" => Self::Session,
            "map" => Self::Map,
            "custom" => Self::Custom,
            _ => Self::Prep,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Prep => "Prep",
            Self::Session => "Session",
            Self::Map => "Map",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Library,
    Content,
    Inspector,
}

#[derive(Clone, Copy)]
enum SplitDrag {
    Library,
    Inspector,
}

pub(super) fn prefers_reduced_motion() -> bool {
    if std::env::var("TABLESIDE_REDUCED_MOTION").ok().as_deref() == Some("1") {
        return true;
    }
    #[cfg(target_os = "windows")]
    {
        // SPI_GETCLIENTAREAANIMATION is not worth a Win32 dependency here; honor the env override.
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(output) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if text.contains("false") {
                return true;
            }
        }
    }
    false
}

pub(super) fn collapse_blocked(open: [bool; 3], pane: usize) -> bool {
    open[pane] && open.iter().filter(|flag| **flag).count() == 1
}

/// The always-on dice tray lives at the bottom of the expanded library, matching Electron.
pub(super) fn library_hosts_dice_tray(library_expanded: bool) -> bool {
    library_expanded
}

/// When the library is collapsed, the tray opens as a drawer from Dice on the rail, Views, or the palette.
pub(super) fn dice_drawer_should_show(drawer_open: bool, library_expanded: bool) -> bool {
    drawer_open && !library_expanded
}

impl DmApp {
    pub(super) fn restore_workspace(&mut self) {
        let prefs = &self.console.prefs;
        self.show_left = prefs["showLeftSidebar"].as_bool().unwrap_or(true);
        self.show_center = prefs["showContentPane"].as_bool().unwrap_or(true);
        self.library_width = prefs["libraryWidth"]
            .as_f64()
            .map(|v| v as f32)
            .unwrap_or(LIB_DEFAULT)
            .clamp(LIB_MIN, 720.0);
        self.inspector_width = prefs["inspectorWidth"]
            .as_f64()
            .map(|v| v as f32)
            .unwrap_or(INSP_DEFAULT)
            .clamp(INSP_MIN, 800.0);
        self.session_mode = SessionMode::from_id(prefs["sessionMode"].as_str().unwrap_or("prep"));
        self.preview_expanded = prefs["previewExpanded"].as_bool().unwrap_or(true);
        self.dice_drawer_open = prefs["diceDrawerOpen"].as_bool().unwrap_or(false);
        match prefs.get("rightPanel") {
            Some(serde_json::Value::Null) => self.show_right = false,
            Some(serde_json::Value::String(_)) => self.show_right = true,
            _ => self.show_right = true,
        }
        self.ensure_pane_open();
    }

    fn ensure_pane_open(&mut self) {
        if !self.show_left && !self.show_center && !self.show_right {
            self.show_center = true;
        }
    }

    fn pane_flags(&self) -> [bool; 3] {
        [self.show_left, self.show_center, self.show_right]
    }

    fn mark_custom_layout(&mut self) {
        if self.session_mode != SessionMode::Custom {
            self.session_mode = SessionMode::Custom;
        }
    }

    pub(super) fn set_pane(&mut self, pane: Pane, open: bool) {
        let flags = self.pane_flags();
        let index = match pane {
            Pane::Library => 0,
            Pane::Content => 1,
            Pane::Inspector => 2,
        };
        if !open && collapse_blocked(flags, index) {
            return;
        }
        match pane {
            Pane::Library => self.show_left = open,
            Pane::Content => self.show_center = open,
            Pane::Inspector => self.show_right = open,
        }
        self.ensure_pane_open();
        self.mark_custom_layout();
    }

    pub(super) fn toggle_library(&mut self) {
        self.set_pane(Pane::Library, !self.show_left);
    }

    pub(super) fn toggle_content(&mut self) {
        self.set_pane(Pane::Content, !self.show_center);
    }

    pub(super) fn toggle_inspector(&mut self) {
        self.set_pane(Pane::Inspector, !self.show_right);
    }

    pub(super) fn open_inspector(&mut self, panel: RightPanel) {
        self.right = panel;
        self.show_right = true;
        if panel == RightPanel::Lookup {
            self.console.lookup_focus = true;
            self.reload_books();
        }
    }

    pub(super) fn apply_session_mode(&mut self, mode: SessionMode) {
        self.session_mode = mode;
        match mode {
            SessionMode::Prep => {
                self.show_left = true;
                self.show_center = true;
                self.show_right = false;
            }
            SessionMode::Session => {
                self.show_left = false;
                self.show_center = true;
                self.show_right = true;
                self.right = RightPanel::Combat;
            }
            SessionMode::Map => {
                self.show_left = false;
                self.show_center = true;
                self.show_right = false;
            }
            SessionMode::Custom => {}
        }
        self.ensure_pane_open();
    }

    pub(super) fn apply_pane_motion(&self, ctx: &egui::Context) {
        let time = if self.reduced_motion { 0.0 } else { 0.18 };
        if (ctx.global_style().animation_time - time).abs() > f32::EPSILON {
            ctx.global_style_mut(|style| style.animation_time = time);
        }
    }

    pub(super) fn persist_workspace_if_needed(&mut self) {
        let snapshot = (
            self.show_left,
            self.show_center,
            self.show_right,
            self.library_width.round() as i32,
            self.inspector_width.round() as i32,
            self.session_mode.id().to_string(),
            self.preview_expanded,
            self.dice_drawer_open,
            self.right_panel_key(),
        );
        if self.workspace_snapshot.as_ref() == Some(&snapshot) {
            return;
        }
        if self.workspace_snapshot.is_none() {
            self.workspace_snapshot = Some(snapshot);
            return;
        }
        let panel = match self.right {
            RightPanel::Tool(tool) => format!("tools:{}", tool.id()),
            right => panel_name_for(right).to_string(),
        };
        let changes = [
            ("showLeftSidebar", serde_json::json!(self.show_left)),
            ("showContentPane", serde_json::json!(self.show_center)),
            ("libraryWidth", serde_json::json!(self.library_width)),
            ("inspectorWidth", serde_json::json!(self.inspector_width)),
            ("sessionMode", serde_json::json!(self.session_mode.id())),
            ("previewExpanded", serde_json::json!(self.preview_expanded)),
            ("diceDrawerOpen", serde_json::json!(self.dice_drawer_open)),
            (
                "rightPanel",
                if self.show_right {
                    serde_json::json!(panel_name_for(self.right))
                } else {
                    serde_json::Value::Null
                },
            ),
            (
                "lastRightPanel",
                serde_json::json!(panel_name_for(self.right)),
            ),
        ];
        if self.show_right && panel_name_for(self.right) == "tools" {
            let tab = match self.right {
                RightPanel::Tool(tool) => tool.id(),
                _ => "lookup",
            };
            let mut owned = changes.to_vec();
            owned.push(("toolsTab", serde_json::json!(tab)));
            let result = tableside_core::settings::patch_objects(
                &self.data_dir.join("settings.json"),
                &owned
                    .iter()
                    .map(|(k, v)| (*k, v.clone()))
                    .collect::<Vec<_>>(),
            );
            self.report_settings(result);
        } else {
            let result = tableside_core::settings::patch_objects(
                &self.data_dir.join("settings.json"),
                &changes,
            );
            self.report_settings(result);
        }
        let _ = panel;
        self.workspace_snapshot = Some(snapshot);
    }

    fn right_panel_key(&self) -> String {
        match self.right {
            RightPanel::Tool(tool) => format!("tools:{}", tool.id()),
            right => panel_name_for(right).to_string(),
        }
    }

    fn inspector_label(&self) -> &'static str {
        match self.right {
            RightPanel::Combat => "Combat",
            RightPanel::Music => "Music",
            RightPanel::Lookup => "Lookup",
            RightPanel::Settings => "Settings",
            RightPanel::Tool(tool) => tool.label(),
        }
    }

    pub(super) fn draw_slim_header(&mut self, ui: &mut egui::Ui) {
        let ornate = theme::ornate();
        let header_fill = if ornate {
            theme::panel_fill()
        } else {
            Color32::from_rgb(0xC8, 0xCC, 0xD2)
        };
        let header_margin_y = if ornate { 8 } else { 6 };
        let shown = egui::Panel::top("header")
            .exact_size(TITLE_BAR)
            .frame(
                egui::Frame::new()
                    .fill(header_fill)
                    .inner_margin(egui::Margin::symmetric(10, header_margin_y)),
            )
            .show(ui, |ui| {
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                let title_rect = ui.max_rect();
                let drag = ui.interact(
                    title_rect,
                    egui::Id::unique("title-bar-drag"),
                    Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                ui.scope(|ui| {
                    let ink = if ornate {
                        theme::ink()
                    } else {
                        Color32::from_rgb(0x1C, 0x22, 0x2C)
                    };
                    if !ornate {
                        let visuals = ui.visuals_mut();
                        visuals.override_text_color = Some(ink);
                        visuals.widgets.noninteractive.fg_stroke.color = ink;
                        visuals.widgets.inactive.fg_stroke.color = ink;
                        visuals.widgets.hovered.fg_stroke.color = ink;
                        visuals.widgets.active.fg_stroke.color = ink;
                        visuals.widgets.open.fg_stroke.color = ink;
                        visuals.selection.stroke.color = ink;
                        visuals.selection.bg_fill = Color32::from_rgb(0x9A, 0xA3, 0xB0);
                        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0xB7, 0xBD, 0xC6);
                        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xB7, 0xBD, 0xC6);
                        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xA8, 0xB0, 0xBA);
                        visuals.widgets.active.bg_fill = Color32::from_rgb(0x9A, 0xA3, 0xB0);
                        visuals.widgets.open.bg_fill = Color32::from_rgb(0x9A, 0xA3, 0xB0);
                    }
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.set_min_height(ui.available_height());
                        if let Some(icon) = &self.header_icon {
                            ui.image((icon.id(), Vec2::splat(22.0)));
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                egui::RichText::new(APP_NAME)
                                    .family(theme::bold())
                                    .size(15.0)
                                    .color(if ornate { theme::gold() } else { ink }),
                            );
                            ui.label(egui::RichText::new(APP_VERSION).small().color(if ornate {
                                theme::ink()
                            } else {
                                Color32::from_rgb(0x4A, 0x52, 0x60)
                            }));
                        });
                        theme::separator(ui);
                        let campaign_name = self
                            .campaign
                            .as_ref()
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| "No campaign".into());
                        ui.label(
                            egui::RichText::new(campaign_name)
                                .family(theme::bold())
                                .color(if ornate { theme::identity() } else { ink }),
                        );
                        self.draw_campaign_menu(ui);
                        theme::separator(ui);
                        if theme::tab(ui, self.mode == TableMode::Table, "Table").clicked() {
                            self.mode = TableMode::Table;
                            self.host.end_share();
                            self.runtime.block_on(self.host.stop());
                        }
                        if theme::tab(ui, self.mode == TableMode::Vtt, "VTT").clicked() {
                            self.mode = TableMode::Vtt;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if title_bar_button(ui, "×", "Close", ornate).clicked() {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                            if title_bar_button(
                                ui,
                                if maximized { "❐" } else { "□" },
                                "Maximize",
                                ornate,
                            )
                            .clicked()
                            {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(
                                    !maximized,
                                ));
                            }
                            if title_bar_button(ui, "–", "Minimize", ornate).clicked() {
                                ui.ctx()
                                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                            }
                            ui.menu_button("Views", |ui| {
                                *ui.visuals_mut() = ui.ctx().global_style().visuals.clone();
                                ui.label(
                                    egui::RichText::new(format!("{APP_NAME} v{APP_VERSION}"))
                                        .small()
                                        .color(theme::muted()),
                                );
                                if ui.button("Command palette (Ctrl+K)").clicked() {
                                    self.palette_open = true;
                                    ui.close();
                                }
                                for mode in
                                    [SessionMode::Prep, SessionMode::Session, SessionMode::Map]
                                {
                                    if ui.button(format!("{} mode", mode.label())).clicked() {
                                        self.apply_session_mode(mode);
                                        ui.close();
                                    }
                                }
                                if ui.button("Web sheet").clicked() {
                                    self.toggle_web_sheet();
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Dice").clicked() {
                                    self.reveal_dice();
                                    ui.close();
                                }
                                if ui.button("Combat").clicked() {
                                    self.open_inspector(RightPanel::Combat);
                                    ui.close();
                                }
                                if ui.button("Music").clicked() {
                                    self.open_inspector(RightPanel::Music);
                                    ui.close();
                                }
                                if ui.button("Preview").clicked() {
                                    self.show_player_preview();
                                    ui.close();
                                }
                                let ctx = ui.ctx().clone();
                                ui.menu_button("Calendar", |ui| {
                                    self.draw_calendar_controls(ui, &ctx);
                                });
                                ui.separator();
                                ui.label(egui::RichText::new("Go").small().color(theme::muted()));
                                self.draw_go_folders(ui);
                            });
                            if theme::tab(
                                ui,
                                self.show_right && self.right == RightPanel::Settings,
                                "Settings",
                            )
                            .on_hover_text("Help & settings (Ctrl+,)")
                            .clicked()
                            {
                                if self.show_right && self.right == RightPanel::Settings {
                                    self.toggle_inspector();
                                } else {
                                    self.open_inspector(RightPanel::Settings);
                                }
                            }
                        });
                    });
                });
            });
        if ornate {
            if theme::active() == "classic" {
                theme::paint_bar_rule(ui.painter(), shown.response.rect, theme::frame_color());
            } else {
                theme::paint_pane_frame(ui.painter(), shown.response.rect, theme::frame_color());
            }
        }
        self.draw_window_resize_edges(ui);
    }

    fn draw_window_resize_edges(&mut self, ui: &mut egui::Ui) {
        let rect = ui.ctx().content_rect();
        let grip = 6.0;
        let edges = [
            (
                Rect::from_min_max(
                    rect.left_top(),
                    Pos2::new(rect.left() + grip, rect.bottom()),
                ),
                egui::viewport::ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.right() - grip, rect.top()),
                    rect.right_bottom(),
                ),
                egui::viewport::ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + grip)),
                egui::viewport::ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(
                    Pos2::new(rect.left(), rect.bottom() - grip),
                    rect.right_bottom(),
                ),
                egui::viewport::ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ),
        ];
        for (edge, direction, cursor) in edges {
            let response = ui.interact(
                edge,
                egui::Id::unique(("title-resize", format!("{direction:?}"))),
                Sense::drag(),
            );
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if response.drag_started() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
            }
        }
    }

    fn draw_go_folders(&mut self, ui: &mut egui::Ui) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        let mut open = None;
        for folder in ["Sessions", "Party", "NPCs", "Maps", "Bestiary", "Places"] {
            let prefix = format!("{folder}/");
            let files: Vec<String> = campaign
                .files
                .iter()
                .filter(|f| {
                    f.starts_with(&prefix) && (f.ends_with(".md") || f.ends_with(".markdown"))
                })
                .cloned()
                .collect();
            if files.is_empty() {
                continue;
            }
            ui.menu_button(folder, |ui| {
                if folder == "Maps" && ui.button("New map…").clicked() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(egui::Id::unique("create-new-map"), true));
                    ui.close();
                }
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .show(ui, |ui| {
                        for file in &files {
                            if ui
                                .selectable_label(
                                    self.open_path.as_deref() == Some(file.as_str()),
                                    display_file_name(file),
                                )
                                .clicked()
                            {
                                open = Some(file.clone());
                                ui.close();
                            }
                        }
                    });
            });
        }
        if let Some(file) = open {
            self.open_file(&file);
        }
    }

    pub(super) fn draw_vtt_share_row(&mut self, ui: &mut egui::Ui) {
        if self.mode != TableMode::Vtt {
            return;
        }
        egui::Panel::top("vtt-share")
            .frame(theme::panel(theme::panel_fill(), 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Share table").clicked() {
                        match self.runtime.block_on(self.host.share(share_port())) {
                            Ok(status) => {
                                self.status =
                                    status.table_link.unwrap_or_else(|| "Sharing.".into());
                            }
                            Err(error) => self.status = format!("Could not share: {error}"),
                        }
                    }
                    if ui.button("End share").clicked() {
                        self.host.end_share();
                    }
                    let status = self.host.status();
                    if let Some(link) = status.table_link.clone() {
                        ui.label("Table link");
                        ui.monospace(&link);
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(link);
                        }
                        if ui
                            .button("Rotate table link")
                            .on_hover_text(
                                "Old links stop working. Usernames and passwords still work on the new link.",
                            )
                            .clicked()
                        {
                            self.host.rotate_link();
                            self.status = "Table link rotated.".into();
                        }
                    } else if !status.host_detail.is_empty() {
                        ui.label(
                            egui::RichText::new(&status.host_detail)
                                .small()
                                .color(theme::muted()),
                        );
                    }
                    ui.menu_button("Public host", |ui| {
                        self.draw_public_host(ui);
                    });
                });
            });
    }

    pub(super) fn draw_session_strip(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.sync_quick_calendar(&ctx);
        let shown = egui::Panel::top("session-strip")
            .frame(theme::panel(theme::panel_fill(), 5))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
                ui.spacing_mut().interact_size.y = 23.0;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.history_index > 0, egui::Button::new("Back"))
                        .on_hover_text("Previous note (Alt+←)")
                        .clicked()
                    {
                        self.go_back();
                    }
                    let next = self
                        .campaign
                        .as_ref()
                        .zip(self.open_path.as_ref())
                        .and_then(|(c, p)| files::next_file(c, p));
                    if ui
                        .add_enabled(next.is_some(), egui::Button::new("Next"))
                        .on_hover_text("Next file in this folder (Alt+→)")
                        .clicked()
                    {
                        self.go_next_file();
                    }
                    if theme::primary_button(ui, "Show to players").clicked() {
                        self.show_to_players();
                    }
                    if ui.button("Clear").clicked() {
                        self.clear_display();
                    }
                    theme::separator(ui);
                    self.draw_session_menus(ui);
                    let current_release =
                        format!("Tableside {APP_VERSION} is the current release.");
                    if !self.status.is_empty()
                        && self.status != current_release
                        && !matches!(
                            self.status.as_str(),
                            "Campaign open." | "Opened the last campaign from this PC."
                        )
                    {
                        ui.label(
                            egui::RichText::new(&self.status)
                                .small()
                                .color(theme::muted()),
                        );
                    }
                });
            });
        if theme::ornate() {
            if theme::active() == "classic" {
                theme::paint_bar_rule(ui.painter(), shown.response.rect, theme::frame_color());
            } else {
                theme::paint_pane_frame(ui.painter(), shown.response.rect, theme::frame_color());
            }
        }
        self.draw_calendar_settings(&ctx);
        self.draw_quick_table_tools(&ctx);
        if ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("create-new-map")))
            .unwrap_or(false)
        {
            self.open_new_map(None);
        }
    }

    fn draw_session_menus(&mut self, ui: &mut egui::Ui) {
        let mut open: Option<String> = None;
        let mut portrait: Option<(String, String)> = None;
        menu(ui, "Party", 400.0, false, |ui| {
            draw_party_menu(self, ui, &mut open);
        });
        let npcs_open = menu(ui, "NPCs", 352.0, false, |ui| {
            draw_npc_menu(self, ui, &mut open, &mut portrait);
        });
        if !npcs_open {
            self.quick.npc_query.clear();
        }
        let conditions_open = menu(ui, "Conditions", 352.0, false, |ui| {
            draw_conditions_menu(self, ui);
        });
        if !conditions_open {
            self.quick.condition_query.clear();
            self.quick.picked_condition = None;
        }
        let skills_open = menu(ui, "Skills", 352.0, false, |ui| {
            draw_skills_menu(self, ui);
        });
        if !skills_open {
            self.quick.skill_query.clear();
            self.quick.picked_skill = None;
        }
        if theme::tab(
            ui,
            self.show_right && self.right == RightPanel::Lookup,
            "Lookup",
        )
        .clicked()
        {
            self.open_inspector(RightPanel::Lookup);
        }
        ui.menu_button("Prep", |ui| {
            if ui.button("NPC").clicked() {
                self.open_inspector(RightPanel::Tool(dm_tools::DmTool::Npc));
                ui.close();
            }
            if ui.button("Links").clicked() {
                self.open_inspector(RightPanel::Tool(dm_tools::DmTool::Links));
                ui.close();
            }
        });
        ui.menu_button("Table", |ui| {
            if ui.selectable_label(self.quick.dice_open, "Dice").clicked() {
                self.quick.dice_open = !self.quick.dice_open;
                ui.close();
            }
            if ui
                .selectable_label(self.quick.timer_open, "Timer")
                .clicked()
            {
                self.quick.timer_open = !self.quick.timer_open;
                ui.close();
            }
            if ui.button("Improvise").clicked() {
                self.open_inspector(RightPanel::Tool(dm_tools::DmTool::Improvise));
                ui.close();
            }
        });
        if let Some((image, title)) = portrait {
            self.show_quick_portrait(&image, &title);
        }
        if let Some(path) = open {
            self.quick_open_note(&path);
        }
    }

    fn draw_calendar_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(clock) = self.quick.calendar.clone() else {
            if ui
                .add_enabled(
                    self.campaign.is_some(),
                    egui::Button::new("Calendar settings"),
                )
                .clicked()
            {
                self.open_calendar_settings();
                ui.close();
            }
            return;
        };
        let read = calendar::format(&clock.definition, clock.now);
        let path = self.quick.calendar_path.clone();
        ui.label(
            egui::RichText::new(read.short_label())
                .small()
                .color(theme::muted()),
        );
        ui.horizontal(|ui| {
            if ui.button("−Day").clicked() {
                if let Err(error) = self.shift_calendar_days(-1) {
                    self.status = error;
                }
                self.publish_quick_calendar(ctx);
            }
            if ui.button("◀h").clicked() {
                if let Err(error) = self.shift_calendar_hours(-1) {
                    self.status = error;
                }
                self.publish_quick_calendar(ctx);
            }
            if ui.button("▶h").clicked() {
                if let Err(error) = self.shift_calendar_hours(1) {
                    self.status = error;
                }
                self.publish_quick_calendar(ctx);
            }
            if ui.button("+Day").clicked() {
                if let Err(error) = self.shift_calendar_days(1) {
                    self.status = error;
                }
                self.publish_quick_calendar(ctx);
            }
            if ui.button("Morning").clicked() {
                if let Err(error) = self.shift_calendar_morning() {
                    self.status = error;
                }
                self.publish_quick_calendar(ctx);
            }
        });
        if ui.button("Open calendar note").clicked() {
            self.quick_open_note(&path);
            ui.close();
        }
        let mut show = self.console.prefs["showCalendarLightToPlayers"]
            .as_bool()
            .unwrap_or(false);
        if ui
            .checkbox(&mut show, "Show sun on TV")
            .on_hover_text("Show a sunrise, sun, sunset, or moon on the player TV")
            .changed()
        {
            self.set_calendar_pref(ctx, "showCalendarLightToPlayers", show);
        }
        if ui.button("Calendar settings").clicked() {
            self.open_calendar_settings();
            ui.close();
        }
    }

    pub(super) fn player_preview_caption(&self) -> String {
        let state = self.player.lock();
        if let Some(legend) = &state.legend {
            legend.title.clone()
        } else if let Some(crawl) = &state.crawl {
            crawl.title.clone()
        } else if let Some(gallery) = &state.gallery {
            gallery.title.clone()
        } else if let Some(video) = &state.video {
            video.title.clone()
        } else if let Some(phone) = &state.phone {
            format!("Call · {}", phone.title)
        } else if state.hyperspace.is_some() {
            "Hyperspace".into()
        } else if state.box_of_doom.is_some() {
            "Box of Doom".into()
        } else if state.hourglass.is_some() {
            "Hourglass".into()
        } else if let Some(dice) = &state.dice {
            format!("{} = {}", dice.expr, dice.total)
        } else if let Some(handout) = &state.handout {
            handout.title.clone()
        } else if !state.image_title.is_empty() {
            state.image_title.clone()
        } else if state.campaign_title.is_empty() {
            "black".into()
        } else {
            state.campaign_title.clone()
        }
    }

    pub(super) fn show_player_preview(&mut self) {
        self.preview_expanded = true;
        if !self.show_left {
            self.set_pane(Pane::Library, true);
        }
    }

    pub(super) fn reveal_dice(&mut self) {
        if !self.show_left {
            self.dice_drawer_open = true;
        }
    }

    pub(super) fn draw_preview_card(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            theme::heading(ui, "Players see", 16.0);
            if self.preview_expanded {
                if ui.small_button("Hide").clicked() {
                    self.preview_expanded = false;
                }
            } else if ui.small_button("Show").clicked() {
                self.preview_expanded = true;
            }
            if ui.small_button("Clear").clicked() {
                self.clear_display();
            }
        });
        if !self.preview_expanded {
            return;
        }
        let width = ui.available_width();
        let (preview, _) =
            ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), Sense::hover());
        let state = self.player.lock().clone();
        let folder = self.campaign.as_ref().map(|c| c.folder.clone());
        ui.painter()
            .with_clip_rect(preview.intersect(ui.clip_rect()))
            .rect_filled(preview, 0.0, Color32::BLACK);
        if theme::ornate() {
            theme::paint_pane_frame(ui.painter(), preview, theme::frame_color());
        }
        crate::tv::draw_preview(
            ui,
            preview,
            &state,
            folder.as_deref(),
            &mut self.textures,
            &mut self.video,
            self.console.classic_style.clone(),
        );
        let caption = self.player_preview_caption();
        if !caption.is_empty() {
            ui.label(egui::RichText::new(caption).small().color(theme::muted()));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.show_tv {
                    "Hide player TV"
                } else {
                    "Show player TV"
                })
                .clicked()
            {
                self.show_tv = !self.show_tv;
            }
            if self.show_tv {
                let fullscreen = self.display_ui.fullscreen.unwrap_or(self.monitors > 1);
                if ui
                    .button(if fullscreen { "Windowed" } else { "Fullscreen" })
                    .clicked()
                {
                    self.display_ui.fullscreen = Some(!fullscreen);
                }
            }
            if self.monitors > 1 {
                ui.menu_button("Display", |ui| {
                    for monitor in 0..self.monitors {
                        let selected = self.display_ui.monitor.unwrap_or(1) == monitor;
                        if ui
                            .selectable_label(
                                selected,
                                self.display_ui.windows.monitor_description(monitor),
                            )
                            .clicked()
                        {
                            self.choose_monitor(monitor, ui.ctx());
                            self.show_tv = true;
                            ui.close();
                        }
                    }
                });
            }
        });
    }

    pub(super) fn draw_dice_drawer(&mut self, ui: &mut egui::Ui) {
        if !dice_drawer_should_show(self.dice_drawer_open, self.show_left) {
            return;
        }
        egui::Panel::bottom("dice-drawer")
            .resizable(false)
            .frame(theme::panel(theme::panel_fill(), 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::heading(ui, "Dice", 16.0);
                    if ui.small_button("Close").clicked() {
                        self.dice_drawer_open = false;
                    }
                });
                self.draw_dice_tray(ui);
            });
    }

    pub(super) fn draw_combat_strip(&mut self, ui: &mut egui::Ui) {
        let Some(campaign) = self.campaign.as_ref() else {
            return;
        };
        if campaign.combat.combatants.is_empty() {
            return;
        }
        let round = campaign.combat.round;
        let active = campaign
            .combat
            .active_id
            .as_ref()
            .and_then(|id| campaign.combat.combatants.iter().find(|c| &c.id == id))
            .map(|c| (c.name.clone(), c.hp, c.max_hp));
        ui.horizontal(|ui| {
            if round > 0 {
                ui.label(
                    egui::RichText::new(format!("Round {round}"))
                        .small()
                        .color(theme::gold()),
                );
            }
            if let Some((name, hp, max_hp)) = active {
                ui.label(egui::RichText::new(name).family(theme::bold()));
                ui.label(
                    egui::RichText::new(format!("{hp}/{max_hp}"))
                        .small()
                        .color(theme::muted()),
                );
            } else {
                ui.label(
                    egui::RichText::new("Combat ready")
                        .small()
                        .color(theme::muted()),
                );
            }
            if theme::primary_button(ui, "Next turn")
                .on_hover_text("Alt+T")
                .clicked()
            {
                if let Some(campaign) = self.campaign.as_mut() {
                    campaign.combat.next_turn();
                }
                self.persist_combat();
            }
            if ui.small_button("Combat").clicked() {
                self.open_inspector(RightPanel::Combat);
            }
        });
    }

    pub(super) fn draw_library_pane(&mut self, ui: &mut egui::Ui, expanded: bool) {
        self.draw_digital_rain(ui);
        if !expanded {
            let dice_height = 88.0_f32.min((ui.available_height() * 0.28).max(64.0));
            let files_height = (ui.available_height() - dice_height).max(48.0);
            if rail_button_sized(ui, "Files", "Expand library (Ctrl+B)", files_height) {
                self.set_pane(Pane::Library, true);
            }
            let dice_hint = format!(
                "{} — {}",
                self.last_roll_label(),
                if self.dice_drawer_open {
                    "Close dice drawer"
                } else {
                    "Open dice drawer"
                }
            );
            if rail_button_sized(ui, "Dice", &dice_hint, ui.available_height().max(1.0)) {
                self.dice_drawer_open = !self.dice_drawer_open;
            }
            return;
        }
        theme::heading(ui, "Library", 16.0);
        self.draw_preview_card(ui);
        theme::separator(ui);
        self.draw_files_header(ui);
        let dice_height = if library_hosts_dice_tray(expanded) {
            self.dice_panel_height()
        } else {
            0.0
        };
        let tree_height = (ui.available_height() - dice_height).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("tree")
            .max_height(tree_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.draw_file_tree(ui);
            });
        if library_hosts_dice_tray(expanded) {
            theme::separator(ui);
            self.draw_dice_tray(ui);
        }
    }

    pub(super) fn draw_inspector_pane(&mut self, ui: &mut egui::Ui, expanded: bool) {
        if !expanded {
            let label = self.inspector_label().to_string();
            if rail_button(ui, &label, "Expand inspector (Ctrl+Shift+B)") {
                self.set_pane(Pane::Inspector, true);
            }
            return;
        }
        theme::heading(ui, "Inspector", 16.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
            ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
            for (panel, label) in [
                (RightPanel::Combat, "Combat"),
                (RightPanel::Music, "Music"),
                (RightPanel::Lookup, "Lookup"),
                (RightPanel::Tool(dm_tools::DmTool::Npc), "NPC"),
                (RightPanel::Tool(dm_tools::DmTool::Improvise), "Improvise"),
                (RightPanel::Tool(dm_tools::DmTool::Links), "Links"),
                (RightPanel::Settings, "Settings"),
            ] {
                if theme::tab(ui, self.right == panel, label).clicked() {
                    self.right = panel;
                    if panel == RightPanel::Lookup {
                        self.console.lookup_focus = true;
                    }
                }
            }
        });
        if self.right != RightPanel::Combat {
            self.draw_combat_strip(ui);
            theme::separator(ui);
        }
        match self.right {
            RightPanel::Combat => self.draw_combat(ui),
            RightPanel::Music => self.draw_music(ui),
            RightPanel::Lookup => self.draw_lookup(ui),
            RightPanel::Settings => self.draw_settings(ui),
            RightPanel::Tool(tool) => {
                let rect = ui.max_rect();
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("dm-tool-content")
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(ui.clip_rect().intersect(rect));
                self.draw_dm_tool(&mut child, tool);
                ui.advance_cursor_after_rect(rect);
            }
        }
    }

    pub(super) fn draw_content_rail(&mut self, ui: &mut egui::Ui) {
        let title = self
            .open_path
            .as_deref()
            .map(display_file_name)
            .unwrap_or_else(|| "Content".into());
        if rail_button(ui, &title, "Expand content (Ctrl+\\)") {
            self.set_pane(Pane::Content, true);
        }
    }

    pub(super) fn draw_workspace_panes(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.apply_pane_motion(&ctx);
        let time = ctx.global_style().animation_time;
        let lib_t =
            ctx.animate_bool_with_time(egui::Id::unique("pane-library"), self.show_left, time);
        let content_t =
            ctx.animate_bool_with_time(egui::Id::unique("pane-content"), self.show_center, time);
        let insp_t =
            ctx.animate_bool_with_time(egui::Id::unique("pane-inspector"), self.show_right, time);

        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, Sense::hover());
        let header_rect = Rect::from_min_size(full.min, Vec2::new(full.width(), PANE_HEADER));
        let body = Rect::from_min_max(
            Pos2::new(full.left(), (full.top() + PANE_HEADER).min(full.bottom())),
            full.max,
        );
        let total = full.width().max(1.0);
        let max_lib = (total * 0.40).max(LIB_MIN);
        let max_insp = (total * 0.45).max(INSP_MIN);
        self.library_width = self.library_width.clamp(LIB_MIN, max_lib);
        self.inspector_width = self.inspector_width.clamp(INSP_MIN, max_insp);

        let lib_w = lerp(RAIL, self.library_width, lib_t);
        let insp_w = lerp(RAIL, self.inspector_width, insp_t);
        let content_open_w = (total - lib_w - insp_w - SPLIT * 2.0).max(RAIL);
        let content_w = if content_t >= 0.999 {
            content_open_w
        } else {
            lerp(RAIL, content_open_w, content_t)
        };

        // When content is collapsing, give leftover width to open neighbors.
        let used = lib_w + content_w + insp_w + SPLIT * 2.0;
        let leftover = (total - used).max(0.0);
        let (lib_w, content_w, insp_w) = if leftover > 0.5 && content_t < 1.0 {
            let lib_share = if self.show_left || lib_t > 0.0 {
                0.5
            } else {
                0.0
            };
            let insp_share = if self.show_right || insp_t > 0.0 {
                1.0 - lib_share
            } else {
                0.0
            };
            let lib_share = if lib_share == 0.0 && insp_share == 0.0 {
                0.5
            } else {
                lib_share
            };
            (
                lib_w + leftover * lib_share,
                content_w,
                insp_w
                    + leftover
                        * if insp_share == 0.0 && lib_share == 0.5 {
                            0.5
                        } else {
                            insp_share
                        },
            )
        } else {
            (
                lib_w,
                (total - lib_w - insp_w - SPLIT * 2.0).max(RAIL),
                insp_w,
            )
        };

        let mut x = full.left();
        let lib_header = Rect::from_min_size(
            Pos2::new(x, header_rect.top()),
            Vec2::new(lib_w, PANE_HEADER),
        );
        let lib_rect =
            Rect::from_min_size(Pos2::new(x, body.top()), Vec2::new(lib_w, body.height()));
        x += lib_w;
        let split_lib =
            Rect::from_min_size(Pos2::new(x, full.top()), Vec2::new(SPLIT, full.height()));
        x += SPLIT;
        let content_header = Rect::from_min_size(
            Pos2::new(x, header_rect.top()),
            Vec2::new(content_w, PANE_HEADER),
        );
        let content_rect = Rect::from_min_size(
            Pos2::new(x, body.top()),
            Vec2::new(content_w, body.height()),
        );
        x += content_w;
        let split_insp =
            Rect::from_min_size(Pos2::new(x, full.top()), Vec2::new(SPLIT, full.height()));
        x += SPLIT;
        let insp_w = insp_w.max(full.right() - x);
        let insp_header = Rect::from_min_size(
            Pos2::new(x, header_rect.top()),
            Vec2::new(insp_w, PANE_HEADER),
        );
        let insp_rect =
            Rect::from_min_size(Pos2::new(x, body.top()), Vec2::new(insp_w, body.height()));

        let header_fill = if theme::ornate() {
            theme::header_band()
        } else {
            theme::panel_fill()
        };
        ui.painter().rect_filled(header_rect, 0.0, header_fill);
        self.paint_pane_header(ui, lib_header, Pane::Library, self.show_left, true);
        self.paint_pane_header(ui, content_header, Pane::Content, self.show_center, true);
        self.paint_pane_header(ui, insp_header, Pane::Inspector, self.show_right, false);
        self.paint_pane(ui, lib_rect, theme::panel_fill(), |app, ui| {
            app.draw_library_pane(ui, lib_t > 0.55);
        });
        self.handle_splitter(ui, split_lib, SplitDrag::Library);
        self.paint_pane(ui, content_rect, theme::bg(), |app, ui| {
            app.draw_digital_rain(ui);
            if content_t > 0.55 {
                if !app.show_right {
                    app.draw_combat_strip(ui);
                }
                app.draw_center_pane(ui, frame);
                if !app.show_left {
                    app.draw_preview_card(ui);
                }
            } else {
                app.draw_content_rail(ui);
            }
        });
        self.handle_splitter(ui, split_insp, SplitDrag::Inspector);
        self.paint_pane(ui, insp_rect, theme::panel_fill(), |app, ui| {
            app.draw_inspector_pane(ui, insp_t > 0.55);
        });
        if theme::ornate() {
            let lib_frame = Rect::from_min_max(lib_header.min, lib_rect.max);
            let content_frame = Rect::from_min_max(content_header.min, content_rect.max);
            let insp_frame = Rect::from_min_max(insp_header.min, insp_rect.max);
            theme::paint_pane_frame(ui.painter(), lib_frame, theme::frame_color());
            theme::paint_pane_frame(
                ui.painter(),
                content_frame,
                if theme::active() == "cyberpunk" {
                    theme::inner_frame()
                } else {
                    theme::frame_color()
                },
            );
            theme::paint_pane_frame(ui.painter(), insp_frame, theme::inspector_frame());
        }
        self.persist_workspace_if_needed();
    }

    fn paint_pane_header(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        pane: Pane,
        open: bool,
        left: bool,
    ) {
        if rect.width() < 1.0 || rect.height() < 1.0 {
            return;
        }
        let inset = if rect.width() <= RAIL + 4.0 {
            Vec2::ZERO
        } else {
            Vec2::new(2.0, 4.0)
        };
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(inset)).layout(
            if left {
                egui::Layout::left_to_right(egui::Align::Center)
            } else {
                egui::Layout::right_to_left(egui::Align::Center)
            },
        ));
        child.set_clip_rect(rect);
        if panel_toggle(&mut child, pane, open).clicked() {
            match pane {
                Pane::Library => self.toggle_library(),
                Pane::Content => self.toggle_content(),
                Pane::Inspector => self.toggle_inspector(),
            }
        }
    }

    fn paint_pane(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        fill: Color32,
        add: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        ui.painter().rect_filled(rect, 0.0, fill);
        let inset = if rect.width() <= RAIL + 1.0 { 0.0 } else { 8.0 };
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(inset))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.set_clip_rect(rect);
        add(self, &mut child);
    }

    fn handle_splitter(&mut self, ui: &mut egui::Ui, rect: Rect, which: SplitDrag) {
        let id = match which {
            SplitDrag::Library => egui::Id::unique("split-library"),
            SplitDrag::Inspector => egui::Id::unique("split-inspector"),
        };
        let response = ui.interact(rect, id, Sense::click_and_drag());
        ui.painter().rect_filled(
            rect,
            0.0,
            if response.dragged() && theme::active() == "cyberpunk" {
                theme::selected_accent()
            } else if response.hovered() || response.dragged() {
                theme::gold()
            } else if theme::active() == "cyberpunk" {
                theme::inner_frame()
            } else {
                theme::line()
            },
        );
        if response.double_clicked() {
            match which {
                SplitDrag::Library => self.toggle_library(),
                SplitDrag::Inspector => self.toggle_inspector(),
            }
        }
        if response.dragged() {
            let dx = response.drag_delta().x;
            match which {
                SplitDrag::Library => {
                    if self.show_left {
                        self.library_width += dx;
                        if self.library_width < LIB_MIN - 24.0 {
                            self.set_pane(Pane::Library, false);
                        } else {
                            self.library_width = self.library_width.max(LIB_MIN);
                            self.mark_custom_layout();
                        }
                    } else if dx > 8.0 {
                        self.set_pane(Pane::Library, true);
                    }
                }
                SplitDrag::Inspector => {
                    if self.show_right {
                        self.inspector_width -= dx;
                        if self.inspector_width < INSP_MIN - 24.0 {
                            self.set_pane(Pane::Inspector, false);
                        } else {
                            self.inspector_width = self.inspector_width.max(INSP_MIN);
                            self.mark_custom_layout();
                        }
                    } else if dx < -8.0 {
                        self.set_pane(Pane::Inspector, true);
                    }
                }
            }
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    pub(super) fn draw_command_palette(&mut self, ctx: &egui::Context) {
        if !self.palette_open {
            return;
        }
        let mut open = true;
        let mut chosen: Option<PaletteAction> = None;
        egui::Window::new("Command palette")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 72.0))
            .default_width(520.0)
            .show(ctx, |ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.palette_query)
                        .hint_text("Open a file or run a command…")
                        .desired_width(f32::INFINITY),
                );
                response.request_focus();
                let query = self.palette_query.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for (label, action) in palette_commands() {
                            if query.is_empty() || label.to_lowercase().contains(&query) {
                                if ui.selectable_label(false, label).clicked() {
                                    chosen = Some(action);
                                }
                            }
                        }
                        if let Some(campaign) = &self.campaign {
                            ui.separator();
                            for file in campaign
                                .files
                                .iter()
                                .filter(|f| {
                                    query.is_empty()
                                        || display_file_name(f).to_lowercase().contains(&query)
                                        || f.to_lowercase().contains(&query)
                                })
                                .take(12)
                            {
                                if ui
                                    .selectable_label(false, display_file_name(file))
                                    .clicked()
                                {
                                    chosen = Some(PaletteAction::Open(file.clone()));
                                }
                            }
                        }
                    });
            });
        if !open {
            self.palette_open = false;
            self.palette_query.clear();
        }
        if let Some(action) = chosen {
            self.run_palette(action);
            self.palette_open = false;
            self.palette_query.clear();
        }
    }

    fn run_palette(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::Show => self.show_to_players(),
            PaletteAction::Clear => self.clear_display(),
            PaletteAction::NextTurn => {
                if let Some(campaign) = self.campaign.as_mut() {
                    campaign.combat.next_turn();
                }
                self.persist_combat();
            }
            PaletteAction::PrevTurn => {
                if let Some(campaign) = self.campaign.as_mut() {
                    campaign.combat.previous_turn();
                }
                self.persist_combat();
            }
            PaletteAction::Lookup => self.open_inspector(RightPanel::Lookup),
            PaletteAction::Combat => self.open_inspector(RightPanel::Combat),
            PaletteAction::Music => self.open_inspector(RightPanel::Music),
            PaletteAction::Dice => self.reveal_dice(),
            PaletteAction::Preview => self.show_player_preview(),
            PaletteAction::ToggleLibrary => self.toggle_library(),
            PaletteAction::ToggleContent => self.toggle_content(),
            PaletteAction::ToggleInspector => self.toggle_inspector(),
            PaletteAction::Prep => self.apply_session_mode(SessionMode::Prep),
            PaletteAction::Session => self.apply_session_mode(SessionMode::Session),
            PaletteAction::Map => self.apply_session_mode(SessionMode::Map),
            PaletteAction::Settings => self.open_inspector(RightPanel::Settings),
            PaletteAction::Open(path) => self.open_file(&path),
        }
    }

    pub(super) fn handle_workspace_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let modifiers = ctx.input(|i| i.modifiers);
        let command = modifiers.command || modifiers.ctrl;
        if command && ctx.input(|i| i.key_pressed(egui::Key::K)) {
            self.palette_open = !self.palette_open;
            ctx.input_mut(|i| i.consume_key(modifiers, egui::Key::K));
        }
        if self.palette_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.palette_open = false;
            self.palette_query.clear();
            return;
        }
        if command && !modifiers.alt && ctx.input(|i| i.key_pressed(egui::Key::B)) {
            if modifiers.shift {
                self.toggle_inspector();
            } else {
                self.toggle_library();
            }
        }
        if command
            && ctx.input(|i| {
                i.key_pressed(egui::Key::Backslash) || i.key_pressed(egui::Key::IntlBackslash)
            })
        {
            self.toggle_content();
        }
    }
}

#[derive(Clone)]
enum PaletteAction {
    Show,
    Clear,
    NextTurn,
    PrevTurn,
    Lookup,
    Combat,
    Music,
    Dice,
    Preview,
    ToggleLibrary,
    ToggleContent,
    ToggleInspector,
    Prep,
    Session,
    Map,
    Settings,
    Open(String),
}

fn palette_commands() -> Vec<(&'static str, PaletteAction)> {
    vec![
        ("Show to players", PaletteAction::Show),
        ("Clear player screen", PaletteAction::Clear),
        ("Next turn", PaletteAction::NextTurn),
        ("Previous turn", PaletteAction::PrevTurn),
        ("Lookup", PaletteAction::Lookup),
        ("Combat", PaletteAction::Combat),
        ("Music", PaletteAction::Music),
        ("Dice", PaletteAction::Dice),
        ("Preview", PaletteAction::Preview),
        ("Toggle library", PaletteAction::ToggleLibrary),
        ("Toggle content", PaletteAction::ToggleContent),
        ("Toggle inspector", PaletteAction::ToggleInspector),
        ("Prep mode", PaletteAction::Prep),
        ("Session mode", PaletteAction::Session),
        ("Map mode", PaletteAction::Map),
        ("Settings", PaletteAction::Settings),
    ]
}

fn panel_name_for(right: RightPanel) -> &'static str {
    match right {
        RightPanel::Combat => "combat",
        RightPanel::Music => "music",
        RightPanel::Lookup | RightPanel::Tool(_) => "tools",
        RightPanel::Settings => "help",
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn rail_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    rail_button_sized(ui, label, hint, ui.available_height().max(80.0))
}

fn rail_button_sized(ui: &mut egui::Ui, label: &str, hint: &str, height: f32) -> bool {
    let width = ui.available_width().max(1.0);
    let height = height.max(1.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let response = response.on_hover_text(hint);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::raised());
    }
    let shown = shorten_label(label, 22);
    let galley = painter.layout_no_wrap(shown, egui::FontId::proportional(12.0), theme::gold());
    // TextShape::new treats pos as the galley origin. Place that origin so the
    // rotated label stays centered in the 28px rail.
    let size = galley.size();
    let angle = -std::f32::consts::FRAC_PI_2;
    let pos = Pos2::new(
        rect.center().x + size.y * 0.5,
        rect.center().y - size.x * 0.5,
    );
    painter.add(egui::epaint::TextShape::new(pos, galley, theme::gold()).with_angle(angle));
    response.clicked()
}

fn shorten_label(label: &str, max_chars: usize) -> String {
    let mut chars = label.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn title_bar_button(ui: &mut egui::Ui, label: &str, hint: &str, ornate: bool) -> egui::Response {
    let color = if ornate {
        theme::ink()
    } else {
        Color32::from_rgb(0x1C, 0x22, 0x2C)
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).size(14.0).color(color))
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::NONE)
            .min_size(Vec2::new(28.0, 22.0)),
    )
    .on_hover_text(hint)
}

fn panel_toggle(ui: &mut egui::Ui, pane: Pane, open: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 24.0), Sense::click());
    let color = if open { gold() } else { theme::muted() };
    let painter = ui.painter();
    let visuals = ui.style().interact(&response);
    painter.rect(
        rect,
        4.0,
        visuals.weak_bg_fill,
        if theme::ornate() {
            egui::Stroke::new(1.0, theme::frame_color())
        } else {
            visuals.bg_stroke
        },
        egui::StrokeKind::Inside,
    );
    let icon = Rect::from_center_size(rect.center(), Vec2::new(16.0, 12.0));
    let stroke = egui::Stroke::new(1.2, color);
    painter.rect_stroke(icon, 1.0, stroke, egui::StrokeKind::Inside);
    let x = match pane {
        Pane::Library => icon.left() + 5.0,
        Pane::Content => icon.center().x,
        Pane::Inspector => icon.right() - 5.0,
    };
    painter.line_segment(
        [Pos2::new(x, icon.top()), Pos2::new(x, icon.bottom())],
        stroke,
    );
    let name = match pane {
        Pane::Library => "library",
        Pane::Content => "content",
        Pane::Inspector => "inspector",
    };
    let label = format!("{} {name}", if open { "Hide" } else { "Show" });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    response.on_hover_text(label)
}

fn menu<R>(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
    active: bool,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> bool {
    let button = egui::Button::new(label).selected(active);
    let config = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let (_, inner) = egui::containers::menu::MenuButton::from_button(button)
        .config(config)
        .ui(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
            content(ui)
        });
    inner.is_some()
}

fn dash(value: &str) -> &str {
    if value.trim().is_empty() {
        "—"
    } else {
        value.trim()
    }
}

fn draw_party_menu(app: &mut DmApp, ui: &mut egui::Ui, open: &mut Option<String>) {
    let party: Vec<tableside_core::quick_links::QuickSheet> = app
        .campaign
        .as_ref()
        .map(tableside_core::quick_links::party)
        .unwrap_or_default();
    if party.is_empty() {
        ui.label("No Party sheets yet.");
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            egui::Grid::new("quick-party")
                .num_columns(4)
                .striped(true)
                .spacing([12.0, 5.0])
                .show(ui, |ui| {
                    ui.strong("Name");
                    ui.strong("AC");
                    ui.strong("DC");
                    ui.strong("PP");
                    ui.end_row();
                    for row in &party {
                        if ui
                            .add(
                                egui::Button::new(&row.name)
                                    .frame(false)
                                    .min_size(Vec2::new(230.0, 22.0)),
                            )
                            .clicked()
                        {
                            *open = Some(row.path.clone());
                            ui.close();
                        }
                        ui.label(dash(&row.ac));
                        ui.label(dash(&row.save_dc));
                        ui.label(dash(&row.passive_perception));
                        ui.end_row();
                    }
                });
        });
}

fn draw_npc_menu(
    app: &mut DmApp,
    ui: &mut egui::Ui,
    open: &mut Option<String>,
    portrait: &mut Option<(String, String)>,
) {
    let npcs = app
        .campaign
        .as_ref()
        .map(tableside_core::quick_links::npcs)
        .unwrap_or_default();
    if npcs.is_empty() {
        ui.label("No NPC sheets yet.");
        return;
    }
    ui.add(
        egui::TextEdit::singleline(&mut app.quick.npc_query)
            .hint_text("Filter…")
            .desired_width(f32::INFINITY),
    );
    let query = app.quick.npc_query.trim().to_lowercase();
    let shown: Vec<_> = npcs
        .iter()
        .filter(|n| n.name.to_lowercase().contains(&query))
        .cloned()
        .collect();
    if shown.is_empty() {
        ui.label("No matching NPCs");
    }
    let folder = app.campaign.as_ref().map(|c| c.folder.clone());
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            for row in shown {
                ui.horizontal(|ui| {
                    let texture = match (&folder, &row.portrait) {
                        (Some(folder), Some(image)) => {
                            app.textures.get(ui.ctx(), &folder.join(image))
                        }
                        _ => None,
                    };
                    if let Some(tex) = texture {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(28.0))).corner_radius(3.0));
                    }
                    let hint = if row.portrait.is_some() {
                        format!("Show {} on the player TV", row.name)
                    } else {
                        format!("{} has no portrait — open the sheet", row.name)
                    };
                    if ui
                        .add(
                            egui::Button::new(&row.name)
                                .frame(false)
                                .min_size(Vec2::new(190.0, 28.0)),
                        )
                        .on_hover_text(hint)
                        .clicked()
                    {
                        if let Some(image) = &row.portrait {
                            *portrait = Some((image.clone(), row.name.clone()));
                        } else {
                            *open = Some(row.path.clone());
                        }
                        ui.close();
                    }
                    if row.portrait.is_some() && ui.small_button("Open").clicked() {
                        *open = Some(row.path.clone());
                        ui.close();
                    }
                });
            }
        });
}

fn draw_conditions_menu(app: &mut DmApp, ui: &mut egui::Ui) {
    let conditions = app.quick_conditions();
    ui.add(
        egui::TextEdit::singleline(&mut app.quick.condition_query)
            .hint_text("Filter…")
            .desired_width(f32::INFINITY),
    );
    let query = app.quick.condition_query.trim().to_lowercase();
    for item in conditions.iter().filter(|c| {
        c.name.to_lowercase().contains(&query) || c.desc.to_lowercase().contains(&query)
    }) {
        let selected = app.quick.picked_condition.as_deref() == Some(item.id.as_str());
        if ui.selectable_label(selected, &item.name).clicked() {
            app.quick.picked_condition = if selected {
                None
            } else {
                Some(item.id.clone())
            };
        }
        if selected && !item.desc.is_empty() {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&item.desc)
                        .small()
                        .color(theme::muted()),
                )
                .wrap(),
            );
        }
    }
}

fn draw_skills_menu(app: &mut DmApp, ui: &mut egui::Ui) {
    let system = app
        .campaign
        .as_ref()
        .map(|c| c.system)
        .unwrap_or(SystemId::Dnd5e);
    if system != SystemId::Dnd5e {
        ui.label("Skills quick-reference is for D&D 5e.");
        return;
    }
    ui.add(
        egui::TextEdit::singleline(&mut app.quick.skill_query)
            .hint_text("Filter…")
            .desired_width(f32::INFINITY),
    );
    let query = app.quick.skill_query.trim().to_lowercase();
    for item in calendar::quick_data().skills.iter().filter(|s| {
        s.name.to_lowercase().contains(&query)
            || s.ability.to_lowercase().contains(&query)
            || s.used_for.to_lowercase().contains(&query)
    }) {
        let selected = app.quick.picked_skill.as_deref() == Some(item.id.as_str());
        if ui.selectable_label(selected, item.name.as_str()).clicked() {
            app.quick.picked_skill = if selected {
                None
            } else {
                Some(item.id.clone())
            };
        }
        if selected {
            ui.label(
                egui::RichText::new(&item.used_for)
                    .small()
                    .color(theme::muted()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::collapse_blocked;
    use super::SessionMode;

    #[test]
    fn last_open_pane_cannot_collapse() {
        assert!(collapse_blocked([true, false, false], 0));
        assert!(!collapse_blocked([true, true, false], 0));
        assert!(collapse_blocked([false, true, false], 1));
        assert!(!collapse_blocked([true, false, true], 2));
    }

    #[test]
    fn session_mode_ids_round_trip() {
        for mode in [
            SessionMode::Prep,
            SessionMode::Session,
            SessionMode::Map,
            SessionMode::Custom,
        ] {
            assert_eq!(SessionMode::from_id(mode.id()), mode);
        }
    }

    #[test]
    fn expanded_library_hosts_the_dice_tray() {
        assert!(super::library_hosts_dice_tray(true));
        assert!(!super::library_hosts_dice_tray(false));
    }

    #[test]
    fn dice_drawer_covers_a_collapsed_library() {
        assert!(super::dice_drawer_should_show(true, false));
        assert!(!super::dice_drawer_should_show(true, true));
        assert!(!super::dice_drawer_should_show(false, false));
        assert!(!super::dice_drawer_should_show(false, true));
    }
}
