use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rodio::cpal::traits::{DeviceTrait, HostTrait};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

#[path = "audio_decode.rs"]
mod audio_decode;

pub const FADE_SECS: f32 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Music,
    Ambience,
    Scene,
    SceneLoop,
}

impl Layer {
    fn index(self) -> usize {
        match self {
            Layer::Music => 0,
            Layer::Ambience => 1,
            Layer::Scene => 2,
            Layer::SceneLoop => 3,
        }
    }

    fn gain_index(self) -> usize {
        match self {
            Layer::Music | Layer::Scene => 0,
            Layer::Ambience => 1,
            Layer::SceneLoop => 2,
        }
    }
}

type AudioSource = Box<dyn Source<Item = i16> + Send>;

fn open_decoder(path: &Path) -> Result<AudioSource, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let reader = BufReader::new(file);
    let decoder = match ext.as_str() {
        "m4a" | "mp4" | "m4v" | "mov" => Decoder::new_mp4(reader, rodio::decoder::Mp4Type::M4a),
        "aac" => Decoder::new_aac(reader),
        _ => Decoder::new(reader),
    }
    .map_err(|e| e.to_string())?;
    Ok(Box::new(decoder))
}

pub fn ffmpeg_command() -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(tableside_core::paths::find_ffmpeg());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Convert formats the built-in decoder cannot read, including video soundtracks.
pub fn convert_audio(path: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    meta.modified().ok().hash(&mut hasher);
    let dir = std::env::temp_dir().join(format!("tableside-audio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{:016x}.wav", hasher.finish()));
    if out.is_file() {
        return Ok(out);
    }
    let partial = out.with_extension("partial.wav");
    if audio_decode::decode_to_wav(path, &partial).is_ok() {
        std::fs::rename(&partial, &out).map_err(|e| e.to_string())?;
        return Ok(out);
    }
    let _ = std::fs::remove_file(&partial);
    let status = ffmpeg_command()
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(path)
        .args([
            "-vn",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-c:a",
            "pcm_s16le",
            "-f",
            "wav",
        ])
        .arg(&partial)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not start FFmpeg to decode this audio. Reinstall Tableside if its media files are missing. {e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&partial);
        return Err("Could not decode the audio.".into());
    }
    std::fs::rename(&partial, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Prepare a local file preview without publishing anything to the table mixer.
pub(crate) fn prepare_preview(path: &Path) -> Result<(PathBuf, Option<Duration>), String> {
    let decoded = match open_decoder(path) {
        Ok(decoder) => (path.to_path_buf(), decoder.total_duration()),
        Err(error) => {
            if !path.is_file() {
                return Err(format!("Could not find {}.", display_name(path)));
            }
            let converted = convert_audio(path)
                .map_err(|e| format!("Could not decode {}. {e} ({error})", display_name(path)))?;
            let duration = open_decoder(&converted)?.total_duration();
            (converted, duration)
        }
    };
    Ok(decoded)
}

pub(crate) fn preview_source(path: &Path) -> Result<Box<dyn Source<Item = i16> + Send>, String> {
    open_decoder(path)
}

/// A decoded file that can reopen itself to loop without holding the whole track in memory.
struct FileSource {
    path: PathBuf,
    inner: AudioSource,
    repeat: bool,
    produced: bool,
}

impl Iterator for FileSource {
    type Item = i16;

    fn next(&mut self) -> Option<i16> {
        if let Some(sample) = self.inner.next() {
            self.produced = true;
            return Some(sample);
        }
        if self.repeat && self.produced {
            self.produced = false;
            self.inner = open_decoder(&self.path).ok()?;
            let sample = self.inner.next();
            self.produced = sample.is_some();
            return sample;
        }
        None
    }
}

impl Source for FileSource {
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.inner.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        if self.repeat {
            None
        } else {
            self.inner.total_duration()
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)
    }
}

struct Voice {
    sink: Option<Sink>,
    path: PathBuf,
    repeat: bool,
    duration: Option<Duration>,
    position: Duration,
    fade: f32,
    target: f32,
    fade_secs: f32,
    paused: bool,
    stopping: bool,
}

impl Voice {
    fn create(
        handle: &Option<OutputStreamHandle>,
        path: &Path,
        repeat: bool,
        offset: Duration,
    ) -> Result<Self, String> {
        let (decoded, mut inner) = match open_decoder(path) {
            Ok(inner) => (path.to_path_buf(), inner),
            Err(error) => {
                if !path.is_file() {
                    return Err(format!("Could not find {}.", display_name(path)));
                }
                let converted = convert_audio(path).map_err(|_| {
                    format!(
                        "Could not play {}. Check the file and Output device. ({error})",
                        display_name(path)
                    )
                })?;
                let inner = open_decoder(&converted)?;
                (converted, inner)
            }
        };
        let duration = inner.total_duration().filter(|d| !d.is_zero());
        let offset = match duration {
            Some(d) if repeat => Duration::from_secs_f64(offset.as_secs_f64() % d.as_secs_f64()),
            _ => offset,
        };
        let mut skip = Duration::ZERO;
        if !offset.is_zero() && inner.try_seek(offset).is_err() {
            skip = offset;
        }
        let source = FileSource {
            path: decoded.clone(),
            inner,
            repeat,
            produced: false,
        };
        let sink = handle.as_ref().and_then(|h| Sink::try_new(h).ok());
        if let Some(sink) = &sink {
            sink.set_volume(0.0);
            if skip.is_zero() {
                sink.append(source);
            } else {
                sink.append(source.skip_duration(skip));
            }
        }
        Ok(Self {
            sink,
            path: decoded,
            repeat,
            duration,
            position: offset,
            fade: 0.0,
            target: 1.0,
            fade_secs: FADE_SECS,
            paused: false,
            stopping: false,
        })
    }

    fn fade_to(&mut self, target: f32, secs: f32) {
        self.target = target;
        self.fade_secs = secs;
        if secs <= 0.0 {
            self.fade = target;
        }
    }

    fn tick(&mut self, dt: f32, gain: f32) {
        if self.fade != self.target {
            let step = if self.fade_secs <= 0.0 {
                1.0
            } else {
                dt / self.fade_secs
            };
            if self.fade < self.target {
                self.fade = (self.fade + step).min(self.target);
            } else {
                self.fade = (self.fade - step).max(self.target);
            }
        }
        let silent_pause = self.paused && self.fade <= 0.0;
        if let Some(sink) = &self.sink {
            sink.set_volume((gain * self.fade).clamp(0.0, 1.0));
            if silent_pause {
                sink.pause();
            } else if sink.is_paused() {
                sink.play();
            }
        }
        if !silent_pause && self.sink.is_none() {
            self.position += Duration::from_secs_f32(dt.max(0.0));
        }
    }

    fn position(&self) -> Duration {
        let pos = self
            .sink
            .as_ref()
            .map(|s| s.get_pos() + self.position)
            .unwrap_or(self.position);
        match self.duration {
            Some(d) if self.repeat && !d.is_zero() => {
                Duration::from_secs_f64(pos.as_secs_f64() % d.as_secs_f64())
            }
            Some(d) => pos.min(d),
            None => pos,
        }
    }

    fn finished(&self) -> bool {
        if self.repeat {
            return false;
        }
        match &self.sink {
            Some(sink) => sink.empty(),
            None => self.duration.map(|d| self.position >= d).unwrap_or(false),
        }
    }
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

pub struct MixerEngine {
    stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    layers: [Option<Voice>; 4],
    outgoing: Vec<(Layer, Voice)>,
    sfx: Vec<(String, Voice)>,
    gains: [f32; 3],
    last_tick: Instant,
    device: String,
    pub error: Option<String>,
}

impl MixerEngine {
    pub fn new() -> Self {
        let (stream, handle) = match OutputStream::try_default() {
            Ok((stream, handle)) => (Some(stream), Some(handle)),
            Err(_) => (None, None),
        };
        Self {
            stream,
            handle,
            layers: [None, None, None, None],
            outgoing: Vec::new(),
            sfx: Vec::new(),
            gains: [1.0; 3],
            last_tick: Instant::now(),
            device: String::new(),
            error: None,
        }
    }

    pub fn output_devices() -> Vec<String> {
        let mut names = Vec::new();
        if let Ok(devices) = rodio::cpal::default_host().output_devices() {
            for device in devices {
                if let Ok(name) = device.name() {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        names
    }

    fn open_device(name: &str) -> Option<(OutputStream, OutputStreamHandle)> {
        if name.is_empty() {
            return OutputStream::try_default().ok();
        }
        let devices = rodio::cpal::default_host().output_devices().ok()?;
        for device in devices {
            if device.name().ok().as_deref() == Some(name) {
                return OutputStream::try_from_device(&device).ok();
            }
        }
        None
    }

    /// Move the current layers to another output, keeping their playback positions.
    pub fn set_output(&mut self, name: &str) {
        if self.device == name && self.handle.is_some() {
            return;
        }
        let (opened, fallback) = match Self::open_device(name) {
            Some(opened) => (Some(opened), false),
            None => (OutputStream::try_default().ok(), true),
        };
        let Some((stream, handle)) = opened else {
            self.error = Some("No audio output device is available.".into());
            return;
        };
        self.tick();
        let new_handle = Some(handle.clone());
        for layer in &mut self.layers {
            if let Some(old) = layer.as_mut() {
                let position = old.position();
                match Voice::create(&new_handle, &old.path, old.repeat, position) {
                    Ok(mut next) => {
                        next.fade = old.fade;
                        next.target = old.target;
                        next.fade_secs = old.fade_secs;
                        next.paused = old.paused;
                        *old = next;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
        }
        self.outgoing.clear();
        self.sfx.clear();
        self.handle = new_handle;
        self.stream = Some(stream);
        self.device = name.to_string();
        if fallback {
            self.error = Some(format!(
                "Output \"{name}\" is unavailable. Using the system default."
            ));
        } else {
            self.error = None;
        }
        self.tick();
    }

    pub fn play(&mut self, layer: Layer, path: &Path, repeat: bool, offset: Duration) -> bool {
        self.tick();
        if self.handle.is_none() {
            if let Ok((stream, handle)) = OutputStream::try_default() {
                self.stream = Some(stream);
                self.handle = Some(handle);
            }
        }
        match Voice::create(&self.handle, path, repeat, offset) {
            Ok(mut voice) => {
                self.error = if self.handle.is_none() {
                    Some("No audio output device is available on this PC.".into())
                } else {
                    None
                };
                if let Some(mut old) = self.layers[layer.index()].take() {
                    old.fade_to(0.0, FADE_SECS);
                    old.stopping = true;
                    self.outgoing.push((layer, old));
                }
                voice.fade_to(1.0, FADE_SECS);
                voice.tick(0.0, self.gains[layer.gain_index()]);
                self.layers[layer.index()] = Some(voice);
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    pub fn stop(&mut self, layer: Layer) {
        if let Some(mut voice) = self.layers[layer.index()].take() {
            voice.stopping = true;
            voice.fade_to(0.0, FADE_SECS);
            self.outgoing.push((layer, voice));
        }
    }

    pub fn set_paused(&mut self, layer: Layer, paused: bool) {
        if let Some(voice) = self.layers[layer.index()].as_mut() {
            if voice.paused != paused {
                voice.paused = paused;
                voice.fade_to(if paused { 0.0 } else { 1.0 }, FADE_SECS);
            }
        }
    }

    pub fn finished(&self, layer: Layer) -> bool {
        self.layers[layer.index()]
            .as_ref()
            .map(|v| v.finished())
            .unwrap_or(false)
    }

    pub fn clock(&self, layer: Layer) -> Option<(f64, f64)> {
        self.layers[layer.index()].as_ref().map(|v| {
            (
                v.position().as_secs_f64(),
                v.duration.map(|d| d.as_secs_f64()).unwrap_or(0.0),
            )
        })
    }

    pub fn play_sfx(&mut self, id: &str, path: &Path) -> bool {
        match Voice::create(&self.handle, path, false, Duration::ZERO) {
            Ok(mut voice) => {
                voice.fade = 1.0;
                voice.target = 1.0;
                voice.tick(0.0, self.gains[2]);
                self.sfx.push((id.to_string(), voice));
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    #[allow(dead_code)]
    pub fn stop_sfx(&mut self) {
        self.sfx.clear();
    }

    pub fn set_gains(&mut self, music: f32, ambience: f32, sfx: f32) {
        self.gains = [music, ambience, sfx];
        self.tick();
    }

    pub fn stop_all(&mut self) {
        for layer in [
            Layer::Music,
            Layer::Ambience,
            Layer::Scene,
            Layer::SceneLoop,
        ] {
            self.stop(layer);
        }
        self.sfx.clear();
    }

    pub fn silence(&mut self) {
        self.layers = [None, None, None, None];
        self.outgoing.clear();
        self.sfx.clear();
    }

    pub fn fading(&self) -> bool {
        !self.outgoing.is_empty() || self.layers.iter().flatten().any(|v| v.fade != v.target)
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let gains = self.gains;
        for (i, layer) in [
            Layer::Music,
            Layer::Ambience,
            Layer::Scene,
            Layer::SceneLoop,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(voice) = self.layers[i].as_mut() {
                voice.tick(dt, gains[layer.gain_index()]);
            }
        }
        for (layer, voice) in &mut self.outgoing {
            voice.tick(dt, gains[layer.gain_index()]);
        }
        self.outgoing
            .retain(|(_, v)| !(v.stopping && v.fade <= 0.0) && !v.finished());
        for (_, voice) in &mut self.sfx {
            voice.tick(dt, gains[2]);
        }
        self.sfx.retain(|(_, v)| !v.finished());
    }
}

#[cfg(test)]
#[path = "bundled_media_tests.rs"]
pub(crate) mod bundled_media_tests;
