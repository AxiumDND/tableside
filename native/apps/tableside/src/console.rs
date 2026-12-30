//! DM console settings, campaign management, files, search, and shortcuts.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};
use tableside_core::files::{self, ArtChoice, FileSearchHit, NewNote};
use tableside_core::settings::{self, Currency};

use super::*;

#[path = "console_lookup.rs"]
mod lookup_panel;

#[derive(Clone)]
struct DraggedFile(String);

#[derive(Clone)]
enum FileAction {
    Open(String),
    Create { folder: String, template: String },
    NewFolder(String),
    Duplicate(String),
    Rename(String),
    Move { from: String, to: String },
    Delete(String),
    Import { folder: String, art: bool },
    Reveal(String),
}

enum Dialog {
    Create {
        folder: String,
        template: String,
        name: String,
        art: ArtChoice,
        map_kind: String,
        shop_type: String,
    },
    NewFolder {
        folder: String,
        name: String,
    },
    Duplicate {
        from: String,
        name: String,
    },
    Rename {
        from: String,
        name: String,
    },
    Delete {
        path: String,
    },
    NewCampaign {
        system: SystemId,
        theme: String,
        name: String,
    },
    DiscardEdits,
}

pub(in crate::app) struct ConsoleState {
    pub(super) prefs: Value,
    pub(super) campaign_prefs: Value,
    dialog: Option<Dialog>,
    dialog_error: String,
    dialog_focus: bool,
    search_focus: bool,
    pub(in crate::app) lookup_focus: bool,
    search_content: bool,
    pub(super) search_cache: Option<(String, bool, Vec<FileSearchHit>)>,
    expanded: HashSet<String>,
    collapsed: HashSet<String>,
    revealed: Option<String>,
    pub(super) currencies: Vec<Currency>,
    pub(super) campaign_name: String,
    lookup: lookup_panel::LookupState,
    last_layout: Option<(bool, bool, String)>,
    last_mode: Option<bool>,
    pub(super) art_textures: HashMap<PathBuf, Option<egui::TextureHandle>>,
    pub(super) classic_style: Option<Arc<egui::Style>>,
    pub(super) file_kinds: HashMap<String, tableside_core::combat_sheet::NoteKind>,
}

impl Default for ConsoleState {
    fn default() -> Self {
        Self {
            prefs: json!({}),
            campaign_prefs: json!({}),
            dialog: None,
            dialog_error: String::new(),
            dialog_focus: false,
            search_focus: false,
            lookup_focus: false,
            search_content: true,
            search_cache: None,
            expanded: HashSet::new(),
            collapsed: HashSet::new(),
            revealed: None,
            currencies: settings::default_currencies(),
            campaign_name: String::new(),
            lookup: Default::default(),
            last_layout: None,
            last_mode: None,
            art_textures: HashMap::new(),
            classic_style: None,
            file_kinds: HashMap::new(),
        }
    }
}

fn open_os_path(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(path).spawn().map(|_| ())
}

fn panel_name(right: RightPanel) -> &'static str {
    match right {
        RightPanel::Combat => "combat",
        RightPanel::Music => "music",
        RightPanel::Lookup | RightPanel::Tool(_) => "tools",
        RightPanel::Settings => "help",
    }
}

impl DmApp {
    pub(super) fn init_console(&mut self, ctx: &egui::Context) {
        self.console.classic_style = Some(ctx.global_style());
        self.console.prefs = settings::app_settings(&self.data_dir);
        let prefs = self.console.prefs.clone();
        self.restore_workspace();
        match prefs.get("rightPanel") {
            Some(Value::Null) => self.show_right = false,
            Some(Value::String(panel)) => {
                self.right = match panel.as_str() {
                    "music" => RightPanel::Music,
                    "tools" | "lookup" => prefs["toolsTab"]
                        .as_str()
                        .and_then(dm_tools::DmTool::from_id)
                        .filter(|_| panel == "tools")
                        .map(RightPanel::Tool)
                        .unwrap_or(RightPanel::Lookup),
                    "help" => RightPanel::Settings,
                    _ => RightPanel::Combat,
                };
                self.show_right = true;
            }
            _ => {}
        }
        self.ensure_pane_open();
        let zoom = prefs["consoleZoom"].as_f64().unwrap_or(1.0) as f32;
        ctx.set_zoom_factor(zoom.clamp(0.7, 1.6));
        self.console_campaign_loaded();
        self.console.last_layout = Some(self.layout_snapshot());
        self.console.last_mode = Some(self.mode == TableMode::Vtt);
        self.sync_console(ctx);
    }

    pub(super) fn console_campaign_loaded(&mut self) {
        self.console.search_cache = None;
        self.console.file_kinds.clear();
        self.console.expanded.clear();
        self.console.collapsed.clear();
        self.console.revealed = None;
        self.file_query.clear();
        if let Some(campaign) = &self.campaign {
            let folder = campaign.folder.clone();
            let name = campaign.name.clone();
            let system = campaign.system;
            self.console.campaign_prefs = settings::campaign_settings(&folder);
            self.console.currencies = settings::campaign_currencies(&folder);
            self.console.campaign_name = name.clone();
            let result = settings::remember_recent(&self.data_dir, &folder, &name);
            self.report_settings(result);
            self.load_lookup(system);
        } else {
            self.console.campaign_prefs = json!({});
            self.console.campaign_name.clear();
        }
    }

    pub(in crate::app) fn report_settings(&mut self, result: std::io::Result<()>) {
        if let Err(error) = result {
            self.status = format!("Could not save settings: {error}");
        }
        self.console.prefs = settings::app_settings(&self.data_dir);
    }

    pub(super) fn set_pref(&mut self, key: &str, value: Value) {
        let result = settings::save_setting(&self.data_dir, key, value);
        self.report_settings(result);
    }

    fn pref_bool(&self, key: &str, default: bool) -> bool {
        self.console.prefs[key].as_bool().unwrap_or(default)
    }

    pub(super) fn set_campaign_pref(&mut self, key: &str, value: Value) {
        let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        match settings::save_campaign_setting(&folder, key, value.clone()) {
            Ok(()) => {
                self.console.campaign_prefs = settings::campaign_settings(&folder);
                if key == "theme" {
                    if let Some(campaign) = self.campaign.as_mut() {
                        campaign.theme = value.as_str().unwrap_or("classic").to_string();
                    }
                }
            }
            Err(error) => self.status = format!("Could not save campaign settings: {error}"),
        }
    }

    pub(super) fn console_theme(&self) -> String {
        self.console.campaign_prefs["theme"]
            .as_str()
            .filter(|t| settings::is_theme(t))
            .or_else(|| {
                self.console.prefs["theme"]
                    .as_str()
                    .filter(|t| settings::is_theme(t))
            })
            .unwrap_or("classic")
            .to_string()
    }

    fn layout_snapshot(&self) -> (bool, bool, String) {
        let panel = match self.right {
            RightPanel::Tool(tool) => format!("tools:{}", tool.id()),
            right => panel_name(right).to_string(),
        };
        (self.show_left, self.show_right, panel)
    }

    pub(super) fn sync_console(&mut self, ctx: &egui::Context) {
        crate::dice3d::sync_preference(ctx, &self.console.prefs);
        let theme = self.console_theme();
        if theme::active() != theme {
            theme::apply_palette(ctx, &theme);
            ctx.request_repaint();
        }
        let holo = theme == "scifi"
            && self.console.campaign_prefs["holoPortraits"].as_bool() != Some(false);
        let previous_hide = theme::hide_bundled();
        theme::set_artwork(self.pref_bool("hideNpcPortraits", false), holo);
        if previous_hide != theme::hide_bundled() {
            self.publish_shown_map();
        }

        let layout = self.layout_snapshot();
        if let Some(previous) = &self.console.last_layout {
            if previous != &layout {
                let mut changes = Vec::new();
                if previous.0 != layout.0 {
                    changes.push(("showLeftSidebar", json!(layout.0)));
                }
                if previous.1 != layout.1 || previous.2 != layout.2 {
                    let panel = panel_name(self.right);
                    changes.push((
                        "rightPanel",
                        if layout.1 { json!(panel) } else { Value::Null },
                    ));
                    if layout.1 {
                        changes.push(("lastRightPanel", json!(panel)));
                    }
                    if layout.1 && panel == "tools" {
                        let tab = match self.right {
                            RightPanel::Tool(tool) => tool.id(),
                            _ => "lookup",
                        };
                        changes.push(("toolsTab", json!(tab)));
                    }
                }
                let result =
                    settings::patch_objects(&self.data_dir.join("settings.json"), &changes);
                self.report_settings(result);
                if layout.1 && self.right == RightPanel::Lookup {
                    self.reload_books();
                }
            }
        }
        self.console.last_layout = Some(layout);

        let vtt = self.mode == TableMode::Vtt;
        if self
            .console
            .last_mode
            .is_some_and(|previous| previous != vtt)
        {
            self.set_pref("tableMode", json!(if vtt { "vtt" } else { "table" }));
        }
        self.console.last_mode = Some(vtt);

        let padding = self.console.prefs["playerImagePadPct"]
            .as_f64()
            .map(|v| v.clamp(0.0, 20.0) as f32);
        {
            let mut player = self.player.lock();
            if player.image_pad_pct != padding {
                player.image_pad_pct = padding;
                self.host.set_player_state(player.clone());
            }
        }
    }

    pub(super) fn restore_tv_style(&self, ui: &mut egui::Ui) {
        if let Some(style) = &self.console.classic_style {
            ui.set_style(style.clone());
        }
    }

    /// Keep unsaved work before a file-management action changes the open note.
    pub(super) fn preserve_unsaved(&mut self) -> bool {
        if !self.note_dirty {
            return true;
        }
        self.save_note();
        if self.note_dirty {
            if !self.file_sync.conflict {
                self.status = "Could not save the open note. Save it before continuing.".into();
            }
            return false;
        }
        true
    }

    pub(super) fn folder_dialog(&self, title: &str) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if let Some(campaign) = &self.campaign {
            dialog = dialog.set_directory(&campaign.folder);
        }
        dialog
    }

    pub(super) fn open_chosen_campaign(&mut self, folder: PathBuf) {
        if !self.preserve_unsaved() {
            return;
        }
        match files::prepare_campaign(&folder, None) {
            Ok(()) => self.open_folder(folder),
            Err(error) => self.status = format!("Could not open that folder: {error}"),
        }
    }

    pub(super) fn console_request_discard(&mut self) {
        self.show_dialog(Dialog::DiscardEdits);
    }

    fn show_dialog(&mut self, dialog: Dialog) {
        self.console.dialog = Some(dialog);
        self.console.dialog_error.clear();
        self.console.dialog_focus = true;
    }

    pub(super) fn draw_campaign_menu(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Campaign", |ui| {
            *ui.visuals_mut() = ui.ctx().global_style().visuals.clone();
            let current = self
                .campaign
                .as_ref()
                .map(|c| c.folder.to_string_lossy().into_owned())
                .unwrap_or_default();
            let recent = settings::recent_campaigns(&self.data_dir);
            let others: Vec<_> = recent
                .into_iter()
                .filter(|r| !settings::same_folder(&r.folder, &current))
                .collect();
            if !others.is_empty() {
                ui.label(egui::RichText::new("Recent").small().color(theme::gold()));
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for item in others {
                            ui.horizontal(|ui| {
                                if ui.button(&item.name).on_hover_text(&item.folder).clicked() {
                                    ui.close();
                                    let folder = PathBuf::from(&item.folder);
                                    if folder.is_dir() {
                                        self.open_chosen_campaign(folder);
                                    } else {
                                        let result =
                                            settings::forget_recent(&self.data_dir, &item.folder);
                                        self.report_settings(result);
                                        self.status =
                                            format!("Campaign folder not found: {}", item.folder);
                                    }
                                }
                                if ui
                                    .small_button("×")
                                    .on_hover_text("Remove from recent campaigns")
                                    .clicked()
                                {
                                    let result =
                                        settings::forget_recent(&self.data_dir, &item.folder);
                                    self.report_settings(result);
                                }
                            });
                        }
                    });
                ui.separator();
            }
            if ui.button("Open campaign…").clicked() {
                ui.close();
                if let Some(folder) = self.folder_dialog("Open campaign folder").pick_folder() {
                    self.open_chosen_campaign(folder);
                }
            }
            if ui.button("New campaign…").clicked() {
                ui.close();
                self.show_dialog(Dialog::NewCampaign {
                    system: self.new_system,
                    theme: self.console_theme(),
                    name: String::new(),
                });
            }
            if ui.button("Open sample campaign").clicked() {
                ui.close();
                if self.preserve_unsaved() {
                    self.open_sample();
                }
            }
            if self.campaign.is_some() {
                ui.separator();
                if ui.button("Refresh files").clicked() {
                    ui.close();
                    self.refresh_files();
                }
                if ui.button("Open campaign folder").clicked() {
                    ui.close();
                    self.apply_file_action(FileAction::Reveal(String::new()));
                }
                if ui.button("Close campaign").clicked() {
                    ui.close();
                    self.close_campaign();
                }
            }
            ui.separator();
            if ui.button("Settings…").clicked() {
                ui.close();
                self.right = RightPanel::Settings;
                self.show_right = true;
            }
            if ui.button("Check for updates").clicked() {
                ui.close();
                self.start_update_check(true);
            }
        });
    }

    fn close_campaign(&mut self) {
        if !self.preserve_unsaved() {
            return;
        }
        self.reset_campaign_audio();
        self.publish_mixer();
        self.campaign = None;
        self.clear_open_file();
        self.note_history.clear();
        self.history_index = 0;
        self.host.set_campaign(None);
        self.audio_lib = AudioLibrary::default();
        self.reset_campaign_player();
        self.console_campaign_loaded();
        self.set_pref("campaignFolder", Value::Null);
        self.set_pref("lastOpenPath", Value::Null);
        self.status = "Campaign closed.".into();
    }

    pub(super) fn reset_campaign_player(&mut self) {
        let title = self
            .campaign
            .as_ref()
            .map(|c| c.name.clone())
            .unwrap_or_else(|| APP_NAME.to_string());
        let mut player = self.player.lock();
        let padding = player.image_pad_pct;
        *player = PlayerState {
            campaign_title: title,
            image_pad_pct: padding,
            ..Default::default()
        };
        if let Some(campaign) = &self.campaign {
            player.apply_combat(&campaign.combat, campaign.system);
        }
        self.shown_map = None;
        self.hourglass_until = None;
        self.host.set_player_state(player.clone());
    }

    pub(super) fn clear_open_file(&mut self) {
        self.open_path = None;
        self.note_text.clear();
        self.note_dirty = false;
        self.editing = false;
        self.file_sync.conflict = false;
        self.map_editor.dirty = false;
        self.map_data = None;
        self.fog_cells.clear();
        self.selected_image = None;
        if self.campaign.is_some() {
            self.set_pref("lastOpenPath", Value::Null);
        }
    }

    fn refresh_files(&mut self) {
        self.reload_campaign();
        self.console.search_cache = None;
        self.console.file_kinds.clear();
        self.textures.inner.clear();
        let Some(campaign) = &self.campaign else {
            return;
        };
        self.console.campaign_prefs = settings::campaign_settings(&campaign.folder);
        if let Some(path) = self.open_path.clone() {
            let folder = campaign.folder.clone();
            self.refresh_open_file(&folder, &path);
        }
    }

    pub(super) fn focus_file_search(&mut self) {
        self.show_left = true;
        self.show_center = true;
        self.show_file_search = true;
        self.console.search_focus = true;
    }

    pub(in crate::app) fn draw_files_header(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding = Vec2::new(7.0, 3.0);
            theme::heading(ui, "Files", 18.0);
            let label = if self.show_file_search {
                "Hide search"
            } else {
                "Search"
            };
            if ui
                .button(label)
                .on_hover_text("Search campaign files (Ctrl+F or /)")
                .clicked()
            {
                if self.show_file_search {
                    self.show_file_search = false;
                    self.file_query.clear();
                } else {
                    self.focus_file_search();
                }
            }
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
            if self.campaign.is_some() {
                ui.menu_button("Add", |ui| {
                    let folder = self
                        .open_path
                        .as_deref()
                        .map(files::parent)
                        .unwrap_or("")
                        .to_string();
                    // Offer every template here, placing typed notes in their usual folder.
                    self.folder_menu(ui, "", &mut actions, true);
                    ui.separator();
                    if !folder.is_empty() {
                        ui.label(
                            egui::RichText::new(format!("Current folder: {folder}"))
                                .small()
                                .color(theme::muted()),
                        );
                        if ui.button("New note in current folder…").clicked() {
                            actions.push(FileAction::Create {
                                folder: folder.clone(),
                                template: "blank".into(),
                            });
                            ui.close();
                        }
                        if ui.button("Add files to current folder…").clicked() {
                            actions.push(FileAction::Import {
                                folder: folder.clone(),
                                art: false,
                            });
                            ui.close();
                        }
                    }
                });
            }
        });
        if let Some(campaign) = &self.campaign {
            let count = files::flatten_files(&campaign.tree).len();
            let response = ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "{} · {count} files · right-click to add",
                        campaign.name
                    ))
                    .small()
                    .color(theme::muted()),
                )
                .wrap()
                .sense(Sense::click()),
            );
            response.context_menu(|ui| self.folder_menu(ui, "", &mut actions, false));
        }
        if self.show_file_search {
            ui.horizontal(|ui| {
                let width = (ui.available_width()
                    - if self.file_query.is_empty() {
                        12.0
                    } else {
                        48.0
                    })
                .max(60.0);
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.file_query)
                        .id(egui::Id::unique("campaign-file-search"))
                        .hint_text("Search notes, maps, art…")
                        .desired_width(width),
                );
                if self.console.search_focus {
                    response.request_focus();
                    let mut state =
                        egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::select_all_str(
                            &self.file_query,
                        )));
                    state.store(ui.ctx(), response.id);
                    self.console.search_focus = false;
                }
                if !self.file_query.is_empty()
                    && ui.small_button("×").on_hover_text("Clear search").clicked()
                {
                    self.file_query.clear();
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.update_search_cache();
                    if let Some(first) = self
                        .console
                        .search_cache
                        .as_ref()
                        .and_then(|(_, _, hits)| hits.first())
                    {
                        actions.push(FileAction::Open(first.node.relative_path.clone()));
                    }
                }
            });
            ui.checkbox(&mut self.console.search_content, "Include note text");
            self.update_search_cache();
            if !self.file_query.trim().is_empty() {
                let count = self
                    .console
                    .search_cache
                    .as_ref()
                    .map(|c| c.2.len())
                    .unwrap_or(0);
                let text = if count == 0 {
                    "No matches".to_string()
                } else if count == 1 {
                    "1 match".to_string()
                } else {
                    format!("{count} matches")
                };
                ui.label(egui::RichText::new(text).small().color(theme::muted()));
            }
        }
        for action in actions {
            self.apply_file_action(action);
        }
    }

    fn update_search_cache(&mut self) {
        let query = self.file_query.clone();
        let content = self.console.search_content;
        let valid = self
            .console
            .search_cache
            .as_ref()
            .is_some_and(|(q, c, _)| *q == query && *c == content);
        if !valid {
            let hits = self
                .campaign
                .as_ref()
                .map(|c| files::search_files(c, &query, content))
                .unwrap_or_default();
            self.console.search_cache = Some((query, content, hits));
        }
    }

    pub(in crate::app) fn draw_file_tree(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        let Some(campaign) = &self.campaign else {
            ui.label(egui::RichText::new("Open a campaign to see files.").color(theme::muted()));
            return;
        };
        let tree = campaign.tree.clone();
        if self.console.revealed != self.open_path {
            self.console.revealed = self.open_path.clone();
            if let Some(path) = &self.open_path {
                let mut current = files::parent(path);
                while !current.is_empty() {
                    let name = current.rsplit('/').next().unwrap_or(current);
                    if tableside_core::layout::folder_reveals_open_file(current, name, Some(path)) {
                        self.console.collapsed.remove(current);
                        self.console.expanded.insert(current.to_string());
                    }
                    current = files::parent(current);
                }
            }
        }
        if self.show_file_search && !self.file_query.trim().is_empty() {
            self.update_search_cache();
            let hits = self
                .console
                .search_cache
                .as_ref()
                .map(|c| c.2.clone())
                .unwrap_or_default();
            if hits.is_empty() {
                ui.label(format!("No files match “{}”.", self.file_query.trim()));
            }
            for hit in hits {
                self.draw_file_row(ui, &hit.node, Some(&hit), &mut actions);
            }
        } else {
            for node in &tree {
                self.draw_tree_node(ui, node, &mut actions);
            }
        }
        let remaining = ui.available_rect_before_wrap();
        if remaining.height() > 4.0 {
            let response = ui.allocate_rect(remaining, Sense::click());
            response.context_menu(|ui| self.folder_menu(ui, "", &mut actions, false));
            if let Some(payload) = response.dnd_release_payload::<DraggedFile>() {
                actions.push(FileAction::Move {
                    from: payload.0.clone(),
                    to: String::new(),
                });
            }
        }
        for action in actions {
            self.apply_file_action(action);
        }
    }

    fn draw_tree_node(
        &mut self,
        ui: &mut egui::Ui,
        node: &CampaignTreeNode,
        actions: &mut Vec<FileAction>,
    ) {
        if node.kind != "dir" {
            self.draw_file_row(ui, node, None, actions);
            return;
        }
        let path = &node.relative_path;
        let open = self.console.expanded.contains(path) && !self.console.collapsed.contains(path);
        let label = format!("{} {}", if open { "▾" } else { "▸" }, node.name);
        let response = ui.add(
            egui::Button::new(egui::RichText::new(label).family(theme::bold()))
                .frame(false)
                .truncate()
                .sense(Sense::click_and_drag()),
        );
        if response.clicked() {
            if open {
                self.console.expanded.remove(path);
                self.console.collapsed.insert(path.clone());
            } else {
                self.console.expanded.insert(path.clone());
                self.console.collapsed.remove(path);
            }
        }
        response.dnd_set_drag_payload(DraggedFile(path.clone()));
        if response.dnd_hover_payload::<DraggedFile>().is_some() {
            ui.painter().rect_stroke(
                response.rect,
                3,
                egui::Stroke::new(1.0, theme::gold()),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(payload) = response.dnd_release_payload::<DraggedFile>() {
            actions.push(FileAction::Move {
                from: payload.0.clone(),
                to: path.clone(),
            });
        }
        response.context_menu(|ui| {
            self.folder_menu(ui, path, actions, false);
            ui.separator();
            self.organize_menu(ui, path, actions);
        });
        if open {
            ui.indent(("folder", path), |ui| {
                if let Some(children) = &node.children {
                    for child in children {
                        self.draw_tree_node(ui, child, actions);
                    }
                }
            });
        }
    }

    fn draw_file_row(
        &mut self,
        ui: &mut egui::Ui,
        node: &CampaignTreeNode,
        hit: Option<&FileSearchHit>,
        actions: &mut Vec<FileAction>,
    ) {
        let ext = node.ext.clone().unwrap_or_default();
        let selected = self.open_path.as_deref() == Some(node.relative_path.as_str());
        ui.horizontal_top(|ui| {
            if is_image_ext(&ext) {
                let full = self
                    .campaign
                    .as_ref()
                    .map(|c| c.folder.join(&node.relative_path));
                let visible =
                    ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, Vec2::new(28.0, 28.0)));
                if let Some(full) = full.filter(|_| visible) {
                    if let Some(tex) = self.art_texture(ui.ctx(), &full, 64) {
                        ui.add(egui::Image::new((tex.id(), Vec2::splat(24.0))).corner_radius(3));
                    } else {
                        file_badge(ui, &ext);
                    }
                } else {
                    file_badge(ui, &ext);
                }
            } else if is_note_ext(&ext) || ext.eq_ignore_ascii_case(".json") {
                let kind = self.file_tree_kind(&node.relative_path);
                file_kind_icon(ui, kind, &ext);
            } else {
                file_badge(ui, &ext);
            }
            ui.vertical(|ui| {
                let response = ui
                    .add(
                        egui::Button::selectable(selected, files::search_display_name(&node.name))
                            .truncate()
                            .sense(Sense::click_and_drag()),
                    )
                    .on_hover_text(&node.relative_path);
                if selected && theme::ornate() {
                    let color = if theme::active() == "scifi" {
                        theme::gold()
                    } else {
                        theme::selected_accent()
                    };
                    theme::paint_selected_rail(ui.painter(), response.rect, color);
                }
                if response.clicked() {
                    actions.push(FileAction::Open(node.relative_path.clone()));
                }
                response.dnd_set_drag_payload(DraggedFile(node.relative_path.clone()));
                response.context_menu(|ui| {
                    let path = node.relative_path.clone();
                    let folder = files::parent(&path).to_string();
                    menu_action(ui, actions, "Open", FileAction::Open(path.clone()));
                    menu_action(
                        ui,
                        actions,
                        "Duplicate…",
                        FileAction::Duplicate(path.clone()),
                    );
                    self.organize_menu(ui, &path, actions);
                    ui.separator();
                    if files::folder_uses_art(&folder) {
                        menu_action(
                            ui,
                            actions,
                            "Add art here…",
                            FileAction::Import {
                                folder: folder.clone(),
                                art: true,
                            },
                        );
                    }
                    if !files::file_name(&folder).eq_ignore_ascii_case("art") {
                        menu_action(
                            ui,
                            actions,
                            "Add files here…",
                            FileAction::Import { folder, art: false },
                        );
                    }
                    menu_action(ui, actions, "Delete…", FileAction::Delete(path));
                });
                if let Some(hit) = hit {
                    let folder = files::parent(&node.relative_path).replace('/', " / ");
                    if !folder.is_empty() {
                        ui.label(egui::RichText::new(folder).small().color(theme::muted()));
                    }
                    if let Some(snippet) = &hit.snippet {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(snippet)
                                    .small()
                                    .italics()
                                    .color(theme::muted()),
                            )
                            .wrap(),
                        );
                    }
                }
            });
        });
    }

    fn folder_menu(
        &self,
        ui: &mut egui::Ui,
        folder: &str,
        actions: &mut Vec<FileAction>,
        route_templates: bool,
    ) {
        if files::file_name(folder).eq_ignore_ascii_case("art") {
            menu_action(
                ui,
                actions,
                "Add art…",
                FileAction::Import {
                    folder: folder.into(),
                    art: true,
                },
            );
            return;
        }
        if files::folder_kind(folder).as_deref() == Some("audio") {
            menu_action(
                ui,
                actions,
                "Add audio…",
                FileAction::Import {
                    folder: folder.into(),
                    art: false,
                },
            );
            menu_action(
                ui,
                actions,
                "New folder…",
                FileAction::NewFolder(folder.into()),
            );
            return;
        }
        for (template, title) in files::templates_for_folder(folder) {
            let mut target = folder.to_string();
            if route_templates {
                let default = match template {
                    "player" | "roster" => Some(("party", "Party")),
                    "npc" => Some(("npcs", "NPCs")),
                    "monster" => Some(("bestiary", "Bestiary")),
                    "spell" => Some(("spells", "Spells")),
                    "gear" => Some(("gear", "Gear")),
                    "nightsheet" | "recap" => Some(("sessions", "Sessions")),
                    "map" => Some(("maps", "Maps")),
                    "place" | "shop" => Some(("places", "Places")),
                    "faction" => Some(("factions", "Factions")),
                    _ => None,
                };
                if let (Some((key, fallback)), Some(campaign)) = (default, &self.campaign) {
                    target = files::layout_folder(&campaign.folder, key, fallback);
                }
            }
            menu_action(
                ui,
                actions,
                &format!("{title}…"),
                FileAction::Create {
                    folder: target,
                    template: template.into(),
                },
            );
        }
        ui.separator();
        menu_action(
            ui,
            actions,
            "New folder…",
            FileAction::NewFolder(folder.into()),
        );
        if files::folder_uses_art(folder) {
            menu_action(
                ui,
                actions,
                "Add art…",
                FileAction::Import {
                    folder: folder.into(),
                    art: true,
                },
            );
        }
        menu_action(
            ui,
            actions,
            "Add files…",
            FileAction::Import {
                folder: folder.into(),
                art: false,
            },
        );
    }

    fn organize_menu(&self, ui: &mut egui::Ui, path: &str, actions: &mut Vec<FileAction>) {
        menu_action(ui, actions, "Rename…", FileAction::Rename(path.into()));
        ui.menu_button("Move to", |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    if let Some(campaign) = &self.campaign {
                        for folder in files::flatten_folders(&campaign.tree) {
                            if folder == path
                                || folder.starts_with(&format!("{path}/"))
                                || folder == files::parent(path)
                            {
                                continue;
                            }
                            let label = if folder.is_empty() {
                                "Campaign root"
                            } else {
                                &folder
                            };
                            menu_action(
                                ui,
                                actions,
                                label,
                                FileAction::Move {
                                    from: path.into(),
                                    to: folder.clone(),
                                },
                            );
                        }
                    }
                });
        });
        menu_action(
            ui,
            actions,
            "Show in file manager",
            FileAction::Reveal(path.into()),
        );
    }

    fn apply_file_action(&mut self, action: FileAction) {
        match action {
            FileAction::Open(path) => {
                if self.open_path.as_deref() != Some(path.as_str()) && !self.preserve_unsaved() {
                    return;
                }
                self.open_file(&path);
            }
            FileAction::Create { folder, template } => self.show_dialog(Dialog::Create {
                folder,
                template,
                name: String::new(),
                art: ArtChoice::Auto,
                map_kind: "battle".into(),
                shop_type: String::new(),
            }),
            FileAction::NewFolder(folder) => self.show_dialog(Dialog::NewFolder {
                folder,
                name: String::new(),
            }),
            FileAction::Duplicate(from) => {
                let name = format!("{} copy", files::stem(&from));
                self.show_dialog(Dialog::Duplicate { from, name });
            }
            FileAction::Rename(from) => {
                let is_dir = self
                    .campaign
                    .as_ref()
                    .is_some_and(|c| c.folder.join(&from).is_dir());
                let name = if is_dir {
                    files::file_name(&from).to_string()
                } else {
                    files::stem(&from)
                };
                self.show_dialog(Dialog::Rename { from, name });
            }
            FileAction::Delete(path) => self.show_dialog(Dialog::Delete { path }),
            FileAction::Move { from, to } => {
                if !self.preserve_unsaved() {
                    return;
                }
                let Some(root) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
                    return;
                };
                match files::move_into(&root, &from, &to) {
                    Ok(next) => self.after_move(&from, &next),
                    Err(error) => self.status = format!("Could not move that file: {error}"),
                }
            }
            FileAction::Import { folder, art } => {
                let mut dialog = self.folder_dialog(if art {
                    "Add art"
                } else {
                    "Add files to campaign"
                });
                if art {
                    dialog = dialog.add_filter(
                        "Images",
                        &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"],
                    );
                } else {
                    dialog = dialog.add_filter(
                        "Notes, art, and audio",
                        &[
                            "md", "markdown", "txt", "png", "jpg", "jpeg", "webp", "gif", "svg",
                            "pdf", "mp3", "ogg", "wav", "m4a", "flac", "webm", "aac", "mp4", "mov",
                            "m4v",
                        ],
                    );
                }
                if let Some(sources) = dialog.add_filter("All files", &["*"]).pick_files() {
                    self.import_files(&folder, sources, art);
                }
            }
            FileAction::Reveal(path) => {
                let Some(root) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
                    return;
                };
                let result = files::checked_path(&root, &path).and_then(|full| {
                    if full.is_dir() {
                        open_os_path(&full)
                    } else {
                        open_os_path(full.parent().unwrap_or(&root))
                    }
                });
                if let Err(error) = result {
                    self.status = format!("Could not open the folder: {error}");
                }
            }
        }
    }

    fn import_files(&mut self, folder: &str, sources: Vec<PathBuf>, art: bool) {
        if !self.preserve_unsaved() {
            return;
        }
        let Some(root) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        match files::import(&root, folder, &sources, art) {
            Ok(paths) => {
                self.reload_campaign();
                self.console.search_cache = None;
                if let Some(first) = paths.first() {
                    self.open_file(first);
                }
                self.status = format!(
                    "Added {} file{}.",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" }
                );
            }
            Err(error) => {
                self.reload_campaign();
                self.console.search_cache = None;
                self.status = format!("Could not add files: {error}");
            }
        }
    }

    fn after_move(&mut self, from: &str, to: &str) {
        let remap = |path: &str| -> String {
            if path == from {
                to.to_string()
            } else if let Some(rest) = path.strip_prefix(&format!("{from}/")) {
                format!("{to}/{rest}")
            } else {
                path.to_string()
            }
        };
        self.note_history = self.note_history.iter().map(|p| remap(p)).collect();
        self.shown_map = self.shown_map.as_deref().map(remap);
        if let Some(campaign) = self.campaign.as_mut() {
            let mut changed = false;
            for combatant in &mut campaign.combat.combatants {
                if let Some(source) = &mut combatant.source_id {
                    let next = remap(source);
                    if next != *source {
                        *source = next;
                        changed = true;
                    }
                }
            }
            if changed {
                let _ = save_combat(&campaign.folder, &campaign.combat);
            }
        }
        self.reload_campaign();
        self.console.search_cache = None;
        self.textures.inner.clear();
        if let Some(open) = self.open_path.clone() {
            let next = remap(&open);
            self.navigating_history = true;
            self.open_file(&next);
            self.navigating_history = false;
        }
        self.console.expanded.insert(files::parent(to).to_string());
        self.status = format!("Moved to {to}.");
    }

    pub(in crate::app) fn go_next_file(&mut self) {
        let next = self
            .campaign
            .as_ref()
            .zip(self.open_path.as_ref())
            .and_then(|(c, p)| files::next_file(c, p));
        if let Some(next) = next {
            self.apply_file_action(FileAction::Open(next));
        }
    }

    pub(super) fn draw_console_dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.console.dialog.take() else {
            return;
        };
        let mut submit = false;
        let mut cancel = false;
        let mut save_and_close = false;
        let focus = std::mem::take(&mut self.console.dialog_focus);
        let campaign = self.campaign.as_ref();
        let images: Vec<String> = campaign
            .map(|c| {
                files::flatten_files(&c.tree)
                    .into_iter()
                    .filter(|n| is_image_ext(n.ext.as_deref().unwrap_or("")))
                    .map(|n| n.relative_path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut images = images;
        images.sort_by_key(|p| (!p.to_lowercase().starts_with("maps/"), p.to_lowercase()));

        let modal = egui::Modal::new(egui::Id::unique("console-dialog")).show(ctx, |ui| {
            ui.set_width(440.0);
            let title = match &dialog {
                Dialog::Create { template, .. } => files::TEMPLATES
                    .iter()
                    .find(|(id, _)| *id == template)
                    .map(|(_, title)| *title)
                    .unwrap_or("New note"),
                Dialog::NewFolder { .. } => "New folder",
                Dialog::Duplicate { .. } => "Duplicate file",
                Dialog::Rename { .. } => "Rename",
                Dialog::Delete { .. } => "Delete file",
                Dialog::NewCampaign { .. } => "New campaign",
                Dialog::DiscardEdits => "Discard unsaved changes?",
            };
            theme::heading(ui, title, 20.0);
            ui.add_space(4.0);
            let mut name_field: Option<&mut String> = None;
            match &mut dialog {
                Dialog::Create { folder, name, .. } => {
                    ui.label(
                        egui::RichText::new(format!(
                            "Folder: {}",
                            if folder.is_empty() {
                                "Campaign root"
                            } else {
                                folder.as_str()
                            }
                        ))
                        .color(theme::muted()),
                    );
                    name_field = Some(name);
                }
                Dialog::NewFolder { name, .. }
                | Dialog::Duplicate { name, .. }
                | Dialog::Rename { name, .. }
                | Dialog::NewCampaign { name, .. } => name_field = Some(name),
                Dialog::Delete { path } => {
                    ui.label(format!(
                        "Remove {} from this campaign. This cannot be undone.",
                        files::file_name(path)
                    ));
                }
                Dialog::DiscardEdits => {
                    ui.label("The open note has changes that have not been saved.");
                }
            }
            if let Some(name) = name_field {
                let response = ui.add(
                    egui::TextEdit::singleline(name)
                        .id(egui::Id::unique("console-dialog-name"))
                        .hint_text(if matches!(title, "New campaign") {
                            "Campaign name (optional)"
                        } else {
                            "Name"
                        })
                        .desired_width(f32::INFINITY),
                );
                if focus {
                    response.request_focus();
                    let mut state =
                        egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::select_all_str(name)));
                    state.store(ui.ctx(), response.id);
                }
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
            }
            match &mut dialog {
                Dialog::Create {
                    template,
                    art,
                    map_kind,
                    shop_type,
                    ..
                } => {
                    if template == "shop" && campaign.is_some_and(|c| c.system == SystemId::Dnd5e) {
                        ui.add_space(4.0);
                        ui.label("Shop type");
                        let catalogs = tableside_core::shop::catalogs();
                        let selected = catalogs
                            .iter()
                            .find(|c| c.id == *shop_type)
                            .map(|c| c.title.clone())
                            .unwrap_or_else(|| "Automatic".into());
                        let mut changed = false;
                        egui::ComboBox::from_id_salt("new-shop-type")
                            .selected_text(selected)
                            .width(400.0)
                            .show_ui(ui, |ui| {
                                changed |= ui
                                    .selectable_value(shop_type, String::new(), "Automatic")
                                    .changed();
                                for c in catalogs {
                                    changed |= ui
                                        .selectable_value(shop_type, c.id.clone(), &c.title)
                                        .changed();
                                }
                            });
                        if changed && matches!(art, ArtChoice::Auto | ArtChoice::Stock(_)) {
                            *art = if shop_type.is_empty() {
                                ArtChoice::Auto
                            } else if theme::hide_bundled() {
                                ArtChoice::None
                            } else {
                                ArtChoice::Stock(shop_type.clone())
                            };
                        }
                        ui.label(
                            egui::RichText::new(
                                "Stock and services are generated for this shop type.",
                            )
                            .small()
                            .color(theme::muted()),
                        );
                    }
                    if template == "map" {
                        ui.horizontal(|ui| {
                            ui.label("Map type");
                            for (id, label) in [
                                ("battle", "Battle"),
                                ("region", "Region"),
                                ("world", "World"),
                            ] {
                                ui.selectable_value(map_kind, id.to_string(), label);
                            }
                        });
                    }
                    if template == "map" || files::accepts_portrait(template) {
                        ui.add_space(4.0);
                        ui.label(if template == "map" {
                            "Map image"
                        } else {
                            "Artwork (optional)"
                        });
                        let selected = match art {
                            ArtChoice::Auto => "Automatic".to_string(),
                            ArtChoice::None => "None".to_string(),
                            ArtChoice::Existing(path) => path.clone(),
                            ArtChoice::Import(path) => {
                                files::file_name(&path.to_string_lossy()).to_string()
                            }
                            ArtChoice::Stock(id) => id.clone(),
                        };
                        egui::ComboBox::from_id_salt("new-note-art")
                            .selected_text(selected)
                            .width(400.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(art, ArtChoice::Auto, "Automatic");
                                ui.selectable_value(art, ArtChoice::None, "None");
                                for item in files::stock_art(template) {
                                    ui.selectable_value(
                                        art,
                                        ArtChoice::Stock(item.id.clone()),
                                        format!("Stock: {}", item.title),
                                    );
                                }
                                for image in &images {
                                    ui.selectable_value(
                                        art,
                                        ArtChoice::Existing(image.clone()),
                                        image,
                                    );
                                }
                            });
                        if ui.button("Load image…").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter(
                                    "Images",
                                    &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg"],
                                )
                                .pick_file()
                            {
                                *art = ArtChoice::Import(path);
                            }
                        }
                    }
                }
                Dialog::NewCampaign {
                    system,
                    theme: chosen,
                    ..
                } => {
                    ui.add_space(4.0);
                    ui.label("Game system");
                    for id in [SystemId::Dnd5e, SystemId::Pf2e, SystemId::V5] {
                        let pack = tableside_core::lookup::system_pack(id);
                        ui.radio_value(system, id, pack["label"].as_str().unwrap_or(id.label()));
                        ui.label(
                            egui::RichText::new(pack["blurb"].as_str().unwrap_or(""))
                                .small()
                                .color(theme::muted()),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label("Campaign look");
                    ui.horizontal_wrapped(|ui| {
                        for (id, label, blurb) in settings::THEMES {
                            ui.selectable_value(chosen, id.to_string(), label)
                                .on_hover_text(blurb);
                        }
                    });
                }
                _ => {}
            }
            if !self.console.dialog_error.is_empty() {
                ui.colored_label(theme::blood(), &self.console.dialog_error);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (label, enabled) = match &dialog {
                    Dialog::Create { name, .. } | Dialog::NewFolder { name, .. } => {
                        ("Create", !name.trim().is_empty())
                    }
                    Dialog::Duplicate { name, .. } => ("Duplicate", !name.trim().is_empty()),
                    Dialog::Rename { name, .. } => ("Rename", !name.trim().is_empty()),
                    Dialog::Delete { .. } => ("Delete", true),
                    Dialog::NewCampaign { .. } => ("Choose folder…", true),
                    Dialog::DiscardEdits => ("Discard changes", true),
                };
                if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                    submit = true;
                }
                if matches!(dialog, Dialog::DiscardEdits) && ui.button("Save").clicked() {
                    save_and_close = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || modal.should_close() {
            self.console.dialog_error.clear();
            return;
        }
        if save_and_close {
            self.save_note();
            if self.note_dirty {
                self.console.dialog_error = "Could not save the note.".into();
                self.console.dialog = Some(dialog);
            }
            return;
        }
        if !submit {
            self.console.dialog = Some(dialog);
            return;
        }
        match self.submit_dialog(&dialog) {
            Ok(true) => self.console.dialog_error.clear(),
            Ok(false) => self.console.dialog = Some(dialog),
            Err(error) => {
                self.console.dialog_error = error.to_string();
                self.console.dialog = Some(dialog);
            }
        }
    }

    fn submit_dialog(&mut self, dialog: &Dialog) -> std::io::Result<bool> {
        if let Dialog::DiscardEdits = dialog {
            if let Some(path) = self.open_path.clone() {
                self.discard_and_reopen(&path);
            }
            return Ok(true);
        }
        if !self.preserve_unsaved() {
            return Err(files::error("Could not save the open note."));
        }
        if let Dialog::NewCampaign {
            system,
            theme,
            name,
        } = dialog
        {
            let Some(folder) = self.folder_dialog("New campaign folder").pick_folder() else {
                return Ok(false);
            };
            files::prepare_campaign(&folder, Some((*system, theme, name)))?;
            self.new_system = *system;
            self.open_folder(folder);
            return Ok(true);
        }
        let campaign = self
            .campaign
            .as_ref()
            .ok_or_else(|| files::error("Open a campaign first."))?;
        let root = campaign.folder.clone();
        match dialog {
            Dialog::Create {
                folder,
                template,
                name,
                art,
                map_kind,
                shop_type,
            } => {
                let path = files::create_note_with_shop(
                    campaign,
                    NewNote {
                        folder,
                        name,
                        template,
                        art: art.clone(),
                        map_kind,
                        hide_bundled: self.pref_bool("hideNpcPortraits", false),
                    },
                    Some(shop_type.as_str()),
                )?;
                self.reload_campaign();
                self.open_file(&path);
                self.status = format!("Created {path}.");
            }
            Dialog::NewFolder { folder, name } => {
                let path = files::create_folder(&root, folder, name)?;
                self.reload_campaign();
                self.console.expanded.insert(folder.clone());
                self.console.expanded.insert(path.clone());
                self.status = format!("Created {path}.");
            }
            Dialog::Duplicate { from, name } => {
                let path = files::duplicate(&root, from, name)?;
                self.reload_campaign();
                self.open_file(&path);
                self.status = format!("Created {path}.");
            }
            Dialog::Rename { from, name } => {
                let path = files::rename(&root, from, name)?;
                self.after_move(from, &path);
            }
            Dialog::Delete { path } => {
                files::delete(&root, path)?;
                let current = self.open_path.clone();
                let history: Vec<String> = self.note_history.clone();
                let before = history
                    .iter()
                    .take(self.history_index)
                    .filter(|p| *p != path)
                    .count();
                self.note_history.retain(|p| p != path);
                self.history_index = before.min(self.note_history.len().saturating_sub(1));
                self.reload_campaign();
                if current.as_deref() == Some(path.as_str()) {
                    self.clear_open_file();
                }
                if self.shown_map.as_deref() == Some(path.as_str()) {
                    self.shown_map = None;
                }
                self.status = format!("Deleted {path}.");
            }
            Dialog::NewCampaign { .. } | Dialog::DiscardEdits => {}
        }
        self.console.search_cache = None;
        Ok(true)
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if dropped.is_empty() || self.campaign.is_none() {
            return;
        }
        let folder = self
            .open_path
            .as_deref()
            .map(files::parent)
            .unwrap_or("")
            .to_string();
        let files_only: Vec<PathBuf> = dropped.into_iter().filter(|p| p.is_file()).collect();
        if !files_only.is_empty() {
            let art = files::file_name(&folder).eq_ignore_ascii_case("art");
            self.import_files(&folder, files_only, art);
        }
    }

    fn art_texture(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        max: u32,
    ) -> Option<egui::TextureHandle> {
        let key = if max == 64 {
            path.with_file_name(format!(
                "{}.thumb",
                path.file_name().unwrap_or_default().to_string_lossy()
            ))
        } else {
            path.to_path_buf()
        };
        if let Some(tex) = self.console.art_textures.get(&key) {
            return tex.clone();
        }
        if self.console.art_textures.len() > 300 {
            self.console.art_textures.clear();
        }
        let texture = tableside_core::images::open(path).ok().map(|img| {
            let img = img.thumbnail(max, max).to_rgba8();
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [img.width() as usize, img.height() as usize],
                img.as_raw(),
            );
            ctx.load_texture(key.to_string_lossy(), color, Default::default())
        });
        self.console.art_textures.insert(key, texture.clone());
        texture
    }
}

impl DmApp {
    fn file_tree_kind(&mut self, path: &str) -> tableside_core::combat_sheet::NoteKind {
        if self.open_path.as_deref() == Some(path) {
            return tableside_core::combat_sheet::classify_campaign_file(path, &self.note_text);
        }
        if let Some(kind) = self.console.file_kinds.get(path).copied() {
            return kind;
        }
        let text = self
            .campaign
            .as_ref()
            .and_then(|campaign| read_note(&campaign.folder, path).ok())
            .unwrap_or_default();
        let kind = tableside_core::combat_sheet::classify_campaign_file(path, &text);
        self.console.file_kinds.insert(path.to_string(), kind);
        kind
    }
}

fn file_kind_icon(ui: &mut egui::Ui, kind: tableside_core::combat_sheet::NoteKind, ext: &str) {
    use tableside_core::combat_sheet::NoteKind;
    if !is_note_ext(ext) && kind == NoteKind::Note {
        file_badge(ui, ext);
        return;
    }
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 20.0), Sense::hover());
    let color = match kind {
        NoteKind::Pc => theme::gold(),
        NoteKind::Npc => theme::ink(),
        NoteKind::Monster => theme::blood(),
        NoteKind::Map => theme::moss(),
        NoteKind::Note => theme::muted(),
    };
    let stroke = egui::Stroke::new(1.2, color);
    let c = rect.center();
    let painter = ui.painter();
    match kind {
        NoteKind::Pc | NoteKind::Npc => {
            painter.circle_stroke(egui::pos2(c.x, c.y - 3.2), 3.1, stroke);
            painter.line_segment(
                [
                    egui::pos2(c.x - 5.0, c.y + 6.0),
                    egui::pos2(c.x - 3.4, c.y + 1.4),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x + 5.0, c.y + 6.0),
                    egui::pos2(c.x + 3.4, c.y + 1.4),
                ],
                stroke,
            );
            painter.hline((c.x - 5.0)..=(c.x + 5.0), c.y + 6.0, stroke);
            if kind == NoteKind::Pc {
                painter.circle_filled(egui::pos2(c.x, c.y - 3.2), 1.3, color);
            }
        }
        NoteKind::Monster => {
            painter.circle_stroke(c, 5.4, stroke);
            painter.line_segment(
                [
                    egui::pos2(c.x - 3.2, c.y - 4.6),
                    egui::pos2(c.x - 5.4, c.y - 7.2),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(c.x + 3.2, c.y - 4.6),
                    egui::pos2(c.x + 5.4, c.y - 7.2),
                ],
                stroke,
            );
            painter.circle_filled(egui::pos2(c.x - 1.8, c.y - 0.6), 0.9, color);
            painter.circle_filled(egui::pos2(c.x + 1.8, c.y - 0.6), 0.9, color);
        }
        NoteKind::Map => {
            let map = Rect::from_center_size(c, Vec2::new(12.0, 10.0));
            painter.rect_stroke(map, 1.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    egui::pos2(map.left() + 2.0, map.bottom() - 2.5),
                    egui::pos2(map.center().x, map.top() + 2.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    egui::pos2(map.center().x, map.top() + 2.5),
                    egui::pos2(map.right() - 2.0, map.bottom() - 3.0),
                ],
                stroke,
            );
        }
        NoteKind::Note => {
            let page = Rect::from_center_size(c, Vec2::new(10.0, 13.0));
            painter.rect_stroke(page, 1.0, stroke, egui::StrokeKind::Inside);
            painter.hline(
                (page.left() + 2.0)..=(page.right() - 2.0),
                page.top() + 4.0,
                stroke,
            );
            painter.hline(
                (page.left() + 2.0)..=(page.right() - 2.0),
                page.top() + 7.0,
                stroke,
            );
            painter.hline(
                (page.left() + 2.0)..=(page.right() - 3.5),
                page.top() + 10.0,
                stroke,
            );
        }
    }
    let label = match kind {
        NoteKind::Pc => "PC sheet",
        NoteKind::Npc => "NPC sheet",
        NoteKind::Monster => "Monster sheet",
        NoteKind::Map => "Map",
        NoteKind::Note => "Note",
    };
    response.on_hover_text(label);
}

fn file_badge(ui: &mut egui::Ui, ext: &str) {
    let badge = if is_note_ext(ext) {
        "md"
    } else {
        ext.trim_start_matches('.')
    };
    ui.add_sized(
        [28.0, 20.0],
        egui::Label::new(
            egui::RichText::new(badge.to_uppercase())
                .size(10.0)
                .color(theme::muted()),
        ),
    );
}

fn menu_action(ui: &mut egui::Ui, actions: &mut Vec<FileAction>, label: &str, action: FileAction) {
    if ui.button(label).clicked() {
        actions.push(action);
        ui.close();
    }
}

const SHORTCUTS: [(&str, &str); 20] = [
    ("Ctrl+K", "Command palette"),
    ("Ctrl+B", "Collapse or expand the library"),
    ("Ctrl+Shift+B", "Collapse or expand the inspector"),
    ("Ctrl+\\", "Collapse or expand the content pane"),
    ("Ctrl+F or /", "Search campaign files"),
    ("Ctrl+Shift+F", "Search Lookup"),
    ("Ctrl+O", "Open a campaign"),
    ("Ctrl+N", "Create a note"),
    ("Ctrl+,", "Open Help & settings"),
    ("Ctrl+S", "Save the note being edited"),
    ("Alt+← / mouse back", "Previous note"),
    ("Alt+→ / mouse forward", "Next file in the same folder"),
    ("Alt+S", "Show selected art to players"),
    ("Alt+I", "Show item, place, or spell details to players"),
    ("Alt+Shift+I", "Show details including GM-only notes"),
    ("Alt+X", "Clear player screen"),
    ("Alt+T", "Next combat turn"),
    ("Alt+Shift+T", "Previous combat turn"),
    ("Ctrl+= / Ctrl+- / Ctrl+0", "Zoom in, zoom out, reset zoom"),
    (
        "Esc",
        "Close a dialog, cancel editing, or clear and hide search",
    ),
];

impl DmApp {
    pub(in crate::app) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            theme::heading(ui, "Help & settings", 20.0);
            if ui.small_button("Close").clicked() {
                self.set_pane(Pane::Inspector, false);
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("settings-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::CollapsingHeader::new("Settings")
                    .default_open(true)
                    .show(ui, |ui| self.draw_general_settings(ui));
                egui::CollapsingHeader::new("Layout")
                    .default_open(false)
                    .show(ui, |ui| {
                        let mut library = self.show_left;
                        if ui.checkbox(&mut library, "Show library").changed() {
                            self.set_pane(Pane::Library, library);
                        }
                        let mut content = self.show_center;
                        if ui.checkbox(&mut content, "Show content").changed() {
                            self.set_pane(Pane::Content, content);
                        }
                        let mut inspector = self.show_right;
                        if ui.checkbox(&mut inspector, "Show inspector").changed() {
                            self.set_pane(Pane::Inspector, inspector);
                        }
                        let mut preview = self.preview_expanded;
                        if ui.checkbox(&mut preview, "Expand player preview").changed() {
                            self.preview_expanded = preview;
                        }
                        let mut zoom = ui.ctx().zoom_factor();
                        if ui
                            .add(egui::Slider::new(&mut zoom, 0.7..=1.6).step_by(0.1).text("Interface zoom"))
                            .changed()
                        {
                            ui.ctx().set_zoom_factor(zoom);
                            self.set_pref("consoleZoom", json!(zoom));
                        }
                    });
                egui::CollapsingHeader::new("Folders")
                    .default_open(false)
                    .show(ui, |ui| {
                        let mut folders: Vec<(&str, PathBuf)> = Vec::new();
                        if let Some(campaign) = &self.campaign {
                            folders.push(("Campaign folder", campaign.folder.clone()));
                        }
                        folders.push(("User data", self.data_dir.clone()));
                        folders.push(("Additional books", self.data_dir.join("Additional Books")));
                        if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
                            folders.push(("Application folder", dir));
                        }
                        for (label, path) in folders {
                            if ui.button(format!("Open {}", label.to_lowercase())).on_hover_text(path.display().to_string()).clicked() {
                                let result = if label == "Additional books" {
                                    tableside_core::books::ensure_home(&self.data_dir).and_then(|p| open_os_path(&p))
                                } else {
                                    open_os_path(&path)
                                };
                                if let Err(error) = result {
                                    self.status = format!("Could not open the folder: {error}");
                                }
                            }
                        }
                        if ui.button("Copy AI conversion guide").clicked() {
                            ui.ctx().copy_text(include_str!("../../../../docs/AI-CAMPAIGN.md").to_string());
                            self.status = "Copied the AI conversion guide.".into();
                        }
                    });
                egui::CollapsingHeader::new("Keyboard shortcuts")
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Grid::new("shortcut-list").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            for (key, description) in SHORTCUTS {
                                ui.monospace(key);
                                ui.label(description);
                                ui.end_row();
                            }
                        });
                    });
                egui::CollapsingHeader::new("Quick start")
                    .default_open(false)
                    .show(ui, |ui| help::draw(ui, "Quick start"));
                help::draw_additional(ui);
                egui::CollapsingHeader::new("Updates")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(format!("{APP_NAME} v{APP_VERSION}"));
                        ui.label(egui::RichText::new("Updates come from signed native releases.").small().color(theme::muted()));
                        let mut beta =
                            update::channel() == tableside_core::update::UpdateChannel::Beta;
                        if ui
                            .add_enabled(
                                self.install_rx.is_none(),
                                egui::Checkbox::new(&mut beta, "Include test (beta) updates"),
                            )
                            .changed()
                        {
                            let channel = if beta {
                                tableside_core::update::UpdateChannel::Beta
                            } else {
                                tableside_core::update::UpdateChannel::Stable
                            };
                            let result = tableside_core::settings::save_setting(
                                &self.data_dir,
                                "updateChannel",
                                json!(channel.as_str()),
                            );
                            let saved = result.is_ok();
                            self.report_settings(result);
                            if saved {
                                self.update_channel_changed();
                            }
                        }
                        ui.label(
                            egui::RichText::new("Also offer GitHub Pre-releases. Leave this off unless you want to try builds before they are marked Latest. Turning it off later does not roll you back.")
                                .small()
                                .color(theme::muted()),
                        );
                        if ui.button("Check for updates").clicked() {
                            self.start_update_check(true);
                        }
                    });
                help::footer(ui);
            });
    }

    fn draw_general_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Campaign look").family(theme::bold()));
        ui.label(
            egui::RichText::new(if self.campaign.is_some() {
                "Saved with this campaign. The player TV stays black."
            } else {
                "Saved as the default look for the console."
            })
            .small()
            .color(theme::muted()),
        );
        let current = self.console_theme();
        for (id, label, blurb) in settings::THEMES {
            if ui
                .radio(current == id, label)
                .on_hover_text(blurb)
                .clicked()
            {
                self.set_pref("theme", json!(id));
                if self.campaign.is_some() {
                    self.set_campaign_pref("theme", json!(id));
                    if id == "scifi" {
                        self.set_campaign_pref("holoPortraits", json!(true));
                    }
                    if id == "matrix" {
                        self.set_campaign_pref("digitalRain", json!(true));
                    }
                }
            }
        }
        if self.campaign.is_some() {
            if current == "scifi" {
                let mut on = self.console.campaign_prefs["holoPortraits"].as_bool() != Some(false);
                if ui.checkbox(&mut on, "Hologram portraits").changed() {
                    self.set_campaign_pref("holoPortraits", json!(on));
                }
            }
            if current == "matrix" {
                let mut on = self.console.campaign_prefs["digitalRain"].as_bool() != Some(false);
                if ui.checkbox(&mut on, "Falling code").changed() {
                    self.set_campaign_pref("digitalRain", json!(on));
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("Campaign").family(theme::bold()));
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 100.0).max(80.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.console.campaign_name)
                        .desired_width(width),
                );
                let changed = self
                    .campaign
                    .as_ref()
                    .is_some_and(|c| c.name != self.console.campaign_name.trim());
                if ui
                    .add_enabled(
                        changed && !self.console.campaign_name.trim().is_empty(),
                        egui::Button::new("Rename"),
                    )
                    .clicked()
                {
                    let name = self.console.campaign_name.trim().to_string();
                    self.set_campaign_pref("name", json!(name));
                    if let Some(campaign) = self.campaign.as_mut() {
                        campaign.name = name.clone();
                        let folder = campaign.folder.clone();
                        self.player.lock().campaign_title = name.clone();
                        self.host.set_player_state(self.player.lock().clone());
                        let result = settings::remember_recent(&self.data_dir, &folder, &name);
                        self.report_settings(result);
                    }
                }
            });
            if let Some(system) = self.campaign.as_ref().map(|c| c.system) {
                ui.label(
                    egui::RichText::new(format!("Game system: {}", system.label()))
                        .color(theme::muted()),
                );
            }
            ui.separator();
            ui.label(egui::RichText::new("Treasure currencies").family(theme::bold()));
            ui.label(
                egui::RichText::new("Coin denominations used by Treasure blocks.")
                    .small()
                    .color(theme::muted()),
            );
            let mut remove = None;
            let count = self.console.currencies.len();
            for (index, currency) in self.console.currencies.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 175.0).max(70.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut currency.label)
                            .hint_text("Name")
                            .desired_width(width),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut currency.abbr)
                            .hint_text("abbr")
                            .desired_width(48.0),
                    );
                    if ui
                        .add_enabled(count > 1, egui::Button::new("Remove").small())
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                self.console.currencies.remove(index);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add currency").clicked() {
                    let n = self.console.currencies.len() + 1;
                    self.console.currencies.push(Currency {
                        id: format!("coin-{n}"),
                        label: "New coin".into(),
                        abbr: "nc".into(),
                    });
                }
                if ui.button("Reset currencies").clicked() {
                    self.console.currencies = settings::default_currencies();
                }
                if ui.button("Save currencies").clicked() {
                    let normalized =
                        settings::normalize_currencies(&json!(self.console.currencies));
                    self.console.currencies = normalized.clone();
                    self.set_campaign_pref("currencies", json!(normalized));
                    self.status = "Saved treasure currencies.".into();
                }
            });
        }
        ui.separator();
        ui.label(egui::RichText::new("Artwork").family(theme::bold()));
        let mut hide = self.pref_bool("hideNpcPortraits", false);
        if ui.checkbox(&mut hide, "Hide bundled artwork").changed() {
            self.set_pref("hideNpcPortraits", json!(hide));
        }
        ui.label(
            egui::RichText::new("Hides bundled SRD illustrations and default portraits. Your own campaign art stays visible.")
                .small()
                .color(theme::muted()),
        );
        ui.separator();
        ui.label(egui::RichText::new("Player TV").family(theme::bold()));
        let mut padding = self.console.prefs["playerImagePadPct"]
            .as_f64()
            .unwrap_or(4.0)
            .clamp(0.0, 20.0) as i32;
        let response = ui.add(
            egui::Slider::new(&mut padding, 0..=20)
                .suffix("%")
                .text("Picture padding"),
        );
        if response.changed() {
            self.set_pref("playerImagePadPct", json!(padding));
        }
        ui.label(
            egui::RichText::new(
                "Black inset around pictures shown to players. Maps stay edge-to-edge.",
            )
            .small()
            .color(theme::muted()),
        );
        ui.separator();
        ui.label(egui::RichText::new("Dice").family(theme::bold()));
        let mut show_dice = self.pref_bool("showDiceToPlayers", true);
        if ui
            .checkbox(&mut show_dice, "Show rolls to players")
            .changed()
        {
            self.set_pref("showDiceToPlayers", json!(show_dice));
        }
        let mut sound = super::combat_panel::dice_sound_enabled(&self.console.prefs);
        if ui.checkbox(&mut sound, "Play roll sound").changed() {
            self.set_dice_sound(sound);
        }
        if let Some(preset) = crate::dice3d::picker(ui, &self.console.prefs) {
            self.set_pref("diceLookPreset", json!(preset));
            crate::dice3d::sync_preference(ui.ctx(), &self.console.prefs);
            ui.ctx().request_repaint();
        }
        let mut hold = self.console.prefs["boxOfDoomHoldSec"]
            .as_f64()
            .unwrap_or(15.0)
            .clamp(3.0, 120.0) as i32;
        if ui
            .add(
                egui::Slider::new(&mut hold, 3..=120)
                    .suffix(" s")
                    .text("Box of Doom hold"),
            )
            .changed()
        {
            self.set_pref("boxOfDoomHoldSec", json!(hold));
        }
    }

    pub(in crate::app) fn draw_digital_rain(&self, ui: &egui::Ui) {
        if self.console_theme() != "matrix"
            || self.console.campaign_prefs["digitalRain"].as_bool() == Some(false)
        {
            return;
        }
        let rect = ui.max_rect();
        let painter = ui.painter().with_clip_rect(rect);
        let time = ui.input(|i| i.time) as f32;
        let glyphs = [
            '0', '1', '2', '3', '4', '5', '7', '8', '9', 'A', 'C', 'E', 'F', 'K', 'Z',
        ];
        let columns = (rect.width() / 22.0).ceil() as usize;
        for column in 0..columns {
            let seed = (column as u32).wrapping_mul(2654435761);
            let speed = 18.0 + (seed % 31) as f32;
            let height = rect.height() + 180.0;
            let head = ((seed % 997) as f32 + time * speed) % height;
            for tail in 0..9 {
                let y = rect.top() + head - tail as f32 * 17.0;
                if y < rect.top() || y > rect.bottom() {
                    continue;
                }
                let glyph =
                    glyphs[((seed as usize / 7) + tail * 3 + (time * 2.0) as usize) % glyphs.len()];
                let alpha = (38.0 * (1.0 - tail as f32 / 9.0)) as u8;
                painter.text(
                    Pos2::new(rect.left() + column as f32 * 22.0 + 4.0, y),
                    egui::Align2::LEFT_TOP,
                    glyph,
                    egui::FontId::monospace(13.0),
                    Color32::from_rgba_unmultiplied(0, 255, 65, alpha),
                );
            }
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }

    pub(super) fn handle_console_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            return;
        }
        let pressed = |key: Key| ctx.input(|i| i.key_pressed(key));
        let modifiers = ctx.input(|i| i.modifiers);
        let command = modifiers.command || modifiers.ctrl;

        if self.console.dialog.is_some() {
            if pressed(Key::Escape) {
                self.console.dialog = None;
                self.console.dialog_error.clear();
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            }
            return;
        }

        if command && !modifiers.alt {
            if pressed(Key::S) && self.editing {
                self.save_note();
            }
            if pressed(Key::F) {
                if modifiers.shift {
                    self.right = RightPanel::Lookup;
                    self.show_right = true;
                    self.console.lookup_focus = true;
                } else {
                    self.focus_file_search();
                }
            }
            if pressed(Key::O) {
                if let Some(folder) = self.folder_dialog("Open campaign folder").pick_folder() {
                    self.open_chosen_campaign(folder);
                }
            }
            if pressed(Key::N) && self.campaign.is_some() {
                let folder = self
                    .open_path
                    .as_deref()
                    .map(files::parent)
                    .unwrap_or("")
                    .to_string();
                self.apply_file_action(FileAction::Create {
                    folder,
                    template: "blank".into(),
                });
            }
            if pressed(Key::Comma) {
                if self.show_right && self.right == RightPanel::Settings {
                    self.set_pane(Pane::Inspector, false);
                } else {
                    self.open_inspector(RightPanel::Settings);
                }
            }
            let zoom = ctx.zoom_factor();
            let next_zoom = if pressed(Key::Equals) || pressed(Key::Plus) {
                Some((zoom + 0.1).min(1.6))
            } else if pressed(Key::Minus) {
                Some((zoom - 0.1).max(0.7))
            } else if pressed(Key::Num0) {
                Some(1.0)
            } else {
                None
            };
            if let Some(zoom) = next_zoom {
                ctx.set_zoom_factor(zoom);
                self.set_pref("consoleZoom", json!(zoom));
            }
        }

        let typing = ctx.text_edit_focused();
        if pressed(Key::Escape) {
            if self.quick.settings.is_some() {
                if !egui::Popup::is_any_open(ctx) {
                    self.quick.settings = None;
                }
                return;
            }
            if egui::Popup::is_any_open(ctx)
                || (self.editing
                    && self.map_data.is_none()
                    && (self.editor.popup_open || ctx.any_popup_open()))
            {
                // The popup handles its own dismissal.
            } else if self.update_prompt {
                self.update_prompt = false;
            } else if self.editing {
                if self.note_dirty {
                    self.show_dialog(Dialog::DiscardEdits);
                } else if let Some(path) = self.open_path.clone() {
                    self.navigating_history = true;
                    self.open_file(&path);
                    self.navigating_history = false;
                }
            } else if self.show_file_search {
                self.map_editor.cancel();
                let search_focused =
                    ctx.memory(|m| m.has_focus(egui::Id::unique("campaign-file-search")));
                if search_focused || !typing {
                    if !self.file_query.is_empty() {
                        self.file_query.clear();
                        self.console.search_focus = true;
                    } else {
                        self.show_file_search = false;
                    }
                }
            } else {
                self.map_editor.cancel();
            }
            return;
        }

        if typing {
            return;
        }
        if pressed(Key::Slash) && !command && !modifiers.alt && !modifiers.shift {
            self.focus_file_search();
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t == "/"));
            });
        }

        let (back, forward) = ctx.input(|i| {
            (
                i.pointer.button_released(egui::PointerButton::Extra1),
                i.pointer.button_released(egui::PointerButton::Extra2),
            )
        });
        let alt = modifiers.alt && !command;
        if back || (alt && pressed(Key::ArrowLeft)) {
            self.go_back();
        }
        if forward || (alt && pressed(Key::ArrowRight)) {
            self.go_next_file();
        }
        if !alt {
            return;
        }
        if pressed(Key::S) {
            self.show_to_players();
        }
        if pressed(Key::I) {
            self.show_handout(modifiers.shift);
        }
        if pressed(Key::X) {
            self.clear_display();
        }
        if pressed(Key::T) {
            let has_combat = self
                .campaign
                .as_ref()
                .is_some_and(|c| !c.combat.combatants.is_empty());
            if has_combat {
                if let Some(campaign) = self.campaign.as_mut() {
                    if modifiers.shift {
                        campaign.combat.previous_turn();
                    } else {
                        campaign.combat.next_turn();
                    }
                }
                self.right = RightPanel::Combat;
                self.show_right = true;
                self.persist_combat();
            }
        }
    }
}
