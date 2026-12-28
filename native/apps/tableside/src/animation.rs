use std::time::{Duration, Instant};

use eframe::egui;
use tableside_core::images::GifAnimation;

pub struct AnimatedTexture {
    animation: GifAnimation,
    started: Instant,
    current: usize,
    pub texture: egui::TextureHandle,
}

fn color(image: &image::RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

impl AnimatedTexture {
    pub fn load(
        ctx: &egui::Context,
        name: &str,
        bytes: &[u8],
    ) -> Option<(egui::TextureHandle, Option<Self>)> {
        if tableside_core::images::is_gif(bytes) {
            if let Ok(Some(animation)) = tableside_core::images::decode_gif(bytes) {
                let texture =
                    ctx.load_texture(name, color(&animation.frames[0].image), Default::default());
                ctx.request_repaint_after(Duration::from_millis(animation.frames[0].delay_ms));
                return Some((
                    texture.clone(),
                    Some(Self {
                        animation,
                        started: Instant::now(),
                        current: 0,
                        texture,
                    }),
                ));
            }
        }
        let image = tableside_core::images::decode(bytes).ok()?.to_rgba8();
        Some((
            ctx.load_texture(name, color(&image), Default::default()),
            None,
        ))
    }

    pub fn update(&mut self, ctx: &egui::Context) {
        let elapsed = self.started.elapsed().as_millis() as u64;
        let (index, next) = self.animation.frame_at(elapsed);
        if index != self.current {
            self.texture.set(
                color(&self.animation.frames[index].image),
                Default::default(),
            );
            self.current = index;
        }
        if let Some(next) = next {
            ctx.request_repaint_after(Duration::from_millis(next.max(1)));
        }
    }
}
