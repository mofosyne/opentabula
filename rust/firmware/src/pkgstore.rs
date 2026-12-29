//! Package files in flash: the `packages` partition (see partitions.csv) cut
//! into 16 fixed slots, one package file each. A slot starts with a 4 KB header
//! sector (magic, length, package id) and the file follows. The header is
//! written last, so a file cut short by a power failure has no header and is
//! simply not there; one damaged otherwise fails the hash check in
//! `Library::open`. Nothing here trusts what it reads: the library decides.

use core::ffi::c_void;

use esp_idf_svc::sys;

pub const SLOTS: usize = 16;
const MAGIC: u32 = 0x4B50_544F; // "OTPK"
const SECTOR: usize = 4096;
/// The largest package file kept; with its header it fits a slot of 256 KB.
pub const MAX_FILE: usize = 250 * 1024;
const ID_LEN: usize = 32;

fn partition() -> Option<*const sys::esp_partition_t> {
    let found = unsafe {
        sys::esp_partition_find_first(
            sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA,
            sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_FAT,
            c"packages".as_ptr(),
        )
    };
    (!found.is_null()).then_some(found)
}

/// A sixteenth of the partition: 256 KB, or 440 KB with the partition table before 2026-12-29.
fn slot_size(part: *const sys::esp_partition_t) -> usize {
    unsafe { (*part).size as usize / SLOTS }
}

fn read_at(part: *const sys::esp_partition_t, offset: usize, buffer: &mut [u8]) -> bool {
    unsafe { sys::esp_partition_read(part, offset, buffer.as_mut_ptr() as *mut c_void, buffer.len()) == sys::ESP_OK }
}

fn erase(part: *const sys::esp_partition_t, offset: usize, len: usize) -> bool {
    let len = len.div_ceil(SECTOR) * SECTOR;
    unsafe { sys::esp_partition_erase_range(part, offset, len) == sys::ESP_OK }
}

fn write_at(part: *const sys::esp_partition_t, offset: usize, bytes: &[u8]) -> bool {
    // Whole words, so no flash driver has to deal with an odd tail.
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().div_ceil(4) * 4, 0xFF);
    unsafe { sys::esp_partition_write(part, offset, padded.as_ptr() as *const c_void, padded.len()) == sys::ESP_OK }
}

/// The package id and file length of a slot, if it holds a file.
fn header(part: *const sys::esp_partition_t, slot: usize) -> Option<(String, usize)> {
    let mut head = [0u8; 8 + ID_LEN];
    if !read_at(part, slot * slot_size(part), &mut head) {
        return None;
    }
    let magic = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if magic != MAGIC || len == 0 || len > MAX_FILE {
        return None;
    }
    let id_bytes = &head[8..];
    let end = id_bytes.iter().position(|&b| b == 0 || b == 0xFF).unwrap_or(ID_LEN);
    let id = core::str::from_utf8(&id_bytes[..end]).ok()?.to_string();
    (!id.is_empty()).then_some((id, len))
}

fn slot_of(part: *const sys::esp_partition_t, id: &str) -> Option<usize> {
    (0..SLOTS).find(|&slot| header(part, slot).is_some_and(|(found, _)| found == id))
}

/// The ids of the files kept.
pub fn ids() -> Vec<String> {
    let Some(part) = partition() else { return Vec::new() };
    (0..SLOTS).filter_map(|slot| header(part, slot).map(|(id, _)| id)).collect()
}

/// The file kept for `id`, as stored; the caller checks its hash.
pub fn read(id: &str) -> Option<Vec<u8>> {
    let part = partition()?;
    let slot = slot_of(part, id)?;
    let (_, len) = header(part, slot)?;
    let mut bytes = vec![0u8; len];
    read_at(part, slot * slot_size(part) + SECTOR, &mut bytes).then_some(bytes)
}

/// Keeps a file under `id`, in its own slot if it has one, else a free one.
pub fn write(id: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() || bytes.len() > MAX_FILE {
        return Err(format!("a package file is at most {} KB", MAX_FILE / 1024));
    }
    if id.len() > ID_LEN {
        return Err("the id is too long".into());
    }
    let part = partition().ok_or("there is no packages partition (flash the partition table: ./flash.sh full)")?;
    let slot = slot_of(part, id)
        .or_else(|| (0..SLOTS).find(|&s| header(part, s).is_none()))
        .ok_or("there is no free slot for another package")?;
    let base = slot * slot_size(part);
    // First take the old header away, so the slot never holds a header over half a file.
    if !erase(part, base, SECTOR) || !erase(part, base + SECTOR, bytes.len()) {
        return Err("cannot erase flash".into());
    }
    if !write_at(part, base + SECTOR, bytes) {
        return Err("cannot write flash".into());
    }
    let mut head = vec![0xFFu8; 8 + ID_LEN];
    head[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    head[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    head[8..8 + id.len()].copy_from_slice(id.as_bytes());
    if id.len() < ID_LEN {
        head[8 + id.len()] = 0;
    }
    if !write_at(part, base, &head) {
        return Err("cannot write flash".into());
    }
    Ok(())
}

/// Forgets the file kept for `id`.
pub fn remove(id: &str) {
    if let Some(part) = partition() {
        if let Some(slot) = slot_of(part, id) {
            erase(part, slot * slot_size(part), SECTOR);
        }
    }
}
