//! The frame as a PNG, so a browser or a tool can see what is on the panel.

use crate::canvas::{FRAME_BYTES, HEIGHT, WIDTH};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// 800x480, 1-bit greyscale, stored uncompressed (about 48 KB). `frame` must
/// hold one screen.
pub fn encode_png(frame: &[u8]) -> Vec<u8> {
    encode_region(frame, 0, 0, WIDTH as u32, HEIGHT as u32)
}

/// A box of the screen as a PNG, in the same format: `x` and `width` in pixels, both multiples of
/// 8 so each row is whole bytes, inside the 800x480 screen. `frame` must hold one screen.
pub fn encode_region(frame: &[u8], x: u32, y: u32, width: u32, height: u32) -> Vec<u8> {
    assert_eq!(frame.len(), FRAME_BYTES);
    assert!(x.is_multiple_of(8) && width.is_multiple_of(8) && width > 0 && height > 0, "a region is whole bytes wide");
    assert!(x + width <= WIDTH as u32 && y + height <= HEIGHT as u32, "a region is inside the screen");
    // Each scanline is a filter byte (0: none) followed by the frame's own bytes;
    // 1 = white in both.
    let row = (WIDTH / 8) as usize;
    let (first, bytes) = ((x / 8) as usize, (width / 8) as usize);
    let mut raw = Vec::with_capacity((bytes + 1) * height as usize);
    for line in frame.chunks_exact(row).skip(y as usize).take(height as usize) {
        raw.push(0);
        raw.extend(&line[first..first + bytes]);
    }

    // A zlib stream of stored blocks.
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(0xFFFF).count();
    for (i, block) in raw.chunks(0xFFFF).enumerate() {
        let n = block.len() as u16;
        zlib.push(u8::from(i + 1 == blocks)); // last block?
        zlib.extend(n.to_le_bytes());
        zlib.extend((!n).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32); // Adler-32
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend((b << 16 | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([1, 0, 0, 0, 0]); // 1 bit, greyscale, default methods

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}
