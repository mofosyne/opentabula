//! The "oem" part of the flash (partitions.csv): one OEM setup (`opentabula_script::oem`) at its
//! start, and in its last sector the mark of `relayout.rs`. A reset leaves it alone; only
//! [`write`], [`remove`] and an install that erases the flash change it.

use esp_idf_svc::sys;
use opentabula_core::settings::StatusBar;
use opentabula_script::oem::{Setup, HEADER};

use crate::store::{self, Config};
use crate::wipe::SECTOR;

/// The part, unless the table is an older one, kept by updates over Wi-Fi.
pub fn part() -> Option<*const sys::esp_partition_t> {
    let found = unsafe {
        sys::esp_partition_find_first(sys::esp_partition_type_t_ESP_PARTITION_TYPE_DATA, 0x40, c"oem".as_ptr())
    };
    (!found.is_null()).then_some(found)
}

fn read_at(part: *const sys::esp_partition_t, at: usize, len: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    let read = unsafe { sys::esp_partition_read(part, at, bytes.as_mut_ptr() as *mut _, len) };
    (read == sys::ESP_OK).then_some(bytes)
}

/// The setup kept, if there is a whole one.
pub fn read() -> Option<Setup> {
    let part = part()?;
    let length = Setup::length(&read_at(part, 0, HEADER)?)?;
    Setup::from_bytes(&read_at(part, 0, HEADER + length)?)
}

/// Keeps a setup in place of the one there. Cut short, there is none: its hash does not fit.
pub fn write(setup: &Setup) -> Result<(), String> {
    let part = part().ok_or("this device has an older flash layout: install over USB, with \"erase\", to get room")?;
    let mut bytes = setup.to_bytes();
    if Setup::length(&bytes).is_none() {
        return Err("it is too large".into());
    }
    bytes.resize(bytes.len().div_ceil(4) * 4, 0xFF);
    let failed = |e: sys::EspError| format!("cannot write flash: {e}");
    sys::esp!(unsafe { sys::esp_partition_erase_range(part, 0, bytes.len().div_ceil(SECTOR) * SECTOR) })
        .map_err(failed)?;
    sys::esp!(unsafe { sys::esp_partition_write(part, 0, bytes.as_ptr() as *const _, bytes.len()) }).map_err(failed)?;
    (read().as_ref() == Some(setup)).then_some(()).ok_or("it does not read back as written".into())
}

/// Removes the setup, all of it: also what a longer one before it left.
pub fn remove() -> Result<(), String> {
    let Some(part) = part() else { return Ok(()) };
    let size = unsafe { (*part).size as usize } - SECTOR;
    for at in (0..size).step_by(SECTOR) {
        let blank = read_at(part, at, SECTOR).is_some_and(|bytes| bytes.iter().all(|&b| b == 0xFF));
        if !blank {
            sys::esp!(unsafe { sys::esp_partition_erase_range(part, at, SECTOR) })
                .map_err(|e| format!("erase: {e}"))?;
        }
    }
    Ok(())
}

/// Fills in the saved settings of a device just erased from the setup.
pub fn start_from() -> Result<(), String> {
    let setup = read().ok_or("there is no OEM setup")?;
    let mut config: Config = store::load();
    config.scenes = setup.scenes;
    config.slot = 0;
    config.scene = std::mem::take(&mut config.scenes[0]);
    config.schedule = setup.schedule;
    config.status_bar = StatusBar::parse(&setup.status_bar).unwrap_or_default().name().into();
    config.home_after = setup.home_after;
    config.sleep = setup.sleep;
    config.quiet = setup.quiet;
    config.sensors = setup.sensors;
    config.room = setup.room;
    config.calendar_every = setup.calendar_every;
    if let Some((latitude, longitude, place)) = setup.location {
        (config.latitude, config.longitude, config.location_set) = (latitude, longitude, true);
        if !place.is_empty() {
            config.place = place;
        }
    }
    config.oem = true;
    store::save(&config).map_err(|e| format!("cannot save: {e}"))
}
