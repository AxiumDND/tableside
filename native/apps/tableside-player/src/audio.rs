use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use tableside_core::vtt::{MixerSnapshot, MixerTrackRef};

use crate::mixer::{Layer, MixerEngine};
use crate::net::TableClient;

pub struct PlayerAudio {
    engine: MixerEngine,
    current: [Option<String>; 4],
    played_sfx: HashSet<String>,
    cache: HashMap<String, PathBuf>,
    stop_generation: u64,
    pub volume: f32,
    pub muted: bool,
    initialized: bool,
    last: MixerSnapshot,
}

impl PlayerAudio {
    pub fn new() -> Self {
        Self {
            engine: MixerEngine::new(),
            current: [None, None, None, None],
            played_sfx: HashSet::new(),
            cache: HashMap::new(),
            stop_generation: 0,
            volume: 1.0,
            muted: false,
            initialized: false,
            last: MixerSnapshot::default(),
        }
    }

    fn apply_gains(&mut self) {
        let m = &self.last;
        let master = if m.master_muted || self.muted {
            0.0
        } else {
            m.master_volume * self.volume
        };
        self.engine.set_gains(
            master * m.music_volume,
            master * m.ambience_volume,
            master * m.sfx_volume,
        );
    }

    pub fn set_local(&mut self, volume: f32, muted: bool) {
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = muted;
        self.apply_gains();
    }

    pub fn tick(&mut self) {
        self.engine.tick();
    }

    pub fn fading(&self) -> bool {
        self.engine.fading()
    }

    pub fn reset(&mut self) {
        self.engine.silence();
        self.current = [None, None, None, None];
        self.played_sfx.clear();
        self.cache.clear();
        self.initialized = false;
        self.last = MixerSnapshot::default();
    }

    pub fn follow(&mut self, client: &TableClient, mixer: &MixerSnapshot) {
        self.last = mixer.clone();
        self.apply_gains();
        if self.stop_generation != mixer.sfx_stop_generation {
            self.engine.stop_sfx();
            self.stop_generation = mixer.sfx_stop_generation;
        }
        self.follow_layer(
            client,
            0,
            Layer::Music,
            mixer.music.as_ref(),
            mixer.music_loop,
        );
        self.follow_layer(client, 1, Layer::Ambience, mixer.ambience.as_ref(), true);
        self.follow_layer(client, 2, Layer::Scene, mixer.scene.as_ref(), false);
        self.follow_layer(client, 3, Layer::SceneLoop, mixer.scene_loop.as_ref(), true);
        self.engine.set_paused(Layer::Music, mixer.music_paused);

        for sfx in &mixer.sfx {
            if self.played_sfx.contains(&sfx.id) {
                continue;
            }
            // Do not replay effects that happened before this player connected.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            if !self.initialized && sfx.started_at > 0 && now.abs_diff(sfx.started_at) > 3000 {
                self.played_sfx.insert(sfx.id.clone());
                continue;
            }
            if let Some(path) = self.fetch(client, sfx) {
                self.engine.play_sfx(&sfx.id, &path);
                self.played_sfx.insert(sfx.id.clone());
            }
        }
        self.initialized = true;
        let live: HashSet<_> = mixer.sfx.iter().map(|sfx| sfx.id.clone()).collect();
        self.played_sfx.retain(|id| live.contains(id));
    }

    fn follow_layer(
        &mut self,
        client: &TableClient,
        index: usize,
        layer: Layer,
        track: Option<&MixerTrackRef>,
        repeat: bool,
    ) {
        let next = track.map(|t| format!("{}#{}", t.id, t.generation));
        if next == self.current[index] {
            return;
        }
        match track {
            None => {
                self.engine.stop(layer);
                self.current[index] = None;
            }
            Some(track) => {
                if let Some(path) = self.fetch(client, track) {
                    self.engine.play(
                        layer,
                        &path,
                        repeat,
                        Duration::from_millis(track.position_ms),
                    );
                    // Avoid retrying an undecodable file on every poll.
                    self.current[index] = next;
                }
            }
        }
    }

    fn fetch(&mut self, client: &TableClient, track: &MixerTrackRef) -> Option<PathBuf> {
        if let Some(path) = self.cache.get(&track.id) {
            if path.is_file() {
                return Some(path.clone());
            }
        }
        let bytes = match client.picture(&track.url) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("Could not fetch table audio {}: {error}", track.id);
                return None;
            }
        };
        let ext = PathBuf::from(&track.name)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("wav")
            .to_string();
        let safe_id: String = track
            .id
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect();
        let dir = std::env::temp_dir().join(format!("tableside-player-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{safe_id}.{ext}"));
        std::fs::write(&path, bytes).ok()?;
        self.cache.insert(track.id.clone(), path.clone());
        Some(path)
    }
}
