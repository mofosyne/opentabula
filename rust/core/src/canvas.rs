//! 800x480 drawing, shared by the firmware and the PC renderer.
//! Frame format: row-major, MSB leftmost, 1 = white. All drawing is clipped, and
//! coordinates are limited so that no input can overflow or loop for long.
//!
//! Grey (docs/grey.md): a canvas may also have a tone plane, of the same format. A pixel's
//! level is its bit in the frame and its bit in the tone plane: white 1 1, light grey 1 0,
//! dark grey 0 1, black 0 0. The frame alone is then the picture in black and white, light
//! grey as white and dark grey as black; without a tone plane that is all that is drawn.

use crate::font::{Font, Glyph};

pub const WIDTH: i32 = 800;
pub const HEIGHT: i32 = 480;
pub const FRAME_BYTES: usize = (WIDTH / 8 * HEIGHT) as usize;

/// Far off screen, small enough that loops stay short.
const LIMIT: i32 = 4000;
const ELLIPSIS: u32 = 0x2026;
const MAX_POINTS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Black,
    White,
    /// Light grey: white in the frame, black in the tone plane.
    Light,
    /// Dark grey: black in the frame, white in the tone plane.
    Dark,
}
pub use Color::{Black, Dark, Light, White};

impl Color {
    /// The pixel's bit in the frame, then in the tone plane.
    fn bits(self) -> (bool, bool) {
        match self {
            White => (true, true),
            Light => (true, false),
            Dark => (false, true),
            Black => (false, false),
        }
    }
}

/// Whether a tone plane holds any grey: it differs from its frame somewhere.
pub fn has_grey(frame: &[u8], tone: &[u8]) -> bool {
    frame != tone
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn limit(v: i32) -> i32 {
    v.clamp(-LIMIT, LIMIT)
}

fn glyph_or_fallback(font: &Font, c: char) -> Option<&'static Glyph> {
    font.glyph(c as u32).or_else(|| font.glyph('?' as u32))
}

pub fn text_width(font: &Font, text: &str) -> i32 {
    text.chars()
        .filter_map(|c| glyph_or_fallback(font, c))
        .fold(0i32, |width, g| width.saturating_add(i32::from(g.advance)))
}

pub struct Canvas<'a> {
    frame: &'a mut [u8],
    tone: Option<&'a mut [u8]>,
}

fn set_bit(byte: &mut u8, mask: u8, on: bool) {
    if on {
        *byte |= mask;
    } else {
        *byte &= !mask;
    }
}

fn fill_byte(on: bool) -> u8 {
    if on {
        0xFF
    } else {
        0
    }
}

impl<'a> Canvas<'a> {
    /// `frame` must hold exactly one screen. Grey draws as white (light) or black (dark).
    pub fn new(frame: &'a mut [u8]) -> Self {
        assert_eq!(frame.len(), FRAME_BYTES, "a frame is {FRAME_BYTES} bytes");
        Canvas { frame, tone: None }
    }

    /// `planes` holds one screen, or two: the frame, then its tone plane.
    pub fn planes(planes: &'a mut [u8]) -> Self {
        if planes.len() == 2 * FRAME_BYTES {
            let (frame, tone) = planes.split_at_mut(FRAME_BYTES);
            Canvas::with_tone(frame, tone)
        } else {
            Canvas::new(planes)
        }
    }

    /// With a tone plane for grey, the same size as the frame.
    pub fn with_tone(frame: &'a mut [u8], tone: &'a mut [u8]) -> Self {
        assert_eq!(frame.len(), FRAME_BYTES, "a frame is {FRAME_BYTES} bytes");
        assert_eq!(tone.len(), FRAME_BYTES, "a tone plane is {FRAME_BYTES} bytes");
        Canvas { frame, tone: Some(tone) }
    }

    fn pixel(&mut self, x: i32, y: i32, color: Color) {
        if !(0..WIDTH).contains(&x) || !(0..HEIGHT).contains(&y) {
            return;
        }
        let at = (y * (WIDTH / 8) + x / 8) as usize;
        let mask = 0x80u8 >> (x % 8);
        let (frame, tone) = color.bits();
        set_bit(&mut self.frame[at], mask, frame);
        if let Some(plane) = self.tone.as_deref_mut() {
            set_bit(&mut plane[at], mask, tone);
        }
    }

    /// Pixels x0 up to but not including x1 of row y.
    fn span(&mut self, x0: i32, x1: i32, y: i32, color: Color) {
        if !(0..HEIGHT).contains(&y) {
            return;
        }
        let (mut x0, x1) = (x0.clamp(0, WIDTH), x1.clamp(0, WIDTH));
        while x0 < x1 && x0 % 8 != 0 {
            self.pixel(x0, y, color);
            x0 += 1;
        }
        if x1 - x0 >= 8 {
            let bytes = (x1 - x0) / 8;
            let from = (y * (WIDTH / 8) + x0 / 8) as usize;
            let (frame, tone) = color.bits();
            self.frame[from..from + bytes as usize].fill(fill_byte(frame));
            if let Some(plane) = self.tone.as_deref_mut() {
                plane[from..from + bytes as usize].fill(fill_byte(tone));
            }
            x0 += bytes * 8;
        }
        for x in x0..x1 {
            self.pixel(x, y, color);
        }
    }

    pub fn clear(&mut self, color: Color) {
        let (frame, tone) = color.bits();
        self.frame.fill(fill_byte(frame));
        if let Some(plane) = self.tone.as_deref_mut() {
            plane.fill(fill_byte(tone));
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        let (x, y, w, h) = (limit(x), limit(y), limit(w), limit(h));
        if w <= 0 || h <= 0 {
            return;
        }
        for row in y.clamp(0, HEIGHT)..(y + h).clamp(0, HEIGHT) {
            self.span(x, x + w, row, color);
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Color) {
        let (x, y, w, h) = (limit(x), limit(y), limit(w), limit(h));
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    /// Width 1 to 32.
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, color: Color) {
        let (mut x, mut y, x1, y1) = (limit(x0), limit(y0), limit(x1), limit(y1));
        let width = width.clamp(1, 32);
        let (dx, dy) = ((x1 - x).abs(), -(y1 - y).abs());
        let (sx, sy) = (if x < x1 { 1 } else { -1 }, if y < y1 { 1 } else { -1 });
        let mut error = dx + dy;
        loop {
            if width == 1 {
                self.pixel(x, y, color);
            } else {
                self.fill_rect(x - width / 2, y - width / 2, width, width, color);
            }
            if x == x1 && y == y1 {
                break;
            }
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                x += sx;
            }
            if doubled <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: Color) {
        let (cx, cy, r) = (limit(cx), limit(cy), limit(r));
        if r < 0 {
            return;
        }
        for y in (cy - r).clamp(0, HEIGHT)..(cy + r + 1).clamp(0, HEIGHT) {
            let dy = (y - cy) as f32;
            let w = (r as f32 * r as f32 - dy * dy).sqrt() as i32;
            self.span(cx - w, cx + w + 1, y, color);
        }
    }

    pub fn circle(&mut self, cx: i32, cy: i32, r: i32, color: Color) {
        let (cx, cy, r) = (limit(cx), limit(cy), limit(r));
        if r < 0 {
            return;
        }
        let (mut x, mut y, mut error) = (r, 0, 1 - r);
        while x >= y {
            for (px, py) in [(x, y), (y, x), (-y, x), (-x, y), (-x, -y), (-y, -x), (y, -x), (x, -y)] {
                self.pixel(cx + px, cy + py, color);
            }
            y += 1;
            if error < 0 {
                error += 2 * y + 1;
            } else {
                x -= 1;
                error += 2 * (y - x) + 1;
            }
        }
    }

    /// Even-odd scanline fill, sampled at pixel centres. 3 to 32 points.
    pub fn fill_polygon(&mut self, points: &[(i32, i32)], color: Color) {
        let n = points.len();
        if !(3..=MAX_POINTS).contains(&n) {
            return;
        }
        for y in 0..HEIGHT {
            let sample = y as f32 + 0.5;
            let mut crossings = [0f32; MAX_POINTS];
            let mut count = 0;
            let mut previous = n - 1;
            for i in 0..n {
                let (xi, yi) = (limit(points[i].0), limit(points[i].1));
                let (xj, yj) = (limit(points[previous].0), limit(points[previous].1));
                previous = i;
                if (yi as f32 <= sample) == (yj as f32 <= sample) {
                    continue;
                }
                let x = xi as f32 + (sample - yi as f32) * (xj - xi) as f32 / (yj - yi) as f32;
                let mut k = count;
                count += 1;
                while k > 0 && crossings[k - 1] > x {
                    crossings[k] = crossings[k - 1];
                    k -= 1;
                }
                crossings[k] = x;
            }
            for pair in crossings[..count].as_chunks::<2>().0 {
                self.span((pair[0] - 0.5).ceil() as i32, (pair[1] - 0.5).ceil() as i32, y, color);
            }
        }
    }

    fn glyph(&mut self, font: &Font, glyph: &Glyph, x: i32, y: i32, color: Color) {
        let bits = &font.bits[glyph.offset as usize..];
        let stride = usize::from(glyph.width).div_ceil(8);
        for row in 0..usize::from(glyph.height) {
            for column in 0..usize::from(glyph.width) {
                if bits[row * stride + column / 8] & (0x80 >> (column % 8)) != 0 {
                    self.pixel(
                        x + i32::from(glyph.x_offset) + column as i32,
                        y + i32::from(glyph.y_offset) + row as i32,
                        color,
                    );
                }
            }
        }
    }

    /// Draws text with (x, y) at the top of the line, anchored by `align`.
    /// `max_width` above 0 cuts the text with an ellipsis. Returns the width drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, font: &Font, x: i32, y: i32, text: &str, color: Color, align: Align, max_width: i32) -> i32 {
        let (mut x, y) = (limit(x), limit(y));
        let mut width = text_width(font, text);
        let mut shown = text;
        let mut tail = None;
        if max_width > 0 && width > max_width {
            tail = font.glyph(ELLIPSIS);
            let room = max_width - tail.map_or(0, |g| i32::from(g.advance));
            width = 0;
            let mut end = 0;
            for (at, c) in text.char_indices() {
                let advance = glyph_or_fallback(font, c).map_or(0, |g| i32::from(g.advance));
                if width + advance > room {
                    break;
                }
                width += advance;
                end = at + c.len_utf8();
            }
            shown = &text[..end];
            width += tail.map_or(0, |g| i32::from(g.advance));
        }
        match align {
            Align::Left => {}
            Align::Center => x = x.saturating_sub(width / 2),
            Align::Right => x = x.saturating_sub(width),
        }
        for g in shown.chars().filter_map(|c| glyph_or_fallback(font, c)) {
            if x >= WIDTH {
                break;
            }
            self.glyph(font, g, x, y, color);
            x += i32::from(g.advance);
        }
        if let Some(g) = tail {
            // `x` may be far off screen for a very long cut text.
            self.glyph(font, g, x.min(LIMIT * 4), y, color);
        }
        width
    }
}
