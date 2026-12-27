use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::layout::is_audio_ext;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioTrack {
    pub relative_path: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPlaylist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<AudioTrack>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioLibrary {
    pub music: Vec<AudioPlaylist>,
    pub ambience: Vec<AudioPlaylist>,
    pub sfx: Vec<AudioPlaylist>,
}

pub fn scan_audio(campaign: &Path) -> AudioLibrary {
    let audio = campaign.join("Audio");
    AudioLibrary {
        music: scan_group(&audio.join("Music"), "music"),
        ambience: scan_loose_or_folders(&audio.join("Ambience"), "ambience"),
        sfx: scan_loose_or_folders(&audio.join("Sfx"), "sfx"),
    }
}

fn scan_group(dir: &Path, prefix: &str) -> Vec<AudioPlaylist> {
    let mut playlists = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return playlists;
    };
    for entry in entries.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let tracks = list_tracks(&entry.path(), &format!("Audio/Music/{name}"));
        if tracks.is_empty() {
            continue;
        }
        playlists.push(AudioPlaylist {
            id: format!("{prefix}:{name}"),
            name,
            tracks,
        });
    }
    playlists.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    playlists
}

fn scan_loose_or_folders(dir: &Path, prefix: &str) -> Vec<AudioPlaylist> {
    let mut playlists = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return playlists;
    };
    let mut loose = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            let tracks = list_tracks(&path, &format!("Audio/{}/{name}", capitalize(prefix)));
            if !tracks.is_empty() {
                playlists.push(AudioPlaylist {
                    id: format!("{prefix}:{name}"),
                    name,
                    tracks,
                });
            }
        } else if is_audio_file(&path) {
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("track")
                .to_string();
            loose.push(AudioTrack {
                relative_path: format!(
                    "Audio/{}/{}",
                    capitalize(prefix),
                    path.file_name().unwrap().to_string_lossy()
                ),
                name,
            });
        }
    }
    if !loose.is_empty() {
        playlists.insert(
            0,
            AudioPlaylist {
                id: format!("{prefix}:_loose"),
                name: capitalize(prefix),
                tracks: loose,
            },
        );
    }
    playlists
}

fn list_tracks(dir: &Path, rel_prefix: &str) -> Vec<AudioTrack> {
    let mut tracks = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return tracks;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_audio_file(&path) {
            continue;
        }
        let file = path.file_name().unwrap().to_string_lossy().to_string();
        tracks.push(AudioTrack {
            relative_path: format!("{rel_prefix}/{file}"),
            name: path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&file)
                .to_string(),
        });
    }
    tracks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    tracks
}

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .map(|e| is_audio_ext(&format!(".{}", e.to_string_lossy())))
        .unwrap_or(false)
}

fn capitalize(value: &str) -> String {
    match value {
        "ambience" => "Ambience".into(),
        "sfx" => "Sfx".into(),
        other => other.to_string(),
    }
}
