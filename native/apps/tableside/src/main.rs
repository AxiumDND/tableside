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

use anyhow::Result;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../resources/icon.png")).ok();
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_title("Tableside"),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Some(icon) = icon {
        options.viewport = options.viewport.with_icon(icon);
    }
    eframe::run_native(
        "Tableside",
        options,
        Box::new(|cc| Ok(Box::new(app::DmApp::new(cc)))),
    )
    .map_err(|error| anyhow::anyhow!(error.to_string()))
}
