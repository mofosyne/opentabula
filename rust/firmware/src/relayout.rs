//! The first start after an install with a new partition table: erases what the older layout left
//! in the parts that hold data, if the installer was not told to. `opentabula_core::relayout`
//! decides; a power cut on the way leaves no mark, and the next start does it again.

use core::ffi::CStr;

use esp_idf_svc::sys;
use log::info;
use opentabula_core::relayout::{plan, Settings, MARK};

use crate::wipe::{erase, SECTOR};

const APP: sys::esp_partition_type_t = sys::esp_partition_type_t_ESP_PARTITION_TYPE_APP;
const DATA: sys::esp_partition_type_t = sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA;
const NVS: sys::esp_partition_subtype_t = sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_NVS;
const FAT: sys::esp_partition_subtype_t = sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_DATA_FAT;
const SLOT_2: sys::esp_partition_subtype_t = sys::esp_partition_subtype_t_ESP_PARTITION_SUBTYPE_APP_OTA_1;
/// As in partitions.csv.
const OEM: sys::esp_partition_subtype_t = 0x40;

fn find(
    kind: sys::esp_partition_type_t,
    subtype: sys::esp_partition_subtype_t,
    name: &CStr,
) -> Option<*const sys::esp_partition_t> {
    let part = unsafe { sys::esp_partition_find_first(kind, subtype, name.as_ptr()) };
    (!part.is_null()).then_some(part)
}

/// Looks into the settings without changing them, and leaves the store closed.
fn settings() -> Settings {
    let opened = unsafe { sys::nvs_flash_init() };
    let found = match opened {
        sys::ESP_OK => {
            let mut handle = 0;
            let mode = sys::nvs_open_mode_t_NVS_READONLY;
            match unsafe { sys::nvs_open(crate::store::NAMESPACE.as_ptr(), mode, &mut handle) } {
                sys::ESP_OK => {
                    unsafe { sys::nvs_close(handle) };
                    Settings::Ours
                }
                sys::ESP_ERR_NVS_NOT_FOUND => Settings::None,
                _ => Settings::Unknown,
            }
        }
        sys::ESP_ERR_NVS_NO_FREE_PAGES | sys::ESP_ERR_NVS_NEW_VERSION_FOUND => Settings::None,
        _ => Settings::Unknown,
    };
    unsafe { sys::nvs_flash_deinit() };
    found
}

/// The second program slot is not running and holds no firmware.
fn slot_free() -> bool {
    let Some(slot) = find(APP, SLOT_2, c"app1") else { return false };
    let running = unsafe { sys::esp_ota_get_running_partition() };
    let mut about = sys::esp_app_desc_t::default();
    let read = unsafe { sys::esp_ota_get_partition_description(slot, &mut about) };
    !core::ptr::eq(slot, running) && read == sys::ESP_ERR_NOT_FOUND
}

/// Call at the start, before the stores are opened. Reads a few bytes once it has been done.
pub fn finish() {
    // An older table, kept by updates over Wi-Fi: nothing moved.
    let Some(oem) = find(DATA, OEM, c"oem") else { return };
    let at = unsafe { (*oem).size as usize } - SECTOR;
    let mut mark = [0u8; MARK.len()];
    if unsafe { sys::esp_partition_read(oem, at, mark.as_mut_ptr() as *mut _, mark.len()) } != sys::ESP_OK
        || mark == MARK
    {
        return;
    }
    let plan = plan(&mark, settings(), slot_free());
    let run = || -> Result<(), String> {
        if plan.storage {
            info!("flash: no settings here: clearing what an older layout may have left (up to a minute)");
            erase(DATA, NVS, c"nvs")?;
            erase(DATA, NVS, c"keep")?;
            erase(DATA, FAT, c"packages")?;
            erase(DATA, OEM, c"oem")?;
        }
        if plan.second_slot {
            erase(APP, SLOT_2, c"app1")?;
        }
        if plan.mark {
            let failed = |e: sys::EspError| format!("mark: {e}");
            sys::esp!(unsafe { sys::esp_partition_erase_range(oem, at, SECTOR) }).map_err(failed)?;
            sys::esp!(unsafe { sys::esp_partition_write(oem, at, MARK.as_ptr() as *const _, MARK.len()) })
                .map_err(failed)?;
            info!("flash: checked, laid out as this firmware expects");
        }
        Ok(())
    };
    if let Err(e) = run() {
        info!("flash: not cleared, the next start tries again: {e}");
    }
}
