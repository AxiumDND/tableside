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
    friendly_names: std::collections::HashMap<String, String>,
    dm_monitor: Option<usize>,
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

    pub(super) fn monitor_description(&self, index: usize) -> String {
        let Some(monitor) = self.monitors.get(index) else {
            return format!("Monitor {}", index + 1);
        };
        let name = self
            .friendly_names
            .get(&monitor.name)
            .map(String::as_str)
            .unwrap_or(monitor.name.trim());
        let name = if name.is_empty() {
            format!("Monitor {}", index + 1)
        } else {
            name.to_string()
        };
        format!(
            "{name} · {}×{}{}",
            monitor.width,
            monitor.height,
            if self.dm_monitor == Some(index) {
                " (DM)"
            } else {
                ""
            }
        )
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

macro_rules! update_monitor_details {
    ($state:expr, $window:expr) => {{
        let current = $window.current_monitor();
        $state.dm_monitor = current.and_then(|current| {
            let position = current.position();
            let size = current.size();
            let name = current.name().unwrap_or_default();
            $state.monitors.iter().position(|m| {
                m.name == name
                    && m.x == position.x
                    && m.y == position.y
                    && m.width == size.width
                    && m.height == size.height
            })
        });
        let mut names = std::collections::HashMap::new();
        #[cfg(windows)]
        for info in platform::windows_monitors() {
            if !info.label.is_empty() {
                names.insert(info.device, info.label);
            }
        }
        #[cfg(target_os = "linux")]
        {
            use gtk::gdk::prelude::*;
            if let Some(display) = gtk::gdk::Display::default() {
                for monitor in &$state.monitors {
                    for i in 0..display.n_monitors() {
                        let Some(gdk) = display.monitor(i) else {
                            continue;
                        };
                        let geometry = gdk.geometry();
                        let scale = gdk.scale_factor().max(1);
                        if geometry.x() * scale == monitor.x && geometry.y() * scale == monitor.y {
                            let model = gdk.model().map(|s| s.to_string()).unwrap_or_default();
                            let model = model.trim();
                            if !model.is_empty()
                                && model != monitor.name
                                && !model.eq_ignore_ascii_case("unknown")
                            {
                                names.insert(
                                    monitor.name.clone(),
                                    if monitor.name.is_empty() {
                                        model.to_string()
                                    } else {
                                        format!("{model} ({})", monitor.name)
                                    },
                                );
                            }
                            break;
                        }
                    }
                }
            }
        }
        $state.friendly_names = names;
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
            update_monitor_details!(state, window);
        }
        self.adopt_electron_monitor();
        self.display_ui.monitor = self.display_ui.windows.selected_monitor();
    }

    /// Use Electron's saved TV display until the native app has its own choice.
    fn adopt_electron_monitor(&mut self) {
        if self.display_ui.windows.saved_monitor.is_some() {
            return;
        }
        let Some(saved_id) = app_settings(&self.data_dir)
            .get("playerDisplayId")
            .and_then(Value::as_f64)
        else {
            return;
        };
        let displays = super::electron_display::current_displays();
        let names: Vec<String> = self
            .display_ui
            .windows
            .monitors
            .iter()
            .map(|monitor| monitor.name.clone())
            .collect();
        let Some(index) =
            super::electron_display::monitor_index_for_display(saved_id, &displays, &names)
        else {
            return;
        };
        let monitor = self.display_ui.windows.monitors[index].clone();
        let saved = SavedMonitor { index, monitor };
        if let Err(error) = save_setting(&self.data_dir, "nativePlayerMonitor", json!(saved)) {
            tracing::warn!("Could not save the TV monitor: {error}");
            return;
        }
        self.display_ui.windows.saved_monitor = Some(saved);
    }

    pub(in crate::app) fn choose_monitor(&mut self, index: usize, ctx: &egui::Context) {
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
            let check = {
                let state = &self.display_ui.windows;
                state.monitor_count != self.monitors
                    || state
                        .monitor_checked
                        .map(|t| now.duration_since(t) >= Duration::from_secs(1))
                        .unwrap_or(true)
            };
            if check {
                {
                    let state = &mut self.display_ui.windows;
                    state.monitor_checked = Some(now);
                    state.monitor_count = self.monitors;
                    let monitors = monitors_of!(window);
                    if monitors != state.monitors {
                        state.monitors = monitors;
                    }
                    update_monitor_details!(state, window);
                }
                self.adopt_electron_monitor();
                if self.display_ui.windows.saved_monitor.is_some() {
                    self.display_ui.monitor = self.display_ui.windows.selected_monitor();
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

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;

    pub(super) struct WindowsMonitor {
        pub device: String,
        pub label: String,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low: u32,
        high: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PathInfo {
        source_adapter: Luid,
        source_id: u32,
        source_mode: u32,
        source_flags: u32,
        target_adapter: Luid,
        target_id: u32,
        target_rest: [u32; 9],
        flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ModeInfo {
        data: [u64; 8],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Header {
        kind: u32,
        size: u32,
        adapter: Luid,
        id: u32,
    }

    #[repr(C)]
    struct SourceName {
        header: Header,
        name: [u16; 32],
    }

    #[repr(C)]
    struct TargetName {
        header: Header,
        flags: u32,
        technology: u32,
        manufacturer: u16,
        product: u16,
        connector: u32,
        friendly: [u16; 64],
        path: [u16; 128],
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
        fn QueryDisplayConfig(
            flags: u32,
            path_count: *mut u32,
            paths: *mut PathInfo,
            mode_count: *mut u32,
            modes: *mut ModeInfo,
            topology: *mut c_void,
        ) -> i32;
        fn DisplayConfigGetDeviceInfo(header: *mut Header) -> i32;
    }

    fn wide(value: &[u16]) -> String {
        let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
        String::from_utf16_lossy(&value[..end])
    }

    pub(super) fn windows_monitors() -> Vec<WindowsMonitor> {
        const ACTIVE: u32 = 2;
        let mut paths: Vec<PathInfo> = Vec::new();
        for _ in 0..3 {
            let (mut path_count, mut mode_count) = (0, 0);
            // SAFETY: all pointers refer to initialized values or vectors of the
            // requested length, and the structures match the Windows ABI.
            unsafe {
                if GetDisplayConfigBufferSizes(ACTIVE, &mut path_count, &mut mode_count) != 0 {
                    return Vec::new();
                }
                paths = vec![PathInfo::default(); path_count as usize];
                let mut modes = vec![ModeInfo::default(); mode_count as usize];
                let result = QueryDisplayConfig(
                    ACTIVE,
                    &mut path_count,
                    paths.as_mut_ptr(),
                    &mut mode_count,
                    modes.as_mut_ptr(),
                    std::ptr::null_mut(),
                );
                if result == 122 {
                    paths.clear();
                    continue;
                }
                if result != 0 {
                    return Vec::new();
                }
                paths.truncate(path_count as usize);
                break;
            }
        }
        let mut result: Vec<WindowsMonitor> = Vec::new();
        for path in paths {
            let mut source = SourceName {
                header: Header {
                    kind: 1,
                    size: std::mem::size_of::<SourceName>() as u32,
                    adapter: path.source_adapter,
                    id: path.source_id,
                },
                name: [0; 32],
            };
            let mut target = TargetName {
                header: Header {
                    kind: 2,
                    size: std::mem::size_of::<TargetName>() as u32,
                    adapter: path.target_adapter,
                    id: path.target_id,
                },
                flags: 0,
                technology: 0,
                manufacturer: 0,
                product: 0,
                connector: 0,
                friendly: [0; 64],
                path: [0; 128],
            };
            // SAFETY: both headers are the first field of repr(C) structures and
            // contain the correct structure size.
            unsafe {
                if DisplayConfigGetDeviceInfo(&mut source.header) != 0 {
                    continue;
                }
                DisplayConfigGetDeviceInfo(&mut target.header);
            }
            let device = wide(&source.name);
            if result.iter().any(|m| m.device == device) {
                continue;
            }
            result.push(WindowsMonitor {
                device,
                label: wide(&target.friendly).trim().to_string(),
            });
        }
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn monitor_picker_describes_name_resolution_and_dm_screen() {
        let mut state = WindowState::default();
        state.monitors = vec![
            MonitorInfo {
                name: "HDMI-1".into(),
                width: 3840,
                height: 2160,
                ..Default::default()
            },
            MonitorInfo {
                width: 1920,
                height: 1080,
                ..Default::default()
            },
        ];
        state.dm_monitor = Some(1);
        assert_eq!(state.monitor_description(0), "HDMI-1 · 3840×2160");
        assert_eq!(state.monitor_description(1), "Monitor 2 · 1920×1080 (DM)");
        state
            .friendly_names
            .insert("HDMI-1".into(), "Living room TV".into());
        assert_eq!(state.monitor_description(0), "Living room TV · 3840×2160");
        assert_eq!(state.monitor_description(2), "Monitor 3");
    }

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

    #[test]
    fn electron_display_id_selects_the_matching_monitor_name() {
        let displays = [crate::app::electron_display::ElectronDisplay {
            id: 59,
            name: "HDMI-1".into(),
        }];
        let names = ["eDP-1".to_string(), "HDMI-1".to_string()];
        assert_eq!(
            crate::app::electron_display::monitor_index_for_display(59.0, &displays, &names),
            Some(1)
        );
    }
}
