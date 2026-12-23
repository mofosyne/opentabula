//! 800x480 at 1 bit per pixel: row-major, MSB leftmost, 1 = white.

pub const WIDTH: i32 = 800;
pub const HEIGHT: i32 = 480;
pub const BYTES: usize = (WIDTH / 8 * HEIGHT) as usize;

pub struct Frame(pub Vec<u8>);

impl Frame {
    pub fn white() -> Self {
        Frame(vec![0xFF; BYTES])
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, white: bool) {
        for row in y.max(0)..y.saturating_add(h).min(HEIGHT) {
            for column in x.max(0)..x.saturating_add(w).min(WIDTH) {
                let byte = &mut self.0[(row * (WIDTH / 8) + column / 8) as usize];
                let bit = 0x80u8 >> (column % 8);
                if white {
                    *byte |= bit;
                } else {
                    *byte &= !bit;
                }
            }
        }
    }

    pub fn black_pixels(&self) -> u32 {
        self.0.iter().map(|b| b.count_zeros()).sum()
    }
}
