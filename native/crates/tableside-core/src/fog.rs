use base64::Engine;

pub const DEFAULT_FOG_SIZE: u32 = 96;

pub fn create_fog(size: u32, fill: u8) -> Vec<u8> {
    let n = size.clamp(8, 256) as usize;
    vec![fill; n * n]
}

pub fn fog_size_of(cells: &[u8]) -> u32 {
    let n = (cells.len() as f64).sqrt().round() as u32;
    if n == 0 {
        DEFAULT_FOG_SIZE
    } else {
        n
    }
}

pub fn encode_fog(cells: &[u8]) -> String {
    let mut bytes = vec![0u8; cells.len().div_ceil(8)];
    for (i, cell) in cells.iter().enumerate() {
        if *cell != 0 {
            bytes[i >> 3] |= 1 << (i & 7);
        }
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode_fog(encoded: &str, size: u32) -> Vec<u8> {
    let mut cells = create_fog(size, 0);
    if encoded.trim().is_empty() {
        return cells;
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
        return cells;
    };
    for i in 0..cells.len() {
        if let Some(bit) = bytes.get(i >> 3) {
            if bit & (1 << (i & 7)) != 0 {
                cells[i] = 1;
            }
        }
    }
    cells
}

/// Decoded fog used to decide what player-facing views may reveal.
#[derive(Debug, Clone)]
pub struct FogMask {
    cells: Vec<u8>,
    size: u32,
    any: bool,
}

impl FogMask {
    pub fn new(encoded: &str, size: u32) -> Self {
        let size = size.clamp(8, 256);
        let mut cells = decode_fog(encoded, size);
        if !encoded.trim().is_empty() {
            let valid = base64::engine::general_purpose::STANDARD
                .decode(encoded.trim())
                .is_ok_and(|bytes| bytes.len() >= cells.len().div_ceil(8));
            if !valid {
                // Unreadable fog must not reveal the map to players.
                cells.fill(1);
            }
        }
        let any = cells.iter().any(|cell| *cell != 0);
        Self { cells, size, any }
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn any(&self) -> bool {
        self.any
    }

    pub fn cell(&self, x: u32, y: u32) -> bool {
        self.cells
            .get((y * self.size + x) as usize)
            .copied()
            .unwrap_or(1)
            != 0
    }

    pub fn hidden(&self, x: f32, y: f32) -> bool {
        if !self.any() {
            return false;
        }
        if !x.is_finite() || !y.is_finite() {
            return true;
        }
        let index = |v: f32| ((v.clamp(0.0, 1.0) * self.size as f32) as u32).min(self.size - 1);
        self.cell(index(x), index(y))
    }
}

pub fn paint_fog_disk(cells: &mut [u8], x: f32, y: f32, radius: f32, value: u8) -> bool {
    let size = fog_size_of(cells) as i32;
    let cx = x * size as f32;
    let cy = y * size as f32;
    let r = (radius * size as f32).max(0.6);
    let r2 = r * r;
    let min_x = (cx - r).floor().max(0.0) as i32;
    let max_x = (cx + r).ceil().min((size - 1) as f32) as i32;
    let min_y = (cy - r).floor().max(0.0) as i32;
    let max_y = (cy + r).ceil().min((size - 1) as f32) as i32;
    let mut changed = false;
    for iy in min_y..=max_y {
        for ix in min_x..=max_x {
            let dx = ix as f32 + 0.5 - cx;
            let dy = iy as f32 + 0.5 - cy;
            if dx * dx + dy * dy <= r2 {
                let idx = (iy * size + ix) as usize;
                if cells[idx] != value {
                    cells[idx] = value;
                    changed = true;
                }
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_hides_covered_cells_and_boundaries() {
        let mut cells = create_fog(16, 0);
        cells[0] = 1;
        cells[255] = 1;
        let mask = FogMask::new(&encode_fog(&cells), 16);
        assert!(mask.hidden(0.0, 0.0));
        assert!(mask.hidden(1.0, 1.0));
        assert!(!mask.hidden(0.5, 0.5));
        assert!(mask.hidden(f32::NAN, 0.5));
        assert!(!FogMask::new("", 16).hidden(0.0, 0.0));
        assert!(FogMask::new("invalid!", 16).hidden(0.5, 0.5));
    }

    #[test]
    fn round_trip_fog() {
        let mut cells = create_fog(16, 0);
        cells[0] = 1;
        cells[17] = 1;
        let encoded = encode_fog(&cells);
        let decoded = decode_fog(&encoded, 16);
        assert_eq!(decoded[0], 1);
        assert_eq!(decoded[17], 1);
        assert_eq!(decoded[1], 0);
    }
}
