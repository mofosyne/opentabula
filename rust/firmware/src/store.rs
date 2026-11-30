//! Settings saved by the C++ firmware (namespace "ot"), read the same way so
//! both firmwares share them. Read only for now; nothing is ever erased.

use core::ffi::CStr;

use esp_idf_svc::sys;

pub struct Config {
    pub ssid: String,
    pub password: String,
    pub place: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// Opens the store without the esp-idf-svc wrapper, which may erase it.
pub fn init() -> Result<(), sys::EspError> {
    sys::esp!(unsafe { sys::nvs_flash_init() })
}

struct Handle(sys::nvs_handle_t);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { sys::nvs_close(self.0) }
    }
}

fn open() -> Option<Handle> {
    let mut handle = 0;
    let ok = unsafe { sys::nvs_open(c"ot".as_ptr(), sys::nvs_open_mode_t_NVS_READONLY, &mut handle) };
    (ok == sys::ESP_OK).then_some(Handle(handle))
}

fn string(handle: &Handle, key: &CStr) -> Option<String> {
    let mut buffer = [0u8; 256];
    let mut len = buffer.len();
    let ok = unsafe { sys::nvs_get_str(handle.0, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len) };
    if ok != sys::ESP_OK || len == 0 {
        return None;
    }
    String::from_utf8(buffer[..len - 1].to_vec()).ok()
}

/// Arduino's Preferences saves a double as an 8-byte blob.
fn double(handle: &Handle, key: &CStr) -> Option<f64> {
    let mut buffer = [0u8; 8];
    let mut len = buffer.len();
    let ok = unsafe { sys::nvs_get_blob(handle.0, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len) };
    (ok == sys::ESP_OK && len == 8).then(|| f64::from_le_bytes(buffer)).filter(|v| v.is_finite())
}

pub fn load() -> Config {
    let handle = open();
    let get = |key: &CStr| handle.as_ref().and_then(|h| string(h, key));
    let number = |key: &CStr| handle.as_ref().and_then(|h| double(h, key));
    Config {
        ssid: get(c"ssid").unwrap_or_default(),
        password: get(c"pass").unwrap_or_default(),
        place: get(c"place").unwrap_or_else(|| "Melbourne".into()),
        latitude: number(c"lat").unwrap_or(-37.81),
        longitude: number(c"lon").unwrap_or(144.96),
    }
}
