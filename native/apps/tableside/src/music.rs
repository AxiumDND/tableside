use super::*;
use crate::audio::{convert_audio, Layer};
use std::time::{Duration, Instant};
use tableside_core::audio::{
    audio_root, format_time, import_audio, is_audio_path, next_track, resolve_audio, track_name,
};

pub(super) struct AudioUi {
    /// Master, music, ambience, sound effects.
    muted: [bool; 4],
    shuffle: bool,
    music_pick: Option<String>,
    ambience_pick: Option<String>,
    paused: bool,
    output: String,
    outputs: Vec<String>,
    music_generation: u64,
    ambience_generation: u64,
    scene_generation: u64,
    sfx_stop_generation: u64,
    pub(super) scene: Option<SceneAudio>,
    sfx_times: HashMap<String, i64>,
    last_scan: Option<Instant>,
    pub(super) combat_active: bool,
    combat_cues: bool,
}

impl Default for AudioUi {
    fn default() -> Self {
        Self {
            muted: [false; 4],
            shuffle: true,
            music_pick: None,
            ambience_pick: None,
            paused: false,
            output: String::new(),
            outputs: Vec::new(),
            music_generation: 0,
            ambience_generation: 0,
            scene_generation: 0,
            sfx_stop_generation: 0,
            scene: None,
            sfx_times: HashMap::new(),
            last_scan: None,
            combat_active: false,
            combat_cues: true,
        }
    }
}

#[derive(Default)]
pub(super) struct SceneAudio {
    pub kind: String,
    pause_music: bool,
    resume_music: bool,
    pub music: Option<String>,
    pub music_at: i64,
    pub music_end: Option<i64>,
    playing: Option<String>,
    playing_file: Option<PathBuf>,
    pub loop_path: Option<String>,
    pub loop_at: i64,
    loop_playing: bool,
    pub enter: Option<String>,
    pub enter_at: i64,
    pub exit: Option<String>,
    pub video: Option<PathBuf>,
    video_rx: Option<Receiver<Result<PathBuf, String>>>,
    started_at: i64,
}

impl SceneAudio {
    pub fn new(kind: &str, pause_music: bool) -> Self {
        Self {
            kind: kind.into(),
            pause_music,
            started_at: now_ms(),
            ..Default::default()
        }
    }
}

pub(super) fn active_scene(player: &PlayerState) -> Option<&'static str> {
    if player.legend.is_some() {
        Some("legend")
    } else if player.crawl.is_some() {
        Some("crawl")
    } else if player.gallery.is_some() {
        Some("gallery")
    } else if player.video.is_some() {
        Some("video")
    } else if player.phone.is_some() {
        Some("phone")
    } else if player.hyperspace.is_some() {
        Some("hyperspace")
    } else if player.box_of_doom.is_some() {
        Some("box")
    } else {
        None
    }
}

pub(super) fn clean_ref(value: &str) -> Option<String> {
    let mut text = value.trim();
    if let Some(start) = text.find("[[") {
        if let Some(end) = text[start + 2..].find("]]") {
            text = &text[start + 2..start + 2 + end];
        }
    } else if text.starts_with("![") || text.starts_with('[') {
        if let (Some(start), Some(end)) = (text.find("]("), text.rfind(')')) {
            if start + 2 <= end {
                text = text[start + 2..end].trim_matches(['<', '>']);
            }
        }
    }
    let text = text.split('|').next().unwrap_or(text).trim();
    if text.is_empty()
        || matches!(
            text.to_ascii_lowercase().as_str(),
            "none" | "-" | "off" | "skip"
        )
    {
        None
    } else {
        Some(text.replace('\\', "/"))
    }
}

pub(super) fn field(scene: &tableside_core::scenes::SceneBlock, keys: &[&str]) -> Option<String> {
    for line in &scene.lines {
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().to_ascii_lowercase();
            if keys.contains(&key.as_str()) {
                return clean_ref(value);
            }
        }
    }
    None
}

pub(super) fn flag(value: Option<String>, default: bool) -> bool {
    match value {
        None => default,
        Some(v) => match v.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "no" | "off" | "never" | "manual" | "skip" | "-" => false,
            "1" | "true" | "yes" | "on" | "always" | "loop" | "repeat" | "mute" | "muted"
            | "silent" => true,
            _ => default,
        },
    }
}

fn section(ui: &mut egui::Ui, title: &str, can_add: bool) -> bool {
    let mut add = false;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title.to_uppercase())
                .small()
                .family(theme::bold())
                .color(theme::muted()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add = ui
                .add_enabled(can_add, egui::Button::new("Add audio…").small())
                .clicked();
        });
    });
    add
}

fn clock(ui: &mut egui::Ui, clock: Option<(f64, f64)>) {
    let (current, duration) = clock.unwrap_or((0.0, 0.0));
    let fraction = if duration > 0.0 {
        (current / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    ui.add(
        egui::ProgressBar::new(fraction)
            .desired_height(4.0)
            .fill(theme::gold()),
    );
    ui.label(
        egui::RichText::new(format!(
            "{} / {}",
            format_time(current),
            if duration > 0.0 {
                format_time(duration)
            } else {
                "—".into()
            }
        ))
        .small()
        .color(theme::muted()),
    );
}

impl DmApp {
    fn audio_file(&self, relative: &str) -> Option<PathBuf> {
        let campaign = self.campaign.as_ref()?;
        resolve_audio(&campaign.folder, &self.data_dir, relative)
    }

    pub(super) fn resolve_audio_ref(&self, value: &str) -> Option<String> {
        let value = clean_ref(value)?;
        let campaign = self.campaign.as_ref()?;
        if value.starts_with("builtin:") {
            return Some(value);
        }
        let direct = campaign.folder.join(&value);
        if !value.contains("..") && direct.is_file() && is_audio_path(&value) {
            return Some(value);
        }
        let lib = &self.audio_lib;
        let tracks: Vec<_> = lib
            .music
            .iter()
            .chain(&lib.ambience)
            .chain(&lib.sfx)
            .flat_map(|p| p.tracks.iter())
            .collect();
        let base = value.rsplit('/').next().unwrap_or(&value);
        tracks
            .iter()
            .find(|t| t.relative_path.eq_ignore_ascii_case(&value))
            .or_else(|| {
                tracks.iter().find(|t| {
                    t.relative_path
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .eq_ignore_ascii_case(base)
                })
            })
            .or_else(|| tracks.iter().find(|t| t.name.eq_ignore_ascii_case(&value)))
            .map(|t| t.relative_path.clone())
    }

    fn audio_gains(&self) -> [f32; 3] {
        let m = self.audio_ui.muted;
        let master = if m[0] { 0.0 } else { self.volumes.0 };
        [
            if m[1] { 0.0 } else { master * self.volumes.1 },
            if m[2] { 0.0 } else { master * self.volumes.2 },
            if m[3] { 0.0 } else { master * self.volumes.3 },
        ]
    }

    fn apply_audio_gains(&mut self) {
        let [music, ambience, sfx] = self.audio_gains();
        self.mixer.set_gains(music, ambience, sfx);
    }

    pub(super) fn reset_campaign_audio(&mut self) {
        self.mixer.silence();
        self.music_playing = None;
        self.music_playlist = None;
        self.music_index = 0;
        self.ambience_playing = None;
        self.live_sfx.clear();
        let previous_output = self.audio_ui.output.clone();
        let stop = self.audio_ui.sfx_stop_generation + 1;
        self.audio_ui = AudioUi {
            output: previous_output,
            sfx_stop_generation: stop,
            music_generation: self.audio_ui.music_generation,
            ambience_generation: self.audio_ui.ambience_generation,
            scene_generation: self.audio_ui.scene_generation,
            ..Default::default()
        };
        self.volumes = (0.85, 0.7, 0.35, 0.85);
        self.music_loop = true;
        self.mixer.error = None;
    }

    pub(super) fn load_audio_prefs(&mut self, folder: &Path) {
        let value = fs::read_to_string(folder.join("audio.json"))
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        let number = |key: &str, fallback: f32| {
            value
                .get(key)
                .and_then(|v| v.as_f64())
                .map(|v| (v as f32).clamp(0.0, 1.0))
                .unwrap_or(fallback)
        };
        let boolean = |key: &str, fallback: bool| {
            value.get(key).and_then(|v| v.as_bool()).unwrap_or(fallback)
        };
        self.volumes = (
            number("masterVolume", self.volumes.0),
            number("musicVolume", self.volumes.1),
            number("ambienceVolume", self.volumes.2),
            number("sfxVolume", self.volumes.3),
        );
        self.music_loop = boolean("loopPlaylist", true);
        let a = &mut self.audio_ui;
        a.muted = [
            boolean("masterMuted", false),
            boolean("musicMuted", false),
            boolean("ambienceMuted", false),
            boolean("sfxMuted", false),
        ];
        a.shuffle = boolean("shuffle", true);
        a.combat_cues = boolean("combatMusicCues", true);
        a.music_pick = value
            .get("lastMusicId")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        a.ambience_pick = value
            .get("lastAmbienceId")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let mut output = value
            .get("outputDeviceId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let outputs = MixerEngine::output_devices();
        if let Some(migrated) =
            tableside_core::audio_migration::migrate(&self.data_dir, &output, &outputs)
        {
            output = migrated;
            if let Err(error) = tableside_core::settings::patch_object(
                &folder.join("audio.json"),
                "outputDeviceId",
                serde_json::json!(output),
            ) {
                tracing::warn!("Could not save migrated audio output: {error}");
            }
        }
        self.mixer.set_output(&output);
        self.audio_ui.output = output;
        self.audio_ui.outputs = outputs;
        self.apply_audio_gains();
        self.publish_mixer();
    }

    pub(super) fn save_audio_prefs(&self) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        let path = campaign.folder.join("audio.json");
        let mut value = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        if !value.is_object() {
            value = serde_json::json!({});
        }
        if let Some(o) = value.as_object_mut() {
            let a = &self.audio_ui;
            for (key, v) in [
                ("masterVolume", serde_json::json!(self.volumes.0)),
                ("musicVolume", serde_json::json!(self.volumes.1)),
                ("ambienceVolume", serde_json::json!(self.volumes.2)),
                ("sfxVolume", serde_json::json!(self.volumes.3)),
                ("masterMuted", serde_json::json!(a.muted[0])),
                ("musicMuted", serde_json::json!(a.muted[1])),
                ("ambienceMuted", serde_json::json!(a.muted[2])),
                ("sfxMuted", serde_json::json!(a.muted[3])),
                ("shuffle", serde_json::json!(a.shuffle)),
                ("loopPlaylist", serde_json::json!(self.music_loop)),
                ("lastMusicId", serde_json::json!(a.music_pick)),
                ("lastAmbienceId", serde_json::json!(a.ambience_pick)),
                ("outputDeviceId", serde_json::json!(a.output)),
                ("combatMusicCues", serde_json::json!(a.combat_cues)),
            ] {
                o.insert(key.into(), v);
            }
        }
        let _ = fs::write(path, serde_json::to_vec_pretty(&value).unwrap_or_default());
    }

    pub(super) fn play_playlist_track(&mut self, playlist_id: &str, index: usize) {
        let Some(track) = self
            .audio_lib
            .music
            .iter()
            .find(|p| p.id == playlist_id)
            .and_then(|p| p.tracks.get(index))
            .cloned()
        else {
            return;
        };
        let Some(file) = self.audio_file(&track.relative_path) else {
            return;
        };
        if let Some(scene) = self.audio_ui.scene.as_mut() {
            scene.music = None;
            scene.playing = None;
            scene.playing_file = None;
            scene.pause_music = false;
            scene.resume_music = false;
            scene.video = None;
            scene.video_rx = None;
            self.mixer.stop(Layer::Scene);
        }
        self.apply_audio_gains();
        if !self.mixer.play(Layer::Music, &file, false, Duration::ZERO) {
            return;
        }
        self.music_playing = Some(track.relative_path);
        self.music_playlist = Some(playlist_id.to_string());
        self.music_index = index;
        self.audio_ui.music_pick = Some(playlist_id.to_string());
        self.audio_ui.paused = false;
        self.audio_ui.music_generation += 1;
        self.publish_mixer();
        self.save_audio_prefs();
    }

    fn play_selected_music(&mut self, playlist_id: &str) {
        if self.music_playlist.as_deref() == Some(playlist_id) && self.music_playing.is_some() {
            let scene_blocks = self
                .audio_ui
                .scene
                .as_ref()
                .map(|s| s.pause_music)
                .unwrap_or(false);
            if !scene_blocks {
                if self.audio_ui.paused {
                    self.resume_music();
                }
                return;
            }
        }
        let Some(playlist) = self.audio_lib.music.iter().find(|p| p.id == playlist_id) else {
            return;
        };
        if let Some(index) = next_track(
            &playlist.tracks,
            None,
            self.audio_ui.shuffle,
            true,
            rand::random(),
        ) {
            self.play_playlist_track(playlist_id, index);
        }
    }

    fn pause_music(&mut self) {
        if self.music_playing.is_some() {
            self.audio_ui.paused = true;
            if let Some(scene) = self.audio_ui.scene.as_mut() {
                scene.resume_music = false;
            }
            self.mixer.set_paused(Layer::Music, true);
            self.publish_mixer();
        }
    }

    fn resume_music(&mut self) {
        if self.music_playing.is_some() {
            self.audio_ui.paused = false;
            let blocked = self
                .audio_ui
                .scene
                .as_ref()
                .map(|s| s.pause_music)
                .unwrap_or(false);
            if blocked {
                if let Some(scene) = self.audio_ui.scene.as_mut() {
                    scene.resume_music = true;
                }
            } else {
                self.mixer.set_paused(Layer::Music, false);
            }
            self.publish_mixer();
        }
    }

    fn stop_music(&mut self) {
        self.mixer.stop(Layer::Music);
        self.music_playing = None;
        self.music_playlist = None;
        self.audio_ui.paused = false;
        if let Some(scene) = self.audio_ui.scene.as_mut() {
            scene.resume_music = false;
        }
        self.publish_mixer();
    }

    fn skip_music(&mut self, manual: bool) {
        let Some(playlist_id) = self.music_playlist.clone() else {
            return;
        };
        let Some(playlist) = self.audio_lib.music.iter().find(|p| p.id == playlist_id) else {
            self.stop_music();
            return;
        };
        let next = next_track(
            &playlist.tracks,
            self.music_playing.as_deref(),
            self.audio_ui.shuffle,
            manual || self.music_loop,
            rand::random(),
        );
        match next {
            Some(index) => {
                let was_paused = self.audio_ui.paused;
                if manual {
                    self.play_playlist_track(&playlist_id, index);
                } else {
                    // Automatic changes keep the same playlist and do not rewrite preferences.
                    let track = playlist.tracks[index].relative_path.clone();
                    let started = self
                        .audio_file(&track)
                        .map(|file| self.mixer.play(Layer::Music, &file, false, Duration::ZERO))
                        .unwrap_or(false);
                    if started {
                        self.music_playing = Some(track);
                        self.music_index = index;
                        self.audio_ui.music_generation += 1;
                        if was_paused {
                            self.mixer.set_paused(Layer::Music, true);
                        }
                        self.publish_mixer();
                    } else {
                        self.stop_music();
                    }
                }
            }
            None => self.stop_music(),
        }
    }

    fn play_ambience(&mut self, id: &str) {
        let Some(track) = self
            .audio_lib
            .ambience
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.tracks.first())
            .cloned()
        else {
            return;
        };
        if self.ambience_playing.as_deref() == Some(track.relative_path.as_str()) {
            return;
        }
        let Some(file) = self.audio_file(&track.relative_path) else {
            return;
        };
        self.apply_audio_gains();
        if self
            .mixer
            .play(Layer::Ambience, &file, true, Duration::ZERO)
        {
            self.ambience_playing = Some(track.relative_path);
            self.audio_ui.ambience_pick = Some(id.to_string());
            self.audio_ui.ambience_generation += 1;
            self.publish_mixer();
            self.save_audio_prefs();
        }
    }

    fn stop_ambience(&mut self) {
        self.mixer.stop(Layer::Ambience);
        self.ambience_playing = None;
        self.publish_mixer();
    }

    pub(super) fn trigger_sfx(&mut self, relative: &str, share: bool) {
        let Some(file) = self.audio_file(relative) else {
            self.mixer.error = Some("Could not find that sound.".into());
            return;
        };
        self.apply_audio_gains();
        self.sfx_seq += 1;
        let now = now_ms();
        let id = format!("sfx-{now}-{}", self.sfx_seq);
        let played = self.mixer.play_sfx(&id, &file);
        if share && (played || file.is_file()) {
            self.live_sfx.push((id.clone(), relative.to_string()));
            self.audio_ui.sfx_times.insert(id, now);
            while self.live_sfx.len() > 8 {
                let (old, _) = self.live_sfx.remove(0);
                self.audio_ui.sfx_times.remove(&old);
            }
            self.publish_mixer();
        }
    }

    fn stop_all_audio(&mut self) {
        self.mixer.stop_all();
        self.music_playing = None;
        self.music_playlist = None;
        self.ambience_playing = None;
        self.audio_ui.paused = false;
        self.live_sfx.clear();
        self.audio_ui.sfx_times.clear();
        self.audio_ui.sfx_stop_generation += 1;
        if let Some(scene) = self.audio_ui.scene.as_mut() {
            let kind = scene.kind.clone();
            *scene = SceneAudio::new(&kind, false);
        }
        self.publish_mixer();
    }

    pub(super) fn begin_scene_audio(&mut self, mut scene: SceneAudio) {
        let mut resume = self.music_playing.is_some() && !self.audio_ui.paused;
        if let Some(old) = self.audio_ui.scene.take() {
            if old.pause_music {
                resume = old.resume_music;
            }
            self.mixer.stop(Layer::Scene);
            self.mixer.stop(Layer::SceneLoop);
        }
        scene.resume_music = scene.pause_music && resume;
        if scene.pause_music {
            self.mixer.set_paused(Layer::Music, true);
        } else if resume {
            self.mixer.set_paused(Layer::Music, false);
        }
        self.audio_ui.scene = Some(scene);
        self.audio_ui.scene_generation += 1;
        self.publish_mixer();
    }

    pub(super) fn end_scene_audio(&mut self) {
        if let Some(scene) = self.audio_ui.scene.take() {
            self.mixer.stop(Layer::Scene);
            self.mixer.stop(Layer::SceneLoop);
            if scene.pause_music && scene.resume_music && !self.audio_ui.paused {
                self.mixer.set_paused(Layer::Music, false);
            }
            self.publish_mixer();
        }
    }

    pub(super) fn answer_phone(&mut self) {
        {
            let mut player = self.player.lock();
            if let Some(phone) = player.phone.as_mut() {
                phone.answered = true;
            }
            self.host.set_player_state(player.clone());
        }
        if let Some(scene) = self.audio_ui.scene.as_mut() {
            scene.loop_path = None;
            scene.loop_playing = false;
        }
        self.mixer.stop(Layer::SceneLoop);
        self.publish_mixer();
    }

    pub(super) fn arrive_hyperspace(&mut self) {
        let exit = self.audio_ui.scene.as_mut().and_then(|scene| {
            scene.loop_path = None;
            scene.loop_playing = false;
            scene.enter = None;
            scene.exit.take()
        });
        self.mixer.stop(Layer::SceneLoop);
        if let Some(exit) = exit {
            self.trigger_sfx(&exit, true);
        }
        let mut player = self.player.lock();
        if let Some(jump) = player.hyperspace.as_mut() {
            jump.arrived_at = Some(now_ms());
            if let Some(planet) = jump.planet_src.clone() {
                player.image_src = Some(planet);
                player.image_title = jump_title(&player.hyperspace);
                player.map_view = None;
                self.shown_map = None;
            }
        }
        self.host.set_player_state(player.clone());
        drop(player);
        self.publish_mixer();
    }

    pub(super) fn tick_audio(&mut self, ctx: &egui::Context) {
        self.mixer.tick();
        let now = now_ms();
        let current_scene = active_scene(&self.player.lock());
        if let Some(scene) = &self.audio_ui.scene {
            if current_scene != Some(scene.kind.as_str()) {
                self.end_scene_audio();
            }
        }

        let mut changed = false;
        let mut enter_sound = None;
        if let Some(mut scene) = self.audio_ui.scene.take() {
            if let Some(rx) = &scene.video_rx {
                if let Ok(result) = rx.try_recv() {
                    scene.video_rx = None;
                    match result {
                        Ok(file) => {
                            let elapsed = (now - scene.started_at).max(0) as u64;
                            if self.mixer.play(
                                Layer::Scene,
                                &file,
                                true,
                                Duration::from_millis(elapsed),
                            ) {
                                scene.playing_file = Some(file);
                            }
                        }
                        Err(_) => {
                            // A silent video has no soundtrack; restore the mood music.
                            if scene.resume_music && !self.audio_ui.paused {
                                self.mixer.set_paused(Layer::Music, false);
                            }
                            scene.pause_music = false;
                            changed = true;
                        }
                    }
                }
            }
            if let Some(video) = scene.video.take() {
                let (tx, rx) = mpsc::channel();
                let ctx = ctx.clone();
                thread::spawn(move || {
                    let _ = tx.send(convert_audio(&video));
                    ctx.request_repaint();
                });
                scene.video_rx = Some(rx);
            }

            if now >= scene.music_at {
                if let Some(music) = scene.music.take() {
                    if let Some(file) = self.audio_file(&music) {
                        if self.mixer.play(Layer::Scene, &file, false, Duration::ZERO) {
                            scene.playing = Some(music);
                            scene.playing_file = Some(file);
                            self.audio_ui.scene_generation += 1;
                            changed = true;
                        }
                    }
                }
            }
            let scene_music_done = scene.playing.is_some()
                && (self.mixer.finished(Layer::Scene)
                    || scene.music_end.map(|end| now >= end).unwrap_or(false));
            if scene_music_done {
                self.mixer.stop(Layer::Scene);
                scene.playing = None;
                scene.playing_file = None;
                scene.pause_music = false;
                if scene.resume_music && !self.audio_ui.paused {
                    self.mixer.set_paused(Layer::Music, false);
                }
                scene.resume_music = false;
                changed = true;
            }
            if scene.enter.is_some() && now >= scene.enter_at {
                enter_sound = scene.enter.take();
            }
            if scene.loop_path.is_some() && !scene.loop_playing && now >= scene.loop_at {
                scene.loop_playing = true;
                if let Some(file) = scene.loop_path.as_deref().and_then(|p| self.audio_file(p)) {
                    self.mixer
                        .play(Layer::SceneLoop, &file, true, Duration::ZERO);
                    self.audio_ui.scene_generation += 1;
                    changed = true;
                }
            }
            self.audio_ui.scene = Some(scene);
        }
        if let Some(sound) = enter_sound {
            self.trigger_sfx(&sound, true);
        }

        let blocked = self
            .audio_ui
            .scene
            .as_ref()
            .map(|s| s.pause_music)
            .unwrap_or(false);
        if self.music_playing.is_some() && !self.audio_ui.paused && !blocked {
            let finished = self.mixer.finished(Layer::Music);
            let tracks = self
                .audio_lib
                .music
                .iter()
                .find(|p| Some(&p.id) == self.music_playlist.as_ref())
                .map(|p| p.tracks.as_slice())
                .unwrap_or(&[]);
            let has_next = next_track(
                tracks,
                self.music_playing.as_deref(),
                false,
                self.music_loop,
                0.0,
            )
            .is_some();
            let single_loop = tracks.len() == 1 && self.music_loop;
            let near_end = self
                .mixer
                .clock(Layer::Music)
                .map(|(current, duration)| {
                    let lead = if duration > 5.25 {
                        5.0
                    } else {
                        (duration / 2.0).max(0.25)
                    };
                    duration > 0.0 && current > 0.15 && duration - current <= lead
                })
                .unwrap_or(false);
            if finished || (near_end && has_next && !single_loop) {
                self.skip_music(false);
            }
        }

        // Expire remote sound events so a newly connected player does not hear old effects.
        let times = &self.audio_ui.sfx_times;
        let before = self.live_sfx.len();
        self.live_sfx
            .retain(|(id, _)| times.get(id).map(|t| now - t < 15_000).unwrap_or(false));
        if before != self.live_sfx.len() {
            let live = &self.live_sfx;
            self.audio_ui
                .sfx_times
                .retain(|id, _| live.iter().any(|(other, _)| other == id));
            changed = true;
        }
        if changed {
            self.publish_mixer();
        }

        let combat_active = self
            .campaign
            .as_ref()
            .map(|c| c.combat.active_id.is_some())
            .unwrap_or(false);
        if combat_active != self.audio_ui.combat_active {
            self.audio_ui.combat_active = combat_active;
            if self.audio_ui.combat_cues {
                let wanted = if combat_active { "combat" } else { "general" };
                let id = self
                    .audio_lib
                    .music
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(wanted))
                    .map(|p| p.id.clone());
                if let Some(id) = id {
                    self.play_selected_music(&id);
                }
            }
        }

        if self
            .audio_ui
            .last_scan
            .map(|t| t.elapsed() >= Duration::from_secs(3))
            .unwrap_or(true)
        {
            self.refresh_audio_library();
        }
        if self.mixer.fading() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn refresh_audio_library(&mut self) {
        self.audio_ui.last_scan = Some(Instant::now());
        if let Some(campaign) = &self.campaign {
            let library = scan_audio(&campaign.folder);
            if library != self.audio_lib {
                self.audio_lib = library;
            }
        }
    }

    pub(super) fn publish_mixer(&mut self) {
        let mut files = HashMap::new();
        let a = &self.audio_ui;
        let blocked = a.scene.as_ref().map(|s| s.pause_music).unwrap_or(false);
        let mut mixer = MixerSnapshot {
            music_volume: if a.muted[1] { 0.0 } else { self.volumes.1 },
            ambience_volume: if a.muted[2] { 0.0 } else { self.volumes.2 },
            sfx_volume: if a.muted[3] { 0.0 } else { self.volumes.3 },
            master_volume: self.volumes.0,
            master_muted: a.muted[0],
            music_paused: a.paused || blocked,
            music_loop: false,
            sfx_stop_generation: a.sfx_stop_generation,
            ..Default::default()
        };
        let Some(campaign) = &self.campaign else {
            self.host.set_mixer(mixer, files);
            return;
        };
        let folder = &campaign.folder;
        let mut publish = |kind: &str, path: &str, generation: u64| {
            let file = resolve_audio(folder, &self.data_dir, path)?;
            let id = mixer_file_id(kind, path);
            files.insert(id.clone(), file);
            let mut track = tableside_host::mixer_track(&id, path);
            track.generation = generation;
            Some(track)
        };
        if let Some(path) = &self.music_playing {
            mixer.music = publish("music", path, a.music_generation);
            if let Some(track) = mixer.music.as_mut() {
                track.position_ms = self
                    .mixer
                    .clock(Layer::Music)
                    .map(|(c, _)| (c * 1000.0) as u64)
                    .unwrap_or(0);
            }
        }
        if let Some(path) = &self.ambience_playing {
            mixer.ambience = publish("ambience", path, a.ambience_generation);
        }
        if let Some(scene) = &a.scene {
            if let Some(path) = &scene.playing {
                mixer.scene = publish("scene", path, a.scene_generation);
                if let Some(track) = mixer.scene.as_mut() {
                    track.position_ms = self
                        .mixer
                        .clock(Layer::Scene)
                        .map(|(c, _)| (c * 1000.0) as u64)
                        .unwrap_or(0);
                }
            }
            if scene.loop_playing {
                if let Some(path) = &scene.loop_path {
                    mixer.scene_loop = publish("loop", path, a.scene_generation);
                }
            }
        }
        for (id, path) in &self.live_sfx {
            if let Some(file) = resolve_audio(folder, &self.data_dir, path) {
                files.insert(id.clone(), file);
                let mut track = tableside_host::mixer_track(id, path);
                track.started_at = a.sfx_times.get(id).copied().unwrap_or(0).max(0) as u64;
                mixer.sfx.push(track);
            }
        }
        self.host.set_mixer(mixer, files);
    }

    fn add_audio(&mut self, folder: String) {
        let Some(campaign) = self.campaign.as_ref().map(|c| c.folder.clone()) else {
            return;
        };
        let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Audio",
                &["mp3", "ogg", "wav", "m4a", "flac", "webm", "aac"],
            )
            .pick_files()
        else {
            return;
        };
        self.import_audio_files(&campaign, &folder, &files);
    }

    fn import_audio_files(&mut self, campaign: &Path, folder: &str, files: &[PathBuf]) {
        match import_audio(campaign, folder, files) {
            Ok(count) => {
                self.refresh_audio_library();
                self.status = format!(
                    "Added {count} audio {} to {folder}.",
                    if count == 1 { "file" } else { "files" }
                );
            }
            Err(error) => {
                self.refresh_audio_library();
                self.mixer.error = Some(format!("Could not add audio: {error}"));
            }
        }
    }

    fn audio_slider(&mut self, ui: &mut egui::Ui, index: usize, label: &str) -> bool {
        let volume = match index {
            0 => &mut self.volumes.0,
            1 => &mut self.volumes.1,
            2 => &mut self.volumes.2,
            _ => &mut self.volumes.3,
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.add_sized(
                [62.0, 20.0],
                egui::Label::new(
                    egui::RichText::new(label.to_uppercase())
                        .small()
                        .color(theme::muted()),
                ),
            );
            let muted = self.audio_ui.muted[index];
            ui.spacing_mut().slider_width = (ui.available_width() - 112.0).max(60.0);
            changed |= ui
                .add(egui::Slider::new(volume, 0.0..=1.0).show_value(false))
                .changed();
            ui.label(egui::RichText::new(format!("{}%", (*volume * 100.0).round() as i32)).small());
            let text = if muted {
                egui::RichText::new("Muted").small().color(theme::gold())
            } else {
                egui::RichText::new("Mute").small()
            };
            if ui
                .small_button(text)
                .on_hover_text(if muted {
                    format!("Unmute {label}")
                } else {
                    format!("Mute {label}")
                })
                .clicked()
            {
                self.audio_ui.muted[index] = !muted;
                changed = true;
            }
        });
        changed
    }

    fn audio_label(&self, path: &str, music: bool) -> String {
        let list = if music {
            &self.audio_lib.music
        } else {
            &self.audio_lib.ambience
        };
        for playlist in list {
            if let Some(track) = playlist.tracks.iter().find(|t| t.relative_path == path) {
                return if playlist.name != track.name {
                    format!("{} — {}", playlist.name, track.name)
                } else {
                    track.name.clone()
                };
            }
        }
        track_name(path)
    }

    pub(in crate::app) fn draw_music(&mut self, ui: &mut egui::Ui) {
        let enabled = self.campaign.is_some();
        ui.horizontal(|ui| {
            theme::heading(ui, "Music", 20.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let active = self.music_playing.is_some()
                    || self.ambience_playing.is_some()
                    || !self.live_sfx.is_empty()
                    || self
                        .audio_ui
                        .scene
                        .as_ref()
                        .map(|s| s.playing.is_some() || s.loop_playing || s.music.is_some())
                        .unwrap_or(false);
                if ui
                    .add_enabled(active, egui::Button::new("Stop all"))
                    .clicked()
                {
                    self.stop_all_audio();
                }
            });
        });

        let mut changed = false;
        egui::ScrollArea::vertical()
            .id_salt("music-panel")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(theme::raised())
                    .stroke(egui::Stroke::new(1.0, theme::line()))
                    .corner_radius(4)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new("NOW PLAYING")
                                .small()
                                .color(theme::muted()),
                        );
                        let scene_music = self
                            .audio_ui
                            .scene
                            .as_ref()
                            .and_then(|s| s.playing.clone());
                        if let Some(path) = scene_music {
                            ui.add(
                                egui::Label::new(format!(
                                    "Scene music: {}",
                                    self.audio_label(&path, true)
                                ))
                                .truncate(),
                            );
                            clock(ui, self.mixer.clock(Layer::Scene));
                        } else if let Some(path) = self.music_playing.clone() {
                            let paused = self.audio_ui.paused
                                || self
                                    .audio_ui
                                    .scene
                                    .as_ref()
                                    .map(|s| s.pause_music)
                                    .unwrap_or(false);
                            ui.add(
                                egui::Label::new(format!(
                                    "Music: {}{}",
                                    self.audio_label(&path, true),
                                    if paused { " (paused)" } else { "" }
                                ))
                                .truncate(),
                            );
                            clock(ui, self.mixer.clock(Layer::Music));
                        } else {
                            ui.label("Music: —");
                        }
                        if let Some(path) = self.ambience_playing.clone() {
                            ui.add(
                                egui::Label::new(format!(
                                    "Ambience: {}",
                                    self.audio_label(&path, false)
                                ))
                                .truncate(),
                            );
                            clock(ui, self.mixer.clock(Layer::Ambience));
                        } else {
                            ui.label("Ambience: —");
                        }
                        if let Some((_, path)) = self.live_sfx.last() {
                            let name = self
                                .audio_lib
                                .sfx
                                .iter()
                                .flat_map(|g| &g.tracks)
                                .find(|t| &t.relative_path == path)
                                .map(|t| t.name.clone())
                                .unwrap_or_else(|| track_name(path));
                            ui.label(
                                egui::RichText::new(format!("Sound: {name}"))
                                    .small()
                                    .color(theme::muted()),
                            );
                        }
                        if let Some(error) = &self.mixer.error {
                            ui.colored_label(theme::gold(), error);
                        }
                    });

                if self.audio_lib.skipped > 0 {
                    let n = self.audio_lib.skipped;
                    ui.colored_label(
                        theme::gold(),
                        format!(
                            "{n} audio {} outside Audio/Music, Audio/Ambience, or Audio/Sfx — move into those folders.",
                            if n == 1 { "file sits" } else { "files sit" }
                        ),
                    );
                }
                changed |= self.audio_slider(ui, 0, "Master");

                ui.label(
                    egui::RichText::new("OUTPUT")
                        .small()
                        .color(theme::muted()),
                );
                ui.horizontal(|ui| {
                    let selected = if self.audio_ui.output.is_empty() {
                        "System default".to_string()
                    } else if self.audio_ui.outputs.contains(&self.audio_ui.output) {
                        self.audio_ui.output.clone()
                    } else {
                        "Last used output".to_string()
                    };
                    let mut output = self.audio_ui.output.clone();
                    egui::ComboBox::from_id_salt("audio-output")
                        .width((ui.available_width() - 80.0).max(100.0))
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut output, String::new(), "System default");
                            for name in &self.audio_ui.outputs {
                                ui.selectable_value(&mut output, name.clone(), name);
                            }
                        });
                    if output != self.audio_ui.output {
                        self.mixer.set_output(&output);
                        self.audio_ui.output = output;
                        changed = true;
                    }
                    if ui.button("Refresh").clicked() {
                        self.audio_ui.outputs = MixerEngine::output_devices();
                        self.refresh_audio_library();
                    }
                });

                let root = self
                    .campaign
                    .as_ref()
                    .map(|c| audio_root(&c.folder))
                    .unwrap_or_else(|| "Audio".into());
                let music_pick = self
                    .audio_ui
                    .music_pick
                    .clone()
                    .filter(|id| self.audio_lib.music.iter().any(|p| &p.id == id))
                    .or_else(|| self.audio_lib.music.first().map(|p| p.id.clone()));

                ui.separator();
                if section(ui, "Music", enabled) {
                    let folder = music_pick
                        .clone()
                        .unwrap_or_else(|| format!("{root}/Music/General"));
                    self.add_audio(folder);
                }
                if self.audio_lib.music.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "Drop tracks in Audio/Music/Combat, Creepy, or General — or Add audio…",
                        )
                        .color(theme::muted()),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    for playlist in self.audio_lib.music.clone() {
                        let playing = self.music_playlist.as_deref() == Some(playlist.id.as_str())
                            && !self.audio_ui.paused;
                        let selected = music_pick.as_deref() == Some(playlist.id.as_str());
                        let mut button = egui::Button::new(if playing {
                            egui::RichText::new(&playlist.name)
                                .family(theme::bold())
                                .color(theme::gold())
                        } else if selected {
                            egui::RichText::new(&playlist.name).color(theme::gold())
                        } else {
                            egui::RichText::new(&playlist.name)
                        });
                        if playing {
                            button = button
                                .fill(Color32::from_rgb(0x45, 0x40, 0x2B))
                                .stroke(egui::Stroke::new(1.0, theme::gold()));
                        } else if selected {
                            button = button.stroke(egui::Stroke::new(1.0, theme::gold()));
                        }
                        if ui.add(button).clicked() {
                            self.audio_ui.music_pick = Some(playlist.id.clone());
                            changed = true;
                        }
                    }
                });
                let music_pick = self
                    .audio_ui
                    .music_pick
                    .clone()
                    .filter(|id| self.audio_lib.music.iter().any(|p| &p.id == id))
                    .or_else(|| self.audio_lib.music.first().map(|p| p.id.clone()));

                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(!self.audio_ui.shuffle, "In order")
                        .clicked()
                    {
                        self.audio_ui.shuffle = false;
                        changed = true;
                    }
                    if ui
                        .selectable_label(self.audio_ui.shuffle, "Shuffle")
                        .clicked()
                    {
                        self.audio_ui.shuffle = true;
                        changed = true;
                    }
                    if ui.selectable_label(self.music_loop, "Loop").clicked() {
                        self.music_loop = !self.music_loop;
                        changed = true;
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(enabled && music_pick.is_some(), egui::Button::new("Play"))
                        .clicked()
                    {
                        if let Some(id) = &music_pick {
                            self.play_selected_music(id);
                        }
                    }
                    if ui
                        .add_enabled(
                            self.music_playing.is_some() && !self.audio_ui.paused,
                            egui::Button::new("Pause"),
                        )
                        .clicked()
                    {
                        self.pause_music();
                    }
                    if ui
                        .add_enabled(self.music_playlist.is_some(), egui::Button::new("Skip"))
                        .clicked()
                    {
                        self.skip_music(true);
                    }
                    if ui
                        .add_enabled(self.music_playing.is_some(), egui::Button::new("Stop"))
                        .clicked()
                    {
                        self.stop_music();
                    }
                });
                changed |= self.audio_slider(ui, 1, "Music");

                if let Some(playlist) = music_pick
                    .as_ref()
                    .and_then(|id| self.audio_lib.music.iter().find(|p| &p.id == id))
                    .cloned()
                {
                    egui::CollapsingHeader::new(format!("{} tracks", playlist.name))
                        .id_salt("music-tracks")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (index, track) in playlist.tracks.iter().enumerate() {
                                let current = self.music_playlist.as_deref()
                                    == Some(playlist.id.as_str())
                                    && self.music_playing.as_deref()
                                        == Some(track.relative_path.as_str());
                                if ui.selectable_label(current, &track.name).clicked() {
                                    self.play_playlist_track(&playlist.id, index);
                                }
                            }
                        });
                }
                changed |= ui
                    .checkbox(&mut self.audio_ui.combat_cues, "Combat music")
                    .on_hover_text("Start combat plays Combat; End combat returns to General.")
                    .changed();

                ui.separator();
                if section(ui, "Ambience", enabled) {
                    let folder = self
                        .audio_ui
                        .ambience_pick
                        .as_ref()
                        .and_then(|id| self.audio_lib.ambience.iter().find(|p| &p.id == id))
                        .map(|p| {
                            if is_audio_path(&p.id) {
                                p.id.rsplit_once('/')
                                    .map(|(dir, _)| dir.to_string())
                                    .unwrap_or_else(|| format!("{root}/Ambience"))
                            } else {
                                p.id.clone()
                            }
                        })
                        .unwrap_or_else(|| format!("{root}/Ambience"));
                    self.add_audio(folder);
                }
                let mut ambience_pick = self
                    .audio_ui
                    .ambience_pick
                    .clone()
                    .filter(|id| self.audio_lib.ambience.iter().any(|p| &p.id == id))
                    .or_else(|| self.audio_lib.ambience.first().map(|p| p.id.clone()));
                let selected = ambience_pick
                    .as_ref()
                    .and_then(|id| self.audio_lib.ambience.iter().find(|p| &p.id == id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| {
                        if self.audio_lib.ambience.is_empty() {
                            "No beds yet — Add audio…".into()
                        } else {
                            "Choose a bed…".into()
                        }
                    });
                let before = ambience_pick.clone();
                egui::ComboBox::from_id_salt("ambience-pick")
                    .width(ui.available_width())
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for playlist in &self.audio_lib.ambience {
                            ui.selectable_value(
                                &mut ambience_pick,
                                Some(playlist.id.clone()),
                                &playlist.name,
                            );
                        }
                    });
                if before != ambience_pick {
                    self.audio_ui.ambience_pick = ambience_pick.clone();
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            enabled && ambience_pick.is_some(),
                            egui::Button::new("Start"),
                        )
                        .clicked()
                    {
                        if let Some(id) = &ambience_pick {
                            self.play_ambience(id);
                        }
                    }
                    if ui
                        .add_enabled(
                            self.ambience_playing.is_some(),
                            egui::Button::new("Stop"),
                        )
                        .clicked()
                    {
                        self.stop_ambience();
                    }
                });
                changed |= self.audio_slider(ui, 2, "Ambience");

                ui.separator();
                if section(ui, "Soundboard", enabled) {
                    self.add_audio(format!("{root}/Sfx"));
                }
                for group in self.audio_lib.sfx.clone() {
                    ui.label(
                        egui::RichText::new(group.name.to_uppercase())
                            .small()
                            .color(theme::muted()),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for track in group.tracks {
                            if ui
                                .add_enabled(enabled, egui::Button::new(&track.name))
                                .clicked()
                            {
                                self.trigger_sfx(&track.relative_path, true);
                            }
                        }
                    });
                }
                changed |= self.audio_slider(ui, 3, "Sfx");

                let dropped: Vec<PathBuf> = ui.input(|i| {
                    i.raw
                        .dropped_files
                        .iter()
                        .filter_map(|f| Some(f.path().to_path_buf()))
                        .filter(|p| is_audio_path(&p.to_string_lossy()))
                        .collect()
                });
                if !dropped.is_empty() {
                    if let Some(campaign) = self.campaign.as_ref().map(|c| c.folder.clone()) {
                        let folder = music_pick
                            .clone()
                            .unwrap_or_else(|| format!("{root}/Music/General"));
                        self.import_audio_files(&campaign, &folder, &dropped);
                    }
                }
            });

        if changed {
            self.apply_audio_gains();
            self.publish_mixer();
            self.save_audio_prefs();
        }
    }
}

fn jump_title(jump: &Option<PlayerHyperspace>) -> String {
    jump.as_ref()
        .map(|j| {
            if j.title.is_empty() {
                "Arrival".to_string()
            } else {
                j.title.clone()
            }
        })
        .unwrap_or_else(|| "Arrival".into())
}
