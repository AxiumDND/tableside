use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tableside_core::settings::{app_settings, save_setting};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DmBounds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    pub width: i32,
    pub height: i32,
}

fn number(value: &Value, key: &str) -> Option<i32> {
    let n = value.get(key)?.as_f64()?;
    (n.is_finite() && n.abs() <= 1_000_000.0).then(|| n.round() as i32)
}

pub(crate) fn read_bounds(data_dir: &Path) -> Option<DmBounds> {
    let settings = app_settings(data_dir);
    let bounds = settings.get("dmBounds")?;
    let width = number(bounds, "width")?;
    let height = number(bounds, "height")?;
    if width <= 0 || height <= 0 {
        return None;
    }
    let (x, y) = match (number(bounds, "x"), number(bounds, "y")) {
        (Some(x), Some(y)) => (Some(x), Some(y)),
        _ => (None, None),
    };
    Some(DmBounds {
        x,
        y,
        width,
        height,
    })
}

pub(crate) fn restore_viewport(
    mut viewport: egui::ViewportBuilder,
    data_dir: &Path,
) -> egui::ViewportBuilder {
    if let Some(bounds) = read_bounds(data_dir) {
        viewport = viewport.with_inner_size([bounds.width as f32, bounds.height as f32]);
        if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
            viewport = viewport.with_position([x as f32, y as f32]);
        }
    }
    viewport
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MonitorInfo {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedMonitor {
    index: usize,
    monitor: MonitorInfo,
}

fn resolve_monitor(saved: &SavedMonitor, monitors: &[MonitorInfo]) -> Option<usize> {
    if monitors.get(saved.index) == Some(&saved.monitor) {
        return Some(saved.index);
    }
    if let Some(index) = monitors.iter().position(|m| *m == saved.monitor) {
        return Some(index);
    }
    let named: Vec<usize> = monitors
        .iter()
        .enumerate()
        .filter(|(_, m)| !saved.monitor.name.is_empty() && m.name == saved.monitor.name)
        .map(|(i, _)| i)
        .collect();
    if named.contains(&saved.index) {
        return Some(saved.index);
    }
    if named.len() == 1 {
        return Some(named[0]);
    }
    None
}

#[derive(Default)]
pub(crate) struct WindowState {
    last: Option<DmBounds>,
    pending: Option<(DmBounds, Instant)>,
    saved_monitor: Option<SavedMonitor>,
    monitors: Vec<MonitorInfo>,
    monitor_checked: Option<Instant>,
    monitor_count: usize,
}

impl WindowState {
    fn observe(&mut self, bounds: DmBounds, now: Instant) {
        match self.last {
            None => self.last = Some(bounds),
            Some(last) if last != bounds => {
                self.last = Some(bounds);
                self.pending = Some((bounds, now));
            }
            _ => {}
        }
    }

    fn flush(&mut self, data_dir: &Path, now: Instant, force: bool) {
        if let Some((bounds, since)) = self.pending {
            if force || now.saturating_duration_since(since) >= Duration::from_millis(400) {
                self.pending = None;
                if let Err(error) = save_setting(data_dir, "dmBounds", json!(bounds)) {
                    tracing::warn!("Could not save DM window bounds: {error}");
                }
            }
        }
    }

    fn selected_monitor(&self) -> Option<usize> {
        self.saved_monitor
            .as_ref()
            .and_then(|saved| resolve_monitor(saved, &self.monitors))
    }
}

macro_rules! monitors_of {
    ($window:expr) => {{
        $window
            .available_monitors()
            .map(|m| {
                let position = m.position();
                let size = m.size();
                MonitorInfo {
                    name: m.name().unwrap_or_default(),
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                }
            })
            .collect::<Vec<_>>()
    }};
}

impl super::DmApp {
    pub(super) fn init_window_state(&mut self, cc: &eframe::CreationContext<'_>) {
        let state = &mut self.display_ui.windows;
        state.saved_monitor = app_settings(&self.data_dir)
            .get("nativePlayerMonitor")
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        if let Some(window) = cc.winit_window() {
            state.monitors = monitors_of!(window);
        }
        self.display_ui.monitor = self.display_ui.windows.selected_monitor();
    }

    pub(super) fn choose_monitor(&mut self, index: usize, ctx: &egui::Context) {
        self.display_ui.monitor = Some(index);
        let state = &mut self.display_ui.windows;
        let monitor = state.monitors.get(index).cloned().unwrap_or_default();
        let saved = SavedMonitor { index, monitor };
        if let Err(error) = save_setting(&self.data_dir, "nativePlayerMonitor", json!(saved)) {
            self.status = format!("Could not save the TV monitor: {error}");
        }
        state.saved_monitor = Some(saved);
        ctx.request_repaint();
    }

    pub(super) fn tick_window_state(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let now = Instant::now();
        if let Some(window) = frame.winit_window() {
            let state = &mut self.display_ui.windows;
            let check = state.monitor_count != self.monitors
                || state
                    .monitor_checked
                    .map(|t| now.duration_since(t) >= Duration::from_secs(1))
                    .unwrap_or(true);
            if check {
                state.monitor_checked = Some(now);
                state.monitor_count = self.monitors;
                let monitors = monitors_of!(window);
                if monitors != state.monitors {
                    state.monitors = monitors;
                }
                if state.saved_monitor.is_some() {
                    self.display_ui.monitor = state.selected_monitor();
                }
            }

            if window.is_minimized() != Some(true)
                && !window.is_maximized()
                && window.fullscreen().is_none()
            {
                let scale = window.scale_factor();
                let size = window.inner_size();
                if scale > 0.0 && size.width > 0 && size.height > 0 {
                    let position = window.outer_position().ok();
                    let x = position.map(|p| (p.x as f64 / scale).round() as i32);
                    let y = position.map(|p| (p.y as f64 / scale).round() as i32);
                    if x != Some(-32000) && y != Some(-32000) {
                        self.display_ui.windows.observe(
                            DmBounds {
                                x,
                                y,
                                width: (size.width as f64 / scale).round() as i32,
                                height: (size.height as f64 / scale).round() as i32,
                            },
                            now,
                        );
                    }
                }
            }
        }
        self.display_ui.windows.flush(&self.data_dir, now, false);
        if self.display_ui.windows.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    pub(super) fn flush_window_state(&mut self) {
        self.display_ui
            .windows
            .flush(&self.data_dir, Instant::now(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tableside-window-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn restores_electron_bounds_and_saves_changes_after_debounce() {
        let dir = dir("bounds");
        std::fs::write(
            dir.join("settings.json"),
            r#"{"theme":"classic","dmBounds":{"x":-1200,"y":40,"width":1280,"height":800}}"#,
        )
        .unwrap();
        let viewport = restore_viewport(egui::ViewportBuilder::default(), &dir);
        assert_eq!(viewport.position, Some(egui::pos2(-1200.0, 40.0)));
        assert_eq!(viewport.inner_size, Some(egui::vec2(1280.0, 800.0)));

        let initial = read_bounds(&dir).unwrap();
        let mut state = WindowState::default();
        let now = Instant::now();
        state.observe(initial, now);
        assert!(state.pending.is_none());
        let moved = DmBounds {
            x: Some(100),
            width: 1300,
            ..initial
        };
        state.observe(moved, now);
        state.flush(&dir, now + Duration::from_millis(200), false);
        assert_eq!(read_bounds(&dir), Some(initial));
        state.flush(&dir, now + Duration::from_millis(400), false);
        assert_eq!(read_bounds(&dir), Some(moved));
        assert_eq!(app_settings(&dir)["theme"], "classic");

        state.observe(initial, now);
        state.flush(&dir, now, true);
        assert_eq!(read_bounds(&dir), Some(initial));

        std::fs::write(
            dir.join("settings.json"),
            r#"{"dmBounds":{"x":0,"y":0,"width":0,"height":800}}"#,
        )
        .unwrap();
        assert_eq!(read_bounds(&dir), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn restores_chosen_monitor_when_monitors_are_reordered_or_reconnected() {
        let laptop = MonitorInfo {
            name: "Laptop".into(),
            width: 1920,
            height: 1080,
            ..Default::default()
        };
        let tv = MonitorInfo {
            name: "TV".into(),
            x: 1920,
            width: 3840,
            height: 2160,
            ..Default::default()
        };
        let saved = SavedMonitor {
            index: 1,
            monitor: tv.clone(),
        };
        let saved: SavedMonitor =
            serde_json::from_value(serde_json::to_value(saved).unwrap()).unwrap();
        assert_eq!(
            resolve_monitor(&saved, &[laptop.clone(), tv.clone()]),
            Some(1)
        );
        assert_eq!(
            resolve_monitor(&saved, &[tv.clone(), laptop.clone()]),
            Some(0)
        );
        assert_eq!(resolve_monitor(&saved, std::slice::from_ref(&laptop)), None);
        let moved = MonitorInfo { x: -3840, ..tv };
        assert_eq!(resolve_monitor(&saved, &[laptop, moved]), Some(1));
    }
}
