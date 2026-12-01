//! QR codes (ISO/IEC 18004), byte mode, versions 1 to 40. Written from the
//! standard's rules as Project Nayuki's reference code describes them; no code
//! copied. Checked in the tests against another encoder and a decoder.

use crate::pages::QrCode;

/// How much damage the code survives: about 7, 15, 25 or 30 % of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ecc {
    Low,
    Medium,
    Quartile,
    High,
}

impl Ecc {
    fn index(self) -> usize {
        self as usize
    }

    /// The two bits written in the format information.
    fn format_bits(self) -> u32 {
        match self {
            Ecc::Low => 1,
            Ecc::Medium => 0,
            Ecc::Quartile => 3,
            Ecc::High => 2,
        }
    }
}

// Per version (index 0 unused) and level: error correction codewords in each
// block, and the number of blocks. From the standard's table 9.
const ECC_PER_BLOCK: [[u8; 41]; 4] = [
    [
        0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];
const BLOCKS: [[u8; 41]; 4] = [
    [
        0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18,
        19, 19, 20, 21, 22, 24, 25,
    ],
    [
        0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29,
        31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40,
        43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45,
        48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

/// Modules that carry data or error correction in a version.
fn raw_modules(version: usize) -> usize {
    let v = version;
    let mut result = (16 * v + 128) * v + 64;
    if v >= 2 {
        let align = v / 7 + 2;
        result -= (25 * align - 10) * align - 55;
        if v >= 7 {
            result -= 36;
        }
    }
    result
}

fn data_codewords(version: usize, ecc: Ecc) -> usize {
    let e = ecc.index();
    raw_modules(version) / 8 - ECC_PER_BLOCK[e][version] as usize * BLOCKS[e][version] as usize
}

/// Bits a byte-mode segment of `len` bytes takes.
fn segment_bits(version: usize, len: usize) -> usize {
    4 + if version <= 9 { 8 } else { 16 } + 8 * len
}

/// The most bytes that fit at this level, in the largest version.
pub fn capacity(ecc: Ecc) -> usize {
    (data_codewords(40, ecc) * 8 - 4 - 16) / 8
}

// ---------------------------------------------------------------- error correction

fn gf_multiply(x: u8, y: u8) -> u8 {
    let mut z: u32 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((y as u32 >> i) & 1) * x as u32;
    }
    z as u8
}

fn rs_divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_multiply(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_multiply(root, 0x02);
    }
    result
}

fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ result.remove(0);
        result.push(0);
        for (x, &y) in result.iter_mut().zip(divisor) {
            *x ^= gf_multiply(y, factor);
        }
    }
    result
}

/// Splits the data into blocks, adds each block's error correction and
/// interleaves them.
fn add_error_correction(data: &[u8], version: usize, ecc: Ecc) -> Vec<u8> {
    let e = ecc.index();
    let blocks = BLOCKS[e][version] as usize;
    let ecc_len = ECC_PER_BLOCK[e][version] as usize;
    let raw = raw_modules(version) / 8;
    let short_blocks = blocks - raw % blocks;
    let short_len = raw / blocks;
    let divisor = rs_divisor(ecc_len);
    let mut all: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    let mut at = 0;
    for i in 0..blocks {
        let len = short_len - ecc_len + usize::from(i >= short_blocks);
        let mut block = data[at..at + len].to_vec();
        at += len;
        let check = rs_remainder(&block, &divisor);
        if i < short_blocks {
            block.push(0); // a placeholder, skipped when interleaving
        }
        block.extend_from_slice(&check);
        all.push(block);
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..all[0].len() {
        for (j, block) in all.iter().enumerate() {
            if i != short_len - ecc_len || j >= short_blocks {
                out.push(block[i]);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the grid

struct Grid {
    size: usize,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Grid {
    fn get(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn set_function(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.function[y * self.size + x] = true;
    }

    fn alignment_positions(version: usize) -> Vec<usize> {
        if version == 1 {
            return Vec::new();
        }
        let size = version * 4 + 17;
        let count = version / 7 + 2;
        let step = (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
        let mut result: Vec<usize> = (0..count - 1).map(|i| size - 7 - i * step).collect();
        result.push(6);
        result.reverse();
        result
    }

    fn finder(&mut self, cx: usize, cy: usize) {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                if (0..self.size as i32).contains(&x) && (0..self.size as i32).contains(&y) {
                    let distance = dx.abs().max(dy.abs());
                    self.set_function(x as usize, y as usize, distance != 2 && distance != 4);
                }
            }
        }
    }

    fn alignment(&mut self, cx: usize, cy: usize) {
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let dark = dx.abs().max(dy.abs()) != 1;
                self.set_function((cx as i32 + dx) as usize, (cy as i32 + dy) as usize, dark);
            }
        }
    }

    fn format(&mut self, ecc: Ecc, mask: u8) {
        let data = ecc.format_bits() << 3 | mask as u32;
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = (data << 10 | rem) ^ 0x5412;
        let bit = |i: u32| (bits >> i) & 1 != 0;
        let size = self.size;
        for i in 0..=5 {
            self.set_function(8, i, bit(i as u32));
        }
        self.set_function(8, 7, bit(6));
        self.set_function(8, 8, bit(7));
        self.set_function(7, 8, bit(8));
        for i in 9..15 {
            self.set_function(14 - i, 8, bit(i as u32));
        }
        for i in 0..8 {
            self.set_function(size - 1 - i, 8, bit(i as u32));
        }
        for i in 8..15 {
            self.set_function(8, size - 15 + i, bit(i as u32));
        }
        self.set_function(8, size - 8, true); // always dark
    }

    fn version_info(&mut self, version: usize) {
        if version < 7 {
            return;
        }
        let mut rem = version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = (version as u32) << 12 | rem;
        for i in 0..18 {
            let dark = (bits >> i) & 1 != 0;
            let a = self.size - 11 + i % 3;
            let b = i / 3;
            self.set_function(a, b, dark);
            self.set_function(b, a, dark);
        }
    }

    fn new(version: usize, ecc: Ecc) -> Grid {
        let size = version * 4 + 17;
        let mut grid = Grid { size, dark: vec![false; size * size], function: vec![false; size * size] };
        for i in 0..size {
            grid.set_function(6, i, i % 2 == 0);
            grid.set_function(i, 6, i % 2 == 0);
        }
        grid.finder(3, 3);
        grid.finder(size - 4, 3);
        grid.finder(3, size - 4);
        let positions = Grid::alignment_positions(version);
        let last = positions.len().saturating_sub(1);
        for (i, &x) in positions.iter().enumerate() {
            for (j, &y) in positions.iter().enumerate() {
                let corner = (i == 0 && (j == 0 || j == last)) || (i == last && j == 0);
                if !corner {
                    grid.alignment(x, y);
                }
            }
        }
        grid.format(ecc, 0); // reserves the area; written again with the mask
        grid.version_info(version);
        grid
    }

    /// Fills the non-function modules in the zigzag order.
    fn place(&mut self, codewords: &[u8]) {
        let size = self.size as i32;
        let total = codewords.len() * 8;
        let mut i = 0;
        let mut right = size - 1;
        while right >= 1 {
            if right == 6 {
                right = 5; // skip the vertical timing line
            }
            for vertical in 0..size {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vertical } else { vertical } as usize;
                    if !self.function[y * self.size + x] && i < total {
                        self.dark[y * self.size + x] = (codewords[i >> 3] >> (7 - (i & 7))) & 1 != 0;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    /// Masks are their own inverse: applying one twice undoes it.
    fn apply_mask(&mut self, mask: u8) {
        for y in 0..self.size {
            for x in 0..self.size {
                let invert = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let at = y * self.size + x;
                if invert && !self.function[at] {
                    self.dark[at] = !self.dark[at];
                }
            }
        }
    }

    // ------------------------------------------------------------ penalty

    fn add_history(&self, mut run: usize, history: &mut [usize; 7]) {
        if history[0] == 0 {
            run += self.size; // the light border before the first run
        }
        history.copy_within(0..6, 1);
        history[0] = run;
    }

    /// Light-dark-light-dark-light runs in 1:1:3:1:1 with 4 light on one side.
    fn count_finder_like(history: &[usize; 7]) -> usize {
        let n = history[1];
        let core = n > 0 && history[2] == n && history[3] == n * 3 && history[4] == n && history[5] == n;
        usize::from(core && history[0] >= n * 4 && history[6] >= n)
            + usize::from(core && history[6] >= n * 4 && history[0] >= n)
    }

    fn finish_line(&self, dark: bool, mut run: usize, history: &mut [usize; 7]) -> usize {
        if dark {
            self.add_history(run, history);
            run = 0;
        }
        run += self.size; // the light border after the last run
        self.add_history(run, history);
        Grid::count_finder_like(history)
    }

    fn penalty(&self) -> usize {
        const N1: usize = 3;
        const N2: usize = 3;
        const N3: usize = 40;
        const N4: usize = 10;
        let size = self.size;
        let mut result = 0;
        for rows in [true, false] {
            for a in 0..size {
                let mut color = false;
                let mut run = 0;
                let mut history = [0usize; 7];
                for b in 0..size {
                    let dark = if rows { self.get(b, a) } else { self.get(a, b) };
                    if dark == color {
                        run += 1;
                        if run == 5 {
                            result += N1;
                        } else if run > 5 {
                            result += 1;
                        }
                    } else {
                        self.add_history(run, &mut history);
                        if !color {
                            result += Grid::count_finder_like(&history) * N3;
                        }
                        color = dark;
                        run = 1;
                    }
                }
                result += self.finish_line(color, run, &mut history) * N3;
            }
        }
        for y in 0..size - 1 {
            for x in 0..size - 1 {
                let c = self.get(x, y);
                if c == self.get(x + 1, y) && c == self.get(x, y + 1) && c == self.get(x + 1, y + 1) {
                    result += N2;
                }
            }
        }
        let dark = self.dark.iter().filter(|&&d| d).count() as i64;
        let total = (size * size) as i64;
        let k = ((dark * 20 - total * 10).abs() + total - 1) / total - 1;
        result + k as usize * N4
    }
}

/// `data` as a QR code at level `ecc`, in the smallest version that fits it,
/// with the mask that scores best. `None` when it is too long.
pub fn encode(data: &[u8], ecc: Ecc) -> Option<QrCode> {
    encode_with(data, ecc, None, None)
}

/// As `encode`, with the version (1 to 40) and mask (0 to 7) given, for tests.
pub fn encode_with(data: &[u8], ecc: Ecc, version: Option<u8>, mask: Option<u8>) -> Option<QrCode> {
    let fits = |v: usize| segment_bits(v, data.len()) <= data_codewords(v, ecc) * 8;
    let version = match version {
        Some(v) if (1..=40).contains(&v) && fits(v as usize) => v as usize,
        Some(_) => return None,
        None => (1..=40).find(|&v| fits(v))?,
    };
    if mask.is_some_and(|m| m > 7) {
        return None;
    }

    // The bit stream: mode, count, bytes, terminator, padding.
    let capacity = data_codewords(version, ecc) * 8;
    let mut bits: Vec<bool> = Vec::with_capacity(capacity);
    fn push(bits: &mut Vec<bool>, value: u32, count: usize) {
        for i in (0..count).rev() {
            bits.push((value >> i) & 1 != 0);
        }
    }
    push(&mut bits, 0b0100, 4);
    push(&mut bits, data.len() as u32, if version <= 9 { 8 } else { 16 });
    for &b in data {
        push(&mut bits, b as u32, 8);
    }
    let terminator = (capacity - bits.len()).min(4);
    push(&mut bits, 0, terminator);
    let to_byte = (8 - bits.len() % 8) % 8;
    push(&mut bits, 0, to_byte);
    for pad in [0xEC, 0x11].iter().cycle() {
        if bits.len() >= capacity {
            break;
        }
        push(&mut bits, *pad, 8);
    }
    let codewords: Vec<u8> =
        bits.chunks(8).map(|byte| byte.iter().fold(0u8, |acc, &bit| acc << 1 | u8::from(bit))).collect();

    let mut grid = Grid::new(version, ecc);
    grid.place(&add_error_correction(&codewords, version, ecc));
    let mask = mask.unwrap_or_else(|| {
        (0..8u8)
            .min_by_key(|&m| {
                grid.apply_mask(m);
                grid.format(ecc, m);
                let score = grid.penalty();
                grid.apply_mask(m);
                score
            })
            .unwrap_or(0)
    });
    grid.apply_mask(mask);
    grid.format(ecc, mask);
    Some(QrCode { size: grid.size, modules: grid.dark })
}
