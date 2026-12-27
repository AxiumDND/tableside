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
            Err(_) => Self {
                _stream: None,
                handle: None,
                music: None,
                ambience: None,
                current_music: None,
                current_ambience: None,
                played_sfx: HashMap::new(),
                cache: HashMap::new(),
            },
        }
    }

    pub fn follow(&mut self, client: &TableClient, mixer: &MixerSnapshot) {
        let music_id = mixer.music.as_ref().map(|t| t.id.clone());
        if music_id != self.current_music {
            self.current_music = music_id.clone();
            self.music = music_id.and_then(|id| {
                mixer.music.as_ref().and_then(|track| {
                    self.play(client, &track.url, &id, mixer.master_volume * mixer.music_volume, false)
                })
            });
        }
        let ambience_id = mixer.ambience.as_ref().map(|t| t.id.clone());
        if ambience_id != self.current_ambience {
            self.current_ambience = ambience_id.clone();
            self.ambience = ambience_id.and_then(|id| {
                mixer.ambience.as_ref().and_then(|track| {
                    self.play(
                        client,
                        &track.url,
                        &id,
                        mixer.master_volume * mixer.ambience_volume,
                        true,
                    )
                })
            });
        }
        for sfx in &mixer.sfx {
            if self.played_sfx.contains_key(&sfx.id) {
                continue;
            }
            let _ = self.play(
                client,
                &sfx.url,
                &sfx.id,
                mixer.master_volume * mixer.sfx_volume,
                false,
            );
            self.played_sfx.insert(sfx.id.clone(), true);
        }
    }

    fn play(
        &mut self,
        client: &TableClient,
        url: &str,
        id: &str,
        volume: f32,
        repeat: bool,
    ) -> Option<Sink> {
        let path = if let Some(path) = self.cache.get(id) {
            path.clone()
        } else {
            let bytes = client.picture(url).ok()?;
            let path = std::env::temp_dir().join(format!("tableside-player-{id}"));
            std::fs::write(&path, bytes).ok()?;
            self.cache.insert(id.to_string(), path.clone());
            path
        };
        let handle = self.handle.as_ref()?;
        let file = File::open(path).ok()?;
        let decoder = Decoder::new(BufReader::new(file)).ok()?;
        let sink = Sink::try_new(handle).ok()?;
        sink.set_volume(volume.clamp(0.0, 1.0));
        if repeat {
            sink.append(rodio::source::Source::repeat_infinite(decoder));
        } else {
            sink.append(decoder);
        }
        Some(sink)
    }
}
