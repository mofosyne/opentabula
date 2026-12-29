//! Reset to defaults: erases everything saved on the device but the firmware. It is asked for
//! with a mark in flash and a restart, and done at the start, before anything uses what is saved.
//! A reset cut short (the battery, the reset button) finds a mark at the next start and is done
//! again from the beginning, so it never leaves half of someone's data behind.
//!
//! The flash itself is erased, not only the entries: NVS marks an entry as gone and leaves its
//! bytes until it needs the page.

use core::ffi::CStr;

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::sys;
use log::info;

const NVS: &CStr = c"nvs";
const KEEP: &CStr = c"keep";
const NAMESPACE: &CStr = c"wipe";
const KEY: &CStr = c"go";

pub const SECTOR: usize = 4096;
/// Erased at a time: a block of the flash chip, the fastest way.
const BLOCK: usize = 64 * 1024;

fn check(what: &str, result: sys::esp_err_t) -> Result<(), String> {
    match sys::EspError::from(result) {
        None => Ok(()),
        Some(e) => Err(format!("{what}: {e}")),
    }
}

fn marked(partition: &CStr) -> bool {
    let (mut handle, mut value) = (0, 0u8);
    unsafe {
        if sys::nvs_open_from_partition(
            partition.as_ptr(),
            NAMESPACE.as_ptr(),
            sys::nvs_open_mode_t_NVS_READONLY,
            &mut handle,
        ) != sys::ESP_OK
        {
            return false;
        }
        let found = sys::nvs_get_u8(handle, KEY.as_ptr(), &mut value) == sys::ESP_OK;
        sys::nvs_close(handle);
        found && value == 1
    }
}

fn mark(partition: &CStr, on: bool) -> Result<(), String> {
    let mut handle = 0;
    unsafe {
        check(
            "mark",
            sys::nvs_open_from_partition(
                partition.as_ptr(),
                NAMESPACE.as_ptr(),
                sys::nvs_open_mode_t_NVS_READWRITE,
                &mut handle,
            ),
        )?;
        let mut result = sys::nvs_set_u8(handle, KEY.as_ptr(), on.into());
        if result == sys::ESP_OK {
            result = sys::nvs_commit(handle);
        }
        sys::nvs_close(handle);
        check("mark", result)
    }
}

/// Asks for a reset: the caller then restarts.
pub fn ask() -> Result<(), String> {
    mark(NVS, true)
}

/// Erases a whole partition, but for the blocks that are blank already.
pub fn erase(
    kind: sys::esp_partition_type_t,
    subtype: sys::esp_partition_subtype_t,
    name: &CStr,
) -> Result<(), String> {
    let part = unsafe { sys::esp_partition_find_first(kind, subtype, name.as_ptr()) };
    let Some(size) = (unsafe { part.as_ref() }).map(|p| p.size as usize) else {
        return Ok(()); // an older partition table: nothing there to erase
    };
    let mut buffer = vec![0u8; SECTOR];
    for block in (0..size).step_by(BLOCK) {
        let len = BLOCK.min(size - block);
        let blank = (block..block + len).step_by(SECTOR).all(|at| {
            let read = unsafe { sys::esp_partition_read(part, at, buffer.as_mut_ptr() as *mut _, SECTOR) };
            read == sys::ESP_OK && buffer.iter().all(|&b| b == 0xFF)
        });
        if !blank {
            check("erase", unsafe { sys::esp_partition_erase_range(part, block, len) })?;
        }
        FreeRtos::delay_ms(10); // lets the watchdog's idle task run
    }
    Ok(())
}

/// Does a reset that was asked for, if one was. Call at the start with both stores open
/// (`keep` is whether that one is), before anything reads or keeps them open.
pub fn finish(keep: bool) {
    if !marked(NVS) && !(keep && marked(KEEP)) {
        return;
    }
    info!("reset: erasing everything saved");
    match run(keep) {
        Ok(()) => info!("reset: done, starting as new"),
        // The mark is still there: the next start tries again.
        Err(e) => info!("reset: not finished, the next start tries again: {e}"),
    }
}

fn run(keep: bool) -> Result<(), String> {
    const DATA: sys::esp_partition_type_t = sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA;
    const STORE: sys::esp_partition_subtype_t = sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_NVS;
    erase(DATA, sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_FAT, c"packages")?;
    // A crash report is a copy of the memory, with whatever was in it.
    erase(DATA, sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_COREDUMP, c"coredump")?;
    // One of the two stores always holds the mark, until both are erased.
    if keep {
        unsafe { sys::nvs_flash_deinit_partition(KEEP.as_ptr()) };
        let erased = erase(DATA, STORE, KEEP);
        check("keep", unsafe { sys::nvs_flash_init_partition(KEEP.as_ptr()) })?;
        erased?;
        mark(KEEP, true)?;
    }
    unsafe { sys::nvs_flash_deinit() };
    let erased = erase(DATA, STORE, NVS);
    check("nvs", unsafe { sys::nvs_flash_init() })?;
    erased?;
    if keep {
        mark(KEEP, false)?;
    }
    Ok(())
}
