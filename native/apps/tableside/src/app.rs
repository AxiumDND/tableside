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
    copy_dir, create_campaign, first_note, load_campaign, read_note, resolve_map_image,
    resolve_note_link, sample_revision, save_combat, write_note, Campaign, CampaignTreeNode,
};
use tableside_core::layout::SystemId;
use tableside_core::combat::{Combatant, CombatantKind};
use tableside_core::crawl::extract_crawl;
use tableside_core::dice::roll_expr;
use tableside_core::fog::{decode_fog, encode_fog, fog_size_of, paint_fog_disk, DEFAULT_FOG_SIZE};
use tableside_core::layout::{is_image_ext, is_note_ext};
use tableside_core::lookup::{load_srd, search, LookupHit};
use tableside_core::map::{extract_map_note, replace_map_fence, MapNoteData};
use tableside_core::paths::{
    find_sample_source, find_srd_dir, sample_working_path, tabledm_file_url, user_data_dir,
};
use tableside_core::settings::{
    read_electron_settings, remember_open_campaign, restored_campaign_folder, restored_note_path,
};
use tableside_core::update::UpdateOffer;
use tableside_core::player::{
    DiceThrow, PlayerBoxOfDoom, PlayerCrawl, PlayerGallery, PlayerGallerySlide, PlayerHourglass,
    PlayerHyperspace, PlayerLegend, PlayerPhone, PlayerState, PlayerVideo,
};
use tableside_core::scenes::{extract_scenes, scene_body, scene_field, scene_images};
use tableside_core::version::{APP_NAME, APP_VERSION};
use tableside_core::vtt::MixerSnapshot;
use tableside_host::{show_map_data, HostHandle};

use crate::audio::MixerEngine;
use crate::theme::{self, GOLD, INK};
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MapTool {
    Pan,
    FogCover,
    FogClear,
    Token,
}

pub struct TextureCache {
    inner: HashMap<PathBuf, egui::TextureHandle>,
}

impl TextureCache {
    fn new() -> Self {
        Self {
            inner: HashMap::new(),
        }
    }

    pub fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.inner.get(path) {
            return Some(tex.clone());
        }
        let bytes = fs::read(path).ok()?;
        let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        let tex = ctx.load_texture(path.to_string_lossy(), color, Default::default());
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
    lookup: Vec<LookupHit>,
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
    lookup_open: Option<String>,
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
            lookup: find_srd_dir().map(|dir| load_srd(&dir)).unwrap_or_default(),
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
            lookup_open: None,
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
        };
        app.restore_or_open_sample();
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
                    campaign.combat.combatants.push(tableside_core::combat::Combatant {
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
        if let Ok(image) = image::load_from_memory(include_bytes!("../../../resources/header-icon.png")) {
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
        match load_campaign(&folder) {
            Ok(campaign) => {
                self.audio_lib = scan_audio(&campaign.folder);
                self.load_audio_prefs(&campaign.folder);
                self.player.lock().campaign_title = campaign.name.clone();
                self.host.set_campaign(Some(campaign.folder.clone()));
                let folder = campaign.folder.clone();
                let first = first_note(&campaign);
                self.campaign = Some(campaign);
                self.note_history.clear();
                self.history_index = 0;
                if let Some(path) = first {
                    self.open_file(&path);
                }
                remember_open_campaign(&self.data_dir, &folder, self.open_path.as_deref());
                self.status = "Campaign open.".into();
            }
            Err(error) => self.status = format!("Could not open that folder: {error}"),
        }
    }

    fn open_file(&mut self, relative: &str) {
        let Some(campaign) = &self.campaign else { return };
        if !self.navigating_history && self.open_path.as_deref() != Some(relative) {
            if !self.note_history.is_empty() {
                self.note_history.truncate(self.history_index + 1);
            }
            self.note_history.push(relative.to_string());
            self.history_index = self.note_history.len() - 1;
        }
        self.open_path = Some(relative.to_string());
        if let Some(folder) = self.campaign.as_ref().map(|campaign| campaign.folder.clone()) {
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
    }

    fn save_note(&mut self) {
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
                self.editing = false;
                self.editor = note_editor::EditorState::default();
                self.reload_campaign();
            }
            Err(error) => {
                self.status = format!("Could not save the note: {error}");
            }
        }
    }

    fn reload_campaign(&mut self) {
        if let Some(folder) = self.campaign.as_ref().map(|c| c.folder.clone()) {
            if let Ok(campaign) = load_campaign(&folder) {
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
        let (Some(campaign), Some(path), Some(data)) =
            (self.campaign.clone(), self.shown_map.clone(), self.live_map())
        else {
            return;
        };
        if self.open_path.as_deref() != Some(path.as_str()) {
            return;
        }
        let Some(mut state) = show_map_data(&campaign, &path, &data, (1.0, 0.5, 0.5)) else {
            return;
        };
        let mut player = self.player.lock();
        state.initiative = player.initiative.clone();
        state.show_initiative = player.show_initiative;
        state.initiative_round = player.initiative_round;
        state.hourglass = player.hourglass.clone();
        state.campaign_title = campaign.name.clone();
        *player = state;
        drop(player);
        self.host.set_live_map(path, data);
        self.host.set_player_state(self.player.lock().clone());
    }

    fn paint_demo_fog(&mut self) {
        if self.open_path.as_deref() != Some("Maps/Pale Well Caves.md") {
            self.open_file("Maps/Pale Well Caves.md");
        }
        if self.map_data.as_ref().map(|data| data.tokens.is_empty()).unwrap_or(false) {
            self.place_demo_tokens();
        }
        if self.fog_cells.is_empty() {
            self.fog_cells = decode_fog("", DEFAULT_FOG_SIZE);
        }
        for (x, y) in [(0.22, 0.28), (0.34, 0.36), (0.70, 0.30), (0.78, 0.48), (0.62, 0.22)] {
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

    fn play_demo_audio(&mut self) {
        let Some(campaign) = self.campaign.clone() else { return };
        if let Some(track) = self
            .audio_lib
            .music
            .iter()
            .flat_map(|playlist| playlist.tracks.iter())
            .next()
            .cloned()
        {
            self.mixer.play_music(
                &campaign.folder.join(&track.relative_path),
                self.volumes.0 * self.volumes.1,
            );
            self.music_playing = Some(track.relative_path);
        }
        if let Some(track) = self
            .audio_lib
            .sfx
            .iter()
            .flat_map(|playlist| playlist.tracks.iter())
            .next()
            .cloned()
        {
            self.mixer.play_sfx(
                &campaign.folder.join(&track.relative_path),
                self.volumes.0 * self.volumes.3,
            );
            self.sfx_seq += 1;
            self.live_sfx
                .push((format!("sfx-{}", self.sfx_seq), track.relative_path));
        }
        self.publish_mixer();
        self.right = RightPanel::Music;
    }

    fn place_demo_tokens(&mut self) {
        let Some(campaign) = self.campaign.clone() else { return };
        let Some(data) = self.map_data.as_mut() else { return };
        if !data.tokens.is_empty() {
            return;
        }
        let spots = [(0.46, 0.84), (0.52, 0.78), (0.44, 0.70), (0.54, 0.62), (0.48, 0.40)];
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
        let Some(campaign) = self.campaign.clone() else { return };
        if let (Some(path), Some(data)) = (self.open_path.clone(), self.live_map()) {
            if let Some(mut state) = show_map_data(&campaign, &path, &data, (1.0, 0.5, 0.5)) {
                let mut player = self.player.lock();
                state.initiative = player.initiative.clone();
                state.show_initiative = player.show_initiative;
                state.initiative_round = player.initiative_round;
                state.hourglass = player.hourglass.clone();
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
            first_wiki_image(&self.note_text).and_then(|name| {
                self.open_path.as_ref().and_then(|note| {
                    self.campaign
                        .as_ref()
                        .and_then(|campaign| resolve_map_image(campaign, note, &name))
                })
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
            player.clear_scenes();
            self.shown_map = None;
            self.host.set_player_state(player.clone());
            self.show_tv = true;
        }
    }

    fn play_crawl(&mut self) {
        let Some(block) = extract_crawl(&self.note_text) else { return };
        let mut player = self.player.lock();
        player.clear_scenes();
        player.crawl = Some(PlayerCrawl {
            title: block.title,
            body: block.body,
            started_at: now_ms(),
            preface: block.preface,
        });
        self.host.set_player_state(player.clone());
        self.show_tv = true;
    }

    fn start_hourglass(&mut self, duration_ms: i64) {
        let mut player = self.player.lock();
        player.hourglass = Some(PlayerHourglass {
            duration_ms,
            remaining_ms: duration_ms,
            running: true,
        });
        drop(player);
        self.hourglass_until = Some(now_ms() + duration_ms);
        self.host.set_player_state(self.player.lock().clone());
        self.show_tv = true;
    }

    fn roll_box_of_doom(&mut self) {
        let d20 = (rand::random::<u8>() % 20 + 1) as i32;
        let total = d20;
        let mut player = self.player.lock();
        player.clear_scenes();
        player.box_of_doom = Some(PlayerBoxOfDoom {
            dc: 15,
            modifier: 0,
            d20: Some(d20),
            total: Some(total),
            success: Some(total >= 15),
            label: "Box of Doom".into(),
        });
        drop(player);
        self.host.set_player_state(self.player.lock().clone());
        self.show_tv = true;
    }

    fn show_demo_phone(&mut self) {
        let photo = self.campaign.as_ref().and_then(|campaign| {
            campaign
                .files
                .iter()
                .find(|file| file.ends_with("Bren Oak.webp"))
                .cloned()
                .map(|rel| tabledm_file_url(&rel))
        });
        let mut player = self.player.lock();
        player.crawl = None;
        player.clear_scenes();
        player.phone = Some(PlayerPhone {
            title: "Bren Oak".into(),
            photo_src: photo,
        });
        drop(player);
        self.host.set_player_state(self.player.lock().clone());
        self.show_tv = true;
    }

    fn play_scene(&mut self, kind: &str) {
        let Some(campaign) = self.campaign.clone() else { return };
        let Some(path) = self.open_path.clone() else { return };
        let Some(scene) = extract_scenes(&self.note_text)
            .into_iter()
            .find(|scene| scene.kind == kind)
        else {
            if kind == "phone" {
                self.show_demo_phone();
            }
            return;
        };
        let mut player = self.player.lock();
        player.crawl = None;
        player.clear_scenes();
        match kind {
            "legend" => {
                player.legend = Some(PlayerLegend {
                    title: scene.title.clone(),
                    body: scene_body(&scene),
                    look: scene_field(&scene, "look").unwrap_or_else(|| "mist".into()),
                    started_at: now_ms(),
                });
            }
            "gallery" => {
                let slides = scene_images(&scene)
                    .into_iter()
                    .filter_map(|name| {
                        resolve_map_image(&campaign, &path, &name).map(|rel| PlayerGallerySlide {
                            label: Path::new(&rel)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&name)
                                .to_string(),
                            src: tabledm_file_url(&rel),
                        })
                    })
                    .collect::<Vec<_>>();
                if let Some(first) = slides.first() {
                    player.image_src = Some(first.src.clone());
                    player.image_title = first.label.clone();
                    player.map_view = None;
                }
                player.gallery = Some(PlayerGallery {
                    title: scene.title.clone(),
                    slides,
                    index: 0,
                });
            }
            "video" => {
                player.video = Some(PlayerVideo {
                    title: if scene.title.is_empty() {
                        "Video".into()
                    } else {
                        scene.title.clone()
                    },
                    src: scene_images(&scene)
                        .into_iter()
                        .next()
                        .and_then(|name| resolve_campaign_media(&campaign, &name))
                        .unwrap_or_default(),
                });
            }
            "phone" => {
                let photo = scene_images(&scene).into_iter().find(|name| {
                    !name.to_ascii_lowercase().ends_with(".mp3")
                        && !name.to_ascii_lowercase().ends_with(".ogg")
                        && !name.to_ascii_lowercase().ends_with(".wav")
                });
                player.phone = Some(PlayerPhone {
                    title: if scene.title.is_empty() {
                        scene_body(&scene)
                    } else {
                        scene.title.clone()
                    },
                    photo_src: photo.and_then(|name| {
                        resolve_map_image(&campaign, &path, &name).map(|rel| tabledm_file_url(&rel))
                    }),
                });
            }
            "hyperspace" => {
                player.hyperspace = Some(PlayerHyperspace {
                    title: if scene.title.is_empty() {
                        "Hyperspace".into()
                    } else {
                        scene.title.clone()
                    },
                });
            }
            _ => {}
        }
        drop(player);
        self.host.set_player_state(self.player.lock().clone());
        self.show_tv = true;
    }

    fn advance_gallery(&mut self, delta: isize) {
        let mut player = self.player.lock();
        let Some(gallery) = player.gallery.as_mut() else { return };
        if gallery.slides.is_empty() {
            return;
        }
        let len = gallery.slides.len() as isize;
        gallery.index = (gallery.index as isize + delta).rem_euclid(len) as usize;
        let slide = gallery.slides.get(gallery.index).cloned();
        if let Some(slide) = slide {
            player.image_src = Some(slide.src);
            player.image_title = slide.label;
        }
        drop(player);
        self.host.set_player_state(self.player.lock().clone());
    }

    fn roll(&mut self, expr: &str, show: bool) {
        let result = roll_expr(expr);
        self.dice_log.insert(0, format!("{} → {} {}", result.expr, result.total, result.detail));
        if show {
            let mut player = self.player.lock();
            player.dice = Some(DiceThrow {
                expr: result.expr,
                total: result.total,
                detail: result.detail,
                faces: result.faces,
                started_at: now_ms(),
            });
            self.host.set_player_state(player.clone());
            self.show_tv = true;
        }
    }

    fn go_back(&mut self) {
        if self.history_index == 0 || self.note_history.is_empty() {
            return;
        }
        self.history_index -= 1;
        let path = self.note_history[self.history_index].clone();
        self.navigating_history = true;
        self.open_file(&path);
        self.navigating_history = false;
    }

    fn load_audio_prefs(&mut self, folder: &Path) {
        let Ok(raw) = fs::read_to_string(folder.join("audio.json")) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let number = |key: &str, fallback: f32| {
            value.get(key).and_then(|item| item.as_f64()).map(|item| item as f32).unwrap_or(fallback)
        };
        self.volumes = (
            number("masterVolume", self.volumes.0),
            number("musicVolume", self.volumes.1),
            number("ambienceVolume", self.volumes.2),
            number("sfxVolume", self.volumes.3),
        );
        self.music_loop = value.get("loopPlaylist").and_then(|item| item.as_bool()).unwrap_or(true);
    }

    fn save_audio_prefs(&self) {
        let Some(campaign) = &self.campaign else { return };
        let path = campaign.folder.join("audio.json");
        let mut value = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        if let Some(object) = value.as_object_mut() {
            object.insert("masterVolume".into(), serde_json::json!(self.volumes.0));
            object.insert("musicVolume".into(), serde_json::json!(self.volumes.1));
            object.insert("ambienceVolume".into(), serde_json::json!(self.volumes.2));
            object.insert("sfxVolume".into(), serde_json::json!(self.volumes.3));
            object.insert("loopPlaylist".into(), serde_json::json!(self.music_loop));
        }
        let _ = fs::write(path, serde_json::to_vec_pretty(&value).unwrap_or_default());
    }

    fn play_playlist_track(&mut self, playlist_id: &str, index: usize) {
        let Some(campaign) = self.campaign.clone() else { return };
        let Some(playlist) = self.audio_lib.music.iter().find(|playlist| playlist.id == playlist_id) else {
            return;
        };
        let Some(track) = playlist.tracks.get(index).cloned() else { return };
        self.mixer.play_music(
            &campaign.folder.join(&track.relative_path),
            self.volumes.0 * self.volumes.1,
        );
        self.music_playing = Some(track.relative_path);
        self.music_playlist = Some(playlist_id.to_string());
        self.music_index = index;
        self.publish_mixer();
        self.save_audio_prefs();
    }

    fn advance_finished_music(&mut self) {
        if self.music_playlist.is_none() || self.mixer.music_paused() || !self.mixer.music_finished() {
            return;
        }
        let Some(playlist_id) = self.music_playlist.clone() else { return };
        let len = self
            .audio_lib
            .music
            .iter()
            .find(|playlist| playlist.id == playlist_id)
            .map(|playlist| playlist.tracks.len())
            .unwrap_or(0);
        if len == 0 {
            return;
        }
        let next = self.music_index + 1;
        if next < len {
            self.play_playlist_track(&playlist_id, next);
        } else if self.music_loop {
            self.play_playlist_track(&playlist_id, 0);
        } else {
            self.mixer.stop_music();
            self.music_playing = None;
            self.music_playlist = None;
            self.publish_mixer();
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
                        if self.update_from_button || dismissed.as_deref() != Some(offer.version.as_str()) {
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
                ui.label(format!("Tableside {} is available.", offer.version));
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

    fn persist_combat(&mut self) {
        if let Some(campaign) = &self.campaign {
            let _ = save_combat(&campaign.folder, &campaign.combat);
            let mut player = self.player.lock();
            player.apply_combat(&campaign.combat, campaign.system);
            self.host.set_player_state(player.clone());
        }
    }

    fn publish_mixer(&mut self) {
        let mut files = HashMap::new();
        let mut mixer = MixerSnapshot {
            music_volume: self.volumes.1,
            ambience_volume: self.volumes.2,
            sfx_volume: self.volumes.3,
            master_volume: self.volumes.0,
            master_muted: false,
            ..Default::default()
        };
        if let (Some(campaign), Some(path)) = (&self.campaign, &self.music_playing) {
            let id = mixer_file_id("music", path);
            files.insert(id.clone(), campaign.folder.join(path));
            mixer.music = Some(tableside_host::mixer_track(&id, path));
        }
        if let (Some(campaign), Some(path)) = (&self.campaign, &self.ambience_playing) {
            let id = mixer_file_id("ambience", path);
            files.insert(id.clone(), campaign.folder.join(path));
            mixer.ambience = Some(tableside_host::mixer_track(&id, path));
        }
        if let Some(campaign) = &self.campaign {
            for (id, path) in &self.live_sfx {
                files.insert(id.clone(), campaign.folder.join(path));
                mixer.sfx.push(tableside_host::mixer_track(id, path));
            }
        }
        self.host.set_mixer(mixer, files);
    }
}

impl eframe::App for DmApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::S)) {
            self.show_to_players();
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::X)) {
            let mut player = self.player.lock();
            player.clear_picture();
            self.host.set_player_state(player.clone());
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::T)) {
            if let Some(campaign) = self.campaign.as_mut() {
                campaign.combat.next_turn();
            }
            self.persist_combat();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) && self.editing {
            self.save_note();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !(self.editing
                && self.map_data.is_none()
                && (self.editor.popup_open || ctx.any_popup_open()))
        {
            if self.editing {
                if let Some(path) = self.open_path.clone() {
                    self.open_file(&path);
                }
            } else {
                self.show_file_search = false;
                self.file_query.clear();
            }
        }
        if ctx.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::F)) || i.key_pressed(egui::Key::Slash)) {
            self.show_file_search = true;
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)) {
            self.go_back();
        }
        self.advance_finished_music();
        self.poll_updates();
        if let Some(until) = self.hourglass_until {
            let remaining = (until - now_ms()).max(0);
            let mut player = self.player.lock();
            if let Some(glass) = player.hourglass.as_mut() {
                glass.remaining_ms = remaining;
                glass.running = remaining > 0;
            }
            drop(player);
            self.host.set_player_state(self.player.lock().clone());
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.show_tv {
            let player = self.player.clone();
            let folder = self.campaign.as_ref().map(|c| c.folder.clone());
            let mut tv = egui::ViewportBuilder::default()
                .with_title("Tableside — Players")
                .with_inner_size([1280.0, 720.0]);
            if self.monitors > 1 {
                tv = tv.with_monitor(1).with_fullscreen(true);
            }
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("tableside-tv"),
                tv,
                |ui, _class| {
                    if ui.input(|i| i.viewport().close_requested()) {
                        // handled after
                    }
                    let state = player.lock().clone();
                    draw_tv(ui, &state, folder.as_deref(), &mut self.tv_textures, &mut self.video);
                },
            );
        }

        egui::Panel::top("header")
            .frame(theme::panel(theme::PANEL, 10))
            .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(icon) = &self.header_icon {
                    ui.image((icon.id(), Vec2::splat(28.0)));
                }
                theme::heading(ui, APP_NAME, 23.0);
                ui.label(egui::RichText::new(format!("v{APP_VERSION}")).small().color(theme::MUTED));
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
                let campaign_name = self.campaign.as_ref().map(|c| c.name.clone())
                    .unwrap_or_else(|| "No campaign".into());
                ui.label(egui::RichText::new(campaign_name).family(theme::bold()));
                ui.menu_button("Campaign", |ui| {
                    if ui.button("Open campaign…").clicked() {
                        ui.close();
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.open_folder(folder);
                        }
                    }
                    if ui.button("Open sample campaign").clicked() {
                        ui.close();
                        self.open_sample();
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("New campaign").color(theme::MUTED));
                    ui.selectable_value(&mut self.new_system, SystemId::Dnd5e, SystemId::Dnd5e.label());
                    ui.selectable_value(&mut self.new_system, SystemId::Pf2e, SystemId::Pf2e.label());
                    ui.selectable_value(&mut self.new_system, SystemId::V5, SystemId::V5.label());
                    if ui.button("Choose folder for new campaign…").clicked() {
                        ui.close();
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let name = folder
                                .file_name()
                                .and_then(|value| value.to_str())
                                .unwrap_or("Campaign")
                                .to_string();
                            match create_campaign(&folder, &name, self.new_system, "classic") {
                                Ok(()) => self.open_folder(folder),
                                Err(error) => {
                                    self.status = format!("Could not create that campaign: {error}")
                                }
                            }
                        }
                    }
                    ui.separator();
                    if ui.button("Check for updates").clicked() {
                        ui.close();
                        self.start_update_check(true);
                    }
                });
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
                if ui.selectable_label(self.show_web, "Web sheet").clicked() {
                    self.show_web = !self.show_web;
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
                    let mut player = self.player.lock();
                    player.clear_picture();
                    self.shown_map = None;
                    self.hourglass_until = None;
                    self.host.set_player_state(player.clone());
                }
                let mut open = None;
                if let Some(campaign) = &self.campaign {
                    ui.separator();
                    for folder in ["Sessions", "Party", "NPCs", "Maps", "Bestiary", "Places"] {
                        let prefix = format!("{folder}/");
                        let files: Vec<&String> = campaign.files.iter()
                            .filter(|f| f.starts_with(&prefix) && (f.ends_with(".md") || f.ends_with(".markdown")))
                            .collect();
                        if files.is_empty() {
                            continue;
                        }
                        ui.menu_button(folder, |ui| {
                            egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                                for file in files {
                                    if ui.selectable_label(self.open_path.as_deref() == Some(file.as_str()), display_file_name(file)).clicked() {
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
            });
            if self.mode == TableMode::Vtt {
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
                }
                ui.label(status.setup_note);
            }
            if !self.status.is_empty()
                && !matches!(self.status.as_str(), "Campaign open." | "Opened the last campaign from this PC.")
            {
                ui.label(egui::RichText::new(&self.status).small().color(theme::MUTED));
            }
        });
        self.draw_update_prompt(&ctx);

if self.show_left {
        egui::Panel::left("files")
            .resizable(true)
            .default_size(264.0)
            .frame(theme::panel(theme::PANEL, 12))
            .show(ui, |ui| {
                theme::heading(ui, "Players see", 18.0);
                let (preview, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 140.0),
                    Sense::hover(),
                );
                let state = self.player.lock().clone();
                let folder = self.campaign.as_ref().map(|c| c.folder.clone());
                let painter = ui.painter().with_clip_rect(preview);
                painter.rect_filled(preview, 4.0, Color32::BLACK);
                if let (Some(folder), Some(src)) = (folder.as_deref(), state.image_src.as_deref()) {
                    if let Some(rel) = tableside_core::paths::parse_tabledm_file(src) {
                        if let Some(tex) = self.textures.get(ui.ctx(), &folder.join(rel)) {
                            painter.image(
                                tex.id(),
                                preview.shrink(4.0),
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        }
                    }
                }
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
                } else if !state.image_title.is_empty() {
                    state.image_title.clone()
                } else {
                    state.campaign_title.clone()
                };
                painter.text(
                    preview.center(),
                    egui::Align2::CENTER_CENTER,
                    caption,
                    egui::FontId::proportional(16.0),
                    GOLD,
                );
                if ui.button(if self.show_tv { "Hide player TV" } else { "Show player TV" }).clicked() {
                    self.show_tv = !self.show_tv;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    theme::heading(ui, "Files", 18.0);
                    if ui.button("Find").clicked() {
                        self.show_file_search = !self.show_file_search;
                    }
                    if ui.button("Back").clicked() {
                        self.go_back();
                    }
                });
                if self.show_file_search {
                    ui.text_edit_singleline(&mut self.file_query);
                    let query = self.file_query.to_lowercase();
                    if let Some(campaign) = self.campaign.clone() {
                        for path in campaign.files.iter().filter(|path| path.to_lowercase().contains(&query)) {
                            if ui.selectable_label(self.open_path.as_deref() == Some(path.as_str()), path).clicked() {
                                self.open_file(path);
                            }
                        }
                    }
                }
                let dice_height = 195.0 + 22.0 * self.dice_log.iter().take(5).count() as f32;
                let tree_height = (ui.available_height() - dice_height).max(80.0);
                egui::ScrollArea::vertical()
                    .id_salt("tree")
                    .max_height(tree_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                    if let Some(campaign) = self.campaign.clone() {
                        for node in &campaign.tree {
                            self.draw_node(ui, node, 0);
                        }
                    }
                });
                ui.separator();
                theme::heading(ui, "Dice", 18.0);
                ui.horizontal_wrapped(|ui| {
                    for expr in ["1d4", "1d6", "1d8", "1d10", "1d12", "1d20", "1d100"] {
                        if ui.button(expr).clicked() {
                            self.roll(expr, true);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    let input_width = (ui.available_width() - 65.0).max(60.0);
                    ui.add(egui::TextEdit::singleline(&mut self.dice_expr).desired_width(input_width));
                    if ui.button("Roll").clicked() {
                        let expr = self.dice_expr.clone();
                        self.roll(&expr, true);
                    }
                });
                for line in self.dice_log.iter().take(5) {
                    ui.label(line);
                }
            });
}

if self.show_right {
        egui::Panel::right("rail")
            .resizable(true)
            .default_size(320.0)
            .frame(theme::panel(theme::PANEL, 12))
            .show(ui, |ui| match self.right {
                RightPanel::Combat => self.draw_combat(ui),
                RightPanel::Music => self.draw_music(ui),
                RightPanel::Lookup => self.draw_lookup(ui),
            });
}

        egui::CentralPanel::default()
            .frame(theme::panel(theme::BG, 18))
            .show(ui, |ui| {
            if self.show_web {
                ui.horizontal(|ui| {
                    ui.label("DM web sheet");
                    if ui.button("Beyond").clicked() {
                        self.web.go(tableside_core::beyond::BEYOND_HOME);
                    }
                    if let Some(error) = &self.web.error {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    }
                });
                self.web.ensure(frame, false);
                let rect = ui.available_rect_before_wrap();
                ui.add(egui::EmbeddedView::new(egui::Id::new("dm-web")).above().size(rect.size()));
                self.web.place(Some(rect), ctx.pixels_per_point());
                return;
            } else {
                self.web.place(None, 1.0);
            }
            let Some(path) = self.open_path.clone() else {
                ui.centered_and_justified(|ui| {
                    ui.label("Open a note from the file tree.");
                });
                return;
            };
            ui.horizontal_wrapped(|ui| {
                theme::heading(ui, display_file_name(&path), 18.0).on_hover_text(&path);
                if self.editing {
                    if ui.button("Save").clicked() {
                        self.save_note();
                    }
                    if ui.button("Cancel").clicked() {
                        self.editor = note_editor::EditorState::default();
                        self.open_file(&path);
                    }
                } else if ui.button("Edit").clicked() {
                    self.editor = note_editor::EditorState::default();
                    self.editing = true;
                }
                if extract_crawl(&self.note_text).is_some() && ui.button("Play crawl").clicked() {
                    self.play_crawl();
                }
                let scenes = extract_scenes(&self.note_text);
                for kind in ["legend", "gallery", "video", "phone", "hyperspace"] {
                    if scenes.iter().any(|scene| scene.kind == kind)
                        && ui.button(format!("Show {kind}")).clicked()
                    {
                        self.play_scene(kind);
                    }
                }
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
                    if self.player.lock().hourglass.is_some() && ui.button("Stop hourglass").clicked() {
                        self.hourglass_until = None;
                        self.player.lock().hourglass = None;
                        self.host.set_player_state(self.player.lock().clone());
                        ui.close();
                    }
                    if ui.button("Box of Doom").clicked() {
                        self.roll_box_of_doom();
                        ui.close();
                    }
                });
            });
            ui.separator();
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
                    if let Some(campaign) = &self.campaign {
                        if let Some(tex) = self.textures.get(ui.ctx(), &campaign.folder.join(&image)) {
                            let size = tex.resolution_vec2();
                            let available = ui.available_size();
                            let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
                            ui.image((tex.id(), size * scale));
                        }
                    }
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("Selected image: {}", display_file_name(&image))).color(theme::MUTED));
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
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.note_text)
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .font(egui::TextStyle::Monospace),
                );
                if response.changed() {
                    self.note_dirty = true;
                }
            } else {
                let mut follow = None;
                egui::ScrollArea::vertical().id_salt(("reading", &path)).show(ui, |ui| {
                    follow = draw_markdown(
                        ui,
                        &self.note_text,
                        self.campaign.as_ref(),
                        &path,
                        &mut self.textures,
                        &mut self.selected_image,
                    );
                });
                if let Some(target) = follow {
                    self.open_file(&target);
                }
            }
        });

        if self.mode == TableMode::Vtt {
            egui::Window::new("Seats")
                .default_pos([980.0, 80.0])
                .show(&ctx, |ui| {
                    let status = self.host.status();
                    for seat in status.seats {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} · {} · {}", seat.username, seat.character_name, seat.token_label));
                            if ui.small_button("Kick").clicked() {
                                self.host.kick(&seat.id);
                            }
                            if ui.small_button("Reset").clicked() {
                                self.host.reset_password(&seat.id);
                            }
                            if ui.small_button("Remove").clicked() {
                                self.host.remove_seat(&seat.id);
                            }
                        });
                        if let Some(map) = &self.map_data {
                            ui.horizontal(|ui| {
                                for token in &map.tokens {
                                    if ui.small_button(format!("Assign {}", token.label)).clicked() {
                                        self.host.assign_token(&seat.id, Some(token.id.clone()));
                                    }
                                }
                            });
                        }
                    }
                });
        }
    }
}

impl DmApp {
    fn draw_node(&mut self, ui: &mut egui::Ui, node: &CampaignTreeNode, depth: usize) {
        if node.kind == "dir" {
            egui::CollapsingHeader::new(&node.name)
                .id_salt(&node.relative_path)
                .default_open(depth == 0 && node.name.eq_ignore_ascii_case("Start Here"))
                .show(ui, |ui| {
                    if let Some(children) = &node.children {
                        for child in children {
                            self.draw_node(ui, child, depth + 1);
                        }
                    }
                });
        } else if ui
            .selectable_label(
                self.open_path.as_deref() == Some(node.relative_path.as_str()),
                display_file_name(&node.name),
            )
            .on_hover_text(&node.relative_path)
            .clicked()
        {
            self.open_file(&node.relative_path);
        }
    }

    fn draw_map_editor(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.map_tool, MapTool::Pan, "Pan");
            ui.selectable_value(&mut self.map_tool, MapTool::FogCover, "Fog");
            ui.selectable_value(&mut self.map_tool, MapTool::FogClear, "Clear fog");
            ui.selectable_value(&mut self.map_tool, MapTool::Token, "Token");
            if ui.button("Save map").clicked() {
                self.save_note();
            }
        });
        let Some(campaign) = self.campaign.clone() else { return };
        let Some(path) = self.open_path.clone() else { return };
        let Some(map) = self.map_data.clone() else { return };
        let Some(image) = resolve_map_image(&campaign, &path, &map.image) else {
            ui.label("Map image is missing.");
            return;
        };
        let Some(tex) = self.textures.get(ui.ctx(), &campaign.folder.join(&image)) else {
            ui.label("Could not load the map image.");
            return;
        };
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        let fitted = fit(rect, tex.size_vec2());
        ui.painter().image(
            tex.id(),
            fitted,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        if matches!(self.map_tool, MapTool::FogCover | MapTool::FogClear)
            && (response.dragged() || response.clicked())
        {
            if let Some(pos) = response.interact_pointer_pos() {
                if fitted.contains(pos) {
                    let x = (pos.x - fitted.min.x) / fitted.width();
                    let y = (pos.y - fitted.min.y) / fitted.height();
                    if self.fog_cells.is_empty() {
                        self.fog_cells = decode_fog("", DEFAULT_FOG_SIZE);
                    }
                    let value = if self.map_tool == MapTool::FogCover { 1 } else { 0 };
                    paint_fog_disk(&mut self.fog_cells, x, y, 0.04, value);
                    self.note_dirty = true;
                    self.publish_shown_map();
                }
            }
        }
        let size = if self.fog_cells.is_empty() {
            map.fog_size
        } else {
            tableside_core::fog::fog_size_of(&self.fog_cells)
        };
        let cells = if self.fog_cells.is_empty() {
            decode_fog(&map.fog, size)
        } else {
            self.fog_cells.clone()
        };
        let cw = fitted.width() / size as f32;
        let ch = fitted.height() / size as f32;
        for y in 0..size {
            for x in 0..size {
                if cells.get((y * size + x) as usize).copied().unwrap_or(0) != 0 {
                    let cell = Rect::from_min_size(
                        Pos2::new(fitted.min.x + x as f32 * cw, fitted.min.y + y as f32 * ch),
                        Vec2::new(cw + 0.4, ch + 0.4),
                    );
                    ui.painter()
                        .rect_filled(cell, 0.0, Color32::from_black_alpha(160));
                }
            }
        }
        for pin in &map.pins {
            let center = Pos2::new(
                fitted.min.x + pin.x * fitted.width(),
                fitted.min.y + pin.y * fitted.height(),
            );
            ui.painter().circle_filled(center, 8.0, GOLD);
            ui.painter().text(
                center + Vec2::new(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &pin.label,
                egui::FontId::proportional(14.0),
                GOLD,
            );
        }
        let mut tokens = map.tokens.clone();
        for token in &mut tokens {
            let center = Pos2::new(
                fitted.min.x + token.x * fitted.width(),
                fitted.min.y + token.y * fitted.height(),
            );
            let color = match token.kind {
                tableside_core::map::TokenKind::Pc => Color32::from_rgb(0x4C, 0x8B, 0xF5),
                tableside_core::map::TokenKind::Monster => Color32::from_rgb(0xC4, 0x4B, 0x3A),
                tableside_core::map::TokenKind::Npc => Color32::from_rgb(0xC9, 0xA2, 0x27),
            };
            ui.painter().circle_filled(center, 16.0, color);
            ui.painter()
                .circle_stroke(center, 16.0, egui::Stroke::new(2.0, Color32::WHITE));
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                token.label.chars().next().unwrap_or('?'),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
            ui.painter().text(
                center + Vec2::new(0.0, 18.0),
                egui::Align2::CENTER_TOP,
                &token.label,
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
            if self.map_tool == MapTool::Token && response.dragged() {
                if let Some(pos) = response.interact_pointer_pos() {
                    if (pos - center).length() < 18.0 && fitted.contains(pos) {
                        token.x = ((pos.x - fitted.min.x) / fitted.width()).clamp(0.0, 1.0);
                        token.y = ((pos.y - fitted.min.y) / fitted.height()).clamp(0.0, 1.0);
                    }
                }
            }
        }
        let moved = self
            .map_data
            .as_ref()
            .map(|data| data.tokens != tokens)
            .unwrap_or(false);
        if let Some(data) = self.map_data.as_mut() {
            data.tokens = tokens;
        }
        if moved || self.note_dirty {
            self.publish_shown_map();
        }
        ui.horizontal_wrapped(|ui| {
            for character in campaign.party.iter().chain(campaign.npcs.iter()).chain(campaign.bestiary.iter()) {
                if ui.button(format!("Add {}", character.name)).clicked() {
                    if let Some(data) = self.map_data.as_mut() {
                        data.tokens.push(tableside_core::map::MapToken {
                            id: format!("tok-{}", data.tokens.len() + 1),
                            kind: match character.kind {
                                CombatantKind::Pc => tableside_core::map::TokenKind::Pc,
                                CombatantKind::Npc => tableside_core::map::TokenKind::Npc,
                                CombatantKind::Monster => tableside_core::map::TokenKind::Monster,
                            },
                            source: character.relative_path.clone(),
                            x: 0.5,
                            y: 0.5,
                            space: tableside_core::map::CreatureSpace::Medium,
                            label: character.name.clone(),
                            image: String::new(),
                            combatant_id: None,
                        });
                    }
                }
            }
        });
    }

    fn draw_combat(&mut self, ui: &mut egui::Ui) {
        theme::heading(ui, "Combat", 20.0);
        let mut start = false;
        let mut next = false;
        let mut prev = false;
        let mut end = false;
        let mut add_party = false;
        let mut show = false;
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add all players").clicked() {
                add_party = true;
            }
            if ui.button("Start combat").clicked() {
                start = true;
            }
            if ui.button("Roll NPCs").clicked() {
                if let Some(campaign) = self.campaign.as_mut() {
                    for row in &mut campaign.combat.combatants {
                        if row.kind != CombatantKind::Pc {
                            row.initiative = roll_expr("1d20").total;
                        }
                    }
                    campaign.combat.sort();
                }
                self.persist_combat();
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Previous turn").clicked() {
                prev = true;
            }
            if ui.button("Next turn").clicked() {
                next = true;
            }
            if ui.button("End combat").clicked() {
                end = true;
            }
        });
        if ui.button("Show to players").clicked() {
            show = true;
        }
        if let Some(campaign) = self.campaign.as_mut() {
            if add_party {
                for pc in campaign.party.clone() {
                    if campaign.combat.combatants.iter().any(|c| c.name == pc.name) {
                        continue;
                    }
                    campaign.combat.combatants.push(Combatant {
                        id: pc.id.clone(),
                        name: pc.name.clone(),
                        kind: CombatantKind::Pc,
                        initiative: 10,
                        hp: pc.hp,
                        max_hp: pc.max_hp,
                        ac: pc.ac,
                        willpower: None,
                        max_willpower: None,
                        hunger: None,
                        notes: None,
                        source_id: Some(pc.relative_path),
                        conditions: Vec::new(),
                    });
                }
            }
            if start {
                for row in &mut campaign.combat.combatants {
                    if row.kind != CombatantKind::Pc && row.initiative == 0 {
                        row.initiative = roll_expr("1d20").total;
                    }
                }
                campaign.combat.start();
                campaign.combat.show_order_to_players = true;
            }
            if next {
                campaign.combat.next_turn();
            }
            if prev {
                campaign.combat.previous_turn();
            }
            if end {
                campaign.combat = Default::default();
            }
            if show {
                campaign.combat.show_order_to_players = !campaign.combat.show_order_to_players;
            }
            dirty = add_party || start || next || prev || end || show;
            ui.separator();
            ui.label(egui::RichText::new(format!("Round {}", campaign.combat.round)).color(GOLD));
            let ids: Vec<String> = campaign.combat.combatants.iter().map(|c| c.id.clone()).collect();
            if ids.is_empty() {
                ui.label(egui::RichText::new("No combatants yet. Add the players to begin.").color(theme::MUTED));
            }
            egui::ScrollArea::vertical().id_salt("combat-list").show(ui, |ui| {
                for id in ids {
                    let active = campaign.combat.active_id.as_deref() == Some(id.as_str());
                    if let Some(row) = campaign.combat.combatants.iter_mut().find(|c| c.id == id) {
                        egui::Frame::new()
                            .fill(theme::RAISED)
                            .stroke(egui::Stroke::new(1.0, if active { GOLD } else { theme::LINE }))
                            .corner_radius(5)
                            .inner_margin(8)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&row.name).family(theme::bold())
                                        .color(if active { GOLD } else { INK }));
                                    ui.label(egui::RichText::new(format!("AC {}", row.ac)).small().color(theme::MUTED));
                                });
                                ui.horizontal_wrapped(|ui| {
                                    dirty |= ui
                                        .add(egui::DragValue::new(&mut row.initiative).prefix("Init "))
                                        .changed();
                                    dirty |= ui.add(egui::DragValue::new(&mut row.hp).prefix("HP ")).changed();
                                    ui.label(format!("/ {}", row.max_hp));
                                });
                                let fraction = if row.max_hp > 0 {
                                    (row.hp as f32 / row.max_hp as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                ui.add(egui::ProgressBar::new(fraction).desired_height(4.0)
                                    .fill(if fraction > 0.5 { theme::MOSS } else { theme::BLOOD }));
                            });
                    }
                }
            });
        }
        if dirty {
            self.persist_combat();
        }
    }

    fn draw_music(&mut self, ui: &mut egui::Ui) {
        ui.heading("Music");
        let before = self.volumes;
        ui.add(egui::Slider::new(&mut self.volumes.0, 0.0..=1.0).text("Master"));
        ui.add(egui::Slider::new(&mut self.volumes.1, 0.0..=1.0).text("Music"));
        ui.add(egui::Slider::new(&mut self.volumes.2, 0.0..=1.0).text("Ambience"));
        ui.add(egui::Slider::new(&mut self.volumes.3, 0.0..=1.0).text("Sfx"));
        if before != self.volumes {
            self.mixer
                .set_volumes(self.volumes.0, self.volumes.1, self.volumes.2);
            self.publish_mixer();
            self.save_audio_prefs();
        }
        ui.horizontal(|ui| {
            if ui.button(if self.mixer.music_paused() { "Play" } else { "Pause" }).clicked() {
                if self.mixer.music_paused() {
                    self.mixer.resume_music();
                } else {
                    self.mixer.pause_music();
                }
            }
            if ui.button("Skip").clicked() {
                if let Some(playlist_id) = self.music_playlist.clone() {
                    let len = self
                        .audio_lib
                        .music
                        .iter()
                        .find(|playlist| playlist.id == playlist_id)
                        .map(|playlist| playlist.tracks.len())
                        .unwrap_or(0);
                    let next = self.music_index + 1;
                    if next < len {
                        self.play_playlist_track(&playlist_id, next);
                    } else if self.music_loop && len > 0 {
                        self.play_playlist_track(&playlist_id, 0);
                    } else {
                        self.mixer.stop_music();
                        self.music_playing = None;
                        self.music_playlist = None;
                        self.publish_mixer();
                    }
                }
            }
            ui.checkbox(&mut self.music_loop, "Loop");
        });
        if let Some(path) = &self.music_playing {
            ui.label(format!("Now playing {path}"));
        }
        if ui.button("Stop all").clicked() {
            self.mixer.stop_all();
            self.music_playing = None;
            self.music_playlist = None;
            self.ambience_playing = None;
            self.live_sfx.clear();
            self.publish_mixer();
        }
        let Some(campaign) = self.campaign.clone() else { return };
        ui.label("Music moods");
        for playlist in self.audio_lib.music.clone() {
            ui.collapsing(&playlist.name, |ui| {
                if ui.button(format!("Play {}", playlist.name)).clicked() {
                    self.play_playlist_track(&playlist.id, 0);
                }
                for (index, track) in playlist.tracks.iter().enumerate() {
                    if ui.button(&track.name).clicked() {
                        self.play_playlist_track(&playlist.id, index);
                    }
                }
            });
        }
        ui.label("Ambience");
        for playlist in self.audio_lib.ambience.clone() {
            for track in playlist.tracks {
                if ui.button(&track.name).clicked() {
                    self.mixer.play_ambience(
                        &campaign.folder.join(&track.relative_path),
                        self.volumes.0 * self.volumes.2,
                    );
                    self.ambience_playing = Some(track.relative_path);
                    self.publish_mixer();
                }
            }
        }
        ui.label("Soundboard");
        for playlist in self.audio_lib.sfx.clone() {
            for track in playlist.tracks {
                if ui.button(&track.name).clicked() {
                    self.mixer
                        .play_sfx(&campaign.folder.join(&track.relative_path), self.volumes.0 * self.volumes.3);
                    self.sfx_seq += 1;
                    let id = format!("sfx-{}", self.sfx_seq);
                    self.live_sfx.push((id, track.relative_path.clone()));
                    if self.live_sfx.len() > 4 {
                        self.live_sfx.remove(0);
                    }
                    self.publish_mixer();
                }
            }
        }
        if self.audio_lib.music.is_empty() && self.audio_lib.ambience.is_empty() && self.audio_lib.sfx.is_empty() {
            ui.label("Drop audio files into Audio/Music, Audio/Ambience, or Audio/Sfx.");
        }
    }

    fn draw_lookup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Lookup");
        ui.text_edit_singleline(&mut self.lookup_query);
        let hits: Vec<(String, String, String, String)> = search(&self.lookup, &self.lookup_query, None)
            .into_iter()
            .map(|hit| {
                (
                    hit.kind.clone(),
                    hit.name.clone(),
                    hit.detail.clone(),
                    hit.text.clone(),
                )
            })
            .collect();
        for (kind, name, detail, text) in hits {
            let open = self.lookup_open.as_deref() == Some(name.as_str());
            if ui
                .selectable_label(open, format!("{kind} · {name}"))
                .clicked()
            {
                self.lookup_open = Some(name.clone());
            }
            if open {
                ui.label(detail);
                if !text.is_empty() {
                    ui.label(text);
                }
            } else {
                ui.label(detail);
            }
        }
        if self.lookup.is_empty() {
            ui.label("The bundled SRD pack was not found.");
        }
    }
}

#[path = "markdown.rs"]
mod markdown;
#[path = "note_editor.rs"]
mod note_editor;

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
