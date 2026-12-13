//! Kept data: data sets saved in flash, so the screen can be drawn again after
//! a restart without Wi-Fi. NVS in its own `keep` partition (see
//! partitions.csv): it survives power cuts mid-write, spreads wear, and writes
//! each key in one step. Each data set is one key, written only when it changes.

use std::ffi::CString;

use esp_idf_svc::sys;
use opentabula_core::json::{from_json, to_json};
use opentabula_core::dailylog::{self, Day};
use opentabula_core::sensorlog::{self, Reading};
use opentabula_core::slots::Value;

const PARTITION: &core::ffi::CStr = c"keep";
const NAMESPACE: &core::ffi::CStr = c"data";

/// Prepares the partition; a new or unreadable one is erased (it holds only
/// what can be fetched again).
pub fn init() -> bool {
    unsafe {
        let mut result = sys::nvs_flash_init_partition(PARTITION.as_ptr());
        if result == sys::ESP_ERR_NVS_NO_FREE_PAGES || result == sys::ESP_ERR_NVS_NEW_VERSION_FOUND {
            sys::nvs_flash_erase_partition(PARTITION.as_ptr());
            result = sys::nvs_flash_init_partition(PARTITION.as_ptr());
        }
        result == sys::ESP_OK
    }
}

struct Handle(sys::nvs_handle_t);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { sys::nvs_close(self.0) }
    }
}

fn open(write: bool) -> Option<Handle> {
    let mode = if write { sys::nvs_open_mode_t_NVS_READWRITE } else { sys::nvs_open_mode_t_NVS_READONLY };
    let mut handle = 0;
    let ok = unsafe { sys::nvs_open_from_partition(PARTITION.as_ptr(), NAMESPACE.as_ptr(), mode, &mut handle) };
    (ok == sys::ESP_OK).then_some(Handle(handle))
}

/// NVS keys are at most 15 bytes.
fn key(name: &str) -> Option<CString> {
    (!name.is_empty() && name.len() <= 15).then(|| CString::new(name).ok()).flatten()
}

fn read(handle: &Handle, key: &CString) -> Option<Vec<u8>> {
    let mut len = 0;
    let ok = unsafe { sys::nvs_get_blob(handle.0, key.as_ptr(), core::ptr::null_mut(), &mut len) };
    if ok != sys::ESP_OK {
        return None;
    }
    let mut buffer = vec![0u8; len];
    let ok = unsafe { sys::nvs_get_blob(handle.0, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len) };
    (ok == sys::ESP_OK).then_some(buffer)
}

/// A kept data set and when it was kept (seconds since 1970, 0 if unknown).
pub fn load(name: &str) -> Option<(Value, i64)> {
    let handle = open(false)?;
    let bytes = read(&handle, &key(name)?)?;
    let kept = from_json(core::str::from_utf8(&bytes).ok()?)?;
    let at = match kept.get("at") {
        Some(Value::Int(at)) => *at,
        _ => 0,
    };
    Some((kept.get("value")?.clone(), at))
}

/// Keeps a data set; writes nothing when it is unchanged. `at` is when it was
/// fetched, seconds since 1970.
pub fn save(name: &str, value: &Value, at: i64) -> Result<bool, String> {
    let key = key(name).ok_or("bad name")?;
    let handle = open(true).ok_or("cannot open the store")?;
    let mut kept = Value::map();
    kept.set("value", value.clone());
    // Compare without the time, so an unchanged forecast is not written again.
    let unchanged = read(&handle, &key)
        .and_then(|bytes| from_json(core::str::from_utf8(&bytes).ok()?))
        .is_some_and(|old| old.get("value") == Some(value));
    if unchanged {
        return Ok(false);
    }
    kept.set("at", at);
    let json = to_json(&kept);
    let ok = unsafe {
        sys::nvs_set_blob(handle.0, key.as_ptr(), json.as_ptr() as *const _, json.len()) == sys::ESP_OK
            && sys::nvs_commit(handle.0) == sys::ESP_OK
    };
    if ok {
        Ok(true)
    } else {
        Err("cannot write".into())
    }
}

/// Forgets a kept data set, for example when the settings it came from change.
pub fn remove(name: &str) {
    if let (Some(key), Some(handle)) = (key(name), open(true)) {
        unsafe {
            sys::nvs_erase_key(handle.0, key.as_ptr());
            sys::nvs_commit(handle.0);
        }
    }
}

/// The kept data sets as the scheduler's store (`opentabula_core::schedule`).
/// The time it keeps is the wall clock when that is set, 0 before, whatever the
/// scheduler's own steady clock says.
pub struct Store;

impl opentabula_core::schedule::DataStore for Store {
    fn load(&self, key: &str) -> Option<(Value, i64)> {
        load(key)
    }

    fn save(&mut self, key: &str, value: &Value, _steady: i64) -> Result<bool, String> {
        let now = crate::net::unix_time() as i64;
        save(key, value, if now > 1_700_000_000 { now } else { 0 })
    }

    fn remove(&mut self, key: &str) {
        remove(key)
    }
}

/// Held while a source's data set is changed from what it was: the main loop (fetch runs)
/// and the web server (page apps, pushes, import) both do that. Taken before `Shared`'s
/// lock, never while holding it.
static DATA: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn lock_data() -> std::sync::MutexGuard<'static, ()> {
    DATA.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The sensor log (`opentabula_core::sensorlog`): chunks of readings, the one being filled
/// numbered by "head", the oldest reused.
const LOG: &core::ffi::CStr = c"slog";

fn open_log(write: bool) -> Option<Handle> {
    let mode = if write { sys::nvs_open_mode_t_NVS_READWRITE } else { sys::nvs_open_mode_t_NVS_READONLY };
    let mut handle = 0;
    let ok = unsafe { sys::nvs_open_from_partition(PARTITION.as_ptr(), LOG.as_ptr(), mode, &mut handle) };
    (ok == sys::ESP_OK).then_some(Handle(handle))
}

fn chunk_key(number: u32) -> CString {
    CString::new(format!("c{:02}", number % sensorlog::CHUNKS)).unwrap_or_default()
}

fn head(handle: &Handle) -> u32 {
    read(handle, &CString::from(c"head")).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes)
}

fn write(handle: &Handle, key: &core::ffi::CStr, bytes: &[u8]) -> bool {
    unsafe { sys::nvs_set_blob(handle.0, key.as_ptr(), bytes.as_ptr() as *const _, bytes.len()) == sys::ESP_OK }
}

/// Adds readings to the log in flash; `false` if they could not be written.
pub fn append_readings(new: &[Reading]) -> bool {
    let Some(handle) = open_log(true) else { return false };
    let mut number = head(&handle);
    let mut chunk = read(&handle, &chunk_key(number)).unwrap_or_default();
    for reading in new {
        if chunk.len() >= sensorlog::CHUNK * sensorlog::RECORD {
            if !write(&handle, &chunk_key(number), &chunk) {
                return false;
            }
            number = number.wrapping_add(1);
            chunk.clear();
        }
        chunk.extend(sensorlog::encode(core::slice::from_ref(reading)));
    }
    write(&handle, &chunk_key(number), &chunk)
        && write(&handle, c"head", &number.to_le_bytes())
        && unsafe { sys::nvs_commit(handle.0) == sys::ESP_OK }
}

/// The log in flash, oldest first.
pub fn readings() -> Vec<Reading> {
    let Some(handle) = open_log(false) else { return Vec::new() };
    let number = head(&handle);
    let first = number.saturating_sub(sensorlog::CHUNKS - 1);
    (first..=number).filter_map(|n| read(&handle, &chunk_key(n))).flat_map(|bytes| sensorlog::decode(&bytes)).collect()
}

/// The daily summary (`opentabula_core::dailylog`), in the sensor log's namespace: chunks of
/// days, the one being filled numbered by "dhead", the oldest reused.
fn day_chunk_key(number: u32) -> CString {
    CString::new(format!("d{}", number % dailylog::CHUNKS)).unwrap_or_default()
}

fn day_head(handle: &Handle) -> u32 {
    read(handle, &CString::from(c"dhead")).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes)
}

/// Adds days to the summary in flash; `false` if they could not be written.
pub fn append_days(new: &[Day]) -> bool {
    let Some(handle) = open_log(true) else { return false };
    let mut number = day_head(&handle);
    let mut chunk = read(&handle, &day_chunk_key(number)).unwrap_or_default();
    for day in new {
        if chunk.len() >= dailylog::CHUNK * dailylog::RECORD {
            if !write(&handle, &day_chunk_key(number), &chunk) {
                return false;
            }
            number = number.wrapping_add(1);
            chunk.clear();
        }
        chunk.extend(dailylog::encode(core::slice::from_ref(day)));
    }
    write(&handle, &day_chunk_key(number), &chunk)
        && write(&handle, c"dhead", &number.to_le_bytes())
        && unsafe { sys::nvs_commit(handle.0) == sys::ESP_OK }
}

/// The daily summary in flash, oldest first.
pub fn days() -> Vec<Day> {
    let Some(handle) = open_log(false) else { return Vec::new() };
    let number = day_head(&handle);
    let first = number.saturating_sub(dailylog::CHUNKS - 1);
    (first..=number).filter_map(|n| read(&handle, &day_chunk_key(n))).flat_map(|bytes| dailylog::decode(&bytes)).collect()
}

/// The key the package library is kept under: a `~` cannot start a source id.
const LIBRARY_KEY: &str = "~library";

/// The library of packages, as `Library::to_json` wrote it. None if never saved.
pub fn load_library() -> Option<String> {
    match load(LIBRARY_KEY)?.0 {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

/// The hashes of the push keys, by source id, as JSON.
const KEYS_KEY: &str = "~pushkeys";

pub fn load_keys() -> Option<String> {
    match load(KEYS_KEY)?.0 {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

pub fn save_keys(json: &str) -> Result<(), String> {
    save(KEYS_KEY, &Value::from(json), 0).map(|_| ())
}

/// The secret settings sources have been given over the access point (`secret_site`), by
/// source id and key, as JSON. Kept apart from the scene, which never holds them.
const SECRETS_KEY: &str = "~secrets";

pub fn load_secrets() -> Option<String> {
    match load(SECRETS_KEY)?.0 {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

pub fn save_secrets(json: &str) -> Result<(), String> {
    save(SECRETS_KEY, &Value::from(json), 0).map(|_| ())
}

pub fn save_library(json: &str) -> Result<(), String> {
    save(LIBRARY_KEY, &Value::from(json), 0).map(|_| ())
}
