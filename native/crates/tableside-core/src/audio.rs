use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::layout::{canonical_folder, is_audio_ext};

pub const DICE_ONE: &str = "builtin:dice-roll";
pub const DICE_TWO: &str = "builtin:dice-roll-pair";
pub const DICE_MANY: &str = "builtin:dice-roll-multi";
pub const HOURGLASS_CHIME: &str = "builtin:hourglass-chime";
pub const PHONE_RING: &str = "builtin:phone-ring";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioTrack {
    pub relative_path: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioPlaylist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<AudioTrack>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioLibrary {
    pub music: Vec<AudioPlaylist>,
    pub ambience: Vec<AudioPlaylist>,
    pub sfx: Vec<AudioPlaylist>,
    #[serde(default)]
    pub skipped: usize,
}

fn fold(name: &str) -> String {
    name.to_lowercase()
        .replace(['\'', '’'], "")
        .replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn is_audio_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .map(|e| is_audio_ext(&format!(".{}", e.to_string_lossy())))
        .unwrap_or(false)
}

pub fn track_name(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    stem.replace(['-', '_'], " ")
}

pub fn is_builtin_dice(path: &str) -> bool {
    matches!(path, DICE_ONE | DICE_TWO | DICE_MANY)
}

fn builtin_bytes(path: &str) -> Option<Vec<u8>> {
    match path {
        DICE_ONE => Some(include_bytes!("../../../../resources/dice-sfx/dice-one.wav").to_vec()),
        DICE_TWO => Some(include_bytes!("../../../../resources/dice-sfx/dice-two.wav").to_vec()),
        DICE_MANY => {
            Some(include_bytes!("../../../../resources/dice-sfx/dice-handful.wav").to_vec())
        }
        HOURGLASS_CHIME => Some(hourglass_chime()),
        PHONE_RING => {
            let rate = 22050u32;
            let samples = (0..rate * 4)
                .map(|i| {
                    let t = i as f32 / rate as f32;
                    if t < 2.05 {
                        let env = (t / 0.03).min(1.0) * ((2.05 - t) / 0.15).min(1.0);
                        let w = std::f32::consts::TAU * t;
                        ((w * 440.0).sin() + (w * 480.0).sin()) * 0.07 * env
                    } else {
                        0.0
                    }
                })
                .collect();
            Some(encode_wav(samples, rate))
        }
        _ => None,
    }
}

fn hourglass_chime() -> Vec<u8> {
    let rate = 44100u32;
    let count = (rate as f32 * 0.92) as usize;
    let mut samples: Vec<f32> = (0..count)
        .map(|i| {
            let time = i as f32 / rate as f32;
            [
                (0.0f32, 784.0f32, 0.72f32, 0.28f32),
                (0.14, 1175.0, 0.58, 0.34),
            ]
            .iter()
            .map(|&(at, hz, amp, decay)| {
                let t = time - at;
                if t < 0.0 || t >= decay * 4.2 {
                    0.0
                } else {
                    let w = std::f32::consts::TAU * hz * t;
                    (w.sin() + (2.0 * w).sin() * 0.28 + (3.0 * w).sin() * 0.1)
                        * (-t / decay).exp()
                        * amp
                }
            })
            .sum()
        })
        .collect();
    let peak = samples.iter().fold(0.0f32, |p, s| p.max(s.abs()));
    if peak > 0.0 {
        for s in &mut samples {
            *s *= 0.82 / peak;
        }
    }
    encode_wav(samples, rate)
}

fn encode_wav(samples: Vec<f32>, rate: u32) -> Vec<u8> {
    let count = samples.len();
    let data_len = (count * 2) as u32;
    let mut out = Vec::with_capacity(44 + count * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Resolve a campaign track or extract a bundled sound into the app's data folder.
pub fn resolve_audio(campaign: &Path, data_dir: &Path, path: &str) -> Option<PathBuf> {
    if path.starts_with("builtin:") {
        let bytes = builtin_bytes(path)?;
        let dir = data_dir.join("builtin-audio");
        fs::create_dir_all(&dir).ok()?;
        let file = dir.join(format!("{}.wav", path.replace(':', "-")));
        if fs::read(&file).ok().as_deref() != Some(bytes.as_slice()) {
            fs::write(&file, bytes).ok()?;
        }
        return Some(file);
    }
    let full = crate::paths::safe_join(campaign, path)?;
    Some(full)
}

pub fn audio_root(campaign: &Path) -> String {
    let mut roots: Vec<String> = fs::read_dir(campaign)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| canonical_folder(name) == "audio")
        .collect();
    roots.sort_by_key(|name| (name != "Audio", name.to_lowercase()));
    roots.into_iter().next().unwrap_or_else(|| "Audio".into())
}

pub fn scan_audio(campaign: &Path) -> AudioLibrary {
    let root = audio_root(campaign);
    let mut paths = Vec::new();
    let walker = WalkDir::new(campaign.join(&root))
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
    for entry in walker.flatten() {
        if entry.file_type().is_file() {
            if let Ok(rel) = entry.path().strip_prefix(campaign) {
                paths.push(
                    rel.components()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
    }
    build_audio_library(&paths)
}

pub fn build_audio_library(paths: &[String]) -> AudioLibrary {
    let mut lib = AudioLibrary::default();
    for raw in paths {
        let path = raw.replace('\\', "/");
        if !is_audio_path(&path) {
            continue;
        }
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let kind = if parts.len() >= 3 && canonical_folder(parts[0]) == "audio" {
            match fold(parts[1]).as_str() {
                "music" => 0,
                "ambience" | "ambient" => 1,
                "sfx" | "sounds" | "soundboard" | "fx" => 2,
                _ => 3,
            }
        } else {
            3
        };
        let list = match kind {
            0 => &mut lib.music,
            1 => &mut lib.ambience,
            2 => &mut lib.sfx,
            _ => {
                lib.skipped += 1;
                continue;
            }
        };
        let loose_bed = kind == 1 && parts.len() == 3;
        let id = if parts.len() >= 4 {
            parts[..3].join("/")
        } else if loose_bed {
            path.clone()
        } else {
            parts[..2].join("/")
        };
        let index = match list.iter().position(|p| p.id == id) {
            Some(i) => i,
            None => {
                let last = id.rsplit('/').next().unwrap_or(&id);
                let name = if kind == 1 && last.contains('.') {
                    track_name(&id)
                } else {
                    last.to_string()
                };
                list.push(AudioPlaylist {
                    id,
                    name,
                    tracks: Vec::new(),
                });
                list.len() - 1
            }
        };
        list[index].tracks.push(AudioTrack {
            name: track_name(&path),
            relative_path: path,
        });
    }

    let builtins: Vec<AudioTrack> = [
        (DICE_ONE, "Dice (one)"),
        (DICE_TWO, "Dice (two)"),
        (DICE_MANY, "Dice (handful)"),
        (HOURGLASS_CHIME, "Hourglass"),
    ]
    .into_iter()
    .map(|(path, name)| AudioTrack {
        relative_path: path.into(),
        name: name.into(),
    })
    .collect();
    match lib.sfx.iter_mut().find(|g| g.id == "Audio/Sfx") {
        Some(group) => {
            let mut merged = builtins;
            merged.append(&mut group.tracks);
            group.tracks = merged;
        }
        None => lib.sfx.push(AudioPlaylist {
            id: "Audio/Sfx".into(),
            name: "Sfx".into(),
            tracks: builtins,
        }),
    }

    let key = |s: &str| s.to_lowercase();
    for list in [&mut lib.music, &mut lib.ambience, &mut lib.sfx] {
        for playlist in list.iter_mut() {
            playlist
                .tracks
                .sort_by(|a, b| key(&a.name).cmp(&key(&b.name)));
        }
        list.sort_by(|a, b| key(&a.name).cmp(&key(&b.name)));
    }
    lib.music.sort_by_key(|p| match fold(&p.name).as_str() {
        "combat" => 0,
        "creepy" => 1,
        "general" => 2,
        _ => 3,
    });
    lib
}

/// Choose the next track. `random` is a value in 0..1.
pub fn next_track(
    tracks: &[AudioTrack],
    current: Option<&str>,
    shuffle: bool,
    wrap: bool,
    random: f64,
) -> Option<usize> {
    if tracks.is_empty() {
        return None;
    }
    if tracks.len() == 1 {
        return if current.is_none() || wrap {
            Some(0)
        } else {
            None
        };
    }
    let index = current.and_then(|c| tracks.iter().position(|t| t.relative_path == c));
    if shuffle {
        let pool: Vec<usize> = (0..tracks.len()).filter(|i| Some(*i) != index).collect();
        let pick = ((random.clamp(0.0, 1.0) * pool.len() as f64) as usize).min(pool.len() - 1);
        return pool.get(pick).copied();
    }
    match index {
        None => Some(0),
        Some(i) if i + 1 < tracks.len() => Some(i + 1),
        Some(_) if wrap => Some(0),
        Some(_) => None,
    }
}

/// Copy audio into a campaign folder without overwriting existing files.
pub fn import_audio(campaign: &Path, folder: &str, files: &[PathBuf]) -> io::Result<usize> {
    let parts: Vec<&str> = folder.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(['\\', ':']))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid audio folder",
        ));
    }
    let dest = campaign.join(folder);
    fs::create_dir_all(&dest)?;
    if !dest.canonicalize()?.starts_with(campaign.canonicalize()?) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Audio folder is outside the campaign",
        ));
    }
    let mut added = 0;
    for file in files {
        let Some(name) = file.file_name() else {
            continue;
        };
        if !is_audio_path(&name.to_string_lossy()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a supported audio file", name.to_string_lossy()),
            ));
        }
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let ext = file.extension().unwrap_or_default().to_string_lossy();
        let mut target = dest.join(name);
        let mut n = 2;
        while target.exists() {
            target = dest.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        fs::copy(file, &target)?;
        added += 1;
    }
    Ok(added)
}

pub fn format_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".into();
    }
    let total = seconds.floor() as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_aliases_nested_tracks_and_loose_beds() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "Audio/Music/General/02_Second.mp3",
            "Audio/Music/General/nested/01-First.wav",
            "Audio/Music/Combat/Battle.ogg",
            "Audio/Music/Loose.wav",
            "Audio/Ambient/Rain.wav",
            "Audio/Ambient/Forest/Birds.wav",
            "Audio/FX/Doors/Creak.wav",
            "Audio/Stray.wav",
            "Audio/.hidden/Secret.wav",
            "Audio/Music/notes.txt",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        let lib = scan_audio(dir.path());
        let names: Vec<_> = lib.music.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Combat", "General", "Music"]);
        let general: Vec<_> = lib.music[1]
            .tracks
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(general, ["01 First", "02 Second"]);
        let beds: Vec<_> = lib.ambience.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(beds, ["Forest", "Rain"]);
        assert_eq!(lib.sfx[0].name, "Doors");
        assert_eq!(lib.sfx[1].name, "Sfx");
        assert_eq!(lib.sfx[1].tracks.len(), 4);
        assert_eq!(lib.skipped, 1);
    }

    #[test]
    fn playlist_order_shuffle_and_loop() {
        let tracks: Vec<_> = (0..3)
            .map(|i| AudioTrack {
                relative_path: format!("{i}.wav"),
                name: i.to_string(),
            })
            .collect();
        assert_eq!(next_track(&tracks, None, false, true, 0.0), Some(0));
        assert_eq!(
            next_track(&tracks, Some("2.wav"), false, true, 0.0),
            Some(0)
        );
        assert_eq!(next_track(&tracks, Some("2.wav"), false, false, 0.0), None);
        for r in [0.0, 0.4, 0.99, 1.0] {
            assert_ne!(next_track(&tracks, Some("1.wav"), true, true, r), Some(1));
        }
        assert_eq!(
            next_track(&tracks[..1], Some("0.wav"), false, true, 0.0),
            Some(0)
        );
        assert_eq!(
            next_track(&tracks[..1], Some("0.wav"), false, false, 0.0),
            None
        );
    }

    #[test]
    fn imports_without_overwriting_and_extracts_builtins() {
        let dir = tempfile::tempdir().unwrap();
        let campaign = dir.path().join("campaign");
        fs::create_dir(&campaign).unwrap();
        let chime = resolve_audio(&campaign, dir.path(), HOURGLASS_CHIME).unwrap();
        assert_eq!(&fs::read(&chime).unwrap()[..4], b"RIFF");
        for _ in 0..2 {
            assert_eq!(
                import_audio(&campaign, "Audio/Sfx", std::slice::from_ref(&chime)).unwrap(),
                1
            );
        }
        assert_eq!(fs::read_dir(campaign.join("Audio/Sfx")).unwrap().count(), 2);
        assert!(import_audio(&campaign, "../outside", &[chime]).is_err());
    }
}
