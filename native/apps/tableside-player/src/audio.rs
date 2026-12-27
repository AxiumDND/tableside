use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use tableside_core::vtt::MixerSnapshot;

use crate::net::TableClient;

pub struct PlayerAudio {
    _stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    music: Option<Sink>,
    ambience: Option<Sink>,
    current_music: Option<String>,
    current_ambience: Option<String>,
    played_sfx: HashMap<String, bool>,
    cache: HashMap<String, PathBuf>,
}

impl PlayerAudio {
    pub fn new() -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Self {
                _stream: Some(stream),
                handle: Some(handle),
                music: None,
                ambience: None,
                current_music: None,
                current_ambience: None,
                played_sfx: HashMap::new(),
                cache: HashMap::new(),
            },
            Err(error) => {
                eprintln!("Player audio output is unavailable: {error}");
                Self {
                    _stream: None,
                    handle: None,
                    music: None,
                    ambience: None,
                    current_music: None,
                    current_ambience: None,
                    played_sfx: HashMap::new(),
                    cache: HashMap::new(),
                }
            }
        }
    }

    pub fn follow(&mut self, client: &TableClient, mixer: &MixerSnapshot) {
        let master = if mixer.master_muted { 0.0 } else { mixer.master_volume };
        self.follow_loop(
            client,
            mixer.music.as_ref(),
            true,
            master * mixer.music_volume,
            true,
        );
        self.follow_loop(
            client,
            mixer.ambience.as_ref(),
            false,
            master * mixer.ambience_volume,
            true,
        );
        for sfx in &mixer.sfx {
            if self.played_sfx.contains_key(&sfx.id) {
                continue;
            }
            if self
                .play(
                    client,
                    &sfx.url,
                    &sfx.name,
                    &sfx.id,
                    master * mixer.sfx_volume,
                    false,
                )
                .is_some()
            {
                self.played_sfx.insert(sfx.id.clone(), true);
            }
        }
        let live: HashMap<_, _> = mixer.sfx.iter().map(|sfx| (sfx.id.clone(), true)).collect();
        self.played_sfx.retain(|id, _| live.contains_key(id));
    }

    fn follow_loop(
        &mut self,
        client: &TableClient,
        track: Option<&tableside_core::vtt::MixerTrackRef>,
        music: bool,
        volume: f32,
        repeat: bool,
    ) {
        let next_id = track.map(|item| item.id.clone());
        let current = if music {
            self.current_music.clone()
        } else {
            self.current_ambience.clone()
        };
        if next_id != current {
            let sink = track.and_then(|item| {
                self.play(client, &item.url, &item.name, &item.id, volume, repeat)
            });
            if next_id.is_some() && sink.is_none() {
                return;
            }
            if music {
                self.current_music = next_id;
                self.music = sink;
            } else {
                self.current_ambience = next_id;
                self.ambience = sink;
            }
        } else if let Some(sink) = if music { &self.music } else { &self.ambience } {
            sink.set_volume(volume.clamp(0.0, 1.0));
        }
    }

    fn play(
        &mut self,
        client: &TableClient,
        url: &str,
        name: &str,
        id: &str,
        volume: f32,
        repeat: bool,
    ) -> Option<Sink> {
        let path = if let Some(path) = self.cache.get(id) {
            path.clone()
        } else {
            let bytes = match client.picture(url) {
                Ok(bytes) => bytes,
                Err(error) => {
                    eprintln!("Could not fetch table audio {id}: {error}");
                    return None;
                }
            };
            let ext = PathBuf::from(name)
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("wav")
                .to_string();
            let safe_id: String = id
                .chars()
                .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
                .collect();
            let path = std::env::temp_dir().join(format!("tableside-player-{safe_id}.{ext}"));
            if std::fs::write(&path, bytes).is_err() {
                return None;
            }
            self.cache.insert(id.to_string(), path.clone());
            path
        };
        let handle = self.handle.as_ref()?;
        let file = File::open(path).ok()?;
        let decoder = match Decoder::new(BufReader::new(file)) {
            Ok(decoder) => decoder,
            Err(error) => {
                eprintln!("Could not decode table audio {id}: {error}");
                return None;
            }
        };
        let sink = Sink::try_new(handle).ok()?;
        sink.set_volume(volume.clamp(0.0, 1.0));
        if repeat {
            sink.append(rodio::source::Source::repeat_infinite(decoder));
        } else {
            sink.append(decoder);
        }
        sink.play();
        Some(sink)
    }
}
