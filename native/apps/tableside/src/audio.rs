use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};

pub struct MixerEngine {
    _stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    music: Option<Sink>,
    ambience: Option<Sink>,
}

impl MixerEngine {
    pub fn new() -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Self {
                _stream: Some(stream),
                handle: Some(handle),
                music: None,
                ambience: None,
            },
            Err(_) => Self {
                _stream: None,
                handle: None,
                music: None,
                ambience: None,
            },
        }
    }

    pub fn play_music(&mut self, path: &Path, volume: f32) {
        self.music = play_on(&self.handle, path, volume, false);
    }

    pub fn music_finished(&self) -> bool {
        self.music.as_ref().map(|sink| sink.empty()).unwrap_or(false)
    }

    pub fn pause_music(&self) {
        if let Some(sink) = &self.music {
            sink.pause();
        }
    }

    pub fn resume_music(&self) {
        if let Some(sink) = &self.music {
            sink.play();
        }
    }

    pub fn music_paused(&self) -> bool {
        self.music.as_ref().map(|sink| sink.is_paused()).unwrap_or(false)
    }

    pub fn stop_music(&mut self) {
        if let Some(sink) = self.music.take() {
            sink.stop();
        }
    }

    pub fn play_ambience(&mut self, path: &Path, volume: f32) {
        self.ambience = play_on(&self.handle, path, volume, true);
    }

    pub fn play_sfx(&mut self, path: &Path, volume: f32) {
        let _ = play_on(&self.handle, path, volume, false);
    }

    pub fn set_volumes(&self, master: f32, music: f32, ambience: f32) {
        if let Some(sink) = &self.music {
            sink.set_volume((master * music).clamp(0.0, 1.0));
        }
        if let Some(sink) = &self.ambience {
            sink.set_volume((master * ambience).clamp(0.0, 1.0));
        }
    }

    pub fn stop_all(&mut self) {
        if let Some(sink) = self.music.take() {
            sink.stop();
        }
        if let Some(sink) = self.ambience.take() {
            sink.stop();
        }
    }
}

fn play_on(
    handle: &Option<OutputStreamHandle>,
    path: &Path,
    volume: f32,
    repeat: bool,
) -> Option<Sink> {
    let handle = handle.as_ref()?;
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
