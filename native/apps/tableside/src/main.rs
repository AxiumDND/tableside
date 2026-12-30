#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod animation;
mod app;
mod audio;
mod calendar_light;
mod crawl;
mod dice3d;
mod theme;
mod tv;
mod update;
mod video;
mod webpane;
mod windows_icon;

use anyhow::Result;

fn main() -> Result<()> {
    windows_icon::prepare_process(windows_icon::DM_APP_ID);
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../resources/icon.png")).ok();
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_title("Tableside")
            .with_decorations(false),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Some(icon) = icon {
        options.viewport = options.viewport.with_icon(icon);
    }
    let data_dir = tableside_core::paths::user_data_dir();
    if std::env::var_os("TABLESIDE_USER_DATA").is_none() {
        tableside_core::settings::migrate_legacy_user_data(&data_dir);
    }
    options.viewport = app::window_state::restore_viewport(options.viewport, &data_dir);
    eframe::run_native(
        "Tableside",
        options,
        Box::new(|cc| Ok(Box::new(app::DmApp::new(cc)))),
    )
    .map_err(|error| anyhow::anyhow!(error.to_string()))
}
