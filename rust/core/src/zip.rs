//! Packages are ZIP files holding their files uncompressed ("stored"). This reads exactly
//! that and refuses everything else: compression, encryption, ZIP64, comments, split
//! archives, names that could leave the package, files that overlap or reach outside the
//! archive, and a CRC that does not match. It runs on bytes from the network, so it checks
//! every offset and length before using it. Also writes such a file, for making packages.

use std::collections::HashSet;

/// Files in a package.
pub const MAX_FILES: usize = 32;
/// The largest file, and all the files together, in bytes.
pub const MAX_FILE: usize = 128 * 1024;
pub const MAX_TOTAL: usize = 512 * 1024;
const MAX_NAME: usize = 100;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;

/// One file of the archive: its name and bytes, borrowed from the archive.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub name: String,
    pub data: &'a [u8],
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// A name that stays inside the package: plain relative path of up to 100 bytes, no `..`,
/// no empty segments, no backslashes, no control characters.
pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.chars().any(|c| c.is_control() || c == '\\' || c == ':')
        && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

const BAD: &str = "not a package archive";

/// The files of a stored ZIP, in the order of its central directory. An `Err` says why the
/// archive is refused.
pub fn read(bytes: &[u8]) -> Result<Vec<Entry<'_>>, String> {
    // The end record is the last 22 bytes: no archive comment.
    let end = bytes.len().checked_sub(22).ok_or(BAD)?;
    if u32_at(bytes, end) != Some(END) {
        return Err(if bytes.windows(4).rev().take(70_000).any(|w| w == END.to_le_bytes()) {
            "an archive comment is not allowed".into()
        } else {
            BAD.into()
        });
    }
    let (disk, cd_disk, here, total) =
        (u16_at(bytes, end + 4), u16_at(bytes, end + 6), u16_at(bytes, end + 8), u16_at(bytes, end + 10));
    let (cd_size, cd_offset, comment) = (u32_at(bytes, end + 12), u32_at(bytes, end + 16), u16_at(bytes, end + 20));
    let (Some(disk), Some(cd_disk), Some(here), Some(total), Some(cd_size), Some(cd_offset), Some(comment)) =
        (disk, cd_disk, here, total, cd_size, cd_offset, comment)
    else {
        return Err(BAD.into());
    };
    if disk != 0 || cd_disk != 0 || here != total {
        return Err("split archives are not allowed".into());
    }
    if total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        return Err("ZIP64 is not allowed".into());
    }
    if comment != 0 {
        return Err("an archive comment is not allowed".into());
    }
    let count = usize::from(total);
    if count == 0 || count > MAX_FILES {
        return Err(format!("a package has 1 to {MAX_FILES} files"));
    }
    let (cd_offset, cd_size) = (cd_offset as usize, cd_size as usize);
    if cd_offset.checked_add(cd_size) != Some(end) {
        return Err("the directory is not where the archive says".into());
    }

    let mut entries = Vec::new();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let mut names = HashSet::new();
    let mut total_bytes = 0usize;
    let mut at = cd_offset;
    for _ in 0..count {
        if u32_at(bytes, at) != Some(CENTRAL) {
            return Err("a bad directory entry".into());
        }
        let field = |offset: usize| u32_at(bytes, at + offset).ok_or("a cut-off directory entry");
        let half = |offset: usize| u16_at(bytes, at + offset).ok_or("a cut-off directory entry");
        let (flags, method) = (half(8)?, half(10)?);
        let (crc, packed, size) = (field(16)?, field(20)?, field(24)?);
        let (name_len, extra_len, comment_len) =
            (usize::from(half(28)?), usize::from(half(30)?), usize::from(half(32)?));
        let (start_disk, local) = (half(34)?, field(42)?);
        if flags & 0x2041 != 0 {
            return Err("encrypted files are not allowed".into());
        }
        if method != 0 || packed != size {
            return Err("files must be stored, not compressed".into());
        }
        if start_disk != 0 || size == 0xFFFF_FFFF || local == 0xFFFF_FFFF {
            return Err("ZIP64 and split archives are not allowed".into());
        }
        let name_at = at + 46;
        let raw = bytes.get(name_at..name_at + name_len).ok_or("a cut-off directory entry")?;
        let next = name_at.checked_add(name_len + extra_len + comment_len).ok_or(BAD)?;
        if next > end {
            return Err("a cut-off directory entry".into());
        }
        at = next;
        let name = std::str::from_utf8(raw).map_err(|_| "a file name that is not UTF-8")?;
        // Folders are only names: skip them.
        if name.ends_with('/') && size == 0 && safe_name(name.trim_end_matches('/')) {
            continue;
        }
        if !safe_name(name) {
            return Err(format!("the file name {name:?} is not allowed"));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("{name} is in the archive twice"));
        }
        let size = size as usize;
        if size > MAX_FILE {
            return Err(format!("{name} is over {} KB", MAX_FILE / 1024));
        }
        total_bytes += size;
        if total_bytes > MAX_TOTAL {
            return Err(format!("the files are over {} KB together", MAX_TOTAL / 1024));
        }

        // The local header repeats the name; the data follows it.
        let local = local as usize;
        if u32_at(bytes, local) != Some(LOCAL) {
            return Err(format!("{name}: a bad file header"));
        }
        let (local_flags, local_method) = (u16_at(bytes, local + 6), u16_at(bytes, local + 8));
        let (local_name, local_extra) = (u16_at(bytes, local + 26), u16_at(bytes, local + 28));
        let (Some(local_flags), Some(local_method), Some(local_name), Some(local_extra)) =
            (local_flags, local_method, local_name, local_extra)
        else {
            return Err(format!("{name}: a cut-off file header"));
        };
        if local_flags & 0x2041 != 0 || local_method != 0 {
            return Err(format!("{name}: files must be stored, not compressed"));
        }
        let (local_name, local_extra) = (usize::from(local_name), usize::from(local_extra));
        if bytes.get(local + 30..local + 30 + local_name) != Some(raw) {
            return Err(format!("{name}: the file header names another file"));
        }
        let data_at = (local + 30).checked_add(local_name + local_extra).ok_or(BAD)?;
        let data_end = data_at.checked_add(size).ok_or(BAD)?;
        if data_end > cd_offset {
            return Err(format!("{name}: its data runs past the end of the archive"));
        }
        let data = &bytes[data_at..data_end];
        if crc32(data) != crc {
            return Err(format!("{name}: the checksum does not match"));
        }
        ranges.push((local, data_end));
        entries.push(Entry { name: name.to_string(), data });
    }
    if at != end {
        return Err("the directory has more in it than it says".into());
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[1].0 < pair[0].1) {
        return Err("files overlap in the archive".into());
    }
    if entries.is_empty() {
        return Err(format!("a package has 1 to {MAX_FILES} files"));
    }
    Ok(entries)
}

/// A stored ZIP of `files` (name and bytes), in that order. The names and sizes must pass
/// [`read`]'s checks; `Err` says which does not. Fixed times, so the same files always make
/// the same bytes (and the same hash).
pub fn write(files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("a package has 1 to {MAX_FILES} files"));
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        if !safe_name(name) {
            return Err(format!("the file name {name:?} is not allowed"));
        }
        if data.len() > MAX_FILE {
            return Err(format!("{name} is over {} KB", MAX_FILE / 1024));
        }
        let (crc, size, offset) = (crc32(data), data.len() as u32, out.len() as u32);
        // Version 2.0, UTF-8 names, stored, 1980-01-01 00:00.
        let common = |header: &mut Vec<u8>| {
            header.extend_from_slice(&20u16.to_le_bytes());
            header.extend_from_slice(&0x0800u16.to_le_bytes());
            header.extend_from_slice(&0u16.to_le_bytes());
            header.extend_from_slice(&0u16.to_le_bytes());
            header.extend_from_slice(&0x0021u16.to_le_bytes());
            header.extend_from_slice(&crc.to_le_bytes());
            header.extend_from_slice(&size.to_le_bytes());
            header.extend_from_slice(&size.to_le_bytes());
            header.extend_from_slice(&(name.len() as u16).to_le_bytes());
            header.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&LOCAL.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        central.extend_from_slice(&CENTRAL.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        central.extend_from_slice(&[0; 2 + 2 + 2 + 4]);
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&END.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    // Written files must read back the same.
    read(&out).map(|_| out.clone())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        write(&[("manifest.json", br#"{"id":"x"}"#), ("draw.lua", b"function render() end"), ("data/a.txt", b"")])
            .unwrap()
    }

    fn names(archive: &[u8]) -> Vec<String> {
        read(archive).unwrap().into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn crc_matches_the_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn writes_and_reads_back_the_same_bytes() {
        let archive = sample();
        let entries = read(&archive).unwrap();
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["manifest.json", "draw.lua", "data/a.txt"]
        );
        assert_eq!(entries[0].data, br#"{"id":"x"}"#);
        assert_eq!(entries[1].data, b"function render() end");
        assert_eq!(entries[2].data, b"");
        assert_eq!(archive, sample(), "the same files make the same bytes");
    }

    /// Changes the byte at `at` and, when `fix` is set, nothing else.
    fn with(archive: &[u8], edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut copy = archive.to_vec();
        edit(&mut copy);
        copy
    }

    fn find(archive: &[u8], needle: &[u8]) -> usize {
        archive.windows(needle.len()).position(|w| w == needle).unwrap()
    }

    #[test]
    fn refuses_what_it_should() {
        let good = sample();
        let end = good.len() - 22;
        let cd = find(&good, &CENTRAL.to_le_bytes());
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("empty", Vec::new(), "not a package"),
            ("too short", vec![0; 21], "not a package"),
            ("garbage", vec![7; 100], "not a package"),
            ("compressed", with(&good, |b| b[cd + 10] = 8), "stored"),
            ("encrypted", with(&good, |b| b[cd + 8] |= 1), "encrypted"),
            (
                "bad crc",
                with(&good, |b| {
                    let at = find(b, b"function");
                    b[at] = b'F';
                }),
                "checksum",
            ),
            ("comment length", with(&good, |b| b[end + 20] = 1), "comment"),
            ("comment bytes", with(&good, |b| b.extend_from_slice(b"hi")), "comment"),
            ("zip64 count", with(&good, |b| b[end + 8..end + 12].fill(0xFF)), "ZIP64"),
            ("split", with(&good, |b| b[end + 4] = 1), "split"),
            ("count mismatch", with(&good, |b| b[end + 10] = 2), "split"),
            (
                "zero files",
                with(&good, |b| {
                    b[end + 8] = 0;
                    b[end + 10] = 0;
                }),
                "1 to 32",
            ),
            ("directory offset", with(&good, |b| b[end + 16] ^= 1), "directory"),
            (
                "local offset past end",
                with(&good, |b| {
                    b[cd + 42] = 0xFF;
                    b[cd + 43] = 0xFF;
                }),
                "file header",
            ),
            (
                "size past data",
                with(&good, |b| {
                    b[cd + 24] = 0xFF;
                    b[cd + 25] = 0xFF;
                    b[cd + 20] = 0xFF;
                    b[cd + 21] = 0xFF;
                }),
                "runs past",
            ),
            ("size mismatch", with(&good, |b| b[cd + 20] += 1), "stored"),
            ("local header names another file", with(&good, |b| b[30] = b'M'), "names another"),
            ("local header compressed", with(&good, |b| b[8] = 8), "stored"),
            ("central signature", with(&good, |b| b[cd] = 0), "bad directory entry"),
            ("local signature", with(&good, |b| b[0] = 0), "bad file header"),
        ];
        for (what, archive, why) in cases {
            let err = read(&archive).unwrap_err();
            assert!(err.contains(why), "{what}: {err}");
        }
    }

    #[test]
    fn refuses_names_that_could_leave_the_package() {
        for bad in
            ["../x", "a/../b", "/abs", "a//b", "a\\b", "c:x", "a\nb", "", "./x", "a/./b", &"n".repeat(101), "dir/"]
        {
            assert!(write(&[(bad, b"x")]).is_err(), "{bad:?}");
            assert!(!safe_name(bad), "{bad:?}");
        }
        for ok in ["a", "a/b.lua", "manifest.json", "lib/chart-1.lua", &"n".repeat(100)] {
            assert!(safe_name(ok), "{ok}");
        }
        // The same names written by another tool are refused when read.
        let mut forged = write(&[("aaaa.lua", b"x")]).unwrap();
        for at in 0..forged.len() - 8 {
            if &forged[at..at + 8] == b"aaaa.lua" {
                forged[at..at + 8].copy_from_slice(b"../a.lua");
            }
        }
        assert!(read(&forged).unwrap_err().contains("not allowed"));
        let mut slash = write(&[("aaaa.lua", b"x")]).unwrap();
        for at in 0..slash.len() - 8 {
            if &slash[at..at + 8] == b"aaaa.lua" {
                slash[at..at + 8].copy_from_slice(b"/aaa.lua");
            }
        }
        assert!(read(&slash).is_err());
    }

    #[test]
    fn refuses_twins_overlaps_and_size_limits() {
        assert!(write(&[("a.lua", b"x"), ("A.LUA", b"y")]).is_err(), "names differing only in case");
        assert!(write(&[("a.lua", b"x"), ("a.lua", b"y")]).is_err());
        assert!(write(&[("a", &vec![0; MAX_FILE + 1])]).is_err());
        assert!(write(&[("a", &vec![0; MAX_FILE])]).is_ok());
        let many: Vec<(String, &[u8])> = (0..=MAX_FILES).map(|i| (format!("f{i}"), &b"x"[..])).collect();
        let many: Vec<(&str, &[u8])> = many.iter().map(|(n, d)| (n.as_str(), *d)).collect();
        assert!(write(&many).is_err());
        assert!(write(&many[..MAX_FILES]).is_ok());
        let big = vec![0u8; MAX_FILE];
        let five: Vec<(&str, &[u8])> = vec![("a", &big), ("b", &big), ("c", &big), ("d", &big), ("e", &big)];
        assert!(write(&five).unwrap_err().contains("together"));
        // Two entries pointing at the same bytes overlap.
        let archive = write(&[("a.lua", b"hello"), ("b.lua", b"hello")]).unwrap();
        let second = archive.windows(4).rposition(|w| w == CENTRAL.to_le_bytes()).unwrap();
        let forged = with(&archive, |b| b[second + 42..second + 46].copy_from_slice(&0u32.to_le_bytes()));
        assert!(read(&forged).is_err(), "{:?}", read(&forged));
        assert_eq!(names(&archive), ["a.lua", "b.lua"]);
    }

    #[test]
    fn skips_folder_entries_and_extra_fields() {
        // Hand-made like other tools do: a folder entry, and extra fields in both headers.
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data, extra) in [("dir/", &b""[..], &[1u8, 2, 3, 4][..]), ("dir/a.lua", b"abc", &[9, 9][..])] {
            let offset = out.len() as u32;
            let header = |h: &mut Vec<u8>| {
                h.extend_from_slice(&[20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0]);
                h.extend_from_slice(&crc32(data).to_le_bytes());
                h.extend_from_slice(&(data.len() as u32).to_le_bytes());
                h.extend_from_slice(&(data.len() as u32).to_le_bytes());
                h.extend_from_slice(&(name.len() as u16).to_le_bytes());
                h.extend_from_slice(&(extra.len() as u16).to_le_bytes());
            };
            out.extend_from_slice(&LOCAL.to_le_bytes());
            header(&mut out);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(extra);
            out.extend_from_slice(data);
            central.extend_from_slice(&CENTRAL.to_le_bytes());
            central.extend_from_slice(&[20, 0]);
            header(&mut central);
            central.extend_from_slice(&[0; 2 + 2 + 2 + 4]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
            central.extend_from_slice(extra);
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&END.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&[2, 0, 2, 0]);
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        assert_eq!(names(&out), ["dir/a.lua"]);
        assert_eq!(read(&out).unwrap()[0].data, b"abc");
    }

    #[test]
    fn no_cut_or_flipped_archive_panics() {
        let good = sample();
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
