use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::thread;

use eframe::egui::{self, ColorImage, TextureHandle};
use parking_lot::Mutex;

pub struct VideoPlayer {
    path: PathBuf,
    child: Option<Child>,
    latest: Arc<Mutex<Option<Vec<u8>>>>,
    texture: Option<TextureHandle>,
    width: usize,
    height: usize,
    pub error: Option<String>,
    ended: Arc<std::sync::atomic::AtomicBool>,
}

impl VideoPlayer {
    pub fn new() -> Self {
        Self {
            path: PathBuf::new(),
            child: None,
            latest: Arc::new(Mutex::new(None)),
            texture: None,
            width: 1280,
            height: 720,
            error: None,
            ended: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    pub fn finished(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn stop(&mut self) {
        self.ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        *self.latest.lock() = None;
        self.texture = None;
        self.path.clear();
        self.error = None;
    }

    pub fn frame(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        if self.path != path {
            self.stop();
            self.path = path.to_path_buf();
            self.start();
        }
        if let Some(bytes) = self.latest.lock().clone() {
            if bytes.len() == self.width * self.height * 4 {
                let image = ColorImage::from_rgba_unmultiplied([self.width, self.height], &bytes);
                match &mut self.texture {
                    Some(texture) => texture.set(image, Default::default()),
                    None => {
                        self.texture =
                            Some(ctx.load_texture("tableside-video", image, Default::default()));
                    }
                }
            }
        }
        ctx.request_repaint();
        self.texture.clone()
    }

    fn start(&mut self) {
        let (width, height) = probe_size(&self.path).unwrap_or((1280, 720));
        self.width = width;
        self.height = height;
        let scale = format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2"
        );
        let mut child = match crate::audio::ffmpeg_command()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-re",
                "-i",
            ])
            .arg(&self.path)
            .args([
                "-an", "-vf", &scale, "-f", "rawvideo", "-pix_fmt", "rgba", "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                self.error = Some(format!(
                    "Could not start FFmpeg for video playback. Reinstall Tableside if its media files are missing. {error}"
                ));
                return;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            self.error = Some("Video playback could not read frames.".into());
            return;
        };
        if let Some(stderr) = child.stderr.take() {
            thread::spawn(move || {
                let mut stderr = stderr;
                let mut buf = Vec::new();
                let _ = stderr.read_to_end(&mut buf);
            });
        }
        let latest = self.latest.clone();
        let ended = self.ended.clone();
        let frame_len = self.width * self.height * 4;
        thread::spawn(move || {
            let mut buf = vec![0u8; frame_len];
            loop {
                if stdout.read_exact(&mut buf).is_err() {
                    ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    break;
                }
                *latest.lock() = Some(buf.clone());
            }
        });
        self.child = Some(child);
        self.error = None;
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Read the displayed dimensions of the first decoded frame using the same
/// FFmpeg executable that plays the video.
fn probe_size(path: &Path) -> Option<(usize, usize)> {
    let output = crate::audio::ffmpeg_command()
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-an",
            "-c:v",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-f",
            "framecrc",
            "-",
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_dimensions(&String::from_utf8_lossy(&output.stdout))
}

fn parse_dimensions(text: &str) -> Option<(usize, usize)> {
    let dimensions = text
        .lines()
        .find_map(|line| line.strip_prefix("#dimensions 0:"))?;
    let (width, height) = dimensions.trim().split_once('x')?;
    let width: usize = width.parse().ok()?;
    let height: usize = height.parse().ok()?;
    if width == 0 || height == 0 || width.checked_mul(height)?.checked_mul(4).is_none() {
        None
    } else {
        Some((width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::bundled_media_tests::{available, fixtures, TempDir};
    use std::time::{Duration, Instant};

    #[test]
    fn plays_common_video_formats() {
        if !available() {
            return;
        }
        let temp = TempDir::new();
        let ctx = egui::Context::default();
        for path in fixtures(&temp.0) {
            if !path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("video")
            {
                continue;
            }
            assert_eq!(probe_size(&path), Some((320, 240)), "{}", path.display());
            let mut player = VideoPlayer::new();
            let start = Instant::now();
            let mut texture = None;
            while start.elapsed() < Duration::from_secs(15) {
                texture = player.frame(&ctx, &path);
                if texture.is_some() || player.error.is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            assert!(player.error.is_none(), "{:?}", player.error);
            let texture =
                texture.unwrap_or_else(|| panic!("No video frame from {}", path.display()));
            assert_eq!(texture.resolution_vec2(), egui::vec2(320.0, 240.0));
            player.stop();
            assert!(player.child.is_none());
        }
    }

    #[test]
    fn probes_rotated_video_and_rejects_invalid_media() {
        if !available() {
            return;
        }
        let temp = TempDir::new();
        let files = fixtures(&temp.0);
        let rotated = temp.0.join("rotated.mp4");
        let status = crate::audio::ffmpeg_command()
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-display_rotation",
                "90",
                "-i",
            ])
            .arg(&files[0])
            .args(["-c", "copy"])
            .arg(&rotated)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(probe_size(&rotated), Some((240, 320)));

        let invalid = temp.0.join("invalid.mp4");
        std::fs::write(&invalid, b"invalid").unwrap();
        assert_eq!(probe_size(&invalid), None);
        assert_eq!(parse_dimensions("#dimensions 0: 0x240\n"), None);
        assert_eq!(parse_dimensions("no dimensions"), None);
    }
}
