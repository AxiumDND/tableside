use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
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
                        self.texture = Some(ctx.load_texture("tableside-video", image, Default::default()));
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
        let mut child = match Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-re", "-i"])
            .arg(&self.path)
            .args([
                "-an",
                "-vf",
                &scale,
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(error) => {
                self.error = Some(format!("Video playback needs ffmpeg. {error}"));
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

fn probe_size(path: &Path) -> Option<(usize, usize)> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
        ])
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split('x');
    let width = parts.next()?.parse().ok()?;
    let height = parts.next()?.parse().ok()?;
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}
