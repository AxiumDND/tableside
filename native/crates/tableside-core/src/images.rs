//! Decode campaign images, including SVG, for the DM console, TV, and player client.

use std::path::Path;
use std::sync::OnceLock;

use image::{DynamicImage, RgbaImage};

fn is_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    if bytes.get(start) != Some(&b'<') {
        return false;
    }
    let prefix = &bytes[start..bytes.len().min(start + 64 * 1024)];
    prefix.windows(4).any(|w| w == b"<svg") || prefix.windows(5).any(|w| w == b":svg ")
}

pub fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
    if is_svg(bytes) {
        return decode_svg(bytes);
    }
    match image::load_from_memory(bytes) {
        Ok(image) => Ok(image),
        Err(error) => {
            // Compressed SVG files use a gzip header.
            if bytes.starts_with(&[0x1f, 0x8b]) {
                decode_svg(bytes)
            } else {
                Err(error.to_string())
            }
        }
    }
}

pub fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

pub struct GifFrame {
    pub image: RgbaImage,
    pub delay_ms: u64,
}

pub struct GifAnimation {
    pub frames: Vec<GifFrame>,
    pub total_ms: u64,
    /// Number of complete plays, or None for infinite looping.
    pub plays: Option<u32>,
}

impl GifAnimation {
    /// Frame index and time until the next frame, if the animation continues.
    pub fn frame_at(&self, elapsed_ms: u64) -> (usize, Option<u64>) {
        if self.frames.len() <= 1 || self.total_ms == 0 {
            return (0, None);
        }
        if let Some(plays) = self.plays {
            if elapsed_ms >= self.total_ms.saturating_mul(plays as u64) {
                return (self.frames.len() - 1, None);
            }
        }
        let mut t = elapsed_ms % self.total_ms;
        for (index, frame) in self.frames.iter().enumerate() {
            if t < frame.delay_ms {
                return (index, Some(frame.delay_ms - t));
            }
            t -= frame.delay_ms;
        }
        (self.frames.len() - 1, None)
    }
}

/// Decode an animated GIF. Static images return None.
pub fn decode_gif(bytes: &[u8]) -> Result<Option<GifAnimation>, String> {
    use image::AnimationDecoder;
    if !is_gif(bytes) {
        return Ok(None);
    }
    const MAX_MEMORY: usize = 128 * 1024 * 1024;
    let decoder =
        image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut frames: Vec<GifFrame> = Vec::new();
    let mut memory = 0usize;
    let mut halvings = 0u32;
    let mut decoder_frames = decoder.into_frames();
    while let Some(frame) = decoder_frames.next() {
        let frame = match frame {
            Ok(frame) => frame,
            Err(_) if !frames.is_empty() => break,
            Err(error) => return Err(error.to_string()),
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = if den == 0 { 0 } else { (num / den) as u64 };
        // Browsers treat very short GIF delays as 100 ms.
        let delay_ms = if delay <= 10 { 100 } else { delay };
        let mut image = frame.into_buffer();
        for _ in 0..halvings {
            image = half_gif(&image);
        }
        memory += image.as_raw().len();
        frames.push(GifFrame { image, delay_ms });
        while memory > MAX_MEMORY && halvings < 6 {
            halvings += 1;
            for frame in &mut frames {
                frame.image = half_gif(&frame.image);
            }
            memory = frames.iter().map(|f| f.image.as_raw().len()).sum();
        }
    }
    if frames.len() <= 1 {
        return Ok(None);
    }
    let plays = gif_plays(bytes);
    let total_ms = frames.iter().map(|f| f.delay_ms).sum();
    Ok(Some(GifAnimation {
        frames,
        total_ms,
        plays,
    }))
}

fn half_gif(image: &RgbaImage) -> RgbaImage {
    image::imageops::thumbnail(
        image,
        (image.width() / 2).max(1),
        (image.height() / 2).max(1),
    )
}

/// Read the GIF application extension that controls looping.
fn gif_plays(bytes: &[u8]) -> Option<u32> {
    // A GIF without a looping extension plays once.
    for (index, window) in bytes.windows(14).enumerate() {
        if window[0] == 0x21
            && window[1] == 0xff
            && window[2] == 0x0b
            && (&window[3..14] == b"NETSCAPE2.0" || &window[3..14] == b"ANIMEXTS1.0")
        {
            if let Some(data) = bytes.get(index + 14..index + 18) {
                if data[0] == 3 && data[1] == 1 {
                    let count = u16::from_le_bytes([data[2], data[3]]) as u32;
                    return if count == 0 { None } else { Some(count + 1) };
                }
            }
        }
    }
    Some(1)
}

pub fn open(path: impl AsRef<Path>) -> Result<DynamicImage, String> {
    let bytes = std::fs::read(path.as_ref()).map_err(|e| e.to_string())?;
    decode(&bytes)
}

fn fonts() -> &'static resvg::usvg::FontdbResolver {
    static FONTS: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        resvg::usvg::FontdbResolver::new(|| {
            let mut db = resvg::usvg::fontdb::Database::new();
            db.load_system_fonts();
            let family = db
                .faces()
                .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
                .collect::<Vec<_>>();
            let preferred = |names: &[&str]| -> Option<String> {
                names
                    .iter()
                    .find(|name| family.iter().any(|f| f.eq_ignore_ascii_case(name)))
                    .map(|name| (*name).to_string())
                    .or_else(|| family.first().cloned())
            };
            if let Some(name) = preferred(&[
                "Times New Roman",
                "Liberation Serif",
                "DejaVu Serif",
                "Noto Serif",
            ]) {
                db.set_serif_family(name);
            }
            if let Some(name) = preferred(&["Arial", "Liberation Sans", "DejaVu Sans", "Noto Sans"])
            {
                db.set_sans_serif_family(name);
            }
            if let Some(name) = preferred(&[
                "Courier New",
                "Liberation Mono",
                "DejaVu Sans Mono",
                "Noto Sans Mono",
            ]) {
                db.set_monospace_family(name);
            }
            db
        })
    })
}

fn decode_svg(bytes: &[u8]) -> Result<DynamicImage, String> {
    use resvg::{tiny_skia, usvg};

    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            // Match images displayed by Electron: only embedded resources are rendered.
            resolve_string: Box::new(|_, _, _| None),
        },
        font: fonts(),
    };
    let options = usvg::Options {
        font_family: "sans-serif".into(),
        ..Default::default()
    };
    let tree = usvg::Tree::from_data(bytes, &options, &resolvers).map_err(|e| e.to_string())?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    let scale = if longest > 4096.0 {
        4096.0 / longest
    } else if longest < 1024.0 {
        (1024.0 / longest).min(4.0)
    } else {
        1.0
    };
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "Invalid SVG dimensions.".to_string())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(
            width as f32 / size.width(),
            height as f32 / size.height(),
        ),
        &mut pixmap.as_mut(),
    );
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgba.extend_from_slice(&[color.red(), color.green(), color.blue(), color.alpha()]);
    }
    RgbaImage::from_raw(width, height, rgba)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| "Invalid SVG dimensions.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_svg_with_transparency_and_text() {
        let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="100" height="100" fill="#ff0000"/><text x="110" y="50" font-size="20">Map</text></svg>"##;
        let image = decode(svg).unwrap().to_rgba8();
        assert_eq!(image.dimensions(), (800, 400));
        assert_eq!(image.get_pixel(10, 10).0, [255, 0, 0, 255]);
        assert_eq!(image.get_pixel(799, 399).0[3], 0);
    }

    #[test]
    fn decodes_animated_gif_frames_and_timing() {
        use image::codecs::gif::{GifEncoder, Repeat};
        for looping in [true, false] {
            let mut bytes = Vec::new();
            {
                let mut encoder = GifEncoder::new(&mut bytes);
                if looping {
                    encoder.set_repeat(Repeat::Infinite).unwrap();
                }
                for (rgba, delay) in [([255, 0, 0, 255], 100), ([0, 0, 255, 255], 200)] {
                    let frame = image::Frame::from_parts(
                        RgbaImage::from_pixel(2, 2, image::Rgba(rgba)),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(delay, 1),
                    );
                    encoder.encode_frame(frame).unwrap();
                }
            }
            let gif = decode_gif(&bytes).unwrap().unwrap();
            assert_eq!(gif.frames.len(), 2);
            assert_eq!(gif.frames[0].image.get_pixel(0, 0).0, [255, 0, 0, 255]);
            assert_eq!(gif.frames[1].image.get_pixel(0, 0).0, [0, 0, 255, 255]);
            assert_eq!(gif.frame_at(0), (0, Some(100)));
            assert_eq!(gif.frame_at(150), (1, Some(150)));
            if looping {
                assert_eq!(gif.frame_at(300), (0, Some(100)));
            } else {
                assert_eq!(gif.frame_at(300), (1, None));
            }
        }
        assert!(decode_gif(b"not a gif").unwrap().is_none());
    }

    #[test]
    fn decodes_raster_images_and_rejects_invalid_data() {
        let image =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255])));
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert_eq!(decode(png.get_ref()).unwrap().to_rgba8(), image.to_rgba8());
        assert!(decode(b"not an image").is_err());
        assert!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'").is_err());
    }
}
