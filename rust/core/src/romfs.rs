//! MicroPython's ROMFS image format, with OpenTabula's extension, for packages
//! (docs/romfs-extension.md). The base format is read from MicroPython's `extmod/vfs_rom.c`
//! (an image is nested records: kind and length as variable-length integers, then a payload;
//! records of an unknown kind are skipped). This reads and writes a strict profile of it: only
//! the record kinds listed below, canonical sizes, names and limits as for ZIP packages, and the
//! hash record this project adds. It runs on bytes from the network, so every offset and length
//! is checked before use. Checked against MicroPython 1.29.0 on a PC (its `VfsRom` and
//! `mpremote romfs build`), not on a MicroPython board.

use std::collections::HashSet;

use crate::sha256::sha256;
use crate::zip::{safe_name, Entry, MAX_FILE, MAX_FILES, MAX_TOTAL};

/// The kind of the record that is a whole ROMFS; its encoding is the image's magic bytes.
pub const KIND_ROMFS: u32 = 0x14_a6b1;
pub const KIND_PADDING: u32 = 1;
pub const KIND_DATA: u32 = 2;
pub const KIND_INDIRECT: u32 = 3;
pub const KIND_DIRECTORY: u32 = 4;
pub const KIND_FILE: u32 = 5;
/// OpenTabula's file-hash record, inside a file record. Provisional number ("OT" and 1):
/// stock readers skip it as an unknown kind.
pub const KIND_FILE_HASH: u32 = 0x4F_5401;
/// The hash algorithm numbers of that record.
pub const HASH_SHA256: u32 = 1;

const MAX_DEPTH: usize = 4;
const MAX_PADDING: usize = 64;
const MAX_PADDINGS: usize = 256;

/// The first bytes of an image.
pub const MAGIC: [u8; 3] = [0xD2, 0xCD, 0x31];

pub fn is_romfs(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

/// A variable-length unsigned integer: 7 bits at a time, most significant first, the top bit
/// set on every byte but the last. Leading `0x80` bytes are padding and are allowed (up to 5
/// bytes in all); the value must fit 32 bits.
fn read_varuint(b: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut value: u64 = 0;
    for _ in 0..5 {
        let byte = *b.get(*at).ok_or("a cut-off record")?;
        *at += 1;
        value = (value << 7) | u64::from(byte & 0x7F);
        if value > u64::from(u32::MAX) {
            return Err("a number is too large".into());
        }
        if byte & 0x80 == 0 {
            return Ok(value as u32);
        }
    }
    Err("a number is too long".into())
}

/// `n` as a varuint, left-padded with `0x80` to at least `width` bytes.
fn varuint(n: u32, width: usize) -> Vec<u8> {
    let mut groups = vec![(n & 0x7F) as u8];
    let mut rest = n >> 7;
    while rest > 0 {
        groups.push((rest & 0x7F) as u8 | 0x80);
        rest >>= 7;
    }
    while groups.len() < width {
        groups.push(0x80);
    }
    groups.reverse();
    groups
}

/// One record as written: kind, length and payload. Each is made an even number of bytes by
/// padding the length. The format asks that only of the whole image; MicroPython's writer does
/// not do it inside.
fn record(kind: u32, payload: &[u8]) -> Vec<u8> {
    let k = varuint(kind, 0);
    let mut l = varuint(payload.len() as u32, 0);
    if (k.len() + l.len() + payload.len()) & 1 == 1 {
        l = varuint(payload.len() as u32, l.len() + 1);
    }
    let mut out = k;
    out.extend_from_slice(&l);
    out.extend_from_slice(payload);
    out
}

/// A record read: its kind, where its payload is, and where it ends.
struct Rec {
    kind: u32,
    payload: usize,
    end: usize,
}

fn read_record(b: &[u8], at: usize, limit: usize) -> Result<Rec, String> {
    let mut p = at;
    let kind = read_varuint(b, &mut p)?;
    let length = read_varuint(b, &mut p)? as usize;
    let end = p.checked_add(length).ok_or("a record is too long")?;
    if end > limit || end > b.len() {
        return Err("a record runs past the end of its parent".into());
    }
    Ok(Rec { kind, payload: p, end })
}

struct Walk<'a> {
    b: &'a [u8],
    out: Vec<Entry<'a>>,
    names: HashSet<String>,
    total: usize,
    paddings: usize,
}

impl<'a> Walk<'a> {
    fn name(&self, at: &mut usize, end: usize) -> Result<&'a str, String> {
        let len = read_varuint(self.b, at)? as usize;
        let stop = at.checked_add(len).filter(|&s| s <= end).ok_or("a name runs past its record")?;
        let raw = &self.b[*at..stop];
        *at = stop;
        std::str::from_utf8(raw).map_err(|_| "a file name that is not UTF-8".to_string())
    }

    fn padding(&mut self, rec: &Rec) -> Result<(), String> {
        self.paddings += 1;
        if rec.end - rec.payload > MAX_PADDING || self.paddings > MAX_PADDINGS {
            return Err("too much padding".into());
        }
        Ok(())
    }

    /// The records between `start` and `end`: directories and files, and padding.
    fn entries(&mut self, start: usize, end: usize, prefix: &str, depth: usize) -> Result<(), String> {
        let mut at = start;
        while at < end {
            let rec = read_record(self.b, at, end)?;
            match rec.kind {
                KIND_PADDING => self.padding(&rec)?,
                KIND_DIRECTORY => {
                    if depth >= MAX_DEPTH {
                        return Err("folders are nested too deeply".into());
                    }
                    let mut p = rec.payload;
                    let name = self.name(&mut p, rec.end)?;
                    if name.contains('/') || !safe_name(name) {
                        return Err(format!("the folder name {name:?} is not allowed"));
                    }
                    self.entries(p, rec.end, &format!("{prefix}{name}/"), depth + 1)?;
                }
                KIND_FILE => self.file(&rec, prefix)?,
                0 => return Err("a record of kind 0 (corruption)".into()),
                KIND_DATA | KIND_INDIRECT => return Err("file data outside a file".into()),
                other => return Err(format!("the record kind {other} is not allowed in a package")),
            }
            at = rec.end;
        }
        Ok(())
    }

    fn file(&mut self, rec: &Rec, prefix: &str) -> Result<(), String> {
        let mut p = rec.payload;
        let name = self.name(&mut p, rec.end)?;
        let full = format!("{prefix}{name}");
        if name.contains('/') || !safe_name(&full) {
            return Err(format!("the file name {full:?} is not allowed"));
        }
        if !self.names.insert(full.to_ascii_lowercase()) {
            return Err(format!("{full} is in the image twice"));
        }
        let (mut data, mut hash): (Option<&'a [u8]>, Option<&'a [u8]>) = (None, None);
        let mut at = p;
        while at < rec.end {
            let child = read_record(self.b, at, rec.end)?;
            let payload = &self.b[child.payload..child.end];
            match child.kind {
                KIND_PADDING => self.padding(&child)?,
                KIND_DATA if data.is_none() => data = Some(payload),
                KIND_FILE_HASH if hash.is_none() => hash = Some(payload),
                KIND_DATA | KIND_FILE_HASH => return Err(format!("{full}: the same record twice")),
                KIND_INDIRECT => return Err(format!("{full}: indirect data is not allowed in a package")),
                other => return Err(format!("{full}: the record kind {other} is not allowed in a package")),
            }
            at = child.end;
        }
        let data = data.ok_or(format!("{full} has no data"))?;
        if data.len() > MAX_FILE {
            return Err(format!("{full} is over {} KB", MAX_FILE / 1024));
        }
        self.total += data.len();
        if self.total > MAX_TOTAL {
            return Err(format!("the files are over {} KB together", MAX_TOTAL / 1024));
        }
        if self.out.len() >= MAX_FILES {
            return Err(format!("a package has 1 to {MAX_FILES} files"));
        }
        if let Some(h) = hash {
            let mut q = 0;
            let algorithm = read_varuint(h, &mut q)?;
            if algorithm != HASH_SHA256 || h.len() != q + 32 {
                return Err(format!("{full}: a hash record that is not SHA-256"));
            }
            if h[q..] != sha256(data) {
                return Err(format!("{full}: the hash does not match"));
            }
        }
        self.out.push(Entry { name: full, data });
        Ok(())
    }
}

/// The files of an image in this profile, in the order written. An `Err` says why it is refused.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    if !is_romfs(bytes) {
        return Err("not a ROMFS image".into());
    }
    let top = read_record(bytes, 0, bytes.len())?;
    if top.kind != KIND_ROMFS {
        return Err("not a ROMFS image".into());
    }
    if top.end != bytes.len() {
        return Err("there is more after the image".into());
    }
    // The format asks this of the image only; records inside may be any length.
    if !bytes.len().is_multiple_of(2) {
        return Err("the image is not an even number of bytes".into());
    }
    let mut walk = Walk { b: bytes, out: Vec::new(), names: HashSet::new(), total: 0, paddings: 0 };
    walk.entries(top.payload, top.end, "", 0)?;
    if walk.out.is_empty() {
        return Err(format!("a package has 1 to {MAX_FILES} files"));
    }
    Ok(walk.out)
}

#[derive(Default)]
struct Dir<'a> {
    files: Vec<(&'a str, &'a [u8])>,
    dirs: Vec<(&'a str, Dir<'a>)>,
}

fn encode_dir(dir: &Dir, hashes: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in &dir.files {
        let mut payload = varuint(name.len() as u32, 0);
        payload.extend_from_slice(name.as_bytes());
        if hashes {
            let mut h = varuint(HASH_SHA256, 0);
            h.extend_from_slice(&sha256(data));
            payload.extend_from_slice(&record(KIND_FILE_HASH, &h));
        }
        payload.extend_from_slice(&record(KIND_DATA, data));
        out.extend_from_slice(&record(KIND_FILE, &payload));
    }
    for (name, sub) in &dir.dirs {
        let mut payload = varuint(name.len() as u32, 0);
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(&encode_dir(sub, hashes));
        out.extend_from_slice(&record(KIND_DIRECTORY, &payload));
    }
    out
}

/// An image of `files` (path and bytes), with a hash record on each file if `hashes`. The
/// same files always make the same bytes. The names and sizes must pass [`read`]'s checks;
/// `Err` says which does not.
pub fn write(files: &[(&str, &[u8])], hashes: bool) -> Result<Vec<u8>, String> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("a package has 1 to {MAX_FILES} files"));
    }
    let mut root = Dir::default();
    for (path, data) in files {
        if !safe_name(path) {
            return Err(format!("the file name {path:?} is not allowed"));
        }
        let mut dir = &mut root;
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                dir.files.push((part, data));
            } else {
                let at = match dir.dirs.iter().position(|(n, _)| *n == part) {
                    Some(i) => i,
                    None => {
                        dir.dirs.push((part, Dir::default()));
                        dir.dirs.len() - 1
                    }
                };
                dir = &mut dir.dirs[at].1;
            }
        }
    }
    let image = record(KIND_ROMFS, &encode_dir(&root, hashes));
    read(&image)?;
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<(&'static str, &'static [u8])> {
        vec![
            ("manifest.json", br#"{"id":"x"}"#),
            ("draw.lua", b"function render() end"),
            ("lib/a.lua", b"x"),
            ("lib/deep/b.txt", b""),
        ]
    }

    #[test]
    fn varuints_round_trip_and_may_be_padded() {
        for n in [0u32, 1, 127, 128, 300, 16_383, 16_384, 0x14_a6b1, 0x4F_5401, u32::MAX] {
            for width in [0, 1, 3, 5] {
                let bytes = varuint(n, width);
                let mut at = 0;
                assert_eq!(read_varuint(&bytes, &mut at), Ok(n), "{n} width {width}");
                assert_eq!(at, bytes.len());
            }
        }
        assert_eq!(varuint(KIND_ROMFS, 0), MAGIC, "the ROMFS kind is the magic");
        let mut at = 0;
        assert!(read_varuint(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01], &mut at).is_err(), "too long");
        assert!(read_varuint(&[0xFF, 0xFF, 0xFF, 0xFF, 0x7F], &mut 0).is_err(), "over 32 bits");
        assert!(read_varuint(&[0x81], &mut 0).is_err(), "cut off");
        assert!(read_varuint(&[], &mut 0).is_err());
    }

    #[test]
    fn writes_and_reads_back_the_same_files() {
        for hashes in [false, true] {
            let image = write(&sample(), hashes).unwrap();
            assert!(is_romfs(&image) && image.len() & 1 == 0);
            let entries = read(&image).unwrap();
            let mut got: Vec<(String, Vec<u8>)> = entries.iter().map(|e| (e.name.clone(), e.data.to_vec())).collect();
            got.sort();
            let mut want: Vec<(String, Vec<u8>)> = sample().iter().map(|(n, d)| (n.to_string(), d.to_vec())).collect();
            want.sort();
            assert_eq!(got, want, "hashes {hashes}");
            assert_eq!(write(&sample(), hashes).unwrap(), image, "the same files make the same bytes");
        }
        assert!(write(&sample(), true).unwrap().len() > write(&sample(), false).unwrap().len());
    }

    /// A reader that follows what MicroPython's does as far as it is known here: nested
    /// records, a file's data is its first data record, and any kind it does not know is skipped.
    fn stock_files(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        fn rec(b: &[u8], at: usize) -> (u32, usize, usize) {
            let mut p = at;
            let kind = read_varuint(b, &mut p).unwrap();
            let len = read_varuint(b, &mut p).unwrap() as usize;
            (kind, p, p + len)
        }
        fn walk(b: &[u8], mut at: usize, end: usize, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
            while at < end {
                let (kind, p, e) = rec(b, at);
                if kind == KIND_DIRECTORY || kind == KIND_FILE {
                    let mut q = p;
                    let n = read_varuint(b, &mut q).unwrap() as usize;
                    let name = format!("{prefix}{}", std::str::from_utf8(&b[q..q + n]).unwrap());
                    q += n;
                    if kind == KIND_DIRECTORY {
                        walk(b, q, e, &format!("{name}/"), out);
                    } else {
                        let mut c = q;
                        while c < e {
                            let (ck, cp, ce) = rec(b, c);
                            if ck == KIND_DATA {
                                out.push((name.clone(), b[cp..ce].to_vec()));
                                break;
                            }
                            c = ce;
                        }
                    }
                }
                at = e;
            }
        }
        let (kind, p, e) = rec(b, 0);
        assert_eq!(kind, KIND_ROMFS);
        let mut out = Vec::new();
        walk(b, p, e, "", &mut out);
        out.sort();
        out
    }

    #[test]
    fn a_stock_reader_skips_the_hash_records_and_sees_the_same_files() {
        let with = write(&sample(), true).unwrap();
        let without = write(&sample(), false).unwrap();
        assert_eq!(stock_files(&with), stock_files(&without));
        let mut want: Vec<(String, Vec<u8>)> = sample().iter().map(|(n, d)| (n.to_string(), d.to_vec())).collect();
        want.sort();
        assert_eq!(stock_files(&with), want);
    }

    /// A record built by hand, for the cases the writer would never make.
    fn rec_bytes(kind: u32, payload: &[u8]) -> Vec<u8> {
        record(kind, payload)
    }

    fn file_rec(name: &str, children: &[Vec<u8>]) -> Vec<u8> {
        let mut p = varuint(name.len() as u32, 0);
        p.extend_from_slice(name.as_bytes());
        for c in children {
            p.extend_from_slice(c);
        }
        rec_bytes(KIND_FILE, &p)
    }

    fn image(entries: &[Vec<u8>]) -> Vec<u8> {
        rec_bytes(KIND_ROMFS, &entries.concat())
    }

    #[test]
    fn refuses_what_it_should() {
        let data = |d: &[u8]| rec_bytes(KIND_DATA, d);
        let good = file_rec("a.lua", &[data(b"x")]);
        assert!(read(&image(std::slice::from_ref(&good))).is_ok());
        let wrong_hash = {
            let mut h = varuint(HASH_SHA256, 0);
            h.extend_from_slice(&[0u8; 32]);
            rec_bytes(KIND_FILE_HASH, &h)
        };
        let short_hash = rec_bytes(KIND_FILE_HASH, &varuint(HASH_SHA256, 0));
        let other_algorithm = {
            let mut h = varuint(2, 0);
            h.extend_from_slice(&sha256(b"x"));
            rec_bytes(KIND_FILE_HASH, &h)
        };
        let indirect = {
            let mut p = varuint(1, 0);
            p.extend_from_slice(&varuint(0, 0));
            rec_bytes(KIND_INDIRECT, &p)
        };
        let dir = |name: &str, inner: &[Vec<u8>]| {
            let mut p = varuint(name.len() as u32, 0);
            p.extend_from_slice(name.as_bytes());
            for i in inner {
                p.extend_from_slice(i);
            }
            rec_bytes(KIND_DIRECTORY, &p)
        };
        let mut deep = file_rec("f", &[data(b"x")]);
        for _ in 0..=MAX_DEPTH {
            deep = dir("d", &[deep]);
        }
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("empty", Vec::new(), "not a ROMFS"),
            ("zip", b"PK\x03\x04".to_vec(), "not a ROMFS"),
            ("wrong kind", rec_bytes(KIND_FILE, b""), "not a ROMFS"),
            ("no files", image(&[]), "1 to 32"),
            ("no data", image(&[file_rec("a.lua", &[])]), "no data"),
            ("two data", image(&[file_rec("a.lua", &[data(b"x"), data(b"y")])]), "twice"),
            ("indirect", image(&[file_rec("a.lua", &[indirect])]), "indirect"),
            ("unknown kind", image(&[rec_bytes(9, b"")]), "kind 9"),
            (
                "unknown kind in a file",
                image(&[file_rec("a.lua", &[data(b"x"), rec_bytes(0x7777, b"")])]),
                "not allowed",
            ),
            ("kind zero", image(&[rec_bytes(0, b"")]), "kind 0"),
            ("data outside a file", image(&[data(b"x")]), "outside a file"),
            ("wrong hash", image(&[file_rec("a.lua", &[wrong_hash, data(b"x")])]), "does not match"),
            ("short hash", image(&[file_rec("a.lua", &[short_hash, data(b"x")])]), "not SHA-256"),
            ("other algorithm", image(&[file_rec("a.lua", &[other_algorithm, data(b"x")])]), "not SHA-256"),
            ("twin names", image(&[good.clone(), file_rec("A.LUA", &[data(b"y")])]), "twice"),
            ("traversal", image(&[file_rec("..", &[data(b"y")])]), "not allowed"),
            ("slash in a name", image(&[file_rec("a/b", &[data(b"y")])]), "not allowed"),
            ("backslash", image(&[file_rec("a\\b", &[data(b"y")])]), "not allowed"),
            ("empty name", image(&[file_rec("", &[data(b"y")])]), "not allowed"),
            ("deep folders", image(&[deep]), "nested too deeply"),
            ("padding too long", image(&[good.clone(), rec_bytes(KIND_PADDING, &[0; 80])]), "padding"),
            ("big file", image(&[file_rec("a", &[data(&vec![0; MAX_FILE + 1])])]), "KB"),
        ];
        for (what, bytes, why) in cases {
            let err = read(&bytes).unwrap_err();
            assert!(err.contains(why), "{what}: {err}");
        }
        // Something after the image, a cut one, and a record that runs past its parent.
        let ok = image(std::slice::from_ref(&good));
        let mut trailing = ok.clone();
        trailing.extend_from_slice(&[0xFF, 0xFF]);
        assert!(read(&trailing).unwrap_err().contains("more after"));
        let mut odd = ok.clone();
        odd.pop();
        assert!(read(&odd).is_err());
        let mut long = ok.clone();
        let at = long.windows(5).position(|w| w == b"a.lua").unwrap();
        long[at - 1] = 0x7F; // a name longer than its record
        assert!(read(&long).is_err());
        // Padding is fine in moderation.
        assert!(read(&image(&[rec_bytes(KIND_PADDING, &[0; 8]), good.clone()])).is_ok());
    }

    #[test]
    fn reads_an_image_mpremote_made() {
        // `mpremote romfs --no-mpy build` (1.29.0) of a folder holding `a.lua` ("ab") and
        // `d/b` ("x"): records of odd length, and the image's length padded to make it even.
        let stock: [u8; 28] = [
            0xd2, 0xcd, 0x31, 0x80, 0x17, 0x05, 0x0a, 0x05, b'a', b'.', b'l', b'u', b'a', 0x02, 0x02, b'a', b'b', 0x04,
            0x09, 0x01, b'd', 0x05, 0x05, 0x01, b'b', 0x02, 0x01, b'x',
        ];
        let files: Vec<(String, Vec<u8>)> =
            read(&stock).unwrap().into_iter().map(|e| (e.name, e.data.to_vec())).collect();
        assert_eq!(files, [("a.lua".to_string(), b"ab".to_vec()), ("d/b".to_string(), b"x".to_vec())]);
    }

    #[test]
    fn the_limits_hold() {
        let big = vec![0u8; MAX_FILE];
        assert!(write(&[("a", &big)], false).is_ok());
        assert!(write(&[("a", &vec![0; MAX_FILE + 1])], false).is_err());
        let five: Vec<(&str, &[u8])> = vec![("a", &big), ("b", &big), ("c", &big), ("d", &big), ("e", &big)];
        assert!(write(&five, false).unwrap_err().contains("together"));
        let many: Vec<(String, &[u8])> = (0..=MAX_FILES).map(|i| (format!("f{i}"), &b"x"[..])).collect();
        let many: Vec<(&str, &[u8])> = many.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        assert!(write(&many, false).is_err());
        assert!(write(&many[..MAX_FILES], false).is_ok());
        for bad in ["../x", "/abs", "a//b", "a\\b", "", "dir/"] {
            assert!(write(&[(bad, b"x")], false).is_err(), "{bad:?}");
        }
        assert!(write(&[("a.lua", b"x"), ("A.LUA", b"y")], false).is_err());
        assert!(write(&[], false).is_err());
    }

    #[test]
    fn no_cut_or_flipped_image_panics() {
        let good = write(&sample(), true).unwrap();
        for cut in 0..good.len() {
            let _ = read(&good[..cut]);
        }
        for at in 0..good.len() {
            for flip in [0x01u8, 0x80, 0xFF] {
                let mut bad = good.clone();
                bad[at] ^= flip;
                let _ = read(&bad);
            }
        }
    }
}
