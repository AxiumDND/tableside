use std::env;
use std::path::{Path, PathBuf};

pub fn user_data_dir() -> PathBuf {
    if let Ok(custom) = env::var("TABLESIDE_USER_DATA") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    dirs_config().join("Tableside")
}

pub fn player_data_dir() -> PathBuf {
    if let Ok(custom) = env::var("TABLESIDE_PLAYER_DATA") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    dirs_config().join("Tableside Player")
}

fn dirs_config() -> PathBuf {
    if cfg!(windows) {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

pub fn sample_working_path(data_dir: &Path) -> PathBuf {
    data_dir.join("samples").join("greystead")
}

pub fn find_sample_source() -> Option<PathBuf> {
    if let Ok(custom) = env::var("TABLESIDE_SAMPLE") {
        let path = PathBuf::from(custom);
        if path.join("campaign.json").is_file() {
            return Some(path);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("examples").join("greystead"));
            candidates.push(dir.join("resources").join("examples").join("greystead"));
            candidates.push(dir.join("..").join("examples").join("greystead"));
            candidates.push(dir.join("..").join("lib").join("Tableside").join("examples").join("greystead"));
            candidates.push(dir.join("..").join("lib").join("examples").join("greystead"));
        }
    }
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("examples").join("greystead"));
        candidates.push(cwd.join("..").join("examples").join("greystead"));
        candidates.push(cwd.join("../examples/greystead"));
    }
    // native/crates or native/apps during `cargo run`
    let manifest_guess = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_guess.join("../../../examples/greystead"));
    candidates.push(manifest_guess.join("../../../../examples/greystead"));
    candidates.into_iter().find(|path| path.join("campaign.json").is_file())
}

pub fn find_srd_dir() -> Option<PathBuf> {
    if let Ok(custom) = env::var("TABLESIDE_SRD") {
        let path = PathBuf::from(custom);
        if path.join("monsters.json").is_file() {
            return Some(path);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("srd"));
            candidates.push(dir.join("resources").join("srd"));
            candidates.push(dir.join("..").join("lib").join("Tableside").join("srd"));
            candidates.push(dir.join("..").join("lib").join("srd"));
        }
    }
    let manifest_guess = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    candidates.push(manifest_guess.join("../../../src/renderer/src/data/srd"));
    candidates.push(manifest_guess.join("../../../../src/renderer/src/data/srd"));
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("src/renderer/src/data/srd"));
        candidates.push(cwd.join("../src/renderer/src/data/srd"));
    }
    candidates.into_iter().find(|path| path.join("monsters.json").is_file())
}

pub fn tabledm_file_url(relative_path: &str) -> String {
    if let Some(url) = crate::remote_images::url_for_path(std::path::Path::new(relative_path)) {
        return url;
    }
    let encoded = relative_path
        .replace('\\', "/")
        .split('/')
        .map(urlencoding_lite)
        .collect::<Vec<_>>()
        .join("%2F");
    format!("tabledm://file/?path={encoded}")
}

fn urlencoding_lite(part: &str) -> String {
    let mut out = String::new();
    for byte in part.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn parse_tabledm_file(src: &str) -> Option<String> {
    let url = url::Url::parse(src).ok()?;
    if url.scheme() != "tabledm" {
        return None;
    }
    let host = url.host_str().unwrap_or("");
    if host != "file" && host != "media" {
        return None;
    }
    url.query_pairs()
        .find(|(key, _)| key == "path")
        .map(|(_, value)| value.replace('\\', "/"))
}

pub fn safe_join(root: &Path, relative: &str) -> Option<PathBuf> {
    let cleaned = relative.replace('\\', "/");
    if cleaned.contains("..") {
        return None;
    }
    let full = root.join(&cleaned);
    let root_norm = dunce_canonicalize(root);
    let full_norm = if full.exists() {
        dunce_canonicalize(&full)
    } else {
        full.clone()
    };
    if full_norm.starts_with(&root_norm) || !full.exists() {
        Some(full)
    } else {
        None
    }
}

fn dunce_canonicalize(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}
