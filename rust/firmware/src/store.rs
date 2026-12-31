//! Saved settings, in namespace "ot" with the C++ firmware's keys and formats,
//! so both firmwares share them. Nothing is ever erased.

use core::ffi::CStr;
use opentabula_script::scene::{self, SCENE_SLOTS};
use std::ffi::CString;

use esp_idf_svc::sys;

#[derive(Clone)]
pub struct Config {
    pub ssid: String,
    pub password: String,
    pub place: String,
    pub latitude: f64,
    pub longitude: f64,
    /// A secret address: never printed or served. Empty when not set.
    pub calendar: String,
    /// The device's chosen name, without ".local". Empty when not set.
    pub name: String,
    /// The scene as JSON; empty for the full-screen layout.
    pub scene: String,
    /// Which of the saved scenes `scene` is.
    pub slot: usize,
    /// The scene schedule's rules, and the local time of the rule last carried out.
    pub schedule: String,
    pub schedule_done: i64,
    /// The saved scenes by slot; the entry at `slot` is not used (`scene` holds it).
    pub scenes: [String; SCENE_SLOTS],
    /// Addresses (host names) a source's `site` setting may use, each approved
    /// on the device. Sources built into the firmware list their own hosts.
    pub hosts: Vec<String>,
    /// Whether server mode (page apps, pushes) is on; off unless the owner turned it on.
    pub server_mode: bool,
    /// The admin password as `PasswordRecord::to_text` writes it (a salted hash, never the
    /// password); empty when there is none.
    pub admin_password: String,
    /// When to sleep, as `opentabula_core::sleep::Policy` names it; empty means "auto".
    pub sleep: String,
    /// The hours without Wi-Fi, as `opentabula_core::power::Quiet` writes them; empty for none.
    pub quiet: String,
    /// The sensor log's interval, as `opentabula_core::sensorlog::every` reads it.
    pub sensors: String,
    /// Whether a room sensor is fitted at J4.
    pub room: bool,
    /// Minutes between calendar fetches, as `opentabula_core::fetchplan` reads them.
    pub calendar_every: String,
    /// Keep the calendar's events in flash (off by default: flash can be read by anyone with the board).
    pub calendar_keep: bool,
    /// When the status bar shows, as `opentabula_core::settings::StatusBar` names it; empty
    /// for the default (always).
    pub status_bar: String,
    /// When the home screen comes back after a button press, as
    /// `opentabula_core::scenesched::home_after` reads it; empty for the default.
    pub home_after: String,
    /// The buttons left the home screen: a restart goes back to it.
    pub away: bool,
    /// The owner has chosen a location; otherwise it is only the default.
    pub location_set: bool,
    /// The location is a guess from a browser's time zone, not chosen.
    pub location_guess: bool,
    /// A browser's time zone, as `opentabula_core::settings::parse_zone` reads it: until a forecast
    /// gives the location's own. Empty when not known.
    pub zone: String,
    /// The welcome was skipped (`Device::welcome_due`).
    pub welcomed: bool,
    /// Started from the OEM setup, and not on a network of its own yet.
    pub oem: bool,
}

/// Everything here is under this name.
pub const NAMESPACE: &CStr = c"ot";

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

fn open(write: bool) -> Option<Handle> {
    let mode = if write { sys::nvs_open_mode_t_NVS_READWRITE } else { sys::nvs_open_mode_t_NVS_READONLY };
    let mut handle = 0;
    let ok = unsafe { sys::nvs_open(NAMESPACE.as_ptr(), mode, &mut handle) };
    (ok == sys::ESP_OK).then_some(Handle(handle))
}

fn string(handle: &Handle, key: &CStr) -> Option<String> {
    // Long enough for a calendar address (at most 1000 bytes) or a scene.
    let mut buffer = vec![0u8; 4000];
    let mut len = buffer.len();
    let ok = unsafe { sys::nvs_get_str(handle.0, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len) };
    if ok != sys::ESP_OK || len == 0 {
        return None;
    }
    buffer.truncate(len - 1);
    String::from_utf8(buffer).ok()
}

/// Arduino's Preferences saves a double as an 8-byte blob.
fn double(handle: &Handle, key: &CStr) -> Option<f64> {
    let mut buffer = [0u8; 8];
    let mut len = buffer.len();
    let ok = unsafe { sys::nvs_get_blob(handle.0, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len) };
    (ok == sys::ESP_OK && len == 8).then(|| f64::from_le_bytes(buffer)).filter(|v| v.is_finite())
}

const SCENE_KEYS: [&CStr; SCENE_SLOTS] = [c"sc0", c"sc1", c"sc2", c"sc3", c"sc4"];

/// A saved scene with its sources under the names they have now.
pub fn current(text: String) -> String {
    let renewed = opentabula_core::json::from_json(&text).and_then(|scene| scene::use_current_sources(&scene));
    renewed.map_or(text, |scene| opentabula_core::json::to_json(&scene))
}

pub fn load() -> Config {
    let handle = open(false);
    let get = |key: &CStr| handle.as_ref().and_then(|h| string(h, key));
    let number = |key: &CStr| handle.as_ref().and_then(|h| double(h, key));
    Config {
        ssid: get(c"ssid").unwrap_or_default(),
        password: get(c"pass").unwrap_or_default(),
        place: get(c"place").unwrap_or_else(|| "Melbourne".into()),
        latitude: number(c"lat").unwrap_or(-37.81),
        longitude: number(c"lon").unwrap_or(144.96),
        calendar: get(c"cal").unwrap_or_default(),
        name: get(c"name").unwrap_or_default(),
        scene: current(get(c"scene").unwrap_or_default()),
        slot: get(c"slot").and_then(|s| s.parse().ok()).filter(|&s| s < SCENE_SLOTS).unwrap_or(0),
        schedule: get(c"sch").unwrap_or_default(),
        schedule_done: get(c"schd").and_then(|s| s.parse().ok()).unwrap_or(0),
        scenes: SCENE_KEYS.map(|key| current(get(key).unwrap_or_default())),
        hosts: get(c"hosts").unwrap_or_default().split(',').filter(|h| !h.is_empty()).map(String::from).collect(),
        server_mode: get(c"srv").as_deref() == Some("1"),
        admin_password: get(c"adm").unwrap_or_default(),
        sleep: get(c"slp").unwrap_or_default(),
        quiet: get(c"qh").unwrap_or_default(),
        sensors: get(c"sn").unwrap_or_default(),
        room: get(c"rm").as_deref() == Some("1"),
        calendar_every: get(c"ce").unwrap_or_default(),
        calendar_keep: get(c"ck").as_deref() == Some("1"),
        status_bar: get(c"sb").unwrap_or_default(),
        home_after: get(c"ha").unwrap_or_default(),
        away: get(c"aw").as_deref() == Some("1"),
        // Not known of a device set up before this was kept: taken as chosen, not to nag.
        location_set: match get(c"ls") {
            Some(set) => set == "1",
            None => get(c"ssid").is_some_and(|s| !s.is_empty()),
        },
        location_guess: get(c"ls").as_deref() == Some("g"),
        zone: get(c"tz").unwrap_or_default(),
        welcomed: get(c"wl").as_deref() == Some("1"),
        oem: get(c"oe").as_deref() == Some("1"),
    }
}

pub fn save(config: &Config) -> Result<(), sys::EspError> {
    let handle = open(true).ok_or_else(sys::EspError::from_infallible::<{ sys::ESP_FAIL }>)?;
    let text = |key: &CStr, value: &str| -> Result<(), sys::EspError> {
        // Values never hold a NUL: the checks on input refuse control characters.
        let value = CString::new(value.replace('\0', "")).unwrap_or_default();
        sys::esp!(unsafe { sys::nvs_set_str(handle.0, key.as_ptr(), value.as_ptr()) })
    };
    let number = |key: &CStr, value: f64| -> Result<(), sys::EspError> {
        let bytes = value.to_le_bytes();
        sys::esp!(unsafe { sys::nvs_set_blob(handle.0, key.as_ptr(), bytes.as_ptr() as *const _, bytes.len(),) })
    };
    text(c"ssid", &config.ssid)?;
    text(c"pass", &config.password)?;
    text(c"place", &config.place)?;
    number(c"lat", config.latitude)?;
    number(c"lon", config.longitude)?;
    text(c"cal", &config.calendar)?;
    text(c"name", &config.name)?;
    text(c"scene", &config.scene)?;
    text(c"slot", &config.slot.to_string())?;
    text(c"sch", &config.schedule)?;
    text(c"schd", &config.schedule_done.to_string())?;
    for (key, scene) in SCENE_KEYS.into_iter().zip(&config.scenes) {
        text(key, scene)?;
    }
    text(c"hosts", &config.hosts.join(","))?;
    text(c"srv", if config.server_mode { "1" } else { "" })?;
    text(c"adm", &config.admin_password)?;
    text(c"slp", &config.sleep)?;
    text(c"qh", &config.quiet)?;
    text(c"sn", &config.sensors)?;
    text(c"rm", if config.room { "1" } else { "" })?;
    text(c"ce", &config.calendar_every)?;
    text(c"ck", if config.calendar_keep { "1" } else { "" })?;
    text(c"sb", &config.status_bar)?;
    text(c"ha", &config.home_after)?;
    text(c"aw", if config.away { "1" } else { "" })?;
    let location = match (config.location_set, config.location_guess) {
        (true, _) => "1",
        (false, true) => "g",
        (false, false) => "0",
    };
    text(c"ls", location)?;
    text(c"tz", &config.zone)?;
    text(c"wl", if config.welcomed { "1" } else { "" })?;
    text(c"oe", if config.oem { "1" } else { "" })?;
    sys::esp!(unsafe { sys::nvs_commit(handle.0) })
}
