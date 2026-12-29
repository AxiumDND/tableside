//! Local previews of campaign PDF and audio files.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime};

use rodio::Source;

use super::*;

pub(super) fn supports(path: &str) -> bool {
    is_pdf(path) || tableside_core::audio::is_audio_path(path)
}

fn is_pdf(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

struct PdfPage {
    image: egui::ColorImage,
    pages: usize,
}

struct AudioPreview {
    // Drop the sink before its output stream.
    sink: Option<rodio::Sink>,
    _stream: Option<(rodio::OutputStream, rodio::OutputStreamHandle)>,
    decoded: Option<(PathBuf, Option<Duration>)>,
    loading: Option<Receiver<Result<(PathBuf, Option<Duration>), String>>>,
    paused: bool,
    volume: f32,
    position: f64,
}

#[derive(Default)]
pub(super) struct FilePreview {
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    page: usize,
    pages: usize,
    zoom: f32,
    texture: Option<egui::TextureHandle>,
    pdf_rx: Option<Receiver<Result<PdfPage, String>>>,
    audio: Option<AudioPreview>,
    error: Option<String>,
}

fn render_pdf(path: &Path, page: usize) -> Result<PdfPage, String> {
    let bytes = fs::read(path).map_err(|e| format!("Could not open the PDF. {e}"))?;
    let pdf =
        hayro::hayro_syntax::Pdf::new(bytes).map_err(|e| format!("Could not read the PDF. {e}"))?;
    let pages = pdf.pages();
    let current = pages
        .get(page)
        .ok_or_else(|| "The PDF has no page to display.".to_string())?;
    let (width, height) = current.render_dimensions();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err("The PDF page has invalid dimensions.".into());
    }
    let scale = 2.0_f32.min(2400.0 / width.max(height));
    let cache = hayro::RenderCache::new();
    let pixmap = hayro::render(
        current,
        &cache,
        &Default::default(),
        &Default::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        },
    );
    let size = [pixmap.width() as usize, pixmap.height() as usize];
    if size[0] == 0 || size[1] == 0 {
        return Err("The PDF page has invalid dimensions.".into());
    }
    Ok(PdfPage {
        image: egui::ColorImage::from_rgba_premultiplied(size, pixmap.data_as_u8_slice()),
        pages: pages.len(),
    })
}

impl FilePreview {
    fn load(&mut self, path: PathBuf, ctx: &egui::Context) {
        *self = Self {
            modified: fs::metadata(&path).and_then(|m| m.modified()).ok(),
            path: Some(path.clone()),
            zoom: 1.0,
            ..Default::default()
        };
        if is_pdf(&path.to_string_lossy()) {
            self.render_page(ctx);
        } else {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(|| crate::audio::prepare_preview(&path))
                    .unwrap_or_else(|_| Err("Could not decode the audio.".into()));
                let _ = tx.send(result);
                ctx.request_repaint();
            });
            self.audio = Some(AudioPreview {
                sink: None,
                _stream: None,
                decoded: None,
                loading: Some(rx),
                paused: false,
                volume: 1.0,
                position: 0.0,
            });
        }
    }

    fn render_page(&mut self, ctx: &egui::Context) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let page = self.page;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.texture = None;
        self.error = None;
        thread::spawn(move || {
            let result = std::panic::catch_unwind(|| render_pdf(&path, page))
                .unwrap_or_else(|_| Err("Could not render this PDF page.".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.pdf_rx = Some(rx);
    }

    fn pdf(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.pdf_rx {
            match rx.try_recv() {
                Ok(Ok(page)) => {
                    self.pages = page.pages;
                    self.texture = Some(ui.ctx().load_texture(
                        "campaign-pdf-preview",
                        page.image,
                        egui::TextureOptions::LINEAR,
                    ));
                    self.pdf_rx = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.pdf_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Could not render this PDF page.".into());
                    self.pdf_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut next = self.page;
        if self.pages > 0 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("Previous page"))
                    .clicked()
                {
                    next = self.page - 1;
                }
                ui.label("Page");
                let mut number = self.page + 1;
                if ui
                    .add(egui::DragValue::new(&mut number).range(1..=self.pages))
                    .changed()
                {
                    next = number.saturating_sub(1).min(self.pages - 1);
                }
                ui.label(format!("of {}", self.pages));
                if ui
                    .add_enabled(self.page + 1 < self.pages, egui::Button::new("Next page"))
                    .clicked()
                {
                    next = self.page + 1;
                }
                ui.separator();
                if ui
                    .add_enabled(self.zoom > 0.5, egui::Button::new("Zoom out"))
                    .clicked()
                {
                    self.zoom = (self.zoom - 0.25).max(0.5);
                }
                if ui.button("Fit width").clicked() {
                    self.zoom = 1.0;
                }
                if ui
                    .add_enabled(self.zoom < 3.0, egui::Button::new("Zoom in"))
                    .clicked()
                {
                    self.zoom = (self.zoom + 0.25).min(3.0);
                }
            });
            ui.separator();
        }
        if next != self.page {
            self.page = next;
            self.render_page(ui.ctx());
        }
        if let Some(error) = &self.error {
            ui.colored_label(theme::blood(), error);
        } else if let Some(texture) = &self.texture {
            egui::ScrollArea::both()
                .id_salt(("pdf-preview", &self.path, self.page))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let size = texture.resolution_vec2();
                    let width = (ui.available_width() - 4.0).max(1.0) * self.zoom;
                    ui.image((texture.id(), Vec2::new(width, width * size.y / size.x)));
                });
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading PDF…");
            });
        }
    }

    fn audio(&mut self, ui: &mut egui::Ui) {
        let Some(audio) = self.audio.as_mut() else {
            return;
        };
        if let Some(rx) = &audio.loading {
            match rx.try_recv() {
                Ok(Ok(decoded)) => {
                    audio.decoded = Some(decoded);
                    audio.loading = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    audio.loading = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Could not decode the audio.".into());
                    audio.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.add_space(24.0);
        ui.vertical_centered(|ui| {
            if let Some(path) = &self.path {
                theme::heading(
                    ui,
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                    22.0,
                );
            }
            ui.add_space(12.0);
            if let Some(error) = &self.error {
                ui.colored_label(theme::blood(), error);
            }
            if audio.loading.is_some() {
                ui.spinner();
                ui.label("Loading audio…");
            }
            if let Some((decoded, duration)) = audio.decoded.clone() {
                let finished = audio.sink.as_ref().is_some_and(|s| s.empty());
                if finished {
                    audio.sink = None;
                    audio.position = 0.0;
                    audio.paused = false;
                }
                let playing = audio.sink.is_some() && !audio.paused;
                ui.horizontal(|ui| {
                    if ui
                        .button(if playing {
                            "Pause"
                        } else if audio.paused {
                            "Resume"
                        } else {
                            "Play preview"
                        })
                        .clicked()
                    {
                        if playing {
                            if let Some(sink) = &audio.sink {
                                sink.pause();
                            }
                            audio.paused = true;
                        } else if audio.paused && audio.sink.is_some() {
                            if let Some(sink) = &audio.sink {
                                sink.play();
                            }
                            audio.paused = false;
                        } else if let Err(error) = audio.start(&decoded, audio.position) {
                            self.error = Some(error);
                        }
                    }
                    if ui
                        .add_enabled(audio.sink.is_some(), egui::Button::new("Stop"))
                        .clicked()
                    {
                        audio.sink = None;
                        audio.paused = false;
                        audio.position = 0.0;
                    }
                    if let Some(sink) = &audio.sink {
                        audio.position = sink.get_pos().as_secs_f64();
                    }
                    if let Some(duration) = duration.filter(|d| !d.is_zero()) {
                        let total = duration.as_secs_f64();
                        let mut position = audio.position.min(total);
                        let response =
                            ui.add(egui::Slider::new(&mut position, 0.0..=total).show_value(false));
                        if response.changed() {
                            audio.position = position;
                            if let Some(sink) = &audio.sink {
                                if sink.try_seek(Duration::from_secs_f64(position)).is_err() {
                                    let paused = audio.paused;
                                    match audio.start(&decoded, position) {
                                        Ok(()) => {
                                            if paused {
                                                if let Some(sink) = &audio.sink {
                                                    sink.pause();
                                                }
                                                audio.paused = true;
                                            }
                                        }
                                        Err(error) => self.error = Some(error),
                                    }
                                }
                            }
                        }
                        ui.label(format!("{} / {}", time(audio.position), time(total)));
                    } else {
                        ui.label(time(audio.position));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Volume");
                    if ui
                        .add(egui::Slider::new(&mut audio.volume, 0.0..=1.0).show_value(false))
                        .changed()
                    {
                        if let Some(sink) = &audio.sink {
                            sink.set_volume(audio.volume);
                        }
                    }
                });
                if audio.sink.is_some() {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                }
            }
            ui.add_space(12.0);
            ui.label(
                egui::RichText::new("Preview only — play table audio from the Music panel.")
                    .color(theme::muted()),
            );
        });
    }
}

impl AudioPreview {
    fn start(&mut self, decoded: &Path, position: f64) -> Result<(), String> {
        self.sink = None;
        let mut source = crate::audio::preview_source(decoded)?;
        let offset = Duration::from_secs_f64(position.max(0.0));
        if !offset.is_zero() && source.try_seek(offset).is_err() {
            source = Box::new(crate::audio::preview_source(decoded)?.skip_duration(offset));
        }
        if self._stream.is_none() {
            let stream = rodio::OutputStream::try_default()
                .map_err(|e| format!("No audio output device is available. {e}"))?;
            self._stream = Some(stream);
        }
        let handle = &self._stream.as_ref().unwrap().1;
        let sink = rodio::Sink::try_new(handle).map_err(|e| e.to_string())?;
        sink.set_volume(self.volume);
        sink.append(source);
        self.sink = Some(sink);
        self.paused = false;
        Ok(())
    }
}

fn time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl DmApp {
    pub(super) fn sync_file_preview(&mut self) {
        let current = match (&self.campaign, &self.open_path) {
            (Some(campaign), Some(path)) if supports(path) && !self.show_web => {
                tableside_core::paths::safe_join(&campaign.folder, path)
            }
            _ => None,
        };
        if self.file_preview.path.is_some() && self.file_preview.path != current {
            self.file_preview = FilePreview::default();
        }
    }

    pub(super) fn draw_file_preview(&mut self, ui: &mut egui::Ui, relative: &str) {
        let Some(campaign) = &self.campaign else {
            return;
        };
        let Some(path) = tableside_core::paths::safe_join(&campaign.folder, relative) else {
            ui.colored_label(theme::blood(), "Could not open this file.");
            return;
        };
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.file_preview.path.as_ref() != Some(&path) || self.file_preview.modified != modified
        {
            self.file_preview.load(path, ui.ctx());
        }
        if is_pdf(relative) {
            self.file_preview.pdf(ui);
        } else {
            self.file_preview.audio(ui);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_each_pdf_page_and_reports_invalid_files() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/handout.pdf");
        let first = render_pdf(&path, 0).unwrap();
        let second = render_pdf(&path, 1).unwrap();
        assert_eq!(first.pages, 2);
        assert_eq!(first.image.size(), [800, 1000]);
        assert_eq!(first.image.pixels()[0], Color32::WHITE);
        assert!(first.image.pixels() != second.image.pixels());
        assert!(render_pdf(&path, 2).is_err());

        let invalid = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opus.webm");
        assert!(render_pdf(&invalid, 0).is_err());
        assert!(supports("Handouts/Letter.PDF"));
        assert!(supports("Audio/Rain.webm"));
        assert!(!supports("Sessions/One.md"));
    }
}
