use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use parking_lot::Mutex;
use tableside_core::audio::{scan_audio, AudioLibrary};
use tableside_core::campaign::{
    copy_dir, first_note, load_campaign, read_note, resolve_map_image,
    resolve_note_link, sample_revision, save_combat, write_note, Campaign, CampaignTreeNode,
};
use tableside_core::combat::{Combatant, CombatantKind};
use tableside_core::fog::{decode_fog, encode_fog, fog_size_of, paint_fog_disk, DEFAULT_FOG_SIZE};
use tableside_core::layout::SystemId;
use tableside_core::layout::{is_image_ext, is_note_ext};
use tableside_core::lookup::LookupRecord;
use tableside_core::map::{extract_map_note, replace_map_fence, MapNoteData};
use tableside_core::paths::{
    find_sample_source, sample_working_path, tabledm_file_url, user_data_dir,
};
use tableside_core::player::{
    DiceThrow, PlayerBoxOfDoom, PlayerCrawl, PlayerGallery, PlayerGallerySlide, PlayerHourglass,
    PlayerHyperspace, PlayerLegend, PlayerPhone, PlayerState, PlayerVideo,
};
use tableside_core::scenes::{extract_scenes, scene_body, scene_images};
use tableside_core::settings::{
    read_electron_settings, remember_open_campaign, restored_campaign_folder, restored_note_path,
};
use tableside_core::update::UpdateOffer;
use tableside_core::version::{APP_NAME, APP_VERSION};
use tableside_core::vtt::MixerSnapshot;
use tableside_host::{show_map_data, HostHandle};

use crate::audio::MixerEngine;
use crate::theme::{self, gold, ink};
use crate::tv::draw_tv;
use crate::update::{self, UpdateCheck};
use crate::video::VideoPlayer;
use crate::webpane::WebPane;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TableMode {
    Table,
    Vtt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightPanel {
    Combat,
    Music,
    Lookup,
    Settings,
    Tool(dm_tools::DmTool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MapTool {
    Pan,
    FogCover,
    FogClear,
    Token,
    Pin,
}

pub struct TextureCache {
    inner: HashMap<PathBuf, egui::TextureHandle>,
    animations: HashMap<PathBuf, crate::animation::AnimatedTexture>,
}

impl TextureCache {
    pub(crate) fn new() -> Self {
        Self {
            inner: HashMap::new(),
            animations: HashMap::new(),
        }
    }

    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.inner.get(path) {
            if let Some(animation) = self.animations.get_mut(path) {
                if animation.texture.id() == tex.id() {
                    animation.update(ctx);
                }
            }
            return Some(tex.clone());
        }
        let bytes = if let Some(url) = tableside_core::remote_images::url_for_path(path) {
            let repaint = ctx.clone();
            let cached = tableside_core::remote_images::cached_or_fetch(&url, move || {
                repaint.request_repaint();
                repaint.request_repaint_of(egui::ViewportId::from_hash_of("tableside-tv"));
            })?;
            fs::read(cached).ok()?
        } else {
            fs::read(path).ok()?
        };
        let (tex, animation) =
            crate::animation::AnimatedTexture::load(ctx, &path.to_string_lossy(), &bytes)?;
        self.animations
            .retain(|key, _| key != path && self.inner.contains_key(key));
        if let Some(animation) = animation {
            self.animations.insert(path.to_path_buf(), animation);
        }
        self.inner.insert(path.to_path_buf(), tex.clone());
        Some(tex)
    }
}

pub struct DmApp {
    data_dir: PathBuf,
    campaign: Option<Campaign>,
    open_path: Option<String>,
    note_text: String,
    note_dirty: bool,
    editing: bool,
    player: Arc<Mutex<PlayerState>>,
    textures: TextureCache,
    host: HostHandle,
    runtime: tokio::runtime::Runtime,
    mode: TableMode,
    right: RightPanel,
    map_tool: MapTool,
    map_data: Option<MapNoteData>,
    fog_cells: Vec<u8>,
    selected_image: Option<String>,
    lookup: Vec<LookupRecord>,
    lookup_query: String,
    audio_lib: AudioLibrary,
    mixer: MixerEngine,
    music_playing: Option<String>,
    ambience_playing: Option<String>,
    dice_expr: String,
    dice_log: Vec<String>,
    show_tv: bool,
    status: String,
    header_icon: Option<egui::TextureHandle>,
    web: WebPane,
    show_web: bool,
    volumes: (f32, f32, f32, f32),
    shown_map: Option<String>,
    sfx_seq: u64,
    live_sfx: Vec<(String, String)>,
    tv_textures: TextureCache,
    hourglass_until: Option<i64>,
    video: VideoPlayer,
    monitors: usize,
    new_system: SystemId,
    note_history: Vec<String>,
    history_index: usize,
    navigating_history: bool,
    file_query: String,
    show_file_search: bool,
    music_playlist: Option<String>,
    music_index: usize,
    music_loop: bool,
    update_rx: Option<Receiver<UpdateCheck>>,
    install_rx: Option<Receiver<Result<String, String>>>,
    pending_update: Option<UpdateOffer>,
    update_prompt: bool,
    show_left: bool,
    show_right: bool,
    editor: note_editor::EditorState,
    launch_check_started: bool,
    update_from_button: bool,
    console: console::ConsoleState,
    audio_ui: music::AudioUi,
    display_ui: display::DisplayUi,
    map_editor: map_editor::MapEditor,
    combat_ui: combat_panel::CombatUi,
    file_sync: file_sync::FileSync,
    dm_tools: dm_tools::ToolsState,
    quick: quick_links::QuickState,
    file_preview: file_preview::FilePreview,
}

impl DmApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        #[cfg(target_os = "linux")]
        {
            let _ = gtk::init();
        }
        let monitors = monitor_count();
        let data_dir = user_data_dir();
        if std::env::var_os("TABLESIDE_USER_DATA").is_none() {
            tableside_core::settings::migrate_legacy_user_data(&data_dir);
        }
        let _ = fs::create_dir_all(&data_dir);
        let host = HostHandle::new(data_dir.clone());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio");
        let mut app = Self {
            data_dir: data_dir.clone(),
            campaign: None,
            open_path: None,
            note_text: String::new(),
            note_dirty: false,
            editing: false,
            player: Arc::new(Mutex::new(PlayerState::default())),
            textures: TextureCache::new(),
            host,
            runtime,
            mode: TableMode::Table,
            right: RightPanel::Combat,
            map_tool: MapTool::Pan,
            map_data: None,
            fog_cells: Vec::new(),
            selected_image: None,
            lookup: Vec::new(),
            lookup_query: String::new(),
            audio_lib: AudioLibrary::default(),
            mixer: MixerEngine::new(),
            music_playing: None,
            ambience_playing: None,
            dice_expr: "1d20".into(),
            dice_log: Vec::new(),
            show_tv: force_player() || monitors > 1,
            status: "Open Sample to load Greystead.".into(),
            header_icon: None,
            web: WebPane::new(data_dir.join("dm-websheet")),
            show_web: false,
            volumes: (0.8, 0.7, 0.6, 0.8),
            shown_map: None,
            sfx_seq: 0,
            live_sfx: Vec::new(),
            tv_textures: TextureCache::new(),
            hourglass_until: None,
            video: VideoPlayer::new(),
            monitors,
            new_system: SystemId::Dnd5e,
            note_history: Vec::new(),
            history_index: 0,
            navigating_history: false,
            file_query: String::new(),
            show_file_search: false,
            music_playlist: None,
            music_index: 0,
            music_loop: true,
            update_rx: None,
            install_rx: None,
            pending_update: None,
            update_prompt: false,
            show_left: true,
            show_right: true,
            editor: note_editor::EditorState::default(),
            launch_check_started: false,
            update_from_button: false,
            console: console::ConsoleState::default(),
            audio_ui: music::AudioUi::default(),
            display_ui: display::DisplayUi::default(),
            map_editor: map_editor::MapEditor::default(),
            combat_ui: combat_panel::CombatUi::default(),
            file_sync: file_sync::FileSync::default(),
            dm_tools: dm_tools::ToolsState::default(),
            quick: quick_links::QuickState::default(),
            file_preview: file_preview::FilePreview::default(),
        };
        app.init_window_state(cc);
        app.restore_or_open_sample();
        app.tick_file_sync(&cc.egui_ctx);
        app.init_console(&cc.egui_ctx);
        if std::env::var("TABLESIDE_DEMO_SHOW").ok().as_deref() == Some("1") {
            app.open_file("Maps/Pale Well Caves.md");
            app.place_demo_tokens();
            app.show_to_players();
            app.show_tv = true;
        }
        if std::env::var("TABLESIDE_DEMO_COMBAT").ok().as_deref() == Some("1") {
            if let Some(campaign) = app.campaign.as_mut() {
                for pc in campaign.party.clone() {
                    if campaign.combat.combatants.iter().any(|c| c.name == pc.name) {
                        continue;
                    }
                    campaign
                        .combat
                        .combatants
                        .push(tableside_core::combat::Combatant {
                        id: pc.id.clone(),
                        name: pc.name.clone(),
                        kind: tableside_core::combat::CombatantKind::Pc,
                        initiative: 10 + campaign.combat.combatants.len() as i32,
                        hp: pc.hp,
                        max_hp: pc.max_hp,
                        ac: pc.ac,
                        willpower: None,
                        max_willpower: None,
                        hunger: None,
                        notes: None,
                        source_id: Some(pc.relative_path),
                        conditions: Vec::new(),
                            ..Default::default()
                    });
                }
                campaign.combat.start();
                campaign.combat.show_order_to_players = true;
            }
            app.persist_combat();
        }
        if std::env::var("TABLESIDE_DEMO_FOG").ok().as_deref() == Some("1") {
            app.paint_demo_fog();
        }
        if std::env::var("TABLESIDE_DEMO_AUDIO").ok().as_deref() == Some("1") {
            app.play_demo_audio();
        }
        if let Ok(scene) = std::env::var("TABLESIDE_DEMO_SCENE") {
            app.open_file("Sessions/Session 1 — Game Night Sheet.md");
            if scene == "crawl" {
                app.play_crawl();
            } else if matches!(
                scene.as_str(),
                "legend" | "gallery" | "video" | "phone" | "hyperspace"
            ) {
                app.play_scene(&scene);
            } else if scene == "hourglass" {
                app.start_hourglass(60_000);
            } else if scene == "box" {
                app.roll_box_of_doom();
            } else if scene == "dice" {
                app.roll("2d6+3", true);
            }
        }
        if std::env::var("TABLESIDE_DEMO_SHARE").ok().as_deref() == Some("1") {
            app.mode = TableMode::Vtt;
            match app.runtime.block_on(app.host.share(share_port())) {
                Ok(status) => {
                    app.status = status.table_link.unwrap_or_else(|| "Sharing.".into());
                }
                Err(error) => app.status = format!("Could not share: {error}"),
            }
        }
        if let Ok(image) =
            image::load_from_memory(include_bytes!("../../../resources/icon.png"))
        {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            app.header_icon = Some(cc.egui_ctx.load_texture(
                "campaign-tome",
                egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
                Default::default(),
            ));
        }
        app
    }

    fn restore_or_open_sample(&mut self) {
        let settings = read_electron_settings(&self.data_dir);
        if settings.table_mode.as_deref() == Some("vtt") {
            self.mode = TableMode::Vtt;
        }
        if matches!(settings.right_panel.as_deref(), Some("music")) {
            self.right = RightPanel::Music;
        }
        if let Some(folder) = restored_campaign_folder(&settings) {
            self.open_folder(folder.clone());
            if let Some(path) = restored_note_path(&folder, &settings) {
                self.open_file(&path);
            }
            self.status = "Opened the last campaign from this PC.".into();
            return;
        }
        self.open_sample();
    }

    fn open_sample(&mut self) {
        let Some(source) = find_sample_source() else {
            self.status = "Greystead sample was not found beside the app.".into();
            return;
        };
        let dest = sample_working_path(&self.data_dir);
        let refresh = !dest.join("campaign.json").is_file()
            || sample_revision(&source) > sample_revision(&dest);
        if refresh {
            let _ = fs::remove_dir_all(&dest);
            if copy_dir(&source, &dest).is_err() {
                self.status = "Could not copy the Greystead sample.".into();
                return;
            }
        }
        self.open_folder(dest);
    }

    fn open_folder(&mut self, folder: PathBuf) {
        if !self.save_before_leaving() {
            return;
        }
        let upgrade_error = if folder.is_dir() {
            tableside_core::template_upgrade::upgrade(&folder).err()
        } else {
            None
        };
        match load_campaign(&folder) {
            Ok(campaign) => {
                let switching = self
                    .campaign
                    .as_ref()
                    .is_some_and(|c| c.folder != campaign.folder);
                self.reset_campaign_audio();
                self.audio_ui.combat_active = campaign.combat.active_id.is_some();
                self.audio_lib = scan_audio(&campaign.folder);
                self.load_audio_prefs(&campaign.folder);
                {
                    let mut player = self.player.lock();
                    player.campaign_title = campaign.name.clone();
                    player.apply_combat(&campaign.combat, campaign.system);
                    let settings = fs::read_to_string(self.data_dir.join("settings.json"))
                        .ok()
                        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok());
                    player.image_pad_pct = settings
                        .as_ref()
                        .and_then(|v| v.get("playerImagePadPct"))
                        .and_then(|v| v.as_f64())
                        .map(|v| v.clamp(0.0, 20.0) as f32);
                    self.host.set_player_state(player.clone());
                }
                self.host.set_campaign(Some(campaign.folder.clone()));
                let folder = campaign.folder.clone();
                let first = first_note(&campaign);
                self.campaign = Some(campaign);
                self.note_history.clear();
                self.history_index = 0;
                self.open_path = None;
                self.note_text.clear();
                self.note_dirty = false;
                self.editing = false;
                self.map_data = None;
                self.fog_cells.clear();
                self.selected_image = None;
                self.textures.inner.clear();
                self.console.art_textures.clear();
                if switching {
                    self.reset_campaign_player();
                }
                self.console_campaign_loaded();
                if let Some(path) = first {
                    self.open_file(&path);
                } else {
                    let _ = tableside_core::settings::save_setting(
                        &self.data_dir,
                        "lastOpenPath",
                        serde_json::Value::Null,
                    );
                }
                remember_open_campaign(&self.data_dir, &folder, self.open_path.as_deref());
                self.status = match upgrade_error {
                    Some(error) => {
                        format!("Campaign open. Could not upgrade its templates: {error}")
                    }
                    None => "Campaign open.".into(),
                };
            }
            Err(error) => self.status = format!("Could not open that folder: {error}"),
        }
    }

    fn open_file(&mut self, relative: &str) {
        if self.campaign.is_none() {
            return;
        }
        if !self.save_before_leaving() {
            return;
        }
        self.map_editor.reset();
        let Some(campaign) = &self.campaign else {
            return;
        };
        if !self.navigating_history && self.open_path.as_deref() != Some(relative) {
            if !self.note_history.is_empty() {
                self.note_history.truncate(self.history_index + 1);
            }
            self.note_history.push(relative.to_string());
            self.history_index = self.note_history.len() - 1;
        }
        let leaving_note = self.open_path.as_deref() != Some(relative);
        self.open_path = Some(relative.to_string());
        if let Some(folder) = self
            .campaign
            .as_ref()
            .map(|campaign| campaign.folder.clone())
        {
            remember_open_campaign(&self.data_dir, &folder, Some(relative));
        }
        self.editing = false;
        self.note_dirty = false;
        self.selected_image = None;
        if is_note_ext(
            &Path::new(relative)
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default(),
        ) {
            self.note_text = read_note(&campaign.folder, relative).unwrap_or_default();
            self.map_data = extract_map_note(&self.note_text);
            if let Some(map) = &self.map_data {
                self.fog_cells = decode_fog(&map.fog, map.fog_size);
            } else {
                self.fog_cells.clear();
            }
        } else {
            self.note_text.clear();
            self.map_data = None;
            if is_image_ext(
                &Path::new(relative)
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default(),
            ) {
                self.selected_image = Some(relative.to_string());
            }
        }
        self.record_note_disk();
        self.sync_token_spaces();
        if leaving_note && self.show_web {
            if let Some(url) = self.current_web_sheet() {
                self.web.go(&url);
            } else {
                self.show_web = false;
            }
        }
    }

    fn save_note(&mut self) {
        if (self.editing || self.note_dirty || self.map_editor.dirty)
            && self.detect_note_conflict()
        {
            return;
        }
        let (Some(campaign), Some(path)) = (&self.campaign, &self.open_path) else {
            return;
        };
        if let Some(map) = self.map_data.as_mut() {
            map.fog = encode_fog(&self.fog_cells);
            self.note_text = replace_map_fence(&self.note_text, map);
        }
        match write_note(&campaign.folder, path, &self.note_text) {
            Ok(()) => {
                self.note_dirty = false;
                self.map_editor.dirty = false;
                self.editing = false;
                self.editor = note_editor::EditorState::default();
                self.follow_saved_title();
                self.record_note_disk();
                self.reload_campaign();
                if let (Some(campaign), Some(path)) = (&self.campaign, &self.open_path) {
                    let folder = campaign.folder.clone();
                    let changes = std::collections::BTreeSet::from([path.clone()]);
                    self.sync_changed_token_sizes(&folder, &changes);
                }
            }
            Err(error) => {
                self.status = format!("Could not save the note: {error}");
            }
        }
    }

    fn reload_campaign(&mut self) {
        if let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) {
            if let Ok(campaign) = load_campaign(&folder) {
                self.console.search_cache = None;
                self.audio_lib = scan_audio(&campaign.folder);
                self.host.set_campaign(Some(folder));
                self.campaign = Some(campaign);
            }
        }
    }

    fn live_map(&self) -> Option<MapNoteData> {
        let mut data = self.map_data.clone()?;
        if !self.fog_cells.is_empty() {
            data.fog = encode_fog(&self.fog_cells);
            data.fog_size = fog_size_of(&self.fog_cells);
        }
        Some(data)
    }

    fn publish_shown_map(&mut self) {
        let (Some(campaign), Some(path), Some(data)) = (
            self.campaign.as_ref(),
            self.shown_map.clone(),
            self.live_map(),
        ) else {
            return;
        };
        if self.open_path.as_deref() != Some(path.as_str()) {
            return;
        }
        let Some(state) = show_map_data(campaign, &path, &data, self.map_editor.camera()) else {
            return;
        };
        let mut player = self.player.lock();
        if player.map_view.is_none() {
            return;
        }
        player.image_src = state.image_src;
        player.image_title = state.image_title;
        player.map_view = state.map_view;
        player.sync_token_conditions(&campaign.combat, campaign.system);
        drop(player);
        self.host.set_live_map(path, data);
        self.host.set_player_state(self.player.lock().clone());
    }

    fn paint_demo_fog(&mut self) {
        if self.open_path.as_deref() != Some("Maps/Pale Well Caves.md") {
            self.open_file("Maps/Pale Well Caves.md");
        }
        if self
            .map_data
            .as_ref()
            .map(|data| data.tokens.is_empty())
            .unwrap_or(false)
        {
            self.place_demo_tokens();
        }
        if self.fog_cells.is_empty() {
            self.fog_cells = decode_fog("", DEFAULT_FOG_SIZE);
        }
        for (x, y) in [
            (0.22, 0.28),
            (0.34, 0.36),
            (0.70, 0.30),
            (0.78, 0.48),
            (0.62, 0.22),
        ] {
            paint_fog_disk(&mut self.fog_cells, x, y, 0.10, 1);
        }
        self.note_dirty = true;
        if self.shown_map.is_none() {
            self.show_to_players();
        } else {
            self.publish_shown_map();
        }
        self.show_tv = true;
    }

    fn place_demo_tokens(&mut self) {
        let Some(campaign) = self.campaign.clone() else {
            return;
        };
        let Some(data) = self.map_data.as_mut() else {
            return;
        };
        if !data.tokens.is_empty() {
            return;
        }
        let spots = [
            (0.46, 0.84),
            (0.52, 0.78),
            (0.44, 0.70),
            (0.54, 0.62),
            (0.48, 0.40),
        ];
        for (index, character) in campaign.party.iter().take(spots.len()).enumerate() {
            data.tokens.push(tableside_core::map::MapToken {
                id: format!("tok-{}", index + 1),
                kind: tableside_core::map::TokenKind::Pc,
                source: character.relative_path.clone(),
                x: spots[index].0,
                y: spots[index].1,
                space: tableside_core::map::CreatureSpace::Medium,
                label: character.name.clone(),
                image: String::new(),
                combatant_id: None,
            });
        }
    }

    fn show_to_players(&mut self) {
        let Some(campaign) = self.campaign.clone() else {
            return;
        };
        if let (Some(path), Some(data)) = (self.open_path.clone(), self.live_map()) {
            if let Some(mut state) =
                show_map_data(&campaign, &path, &data, self.map_editor.camera())
            {
                let mut player = self.player.lock();
                state.initiative = player.initiative.clone();
                state.show_initiative = player.show_initiative;
                state.initiative_round = player.initiative_round;
                state.sync_token_conditions(&campaign.combat, campaign.system);
                state.hourglass = player.hourglass.clone();
                state.image_pad_pct = player.image_pad_pct;
                state.calendar_mark = player.calendar_mark;
                *player = state;
                drop(player);
                self.shown_map = Some(path.clone());
                self.host.set_live_map(path, data);
                self.host.set_player_state(self.player.lock().clone());
                self.show_tv = true;
                self.status = "Map shown to players.".into();
                return;
            }
            self.status = "Could not show that map to players.".into();
        }
        let image = self.selected_image.clone().or_else(|| {
            self.open_path.as_ref().and_then(|note| {
                tableside_core::artwork::note_artwork(
                    &campaign,
                    note,
                    &self.note_text,
                    theme::hide_bundled(),
                )
            })
        });
        if let Some(rel) = image {
            let mut player = self.player.lock();
            player.image_src = Some(tabledm_file_url(&rel));
            player.image_title = Path::new(&rel)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Art")
                .into();
            player.map_view = None;
            player.crawl = None;
            player.dice = None;
            player.clear_scenes();
            self.shown_map = None;
            self.host.set_player_state(player.clone());
            self.show_tv = true;
        }
    }

    fn go_back(&mut self) {
        if self.history_index == 0 || self.note_history.is_empty() {
            return;
        }
        if !self.preserve_unsaved() {
            return;
        }
        self.history_index -= 1;
        let path = self.note_history[self.history_index].clone();
        self.navigating_history = true;
        self.open_file(&path);
        self.navigating_history = false;
    }

    fn update_channel_changed(&mut self) {
        // Dropping the receiver discards any check started for the previous channel.
        self.update_rx = None;
        self.pending_update = None;
        self.update_prompt = false;
        self.status = match update::channel() {
            tableside_core::update::UpdateChannel::Beta => "Test (beta) updates are enabled.".into(),
            tableside_core::update::UpdateChannel::Stable => "Only stable updates are enabled.".into(),
        };
        if update::running_packaged() {
            self.start_update_check(true);
        }
    }

    fn start_update_check(&mut self, from_button: bool) {
        if self.update_rx.is_some() {
            return;
        }
        if from_button {
            self.status = "Checking for updates…".into();
        }
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(update::check_for_update());
        });
        self.update_rx = Some(rx);
        self.update_from_button = from_button;
    }

    fn poll_updates(&mut self) {
        if !self.launch_check_started {
            self.launch_check_started = true;
            if update::running_packaged() {
                self.start_update_check(false);
            }
        }
        if let Some(rx) = &self.update_rx {
            if let Ok(check) = rx.try_recv() {
                self.update_rx = None;
                match check {
                    UpdateCheck::Available(offer) => {
                        let dismissed = update::dismissed_version();
                        self.status = update::check_message(&UpdateCheck::Available(offer.clone()));
                        if self.update_from_button
                            || dismissed.as_deref() != Some(offer.version.as_str())
                        {
                            self.pending_update = Some(offer);
                            self.update_prompt = true;
                        }
                    }
                    other => {
                        self.pending_update = None;
                        self.update_prompt = false;
                        self.status = update::check_message(&other);
                    }
                }
            }
        }
        if let Some(rx) = &self.install_rx {
            if let Ok(result) = rx.try_recv() {
                self.install_rx = None;
                match result {
                    Ok(message) => self.status = message,
                    Err(error) => self.status = error,
                }
            }
        }
    }

    fn draw_update_prompt(&mut self, ctx: &egui::Context) {
        if !self.update_prompt {
            return;
        }
        let Some(offer) = self.pending_update.clone() else {
            self.update_prompt = false;
            return;
        };
        egui::Window::new("Tableside update")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if offer.prerelease {
                    ui.label(format!("Tableside {} is available as a test (beta) update.", offer.version));
                } else {
                    ui.label(format!("Tableside {} is available.", offer.version));
                }
                ui.label("Nothing downloads until you press Install.");
                ui.horizontal(|ui| {
                    if ui.button("Install").clicked() {
                        let offer = offer.clone();
                        self.update_prompt = false;
                        self.status = format!("Downloading Tableside {}…", offer.version);
                        let (tx, rx) = mpsc::channel();
                        thread::spawn(move || {
                            let _ = tx.send(update::install_offer(&offer));
                        });
                        self.install_rx = Some(rx);
                    }
                    if ui.button("Not now").clicked() {
                        update::dismiss_version(&offer.version);
                        self.update_prompt = false;
                        self.pending_update = None;
                    }
                });
            });
    }

    fn draw_public_host(&mut self, ui: &mut egui::Ui) {
        let id = egui::Id::unique("tableside-public-host");
        let (mut draft, mut error, default_host) = ui
            .ctx()
            .data(|d| d.get_temp::<(String, Option<String>, String)>(id))
            .unwrap_or_else(|| (self.host.public_host(), None, self.host.default_host()));
        let mut save = None;
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Public host");
            let input = ui
                .add(
                    egui::TextEdit::singleline(&mut draft)
                        .desired_width(240.0)
                        .hint_text(format!("Automatic ({default_host})")),
                )
                .labelled_by(label.id)
                .on_hover_text(
                    "Hostname or IP address that players use to reach this PC. Leave empty to use this PC's local network address.",
                );
            let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Save host").clicked() || enter {
                save = Some(draft.clone());
            }
            if ui
                .button("Use automatic")
                .on_hover_text("Clear the saved public host")
                .clicked()
            {
                save = Some(String::new());
            }
            ui.weak("Leave empty for the local network address.");
        });
        if let Some(value) = save {
            let previous = self.host.status().table_link;
            match self.host.set_public_host(&value) {
                Ok(status) => {
                    draft = self.host.public_host();
                    error = None;
                    let default = self.host.default_host();
                    if let Some(link) = status.table_link {
                        if previous.as_deref() == Some(self.status.as_str())
                            || self.status.starts_with("https://")
                        {
                            self.status = link;
                        }
                    } else {
                        self.status = "Public host saved.".into();
                    }
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(id, (draft, error, default)));
                    return;
                }
                Err(message) => error = Some(message.to_string()),
            }
        }
        if let Some(message) = &error {
            ui.colored_label(Color32::LIGHT_RED, message);
        }
        ui.ctx()
            .data_mut(|d| d.insert_temp(id, (draft, error, default_host)));
    }

    fn sync_remote_map_moves(&mut self) {
        let moves = self.host.take_remote_moves();
        for (path, id, x, y) in moves {
            if self.open_path.as_deref() == Some(path.as_str()) && !self.editing {
                if let Some(token) = self
                    .map_data
                    .as_mut()
                    .and_then(|m| m.tokens.iter_mut().find(|t| t.id == id))
                {
                    token.x = x;
                    token.y = y;
                }
            }
        }
    }

    fn persist_combat(&mut self) {
        if let Some(campaign) = &self.campaign {
            let _ = save_combat(&campaign.folder, &campaign.combat);
            let mut player = self.player.lock();
            player.apply_combat(&campaign.combat, campaign.system);
            self.host.set_player_state(player.clone());
        }
    }
}

impl eframe::App for DmApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_window_state();
        if !self.file_sync.allow_close {
            self.save_before_leaving();
        }
        self.runtime.block_on(self.host.stop());
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        let monitors = monitor_count();
        if monitors != self.monitors {
            self.monitors = monitors;
            if monitors > 1 {
                self.show_tv = true;
            } else if !force_player() {
                self.show_tv = false;
            }
        }
        if self.player.lock().crawl.is_some()
            || self.player.lock().video.is_some()
            || self.player.lock().hyperspace.is_some()
            || self.player.lock().hourglass.is_some()
            || self.player.lock().phone.is_some()
            || self.player.lock().box_of_doom.is_some()
        {
            ctx.request_repaint();
            ctx.request_repaint_of(egui::ViewportId::from_hash_of("tableside-tv"));
        }
        if self.player.lock().video.is_none() {
            self.video.stop();
        }
        self.handle_console_shortcuts(ctx);
        self.handle_dropped_files(ctx);
        self.tick_audio(ctx);
        self.handle_close_request(ctx);
        self.sync_remote_map_moves();
        self.tick_file_sync(ctx);
        self.poll_updates();
        self.tick_display();
        self.tick_window_state(ctx, frame);
        self.sync_file_preview();
        self.sync_quick_calendar(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync_console(&ctx);
        if self.show_tv {
            let player = self.player.clone();
            let folder = self.campaign.as_ref().map(|c| c.folder.clone());
            let mut tv = egui::ViewportBuilder::default()
                .with_title("Tableside — Players")
                .with_inner_size([1280.0, 720.0]);
            let fullscreen = self.display_ui.fullscreen.unwrap_or(self.monitors > 1);
            if self.monitors > 1 {
                let monitor = self
                    .display_ui
                    .monitor
                    .filter(|m| *m < self.monitors)
                    .unwrap_or(1);
                tv = tv.with_monitor(monitor);
            }
            tv = tv.with_fullscreen(fullscreen);
            static TV_ICON: std::sync::OnceLock<Option<Arc<egui::IconData>>> =
                std::sync::OnceLock::new();
            if let Some(icon) = TV_ICON.get_or_init(|| {
                eframe::icon_data::from_png_bytes(include_bytes!("../../../resources/icon.png"))
                    .ok()
                    .map(Arc::new)
            }) {
                tv = tv.with_icon(icon.clone());
            }
            let mut close = false;
            let mut toggle_fullscreen = false;
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("tableside-tv"),
                tv,
                |ui, _class| {
                    close = ui.input(|i| i.viewport().close_requested());
                    toggle_fullscreen = ui.input(|i| {
                        i.key_pressed(egui::Key::F11)
                            || (fullscreen && i.key_pressed(egui::Key::Escape))
                    });
                    let state = player.lock().clone();
                    self.restore_tv_style(ui);
                    draw_tv(
                        ui,
                        &state,
                        folder.as_deref(),
                        &mut self.tv_textures,
                        &mut self.video,
                    );
                    if fullscreen {
                        let idle = ui.input(|i| {
                            let id = egui::Id::unique("tableside-tv-pointer");
                            let now = i.time;
                            let moved = i.pointer.delta() != Vec2::ZERO;
                            ui.ctx().data_mut(|d| {
                                if moved {
                                    d.insert_temp(id, now);
                                }
                                let last = d.get_temp::<f64>(id).unwrap_or(now);
                                now - last > 2.0
                            })
                        });
                        if idle {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                        }
                    }
                },
            );
            if close {
                self.show_tv = false;
            }
            if toggle_fullscreen {
                self.display_ui.fullscreen = Some(!fullscreen);
            }
        }

        egui::Panel::top("header")
            .frame(theme::panel(theme::panel_fill(), 10))
            .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(icon) = &self.header_icon {
                    ui.image((icon.id(), Vec2::splat(28.0)));
                }
                theme::heading(ui, APP_NAME, 23.0);
                    ui.label(
                        egui::RichText::new(format!("v{APP_VERSION}"))
                            .small()
                            .color(theme::muted()),
                    );
                ui.separator();
                if ui
                    .selectable_label(self.mode == TableMode::Table, "Table mode")
                    .clicked()
                {
                    self.mode = TableMode::Table;
                    self.host.end_share();
                    self.runtime.block_on(self.host.stop());
                }
                if ui
                    .selectable_label(self.mode == TableMode::Vtt, "VTT mode")
                    .clicked()
                {
                    self.mode = TableMode::Vtt;
                }
                ui.separator();
                    let campaign_name = self
                        .campaign
                        .as_ref()
                        .map(|c| c.name.clone())
                    .unwrap_or_else(|| "No campaign".into());
                ui.label(egui::RichText::new(campaign_name).family(theme::bold()));
                self.draw_campaign_menu(ui);
                    if ui
                        .selectable_label(
                            self.show_right && self.right == RightPanel::Settings,
                            "Settings",
                        )
                    .on_hover_text("Help & settings (Ctrl+,)")
                    .clicked()
                {
                    if self.show_right && self.right == RightPanel::Settings {
                        self.show_right = false;
                    } else {
                        self.right = RightPanel::Settings;
                        self.show_right = true;
                    }
                }
                ui.separator();
                for (panel, label) in [
                    (RightPanel::Combat, "Combat"),
                    (RightPanel::Music, "Music"),
                    (RightPanel::Lookup, "Lookup"),
                ] {
                    let selected = self.show_right && self.right == panel;
                    if ui.selectable_label(selected, label).clicked() {
                        if selected {
                            self.show_right = false;
                        } else {
                            self.right = panel;
                            self.show_right = true;
                        }
                    }
                }
                self.draw_dm_tool_header(ui);
                if ui.selectable_label(self.show_web, "Web sheet").clicked() {
                    self.toggle_web_sheet();
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(self.show_left, "Files").clicked() {
                    self.show_left = !self.show_left;
                }
                if ui.button("Show to players").clicked() {
                    self.show_to_players();
                }
                if ui.button("Clear").clicked() {
                    self.clear_display();
                }
                let mut open = None;
                if let Some(campaign) = &self.campaign {
                    ui.separator();
                    for folder in ["Sessions", "Party", "NPCs", "Maps", "Bestiary", "Places"] {
                        let prefix = format!("{folder}/");
                            let files: Vec<&String> = campaign
                                .files
                                .iter()
                                .filter(|f| {
                                    f.starts_with(&prefix)
                                        && (f.ends_with(".md") || f.ends_with(".markdown"))
                                })
                            .collect();
                        if files.is_empty() {
                            continue;
                        }
                        ui.menu_button(folder, |ui| {
                                if folder == "Maps" && ui.button("New map…").clicked() {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(egui::Id::unique("create-new-map"), true)
                                    });
                                    ui.close();
                                }
                                egui::ScrollArea::vertical()
                                    .max_height(400.0)
                                    .show(ui, |ui| {
                                for file in files {
                                            if ui
                                                .selectable_label(
                                                    self.open_path.as_deref()
                                                        == Some(file.as_str()),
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
                }
                if let Some(file) = open {
                    self.open_file(&file);
                }
                    if ctx
                        .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("create-new-map")))
                        .unwrap_or(false)
                    {
                        self.open_new_map(None);
                    }
            });
            if self.mode == TableMode::Vtt {
                ui.horizontal(|ui| {
                    if ui.button("Share table").clicked() {
                        match self.runtime.block_on(self.host.share(share_port())) {
                            Ok(status) => {
                                self.status = status
                                    .table_link
                                    .unwrap_or_else(|| "Sharing.".into());
                            }
                            Err(error) => self.status = format!("Could not share: {error}"),
                        }
                    }
                    if ui.button("End share").clicked() {
                        self.host.end_share();
                    }
                });
                let status = self.host.status();
                ui.label(status.host_detail);
                if let Some(link) = status.table_link {
                    ui.horizontal(|ui| {
                        ui.label("Table link");
                        ui.monospace(&link);
                        if ui.button("Copy").clicked() {
                            ui.ctx().copy_text(link);
                        }
                    });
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
                }
                self.draw_public_host(ui);
                ui.label(self.host.status().setup_note);
            }
            if !self.status.is_empty()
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
        self.draw_quick_links(ui);
        self.draw_update_prompt(&ctx);
        self.draw_console_dialogs(&ctx);
        self.draw_close_failure(&ctx);
        self.draw_new_map(&ctx);
        self.draw_dice_log(&ctx);

if self.show_left {
        egui::Panel::left("files")
            .resizable(true)
            .default_size(264.0)
            .frame(theme::panel(theme::panel_fill(), 12))
            .show(ui, |ui| {
                self.draw_digital_rain(ui);
                if self.console.prefs["showPlayerPreview"].as_bool().unwrap_or(true) {
                    ui.horizontal(|ui| {
                        theme::heading(ui, "Players see", 18.0);
                        if ui.small_button("Hide").on_hover_text("Hide player preview").clicked() {
                            self.set_pref("showPlayerPreview", serde_json::json!(false));
                        }
                        if ui.small_button("Clear").on_hover_text("Clear the player screen").clicked() {
                            self.clear_display();
                        }
                    });
                let width = ui.available_width();
                let (preview, _) = ui.allocate_exact_size(
                    Vec2::new(width, width * 9.0 / 16.0),
                    Sense::hover(),
                );
                let state = self.player.lock().clone();
                let folder = self.campaign.as_ref().map(|c| c.folder.clone());
                ui.painter()
                    .with_clip_rect(preview.intersect(ui.clip_rect()))
                    .rect_filled(preview, 0.0, Color32::BLACK);
                crate::tv::draw_preview(
                    ui,
                    preview,
                    &state,
                    folder.as_deref(),
                    &mut self.textures,
                    &mut self.video,
                    self.console.classic_style.clone(),
                );
                let caption = if let Some(legend) = &state.legend {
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
                } else {
                    state.campaign_title.clone()
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&caption).small().color(theme::muted()),
                    )
                    .truncate(),
                )
                .on_hover_text(&caption);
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
                        let fullscreen =
                            self.display_ui.fullscreen.unwrap_or(self.monitors > 1);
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
                } else {
                    ui.horizontal(|ui| {
                        if ui.small_button("Show player preview").clicked() {
                            self.set_pref("showPlayerPreview", serde_json::json!(true));
                        }
                        if ui.small_button(if self.show_tv { "Hide player TV" } else { "Show player TV" }).clicked() {
                            self.show_tv = !self.show_tv;
                        }
                    });
                }
                ui.separator();
                self.draw_files_header(ui);
                let dice_height = self.dice_panel_height();
                let tree_height = (ui.available_height() - dice_height).max(80.0);
                egui::ScrollArea::vertical()
                    .id_salt("tree")
                    .max_height(tree_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                    self.draw_file_tree(ui);
                });
                ui.separator();
                    self.draw_dice_tray(ui);
            });
}

if self.show_right {
        egui::Panel::right("rail")
            .resizable(true)
            .default_size(320.0)
            .frame(theme::panel(theme::panel_fill(), 12))
            .show(ui, |ui| match self.right {
                RightPanel::Combat => self.draw_combat(ui),
                RightPanel::Music => self.draw_music(ui),
                RightPanel::Lookup => self.draw_lookup(ui),
                RightPanel::Settings => self.draw_settings(ui),
                RightPanel::Tool(tool) => {
                    // Keep the resizable rail at the width chosen by the user.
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
            });
}

        egui::CentralPanel::default()
            .frame(theme::panel(theme::bg(), 18))
            .show(ui, |ui| {
                self.draw_digital_rain(ui);
                if !self.show_web {
                    self.web.place(None, 1.0);
                }
            let Some(path) = self.open_path.clone() else {
                self.web.place(None, 1.0);
                self.draw_start_screen(ui);
                return;
            };
            ui.horizontal_wrapped(|ui| {
                theme::heading(ui, display_file_name(&path), 18.0).on_hover_text(&path);
                if self.editing {
                    if ui.button("Save").clicked() {
                        self.save_note();
                    }
                    if ui.button("Cancel").clicked() {
                        if self.note_dirty || self.map_editor.dirty {
                            self.console_request_discard();
                        } else {
                            self.discard_and_reopen(&path);
                        }
                    }
                } else if is_note_ext(
                    &Path::new(&path)
                        .extension()
                        .map(|e| format!(".{}", e.to_string_lossy()))
                        .unwrap_or_default(),
                ) && ui.button("Edit").clicked() {
                    self.editor = note_editor::EditorState::default();
                    self.editing = true;
                    self.show_web = false;
                }
                let crawls = tableside_core::crawl::extract_crawls(&self.note_text);
                if self.console_theme() == "scifi" {
                    if crawls.len() == 1 {
                        if ui.button("Play crawl").clicked() {
                            self.play_crawl();
                        }
                    } else if crawls.len() > 1 {
                        ui.menu_button("Play crawl", |ui| {
                            for (index, (crawl, _)) in crawls.iter().enumerate() {
                                let label = if crawl.title.is_empty() {
                                    format!("Crawl {}", index + 1)
                                } else {
                                    crawl.title.clone()
                                };
                                if ui.push_id(("play-crawl", index), |ui| ui.button(label)).inner.clicked() {
                                    self.play_crawl_at(index);
                                    ui.close();
                                }
                            }
                        });
                    }
                }
                let scenes = extract_scenes(&self.note_text);
                let legend_ok = tableside_core::settings::legend_play_enabled(&self.console_theme());
                for kind in ["legend", "gallery", "video", "phone", "hyperspace"] {
                    let matching: Vec<_> = scenes
                        .iter()
                        .filter(|scene| scene.kind == kind)
                        .cloned()
                        .collect();
                    if matching.is_empty() {
                        continue;
                    }
                    let playable: Vec<_> = matching
                        .iter()
                        .filter(|scene| {
                            (kind != "legend" || legend_ok)
                                && tableside_core::scenes::scene_can_play(scene)
                        })
                        .cloned()
                        .collect();
                    let hint = if kind == "legend" && !legend_ok {
                        "Classic, Light, or Vampire look required"
                    } else if playable.is_empty() {
                        match kind {
                            "gallery" => "Add at least one image",
                            "video" => "Pick a video file",
                            "phone" => "Pick an NPC",
                            _ => "",
                        }
                    } else {
                        ""
                    };
                    if matching.len() == 1 {
                        let enabled = !playable.is_empty();
                        let response = ui.add_enabled(enabled, egui::Button::new(format!("Show {kind}")));
                        if !hint.is_empty() {
                            response.clone().on_hover_text(hint);
                        }
                        if response.clicked() {
                            self.play_scene(kind);
                        }
                    } else {
                        ui.add_enabled_ui(!playable.is_empty(), |ui| {
                            ui.menu_button(format!("Show {kind}"), |ui| {
                                for (index, scene) in matching.clone().into_iter().enumerate() {
                                    let can = (kind != "legend" || legend_ok)
                                        && tableside_core::scenes::scene_can_play(&scene);
                                    let label = if scene.title.is_empty() {
                                        format!("{} {}", kind, index + 1)
                                    } else {
                                        scene.title.clone()
                                    };
                                    if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                                        if let (Some(campaign), Some(path)) =
                                            (self.campaign.clone(), self.open_path.clone())
                                        {
                                            self.play_scene_block(&campaign, &path, scene);
                                        }
                                        ui.close();
                                    }
                                }
                            });
                        });
                    }
                }
                self.draw_heading_toggle(ui, &path);
                if let Some(current) = self.open_path.clone() {
                    self.draw_web_sheet_controls(ui, &current);
                }
                if let Some(current) = self.open_path.clone() {
                    self.draw_stock_art_menu(ui, &current);
                }
                self.draw_display_controls(ui);
                if self.player.lock().gallery.is_some() {
                    if ui.button("Prev slide").clicked() {
                        self.advance_gallery(-1);
                    }
                    if ui.button("Next slide").clicked() {
                        self.advance_gallery(1);
                    }
                }
                ui.menu_button("Table effects", |ui| {
                    if ui.button("Hourglass 1 min").clicked() {
                        self.start_hourglass(60_000);
                        ui.close();
                    }
                    if ui.button("Hourglass 5 min").clicked() {
                        self.start_hourglass(300_000);
                        ui.close();
                    }
                        if self.player.lock().hourglass.is_some()
                            && ui.button("Stop hourglass").clicked()
                        {
                        self.hourglass_until = None;
                        self.player.lock().hourglass = None;
                        self.host.set_player_state(self.player.lock().clone());
                        ui.close();
                    }
                    if ui.button("Box of Doom").clicked() {
                        self.open_box_of_doom(ui.ctx());
                        ui.close();
                    }
                });
            });
            ui.separator();
            if self.show_web {
                ui.horizontal(|ui| {
                    ui.label("DM web sheet");
                    self.draw_web_sheet_toolbar(ui);
                    if ui.button("Beyond").clicked() {
                        self.web.go(tableside_core::beyond::BEYOND_HOME);
                    }
                    if let Some(error) = &self.web.error {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    }
                });
                if !self.show_web {
                    self.web.place(None, 1.0);
                    ctx.request_repaint();
                    return;
                }
                self.web.ensure(frame, false);
                let rect = ui.available_rect_before_wrap();
                    ui.add(
                        egui::EmbeddedView::new(egui::Id::new("dm-web"))
                            .above()
                            .size(rect.size()),
                    );
                self.web.place(Some(rect), ctx.pixels_per_point());
                return;
            }
            // Saving may have renamed the note to match its title.
            let path = self.open_path.clone().unwrap_or(path);
            self.draw_heading_list(ui, &path);
            self.draw_note_conflict(ui);
            if self.open_path.is_none() {
                return;
            }
            if file_preview::supports(&path) {
                self.draw_file_preview(ui, &path);
                return;
            }
            if self.draw_legacy_character(ui, &path) {
                return;
            }
            if !is_note_ext(
                &Path::new(&path)
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default(),
            ) && self.selected_image.is_none()
            {
                ui.label(
                    egui::RichText::new("No preview for this file type.").color(theme::muted()),
                );
                return;
            }
            if self.map_data.is_some() && !self.editing {
                self.draw_map_editor(ui);
                return;
            }
            if let Some(image) = self.selected_image.clone() {
                let image_file = is_image_ext(
                    &Path::new(&path)
                        .extension()
                        .map(|e| format!(".{}", e.to_string_lossy()))
                        .unwrap_or_default(),
                );
                if image_file {
                        if ui.button("Create map from image").clicked() {
                            self.open_new_map(Some(image.clone()));
                        }
                    if let Some(campaign) = &self.campaign {
                            if let Some(tex) =
                                self.textures.get(ui.ctx(), &campaign.folder.join(&image))
                            {
                            let size = tex.resolution_vec2();
                            let available = ui.available_size();
                                let scale =
                                    (available.x / size.x).min(available.y / size.y).min(1.0);
                            ui.image((tex.id(), size * scale));
                        }
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "Selected image: {}",
                                display_file_name(&image)
                            ))
                            .color(theme::muted()),
                        );
                    if ui.button("Show to players").clicked() {
                        self.show_to_players();
                    }
                    if ui.button("Deselect").clicked() {
                        self.selected_image = None;
                    }
                });
            }
            if self.editing && self.map_data.is_none() {
                self.draw_note_editor(ui);
                self.editor.popup_open = ui.ctx().any_popup_open();
            } else if self.editing {
                note_spelling::configure(ui.ctx(), &self.data_dir);
                let response =
                    note_spelling::show(ui, &mut self.note_text, "map-source", 30, None).response;
                if response.changed() {
                    self.note_dirty = true;
                }
            } else {
                let mut follow = None;
                    egui::ScrollArea::vertical()
                        .id_salt(("reading", &path))
                        .show(ui, |ui| {
                    follow = self.draw_readable_note(ui, &path);
                });
                if let Some(target) = follow {
                    self.open_file(&target);
                }
            }
        });

        self.apply_note_combat_actions(&ctx);
        self.apply_note_portrait_actions(&ctx);

        if self.mode == TableMode::Vtt {
            egui::Window::new("Seats")
                .default_pos([980.0, 80.0])
                .show(&ctx, |ui| {
                    let status = self.host.status();
                    for seat in status.seats {
                        ui.horizontal(|ui| {
                            let seat_status = match seat.status {
                                tableside_core::vtt::VttSeatStatus::SignedIn => "Signed in",
                                tableside_core::vtt::VttSeatStatus::Kicked => "Kicked",
                                tableside_core::vtt::VttSeatStatus::Reset => "Password reset",
                                tableside_core::vtt::VttSeatStatus::Created => "Account created",
                            };
                            ui.label(format!(
                                "{} · {} · {} · {}",
                                seat.username, seat.character_name, seat_status, seat.token_label
                            ));
                            if ui
                                .add_enabled(
                                    status.sharing
                                        && seat.status
                                            != tableside_core::vtt::VttSeatStatus::Kicked,
                                    egui::Button::new("Kick").small(),
                                )
                                .clicked()
                            {
                                self.host.kick(&seat.id);
                            }
                            if ui.small_button("Reset").clicked() {
                                self.host.reset_password(&seat.id);
                            }
                            if ui.small_button("Remove").clicked() {
                                self.host.remove_seat(&seat.id);
                            }
                        });
                        let tokens = self.host.assignable_tokens();
                        ui.horizontal_wrapped(|ui| {
                            for token in &tokens {
                                let assigned =
                                    seat.assigned_token_id.as_deref() == Some(token.id.as_str());
                                if ui
                                    .selectable_label(assigned, format!("Assign {}", token.label))
                                    .clicked()
                                {
                                    self.host.assign_token(&seat.id, Some(token.id.clone()));
                                }
                            }
                            if seat.assigned_token_id.is_some()
                                && ui.small_button("Unassign").clicked()
                            {
                                self.host.assign_token(&seat.id, None);
                            }
                        });
                    }
                });
        }
    }
}

impl DmApp {
}

#[path = "console.rs"]
mod console;

#[path = "dm_tools.rs"]
mod dm_tools;

#[path = "combat_panel.rs"]
mod combat_panel;
#[path = "file_sync.rs"]
mod file_sync;
#[path = "live_token_sizes.rs"]
mod live_token_sizes;
#[path = "map_editor.rs"]
mod map_editor;
#[path = "markdown.rs"]
mod markdown;
#[path = "note_editor.rs"]
mod note_editor;
#[path = "note_header.rs"]
mod note_header;
#[path = "note_portrait.rs"]
mod note_portrait;
#[path = "note_spelling.rs"]
mod note_spelling;
#[path = "web_sheet_ui.rs"]
mod web_sheet_ui;
#[path = "help.rs"]
mod help;

fn draw_markdown(
    ui: &mut egui::Ui,
    markdown: &str,
    campaign: Option<&Campaign>,
    note_path: &str,
    textures: &mut TextureCache,
    selected: &mut Option<String>,
) -> Option<String> {
    markdown::draw(ui, markdown, campaign, note_path, textures, selected)
}

fn display_file_name(path: &str) -> String {
    if let Some(url) = tableside_core::remote_images::url_for_path(Path::new(path)) {
        return url;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = name
        .strip_suffix(".md")
        .or_else(|| name.strip_suffix(".markdown"))
        .unwrap_or(name);
    stem.strip_prefix("PC — ").unwrap_or(stem).to_string()
}

fn wiki_image(line: &str) -> Option<String> {
    let start = line.find("![[")? + 3;
    let end = line[start..].find("]]")? + start;
    Some(line[start..end].split('|').next()?.trim().to_string())
}

fn first_wiki_image(markdown: &str) -> Option<String> {
    markdown.lines().find_map(wiki_image)
}

impl DmApp {
    fn draw_start_screen(&mut self, ui: &mut egui::Ui) {
        let has_campaign = self.campaign.is_some();
        egui::ScrollArea::vertical()
            .id_salt("start-screen")
            .show(ui, |ui| {
                ui.set_max_width(560.0);
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new(if has_campaign {
                        "Pick a note to begin"
                    } else {
                        APP_NAME
                    })
                    .family(theme::bold())
                    .size(26.0)
                    .color(gold()),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(if has_campaign {
                        "Start Here has the overview. Then open a session, game night sheet, or map from the file tree. Right-click a folder to add players, NPCs, places, or shops."
                    } else {
                        "Local dual-monitor tool for in-person games. Pick a system and a look when you create a campaign (D&D 5e, Pathfinder 2e, or Vampire 5th). Your laptop is the DM console; the second screen shows maps and art — no account, no cloud. First launch opens Greystead, a D&D 5e level-1 one-shot; Sample loads the same folder."
                    })
                    .size(14.0)
                    .color(theme::ink()),
                );
                if !has_campaign {
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::Button::new(
                                egui::RichText::new("Open Sample").family(theme::bold()),
                            ))
                            .clicked()
                        {
                            self.open_sample();
                        }
                        if ui.button("Open campaign folder").clicked() {
                            if let Some(folder) =
                                self.folder_dialog("Open campaign folder").pick_folder()
                            {
                                self.open_chosen_campaign(folder);
                            }
                        }
                    });
                }
                ui.add_space(12.0);
                for (title, body) in [
                    (
                        "1. Show the table",
                        "Click a map or portrait in a note, then Show to players (or Alt+S).",
                    ),
                    (
                        "2. Run combat",
                        "Open Combat. Use night-sheet Add to initiative (NPCs auto-roll), or Add all players plus the Bestiary list. Next turn: Alt+T. Previous: Alt+Shift+T.",
                    ),
                    (
                        "3. Look up rules",
                        "Lookup searches the pack for this campaign. D&D 5e uses the bundled SRD; optional PHB/DMG text in Additional books adds extra chips.",
                    ),
                ] {
                    theme::card(theme::line()).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .family(theme::bold())
                                .size(14.0)
                                .color(gold()),
                        );
                        ui.label(egui::RichText::new(body).size(13.0).color(theme::ink()));
                    });
                    ui.add_space(6.0);
                }
                ui.label(
                    egui::RichText::new(
                        "Open Help & settings in the header for the campaign look, night-sheet, and Lookup recipes.",
                    )
                    .size(12.0)
                    .color(theme::muted()),
                );
            });
    }
}

fn fit(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return bounds;
    }
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    Rect::from_center_size(bounds.center(), size * scale)
}

fn mixer_file_id(kind: &str, path: &str) -> String {
    let safe: String = path
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    format!("{kind}_{safe}")
}

fn resolve_campaign_media(campaign: &Campaign, name: &str) -> Option<String> {
    let cleaned = name.replace('\\', "/");
    if campaign.folder.join(&cleaned).is_file() {
        return Some(cleaned);
    }
    let base = cleaned.rsplit('/').next().unwrap_or(&cleaned);
    campaign
        .files
        .iter()
        .find(|file| file.rsplit('/').next() == Some(base))
        .cloned()
}

fn share_port() -> u16 {
    std::env::var("TABLESIDE_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(tableside_core::vtt::VTT_INTERNET_PORT)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn force_player() -> bool {
    std::env::var("TABLESIDE_FORCE_PLAYER").ok().as_deref() == Some("1")
}

fn monitor_count() -> usize {
    #[cfg(target_os = "linux")]
    {
        if let Some(display) = gtk::gdk::Display::default() {
            return display.n_monitors().max(1) as usize;
        }
    }
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn GetSystemMetrics(index: i32) -> i32;
        }
        const SM_CMONITORS: i32 = 80;
        return unsafe { GetSystemMetrics(SM_CMONITORS).max(1) as usize };
    }
    #[allow(unreachable_code)]
    1
}

#[path = "music.rs"]
mod music;

#[path = "display.rs"]
pub(crate) mod display;

#[path = "quick_links.rs"]
mod quick_links;
#[path = "file_preview.rs"]
mod file_preview;

#[path = "table_effects.rs"]
mod table_effects;
#[path = "electron_display.rs"]
pub(super) mod electron_display;
#[path = "window_state.rs"]
pub(crate) mod window_state;
