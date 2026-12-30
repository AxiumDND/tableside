#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[path = "../../tableside/src/animation.rs"]
mod animation;
mod app;
mod audio;
mod beyond;
#[path = "../../tableside/src/calendar_light.rs"]
mod calendar_light;
#[path = "../../tableside/src/crawl.rs"]
mod crawl;
#[allow(dead_code)]
#[path = "../../tableside/src/audio.rs"]
mod mixer;
mod net;
mod update;
#[path = "../../tableside/src/windows_icon.rs"]
mod windows_icon;

use anyhow::Result;

fn main() -> Result<()> {
    windows_icon::prepare_process(windows_icon::PLAYER_APP_ID);
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../resources/icon.png")).ok();
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_title("Tableside Player"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Some(icon) = icon {
        options.viewport = options.viewport.with_icon(icon);
    }
    eframe::run_native(
        "Tableside Player",
        options,
        Box::new(|cc| Ok(Box::new(app::PlayerApp::new(cc)))),
    )
    .map_err(|error| anyhow::anyhow!(error.to_string()))
}
