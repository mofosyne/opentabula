//! OpenTabula firmware in Rust.
//!
//! Joins the saved Wi-Fi, fetches the Open-Meteo forecast, draws `weather.lua`
//! through the Lua host, shows it on the panel and serves the screen, status and
//! settings on the network. Set up over the settings page (middle button), the
//! device's own access point (hold the middle button) or the USB console.
//! Answers to `opentabula-XXXX.local` and `opentabula.local` over mDNS, and
//! lists the other OpenTabula devices it finds.
//! On battery it sleeps between runs, and wakes on a timer or a button
//! (`sleep.rs`, rules in `opentabula_core::sleep`).

/// Console lines are also kept for the device page's log (logbook.rs). `std::println!` prints
/// without keeping.
macro_rules! println {
    () => {
        ::std::println!()
    };
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        ::std::println!("{line}");
        $crate::logbook::keep(&line);
    }};
}

mod apps;
mod battery;
mod board;
mod builtin;
mod buttons;
mod captive;
mod console;
mod i2cscan;
mod keep;
mod logbook;
mod mdns;
mod net;
mod oem;
mod panel;
mod pkgstore;
mod powerpin;
mod relayout;
mod sensors;
mod sleep;
mod store;
mod tunnel;
mod update;
mod usbprobe;
mod web;
mod wipe;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{AnyIOPin, Output, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{Dma, SpiDeviceDriver, SpiDriver};
use esp_idf_svc::hal::units::FromValueType;
use esp_idf_svc::http::server::EspHttpServer;
use log::info;

use opentabula_core::canvas::{self as canvas, Align, Black, Canvas, White, FRAME_BYTES};
use opentabula_core::clock;
use opentabula_core::encoding::unbase64;
use opentabula_core::fetchplan::{self, Uses};
use opentabula_core::firmware::{self, Trial};
use opentabula_core::font::find_font;
use opentabula_core::ical::{CalendarReader, CalendarWindow};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::menu::{self, Action, Menu, Page};
use opentabula_core::pages::{
    draw_access_point, draw_settings, draw_status_line, mark_low_battery, sample_note, AccessPointInfo, SettingsInfo,
    NO_NETWORK_NOTE,
};
use opentabula_core::lifetime::{self, Estimate};
use opentabula_core::power::{self, Charge, ChargeWatch, Quiet};
use opentabula_core::powerpin::PowerPin;
use opentabula_core::press::{Press, PressEvent};
use opentabula_core::redraw;
use opentabula_core::room::Climate;
use opentabula_core::scenesched::{self, Schedule};
use opentabula_core::schedule::{self, Job, Plan};
use opentabula_core::dailylog;
use opentabula_core::sensorlog::{self, Reading, Why};
use opentabula_core::servermode;
use opentabula_core::settings::{
    normalize_calendar_url, random_text, parse_zone, AccessCode, Change, FirmwareOffer, Here, OemOffer, PackageChange, StatusBar,
};
use opentabula_core::sleep::{self as rules, Carried, Conditions, Counts, Policy};
use opentabula_core::slots::Value;
use opentabula_core::text::wrap;
use opentabula_core::usbprobe::{worth_reading, Moment};
use opentabula_script::fetch::{FetchEnv, MAX_BODY};
use opentabula_script::library::{Library, LOCAL_URL};
use opentabula_script::manifest::Manifest;
use opentabula_script::package::{Package, APPROVAL_WIDTH};
use opentabula_script::scene::SCENE_SLOTS;
use opentabula_script::scene::{self, Placed, SourceSpec};
use opentabula_script::secrets;
use opentabula_script::{run, run_fetch, Context, Limits, ZoneName};

const LAYOUT: &str = include_str!("../../../firmware/scripts/weather.lua");
/// Before the name of a place that is only a guess.
const NEAR: &str = "near ";
/// The name every device answers to; each also has its own, `opentabula-XXXX`.
const SHARED_NAME: &str = "opentabula";
const UPDATE_EVERY: Duration = Duration::from_secs(30 * 60);
const RETRY_EVERY: Duration = Duration::from_secs(2 * 60);
/// A forecast due this soon is fetched when the radio is on for a source anyway.
const FORECAST_TOLERANCE: i64 = 10 * 60;
/// A button down longer than this is taken to be stuck, and no longer keeps the device awake.
const STUCK_AFTER: Duration = Duration::from_secs(60);
const REFRESH_AT_MOST: Duration = Duration::from_secs(60);
/// How long the settings menu stays after "Fetch now" is done, to be read, and after it failed.
const CLOSE_AFTER_FETCH: Duration = Duration::from_secs(4);
const CLOSE_AFTER_FAILURE: Duration = Duration::from_secs(10);
/// 50 bits.
const AP_PASSWORD_LENGTH: usize = 10;
/// The calendar's key in flash, when the owner keeps it there: not a valid source id, so no
/// source can be handed it as its data set.
const KEPT_CALENDAR: &str = "!cal";
const CLOCK_SET_AFTER: i64 = 1_700_000_000;
/// A firmware image is a few megabytes: a slow line gets longer than other fetches.
const FIRMWARE_DOWNLOAD_AT_MOST: Duration = Duration::from_secs(5 * 60);
const CALENDAR_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most sources fetched in one go.
const MAX_BATCH: usize = 4;
/// An unanswered request to approve a new address lapses after this long.
const APPROVAL_LAPSES: Duration = Duration::from_secs(10 * 60);
/// How often the power is read while server mode is on.
const POWER_EVERY: Duration = Duration::from_secs(30);

/// What the web copy of the panel must hide.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Secrets {
    None,
    Settings,
    AccessPoint,
}

/// Shared between the drawing loop and the web server.
pub struct Shared {
    pub schedule: String,
    /// The shown scene's slot, and every slot's saved text.
    pub slot: usize,
    pub scene_texts: Vec<String>,
    /// The frame on the panel.
    pub shown: Vec<u8>,
    pub secrets: Secrets,
    pub slots: Value,
    pub screen_version: u32,
    pub ip: String,
    pub ssid: String,
    pub rssi: i32,
    pub place: String,
    pub last_update: String,
    pub calendar_stale: bool,
    pub script: String,
    pub page: &'static str,
    pub started: Instant,
    /// Open while the settings page is.
    pub access: AccessCode,
    /// Accepted from the web, not yet applied.
    pub pending: Option<Change>,
    pub access_point: bool,
    /// The access point: when a change or a preview last came, when a page last asked for
    /// anything, and when it came up.
    pub ap_used_at: Instant,
    pub ap_seen_at: Instant,
    pub ap_opened_at: Instant,
    pub calendar_set: bool,
    /// The calendar's events are kept in flash too.
    pub calendar_keep: bool,
    /// When the status bar shows.
    pub status_bar: StatusBar,
    /// Minutes until the home screen comes back after a button press; 0 for never.
    pub home_after: u64,
    /// The owner has chosen a location.
    pub location_set: bool,
    /// The place guessed, until someone confirms it or chooses another.
    pub location_guess: Option<String>,
    /// A change taken from `pending` is being applied.
    pub applying: bool,
    /// Seen just before the access point was opened: name, signal, whether it has a password.
    pub networks: Vec<(String, i8, bool)>,
    /// The panel's last refresh: "full" or "partial", and how long BUSY was held.
    pub last_refresh: String,
    pub last_calendar: String,
    /// Outcome of the last change of network from the web.
    pub wifi_change: Option<String>,
    /// The forecast place's offset from UTC, once there is a forecast.
    pub utc_offset: Option<i64>,
    /// That place's time zone name, once there is a forecast (for `ical.parse`).
    pub zone: String,
    /// This device's own name, without ".local".
    pub hostname: String,
    /// Volts at the battery, when read.
    pub battery: Option<f32>,
    /// The name chosen in the settings, without ".local".
    pub chosen_name: Option<String>,
    /// The scene on the screen; empty for the full-screen layout.
    pub scene: Vec<Placed>,
    /// The sources of the scene, and the data sets they have filled by id
    /// (including values starting with `_`, which widgets never see).
    pub sources: Vec<SourceSpec>,
    pub data: Value,
    /// How each source's last run went, by id.
    pub source_status: Value,
    /// When each source last ran, last worked and is next due, by id: `{last_try, last_ok,
    /// due}` in Unix seconds, nil when not known. For `/data.json`.
    pub source_times: Value,
    /// A fetch asked for on the web page: a source's id, or "" for all. Taken by the main loop.
    pub fetch_asked: Option<String>,
    /// When the last one was asked, to allow one a minute.
    pub fetch_asked_at: Option<Instant>,
    /// Hosts a source's `site` setting may use, approved on the device.
    pub approved_hosts: Vec<String>,
    /// The packages on the device, as `/packages.json` lists them, and what the
    /// last change to them came to.
    pub packages_info: Value,
    pub secrets_info: Value,
    pub package_note: String,
    /// Server mode: page apps under /apps/ and pushes at /data/ are answered. Needs mains power.
    pub server_mode: bool,
    pub on_mains: bool,
    pub server_note: String,
    /// The hash of each push source's key, by source id.
    pub push_keys: Vec<(String, String)>,
    /// The addresses of sources' `secret_site` settings: source id, then setting key, then the
    /// address. Only that source's fetch run reads them; never the web, a scene or the status.
    pub source_secrets: Value,
    /// The change waiting in `pending` came with the admin password and `X-Approve: 1`: if it
    /// makes the device ask a question, that is answered yes at once, as the top button would.
    pub pending_approved: bool,
    /// A page app or a push changed a data set: the main loop redraws.
    pub redraw: bool,
    /// The unused slot is being written, or holds an image that waits for the owner; nothing
    /// else may be written over it meanwhile.
    pub firmware_busy: bool,
    /// The running firmware's version and app slot, whether it is still on trial, and what the
    /// last update came to.
    pub firmware: (String, String),
    pub firmware_on_trial: bool,
    pub firmware_note: String,
    /// What page apps and pushes may still write to flash.
    pub write_budget: servermode::WriteBudget,
    /// The owner's choice of when to sleep, what keeps the device awake now, what started
    /// it, and counts since the last reset.
    pub sleep_policy: &'static str,
    pub awake_because: &'static str,
    pub woke: &'static str,
    pub sleep_counts: Counts,
    /// The hours without Wi-Fi, as chosen, and how the battery stands.
    pub quiet: String,
    pub charge: Charge,
    /// The last readings of the chip's temperature (tenths of a degree) and the room sensor,
    /// with when they were taken (UTC, 0 if the clock was not set).
    pub chip: Option<i16>,
    /// The panel controller's temperature, tenths of a degree.
    pub panel_temp: Option<i16>,
    pub room: Option<Climate>,
    pub read_at: i64,
    /// When a source last fetched, UTC seconds; 0 if not yet or without a clock.
    pub fetched_at: i64,
    /// Seconds since Wi-Fi was last on at that time, 0 if it was.
    pub wifi_off: Option<u16>,
    /// Readings not yet written to flash.
    pub readings: Vec<Reading>,
    /// The last two days of the log, as `sensorlog::history` gathers them for widgets.
    pub history: Value,
    /// The last days of the daily summary, as `dailylog::slot` gathers them for widgets.
    pub days: Value,
    /// When the battery last came off the charger, and its percent then, from the log.
    pub discharge: Option<(i64, i32)>,
    /// What the device is set to do on battery, for the estimate of the days left; set when
    /// the main screen is drawn.
    pub battery_use: Option<lifetime::Use>,
    /// On USB or mains power, as last drawn.
    pub powered: bool,
    /// A computer connected over USB, as last drawn.
    pub computer: bool,
    /// The chosen intervals, in seconds; no sensor interval means the log is off.
    pub sensor_every: Option<i64>,
    pub calendar_every: i64,
    /// Whether the chosen name is answered: "not set", "checking", "ok", or
    /// "in use by another device".
    pub name_state: String,
    /// There is room for an OEM setup; who made the one kept and their message, if there is one;
    /// what the last save of one came to; and whether this device starts from it (`Config::oem`).
    pub oem_room: bool,
    pub oem: Option<(String, String)>,
    pub oem_note: String,
    pub oem_start: bool,
    /// Other OpenTabula devices, and when each was last heard.
    pub peers: Vec<(opentabula_core::mdns::Peer, Instant)>,
}

impl Shared {
    /// What the scene still needs from the owner (`scene::todo`).
    fn todo(&self) -> Vec<Value> {
        let given = scene::Given {
            wifi: !self.ssid.is_empty(),
            location: self.location_set,
            calendar: self.calendar_set,
        };
        let secrets = self.secrets_info.get("settings").cloned().unwrap_or(Value::Nil);
        let mut todo = scene::todo(&self.sources, &self.scene, &secrets, given, &builtin::manifest);
        // What the screens not shown have not been told; when someone else chose them, all they need.
        let given = match self.oem_start && self.ssid.is_empty() {
            true => given,
            false => scene::Given { wifi: true, location: true, calendar: true },
        };
        for scene in self.scene_texts.iter().filter_map(|text| from_json(text)) {
            let (Ok(sources), Ok(placed)) = (scene::parse_sources(&scene), scene::parse(&scene)) else { continue };
            for item in scene::todo(&sources, &placed, &Value::Nil, given, &builtin::manifest) {
                if !todo.contains(&item) {
                    todo.push(item);
                }
            }
        }
        todo
    }

    /// A source of the saved scenes, by the name of its script; if several, one with `key` chosen.
    fn saved_source(&self, script: &str, key: &str) -> Option<SourceSpec> {
        let texts = self.scene_texts.iter().filter(|text| text.contains(script));
        let mut found: Vec<_> = texts.flat_map(|text| sources_of(text)).filter(|s| s.script.ends_with(script)).collect();
        let at = found.iter().position(|s| s.settings.get(key).is_some()).unwrap_or(0);
        (at < found.len()).then(|| found.swap_remove(at))
    }

    /// How the bin days are set, never the address itself; None if no screen shows them.
    fn bin_days(&self) -> Option<&'static str> {
        let source = self.saved_source("/bin-days.lua", "mode")?;
        let is = |item: &&Value| {
            item.get("id").and_then(Value::as_str) == Some(source.id.as_str())
                && item.get("key").and_then(Value::as_str) == Some("address")
                && item.get("set") != Some(&Value::Bool(false))
        };
        let lists = ["settings", "saved"].iter().filter_map(|name| self.secrets_info.get(name));
        let kept = lists.flat_map(|list| list.items()).any(|item| is(&item));
        Some(match source.settings.get("mode").and_then(Value::as_str) {
            Some("Look up my address") if kept => "address saved",
            Some("Look up my address") => "no address yet",
            Some("Type them in") => "typed in",
            _ => "not set",
        })
    }

    /// The one chosen, or "not set"; None if no screen shows fire danger.
    fn fire_district(&self) -> Option<String> {
        let source = self.saved_source("/cfa-fire.lua", "district")?;
        let district = source.settings.get("district").and_then(Value::as_str).filter(|d| *d != "Not set");
        Some(district.unwrap_or("not set").to_string())
    }

    /// Nil without room for one; `by` is Nil without a setup.
    fn oem_status(&self) -> Value {
        if !self.oem_room {
            return Value::Nil;
        }
        let mut status = Value::map();
        status
            .set("by", self.oem.as_ref().map(|o| o.0.as_str()))
            .set("message", self.oem.as_ref().map(|o| o.1.as_str()));
        status
    }

    /// Why everything saved may not be erased now; empty when it may.
    fn no_reset(&self) -> &'static str {
        if self.firmware_on_trial {
            // A restart would go back to the firmware before it, which may not know of the reset.
            "Not now: new firmware is on trial. Try again in a few minutes."
        } else if self.firmware_busy {
            "Not now: a firmware update is under way."
        } else {
            ""
        }
    }

    /// The access point has just come up, or counts as if it had.
    fn restart_access_point_clock(&mut self) {
        let now = Instant::now();
        (self.ap_used_at, self.ap_seen_at, self.ap_opened_at) = (now, now, now);
    }

    fn access_point_use(&self) -> rules::AccessPointUse {
        rules::AccessPointUse {
            since_change: self.ap_used_at.elapsed().as_secs(),
            since_seen: self.ap_seen_at.elapsed().as_secs(),
            open_for: self.ap_opened_at.elapsed().as_secs(),
        }
    }

    /// Whether the power lets the device serve ([`servermode::power_allows`]).
    pub fn may_serve(&self) -> bool {
        servermode::power_allows(self.on_mains, self.sleep_policy == Policy::Never.name())
    }

    /// Whether the screen holds private data: a calendar is set, or a shown widget reads a
    /// source whose manifest says `"private": true`.
    pub fn private_data(&self) -> bool {
        self.calendar_set || scene::reads_private(&self.sources, &self.scene, &builtin::manifest)
    }

    /// Whether any source of the scene is private, shown or not. A preview of another scene
    /// draws these data sets by id, so it needs the code as soon as there is one.
    pub fn holds_private_source(&self) -> bool {
        self.sources.iter().any(|source| {
            builtin::manifest(&source.script).and_then(|text| Manifest::parse(&text).ok()).is_some_and(|m| m.private)
        })
    }

    /// About how many days the battery has left on battery terms, plugged in or not; none
    /// without a reading.
    pub fn battery_left(&self) -> Option<Estimate> {
        let percent = battery::percent(self.battery?);
        let u = self.battery_use?;
        Some(lifetime::estimate(&board::BATTERY, percent, wall_clock(), self.discharge.filter(|_| wall_clock() != 0), &u))
    }

    /// The slots as the layout sees them, with their out-of-date flags.
    pub fn slots_for_drawing(&self) -> Value {
        self.slots_for_drawing_at(self.context().local_time)
    }

    /// The slots as they read at local time `local` (0 if the clock is not set).
    pub fn slots_for_drawing_at(&self, local: i64) -> Value {
        let mut slots = self.slots.clone();
        if let Some(calendar) = slots.get_mut("cal") {
            calendar.set("stale", self.calendar_stale);
        }
        // Ended events leave, and days move on, without fetching again.
        if let (Some(calendar), true) = (slots.get_mut("cal"), local != 0) {
            *calendar = redraw::calendar_at(calendar, local);
        }
        // What the board's own sensors last read; the room only with a sensor that answered.
        let read_at = match self.utc_offset {
            Some(offset) if self.read_at > 0 => updated_strings(self.read_at + offset).0,
            _ => String::new(),
        };
        let fetched_at = match self.utc_offset {
            Some(offset) if self.fetched_at > 0 => updated_strings(self.fetched_at + offset).0,
            _ => String::new(),
        };
        let best = sensorlog::best_temperature(self.room, self.panel_temp);
        let left = self.battery_left();
        let mut sensors = Value::map();
        sensors
            .set("battery_volts", self.battery.map(|v| (v as f64 * 100.0).round() / 100.0))
            .set("battery_percent", self.battery.map(|v| battery::percent(v) as i64))
            .set("battery_days", left.map(|e| (e.days * 10.0).round() / 10.0))
            .set("battery_days_from", left.map_or("", |e| if e.measured { "measured" } else { "settings" }))
            .set("powered", self.powered)
            .set("computer", self.computer)
            .set("chip_temp", self.chip.map(tenths))
            .set("panel_temp", self.panel_temp.map(tenths))
            // The room's temperature as best known: never the chip's.
            .set("temp", best.map(|(t, _)| tenths(t)))
            .set("temp_from", best.map_or("", |(_, from)| from))
            // Wi-Fi warms the chip.
            .set("wifi_on", self.wifi_off == Some(0))
            .set("wifi_off_s", self.wifi_off.map(i64::from))
            // The last connection's signal, and how the last fetch went ("ok", or "failed: ...").
            .set("wifi_rssi", (self.rssi != 0).then_some(i64::from(self.rssi)))
            // The saved screens as the buttons go through them, and the one shown; counted from 1.
            .set("screen", self.slot as i64 + 1)
            .set("screens", self.screens())
            .set("last_fetch", self.last_update.as_str())
            .set("fetched_at", fetched_at.as_str())
            .set("read_at", read_at.as_str())
            .set("history", self.history.clone())
            .set("days", self.days.clone());
        slots.set("sensors", sensors);
        if let Some(climate) = self.room {
            let mut room = Value::map();
            room.set("temp", tenths(climate.temperature))
                .set("humidity", f64::from(climate.humidity) / 10.0)
                .set("read_at", read_at.as_str());
            slots.set("room", room);
        }
        slots.set("page", scene::page_slot(&self.sources, &builtin::manifest, self.server_mode, &self.ip));
        slots
    }

    fn screens(&self) -> Value {
        let row = scenesched::row(&held(&self.scene_texts));
        Value::from(row.into_iter().map(|slot| Value::from(slot as i64 + 1)).collect::<Vec<_>>())
    }

    pub fn context(&self) -> Context {
        let now = net::unix_time() as i64;
        let local_time = match self.utc_offset {
            Some(offset) if now > CLOCK_SET_AFTER => now + offset,
            _ => 0,
        };
        let (battery_volts, battery_percent) = match self.battery {
            Some(v) => (v, battery::percent(v)),
            None => (0.0, -1),
        };
        Context {
            local_time,
            utc_offset: self.utc_offset.unwrap_or(0),
            zone: ZoneName::new(&self.zone),
            battery_volts,
            battery_percent,
            ..Default::default()
        }
    }

    pub fn status(&self) -> Value {
        // A script's error message could quote the private data it was drawing.
        let script = if self.private_data() && self.script.starts_with("error") {
            "error (shown on the screen)"
        } else {
            self.script.as_str()
        };
        let mut status = Value::map();
        status
            .set("firmware", "rust")
            .set("firmware_version", self.firmware.0.as_str())
            .set("firmware_slot", self.firmware.1.as_str())
            .set("firmware_on_trial", self.firmware_on_trial)
            .set("firmware_note", self.firmware_note.as_str())
            .set("page", self.page)
            .set("screen_version", self.screen_version as i64)
            .set("hostname", self.hostname.as_str())
            .set("name", self.chosen_name.as_deref())
            .set("name_state", self.name_state.as_str())
            .set("access_point", self.access_point)
            .set("ip", self.ip.as_str())
            .set("ssid", self.ssid.as_str())
            .set("rssi", self.rssi as i64)
            .set("place", self.place.as_str())
            .set("last_update", self.last_update.as_str())
            .set("script", script)
            .set("calendar", self.last_calendar.as_str())
            .set("calendar_set", self.calendar_set)
            .set("calendar_keep", self.calendar_keep)
            .set("status_bar", self.status_bar.name())
            .set("home_after", if self.home_after == 0 { "never".to_string() } else { self.home_after.to_string() })
            .set("todo", self.todo())
            .set("bin_days", self.bin_days())
            .set("fire_district", self.fire_district())
            .set("location_set", self.location_set)
            .set("location_guess", self.location_guess.as_deref())
            .set("clock_set", self.utc_offset.is_some() && wall_clock() > 0)
            .set("oem", self.oem_status())
            .set("oem_note", self.oem_note.as_str())
            .set("oem_start", self.oem_start)
            .set("busy", self.pending.is_some() || self.applying)
            .set("last_refresh", self.last_refresh.as_str())
            .set("sources", self.source_status.clone())
            .set("package", self.package_note.as_str())
            .set("server_mode", self.server_mode)
            .set("server_note", self.server_note.as_str())
            .set("private", self.private_data())
            .set("password_set", self.access.password_set())
            .set("battery_percent", self.battery.map(|v| battery::percent(v) as i64))
            .set("battery_volts", self.battery.map(|v| (v as f64 * 100.0).round() / 100.0))
            .set("battery_days", self.battery_left().map(|e| (e.days * 10.0).round() / 10.0))
            .set("battery_days_from", self.battery_left().map_or("", |e| if e.measured { "measured" } else { "settings" }))
            .set("powered", self.powered)
            .set("computer", self.computer)
            .set("uptime_s", self.started.elapsed().as_secs() as i64)
            .set("sleep", self.sleep_policy)
            .set("quiet", self.quiet.as_str())
            .set("schedule", self.schedule.as_str())
            .set("charge", self.charge.name())
            .set("awake_because", self.awake_because)
            .set("woke", self.woke)
            .set("timer_wakes", self.sleep_counts.timer_wakes)
            .set("button_wakes", self.sleep_counts.button_wakes)
            .set("last_sleep_s", self.sleep_counts.last_sleep_s)
            .set("last_awake_ms", self.sleep_counts.last_awake_ms)
            .set("sensor_wakes", self.sleep_counts.sensor_wakes)
            .set("chip_celsius", self.chip.map(tenths))
            .set("panel_celsius", self.panel_temp.map(tenths))
            .set("wifi_off_s", self.wifi_off.map(i64::from))
            .set("room_celsius", self.room.map(|c| tenths(c.temperature)))
            .set("room_humidity", self.room.map(|c| f64::from(c.humidity) / 10.0))
            .set("sensor_every_s", self.sensor_every)
            .set("calendar_every_s", self.calendar_every)
            .set("wifi_change", self.wifi_change.as_deref().map(Value::from).unwrap_or(Value::Nil));
        status
    }
}

fn tenths(value: i16) -> f64 {
    f64::from(value) / 10.0
}

/// The wall clock for a reading: seconds since 1970, or 0 if it was never set.
fn wall_clock() -> i64 {
    let now = net::unix_time() as i64;
    if now > CLOCK_SET_AFTER {
        now
    } else {
        0
    }
}

/// The panel controller's temperature, tenths of a degree; `None` if it did not answer. Without
/// powering the panel on: the temperature command takes its own reading (tried on the board:
/// the same answer, in 170 ms against 360 ms).
fn read_panel_temperature(panel: &mut Panel) -> Option<i16> {
    panel.read_temperature(false).ok().and_then(sensorlog::panel_tenths)
}

fn reading(
    why: Why,
    volts: Option<f32>,
    chip: Option<i16>,
    panel: Option<i16>,
    room: Option<Climate>,
    counts: &Counts,
    wifi_off: Option<u16>,
) -> Reading {
    // Only a sleep that this reading ends has an awake time before it.
    let awake_ms = if matches!(why, Why::Timer | Why::Button | Why::Sensor) { counts.last_awake_ms } else { 0 };
    Reading {
        at: wall_clock() as u32,
        millivolts: volts.map_or(0, |v| (v * 1000.0).round() as u16),
        chip,
        panel,
        why,
        awake_before: (awake_ms / 100).clamp(0, i64::from(u16::MAX)) as u16,
        room,
        wifi_off,
        totals: Some(counts.totals(sleep::awake_ms(), net::radio_ms())),
    }
}

/// Writes the readings held in memory to flash. If that fails they are held, the oldest
/// dropped once there are many.
fn flush_readings(readings: &mut Vec<Reading>) {
    if readings.is_empty() {
        return;
    }
    if keep::append_readings(readings) {
        readings.clear();
    } else {
        info!("sensors: cannot write the log");
        let excess = readings.len().saturating_sub(4 * sensorlog::BATCH);
        readings.drain(..excess);
    }
}

/// Whether a charger is there, looked at once: the power pin, else the USB data lines.
fn usb_power() -> bool {
    powerpin::read().power().unwrap_or_else(|| usbprobe::probe().verdict().charger())
}

/// A timer wake that is only for a sensor reading does that and nothing else: no Wi-Fi,
/// layout or panel. Returns if this wake is for more, or something about the power has
/// changed that the screen or the owner should know of.
fn sensor_wake(
    carried: &Carried,
    config: &store::Config,
    battery: &mut Option<battery::Battery>,
    sensors: &mut sensors::Sensors,
    panel: &mut Panel,
    buttons: u64,
) {
    if sensorlog::every(&config.sensors, false).is_none() {
        return;
    }
    let slept = carried.slept(sleep::clock());
    // A screen that shows readings is drawn again with each new one.
    if carried.uses.sensors || !rules::reading_only(slept, carried.other_due) {
        return;
    }
    let measured = battery.as_mut().and_then(|b| b.volts());
    let volts = carried.test_millivolts.map(|mv| mv as f32 / 1000.0).or(measured);
    let high = volts.is_none() || sleep::usb_host() || usb_power();
    let mut watch = carried.charge;
    let charge = watch.observe(&board::BATTERY, volts, high, sleep::clock());
    // A charger appeared, or the battery's state changed.
    if (high && !carried.high_power) || charge != carried.charge.charge {
        return;
    }
    let chip = sensors::chip_temperature();
    let panel_temp = read_panel_temperature(panel);
    let room = if config.room { sensors.room() } else { None };
    let mut next = carried.clone();
    let wifi_off = sensorlog::wifi_age(carried.wifi_age.map(|age| age + slept));
    next.counts.sensor_wakes += 1;
    next.readings.push(reading(Why::Sensor, volts, chip, panel_temp, room, &next.counts, wifi_off));
    if next.readings.len() >= sensorlog::BATCH || charge != Charge::Fine {
        flush_readings(&mut next.readings);
    }
    // Ages count from when the rest was saved: this reading was taken `slept` seconds after.
    next.reading_age = Some(-slept);
    next.charge = watch;
    next.counts.last_awake_ms = sleep::awake_ms();
    next.counts.awake_ms += next.counts.last_awake_ms;
    let left = carried.other_due - carried.slept(sleep::clock());
    let every = sensorlog::every(&config.sensors, high).unwrap_or(sensorlog::DEFAULT_EVERY);
    let Some(seconds) = rules::sleep_for(&[left, every]) else {
        return;
    };
    println!("sensors: read, asleep again for {seconds} s");
    if let Err(e) = sleep::enter(&next, seconds, buttons) {
        println!("sleep: cannot sleep: {e}");
    }
}

/// Every slot's saved text, the shown one included. Slot 0 is always a scene (empty text:
/// the built-in Weather); another slot with an empty text holds none.
fn scene_texts(config: &store::Config) -> Vec<String> {
    let mut texts = config.scenes.to_vec();
    texts[config.slot] = config.scene.clone();
    texts
}

/// Which slots hold a scene; the first always does.
fn held(texts: &[String]) -> Vec<bool> {
    texts.iter().enumerate().map(|(i, text)| i == 0 || !text.is_empty()).collect()
}

/// Whether a posted scene is to be shown, not only kept: unless it says `"show": false`.
fn shows(scene: Option<&Value>) -> bool {
    !matches!(scene.and_then(|v| v.get("show")), Some(Value::Bool(false)))
}

/// Whether the sources' settings of a posted scene are meant for the other saved scenes too (`"share": true`).
fn shares(scene: Option<&Value>) -> bool {
    matches!(scene.and_then(|v| v.get("share")), Some(Value::Bool(true)))
}

/// The saved scenes besides `into` that change when its `sources`' settings go for all: slot and new text.
pub fn share_settings(texts: &[String], into: usize, sources: &[SourceSpec]) -> Result<Vec<(usize, String)>, String> {
    let mut out = Vec::new();
    for (slot, text) in texts.iter().enumerate().filter(|(slot, text)| *slot != into && !text.is_empty()) {
        // One that cannot be read is left as it is.
        let Some(Ok((mut others, placed))) = from_json(text).map(|v| check_scene(&v)) else { continue };
        if scene::take_settings(&mut others, sources) {
            let text = scene::format_scene(&others, &placed);
            check_scene(&from_json(&text).ok_or("not JSON")?).map_err(|e| format!("screen {}: {e}", slot + 1))?;
            out.push((slot, text));
        }
    }
    Ok(out)
}

fn sources_of(text: &str) -> Vec<SourceSpec> {
    let Some(value) = from_json(text) else {
        return Vec::new();
    };
    let value = scene::use_current_sources(&value).unwrap_or(value);
    let value = scene::use_forecast_source(&value, &builtin::manifest).unwrap_or(value);
    scene::parse_sources(&value).unwrap_or_default()
}

/// `map` without `key`.
fn without(map: &Value, key: &str) -> Value {
    match map {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| k != key).cloned().collect()),
        other => other.clone(),
    }
}

/// The picture buffer: the frame (black and white, as the panel's 0x13 buffer), then its tone
/// plane (the 0x10 buffer) for grey. See docs/grey.md.
pub const PLANES: usize = 2 * FRAME_BYTES;

/// Frames pushed toward black for white, light grey, dark grey and black (panel.rs). Tried
/// on one board at room temperature: four distinct shades.
const GREY_FRAMES: [u8; 4] = [0, 4, 10, 24];
/// VCOM for the grey refresh (0x82): near 0 V (-0.1 V by the usual steps; not checked in a
/// datasheet). 0x26 left white a little grey on the board; 0x00 was whiter (2026-12-23).
const GREY_VCOM: u8 = 0x00;
/// Frames driving to white in the grey refresh (panel.rs), 24 or more.
const GREY_DRIVE: u8 = 24;

/// Whether a picture buffer has grey in it.
fn has_grey(planes: &[u8]) -> bool {
    planes.len() == PLANES && canvas::has_grey(&planes[..FRAME_BYTES], &planes[FRAME_BYTES..])
}

/// Draws the layout script's picture of `slots`; on an error, a screen saying
/// so. Returns the summary for the status page.
pub fn render_main(
    frame: &mut [u8],
    slots: &Value,
    data: &Value,
    context: Context,
    placed: &[Placed],
) -> (String, Uses) {
    if !placed.is_empty() {
        // A widget that fails shows its error in its own box; the rest draw.
        let outcome = draw_scene(placed, frame, slots, data, context);
        return if outcome.ok {
            let uses = Uses::from_read(outcome.read.iter().map(String::as_str));
            (format!("ok, {} widgets, {} ms, {} bytes", placed.len(), outcome.milliseconds, outcome.peak_memory), uses)
        } else {
            // A widget that failed may not have got as far as reading: fetch everything.
            (format!("error: {}", outcome.error.trim_end()), Uses::default())
        };
    }
    let outcome = run(LAYOUT, "weather.lua", frame, slots, context, Limits::default());
    if outcome.ok {
        scene::mark_serving(frame, &[], slots);
        let uses = Uses::from_read(outcome.read.iter().map(String::as_str));
        return (format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory), uses);
    }
    // Never leave a blank or half-drawn screen.
    let mut canvas = Canvas::planes(frame);
    canvas.clear(White);
    canvas.text(find_font("bold32").unwrap(), 24, 24, "Script error", Black, Align::Left, 0);
    canvas.text(find_font("sans18").unwrap(), 24, 90, &outcome.error, Black, Align::Left, 752);
    scene::mark_serving(frame, &[], slots);
    (format!("error: {}", outcome.error), Uses::default())
}

/// Draws a scene of built-in widgets.
pub fn draw_scene(
    placed: &[Placed],
    frame: &mut [u8],
    slots: &Value,
    data: &Value,
    context: Context,
) -> opentabula_script::Outcome {
    let library = |script: &str, name: &str| builtin::library(script, name);
    scene::draw(
        placed,
        frame,
        slots,
        data,
        context,
        Limits::default(),
        &builtin::widget,
        &builtin::manifest,
        Some(&library),
    )
}

/// Checks a scene: inside the grid, no overlap, built-in widgets and sources
/// only, each widget at least its smallest size, settings that fit the
/// manifests, inputs linked to data of the kind they accept. Sources that
/// serve pages or take pushes are not on this device yet.
pub fn check_scene(scene_value: &Value) -> Result<(Vec<SourceSpec>, Vec<Placed>), String> {
    let renewed = scene::use_current_sources(scene_value);
    let scene_value = renewed.as_ref().unwrap_or(scene_value);
    // A scene that read the forecast the firmware used to fetch gets the Lua source instead.
    let moved = scene::use_forecast_source(scene_value, &builtin::manifest);
    let scene_value = moved.as_ref().unwrap_or(scene_value);
    let placed = scene::parse(scene_value)?;
    for p in &placed {
        if builtin::widget(&p.script).is_none() {
            return Err(format!("{} is not a widget on this device", p.script));
        }
    }
    let sources = scene::parse_sources(scene_value)?;
    for s in &sources {
        if !builtin::has_source(&s.script) {
            return Err(format!("{} is not a source on this device", s.script));
        }
        let manifest = Manifest::parse(&builtin::manifest(&s.script).unwrap_or_default())?;
        if !(manifest.fetch || manifest.pages || manifest.push) {
            return Err(format!("{}: it fetches nothing, serves no pages and takes no pushes", s.script));
        }
    }
    scene::validate_scene(&sources, &placed, &builtin::manifest)
}

/// The hosts a scene's sources would contact through `site` settings that are
/// not approved yet, as (source id, host).
pub fn new_hosts(sources: &[SourceSpec], approved: &[String]) -> Vec<(String, String)> {
    scene::new_hosts(sources, approved, &builtin::manifest)
}

/// The welcome as it first shows.
const WELCOME: Menu = Menu { page: Page::Welcome, at: 0, oem: false };

/// What waits for the owner to hold the top button.
enum Question {
    /// Let a scene's sources contact new addresses.
    Hosts {
        /// The scene to apply, as JSON.
        scene: String,
        /// (source id, host)
        hosts: Vec<(String, String)>,
        /// Where the scene is to be kept.
        slot: usize,
        /// Whether to go to it.
        show: bool,
        /// Whether its sources' settings go for the other saved scenes too.
        share: bool,
    },
    /// Keep a package file and let it run.
    Package {
        library: Library,
        package: Box<Package>,
        bytes: Vec<u8>,
        host: String,
        update: bool,
        /// What approving it allows, as the lines of the page (`Package::approval`).
        allows: Vec<String>,
    },
    /// Turn on server mode: the device then answers anyone on the network.
    ServerMode,
    /// Start the uploaded firmware.
    Firmware(FirmwareOffer),
    /// Give a saved secret to a source that is not what it was entered for.
    Relink { source: String, key: String, from: String, to: String },
}

struct Approval {
    question: Question,
    since: Instant,
}

fn waiting_note(package: &Package) -> String {
    format!("{} {}: waiting for you to hold the top button", package.name, package.version)
}

/// A QR code for the firmware's own pages; none if the text is too long.
fn qr(text: &str) -> opentabula_core::pages::QrCode {
    opentabula_core::qr::encode(text.as_bytes(), opentabula_core::qr::Ecc::Medium).unwrap_or_default()
}

/// Days since 1970 to (year, month, day), and the weekday (0 = Sunday).
fn civil(days: i64) -> (i64, u32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    let weekday = (days + 4).rem_euclid(7) as u32;
    (year, month, day, weekday)
}

/// "09:30" and "Sat 28 Nov" for a local time.
/// The context with the battery at `millivolts` (None: not known), so that a picture drawn
/// with it can be drawn again exactly.
fn with_battery(mut context: Context, millivolts: Option<i64>) -> Context {
    (context.battery_volts, context.battery_percent) = match millivolts {
        Some(mv) => (mv as f32 / 1000.0, battery::percent(mv as f32 / 1000.0)),
        None => (0.0, -1),
    };
    context
}

/// The guessed place's name, without the "near" it is shown with.
fn guessed_place(config: &store::Config) -> Option<String> {
    config.location_guess.then(|| config.place.strip_prefix(NEAR).unwrap_or(&config.place).to_string())
}

fn updated_strings(local: i64) -> (String, String) {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, month, day, weekday) = civil(local.div_euclid(86_400));
    let seconds = local.rem_euclid(86_400);
    (
        format!("{:02}:{:02}", seconds / 3600, seconds % 3600 / 60),
        format!("{} {} {}", DAYS[weekday as usize], day, MONTHS[month as usize - 1]),
    )
}

/// The device's own network while it is up.
struct AccessPoint {
    ssid: String,
    password: String,
    /// For example why the last network was not joined.
    message: String,
}

/// Where fetch runs keep their data: flash, merged with what page apps and pushes kept
/// while the run was under way, and in memory at the same time, so neither undoes the other.
struct FetchStore(Arc<Mutex<Shared>>);

impl schedule::DataStore for FetchStore {
    fn load(&self, key: &str) -> Option<(Value, i64)> {
        keep::load(key)
    }

    fn save(&mut self, key: &str, value: &Value, at: i64) -> Result<bool, String> {
        schedule::DataStore::save(&mut keep::Store, key, value, at)
    }

    fn remove(&mut self, key: &str) {
        keep::remove(key)
    }

    fn commit(&mut self, key: &str, base: &Value, new: &Value, at: i64) -> Result<schedule::Commit, String> {
        let _data = keep::lock_data();
        let done = schedule::commit(self, key, base, new, at)?;
        if let (schedule::Commit::Kept(_), Some((set, _))) = (done, keep::load(key)) {
            let mut s = self.0.lock().unwrap();
            let id = s.sources.iter().find(|spec| schedule::store_key(&spec.id) == key).map(|spec| spec.id.clone());
            if let Some(id) = id {
                s.data.set(&id, set);
            }
        }
        Ok(done)
    }
}

type Panel = panel::Panel<'static>;

struct Device {
    config: store::Config,
    shared: Arc<Mutex<Shared>>,
    net: Option<net::Net>,
    panel: Panel,
    frame: Vec<u8>,
    battery: Option<battery::Battery>,
    /// Mains or battery, judged over several readings.
    power: servermode::PowerWatch,
    power_read_at: Instant,
    /// The time zone's name, from the forecast source's data, for the calendar.
    zone: String,
    /// When the calendar in the slot was got, and how old it was then (it may have been
    /// carried across sleep).
    calendar_got: Option<(Instant, Duration)>,
    drawn_stale: bool,
    drawn_once: bool,
    /// Grey drawn and shown (docs/grey.md); `grey off` on the console, to compare, until a reset.
    grey_on: bool,
    /// The picture on the panel (`rules::picture_hash`), if one has reached it.
    picture: Option<u64>,
    /// The web copy of the panel has been drawn since this start or wake.
    web_copy: bool,
    /// What `frame` holds that the web copy must hide. It reaches `Shared` only with the
    /// frame itself: set at once, it unhid the settings page's code in the old copy while
    /// the next page was being drawn (seen 2026-12-15).
    frame_secrets: Secrets,
    /// When the panel was last refreshed, and how long ago that was then.
    refreshed: Option<(Instant, Duration)>,
    /// The same for its last full refresh, and the partial ones since.
    full_at: Option<(Instant, Duration)>,
    partials: u32,
    /// The local time and battery (millivolts) the main screen was last drawn with.
    drawn_with: Option<(i64, Option<i64>)>,
    /// Whether no network was set when the main screen was last drawn.
    drawn_without_network: bool,
    /// When time alone next changes the screen.
    redraw_at: Option<Instant>,
    /// Until when the status bar shows after a press; gone after a sleep.
    bar_until: Option<Instant>,
    /// This start was a wake on the timer.
    timer_woke: bool,
    /// Whether a computer was connected, and whether on any power, when the screen was last drawn;
    /// `None` until it is.
    power_drawn: Option<(bool, bool)>,
    /// After a reset, or a wake by something plugged into USB: when to look at what is there,
    /// once a computer has had time to connect. `None` after that.
    look_at_usb: Option<Instant>,
    charge: ChargeWatch,
    charge_changed: bool,
    /// A console test: the battery voltage to pretend.
    test_millivolts: Option<i64>,
    /// `usbprobe on`: read the USB data lines with each battery reading while no computer is
    /// seen, and log what they say when it changes. Lost on a reset or sleep.
    usb_probe_auto: bool,
    /// The last power reading found some: a computer, a charger that can be told, or no battery.
    high_power: bool,
    /// What the power pin last said (`powerpin`).
    power_pin: Option<PowerPin>,
    /// Whether a computer was connected at that reading.
    usb_host_read: bool,
    /// The last reading of the lines, and when.
    usb_probe_last: Option<(opentabula_core::usbprobe::Lines, Instant)>,
    /// While a wake's fetches run: the screen is drawn once, after them.
    holding_draw: bool,
    draw_wanted: bool,
    /// This start was not a wake from sleep.
    fresh_start: bool,
    pressed_at: Option<Instant>,
    /// A button, the console or a change from the web: for the settings page's idle time.
    used_at: Instant,
    /// A console test: sleeps left as if on battery, and the longest each may be.
    test_left: u32,
    test_seconds: i64,
    /// A frame has reached the panel since the start: part of new firmware's trial.
    panel_ok: bool,
    show_settings: bool,
    /// The page and row of the settings menu, while it is open.
    menu: Menu,
    /// Screens of an OEM setup whose addresses are still to be asked about.
    oem_ask: Vec<usize>,
    /// When a browser first said hello, for the welcome; empty before.
    met: String,
    /// Which sample screen shows before the device is set up; counts on past either end.
    sample: isize,
    /// A fetch asked for on the settings menu: it says "fetching now" there
    /// until the sources have run.
    fetching: bool,
    /// When the settings menu closes by itself and the home screen shows: some seconds after a
    /// "Fetch now" chosen there is done. Any press before stops it.
    close_at: Option<Instant>,
    /// When the home screen comes back, after a button left it.
    home_at: Option<Instant>,
    ap: Option<AccessPoint>,
    next_calendar: Instant,
    calendar_failures: u32,
    /// The built-in data the screen read when last drawn: only that is fetched on schedule.
    uses: Uses,
    sensors: sensors::Sensors,
    /// When Wi-Fi was last seen on, and how long ago that was then.
    wifi_seen: Option<(Instant, Duration)>,
    /// When the sensors were last read for the log, and how long ago that was then.
    last_reading: Option<(Instant, Duration)>,
    /// The sources that fetch, with when each ran (`opentabula_core::schedule`).
    jobs: Vec<Job>,
    /// The schedule's steady clock starts here.
    epoch: Instant,
    next_sources: Option<Instant>,
    approval: Option<Approval>,
    /// A question came up since the buttons were last read.
    new_question: bool,
    /// The packages the owner added, and their approvals.
    library: Library,
    /// Presses typed on the USB console (`button top hold`), for the loop to treat
    /// as the buttons' own: top, middle, bottom.
    injected: [Option<PressEvent>; 3],
    /// A package file arriving over the console: its size, and what has come.
    incoming: Option<(usize, Vec<u8>)>,
}

impl Device {
    fn calendar_stale(&self) -> bool {
        self.uses.calendar
            && self.calendar_got.is_some_and(|(at, age)| at.elapsed() + age >= self.calendar_stale_after())
    }

    fn calendar_every(&self) -> i64 {
        fetchplan::calendar_every(&self.config.calendar_every)
    }

    fn calendar_stale_after(&self) -> Duration {
        Duration::from_secs(fetchplan::stale_after(self.calendar_every()) as u64)
    }

    fn calendar_wanted(&self) -> bool {
        !self.config.calendar.is_empty() && self.uses.calendar
    }

    /// Makes the calendar and the sources due at once.
    fn fetch_soon(&mut self) {
        self.next_calendar = Instant::now();
        for job in &mut self.jobs {
            job.status = Default::default();
        }
        self.next_sources = (!self.jobs.is_empty()).then(Instant::now);
        self.publish_jobs();
    }

    /// When each source last ran and is next due, for `/data.json`, in Unix seconds.
    fn publish_jobs(&self) {
        let (now, wall) = (self.clock(), wall_clock());
        let unix = |at: Option<i64>| match at {
            Some(at) if wall > 0 && at != i64::MIN => Value::from(wall - (now - at)),
            _ => Value::Nil,
        };
        let mut times = Value::map();
        for job in &self.jobs {
            let mut entry = Value::map();
            let due = job.due_at().max(now);
            entry.set("last_try", unix(job.status.last_attempt)).set("last_ok", unix(job.status.last_success)).set("due", unix(Some(due)));
            times.set(&job.id, entry);
        }
        self.shared().source_times = times;
    }

    /// A fetch asked for on the web page: that source now, or everything with "".
    fn fetch_now(&mut self, id: &str) {
        if id.is_empty() {
            info!("web: fetch everything now");
            return self.fetch_all();
        }
        info!("web: fetch {id} now");
        // Due at once; when it last worked is kept.
        for job in self.jobs.iter_mut().filter(|job| job.id == id) {
            job.status.last_attempt = None;
            job.status.failures = 0;
        }
        self.next_sources = Some(Instant::now());
        self.publish_jobs();
    }

    /// Fetches both now, whatever the screen shows: the owner asked, or what they are fetched
    /// with has changed.
    fn fetch_all(&mut self) {
        self.fetch_soon();
        self.update_due(true, false);
    }

    /// What the screen turned out to read. Data it now needs and has not had lately is
    /// fetched soon.
    fn note_uses(&mut self, uses: Uses) {
        let before = std::mem::replace(&mut self.uses, uses);
        if uses.calendar && !before.calendar {
            let age = self.calendar_got.map(|(at, age)| at.elapsed() + age);
            let wait = age.map_or(0, |age| self.calendar_every() - age.as_secs() as i64);
            self.next_calendar = self.instant_in(wait.max(0));
        }
    }

    // ------------------------------------------------------------ sensors

    fn wifi_on(&self) -> bool {
        self.ap.is_some() || self.net.as_ref().is_some_and(|n| n.connected())
    }

    /// Seconds since Wi-Fi was last on, 0 while it is.
    fn wifi_age(&mut self) -> Option<i64> {
        if self.wifi_on() {
            self.wifi_seen = Some((Instant::now(), Duration::ZERO));
            return Some(0);
        }
        self.wifi_seen.map(|(at, age)| (at.elapsed() + age).as_secs() as i64)
    }

    /// Reads the sensors for the status page and the `sensors` and `room` slots, the panel's
    /// temperature too (about 170 ms; nothing shows on the screen).
    fn read_sensors(&mut self) {
        self.read_battery();
        let wifi_off = sensorlog::wifi_age(self.wifi_age());
        let chip = sensors::chip_temperature();
        let panel_temp = read_panel_temperature(&mut self.panel);
        let room = if self.config.room { self.sensors.room() } else { None };
        let mut s = self.shared();
        s.chip = chip;
        s.panel_temp = panel_temp;
        s.room = room;
        s.read_at = wall_clock();
        s.wifi_off = wifi_off;
    }

    /// Reads them for the log, too.
    fn take_reading(&mut self, why: Why) {
        self.read_sensors();
        self.last_reading = Some((Instant::now(), Duration::ZERO));
        let low = self.charge.charge != Charge::Fine;
        let mut s = self.shared();
        if s.sensor_every.is_none() {
            return;
        }
        let reading = reading(why, s.battery, s.chip, s.panel_temp, s.room, &s.sleep_counts, s.wifi_off);
        s.readings.push(reading);
        // With the battery running down, nothing waits in memory.
        if s.readings.len() >= sensorlog::BATCH || low {
            flush_readings(&mut s.readings);
        }
        let mut log = keep::readings();
        log.extend_from_slice(&s.readings);
        s.history = sensorlog::history(&log, wall_clock());
        s.discharge = lifetime::discharge_start(&board::BATTERY, &log);
        // Finished days not yet summarised, from the readings still in the log.
        let now = wall_clock();
        if now != 0 {
            let offset = s.utc_offset.unwrap_or(0);
            let today = dailylog::day_of(now as u32, offset);
            let mut days = keep::days();
            let new = dailylog::summarize(&log, offset, days.last().map(|d| d.day), today);
            if !new.is_empty() {
                if keep::append_days(&new) {
                    info!("sensors: {} day(s) summarised", new.len());
                    days.extend(new);
                } else {
                    info!("sensors: cannot write the daily summary");
                }
            }
            s.days = dailylog::slot(&days, today);
        }
    }

    /// Seconds until the log wants its next reading; `None` if the log is off.
    fn reading_due(&self) -> Option<i64> {
        let every = self.shared().sensor_every?;
        let age = self.last_reading.map(|(at, age)| (at.elapsed() + age).as_secs() as i64);
        Some(sensorlog::due_in(age, every))
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    fn read_battery(&mut self) {
        let measured = self.battery.as_mut().and_then(|b| b.volts());
        let volts = self.test_millivolts.map(|mv| mv as f32 / 1000.0).or(measured);
        // With a pretended voltage a computer does not count as power; a charger does.
        self.usb_host_read = sleep::usb_host();
        let usb = self.test_millivolts.is_none() && self.usb_host_read;
        // The voltage says nothing sure about power: full and plugged in it falls slowly, and on
        // battery it can sit still for hours (docs/boards/seeed-ee04/power.md). No battery to read: powered.
        let powered = usb || volts.is_none() || self.charger_on_usb(volts);
        self.high_power = powered;
        self.power_read_at = Instant::now();
        let on_mains = self.power.observe(powered, self.epoch.elapsed().as_secs());
        let before = self.charge.charge;
        let charge = self.charge.observe(&board::BATTERY, volts, powered, sleep::clock());
        if charge != before {
            println!("battery: {}", charge.name());
            self.charge_changed = true;
            if before == Charge::Empty {
                self.fetch_soon();
            }
        }
        let turn_off = {
            let mut s = self.shared();
            s.battery = volts;
            s.charge = charge;
            s.on_mains = on_mains;
            s.sensor_every = sensorlog::every(&self.config.sensors, on_mains);
            // Just started, the USB port has not been looked at yet: not a sign of battery.
            let unsure = self.look_at_usb.is_some();
            let off = s.server_mode && !unsure && !servermode::stays_on(s.server_mode, s.may_serve());
            if off {
                s.server_mode = false;
                s.server_note = servermode::TURNED_OFF_ON_BATTERY.into();
            }
            off
        };
        if turn_off {
            println!("server mode: turned off, the device is on battery");
            self.config.server_mode = false;
            self.save();
        }
    }

    /// Sets or removes the admin password and keeps its salted hash. `None` removes it. The
    /// password is never printed or kept.
    fn set_admin_password(&mut self, password: Option<String>) {
        let record = match password {
            Some(password) => {
                // The radio must be on for the random salt to be unpredictable.
                if let Some(net) = &mut self.net {
                    net.warm_up_radio();
                }
                let mut salt = [0u8; opentabula_core::password::SALT_LENGTH];
                for chunk in salt.chunks_mut(4) {
                    chunk.copy_from_slice(&net::random().to_le_bytes());
                }
                match opentabula_core::password::PasswordRecord::new(&password, salt) {
                    Ok(record) => Some(record),
                    Err(e) => {
                        println!("password: {e}");
                        return;
                    }
                }
            }
            None => None,
        };
        self.config.admin_password = record.as_ref().map(|r| r.to_text()).unwrap_or_default();
        self.save();
        self.shared().access.set_password(record.clone());
        println!("admin password: {}", if record.is_some() { "set" } else { "removed" });
    }

    /// Turns server mode on or off and keeps the choice. Turning it on puts the page
    /// widget on the screen if the scene has a page app and a free cell.
    fn set_server_mode(&mut self, on: bool) {
        self.config.server_mode = on;
        if on {
            let added = {
                let mut s = self.shared();
                let added = scene::add_page_widget(&s.sources, &s.scene, &builtin::manifest);
                added.map(|placed| {
                    let text = scene::format_scene(&s.sources, &placed);
                    s.scene = placed;
                    text
                })
            };
            if let Some(text) = added {
                println!("server mode: added the page widget to the scene");
                self.config.scene = text;
            }
        }
        self.save();
        {
            let mut s = self.shared();
            s.server_mode = on;
            s.server_note = if on { "Server mode is on." } else { "Server mode is off." }.into();
            s.redraw = true;
        }
        println!("server mode: {}", if on { "on" } else { "off" });
    }

    /// Asks the owner to hold the top button to turn server mode on, if it may be asked.
    fn ask_server_mode(&mut self) {
        let (on, mains) = {
            let s = self.shared();
            (s.server_mode, s.may_serve())
        };
        match servermode::may_ask_to_turn_on(on, mains) {
            Ok(()) => self.ask(Question::ServerMode),
            Err(refusal) => {
                println!("server mode: {}", refusal.message);
                self.shared().server_note = refusal.message.into();
            }
        }
    }

    /// Makes a new key for a source that takes pushes: shown once, on the console. Only its
    /// hash is kept, and an older key stops working.
    fn make_key(&mut self, id: &str) {
        let takes_pushes = self.shared().sources.iter().any(|spec| {
            spec.id == id && Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default()).is_ok_and(|m| m.push)
        });
        if !takes_pushes {
            println!("key: no source called {id} in the scene takes pushes");
            return;
        }
        // The radio must be on for the random values to be unpredictable.
        if let Some(net) = &mut self.net {
            net.warm_up_radio();
        }
        let mut bytes = [0u8; 16];
        for chunk in bytes.chunks_mut(4) {
            chunk.copy_from_slice(&net::random().to_le_bytes());
        }
        let key = opentabula_script::pages::new_key(&bytes);
        let hash = opentabula_script::pages::key_hash(&key);
        let keys = {
            let mut s = self.shared();
            s.push_keys.retain(|(k, _)| k != id);
            s.push_keys.push((id.to_string(), hash));
            s.push_keys.clone()
        };
        match apps::save_keys(&keys) {
            // The key stays on the cable: not kept for the log page.
            Ok(()) => ::std::println!("key for {id}: {key}\n(shown once; `key {id}` again makes a new one and ends this one)"),
            Err(e) => println!("key: cannot keep it: {e}"),
        }
    }

    // ------------------------------------------------------------ drawing

    /// What the device is set to do on battery: what the estimate of the days left goes by.
    fn battery_use(&self) -> lifetime::Use {
        let sources = self.jobs.iter().map(|j| j.plan.every);
        let calendar = self.calendar_wanted().then(|| self.calendar_every());
        lifetime::Use {
            sleeps: Policy::parse(&self.config.sleep).unwrap_or_default() != Policy::Never,
            clock: self.uses.clock,
            fetch_every: sources.chain(calendar).filter(|e| *e > 0).min(),
            quiet: Quiet::parse(&self.config.quiet).map_or(0, Quiet::seconds),
            sensor_every: sensorlog::every(&self.config.sensors, false),
        }
    }

    fn draw_main(&mut self) {
        // Shown plugged in too: how long it would last if unplugged.
        let battery_use = self.battery_use();
        let conditions = self.conditions();
        let powered = conditions.usb_host || self.high_power;
        {
            let mut s = self.shared();
            s.battery_use = Some(battery_use);
            s.powered = powered;
            s.computer = conditions.usb_host;
        }
        self.power_drawn = Some((conditions.usb_host, powered));
        let calendar_stale = self.calendar_stale();
        self.drawn_stale = calendar_stale;
        self.drawn_without_network = self.config.ssid.is_empty();
        if self.never_set_up() {
            self.drawn_with = None;
            self.note_uses(Uses::default());
            let mut frame = std::mem::take(&mut self.frame);
            if self.config.welcomed {
                self.draw_sample(&mut frame);
            } else {
                let (oem_by, oem_message) = self.prepared();
                let place = if self.config.location_guess { self.config.place.clone() } else { String::new() };
                let info = SettingsInfo { oem_by, oem_message, place, met: self.met.clone(), ..Default::default() };
                draw_settings(&mut Canvas::planes(&mut frame), &info, &WELCOME);
            }
            self.mark_main(&mut frame);
            self.frame = frame;
            let mut s = self.shared();
            s.script = "not set up yet".into();
            s.page = "weather";
            drop(s);
            self.frame_secrets = Secrets::None;
            return;
        }
        let context = self.shared().context();
        let millivolts = (context.battery_percent >= 0).then(|| (context.battery_volts * 1000.0).round() as i64);
        let (slots, data, context, placed) = {
            let mut s = self.shared();
            s.calendar_stale = calendar_stale;
            (
                s.slots_for_drawing_at(context.local_time),
                s.data.clone(),
                with_battery(context, millivolts),
                s.scene.clone(),
            )
        };
        // The status bar takes the scene's bottom row; not over the full-screen layout.
        let placed = if self.bar_shown() && !placed.is_empty() {
            scene::with_status_bar(&placed, &self.shared().sources, &builtin::manifest)
        } else {
            placed
        };
        self.drawn_with = Some((context.local_time, millivolts));
        let (summary, uses) = render_main(&mut self.frame, &slots, &data, context, &placed);
        self.note_uses(uses);
        let mut frame = std::mem::take(&mut self.frame);
        self.mark_main(&mut frame);
        self.frame = frame;
        info!("script: {summary}");
        let mut s = self.shared();
        s.script = summary;
        s.page = "weather";
        drop(s);
        self.frame_secrets = Secrets::None;
    }

    /// No network and no scene chosen: the welcome shows, or, once that was skipped, samples.
    /// With an OEM setup to start from, skipping shows its screens.
    fn never_set_up(&self) -> bool {
        self.config.ssid.is_empty()
            && if self.config.oem { !self.config.welcomed } else { self.config.scene.is_empty() }
    }

    /// Who prepared this device and their message, for the welcome; empty when nobody did.
    fn prepared(&self) -> (String, String) {
        self.shared().oem.clone().filter(|_| self.config.oem).unwrap_or_default()
    }

    fn welcome_due(&self) -> bool {
        self.never_set_up() && !self.config.welcomed
    }

    /// The welcome is not to come back, until a reset.
    fn skip_welcome(&mut self) {
        if !self.config.welcomed {
            self.config.welcomed = true;
            self.save();
            println!("welcome: skipped, showing {} screens", if self.config.oem { "its" } else { "sample" });
        }
    }

    /// One of the ready-made screens, all made up, and marked so.
    fn draw_sample(&self, frame: &mut [u8]) {
        let list = from_json(web::SCREENS).unwrap_or(Value::Nil);
        let screens = list.items();
        let at = self.sample.rem_euclid(screens.len().max(1) as isize) as usize;
        let scene = screens.get(at).and_then(|s| s.get("scene")).map(check_scene);
        let Some(Ok((sources, mut placed))) = scene else { return };
        let made_up = opentabula_script::authoring::made_up(&sources, &mut placed, &builtin::manifest);
        let (summary, _) = render_main(frame, &made_up.slots, &made_up.data, made_up.context, &placed);
        info!("sample screen {}: {summary}", at + 1);
        draw_status_line(&mut Canvas::planes(frame), &sample_note(at + 1, screens.len()));
    }

    /// What the firmware adds over a scene: the low-battery mark, and the status line when
    /// there is something to say.
    fn mark_main(&self, frame: &mut [u8]) {
        let mut canvas = Canvas::planes(frame);
        let mut notes = Vec::new();
        match self.charge.charge {
            Charge::Low => {
                mark_low_battery(&mut canvas);
                notes.push("Battery low: please charge".to_string());
            }
            Charge::Empty => {
                mark_low_battery(&mut canvas);
                notes.push("Battery empty: please charge. Updates have stopped".to_string());
            }
            Charge::Fine => {}
        }
        if self.config.ssid.is_empty() && !self.config.scene.is_empty() {
            notes.push(NO_NETWORK_NOTE.to_string());
        }
        if self.uses.clock && self.charge.charge != Charge::Empty {
            notes.extend(clock::slowed_note(self.clock_every()));
        }
        if !notes.is_empty() {
            draw_status_line(&mut canvas, &notes.join(" · "));
        }
    }

    /// Seconds between redraws of a screen that shows the time, by power.
    fn clock_every(&self) -> i64 {
        let percent = self.shared().battery.map(battery::percent);
        clock::every(self.conditions().on_battery_terms(), percent)
    }

    /// The picture on the panel, to change from with a partial refresh: the web copy while
    /// awake, otherwise the main screen drawn again as it was. Only if it is that picture.
    fn previous_picture(&self, drawn_with: Option<(i64, Option<i64>)>) -> Option<Vec<u8>> {
        let want = self.picture?;
        {
            let s = self.shared();
            if rules::picture_hash(&s.shown) == want {
                return Some(s.shown.clone());
            }
        }
        let (time, millivolts) = drawn_with.filter(|(t, _)| *t != 0)?;
        let (slots, data, context, placed) = {
            let s = self.shared();
            let mut context = s.context();
            context.local_time = time;
            (s.slots_for_drawing_at(time), s.data.clone(), with_battery(context, millivolts), s.scene.clone())
        };
        let mut frame = vec![0xFFu8; PLANES];
        render_main(&mut frame, &slots, &data, context, &placed);
        self.mark_main(&mut frame);
        let same = rules::picture_hash(&frame) == want;
        info!("panel: old picture drawn again, {}", if same { "the same" } else { "not the same" });
        same.then_some(frame)
    }

    fn draw_settings_page(&mut self) {
        let prepared = self.prepared();
        let s = self.shared();
        let graphs = self.menu.page == Page::Sensors;
        let (oem_by, oem_message) =
            if self.menu.page == Page::Welcome { prepared } else { s.oem.clone().unwrap_or_default() };
        let info = SettingsInfo {
            ssid: self.config.ssid.clone(),
            ip: s.ip.clone(),
            // The chosen name once it is answered, otherwise the device's own.
            hostname: match (&s.chosen_name, s.name_state.as_str()) {
                (Some(name), "ok") => name.clone(),
                _ => s.hostname.clone(),
            },
            rssi: s.rssi,
            place: self.config.place.clone(),
            last_update: if self.fetching { "fetching now...".into() } else { s.last_update.clone() },
            battery: s.battery.map(|v| (battery::percent(v) as u8, v)),
            firmware: firmware_line(&s.firmware.0, &s.firmware_note),
            // The code goes after '#', which browsers do not send in requests.
            qr: match (s.ip.is_empty(), s.access.text()) {
                (false, Some(code)) => qr(&format!("http://{}/#{code}", s.ip)),
                _ => Default::default(),
            },
            // The code is of no use without an address to send it to.
            code: if s.ip.is_empty() { String::new() } else { s.access.display().unwrap_or_default() },
            no_reset: s.no_reset().into(),
            oem_by,
            oem_message,
            met: self.met.clone(),
            history: if graphs { s.history.clone() } else { Value::Nil },
            days: if graphs { s.days.clone() } else { Value::Nil },
        };
        drop(s);
        draw_settings(&mut Canvas::planes(&mut self.frame), &info, &self.menu);
        let mut s = self.shared();
        s.page = "settings";
        drop(s);
        // These have no QR code or code to hide.
        self.frame_secrets = if matches!(self.menu.page, Page::Reset | Page::Sensors) { Secrets::None } else { Secrets::Settings };
    }

    fn draw_access_point_page(&mut self) {
        let Some(ap) = &self.ap else { return };
        let s = self.shared();
        let address = format!("http://{}/", s.ip);
        let info = AccessPointInfo {
            // Neither value needs escaping: both use only letters and digits.
            join: qr(&format!("WIFI:T:WPA;S:{};P:{};;", ap.ssid, ap.password)),
            ssid: ap.ssid.clone(),
            password: ap.password.clone(),
            address,
            message: ap.message.clone(),
            closes_after_min: rules::ACCESS_POINT_IDLE / 60,
            first_setup: self.config.ssid.is_empty(),
        };
        drop(s);
        draw_access_point(&mut Canvas::planes(&mut self.frame), &info);
        let mut s = self.shared();
        s.page = "settings";
        drop(s);
        self.frame_secrets = Secrets::AccessPoint;
    }

    /// Draws the current page and refreshes the panel if the picture changed.
    fn show(&mut self) {
        // How the picture on the panel was drawn, before drawing the new one changes it.
        let drawn_before = self.drawn_with;
        self.read_battery();
        if self.approval.is_some() {
            self.draw_approval_page();
        } else if self.ap.is_some() {
            self.draw_access_point_page();
        } else if self.show_settings {
            self.draw_settings_page();
        } else {
            // An empty battery keeps the scene, with a note on the status line.
            self.draw_main();
        }
        self.drawn_once = true;
        self.web_copy = true;
        if !self.grey_on {
            // Black and white: the tone plane the same as the frame, so light shows white and
            // dark black, with the stock refresh.
            let (frame, tone) = self.frame.split_at_mut(FRAME_BYTES);
            tone.copy_from_slice(frame);
        }
        let picture = rules::picture_hash(&self.frame);
        let daily = self.refreshed.is_some_and(|(at, age)| redraw::refresh_due((at.elapsed() + age).as_secs() as i64));
        if self.picture == Some(picture) && !daily {
            info!("panel: unchanged, not refreshed");
            let mut s = self.shared();
            if s.shown != self.frame {
                // Just woken: the panel still shows it, the web copy does not yet.
                s.shown.copy_from_slice(&self.frame);
                s.secrets = self.frame_secrets;
                s.screen_version = s.screen_version.wrapping_add(1);
            }
            drop(s);
            self.plan_redraw();
            return;
        }
        let since_full = self.full_at.map(|(at, age)| (at.elapsed() + age).as_secs() as i64);
        // The partial refresh is black and white (docs/grey.md): only if the window that holds
        // every change, in either plane, had and has no grey in it. Grey elsewhere stays as it
        // is. Otherwise grey takes a grey refresh.
        let grey = has_grey(&self.frame);
        let partial = (!daily && clock::may_partial(since_full, self.partials))
            .then(|| self.previous_picture(drawn_before))
            .flatten()
            .filter(|old| old.len() == PLANES)
            .and_then(|old| {
                let (frame, tone) = self.frame.split_at(FRAME_BYTES);
                let changed = [
                    clock::changed_window(&old[..FRAME_BYTES], frame),
                    clock::changed_window(&old[FRAME_BYTES..], tone),
                ];
                let window = changed.into_iter().flatten().reduce(clock::Window::union)?;
                let clean = !clock::grey_in(&old, window) && !clock::grey_in(&self.frame, window);
                (clean && clock::worth_partial(window)).then_some((old, window))
            });
        self.picture = None;
        let started = Instant::now();
        let (frame, tone) = self.frame.split_at(FRAME_BYTES);
        let result = match &partial {
            Some((old, window)) => self.panel.show_partial(&old[..FRAME_BYTES], frame, *window),
            None if grey => self.panel.show_grey(tone, frame, GREY_FRAMES, GREY_VCOM, GREY_DRIVE),
            None => self.panel.show(frame),
        };
        match result {
            Ok(Some(ms)) => {
                self.panel_ok = true;
                self.picture = Some(picture);
                self.refreshed = Some((Instant::now(), Duration::ZERO));
                if partial.is_some() {
                    self.partials += 1;
                } else {
                    self.full_at = self.refreshed;
                    self.partials = 0;
                }
                let kind = if partial.is_some() { "partial" } else if grey { "grey" } else { "full" };
                info!("panel: {kind} refresh, busy {ms} ms, {} ms in all", started.elapsed().as_millis());
                let mut s = self.shared();
                match kind {
                    "partial" => s.sleep_counts.partial += 1,
                    "grey" => s.sleep_counts.grey += 1,
                    _ => s.sleep_counts.full += 1,
                }
                s.last_refresh = format!("{kind}, busy {ms} ms, {} since full", self.partials);
            }
            Ok(None) => info!("panel: no completion signal"),
            Err(e) => info!("panel: {e}"),
        }
        let mut s = self.shared();
        s.shown.copy_from_slice(&self.frame);
        s.secrets = self.frame_secrets;
        s.screen_version = s.screen_version.wrapping_add(1);
        drop(s);
        self.plan_redraw();
    }

    /// The local time, once the clock and the place are known.
    fn local_now(&self) -> Option<i64> {
        Some(self.shared().context().local_time).filter(|t| *t != 0)
    }

    /// Seconds until time alone changes the screen, or the panel wants its daily refresh.
    fn redraws_due(&self) -> Vec<i64> {
        let mut due = Vec::new();
        if let Some(local) = self.local_now() {
            due.push(redraw::next_change(local, self.shared().slots.get("cal")));
            if self.uses.clock {
                due.push(clock::next_tick(local, self.clock_every()));
            }
        }
        // Hidden again when its time is up, where the device stays awake; on battery terms at
        // the next redraw, so as not to spend a refresh on it.
        if let Some(until) = self.bar_until.filter(|_| !self.conditions().on_battery_terms()) {
            due.push(until.saturating_duration_since(Instant::now()).as_secs() as i64 + 1);
        }
        if let Some((at, age)) = self.refreshed {
            due.push(redraw::REFRESH_AT_LEAST - (at.elapsed() + age).as_secs() as i64);
        }
        due.into_iter().map(|d| d.max(rules::MIN_SLEEP)).collect()
    }

    fn plan_redraw(&mut self) {
        self.redraw_at = self.redraws_due().into_iter().min().map(|d| self.instant_in(d));
    }

    /// Why scheduled use of Wi-Fi is to wait, if it is: the battery is empty, or these are
    /// the quiet hours and the device woke by itself on battery. What the owner asks for
    /// still runs, except on an empty battery.
    fn network_held(&self) -> Option<&'static str> {
        if self.charge.charge == Charge::Empty {
            return Some("the battery is empty");
        }
        let asleep_by_itself = self.timer_woke && self.pressed_at.is_none() && self.conditions().on_battery_terms();
        let quiet = Quiet::parse(&self.config.quiet).filter(|_| asleep_by_itself)?;
        quiet.holds(self.local_now()?).then_some("quiet hours")
    }

    fn show_main_if_due(&mut self, changed: bool) {
        if self.holding_draw {
            self.draw_wanted |= changed;
            return;
        }
        let newly_stale = self.calendar_stale() && !self.drawn_stale;
        // A network was set or forgotten: the screen says to set one, or no longer does.
        let network_changed = self.drawn_without_network != self.config.ssid.is_empty();
        if !self.show_settings && (changed || !self.drawn_once || newly_stale || network_changed) {
            self.show();
        }
    }

    // ------------------------------------------------------------ network

    fn note_network(&self) {
        let (ip, rssi) = self.net.as_ref().map(|n| (n.ip(), n.rssi())).unwrap_or_default();
        let mut s = self.shared();
        s.ip = ip;
        // The last connection's, kept while Wi-Fi is off.
        if rssi != 0 {
            s.rssi = rssi;
        }
        s.ssid = self.config.ssid.clone();
    }

    /// Fetches the calendar if it is due; redraws the main page if that changed anything.
    /// Everything else, the forecast included, is fetched by the scene's sources.
    fn update(&mut self) {
        self.update_due(false, false);
    }

    /// `all`: the calendar even if the screen does not show it. `radio_on`: Wi-Fi is wanted
    /// anyway, so what is nearly due runs too. Joins the network and sets the clock first.
    fn update_due(&mut self, all: bool, radio_on: bool) {
        self.read_battery();
        let wanted = if all { !self.config.calendar.is_empty() } else { self.calendar_wanted() };
        let now = Instant::now();
        let due_in = |at: Instant| at.saturating_duration_since(now).as_secs() as i64;
        let calendar = wanted && rules::runs_now(due_in(self.next_calendar), FORECAST_TOLERANCE, radio_on);
        if !calendar {
            return;
        }
        if self.ap.is_some() {
            // Joining a network would end the access point.
            info!("update: waiting, the access point is on");
            self.next_calendar = Instant::now() + RETRY_EVERY;
            return;
        }
        let result = (|| -> Result<(), net::Error> {
            if self.config.ssid.is_empty() {
                return Err("Wi-Fi not set".into());
            }
            // A build made with OT_TEST_OFFLINE set never goes online, to try
            // what happens without a network.
            if option_env!("OT_TEST_OFFLINE").is_some() {
                return Err("offline (test build)".into());
            }
            let net = self.net.as_mut().ok_or("no Wi-Fi radio")?;
            if let Err(e) = net.join(&self.config.ssid, &self.config.password) {
                info!("wifi: {e}");
                return Err("cannot join Wi-Fi".into());
            }
            net.power_save(!self.show_settings);
            net.sync_clock()?;
            Ok(())
        })();
        self.note_network();
        let connection_error = result.as_ref().err().map(|e| e.to_string());
        let on_battery = self.conditions().on_battery_terms();
        let mut changed = false;
        {
            let ok = self.update_calendar(connection_error);
            self.calendar_failures = if ok { 0 } else { self.calendar_failures.saturating_add(1) };
            let every = self.calendar_every();
            let wait = if ok {
                every
            } else {
                rules::forecast_retry(every.min(UPDATE_EVERY.as_secs() as i64), self.calendar_failures, on_battery)
            };
            info!("calendar: next in {} min", wait / 60);
            self.next_calendar = Instant::now() + Duration::from_secs(wait as u64);
            changed |= ok;
        }
        // The settings page is only redrawn when asked, not by the periodic update.
        self.show_main_if_due(changed);
    }

    /// Fetches the calendar into the private "cal" slot, or records why not.
    /// Earlier events stay until they can be replaced; with none, the slot
    /// carries the reason for the screen. The address is never logged or shown.
    fn update_calendar(&mut self, connection_error: Option<String>) -> bool {
        if self.config.calendar.is_empty() {
            return false;
        }
        let result = (|| -> Result<Value, String> {
            if let Some(error) = connection_error {
                return Err(error);
            }
            // The forecast source gives the time zone.
            let utc_offset =
                self.shared().utc_offset.ok_or("waiting for a forecast source, which gives the time zone")?;
            let now_utc = net::unix_time() as i64;
            let window = CalendarWindow { now_utc, utc_offset, zone: self.zone.clone(), days: 8 };
            let mut reader = CalendarReader::new(window);
            net::https_read(&self.config.calendar, CALENDAR_MAX_BYTES, |piece| reader.feed(piece))
                .map_err(|e| e.to_string())?;
            let mut calendar = reader.finish().ok_or("the answer is not a complete calendar file")?;
            let (updated, _) = updated_strings(now_utc + utc_offset);
            calendar.set("updated", updated).set("stale", false);
            Ok(calendar)
        })();
        let ok = result.is_ok();
        let fetched_before = self.calendar_got.is_some();
        if ok {
            self.calendar_got = Some((Instant::now(), Duration::ZERO));
        }
        let text = match &result {
            Ok(_) => "ok".to_string(),
            Err(error) => error.clone(),
        };
        info!("calendar: {text}");
        let mut s = self.shared();
        if let Ok(calendar) = &result {
            drop(s);
            self.keep_calendar(calendar);
            s = self.shared();
        }
        match result {
            Ok(calendar) => s.slots.set("cal", calendar),
            Err(error) if !fetched_before => {
                let mut calendar = Value::map();
                calendar.set("error", error);
                s.slots.set("cal", calendar)
            }
            Err(_) => &mut s.slots,
        };
        s.last_calendar = text;
        ok
    }

    // ------------------------------------------------------------ pages

    fn open_settings(&mut self) {
        self.used_at = Instant::now();
        // Just woken, or the network dropped: the page needs an address to show.
        if self.ap.is_none() && !self.net.as_ref().is_some_and(|n| n.connected()) {
            if let Err(e) = self.go_online() {
                info!("settings: {e}");
            }
        }
        self.show_settings = true;
        self.close_at = None;
        let oem = self.shared().oem.is_some();
        self.menu = Menu { oem, ..Menu::opening(!self.config.ssid.is_empty()) };
        if let Some(net) = &mut self.net {
            net.power_save(false);
            net.warm_up_radio(); // so the code is truly random
        }
        self.shared().access.open(&mut net::random);
        self.show();
    }

    /// A press while the settings menu shows. Returns whether "Fetch now" was chosen, which the
    /// main loop does.
    fn menu_press(&mut self, button: usize, event: PressEvent) -> bool {
        let mut waiting = std::collections::VecDeque::from([(button, event)]);
        while let Some((button, event)) = waiting.pop_front() {
            match self.menu.press(button, event) {
                Action::Nothing => {}
                Action::Redraw => {
                    // Presses made during the refresh are taken together, with one redraw.
                    if waiting.is_empty() {
                        let made = buttons::during(|| self.show());
                        if !made.is_empty() {
                            info!("menu: {} more presses during the refresh", made.len());
                            self.used_at = Instant::now();
                            self.pressed_at = Some(Instant::now());
                        }
                        waiting.extend(made.into_iter().map(|i| (i, PressEvent::Short)));
                    }
                    continue;
                }
                // Anything else ends it: a press after a choice was not meant for the menu.
                Action::OpenAccessPoint => self.open_access_point(),
                Action::Fetch => return true,
                Action::Update => self.update_by_button(),
                Action::Close => self.close_settings(),
                Action::ResetToDefaults => self.reset(false),
                Action::ResetToOem => self.reset(true),
                Action::LookAround => {
                    self.skip_welcome();
                    self.close_settings();
                }
            }
            break;
        }
        false
    }

    /// The middle button was held on the reset page. Everything is erased at the next start
    /// (wipe.rs), which this makes. `oem`: then it starts from the OEM setup.
    fn reset(&mut self, oem: bool) {
        let why = self.shared().no_reset();
        if !why.is_empty() {
            println!("reset: refused. {why}");
            return self.show();
        }
        if oem && oem::read().is_none() {
            println!("reset: refused, the OEM setup does not read");
            return self.show();
        }
        if let Err(e) = wipe::ask(oem) {
            println!("reset: cannot be asked for: {e}");
            return;
        }
        println!("reset: restarting to erase everything saved");
        let mut canvas = Canvas::planes(&mut self.frame);
        canvas.clear(White);
        canvas.text(find_font("bold32").unwrap(), 32, 24, "Resetting", Black, Align::Left, 736);
        let note = "This can take a few minutes. The setup screen then appears.";
        canvas.text(find_font("sans18").unwrap(), 32, 90, note, Black, Align::Left, 736);
        if let Err(e) = self.panel.show(&self.frame[..FRAME_BYTES]) {
            info!("panel: {e}");
        }
        update::restart();
    }

    fn lower_access_point(&mut self) {
        if self.ap.take().is_some() {
            if let Some(net) = &mut self.net {
                net.radio_off();
            }
            self.shared().access_point = false;
            self.note_network();
        }
    }

    fn close_settings(&mut self) {
        let was_ap = self.ap.is_some();
        self.lower_access_point();
        self.show_settings = false;
        self.fetching = false;
        self.close_at = None;
        self.shared().access.close();
        if let Some(net) = &self.net {
            net.power_save(true);
        }
        self.show();
        if was_ap {
            self.fetch_soon(); // rejoin the network now
        }
    }

    fn raise_access_point(&mut self) -> bool {
        let (Some(net), Some(ap)) = (self.net.as_mut(), self.ap.as_ref()) else {
            return false;
        };
        if let Err(e) = net.start_access_point(&ap.ssid, &ap.password) {
            info!("access point: cannot start: {e}");
            return false;
        }
        self.note_network();
        let mut s = self.shared();
        s.access_point = true;
        s.restart_access_point_clock();
        true
    }

    /// For the pages over USB: the access point looks before it opens. The list of an earlier look
    /// stays if this one fails.
    fn find_networks(&mut self) {
        match self.net.as_mut().map(|net| net.scan()) {
            Some(Ok(networks)) => {
                println!("networks: {} found", networks.len());
                self.shared().networks = networks;
            }
            Some(Err(e)) => println!("networks: {e}"),
            None => println!("networks: no radio"),
        }
    }

    fn open_access_point(&mut self) {
        if self.ap.is_some() {
            return;
        }
        let Some(net) = &mut self.net else { return };
        // The networks to choose from on the phone: the radio cannot look while it is one itself.
        let networks = net.scan().map_err(|e| info!("networks: {e}")).unwrap_or_default();
        net.warm_up_radio(); // the radio must be on for the random values
        self.shared().networks = networks;
        self.ap = Some(AccessPoint {
            ssid: format!("OpenTabula-{}", random_text(4, &mut net::random)),
            password: random_text(AP_PASSWORD_LENGTH, &mut net::random),
            message: String::new(),
        });
        self.shared().access.open(&mut net::random);
        self.show_settings = true;
        if !self.raise_access_point() {
            self.ap = None;
            self.fetch_soon();
        } else {
            info!("access point: {}", self.ap.as_ref().map(|a| a.ssid.as_str()).unwrap_or(""));
        }
        self.show();
    }

    // ------------------------------------------------------------ changes

    /// Drops what was fetched; the next update redraws even if it fails.
    fn forget_data(&mut self) {
        self.shared().slots = Value::map();
        self.calendar_got = None;
        self.calendar_failures = 0;
        self.drawn_once = false;
    }

    fn save(&mut self) {
        if let Err(e) = store::save(&self.config) {
            println!("store: cannot save: {e}");
        }
        let mut s = self.shared();
        s.slot = self.config.slot;
        s.schedule = self.config.schedule.clone();
        s.scene_texts = scene_texts(&self.config);
        s.place = self.config.place.clone();
        s.location_guess = guessed_place(&self.config);
        s.ssid = self.config.ssid.clone();
        s.calendar_set = !self.config.calendar.is_empty();
    }

    /// What a browser said of itself fills in only what is not known better, so that a new
    /// device shows the time, and soon the weather, before anyone answered a question.
    fn set_here(&mut self, here: Here) {
        let clock = net::set_clock_if_unset(here.time);
        // A forecast's zone is the location's own; a browser's is replaced by a later one.
        let ours = parse_zone(&self.config.zone).map(|(offset, _)| offset);
        let from_forecast = self.shared().utc_offset.is_some_and(|offset| Some(offset) != ours);
        let zone = !from_forecast && self.config.zone != here.zone_text();
        if zone {
            self.config.zone = here.zone_text();
            self.zone = here.zone.clone();
            let mut s = self.shared();
            (s.utc_offset, s.zone) = (Some(here.offset), here.zone.clone());
        }
        let guess = here.place.filter(|(latitude, longitude, _)| {
            let same = (*latitude, *longitude) == (self.config.latitude, self.config.longitude);
            !self.config.location_set && !(self.config.location_guess && same)
        });
        let new = clock || zone || guess.is_some();
        println!("here: {}", if new { "thank you" } else { "nothing new" });
        if !new {
            return;
        }
        if self.welcome_due() {
            let (time, day) = updated_strings(net::unix_time() as i64 + here.offset);
            self.met = format!("{day}, {time}");
        }
        match guess {
            Some((latitude, longitude, name)) => {
                self.place_at(Some((latitude, longitude)), &format!("{NEAR}{name}"), false)
            }
            None => self.save(),
        }
        if !self.show_settings {
            self.show_main_if_due(true);
        } else if self.ap.is_none() && self.approval.is_none() {
            self.show();
        }
    }

    fn set_location(&mut self, position: Option<(f64, f64)>, place: &str) {
        self.place_at(position, place, true);
        if self.show_settings {
            self.show();
        }
    }

    /// `chosen`: by a person, not guessed.
    fn place_at(&mut self, position: Option<(f64, f64)>, place: &str, chosen: bool) {
        if let Some((latitude, longitude)) = position {
            self.config.latitude = latitude;
            self.config.longitude = longitude;
            self.config.location_set = chosen;
            self.config.location_guess = !chosen;
            self.shared().location_set = chosen;
        }
        if !place.is_empty() {
            self.config.place = place.into();
        }
        self.save();
        println!("location: saved");
        // Sources given the device's location fetch again, for the new one.
        let located: Vec<String> = self
            .saved_sources()
            .unwrap_or_default()
            .into_iter()
            .filter(|spec| {
                Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default()).is_ok_and(|m| m.location)
            })
            .map(|spec| spec.id)
            .collect();
        self.forget_sources(&located);
        self.plan_sources();
        self.fetch_all();
    }

    /// A checked scene as JSON; no widgets means the full-screen layout. A
    /// source asking for an address not yet approved waits for the owner to
    /// hold the top button. Shown at once, or when the settings page closes.
    fn set_scene(&mut self, json: &str) {
        let value = from_json(json);
        let slot = match value.as_ref().and_then(|v| v.get("slot")) {
            None => self.config.slot,
            Some(v) => match v.as_int() {
                Some(n) if (0..SCENE_SLOTS as i64).contains(&n) => n as usize,
                _ => {
                    println!("scene: \"slot\" is 0 to {}", SCENE_SLOTS - 1);
                    return;
                }
            },
        };
        let (show, share) = (shows(value.as_ref()), shares(value.as_ref()));
        let checked = value.ok_or("not JSON".to_string()).and_then(|v| check_scene(&v));
        if slot > 0 && matches!(&checked, Ok((sources, placed)) if sources.is_empty() && placed.is_empty()) {
            self.remove_scene(slot);
            return;
        }
        // An empty scene means the built-in default scene, kept as no saved text.
        let checked = match checked {
            Ok((sources, placed)) if sources.is_empty() && placed.is_empty() => builtin::scene(builtin::DEFAULT_SCENE)
                .and_then(from_json)
                .ok_or("no default scene".to_string())
                .and_then(|v| check_scene(&v))
                .map(|(sources, placed)| (sources, placed, true)),
            other => other.map(|(sources, placed)| (sources, placed, false)),
        };
        let (sources, placed, default) = match checked {
            Ok(checked) => checked,
            Err(e) => {
                println!("scene: {e}");
                return;
            }
        };
        let text = if default { String::new() } else { scene::format_scene(&sources, &placed) };
        let hosts = new_hosts(&sources, &self.config.hosts);
        if hosts.is_empty() {
            self.commit_scene(text, sources, placed, Vec::new(), (slot, show, share));
            return;
        }
        println!("scene: waiting for the owner to allow {} new address(es): hold the top button", hosts.len());
        self.ask(Question::Hosts { scene: text, hosts, slot, show, share });
    }

    fn ask(&mut self, question: Question) {
        if matches!(question, Question::Firmware(_)) {
            let mut s = self.shared();
            s.firmware_busy = true;
            s.firmware_note = "Waiting for you to hold the top button.".into();
        } else if self.approval.as_ref().is_some_and(|a| matches!(a.question, Question::Firmware(_))) {
            self.shared().firmware_busy = false; // the new question takes its place
        }
        self.approval = Some(Approval { question, since: Instant::now() });
        self.new_question = true;
        self.show();
    }

    /// Drops the kept data of these source ids. Their secrets stay saved, and
    /// reach a source only if it is what they were entered for.
    fn forget_sources(&mut self, ids: &[String]) {
        let _data = keep::lock_data();
        for id in ids {
            keep::remove(&schedule::store_key(id));
        }
        let mut s = self.shared();
        for id in ids {
            s.data = without(&s.data, id);
        }
    }

    /// What `spec`'s secrets are kept against.
    fn binding_of(&self, spec: &SourceSpec) -> Option<String> {
        secrets::binding(spec, &builtin::manifest, &self.origin_of(&spec.script))
    }

    /// The address a package's source came from; empty for a built-in one.
    fn origin_of(&self, script: &str) -> String {
        scene::package_script(script)
            .and_then(|(id, _)| self.library.records.iter().find(|r| r.id == id))
            .map(|r| r.url.clone())
            .unwrap_or_default()
    }

    fn save_secret_store(&mut self, store: Value) -> bool {
        let json = to_json(&store);
        self.shared().source_secrets = store;
        self.refresh_secrets_info();
        keep::save_secrets(&json).map_err(|e| println!("secret: cannot keep it: {e}")).is_ok()
    }

    /// Says which saved secrets the scene's sources do not get as things are.
    fn note_disconnected(&self) {
        let (specs, store) = {
            let s = self.shared();
            (s.sources.clone(), s.source_secrets.clone())
        };
        for spec in &specs {
            let Some(binding) = self.binding_of(spec) else {
                continue;
            };
            let Ok(manifest) = Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default()) else {
                continue;
            };
            for key in secrets::disconnected(&store, &binding) {
                if manifest.secret_keys().contains(&key.as_str()) {
                    println!(
                        "secret: {} {key}: a saved one was entered for another address or script. Enter it again, or reuse \
                         the saved one: secret {} {key} relink",
                        spec.id, spec.id
                    );
                }
            }
        }
    }

    /// The saved secrets that approving `package` (from `url`) would hand to the
    /// scene's sources, as "ID KEY": for an update, the ones it still has; for a
    /// package added again, the ones entered for this same package before.
    fn secrets_for_package(&self, package: &Package, url: &str, update: bool) -> Vec<String> {
        let Some(part) = package.source.as_ref() else {
            return Vec::new();
        };
        let script = scene::package_script_name(&package.id, scene::PackagePart::Source);
        let (specs, store) = {
            let s = self.shared();
            (s.sources.clone(), s.source_secrets.clone())
        };
        let mut out = Vec::new();
        for spec in specs.iter().filter(|spec| spec.script == script) {
            let (from, keys) = if update {
                let old = builtin::manifest(&script).and_then(|text| Manifest::parse(&text).ok());
                let keys = old.map(|old| part.manifest.secrets_carried_from(&old)).unwrap_or_default();
                (self.binding_of(spec), keys)
            } else {
                let new = |_: &str| Some(part.manifest_text.clone());
                (secrets::binding(spec, &new, url), part.manifest.secret_keys())
            };
            let Some(from) = from else { continue };
            let has = secrets::connected(&store, &from);
            out.extend(keys.into_iter().filter(|k| has.get(k).is_some()).map(|k| format!("{} {k}", spec.id)));
        }
        out
    }

    /// After an approved update, moves the secrets the approval named to what the
    /// new version is; any other stays saved, disconnected.
    fn carry_secrets(&mut self, before: Vec<(String, String)>, kept: &[String]) {
        let specs = self.shared().sources.clone();
        let mut store = self.shared().source_secrets.clone();
        for (id, from) in before {
            let Some(to) = specs.iter().find(|s| s.id == id).and_then(|s| self.binding_of(s)) else {
                continue;
            };
            let keys: Vec<&str> =
                kept.iter().filter_map(|k| k.strip_prefix(&format!("{id} ")).map(|_| &k[id.len() + 1..])).collect();
            store = secrets::carry(&store, &from, &to, &keys);
        }
        self.save_secret_store(store);
    }

    /// The ids of the scene's sources that are this package's.
    fn sources_of_package(&self, package: &str) -> Vec<String> {
        let script = scene::package_script_name(package, scene::PackagePart::Source);
        self.shared().sources.iter().filter(|s| s.script == script).map(|s| s.id.clone()).collect()
    }

    /// The sources of every saved scene.
    fn saved_sources(&self) -> Result<Vec<SourceSpec>, String> {
        let lists: Vec<_> = scene_texts(&self.config).iter().map(|text| sources_of(text)).collect();
        scene::merge_sources(&lists)
    }

    /// Makes `slot` the one `config.scene` holds, keeping the text it held. It stays until
    /// something else changes it, unless the caller sets a time to go home.
    fn move_to_slot(&mut self, slot: usize) {
        self.home_at = None;
        self.config.away = false;
        if slot != self.config.slot {
            self.config.scenes[self.config.slot] = std::mem::take(&mut self.config.scene);
            self.config.scene = std::mem::take(&mut self.config.scenes[slot]);
            self.config.slot = slot;
        }
    }

    /// Puts the scene of `config.scene` on the screen. What its sources fetched before is
    /// read back from flash.
    fn show_saved_scene(&mut self) {
        let json = match self.config.scene.is_empty() {
            true => builtin::scene(builtin::DEFAULT_SCENE).unwrap_or("").to_string(),
            false => self.config.scene.clone(),
        };
        let (sources, placed) = match from_json(&json).ok_or("not JSON".to_string()).and_then(|v| check_scene(&v)) {
            Ok(checked) => checked,
            // A package it names may have been removed since.
            Err(e) => {
                println!("scene: {e}");
                (Vec::new(), Vec::new())
            }
        };
        {
            let mut s = self.shared();
            s.scene = placed;
            s.sources = sources;
            s.source_status = Value::map();
        }
        self.plan_sources();
        self.note_disconnected();
        if !self.show_settings {
            self.show();
        }
    }

    /// To the next (`step` 1) or previous (-1) saved scene; false when there is only one.
    fn switch_scene(&mut self, step: isize) -> bool {
        let texts = scene_texts(&self.config);
        let n = SCENE_SLOTS as isize;
        let next = (1..n)
            .map(|k| (self.config.slot as isize + step * k).rem_euclid(n) as usize)
            .find(|&i| i == 0 || !texts[i].is_empty());
        let Some(next) = next else { return false };
        self.move_to_slot(next);
        let minutes = self.shared().home_after;
        if minutes > 0 && next != self.home() {
            self.home_at = Some(Instant::now() + Duration::from_secs(minutes * 60));
            self.config.away = true;
        }
        self.save();
        println!("scene: showing slot {next}");
        self.show_saved_scene();
        true
    }

    /// The screen the device goes back to: the schedule's, else the first.
    fn home(&self) -> usize {
        let schedule = Schedule::parse(&self.config.schedule).unwrap_or_default();
        scenesched::home(&schedule, self.local_now(), &held(&scene_texts(&self.config)))
    }

    /// Back to the home screen.
    fn go_home(&mut self) {
        if self.local_now().is_none() {
            // Without the time the schedule cannot say: it does once the clock is set.
            self.config.schedule_done = 0;
        }
        let home = self.home();
        let moved = home != self.config.slot;
        let was_away = self.config.away;
        self.move_to_slot(home);
        if moved || was_away {
            self.save();
        }
        if moved {
            println!("scene: back to slot {home}");
            self.show_saved_scene();
        }
    }

    fn set_home_after(&mut self, text: String) {
        println!("home after: {} minutes (0: never)", scenesched::home_after(&text).unwrap_or(0));
        self.shared().home_after = scenesched::home_after(&text).unwrap_or(0);
        self.config.home_after = text;
        if self.shared().home_after == 0 {
            // The screen shown now stays.
            self.home_at = None;
            self.config.away = false;
        }
        self.save();
    }

    /// New rules count from now: the one in force is carried out at once.
    fn set_schedule(&mut self, text: String) {
        println!("schedule: {}", if text.is_empty() { "none" } else { &text });
        self.config.schedule = text;
        self.config.schedule_done = 0;
        self.save();
    }

    /// Switches to the scene of a rule that has come due. A rule that falls in the quiet
    /// hours waits for their end; without the time, everything waits.
    fn follow_schedule(&mut self) {
        let Some(schedule) = Schedule::parse(&self.config.schedule).filter(|s| !s.is_empty()) else {
            return;
        };
        let Some(local) = self.local_now() else {
            return;
        };
        let Some((at, slot)) = schedule.last(local) else {
            return;
        };
        if at <= self.config.schedule_done || Quiet::parse(&self.config.quiet).is_some_and(|q| q.holds(local)) {
            return;
        }
        self.config.schedule_done = at;
        let held = slot == 0 || !scene_texts(&self.config)[slot].is_empty();
        if held && slot != self.config.slot {
            self.move_to_slot(slot);
            self.save();
            println!("schedule: showing slot {slot}");
            self.show_saved_scene();
        } else {
            self.save();
        }
    }

    fn remove_scene(&mut self, slot: usize) {
        let before = self.saved_sources().unwrap_or_default();
        let shown = slot == self.config.slot;
        if shown {
            self.move_to_slot(0);
        }
        self.config.scenes[slot].clear();
        if let Ok(after) = self.saved_sources() {
            self.forget_sources(&scene::sources_to_reset(&before, &after, &builtin::manifest));
        }
        self.save();
        println!("scene: slot {slot} removed");
        if shown {
            self.show_saved_scene();
        }
    }

    /// The saved scene in `slot` changes places with the first, and is shown.
    fn make_home(&mut self, slot: usize) {
        if slot == 0 || scene_texts(&self.config).get(slot).is_none_or(|text| text.is_empty()) {
            println!("scene: no scene in slot {slot}");
            return;
        }
        self.move_to_slot(0);
        if self.config.scene.is_empty() {
            // The default scene is kept as no text, which elsewhere means no scene.
            self.config.scene = builtin::scene(builtin::DEFAULT_SCENE).unwrap_or("").to_string();
        }
        std::mem::swap(&mut self.config.scene, &mut self.config.scenes[slot]);
        self.save();
        println!("scene: slot {slot} is the home screen now");
        self.show_saved_scene();
    }

    /// Saves the screens and settings as the OEM setup, or removes it.
    fn set_oem(&mut self, offer: Option<OemOffer>) {
        let kept = offer.as_ref().map(|o| (o.by.clone(), o.message.clone()));
        let done = match offer {
            Some(offer) => self.oem_setup(offer).and_then(|setup| oem::write(&setup)),
            None => oem::remove(),
        };
        let note = match (&done, &kept) {
            (Ok(()), Some(_)) => "Saved. To start from it: Settings, Reset on the device.".to_string(),
            (Ok(()), None) => "Removed.".to_string(),
            (Err(e), _) => format!("Not saved: {e}."),
        };
        println!("oem: {note}");
        // What is there now, also after a write that failed half way.
        let now = oem::read().map(|setup| (setup.by, setup.message));
        // The rows of an open reset page would change under the finger.
        let reset_open = self.show_settings && self.menu.page == Page::Reset;
        if reset_open {
            self.menu.back();
        }
        self.menu.oem = now.is_some();
        {
            let mut s = self.shared();
            (s.oem, s.oem_note) = (now, note);
        }
        if reset_open && self.ap.is_none() && self.approval.is_none() {
            self.show();
        }
    }

    fn oem_setup(&self, offer: OemOffer) -> Result<opentabula_script::oem::Setup, String> {
        let mut scenes: [String; SCENE_SLOTS] = Default::default();
        for (scene, text) in scenes.iter_mut().zip(scene_texts(&self.config)) {
            *scene = opentabula_script::oem::scrub(&text, offer.location, offer.details, &builtin::manifest)?;
        }
        let c = &self.config;
        Ok(opentabula_script::oem::Setup {
            by: offer.by,
            message: offer.message,
            scenes,
            schedule: c.schedule.clone(),
            status_bar: c.status_bar.clone(),
            home_after: c.home_after.clone(),
            sleep: c.sleep.clone(),
            quiet: c.quiet.clone(),
            sensors: c.sensors.clone(),
            room: c.room,
            calendar_every: c.calendar_every.clone(),
            location: (offer.location && c.location_set).then(|| (c.latitude, c.longitude, c.place.clone())),
        })
    }

    /// On a network of its own, a device started from an OEM setup is its owner's: from then on
    /// it is like any other. Addresses typed into its screens were allowed by whoever prepared
    /// it, not by this owner, so they are asked about, one screen at a time.
    fn leave_oem(&mut self) {
        if self.config.oem && !self.config.ssid.is_empty() {
            self.config.oem = false;
            self.save();
            self.shared().oem_start = false;
            self.oem_ask = (0..SCENE_SLOTS).collect();
        }
        if self.oem_ask.is_empty() || self.approval.is_some() || self.show_settings || self.ap.is_some() {
            return;
        }
        let slot = self.oem_ask.remove(0);
        let scene = scene_texts(&self.config)[slot].clone();
        let hosts = new_hosts(&sources_of(&scene), &self.config.hosts);
        if !hosts.is_empty() {
            self.ask(Question::Hosts { scene, hosts, slot, show: false, share: false });
        }
    }

    /// Keeps a scene in a slot and, with the flag beside it or when it is the slot on the
    /// screen, shows it.
    fn commit_scene(
        &mut self,
        text: String,
        sources: Vec<SourceSpec>,
        placed: Vec<Placed>,
        allow: Vec<String>,
        (slot, show, share): (usize, bool, bool),
    ) {
        let text = store::current(text);
        // What was kept for a source that is gone, new, or now another script or
        // another server's: its data and its secrets go.
        let before = self.saved_sources().unwrap_or_default();
        let mut texts = scene_texts(&self.config);
        let shared = if share { share_settings(&texts, slot, &sources) } else { Ok(Vec::new()) };
        let changed = shared.and_then(|shared| {
            for (i, text) in &shared {
                texts[*i] = text.clone();
            }
            let mut lists: Vec<_> = texts.iter().map(|text| sources_of(text)).collect();
            lists[slot] = sources.clone();
            Ok((shared, scene::merge_sources(&lists)?))
        });
        let (shared, after) = match changed {
            Ok(changed) => changed,
            Err(e) => {
                println!("scene: {e}");
                return;
            }
        };
        let mut reset = scene::sources_to_reset(&before, &after, &builtin::manifest);
        // Fetched with other settings: fetched again at once. What was left on a page or pushed stays.
        let fetches = |s: &SourceSpec| {
            Manifest::parse(&builtin::manifest(&s.script).unwrap_or_default()).is_ok_and(|m| m.fetch && !m.pages && !m.push)
        };
        let differs = |s: &&SourceSpec| before.iter().any(|b| b.id == s.id && b.settings != s.settings);
        let refetch: Vec<String> = after.iter().filter(differs).filter(|s| fetches(s)).map(|s| s.id.clone()).collect();
        reset.extend(refetch.iter().filter(|id| !reset.contains(id)).cloned().collect::<Vec<_>>());
        self.forget_sources(&reset);
        if !refetch.is_empty() {
            self.shared().last_update = "waiting to fetch".into();
        }
        let shown_changed = shared.iter().any(|(i, _)| *i == self.config.slot);
        for (i, text) in shared {
            match i == self.config.slot {
                true => self.config.scene = store::current(text),
                false => self.config.scenes[i] = store::current(text),
            }
        }
        for host in allow {
            if !self.config.hosts.contains(&host) {
                self.config.hosts.push(host);
            }
        }
        self.shared().approved_hosts = self.config.hosts.clone();
        if !show && slot != self.config.slot {
            self.config.scenes[slot] = text;
            self.save();
            println!("scene: kept in slot {slot}");
            if shown_changed {
                let sources = sources_of(&self.config.scene);
                let mut s = self.shared();
                s.sources = sources;
                s.source_status = Value::map();
                drop(s);
                self.plan_sources();
                self.note_disconnected();
            }
            if !self.show_settings {
                self.show(); // the status bar has one more box
            }
            return;
        }
        self.move_to_slot(slot);
        self.config.scene = text;
        self.save();
        println!(
            "scene: {}",
            if placed.is_empty() {
                "full-screen layout".into()
            } else {
                format!("{} widgets, {} sources", placed.len(), sources.len())
            }
        );
        {
            let mut s = self.shared();
            s.scene = placed;
            s.sources = sources;
            s.source_status = Value::map();
        }
        self.plan_sources();
        self.note_disconnected();
        if !self.show_settings {
            self.show();
        }
    }

    fn approve(&mut self) {
        let Some(approval) = self.approval.take() else {
            return;
        };
        match approval.question {
            Question::Hosts { scene, hosts, slot, show, share } => {
                // An empty text is the default scene.
                let json =
                    if scene.is_empty() { builtin::scene(builtin::DEFAULT_SCENE).unwrap_or("").to_string() } else { scene.clone() };
                let Ok((sources, placed)) =
                    from_json(&json).ok_or("not JSON".to_string()).and_then(|v| check_scene(&v))
                else {
                    return;
                };
                println!("scene: new address(es) allowed");
                let allow = hosts.into_iter().map(|(_, host)| host).collect();
                self.commit_scene(scene, sources, placed, allow, (slot, show, share));
            }
            Question::Package { library, package, bytes, update, .. } => {
                self.commit_package(library, *package, &bytes, update)
            }
            Question::Relink { source, key, .. } => self.relink_secret(&source, &key),
            Question::Firmware(offer) => self.install(&offer),
            Question::ServerMode => {
                // The power may have changed while the question waited.
                let (on, mains) = {
                    let s = self.shared();
                    (s.server_mode, s.may_serve())
                };
                match servermode::may_ask_to_turn_on(on, mains) {
                    Ok(()) => self.set_server_mode(true),
                    Err(refusal) => self.shared().server_note = refusal.message.into(),
                }
            }
        }
        if self.show_settings {
            self.show(); // the panel still shows the question
        }
    }

    /// Drops the question without allowing it; `why` is for the status.
    fn cancel_approval(&mut self, why: &str) {
        let Some(approval) = self.approval.take() else {
            return;
        };
        match approval.question {
            Question::Hosts { .. } => println!("scene: not allowed ({why}), unchanged"),
            Question::Relink { source, key, .. } => {
                println!("secret: {source} {key} not reconnected ({why})")
            }
            Question::Firmware(_) => {
                println!("update: not installed ({why})");
                let mut s = self.shared();
                s.firmware_busy = false;
                s.firmware_note = format!("Not installed: {why}");
            }
            Question::ServerMode => {
                println!("server mode: not turned on ({why})");
                self.shared().server_note = format!("Server mode not turned on: {why}");
            }
            Question::Package { package, .. } => {
                self.package_note(format!("{} {} not kept: {why}", package.name, package.version));
            }
        }
        self.show();
    }

    /// The owner held the button: switches to the uploaded image and restarts into it.
    fn install(&mut self, offer: &FirmwareOffer) {
        self.read_battery();
        let (mains, volts) = {
            let s = self.shared();
            (s.on_mains, s.battery)
        };
        let switched = firmware::may_install(mains, volts.map(|v| battery::percent(v) as u8))
            .map_err(str::to_string)
            .and_then(|()| update::switch_to(offer));
        if let Err(why) = switched {
            println!("update: not installed: {why}");
            let mut s = self.shared();
            s.firmware_busy = false;
            s.firmware_note = format!("Not installed: {why}");
            drop(s);
            if !self.show_settings {
                self.show();
            }
            return;
        }
        println!("update: restarting into {}", offer.version);
        let mut canvas = Canvas::planes(&mut self.frame);
        canvas.clear(White);
        canvas.text(find_font("bold32").unwrap(), 32, 24, "Restarting into the new firmware", Black, Align::Left, 736);
        let note = "If it does not start properly, press reset: the device goes back to the previous one.";
        canvas.text(find_font("sans18").unwrap(), 32, 90, note, Black, Align::Left, 736);
        if let Err(e) = self.panel.show(&self.frame[..FRAME_BYTES]) {
            info!("panel: {e}");
        }
        flush_readings(&mut self.shared().readings);
        update::restart();
    }

    /// "Update firmware" on the settings menu: asks the website, downloads what it has if it
    /// is newer, and asks for the top button. The menu says how it went.
    fn update_by_button(&mut self) {
        info!("button: update from the website");
        self.firmware_note("Asking the website.");
        self.show();
        self.firmware_from_site(true);
        if self.approval.is_none() && self.show_settings {
            self.show();
        }
    }

    fn firmware_note(&self, note: impl Into<String>) {
        let note = note.into();
        println!("update: {note}");
        self.shared().firmware_note = note;
    }

    /// Asks the project's website what it publishes and, if wanted and it is not what runs,
    /// downloads it into the unused slot and asks the owner. Only ever on the owner's request.
    fn firmware_from_site(&mut self, install: bool) {
        if self.shared().firmware_busy {
            return println!("update: one is already under way or waiting");
        }
        if self.ap.is_some() {
            return self.firmware_note("Close the access point first, so the device can reach the website.");
        }
        self.firmware_note("Asking the website.");
        let found = self.go_online().and_then(|()| {
            let url = format!("{}{}", firmware::SITE, firmware::MANIFEST);
            let list = net::https_get(&url, 4096).map_err(|e| e.to_string())?;
            Ok(firmware::published(&list)?)
        });
        let published = match found {
            Ok(published) => published,
            Err(e) => return self.firmware_note(format!("Could not ask the website: {e}")),
        };
        let running = self.shared().firmware.0.clone();
        if firmware::is_published(&running, &published.version) {
            return self.firmware_note(format!("Up to date: the website has {}.", published.version));
        }
        if !install {
            return self.firmware_note(format!("The website has {}; this device runs {running}.", published.version));
        }
        if let Err(e) = self.claim_slot() {
            return self.firmware_note(format!("Not installed: {e}"));
        }
        match self.download_firmware(&published.file) {
            Ok(offer) => self.ask(Question::Firmware(offer)),
            Err(e) => {
                self.shared().firmware_busy = false;
                self.firmware_note(format!("Not installed: {e}"));
            }
        }
    }

    /// Takes the unused slot for a download, if an update may start now.
    fn claim_slot(&mut self) -> Result<(), String> {
        if update::on_trial() {
            return Err("the firmware just installed is still on trial".into());
        }
        self.read_battery();
        let mut s = self.shared();
        // An upload may have begun while the website was asked.
        if s.firmware_busy {
            return Err("another update is under way".into());
        }
        firmware::may_install(s.on_mains, s.battery.map(|v| battery::percent(v) as u8))?;
        s.firmware_busy = true;
        Ok(())
    }

    /// Writes the website's image into the unused slot, which the caller has claimed.
    fn download_firmware(&mut self, file: &str) -> Result<FirmwareOffer, String> {
        self.firmware_note("Downloading from the website.");
        let mut incoming = update::Incoming::default();
        let url = format!("{}{file}", firmware::SITE);
        let started = Instant::now();
        net::https_read_within(&url, update::slot_size(), FIRMWARE_DOWNLOAD_AT_MOST, |piece| incoming.take(piece))
            .map_err(|e| e.to_string())?;
        info!("update: downloaded in {} s", started.elapsed().as_secs());
        incoming.finish()
    }

    /// While new firmware is on trial: keeps it once it has proved itself, or goes back.
    fn judge_trial(&mut self, web_ok: bool, uptime: u64) {
        match firmware::trial(self.panel_ok, web_ok, uptime) {
            Trial::Wait => {}
            Trial::Keep => match update::keep() {
                Ok(()) => {
                    println!("update: the new firmware passed its trial and is kept");
                    let mut s = self.shared();
                    s.firmware_on_trial = false;
                    s.firmware_note = "The last update was installed.".into();
                }
                Err(e) => info!("update: cannot keep this firmware: {e}"),
            },
            Trial::GoBack => {
                println!("update: the new firmware failed its trial, going back");
                let why = update::go_back();
                info!("update: cannot go back: {why}");
                self.shared().firmware_on_trial = false;
            }
        }
    }

    fn draw_approval_page(&mut self) {
        let Some(approval) = &self.approval else {
            return;
        };
        let mut canvas = Canvas::planes(&mut self.frame);
        canvas.clear(White);
        let font = |name: &str| find_font(name).unwrap();
        match &approval.question {
            Question::Hosts { hosts, .. } => {
                canvas.text(font("bold32"), 32, 24, "Allow a new address?", Black, Align::Left, 736);
                canvas.fill_rect(32, 70, 736, 2, Black);
                // Every address is shown whole, on as many lines as it takes.
                let plain = hosts.iter().any(|(_, host)| host.starts_with("http://"));
                let bottom = if plain { 326 } else { 366 };
                let (mut y, mut shown) = (90, 0);
                for (id, host) in hosts {
                    let lines = wrap(font("bold24"), host, 736, 0);
                    if shown > 0 && y + 26 + 28 * lines.len() as i32 > bottom {
                        break;
                    }
                    canvas.text(font("sans18"), 32, y, &format!("\"{id}\" will fetch from"), Black, Align::Left, 736);
                    y += 26;
                    for line in lines {
                        canvas.text(font("bold24"), 32, y, &line, Black, Align::Left, 736);
                        y += 28;
                    }
                    y += 24;
                    shown += 1;
                }
                if hosts.len() > shown {
                    canvas.text(
                        font("sans18"),
                        32,
                        y - 12,
                        &format!("and {} more", hosts.len() - shown),
                        Black,
                        Align::Left,
                        736,
                    );
                }
                if plain {
                    canvas.text(font("bold24"), 32, 336, "http:// is not encrypted.", Black, Align::Left, 736);
                    canvas.text(
                        font("sans18"),
                        32,
                        366,
                        "Others on your network can read what is sent, tokens too.",
                        Black,
                        Align::Left,
                        736,
                    );
                }
            }
            Question::Relink { source, key, from, to } => {
                canvas.text(font("bold32"), 32, 24, "Reconnect a saved secret?", Black, Align::Left, 736);
                canvas.fill_rect(32, 70, 736, 2, Black);
                canvas.text(font("bold24"), 32, 90, &format!("\"{source}\", setting {key}"), Black, Align::Left, 736);
                let mut y = 138;
                for (label, what) in [("It was entered for", from), ("From now on it is given to", to)] {
                    canvas.text(font("sans18"), 32, y, label, Black, Align::Left, 736);
                    y += 26;
                    // Whole, so that no part of an address (its port, say) is hidden.
                    for line in wrap(font("bold24"), what, 736, 3) {
                        canvas.text(font("bold24"), 32, y, &line, Black, Align::Left, 736);
                        y += 28;
                    }
                    y += 20;
                }
            }
            Question::Firmware(offer) => {
                canvas.text(font("bold32"), 32, 24, "Install new firmware?", Black, Align::Left, 736);
                canvas.fill_rect(32, 70, 736, 2, Black);
                canvas.text(font("bold24"), 32, 90, &format!("Version {}", offer.version), Black, Align::Left, 736);
                let digest = &offer.sha256[..offer.sha256.len().min(16)];
                let facts = [format!("{} bytes", offer.size), format!("sha256 {digest}...")];
                let mut y = 128;
                for line in facts {
                    canvas.text(font("sans18"), 32, y, &line, Black, Align::Left, 736);
                    y += 28;
                }
                canvas.text(font("bold24"), 32, 232, "It is not signed.", Black, Align::Left, 736);
                let lines = [
                    "Nothing shows who made it: allow it only if you sent it yourself.",
                    "It can do anything with this device and what is saved on it.",
                    "If it does not start properly, the device goes back to this firmware.",
                ];
                let mut y = 270;
                for line in lines {
                    canvas.text(font("sans18"), 32, y, line, Black, Align::Left, 736);
                    y += 30;
                }
            }
            Question::ServerMode => {
                canvas.text(font("bold32"), 32, 24, "Turn on server mode?", Black, Align::Left, 736);
                canvas.fill_rect(32, 70, 736, 2, Black);
                canvas.text(font("bold24"), 32, 90, "While it is on, this device:", Black, Align::Left, 736);
                let lines = [
                    "stays awake, and needs mains power",
                    "answers anyone on your network at /apps/",
                    "takes data pushed to it with a key, at /data/",
                    "turns itself off if it finds it is on battery",
                ];
                let mut y = 130;
                for line in lines {
                    canvas.text(font("sans18"), 44, y, &format!("- {line}"), Black, Align::Left, 724);
                    y += 30;
                }
            }
            Question::Package { package, host, update, allows, .. } => {
                let title = if *update { "Update this package?" } else { "Add this package?" };
                canvas.text(font("bold32"), 32, 24, title, Black, Align::Left, 736);
                canvas.fill_rect(32, 70, 736, 2, Black);
                canvas.text(
                    font("bold24"),
                    32,
                    82,
                    &format!("{} {}", package.name, package.version),
                    Black,
                    Align::Left,
                    736,
                );
                let written = *host == net::host_of(LOCAL_URL);
                let from = if written { "written in this device's editor".to_string() } else { format!("from {host}") };
                canvas.text(font("sans18"), 32, 116, &from, Black, Align::Left, 736);
                // The start of the hash: compare it with where you got the package.
                let digest = package.hash.strip_prefix("sha256:").unwrap_or(&package.hash);
                canvas.text(
                    font("sans18"),
                    32,
                    140,
                    &format!("sha256 {}...", &digest[..digest.len().min(16)]),
                    Black,
                    Align::Left,
                    736,
                );
                canvas.text(font("bold24"), 32, 174, "Approving it allows:", Black, Align::Left, 736);
                let mut y = 208;
                for line in allows {
                    canvas.text(font("sans18"), 44, y, line, Black, Align::Left, APPROVAL_WIDTH);
                    y += 24;
                }
            }
        }
        canvas.fill_rect(32, 400, 736, 1, Black);
        canvas.text(
            font("sans18"),
            32,
            416,
            "Hold the top button 2 s to allow it. Any other button says no.",
            Black,
            Align::Left,
            736,
        );
        let mut s = self.shared();
        s.page = "settings";
        drop(s);
        self.frame_secrets = Secrets::None;
    }

    // ------------------------------------------------------------ packages

    /// Reads the library from flash, with each approved package's file checked
    /// against its approved hash, and gives the scene what it can run.
    fn load_packages(&mut self) {
        let mut list = Vec::new();
        let mut info = Vec::new();
        for record in &self.library.records {
            let mut problem: Option<String> = None;
            if !record.loaded {
                problem = Some("unloaded".into());
            } else if record.approved.as_deref() != Some(record.hash.as_str()) {
                problem = Some("waiting for approval".into());
            } else {
                match pkgstore::read(&record.id) {
                    None => problem = Some("its file is missing: load it again, or update it".into()),
                    Some(bytes) => match self.library.open(&record.id, &bytes) {
                        Ok(package) => list.push(package),
                        Err(e) => problem = Some(e),
                    },
                }
            }
            let mut item = Value::map();
            item.set("id", record.id.as_str())
                .set(
                    "kind",
                    if record.kind == opentabula_script::package::PackageKind::Library { "library" } else { "widget" },
                )
                .set("version", record.version.as_str())
                .set("host", net::host_of(&record.url))
                .set("hash", record.hash.as_str())
                .set("loaded", record.loaded)
                .set("approved", record.approved.as_deref() == Some(record.hash.as_str()))
                .set("problem", problem);
            info.push(item);
        }
        // A file with no entry in the library is left over from an interrupted change.
        for id in pkgstore::ids() {
            if !self.library.records.iter().any(|r| r.id == id) {
                pkgstore::remove(&id);
            }
        }
        builtin::set_packages(list);
        self.shared().packages_info = Value::from(info);
    }

    /// Joins the network and sets the clock, as a fetch needs.
    fn go_online(&mut self) -> Result<(), String> {
        if self.config.ssid.is_empty() || option_env!("OT_TEST_OFFLINE").is_some() {
            return Err("no network".into());
        }
        let net = self.net.as_mut().ok_or("no Wi-Fi radio")?;
        net.join(&self.config.ssid, &self.config.password).map_err(|e| e.to_string())?;
        net.power_save(!self.show_settings);
        net.sync_clock().map_err(|e| e.to_string())?;
        self.note_network();
        Ok(())
    }

    /// What happened to a package. While a package question waits, the note keeps saying so.
    fn package_note(&self, note: impl Into<String>) {
        let mut note = note.into();
        if let Some(Approval { question: Question::Package { package, .. }, .. }) = &self.approval {
            let waiting = waiting_note(package);
            if note != waiting {
                note = format!("{note}. {waiting}");
            }
        }
        println!("package: {note}");
        self.shared().package_note = note;
    }

    /// Downloads a package file. It is only shown, not kept: keeping and running
    /// it wait for the owner to hold the top button.
    fn download_package(&mut self, url: &str) -> Result<Vec<u8>, String> {
        if self.ap.is_some() {
            return Err("the access point is on: close it first, so the device can reach the network".into());
        }
        self.go_online()?;
        let host = net::host_of(url);
        if host.is_empty() {
            return Err("not an https address".into());
        }
        let reply = net::http_get(url, &[], &[host], pkgstore::MAX_FILE, true)?;
        if reply.status != 200 {
            return Err(format!("HTTP {}", reply.status));
        }
        Ok(reply.body)
    }

    /// Asks the owner about a package from `url`, unless the page cannot show in full what
    /// it sends and is given: then it is not offered.
    fn ask_package(&mut self, library: Library, package: Package, bytes: Vec<u8>, url: &str, update: bool) {
        let keeps = self.secrets_for_package(&package, url, update);
        let installed = builtin::packages();
        let old = installed.iter().find(|p| p.id == package.id);
        let written = url.starts_with(LOCAL_URL);
        let Some(allows) = package.approval(old, update, &keeps, written) else {
            return self.package_note(format!("{}: asks for more than the screen can show", package.name));
        };
        let waiting = waiting_note(&package);
        let host = net::host_of(url);
        self.ask(Question::Package { library, package: Box::new(package), bytes, host, update, allows });
        self.package_note(waiting);
    }

    fn change_package(&mut self, change: PackageChange) {
        match change {
            PackageChange::Add(url) => {
                self.package_note("downloading");
                let result = self.download_package(&url).and_then(|bytes| {
                    let mut library = self.library.clone();
                    let package = library.add(&url, &bytes)?;
                    Ok((library, package, bytes))
                });
                match result {
                    Ok((library, package, bytes)) => {
                        self.ask_package(library, package, bytes, &url, false);
                    }
                    Err(e) => self.package_note(format!("not added: {e}")),
                }
            }
            PackageChange::Write(bytes) => {
                let mut library = self.library.clone();
                match library.install_local(&bytes) {
                    Ok((package, update)) => {
                        let url = format!("{LOCAL_URL}{}", package.id);
                        self.ask_package(library, package, bytes, &url, update);
                    }
                    Err(e) => self.package_note(format!("not installed: {e}")),
                }
            }
            PackageChange::Update(id) => {
                let url = match self.library.download_url(&id) {
                    Ok(url) => url,
                    Err(e) => return self.package_note(e),
                };
                self.package_note("downloading");
                let result = self.download_package(&url).and_then(|bytes| {
                    let mut library = self.library.clone();
                    let package = library.update(&id, &bytes)?;
                    Ok((library, package, bytes))
                });
                match result {
                    Ok((library, package, bytes)) => {
                        self.ask_package(library, package, bytes, &url, true);
                    }
                    Err(e) => self.package_note(format!("not updated: {e}")),
                }
            }
            PackageChange::Unload(id) => {
                let mut library = self.library.clone();
                if let Err(e) = library.unload(&id) {
                    return self.package_note(e);
                }
                // The data its sources fetched and the secrets saved for them stay.
                self.keep_library(library, Some(&id), format!("{id} unloaded"));
            }
            PackageChange::Load(id) => {
                let url = match self.library.download_url(&id) {
                    Ok(url) => url,
                    Err(e) => return self.package_note(e),
                };
                self.package_note("downloading");
                let result = self.download_package(&url).and_then(|bytes| {
                    let mut library = self.library.clone();
                    library.load(&id, &bytes)?;
                    pkgstore::write(&id, &bytes).map_err(|e| e.to_string())?;
                    Ok(library)
                });
                match result {
                    Ok(library) => self.keep_library(library, None, format!("{id} loaded")),
                    Err(e) => self.package_note(format!("not loaded: {e}")),
                }
            }
            PackageChange::Remove(id) => {
                let mut library = self.library.clone();
                if let Err(e) = library.remove(&id) {
                    return self.package_note(e);
                }
                pkgstore::remove(&id);
                // Another file under the same id must not take these over.
                let using = self.sources_of_package(&id);
                self.forget_sources(&using);
                match keep::save_library(&library.to_json()) {
                    Ok(()) => {
                        self.library = library;
                        self.load_packages();
                        self.plan_sources();
                        self.package_note(format!("{id} removed"));
                        if !self.show_settings {
                            self.show();
                        }
                    }
                    Err(e) => self.package_note(format!("cannot save the library: {e}")),
                }
            }
        }
    }

    /// Saves a changed library and lets the scene see it; `drop_file` names a
    /// package whose file goes once the library says so.
    fn keep_library(&mut self, library: Library, drop_file: Option<&str>, done: String) {
        if let Err(e) = keep::save_library(&library.to_json()) {
            return self.package_note(format!("cannot save the library: {e}"));
        }
        if let Some(id) = drop_file {
            pkgstore::remove(id);
        }
        self.library = library;
        self.load_packages();
        self.plan_sources();
        self.package_note(done);
        if !self.show_settings {
            self.show();
        }
    }

    /// The owner held the button: keeps the file, records the approval, and
    /// lets the scene use the package.
    fn commit_package(&mut self, mut library: Library, package: Package, bytes: &[u8], update: bool) {
        // Worked out against the version still installed.
        let url = library.records.iter().find(|r| r.id == package.id).map(|r| r.url.clone()).unwrap_or_default();
        let carried = if update { self.secrets_for_package(&package, &url, true) } else { Vec::new() };
        let using = self.sources_of_package(&package.id);
        let before: Vec<(String, String)> = {
            let specs = self.shared().sources.clone();
            specs
                .iter()
                .filter(|s| using.contains(&s.id))
                .filter_map(|s| Some((s.id.clone(), self.binding_of(s)?)))
                .collect()
        };
        if let Err(e) = library.approve(&package.id, &package.hash, true) {
            return self.package_note(format!("not approved: {e}"));
        }
        if let Err(e) = pkgstore::write(&package.id, bytes) {
            return self.package_note(format!("not kept: {e}"));
        }
        if let Err(e) = keep::save_library(&library.to_json()) {
            pkgstore::remove(&package.id);
            return self.package_note(format!("cannot save the library: {e}"));
        }
        self.library = library;
        // An update keeps the data; a package added afresh starts without it.
        if !update {
            self.forget_sources(&using);
        }
        self.load_packages();
        if update {
            self.carry_secrets(before, &carried);
        }
        self.plan_sources();
        self.note_disconnected();
        self.package_note(format!("{} {} allowed and kept", package.name, package.version));
        if !self.show_settings {
            self.show();
        }
    }

    // ------------------------------------------------------------ sources

    /// The schedule's steady clock, in seconds.
    fn clock(&self) -> i64 {
        self.epoch.elapsed().as_secs() as i64
    }

    /// Starts the schedule for the scene's sources: loads what was kept, and
    /// counts a kept data set that is recent as already fetched.
    fn plan_sources(&mut self) {
        self.refresh_secrets_info();
        let sources = self.shared().sources.clone();
        let (now, wall) = (self.clock(), net::unix_time() as i64);
        let mut jobs = Vec::new();
        let kept_data = keep::lock_data();
        let mut data = Value::map();
        for spec in &sources {
            let Ok(manifest) = Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default()) else {
                continue;
            };
            let key = schedule::store_key(&spec.id);
            let kept = keep::load(&key);
            if let Some((set, _)) = &kept {
                data.set(&spec.id, set.clone());
            }
            if !manifest.fetch {
                continue;
            }
            let (every, tolerance) = spec.every(manifest.every_minutes, manifest.tolerance_minutes);
            let mut job = Job::new(&spec.id, Plan::from_minutes(every, tolerance));
            if let Some((_, at)) = kept {
                let age = wall - at;
                if at > 0 && wall > CLOCK_SET_AFTER && (0..job.plan.every).contains(&age) {
                    job.status.record(now - age, true);
                }
            }
            jobs.push(job);
        }
        self.shared().data = data;
        drop(kept_data);
        self.next_sources = (!jobs.is_empty()).then(Instant::now);
        self.jobs = jobs;
        self.publish_jobs();
        self.take_time_zone();
    }

    /// Runs the sources that are due (and those about to be), keeps what they
    /// fetched, and redraws if it changed. Joins the network first if need be.
    fn run_sources(&mut self, radio_on: bool) {
        if self.jobs.is_empty() {
            self.next_sources = None;
            return;
        }
        let retry = Some(Instant::now() + RETRY_EVERY);
        if self.ap.is_some() || self.approval.is_some() {
            self.next_sources = retry; // joining a network would end the access point
            return;
        }
        let online = (|| -> Result<(), net::Error> {
            if self.config.ssid.is_empty() || option_env!("OT_TEST_OFFLINE").is_some() {
                return Err("no network".into());
            }
            let net = self.net.as_mut().ok_or("no Wi-Fi radio")?;
            net.join(&self.config.ssid, &self.config.password)?;
            net.power_save(!self.show_settings);
            net.sync_clock()
        })();
        if let Err(e) = online {
            info!("sources: no network ({e})");
            self.shared().last_update = format!("failed: no network ({e})");
            self.next_sources = retry;
            if self.conditions().on_battery_terms() {
                // Counted as failed runs, so that they back off rather than wake every 2 minutes.
                let now = self.clock();
                for i in schedule::batch_with(&self.jobs, now, MAX_BATCH, radio_on) {
                    self.jobs[i].status.record(now, false);
                }
                self.next_sources = schedule::next_wake(&self.jobs, now).map(|at| self.instant_in(at - now));
                self.publish_jobs();
            }
            return;
        }
        self.note_network();
        let (specs, context) = {
            let s = self.shared();
            (s.sources.clone(), s.context())
        };
        let approved = self.config.hosts.clone();
        // Each source gets what was saved for exactly what it is now.
        let saved = self.shared().source_secrets.clone();
        let handed: Vec<(String, Value)> = specs
            .iter()
            .filter_map(|spec| Some((spec.id.clone(), secrets::connected(&saved, &self.binding_of(spec)?))))
            .collect();
        let no_secrets = Value::map();
        let (latitude, longitude, place) = (self.config.latitude, self.config.longitude, self.config.place.clone());
        let now = self.clock();
        let mut store = FetchStore(self.shared.clone());
        let (reports, next) =
            schedule::run_wake_with(&mut self.jobs, now, &mut store, MAX_BATCH, radio_on, |id, current, _| {
                let spec = specs.iter().find(|s| s.id == id).ok_or("unknown source")?;
                let lua = builtin::source(&spec.script).ok_or("no such source")?;
                let manifest = Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default())?;
                let settings = manifest.resolve_with_secrets(
                    &spec.settings,
                    handed.iter().find(|(i, _)| i == id).map_or(&no_secrets, |(_, v)| v),
                );
                let settings = manifest.with_location(settings, latitude, longitude, &place);
                // What a source may contact: its manifest's hosts, and the addresses
                // of its `site` settings that the owner approved.
                let mut hosts = manifest.open_hosts(&settings);
                hosts.extend(manifest.site_hosts(&settings).into_iter().filter(|h| approved.contains(h)));
                let http =
                    |url: &str, headers: &[(String, String)]| net::http_get(url, headers, &hosts, MAX_BODY, false);
                let env = FetchEnv { hosts: &hosts, http: &http };
                let library = |name: &str| builtin::library(&spec.script, name);
                let ctx = Context { width: 0, height: 0, ..context };
                let out = run_fetch(&lua, &spec.script, current, &settings, &env, ctx, Limits::fetch(), Some(&library));
                info!("source {id}: {} requests, {} ms", out.requests, out.outcome.milliseconds);
                if out.outcome.ok {
                    Ok(out.data)
                } else {
                    Err(out.outcome.error)
                }
            });
        let mut changed = false;
        for report in &reports {
            use schedule::Outcome::*;
            let _data = keep::lock_data();
            let kept = keep::load(&schedule::store_key(&report.id)).map(|(set, _)| set);
            let (text, did_change) = match &report.outcome {
                Fetched { changed } => ("ok".to_string(), *changed),
                ServiceFailed { changed } => {
                    // The source says why in its `error` value (no addresses in it).
                    let why = kept.as_ref().and_then(|set| set.get("error")).and_then(Value::as_str);
                    (why.unwrap_or("the service did not answer").to_string(), *changed)
                }
                Failed(why) => (why.clone(), false),
            };
            info!("source {}: {text}", report.id);
            changed |= did_change;
            let mut s = self.shared();
            s.source_status.set(&report.id, text);
            if let Some(set) = kept {
                s.data.set(&report.id, set);
            }
        }
        self.next_sources = next.map(|at| self.instant_in(at - now));
        self.publish_jobs();
        self.take_time_zone();
        let failed: Vec<String> = reports
            .iter()
            .filter(|r| !matches!(r.outcome, schedule::Outcome::Fetched { .. }))
            .map(|r| r.id.clone())
            .collect();
        let mut s = self.shared();
        s.last_update = if failed.is_empty() { "ok".to_string() } else { format!("failed: {}", failed.join(", ")) };
        if reports.iter().any(|r| matches!(r.outcome, schedule::Outcome::Fetched { .. })) {
            s.fetched_at = wall_clock();
        }
        drop(s);
        self.show_main_if_due(changed);
    }

    /// After a fetch chosen on the settings menu, however it went: the menu says how, then closes.
    fn fetch_done(&mut self) {
        if std::mem::take(&mut self.fetching) && self.show_settings {
            let failed = self.shared().last_update.starts_with("failed");
            self.show(); // it said "fetching now"
            self.close_at = Some(Instant::now() + if failed { CLOSE_AFTER_FAILURE } else { CLOSE_AFTER_FETCH });
        }
    }

    /// The time zone, from what a forecast source (data of kind weather/1) last kept: the
    /// shown scene's, or any saved scene's. Without one the device keeps what it had.
    fn take_time_zone(&mut self) {
        let mut specs = self.shared().sources.clone();
        specs.extend(self.saved_sources().unwrap_or_default());
        let weather = specs.iter().filter(|spec| {
            Manifest::parse(&builtin::manifest(&spec.script).unwrap_or_default())
                .is_ok_and(|m| m.provides.as_deref() == Some("weather/1"))
        });
        let found = weather
            .filter_map(|spec| keep::load(&schedule::store_key(&spec.id)))
            .filter_map(|(set, at)| match set.get("utc_offset") {
                Some(Value::Int(offset)) => {
                    Some((at, *offset, set.get("zone").and_then(Value::as_str).unwrap_or("").to_string()))
                }
                _ => None,
            })
            .max_by_key(|(at, _, _)| *at);
        let Some((_, offset, zone)) = found else {
            return;
        };
        let mut s = self.shared();
        if s.utc_offset != Some(offset) || s.zone != zone {
            info!("time zone: {zone} ({offset} s)");
        }
        s.utc_offset = Some(offset);
        s.zone = zone.clone();
        drop(s);
        self.zone = zone;
    }

    // ------------------------------------------------------------ sleep

    fn instant_in(&self, seconds: i64) -> Instant {
        Instant::now() + Duration::from_secs(seconds.max(0) as u64)
    }

    fn conditions(&self) -> Conditions {
        let s = self.shared();
        Conditions {
            policy: Policy::parse(&self.config.sleep).unwrap_or_default(),
            usb_host: sleep::usb_host(),
            on_mains: s.on_mains,
            test: self.test_left > 0,
            on_trial: s.firmware_on_trial,
            firmware_busy: s.firmware_busy,
            approval_waiting: self.approval.is_some(),
            access_point: self.ap.is_some(),
            settings_open: self.show_settings,
            server_mode: s.server_mode,
            work_waiting: s.pending.is_some()
                || s.fetch_asked.is_some()
                || s.redraw
                || self.injected.iter().any(Option::is_some),
            awake: self.epoch.elapsed().as_secs(),
            fresh_start: self.fresh_start,
            usb_settling: self.look_at_usb.is_some() && !self.fresh_start,
            since_press: self.pressed_at.map(|at| at.elapsed().as_secs()),
            battery_empty: self.charge.charge == Charge::Empty,
        }
    }

    /// Takes up where the last sleep left off.
    fn recall(&mut self, carried: &Carried) {
        let slept = carried.slept(sleep::clock());
        let age = |seconds: i64| Duration::from_secs(seconds.saturating_add(slept).max(0) as u64);
        self.picture = carried.picture;
        self.drawn_once = carried.picture.is_some();
        self.drawn_stale = carried.drawn_stale;
        self.test_left = carried.test_left;
        self.test_seconds = carried.test_seconds;
        self.test_millivolts = carried.test_millivolts;
        self.charge = carried.charge;
        self.refreshed = carried.refreshed_age.map(|a| (Instant::now(), age(a)));
        self.full_at = carried.full_age.map(|a| (Instant::now(), age(a)));
        self.partials = carried.partials;
        self.drawn_with = (carried.drawn_time != 0).then_some((carried.drawn_time, carried.drawn_millivolts));
        self.shared().charge = carried.charge.charge;
        self.next_calendar = self.instant_in(carried.calendar_in - slept);
        self.calendar_failures = carried.calendar_failures;
        self.home_at = carried.home_in.map(|due| self.instant_in(due - slept));
        self.uses = carried.uses;
        self.last_reading = carried.reading_age.map(|a| (Instant::now(), age(a)));
        self.shared().readings = carried.readings.clone();
        self.wifi_seen = carried.wifi_age.map(|a| (Instant::now(), age(a)));
        self.zone = carried.zone.clone();
        {
            let shared = self.shared.clone();
            let mut s = shared.lock().unwrap();
            s.zone = carried.zone.clone();
            s.last_update = carried.last_update.clone();
            s.rssi = carried.rssi.unwrap_or(0) as i32;
            s.fetched_at = carried.fetched_at;
            s.last_calendar = carried.last_calendar.clone();
            if let (Some(calendar), false) = (&carried.calendar, self.config.calendar.is_empty()) {
                s.slots.set("cal", calendar.clone());
                self.calendar_got = carried.calendar_age.map(|a| (Instant::now(), age(a)));
            }
        }
        let now = self.clock();
        for job in &mut self.jobs {
            if let Some((_, status)) = carried.sources.iter().find(|(id, _)| *id == job.id) {
                job.status = rules::from_ages(*status, slept, now);
            }
        }
        // How each source's last run went, for the web page, which would otherwise show
        // nothing until the next run.
        for job in self.jobs.iter().filter(|job| job.status.last_attempt.is_some()) {
            let kept = keep::load(&schedule::store_key(&job.id)).map(|(set, _)| set);
            let why = kept.as_ref().and_then(|set| set.get("error")).and_then(Value::as_str);
            let text = match (job.status.failures, why) {
                (0, None) => "ok",
                (_, Some(why)) => why,
                (_, None) => "the last run failed",
            };
            self.shared().source_status.set(&job.id, text.to_string());
        }
        self.next_sources = schedule::next_wake(&self.jobs, now).map(|at| self.instant_in(at - now));
        self.publish_jobs();
    }

    /// What goes across a sleep of `seconds`.
    fn carry(&self, seconds: i64) -> Carried {
        let now = Instant::now();
        let clock = self.clock();
        let secs = |d: Duration| d.as_secs() as i64;
        let s = self.shared();
        let calendar = self.calendar_got.and_then(|_| s.slots.get("cal").cloned());
        let mut counts = s.sleep_counts;
        counts.last_awake_ms = sleep::awake_ms();
        counts.last_sleep_s = seconds;
        counts.awake_ms += counts.last_awake_ms;
        counts.wifi_ms += net::radio_ms();
        Carried {
            saved_at: sleep::clock(),
            picture: self.picture,
            drawn_stale: self.drawn_stale,
            zone: self.zone.clone(),
            last_update: s.last_update.clone(),
            rssi: (s.rssi != 0).then_some(i64::from(s.rssi)),
            fetched_at: s.fetched_at,
            calendar,
            calendar_age: self.calendar_got.map(|(at, age)| secs(at.elapsed() + age)),
            last_calendar: s.last_calendar.clone(),
            refreshed_age: self.refreshed.map(|(at, age)| secs(at.elapsed() + age)),
            full_age: self.full_at.map(|(at, age)| secs(at.elapsed() + age)),
            partials: self.partials,
            drawn_time: self.drawn_with.map_or(0, |(t, _)| t),
            drawn_millivolts: self.drawn_with.and_then(|(_, mv)| mv),
            charge: self.charge,
            test_millivolts: self.test_millivolts,
            sources: self.jobs.iter().map(|j| (j.id.clone(), rules::to_ages(j.status, clock))).collect(),
            counts,
            test_left: self.test_left,
            test_seconds: self.test_seconds,
            calendar_in: secs(self.next_calendar.saturating_duration_since(now)),
            calendar_failures: self.calendar_failures,
            home_in: self.home_at.map(|at| secs(at.saturating_duration_since(now))),
            uses: self.uses,
            reading_age: self.last_reading.map(|(at, age)| secs(at.elapsed() + age)),
            readings: s.readings.clone(),
            other_due: 0,
            high_power: self.high_power,
            wifi_age: None,
        }
    }

    /// What a timer wake is for: fetches what is due, sharing one Wi-Fi session, and draws
    /// the screen once if that, or the passing of time, changed it.
    fn wake_work(&mut self) {
        self.read_battery();
        let now = Instant::now();
        let due_in = |at: Instant| at.saturating_duration_since(now).as_secs() as i64;
        let sources_due = self.next_sources.is_some_and(|at| due_in(at) <= rules::DUE_SLACK);
        // The calendar is not in flash: if it could not be carried, it is fetched again
        // before anything is drawn without it.
        let calendar_lost = self.calendar_wanted() && self.calendar_got.is_none();
        if calendar_lost {
            self.next_calendar = now;
        }
        let calendar_due = self.calendar_wanted() && due_in(self.next_calendar) <= rules::DUE_SLACK;
        let held = self.network_held();
        let fetch = held.is_none() && calendar_due;
        self.holding_draw = true;
        if let Some(why) = held {
            info!("wake: no Wi-Fi, {why}");
        } else {
            if fetch {
                self.update_due(false, sources_due);
            }
            if sources_due || (fetch && !self.jobs.is_empty()) {
                self.run_sources(fetch);
            }
        }
        self.holding_draw = false;
        self.draw_wanted = false;
        // Drawn on every timer wake, since time alone may have changed it; the panel is only
        // refreshed if the picture differs. Not without a calendar that is there to be shown.
        let incomplete = held.is_some() && calendar_lost && self.charge.charge != Charge::Empty;
        if !incomplete {
            self.show_main_if_due(true);
        }
    }

    /// Seconds until each thing that needs the device awake again.
    fn deadlines(&self) -> Vec<i64> {
        if self.charge.charge == Charge::Empty {
            return vec![power::EMPTY_CHECK];
        }
        let now = Instant::now();
        let until = |at: Instant| at.saturating_duration_since(now).as_secs() as i64;
        // Wi-Fi waits out the quiet hours; the screen does not.
        let quiet = Quiet::parse(&self.config.quiet).zip(self.local_now());
        let network = |due_in: i64| quiet.map_or(due_in, |(q, local)| q.defer(due_in, local));
        let mut due = Vec::new();
        if self.calendar_wanted() {
            due.push(network(until(self.next_calendar)));
        }
        due.extend(self.next_sources.map(|at| network(until(at))));
        due.extend(self.redraws_due());
        due.extend(self.home_at.map(until));
        // The schedule's next scene, after the quiet hours if it falls in them.
        if let (Some(schedule), Some(local)) = (Schedule::parse(&self.config.schedule), self.local_now()) {
            let next = schedule.next_in(local).map(|due| quiet.map_or(due, |(q, local)| q.defer(due, local)));
            due.extend(next);
        }
        // Data going out of date changes the screen.
        let calendar_age = self.calendar_got.map(|(at, age)| at.elapsed() + age).filter(|_| self.uses.calendar);
        let limit = self.calendar_stale_after();
        if let Some(age) = calendar_age.filter(|age| *age < limit) {
            due.push(((limit - age).as_secs() as i64 + 1).max(rules::MIN_SLEEP));
        }
        due
    }

    /// Sleeps, unless something is due too soon. Returns only if it did not sleep.
    fn go_to_sleep(&mut self, power: &mut PinDriver<'_, Output>, down: [bool; 3]) {
        let Some(mut other) = rules::sleep_for(&self.deadlines()) else {
            return;
        };
        // The log's next reading may come before anything else; an empty battery is only
        // looked at as often as it already is.
        let reading = self.reading_due().filter(|_| self.charge.charge != Charge::Empty);
        let mut seconds = reading.map_or(other, |due| other.min(due.max(rules::MIN_SLEEP)));
        if self.test_left > 0 {
            if self.test_seconds > 0 && self.test_seconds < seconds {
                seconds = self.test_seconds;
                other = 0; // a shortened test sleep ends in a full wake
            }
            self.test_left -= 1;
        }
        let wifi_age = self.wifi_age();
        let mut carried = self.carry(seconds);
        carried.other_due = other;
        carried.wifi_age = wifi_age;
        println!("sleep: for {seconds} s, after {} ms awake", carried.counts.last_awake_ms);
        if let Some(net) = &mut self.net {
            net.radio_off();
        }
        // The panel's power; asleep, the board's pull-down holds it off.
        power.set_low().ok();
        if let Err(e) = sleep::enter(&carried, seconds, rules::wake_mask(board::BUTTONS, down)) {
            println!("sleep: cannot sleep: {e}");
            power.set_high().ok();
            self.test_left = 0;
            self.pressed_at = Some(Instant::now()); // not again at once
        }
    }

    fn sleep_command(&mut self, rest: &str, separator: char) {
        let mut rest = rest;
        let first = console::take_word(&mut rest, separator);
        if let Some(policy) = Policy::parse(first) {
            self.config.sleep = policy.name().into();
            self.save();
            self.shared().sleep_policy = policy.name();
            println!("sleep: {}", policy.name());
        } else if first == "test" {
            let count = console::take_word(&mut rest, separator);
            let cycles = if count == "off" { Some(0) } else { count.parse::<u32>().ok().filter(|n| *n <= 20) };
            let seconds = if rest.is_empty() { Some(0) } else { rest.parse::<i64>().ok().filter(|s| *s >= 10) };
            match (cycles, seconds) {
                (Some(cycles), Some(seconds)) => {
                    self.test_left = cycles;
                    self.test_seconds = seconds;
                    println!(
                        "sleep: the next {cycles} sleeps ignore USB and mains power (the USB port goes while asleep)"
                    );
                }
                _ => println!("usage: sleep test CYCLES [SECONDS, at least 10] | sleep test off"),
            }
        } else if first.is_empty() {
            let c = self.conditions();
            let s = self.shared();
            let n = s.sleep_counts;
            println!(
                "sleep: {}, {}; woke by {}; {} timer and {} button wakes since reset; last: {} ms awake, then {} s of sleep",
                s.sleep_policy,
                rules::may_sleep(&c).map_or_else(|why| format!("awake: {why}"), |()| "may sleep".into()),
                s.woke,
                n.timer_wakes,
                n.button_wakes,
                n.last_awake_ms,
                n.last_sleep_s,
            );
            let t = n.totals(sleep::awake_ms(), net::radio_ms());
            println!(
                "since reset: {} s awake, {} s with the radio on, {} wakes ({} by a button); refreshes: {} partial, {} full, {} grey",
                t.awake, t.wifi, t.wakes, t.buttons, t.partial, t.full, t.grey
            );
        } else {
            println!("usage: sleep | sleep auto|always|never | sleep test CYCLES [SECONDS]");
        }
    }

    fn quiet_command(&mut self, rest: &str) {
        let chosen = match rest.trim() {
            "" => {
                let set = if self.config.quiet.is_empty() { "none" } else { &self.config.quiet };
                return println!("quiet hours: {set} (quiet HH:MM-HH:MM | quiet off)");
            }
            "off" => String::new(),
            text => match Quiet::parse(text) {
                Some(quiet) => quiet.text(),
                None => return println!("usage: quiet HH:MM-HH:MM | quiet off"),
            },
        };
        self.config.quiet = chosen.clone();
        self.save();
        println!("quiet hours: {}", if chosen.is_empty() { "none" } else { &chosen });
        self.shared().quiet = chosen;
    }

    /// Whether there is a charger: by the power pin on a board that has one, else by the USB
    /// data lines. Those do not show every charger: `false` from them is not a sign of battery.
    fn charger_on_usb(&mut self, volts: Option<f32>) -> bool {
        let pin = powerpin::read();
        if self.power_pin != Some(pin) {
            println!("power pin: {}", pin.describe());
            self.power_pin = Some(pin);
        }
        if let Some(power) = pin.power() {
            return power;
        }
        let usb_host = sleep::usb_host();
        let moment = Moment {
            no_battery: volts.is_none(),
            usb_host,
            fresh_start: self.fresh_start || self.look_at_usb.is_some(),
            awake: self.epoch.elapsed().as_secs(),
            last: self.usb_probe_last.map(|(_, at)| at.elapsed().as_secs()),
        };
        let seen = |device: &Self| device.usb_probe_last.is_some_and(|(lines, _)| lines.verdict().charger());
        let before = seen(self);
        if self.usb_probe_auto && !usb_host {
            self.usb_probe(false, volts);
        } else if worth_reading(&moment) {
            self.usb_probe_last = Some((usbprobe::probe(), Instant::now()));
            if seen(self) != before {
                println!("power: {}", if before { "the charger on USB is gone" } else { "a charger on USB" });
            }
        }
        // An old answer says nothing about now: a computer may have taken the charger's place.
        !usb_host && seen(self)
    }

    /// Reads the USB data lines (`usbprobe`); prints what they say if `always` or it changed.
    fn usb_probe(&mut self, always: bool, volts: Option<f32>) {
        let lines = usbprobe::probe();
        let changed = self.usb_probe_last.is_none_or(|(last, _)| last != lines);
        self.usb_probe_last = Some((lines, Instant::now()));
        if always || changed {
            let battery = volts.map_or("battery not read".into(), |v| format!("battery {v:.2} V"));
            println!("usbprobe: {}: {}; {battery}", lines.code(), lines.verdict().describe());
        }
    }

    /// `i2c scan`: who answers on J4. `i2c pins`: which free pins something holds high, such
    /// as an I²C pull-up. `i2c scan SDA SCL`: who answers on two of those (docs/boards/seeed-ee04/sensors.md).
    fn i2c_command(&mut self, rest: &str) {
        use opentabula_core::i2cscan as scan;
        let rest = rest.trim();
        if rest == "pins" {
            let high = i2cscan::pulled_high(&board::FREE_PINS);
            return println!(
                "i2c pins: held high against a pull-down: {}; tried {:?}",
                if high.is_empty() { "none".into() } else { format!("{high:?}") },
                board::FREE_PINS
            );
        }
        let sensors = (i32::from(board::ROOM_SENSOR.0), i32::from(board::ROOM_SENSOR.1));
        let Some(pins) = rest.strip_prefix("scan").map(str::trim) else {
            return println!("usage: i2c scan | i2c pins | i2c scan SDA SCL");
        };
        let (sda, scl) = if pins.is_empty() {
            sensors
        } else {
            match scan::parse_pins(pins, &board::FREE_PINS, sensors) {
                Ok(pair) => pair,
                Err(e) => return println!("i2c: {e}"),
            }
        };
        let answer = if (sda, scl) == sensors {
            self.sensors.scan().ok_or_else(|| "no I2C bus on J4".to_string())
        } else {
            i2cscan::scan(sda, scl)
        };
        match answer {
            Ok(found) => println!("i2c scan, SDA GPIO{sda}, SCL GPIO{scl}: {}", scan::describe(&found)),
            Err(e) => println!("i2c scan, SDA GPIO{sda}, SCL GPIO{scl}: {e}"),
        }
    }

    fn usb_probe_command(&mut self, rest: &str) {
        match rest.trim() {
            "on" => {
                self.usb_probe_auto = true;
                println!(
                    "usbprobe: on until a reset or sleep: with each battery reading while no computer is seen, \
                     logged when it changes (Log tab, /log.txt). With a charger: sleep never first"
                );
            }
            "off" => {
                self.usb_probe_auto = false;
                println!("usbprobe: off");
            }
            "now" => {
                println!("usbprobe: the USB console goes for a moment; the answer is in the log too");
                FreeRtos::delay_ms(100);
                let volts = self.battery.as_mut().and_then(|b| b.volts());
                self.usb_probe(true, volts);
            }
            "" => {
                let auto = if self.usb_probe_auto { "on" } else { "off" };
                match self.usb_probe_last {
                    Some((lines, at)) => println!(
                        "usbprobe: {auto}; last, {} s ago: {}: {}",
                        at.elapsed().as_secs(),
                        lines.code(),
                        lines.verdict().describe()
                    ),
                    None => println!("usbprobe: {auto}; no reading yet"),
                }
            }
            _ => println!("usage: usbprobe [on|off|now]"),
        }
    }

    fn battery_command(&mut self, rest: &str, separator: char) {
        let mut rest = rest;
        let first = console::take_word(&mut rest, separator);
        if first == "test" {
            let volts = rest.trim().parse::<f64>().ok().filter(|v| (2.6..=4.3).contains(v));
            if volts.is_none() && rest.trim() != "off" {
                return println!("usage: battery test VOLTS | battery test off");
            }
            self.test_millivolts = volts.map(|v| (v * 1000.0).round() as i64);
            self.charge = ChargeWatch::default();
            self.charge_changed = true;
            self.read_battery();
            return;
        }
        self.read_battery();
        let volts = self.shared().battery.map_or("not read".into(), |v| format!("{v:.2} V"));
        let pretend = if self.test_millivolts.is_some() { " (pretended)" } else { "" };
        println!("battery: {volts}{pretend}, {}", self.charge.charge.name());
    }

    fn sensors_command(&mut self, rest: &str, separator: char) {
        let mut rest = rest;
        match console::take_word(&mut rest, separator) {
            "" => {
                self.read_sensors();
                let s = self.shared();
                let every = s.sensor_every.map_or("off".into(), |e| format!("every {} min", e / 60));
                let volts = s.battery.map_or("not read".into(), |v| format!("{v:.2} V"));
                let chip = s.chip.map_or("not read".into(), |c| format!("{:.1} C", tenths(c)));
                let panel = s.panel_temp.map_or("not read".into(), |c| format!("{:.1} C", tenths(c)));
                let wifi = match s.wifi_off {
                    Some(0) => "Wi-Fi on".into(),
                    Some(seconds) => format!("Wi-Fi off for {seconds} s"),
                    None => "Wi-Fi not used".into(),
                };
                let room = match (self.config.room, s.room) {
                    (false, _) => "off".into(),
                    (true, None) => "no sensor answers".into(),
                    (true, Some(c)) => format!("{:.1} C, {:.1} %", tenths(c.temperature), f64::from(c.humidity) / 10.0),
                };
                println!(
                    "sensors: battery {volts}, panel {panel}, chip {chip} ({wifi}), room {room}; log {every}, {} readings in flash, {} waiting",
                    keep::readings().len(),
                    s.readings.len()
                );
            }
            "days" => print!("{}{}", dailylog::CSV_HEADER, dailylog::csv(&keep::days())),
            // Before a reset that would lose them, such as flashing (flash.sh sends it).
            "save" => {
                let mut s = self.shared();
                let waiting = s.readings.len();
                flush_readings(&mut s.readings);
                println!("sensors: {waiting} reading(s) written, {} waiting", s.readings.len());
            }
            "log" => {
                let mut readings = keep::readings();
                readings.extend_from_slice(&self.shared().readings);
                print!("{}{}", sensorlog::CSV_HEADER, sensorlog::csv(&readings));
            }
            "every" => {
                let chosen = match rest.trim() {
                    "off" => "off",
                    "default" => "",
                    minutes if sensorlog::parse_minutes(minutes).is_some() => minutes,
                    _ => return println!("usage: sensors every MINUTES (1 to 1440) | sensors every off|default"),
                };
                self.config.sensors = chosen.into();
                self.save();
                let mut s = self.shared();
                s.sensor_every = sensorlog::every(chosen, s.on_mains);
                let every = s.sensor_every;
                drop(s);
                let shown = every.map_or("off".into(), |e| format!("every {} min", e / 60));
                println!("sensors: log {shown}{}", if chosen.is_empty() { " (the default)" } else { "" });
            }
            _ => println!("usage: sensors | sensors log | sensors days | sensors save | sensors every MINUTES|off|default"),
        }
    }

    fn room_command(&mut self, rest: &str) {
        match rest.trim() {
            "on" | "off" => {
                self.config.room = rest.trim() == "on";
                self.save();
                self.take_reading(Why::Awake);
                self.show_main_if_due(true);
            }
            "" => {}
            _ => return println!("usage: room on|off"),
        }
        let answer = self.shared().room;
        println!(
            "room sensor: {}",
            match (self.config.room, answer) {
                (false, _) => "off",
                (true, Some(_)) => "on",
                (true, None) => "on, but none answers at J4",
            }
        );
    }

    fn calendar_every_command(&mut self, minutes: &str) {
        if !minutes.is_empty() {
            if fetchplan::parse_minutes(minutes).is_none() {
                return println!("usage: calendar every MINUTES (15 to 1440)");
            }
            self.config.calendar_every = minutes.into();
            self.save();
            self.shared().calendar_every = self.calendar_every();
            self.next_calendar = Instant::now();
        }
        println!("calendar: fetched every {} min", self.calendar_every() / 60);
    }

    /// `None` goes back to the device's own name only.
    fn set_name(&mut self, name: Option<String>) {
        self.config.name = name.clone().unwrap_or_default();
        self.save();
        println!("name: {}", name.as_deref().map_or("removed".into(), |n| format!("{n}.local, being checked")));
        let mut s = self.shared();
        s.name_state = if name.is_some() { "checking" } else { "not set" }.into();
        s.chosen_name = name;
        drop(s);
        if self.show_settings {
            self.show();
        }
    }

    /// `None` removes the calendar.
    fn set_calendar(&mut self, url: Option<String>) {
        let removed = url.is_none();
        self.config.calendar = url.unwrap_or_default();
        self.save();
        self.shared().last_calendar = if removed { "not set" } else { "not yet" }.into();
        println!("{}", if removed { "calendar: removed" } else { "calendar: saved" });
        keep::remove(KEPT_CALENDAR);
        self.forget_data(); // so nothing from an earlier calendar stays on the panel
        self.fetch_all();
        if self.show_settings {
            self.show();
        }
    }

    fn set_status_bar(&mut self, mode: StatusBar) {
        self.config.status_bar = mode.name().into();
        self.save();
        self.shared().status_bar = mode;
        println!("status bar: {}", mode.name());
        self.bar_until = None;
        self.show_main_if_due(true);
    }

    /// Whether the status bar is drawn now.
    fn bar_shown(&self) -> bool {
        match self.shared().status_bar {
            StatusBar::Always => true,
            StatusBar::Off => false,
            StatusBar::Press => self.bar_until.is_some_and(|until| Instant::now() < until),
        }
    }

    /// A press on the main screen: the status bar shows for a while, if it shows on a press.
    fn bar_for_press(&mut self) {
        if self.shared().status_bar == StatusBar::Press {
            self.bar_until = Some(Instant::now() + Duration::from_secs(opentabula_core::settings::STATUS_BAR_SECONDS));
        }
    }

    /// Keeps the calendar's events in flash from now on, or stops and erases them.
    fn set_calendar_keep(&mut self, on: bool) {
        self.config.calendar_keep = on;
        self.save();
        self.shared().calendar_keep = on;
        if on {
            let calendar = self.calendar_got.and_then(|_| self.shared().slots.get("cal").cloned());
            if let Some(calendar) = calendar {
                self.keep_calendar(&calendar);
            }
        } else {
            keep::remove(KEPT_CALENDAR);
        }
        println!("calendar: {}", if on { "kept in flash" } else { "not kept in flash (erased)" });
    }

    /// Writes the calendar to flash, if the owner chose that. Without the time of the fetch,
    /// so an unchanged calendar is not written again.
    fn keep_calendar(&self, calendar: &Value) {
        if !self.config.calendar_keep || calendar.get("events").is_none() {
            return;
        }
        let bare = without(&without(calendar, "updated"), "stale");
        if let Err(e) = keep::save(KEPT_CALENDAR, &bare, net::unix_time() as i64) {
            info!("calendar: not kept ({e})");
        }
    }

    /// After a reset or power cut: the calendar from flash, if it was kept there and nothing
    /// newer came across sleep. Its age counts from when it was fetched.
    fn recall_kept_calendar(&mut self) {
        if !self.config.calendar_keep || self.config.calendar.is_empty() || self.calendar_got.is_some() {
            return;
        }
        let Some((mut calendar, at)) = keep::load(KEPT_CALENDAR) else {
            return;
        };
        let now = net::unix_time() as i64;
        let age = if at > 0 && now > CLOCK_SET_AFTER { (now - at).max(0) } else { 0 };
        let offset = self.shared().utc_offset.unwrap_or(0);
        let (updated, _) = updated_strings(at + offset);
        calendar.set("updated", updated).set("stale", false);
        self.shared().slots.set("cal", calendar);
        self.calendar_got = Some((Instant::now(), Duration::from_secs(age as u64)));
        info!("calendar: from flash, {} min old", age / 60);
    }

    /// Keeps a source's `secret_site` address, or removes it. The address is checked against the
    /// source's manifest here, and its host is approved: it was typed over the device's own access
    /// point, which is as much as holding the top button. It is never printed.
    fn set_secret(&mut self, source: &str, key: &str, address: Option<String>) {
        if address.is_none() {
            return self.remove_secret(source, key);
        }
        let spec = self.shared().sources.iter().find(|s| s.id == source).cloned();
        let spec_now = spec.clone();
        let manifest =
            spec.and_then(|spec| builtin::manifest(&spec.script)).and_then(|text| Manifest::parse(&text).ok());
        let Some(manifest) = manifest.filter(|m| m.secret_keys().contains(&key)) else {
            println!("secret: {source} has no secret setting {key}");
            return;
        };
        let is_text = manifest.secret_is_text(key);
        let url = match &address {
            Some(text) if is_text => match opentabula_script::manifest::normalize_secret_text(text) {
                Some(token) => Some(token),
                None => {
                    println!("secret: not fit to keep (plain characters, single spaces, up to 200)");
                    return;
                }
            },
            Some(text) => match opentabula_script::manifest::normalize_secret_site(text) {
                Some(url) => Some(url),
                None => {
                    println!("secret: not an address a source may use (https://, or http:// on the local network)");
                    return;
                }
            },
            None => None,
        };
        // Only an address approves its host; a token is no host.
        let host = url.as_deref().filter(|_| !is_text).and_then(|u| opentabula_script::manifest::site_host(u).ok());
        if let Some(host) = host {
            if !self.config.hosts.contains(&host) {
                self.config.hosts.push(host);
                self.save();
                self.shared().approved_hosts = self.config.hosts.clone();
            }
        }
        let (Some(url), Some(spec)) = (url.as_deref(), spec_now) else {
            return;
        };
        let Some(binding) = self.binding_of(&spec) else {
            return;
        };
        let store = self.shared().source_secrets.clone();
        match secrets::set(&store, &binding, key, url) {
            Ok(store) => {
                if self.save_secret_store(store) {
                    println!("secret: {source} {key} saved");
                    self.refetch(source);
                }
            }
            Err(e) => println!("secret: {e}"),
        }
    }

    /// Nothing fetched with another secret stays; the source runs again.
    fn refetch(&mut self, source: &str) {
        self.shared().data.set(source, Value::map());
        keep::remove(&schedule::store_key(source));
        // Until it has run, for the page that waits for the result.
        self.shared().last_update = "waiting to fetch".into();
        self.plan_sources();
    }

    /// The web's "reconnect": shows what would be sent where, and waits.
    fn ask_relink(&mut self, source: &str, key: &str) {
        let store = self.shared().source_secrets.clone();
        let spec = self.shared().sources.iter().find(|s| s.id == source).cloned();
        let now = spec.as_ref().and_then(|s| self.binding_of(s));
        let (Some(spec), Some(now)) = (spec, now) else {
            return println!("secret: no source called {source}");
        };
        let Some(from) = secrets::reusable(&store, &now, key) else {
            return println!("secret: nothing saved for {source} {key} to reuse");
        };
        println!("secret: {} {key}: waiting for the owner to hold the top button", spec.id);
        let (from, to) = (secrets::describe(&from), secrets::describe(&now));
        self.ask(Question::Relink { source: spec.id, key: key.into(), from, to });
    }

    /// For the web's secret form, never any value: `settings`, one entry for each
    /// secret setting of the scene's sources (whether it is set, and what a saved
    /// one that could be reused was entered for), and `saved`, the ones kept that
    /// no source gets at present.
    fn refresh_secrets_info(&mut self) {
        let (store, specs) = {
            let s = self.shared();
            (s.source_secrets.clone(), s.sources.clone())
        };
        let mut settings = Vec::new();
        for spec in &specs {
            let manifest = builtin::manifest(&spec.script).and_then(|text| Manifest::parse(&text).ok());
            let (Some(manifest), Some(binding)) = (manifest, self.binding_of(spec)) else {
                continue;
            };
            let has = secrets::connected(&store, &binding);
            for key in manifest.secret_keys() {
                let set = has.get(key).is_some();
                let label = manifest.settings.iter().find(|s| s.key == key).map_or(key, |s| s.label.as_str());
                let reuse = (!set).then(|| secrets::reusable(&store, &binding, key)).flatten();
                let mut item = Value::map();
                item.set("id", spec.id.as_str())
                    .set("key", key)
                    .set("label", label)
                    .set("token", manifest.secret_is_text(key))
                    .set("sensitive", manifest.secret_is_sensitive(key))
                    .set("set", set)
                    .set("reuse", reuse.map(|b| secrets::describe(&b)));
                settings.push(item);
            }
        }
        let mut saved = Vec::new();
        for binding in secrets::bindings(&store) {
            let id = binding.split('\n').next().unwrap_or("").to_string();
            if specs.iter().any(|s| s.id == id && self.binding_of(s).as_deref() == Some(binding.as_str())) {
                continue;
            }
            let Value::Map(values) = secrets::connected(&store, &binding) else {
                continue;
            };
            for (key, _) in &values {
                let mut item = Value::map();
                item.set("id", id.as_str()).set("key", key.as_str()).set("entered_for", secrets::describe(&binding));
                saved.push(item);
            }
        }
        let mut info = Value::map();
        info.set("settings", Value::from(settings)).set("saved", Value::from(saved));
        self.shared().secrets_info = info;
    }

    /// Uses a saved but disconnected secret for the source as it is now. It
    /// sends a secret somewhere it was not entered for: from the USB console, or
    /// after the question on the panel is answered.
    fn relink_secret(&mut self, source: &str, key: &str) {
        let spec = self.shared().sources.iter().find(|s| s.id == source).cloned();
        let manifest = spec.as_ref().and_then(|s| Manifest::parse(&builtin::manifest(&s.script)?).ok());
        let (Some(spec), Some(manifest)) = (spec, manifest) else {
            println!("secret: no source called {source} in the scene");
            return;
        };
        if !manifest.secret_keys().contains(&key) {
            println!("secret: {source} has no secret setting {key}");
            return;
        }
        let store = self.shared().source_secrets.clone();
        let Some(moved) = self.binding_of(&spec).and_then(|binding| secrets::relink(&store, &binding, key)) else {
            println!("secret: nothing saved for {source} {key} to relink");
            return;
        };
        // A secret address approves its host, as entering it did.
        let value = self
            .binding_of(&spec)
            .map(|b| secrets::connected(&moved, &b))
            .and_then(|v| v.get(key).and_then(Value::as_str).map(str::to_string));
        if let Some(value) = value.filter(|_| !manifest.secret_is_text(key)) {
            self.approve_secret_host(&value);
        }
        if self.save_secret_store(moved) {
            println!("secret: {source} {key} relinked");
            self.refetch(source);
        }
    }

    fn approve_secret_host(&mut self, url: &str) {
        if let Ok(host) = opentabula_script::manifest::site_host(url) {
            if !self.config.hosts.contains(&host) {
                self.config.hosts.push(host);
                self.save();
                self.shared().approved_hosts = self.config.hosts.clone();
            }
        }
    }

    /// Removes every saved copy of a secret.
    fn remove_secret(&mut self, source: &str, key: &str) {
        let store = self.shared().source_secrets.clone();
        let left = secrets::remove(&store, source, key);
        if left == store {
            println!("secret: nothing saved for {source} {key}");
        } else if self.save_secret_store(left) {
            println!("secret: {source} {key} removed");
            if self.shared().sources.iter().any(|s| s.id == source) {
                self.refetch(source);
            }
        }
    }

    /// The saved secrets by name, never their values.
    fn list_secrets(&self) {
        let (store, specs) = {
            let s = self.shared();
            (s.source_secrets.clone(), s.sources.clone())
        };
        let Value::Map(entries) = &store else { return };
        if entries.is_empty() {
            println!("secrets: none saved");
        }
        for (binding, values) in entries {
            let mut parts = binding.split('\n');
            let (id, script, hosts) =
                (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            let on = specs.iter().any(|s| self.binding_of(s).as_deref() == Some(binding.as_str()));
            let Value::Map(values) = values else { continue };
            for (key, _) in values {
                let at = if hosts.is_empty() { String::new() } else { format!(" at {hosts}") };
                println!(
                    "secret {id} {key}: {} (entered for {script}{at})",
                    if on { "connected" } else { "saved, not connected" }
                );
            }
        }
    }

    /// Saves the new network only once it has been joined, so a mistake typed
    /// into the web page cannot cut the device off.
    fn try_wifi(&mut self, ssid: String, password: String) {
        let from_ap = self.ap.take();
        let first = self.config.ssid.is_empty();
        self.shared().wifi_change = None; // what is known of an earlier try
        if from_ap.is_some() {
            if let Some(net) = &mut self.net {
                net.radio_off();
            }
            self.shared().access_point = false;
        }
        let joined = match &mut self.net {
            Some(net) => net.join(&ssid, &password).map_err(|e| info!("wifi: {e}")).is_ok(),
            None => false,
        };
        let outcome = if joined {
            self.config.ssid = ssid.clone();
            self.config.password = password;
            self.save();
            format!("joined {ssid}")
        } else {
            format!("could not join {ssid}")
        };
        println!("wifi: {outcome}");
        self.shared().wifi_change = Some(outcome);
        if !joined {
            if let Some(mut ap) = from_ap {
                // Back where the request came from, with the same name and password.
                ap.message = format!("Could not join {ssid}. Check the name and password.");
                self.ap = Some(ap);
                if !self.raise_access_point() {
                    self.ap = None;
                }
            }
        }
        self.note_network();
        if joined && first && self.show_settings {
            // Set up: the screen itself says so best, at once, and fills in as the data comes.
            self.close_settings();
        }
        self.fetch_all(); // fetches, or rejoins the previous network; waits if the access point is on
        if self.show_settings {
            self.show();
        }
    }

    fn apply_pending(&mut self) {
        let (change, approved) = {
            let mut s = self.shared();
            let approved = std::mem::take(&mut s.pending_approved);
            let change = s.pending.take();
            s.applying = change.is_some();
            (change, approved)
        };
        let Some(change) = change else { return };
        self.used_at = Instant::now();
        FreeRtos::delay_ms(500); // let the reply leave before the network goes away
                                 // Only a question this very change asks may be answered by the request, never one that
                                 // was already waiting for the top button.
        let waiting_before = self.approval.as_ref().map(|a| a.since);
        match change {
            Change::Location { position, place } => self.set_location(position, &place),
            Change::LocationRight => {
                if let Some(place) = guessed_place(&self.config) {
                    self.set_location(Some((self.config.latitude, self.config.longitude)), &place);
                }
            }
            Change::Here(here) => self.set_here(here),
            Change::Calendar(url) => self.set_calendar(url),
            Change::CalendarKeep(on) => self.set_calendar_keep(on),
            Change::StatusBar(mode) => self.set_status_bar(mode),
            Change::HomeAfter(text) => self.set_home_after(text),
            Change::HomeScene(slot) => self.make_home(slot),
            Change::Oem(offer) => self.set_oem(offer),
            Change::Welcomed => {
                self.skip_welcome();
                self.show_main_if_due(true);
            }
            Change::FindNetworks => self.find_networks(),
            Change::Secret { source, key, address } => self.set_secret(&source, &key, address),
            Change::Relink { source, key } => self.ask_relink(&source, &key),
            Change::Password(password) => self.set_admin_password(password),
            Change::Wifi { ssid, password } => self.try_wifi(ssid, password),
            Change::Name(name) => self.set_name(name),
            Change::Scene(json) => self.set_scene(&json),
            Change::Schedule(text) => self.set_schedule(text),
            Change::Package(change) => self.change_package(change),
            Change::ServerMode(false) => self.set_server_mode(false),
            Change::ServerMode(true) => self.ask_server_mode(),
            Change::Firmware(offer) => self.ask(Question::Firmware(offer)),
            Change::FirmwareFromSite { install } => self.firmware_from_site(install),
        }
        if approved && self.approval.as_ref().map(|a| a.since).is_some_and(|since| Some(since) != waiting_before) {
            println!("approved with the admin password");
            self.approve();
        }
        self.shared().applying = false;
    }

    // ------------------------------------------------------------ console

    fn print_status(&self) {
        let net = self.net.as_ref();
        let connected = net.is_some_and(|n| n.connected());
        let s = self.shared();
        if connected {
            println!("wifi: \"{}\" connected {}, {} dBm", self.config.ssid, s.ip, s.rssi);
        } else {
            println!("wifi: \"{}\" not connected", self.config.ssid);
        }
        if let Some(ap) = &self.ap {
            println!("access point: {} at {}", ap.ssid, s.ip);
        }
        println!("location: {:.2} {:.2} {}", self.config.latitude, self.config.longitude, self.config.place);
        println!("last update: {}", s.last_update);
        println!("script: {}", s.script);
        let address = if self.config.calendar.is_empty() { "no address" } else { "address set" };
        println!("calendar: {address}, {}", s.last_calendar);
        let heap = unsafe { esp_idf_svc::sys::esp_get_free_heap_size() };
        let psram = unsafe { esp_idf_svc::sys::heap_caps_get_free_size(esp_idf_svc::sys::MALLOC_CAP_SPIRAM) };
        let battery = s.battery.map_or("not read".into(), |v| format!("{v:.2} V, {} %", battery::percent(v)));
        println!("free: {heap} heap, {psram} psram; battery {battery}");
    }

    fn run_command(&mut self, line: &str) {
        // "wifi<TAB>ssid<TAB>password" allows spaces; typed by hand, spaces separate.
        let separator = if line.contains('\t') { '\t' } else { ' ' };
        let mut rest = line;
        let command = console::take_word(&mut rest, separator);
        match command {
            // The networks in reach, for the website's setup: one per line, the name last as it
            // may hold spaces and tabs.
            "networks" => match self.net.as_mut().map(|n| n.scan()) {
                Some(Ok(list)) => {
                    for (name, signal, secured) in list {
                        println!("network: {signal}\t{}\t{name}", if secured { "secured" } else { "open" });
                    }
                    println!("networks: end");
                }
                Some(Err(e)) => println!("networks: {e}"),
                None => println!("networks: no radio"),
            },
            "wifi" => {
                let ssid = console::take_word(&mut rest, separator);
                if ssid.is_empty() {
                    println!("usage: wifi SSID PASSWORD");
                    return;
                }
                self.config.ssid = ssid.into();
                self.config.password = rest.into();
                self.save();
                println!("wifi: saved");
                self.lower_access_point();
                if let Some(net) = &mut self.net {
                    net.radio_off();
                }
                self.fetch_all();
                if self.show_settings {
                    self.show();
                }
            }
            "location" => {
                let latitude = console::take_word(&mut rest, separator).parse::<f64>();
                let longitude = console::take_word(&mut rest, separator).parse::<f64>();
                match (latitude, longitude) {
                    (Ok(a), Ok(o)) if a.abs() <= 90.0 && o.abs() <= 180.0 => {
                        let place = rest.trim();
                        if place.len() > 40 || place.chars().any(char::is_control) {
                            println!("location: the name must be at most 40 bytes");
                        } else {
                            self.set_location(Some((a, o)), place);
                        }
                    }
                    _ => println!("usage: location LATITUDE LONGITUDE [NAME]"),
                }
            }
            // Sent by the website's helper as it connects.
            "here" => {
                let mut word = || console::take_word(&mut rest, separator).to_string();
                let (time, offset, zone, latitude, longitude) = (word(), word(), word(), word(), word());
                match Here::parse(&time, &offset, &zone, (&latitude, &longitude, rest.trim())) {
                    Some(here) => self.set_here(here),
                    None => println!("usage: here TIME OFFSET ZONE [LATITUDE LONGITUDE PLACE], seconds, by tabs"),
                }
            }
            "calendar" => {
                if rest == "every" || rest.starts_with("every ") {
                    self.calendar_every_command(rest[5..].trim());
                } else if rest == "keep on" || rest == "keep off" {
                    self.set_calendar_keep(rest == "keep on");
                } else if rest == "off" {
                    self.set_calendar(None);
                } else if let Some(url) = normalize_calendar_url(rest) {
                    self.set_calendar(Some(url));
                } else {
                    println!("usage: calendar https://... (or webcal://...), calendar off, calendar every MINUTES, calendar keep on|off");
                }
            }
            "name" => {
                if rest.is_empty() || rest == "off" {
                    self.set_name(None);
                } else if let Some(name) = opentabula_core::settings::normalize_name(rest) {
                    self.set_name(Some(name));
                } else {
                    println!("usage: name NAME (letters, digits, hyphens; not opentabula), or: name off");
                }
            }
            "scene" => {
                if rest.is_empty() {
                    let s = self.shared();
                    println!(
                        "scene: {}",
                        if s.scene.is_empty() { "full-screen layout".into() } else { scene::format_scene(&s.sources, &s.scene) }
                    );
                    let names: Vec<&str> = builtin::SCENES.iter().map(|(n, _)| *n).collect();
                    println!("built in: {} (scene NAME), or: scene off", names.join(", "));
                } else if rest == "off" {
                    self.set_scene("{\"widgets\": []}");
                } else if rest == "approve" || rest == "deny" {
                    // From the USB console, which needs the board in hand, as the button does.
                    if rest == "approve" {
                        self.approve()
                    } else {
                        self.cancel_approval("denied on the console")
                    }
                } else if rest.starts_with('{') {
                    self.set_scene(rest); // a whole scene as JSON, on one line
                } else if let Some(json) = builtin::scene(rest) {
                    self.set_scene(json);
                } else {
                    println!("usage: scene, scene NAME (a built-in scene), scene {{JSON}}, scene approve|deny, or: scene off");
                }
            }
            // A press as if by hand, for testing with the board on a desk: it goes through the same
            // code as the buttons, so approvals and pages behave as they do for a person. Only the
            // USB console takes it (there is no such web route: anyone on the network could then
            // allow packages, addresses and server mode), and USB is as much access as the buttons.
            "button" => {
                let which = console::take_word(&mut rest, separator);
                let kind = console::take_word(&mut rest, separator);
                let index = match which {
                    "top" => Some(0),
                    "middle" => Some(1),
                    "bottom" => Some(2),
                    _ => None,
                };
                let press = match kind {
                    "" | "short" => Some(PressEvent::Short),
                    "hold" => Some(PressEvent::Hold),
                    _ => None,
                };
                match (index, press) {
                    (Some(i), Some(p)) => {
                        println!("button: {which} {}", if p == PressEvent::Hold { "hold" } else { "short" });
                        self.injected[i] = Some(p);
                    }
                    _ => println!("usage: button top|middle|bottom [short|hold]"),
                }
            }
            "package" => {
                let sub = console::take_word(&mut rest, separator);
                match sub {
                    // A package file over the cable: begin SIZE, data BASE64..., end.
                    "begin" => match rest.trim().parse::<usize>() {
                        Ok(size) if size > 0 && size <= pkgstore::MAX_FILE => {
                            self.incoming = Some((size, Vec::with_capacity(size)));
                            println!("package: ready");
                        }
                        _ => println!("package: bad, a file is 1 to {} bytes", pkgstore::MAX_FILE),
                    },
                    "data" => match (self.incoming.take(), unbase64(rest.trim())) {
                        (Some((size, mut got)), Some(more)) if got.len() + more.len() <= size => {
                            got.extend_from_slice(&more);
                            println!("package: got {}", got.len());
                            self.incoming = Some((size, got));
                        }
                        _ => println!("package: bad data, start again"),
                    },
                    "end" => match self.incoming.take() {
                        Some((size, got)) if got.len() == size => self.change_package(PackageChange::Write(got)),
                        _ => println!("package: bad, not all of the file arrived"),
                    },
                    "" | "list" => {
                        if self.library.records.is_empty() {
                            println!("packages: none");
                        }
                        for r in &self.library.records {
                            let approved = r.approved.as_deref() == Some(r.hash.as_str());
                            println!(
                                "package {} {} {} {} from {}{}",
                                r.id,
                                r.version,
                                if r.kind == opentabula_script::package::PackageKind::Library { "library" } else { "widget" },
                                if approved { "approved" } else { "NOT approved" },
                                net::host_of(&r.url),
                                if r.loaded { "" } else { " (unloaded)" },
                            );
                        }
                    }
                    "add" => self.change_package(PackageChange::Add(rest.trim().to_string())),
                    "update" => self.change_package(PackageChange::Update(rest.trim().to_string())),
                    "remove" => self.change_package(PackageChange::Remove(rest.trim().to_string())),
                    "unload" => self.change_package(PackageChange::Unload(rest.trim().to_string())),
                    "load" => self.change_package(PackageChange::Load(rest.trim().to_string())),
                    _ => println!("usage: package [list] | add URL | update ID | remove ID | unload ID | load ID | begin SIZE | data BASE64 | end"),
                }
            }
            "server" => match console::take_word(&mut rest, separator) {
                "on" => self.ask_server_mode(),
                "off" => self.set_server_mode(false),
                _ => {
                    let s = self.shared();
                    println!("server mode: {} (usage: server on | server off) {}", if s.server_mode { "on" } else { "off" }, s.server_note);
                }
            },
            // The rest of the line is the password as typed (the USB helper separates with a tab,
            // so spaces inside are kept).
            "password" => match rest {
                "" => println!("usage: password NEW | password remove (8 to 64 characters; shown nowhere)"),
                "remove" => self.set_admin_password(None),
                new => self.set_admin_password(Some(new.to_string())),
            },
            "key" => {
                let id = console::take_word(&mut rest, separator).to_string();
                if id.is_empty() {
                    println!("usage: key SOURCE_ID");
                } else {
                    self.make_key(&id);
                }
            }
            // The panel controller's answers, for trying them out: `panel temp [nopower]`, or
            // `panel read HEX N [power]` for N bytes of any command that answers.
            "panel" if rest.trim().starts_with("read") => {
                let words: Vec<&str> = rest.split_whitespace().collect();
                let command = words.get(1).and_then(|w| u8::from_str_radix(w.trim_start_matches("0x"), 16).ok());
                let n = words.get(2).and_then(|w| w.parse::<usize>().ok()).filter(|n| (1..=16).contains(n));
                match (command, n) {
                    (Some(command), Some(n)) => {
                        let start = Instant::now();
                        match self.panel.read_command(command, n, words.get(3) == Some(&"power")) {
                            Ok(bytes) => println!(
                                "panel read {command:#04x}: {}, in {} ms",
                                bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
                                start.elapsed().as_millis()
                            ),
                            Err(e) => println!("panel read: {e}"),
                        }
                    }
                    _ => println!("usage: panel read HEX N [power]  (N from 1 to 16)"),
                }
            }
            "panel" if rest.trim().starts_with("grey") => {
                // A trial: four bands, white to black, above the picture on the panel now.
                let mut numbers = rest.split_whitespace().skip(1).map(|w| w.parse::<u8>().ok());
                let mut next = |default: u8| numbers.next().flatten().unwrap_or(default);
                let frames = [next(GREY_FRAMES[0]), next(GREY_FRAMES[1]), next(GREY_FRAMES[2]), next(GREY_FRAMES[3])];
                let vcom = next(GREY_VCOM);
                let drive = next(GREY_DRIVE);
                let (mut old, mut new) = (self.frame[FRAME_BYTES..].to_vec(), self.frame[..FRAME_BYTES].to_vec());
                for y in 0..320 {
                    for byte in 0..100 {
                        // 0 white, 1 light, 2 dark, 3 black: the pixel's bits in the two buffers.
                        let (o, n) = [(0xFF, 0xFF), (0x00, 0xFF), (0xFF, 0x00), (0x00, 0x00)][byte / 25];
                        old[y * 100 + byte] = o;
                        new[y * 100 + byte] = n;
                    }
                }
                let start = Instant::now();
                let result = self.panel.show_grey(&old, &new, frames, vcom, drive);
                // The panel no longer shows the frame: the next picture gets a full refresh.
                self.picture = None;
                self.full_at = None;
                println!(
                    "panel grey: frames {frames:?}, vcom {vcom:#04x}, drive {drive}: {result:?} in {} ms",
                    start.elapsed().as_millis()
                );
            }
            "panel" if rest.trim().starts_with("temp") => {
                let start = Instant::now();
                match self.panel.read_temperature(!rest.contains("nopower")) {
                    Ok(raw) => println!(
                        "panel temp: raw {:#04x} {:#04x}, {}, in {} ms",
                        raw[0],
                        raw[1],
                        sensorlog::panel_tenths(raw).map_or("no answer".into(), |t| format!("{:.1} C", tenths(t))),
                        start.elapsed().as_millis()
                    ),
                    Err(e) => println!("panel temp: {e}"),
                }
            }
            "statusbar" => match StatusBar::parse(rest).filter(|_| !rest.is_empty()) {
                Some(mode) => self.set_status_bar(mode),
                None if rest.is_empty() => println!("status bar: {}", self.shared().status_bar.name()),
                None => println!("usage: statusbar press|always|off"),
            },
            "sleep" => self.sleep_command(rest, separator),
            "quiet" => self.quiet_command(rest),
            "schedule" => match rest.trim() {
                "" => println!("schedule: {}", if self.config.schedule.is_empty() { "none" } else { &self.config.schedule }),
                "off" => self.set_schedule(String::new()),
                rules => match Schedule::parse(rules) {
                    Some(s) => self.set_schedule(s.text()),
                    None => println!("usage: schedule DAYS HH:MM SCENE; ... | schedule off"),
                },
            },
            "battery" => self.battery_command(rest, separator),
            "usbprobe" => self.usb_probe_command(rest),
            "i2c" => self.i2c_command(rest),
            "sensors" => self.sensors_command(rest, separator),
            "room" => self.room_command(rest),
            "firmware" => match rest {
                "check" => self.firmware_from_site(false),
                "install" => self.firmware_from_site(true),
                _ => {
                    let s = self.shared();
                    let trial = if s.firmware_on_trial { ", on trial" } else { "" };
                    println!("firmware: {} in {}{trial}. {}", s.firmware.0, s.firmware.1, s.firmware_note);
                }
            },
            "secrets" => self.list_secrets(),
            "secret" => {
                let source = console::take_word(&mut rest, separator).to_string();
                let key = console::take_word(&mut rest, separator).to_string();
                match (source.is_empty() || key.is_empty(), rest.trim()) {
                    (true, _) | (false, "") => println!("usage: secret SOURCE_ID KEY VALUE | secret SOURCE_ID KEY relink | secret SOURCE_ID KEY remove"),
                    (false, "remove") => self.set_secret(&source, &key, None),
                    (false, "relink") => self.relink_secret(&source, &key),
                    (false, address) => self.set_secret(&source, &key, Some(address.to_string())),
                }
            }
            "hosts" => {
                // The addresses sources' site settings may use, each approved on the device.
                if rest == "forget" {
                    self.config.hosts.clear();
                    self.save();
                    self.shared().approved_hosts.clear();
                    println!("hosts: all forgotten; a source asks again before using an address");
                } else {
                    println!("hosts: {}", if self.config.hosts.is_empty() { "none approved".into() } else { self.config.hosts.join(", ") });
                }
            }
            "fetch" => {
                self.fetch_all();
                // The sources too, at once.
                for job in &mut self.jobs {
                    job.status = schedule::Status::default();
                }
                self.run_sources(false);
            }
            "redraw" => self.show(),
            "grey" if matches!(rest.trim(), "on" | "off") => {
                self.grey_on = rest.trim() == "on";
                // A full refresh, so the whole screen shows the change.
                self.picture = None;
                self.full_at = None;
                println!("grey: {} until a reset; redrawing", if self.grey_on { "on" } else { "off" });
                self.show();
            }
            // Same as the middle button.
            "settings" => {
                if self.show_settings {
                    self.close_settings()
                } else {
                    self.open_settings()
                }
            }
            // Same as holding the middle button.
            "ap" => self.open_access_point(),
            "status" => self.print_status(),
            "forget" => {
                self.config.ssid.clear();
                self.config.password.clear();
                self.save();
                if self.ap.is_none() {
                    if let Some(net) = &mut self.net {
                        net.radio_off();
                    }
                    self.note_network();
                }
                println!("wifi: forgotten");
            }
            _ => println!(
                "commands: status, wifi SSID PASSWORD, networks, location LAT LON [NAME], calendar URL|off, name NAME|off, \
                 scene [NAME|off], secret ID KEY ADDRESS|remove, password NEW|remove, hosts [forget], package [add URL|update ID|remove ID|unload ID|load ID], button top|middle|bottom [hold], firmware [check|install], sleep [auto|always|never|test N [SECONDS]], quiet [HH:MM-HH:MM|off], schedule [RULES|off], battery [test VOLTS|off], usbprobe [on|off|now], i2c [scan [SDA SCL]|pins], sensors [log|days|every MINUTES|off|default], room [on|off], calendar every [MINUTES], fetch, redraw, grey on|off, settings, \
                 ap, forget"
            ),
        }
    }
}

/// The web server, mDNS and the access point's DNS. A wake that only updates the screen
/// does without them.
fn start_services(shared: &Arc<Mutex<Shared>>, suffix: &str) -> Option<EspHttpServer<'static>> {
    // The server listens on whichever network is up: joined, or its own.
    let server = web::start(shared.clone()).map_err(|e| info!("web: {e}")).ok();
    let own = format!("{SHARED_NAME}-{suffix}");
    let names = mdns::Names { own, shared: SHARED_NAME.into(), instance: format!("OpenTabula {suffix}") };
    if let Err(e) = mdns::start(shared.clone(), names) {
        info!("mdns: cannot start: {e}");
    }
    if let Err(e) = captive::start(shared.clone()) {
        info!("captive: cannot start: {e}");
    }
    server
}

/// The settings page's firmware row: the version, and briefly how the last update went.
fn firmware_line(version: &str, note: &str) -> String {
    // Short: the row has room for about 24 characters.
    let how = [
        ("Up to date", ", up to date"),
        ("Asking", ", checking..."),
        ("Downloading", ", downloading..."),
        ("Waiting", ", hold top button"),
        ("The website has", ", newer online"),
        ("Not installed", ", failed: see log"),
        ("Could not", ", offline"),
        ("Close the access point", ", close AP first"),
    ]
    .iter()
    .find(|(start, _)| note.starts_with(start))
    .map_or("", |(_, how)| how);
    format!("{version}{how}")
}

fn main() {
    esp_idf_svc::sys::link_patches();
    // Only after a sleep, which used them. At any other start they are the USB port's already, and
    // touching them can make a computer drop the port it has open.
    if sleep::cause() != sleep::Cause::Start {
        sleep::let_go_of_usb();
    }
    logbook::init();
    net::keep_addresses_out_of_the_log();
    let mut console = console::Console::start();
    info!("opentabula: rust firmware starting");
    // Why the last run ended: the log page is empty after a reset, so say it first.
    let reason = match unsafe { esp_idf_svc::sys::esp_reset_reason() } {
        1 => "power on",
        2 => "the reset button",
        3 => "a restart by the firmware",
        4 => "a crash (panic)",
        5..=7 => "a watchdog: something hung",
        8 => "deep sleep",
        9 => "brownout: the power dipped",
        11 => "USB: flashing, or a serial console opened",
        _ => "unknown",
    };
    info!("start: reset by {reason}");
    relayout::finish();
    let keep_open = keep::init();
    if !keep_open {
        info!("keep: cannot open the kept data");
    }
    if let Err(e) = store::init() {
        info!("store: {e}");
    }
    wipe::finish(keep_open);
    let config = store::load();

    let peripherals = Peripherals::take().expect("peripherals");
    // SAFETY: each of the board's pins is made once here and used by one driver.
    let pin = |number: u8| unsafe { AnyIOPin::steal(number) };
    let mut battery = battery::Battery::new(peripherals.adc1, peripherals.pins.gpio1, pin(board::BATTERY_ENABLE));
    if battery.is_none() {
        info!("battery: cannot set up the reading");
    }
    let mut room_sensors = sensors::Sensors::new(peripherals.i2c0, pin(board::ROOM_SENSOR.0), pin(board::ROOM_SENSOR.1));
    // Active low, with pull-ups on the board.
    let top = PinDriver::input(pin(board::BUTTONS[0]), Pull::Floating).expect("button");
    let middle = PinDriver::input(pin(board::BUTTONS[1]), Pull::Floating).expect("button");
    let bottom = PinDriver::input(pin(board::BUTTONS[2]), Pull::Floating).expect("button");
    let cause = sleep::cause();
    let carried = if cause == sleep::Cause::Start { None } else { sleep::recall() };
    // The panel's power rail; set up before a wake for a reading alone, which reads the panel's
    // temperature.
    let mut power = PinDriver::output(pin(board::PANEL_POWER)).expect("power pin");
    power.set_high().ok();
    let spi = SpiDriver::new(
        peripherals.spi2,
        pin(board::PANEL_CLOCK),
        pin(board::PANEL_DATA),
        None::<AnyIOPin>,
        &DriverConfig::new().dma(Dma::Auto(4096)),
    )
    .expect("spi");
    let mut panel = panel::Panel {
        spi: SpiDeviceDriver::new(spi, None::<AnyIOPin>, &SpiConfig::new().baudrate(4.MHz().into()))
            .expect("spi device"),
        cs: PinDriver::output(pin(board::PANEL_SELECT)).expect("cs"),
        dc: PinDriver::output(pin(board::PANEL_DC)).expect("dc"),
        reset: PinDriver::output(pin(board::PANEL_RESET)).expect("reset"),
        busy: PinDriver::input(pin(board::PANEL_BUSY), Pull::Floating).expect("busy"),
    };
    if let (sleep::Cause::Timer, Some(carried)) = (cause, &carried) {
        let down = [top.is_low(), middle.is_low(), bottom.is_low()];
        sensor_wake(carried, &config, &mut battery, &mut room_sensors, &mut panel, rules::wake_mask(board::BUTTONS, down));
    }

    // The press that woke the device is read before anything slow.
    let mut wake_press = None;
    let mut presses = [Press::default(); 3];
    if let sleep::Cause::Buttons(pins) = cause {
        if let Some(i) = rules::woken_by(board::BUTTONS, pins) {
            let button = [&top, &middle, &bottom][i];
            let mut watch = rules::WakePress::default();
            wake_press = loop {
                if let Some(press) = watch.look(button.is_low(), sleep::awake_ms() as u32) {
                    break press.map(|p| (i, p));
                }
                FreeRtos::delay_ms(20);
            };
            if button.is_low() {
                presses[i] = Press::already_down();
            }
        }
    }
    let woke = match cause {
        sleep::Cause::Start => "start",
        sleep::Cause::Timer => "timer",
        sleep::Cause::Buttons(_) => "button",
        sleep::Cause::Usb => "usb",
    };
    info!("opentabula: woke by {woke}");
    let mut sleep_counts = carried.as_ref().map(|c| c.counts).unwrap_or_default();
    match cause {
        sleep::Cause::Timer => sleep_counts.timer_wakes += 1,
        sleep::Cause::Buttons(_) => sleep_counts.button_wakes += 1,
        sleep::Cause::Start | sleep::Cause::Usb => {}
    }

    // The end of the hardware address tells devices apart.
    let mut mac = [0u8; 6];
    unsafe { esp_idf_svc::sys::esp_read_mac(mac.as_mut_ptr(), esp_idf_svc::sys::esp_mac_type_t_ESP_MAC_WIFI_STA) };
    let suffix = format!("{:02x}{:02x}", mac[4], mac[5]);
    let hostname = format!("{SHARED_NAME}-{suffix}");

    // A board with no saved scene shows the built-in default scene.
    let saved_scene = from_json(&config.scene).or_else(|| builtin::scene(builtin::DEFAULT_SCENE).and_then(from_json));
    let shared = Arc::new(Mutex::new(Shared {
        schedule: config.schedule.clone(),
        slot: config.slot,
        scene_texts: scene_texts(&config),
        shown: vec![0xFF; PLANES],
        secrets: Secrets::None,
        slots: Value::map(),
        // So a restart looks like a change to an open web page.
        screen_version: unsafe { esp_idf_svc::sys::esp_random() } >> 1,
        ip: String::new(),
        ssid: config.ssid.clone(),
        rssi: 0,
        place: config.place.clone(),
        last_update: "not yet".into(),
        calendar_stale: false,
        script: "not run".into(),
        page: "weather",
        started: Instant::now(),
        access: {
            let mut access = AccessCode::default();
            access.set_password(opentabula_core::password::PasswordRecord::from_text(&config.admin_password));
            access
        },
        pending: None,
        access_point: false,
        ap_used_at: Instant::now(),
        ap_seen_at: Instant::now(),
        ap_opened_at: Instant::now(),
        calendar_set: !config.calendar.is_empty(),
        calendar_keep: config.calendar_keep,
        status_bar: StatusBar::parse(&config.status_bar).unwrap_or_default(),
        home_after: scenesched::home_after(&config.home_after).unwrap_or(10),
        location_set: config.location_set,
        location_guess: guessed_place(&config),
        applying: false,
        networks: Vec::new(),
        last_refresh: String::new(),
        last_calendar: if config.calendar.is_empty() { "not set" } else { "not yet" }.into(),
        wifi_change: None,
        utc_offset: parse_zone(&config.zone).map(|(offset, _)| offset),
        zone: parse_zone(&config.zone).map(|(_, zone)| zone).unwrap_or_default(),
        hostname: hostname.clone(),
        peers: Vec::new(),
        battery: None,
        chosen_name: (!config.name.is_empty()).then(|| config.name.clone()),
        // A saved scene was checked when it was saved. Newer firmware may be
        // stricter (a larger smallest size): keep it and draw what it can,
        // rather than drop every widget. Saving it again checks it in full.
        scene: saved_scene
            .as_ref()
            .and_then(|v| scene::parse(v).map_err(|e| info!("scene: {e}")).ok())
            .unwrap_or_default(),
        sources: saved_scene.as_ref().and_then(|v| scene::parse_sources(v).ok()).unwrap_or_default(),
        data: Value::map(),
        source_status: Value::map(),
        source_times: Value::map(),
        fetch_asked: None,
        fetch_asked_at: None,
        approved_hosts: config.hosts.clone(),
        packages_info: Value::from(Vec::<Value>::new()),
        secrets_info: Value::from(Vec::<Value>::new()),
        package_note: String::new(),
        server_mode: config.server_mode,
        // Known after the first battery reading.
        on_mains: false,
        server_note: String::new(),
        push_keys: apps::load_keys(),
        pending_approved: false,
        firmware_busy: false,
        firmware: update::running(),
        firmware_on_trial: update::on_trial(),
        firmware_note: if update::on_trial() {
            "New firmware, on trial.".into()
        } else if update::last_update_failed() {
            "The last update did not start properly: this is the firmware from before it.".into()
        } else {
            String::new()
        },
        source_secrets: keep::load_secrets()
            .and_then(|text| from_json(&text))
            .filter(|v| matches!(v, Value::Map(_)))
            .unwrap_or_else(Value::map),
        redraw: false,
        write_budget: Default::default(),
        sleep_policy: Policy::parse(&config.sleep).unwrap_or_default().name(),
        awake_because: "",
        woke,
        sleep_counts,
        quiet: config.quiet.clone(),
        charge: Charge::Fine,
        chip: None,
        panel_temp: None,
        room: None,
        read_at: 0,
        fetched_at: 0,
        wifi_off: None,
        readings: Vec::new(),
        history: Value::Nil,
        days: Value::Nil,
        discharge: None,
        battery_use: None,
        powered: false,
        computer: false,
        sensor_every: sensorlog::every(&config.sensors, false),
        calendar_every: fetchplan::calendar_every(&config.calendar_every),
        oem_room: oem::part().is_some(),
        oem: oem::read().map(|setup| (setup.by, setup.message)),
        oem_note: String::new(),
        oem_start: config.oem,
        name_state: if config.name.is_empty() { "not set" } else { "checking" }.into(),
    }));
    let net = net::Net::new(peripherals.modem, &hostname).map_err(|e| info!("wifi: {e}")).ok();
    let drawn_without_network = config.ssid.is_empty();
    let mut device = Device {
        zone: parse_zone(&config.zone).map(|(_, zone)| zone).unwrap_or_default(),
        config,
        shared: shared.clone(),
        net,
        panel,
        frame: vec![0xFF; PLANES],
        battery,
        power: Default::default(),
        power_read_at: Instant::now(),
        calendar_got: None,
        drawn_stale: false,
        drawn_once: false,
        grey_on: true,
        picture: None,
        web_copy: false,
        frame_secrets: Secrets::None,
        refreshed: None,
        full_at: None,
        partials: 0,
        drawn_with: None,
        drawn_without_network,
        redraw_at: None,
        bar_until: None,
        timer_woke: cause == sleep::Cause::Timer,
        power_drawn: None,
        look_at_usb: matches!(cause, sleep::Cause::Usb | sleep::Cause::Start)
            .then(|| Instant::now() + Duration::from_secs(opentabula_core::usbprobe::SETTLE_SECONDS)),
        charge: Default::default(),
        charge_changed: false,
        test_millivolts: None,
        usb_probe_auto: false,
        high_power: false,
        power_pin: None,
        usb_host_read: false,
        usb_probe_last: None,
        holding_draw: false,
        draw_wanted: false,
        fresh_start: carried.is_none(),
        pressed_at: matches!(cause, sleep::Cause::Buttons(_)).then(Instant::now),
        used_at: Instant::now(),
        test_left: 0,
        test_seconds: 0,
        panel_ok: false,
        show_settings: false,
        menu: Menu::default(),
        oem_ask: Vec::new(),
        met: String::new(),
        sample: 0,
        fetching: false,
        close_at: None,
        home_at: None,
        ap: None,
        next_calendar: Instant::now(),
        calendar_failures: 0,
        uses: Uses::default(),
        sensors: room_sensors,
        wifi_seen: None,
        last_reading: None,
        jobs: Vec::new(),
        epoch: Instant::now(),
        next_sources: None,
        approval: None,
        new_question: false,
        injected: [None; 3],
        incoming: None,
        library: match keep::load_library() {
            None => Library::default(),
            Some(text) => Library::from_json(&text).unwrap_or_else(|e| {
                info!("library: starting empty, the saved one is not valid ({e})");
                Library::default()
            }),
        },
    };
    device.load_packages();
    // Secrets saved before they were bound to what they were entered for.
    let saved = device.shared().source_secrets.clone();
    let current: Vec<String> = device.shared().sources.clone().iter().filter_map(|s| device.binding_of(s)).collect();
    let bound = secrets::migrate(&saved, &current);
    if bound != saved {
        device.save_secret_store(bound);
    }
    keep::remove("weather"); // the forecast that firmware before the Lua source kept
    device.plan_sources();
    if let Some(carried) = &carried {
        device.recall(carried);
    }
    drop(carried);
    device.recall_kept_calendar();
    // Before Wi-Fi starts: a battery under load reads lower, and the chip warms.
    device.take_reading(match cause {
        sleep::Cause::Start => Why::Start,
        sleep::Cause::Timer | sleep::Cause::Usb => Why::Timer,
        sleep::Cause::Buttons(_) => Why::Button,
    });
    // Not on a timer wake, unless something then keeps the device awake.
    let mut services = None;
    let mut serving = false;
    if cause != sleep::Cause::Timer && device.net.is_some() {
        services = start_services(&shared, &suffix);
        serving = true;
    }
    if update::on_trial() {
        println!("update: new firmware, on trial");
        update::guard_trial();
    }

    if let Some((i, press)) = wake_press {
        device.injected[i] = Some(press);
    }
    // Wi-Fi forgotten, with a scene that may need it: start on the setup screen (the same access
    // point as holding the middle button). It closes by itself when unused, but not on power:
    // `rules::holds_access_point`. A new device shows the welcome instead (`draw_main`).
    if cause == sleep::Cause::Start
        && device.config.ssid.is_empty()
        && !device.never_set_up()
        && device.net.is_some()
    {
        device.open_access_point();
    }
    // Before anything is drawn: a wake for going home, or a restart while away from it.
    let slack = Duration::from_secs(rules::DUE_SLACK as u64);
    let due = device.home_at.is_none_or(|at| at.saturating_duration_since(Instant::now()) <= slack);
    if device.config.away && due {
        device.go_home();
    }
    if cause == sleep::Cause::Timer {
        device.wake_work();
    }

    let mut last_refresh = Instant::now() - REFRESH_AT_MOST;
    let mut down_since: Option<Instant> = None;
    let mut awake_because = "";
    // A start fetches by itself; a wake joins Wi-Fi only if something is due.
    let mut went_online = cause == sleep::Cause::Start;
    let start = Instant::now();
    loop {
        if let Some(line) = console.poll() {
            device.run_command(&line);
        }
        device.apply_pending();
        device.leave_oem();
        let asked = device.shared().fetch_asked.take();
        if let Some(id) = asked {
            device.fetch_now(&id);
        }
        if device.shared().firmware_on_trial {
            device.judge_trial(services.is_some(), start.elapsed().as_secs());
        }
        // A page app or a push changed a data set.
        if std::mem::take(&mut device.shared().redraw) {
            device.show_main_if_due(true);
        }

        let now_ms = start.elapsed().as_millis() as u32;
        let down = [top.is_low(), middle.is_low(), bottom.is_low()];
        // A hold begun before a question came up (or replaced another) does not answer it.
        if std::mem::take(&mut device.new_question) {
            for (press, down) in presses.iter_mut().zip(down) {
                press.new_question(down);
            }
        }
        let was_down: Vec<_> = presses.iter().map(Press::is_down).collect();
        let mut events: Vec<_> = (0..3).map(|i| presses[i].sample(down[i], now_ms)).collect();
        // Every press of a real button, for the log page: which, how long, and what it meant.
        for (i, name) in ["top", "middle", "bottom"].into_iter().enumerate() {
            if was_down[i] && !presses[i].is_down() {
                let meant = match events[i] {
                    Some(PressEvent::Short) => "short",
                    Some(PressEvent::Hold) => "hold",
                    None => "nothing",
                };
                info!("button: {name} pressed {} ms: {meant}", presses[i].last_ms());
            } else if events[i] == Some(PressEvent::Hold) {
                info!("button: {name} held");
            }
        }
        for (event, injected) in events.iter_mut().zip(device.injected.iter_mut()) {
            if let Some(press) = injected.take() {
                *event = Some(press);
            }
        }
        if down.contains(&true) {
            if down_since.get_or_insert_with(Instant::now).elapsed() < STUCK_AFTER {
                device.pressed_at = Some(Instant::now());
            }
        } else {
            down_since = None;
        }
        if events.iter().any(Option::is_some) {
            device.pressed_at = Some(Instant::now());
            device.used_at = Instant::now();
            device.close_at = None;
        }
        if device.approval.as_ref().is_some_and(|a| a.since.elapsed() >= APPROVAL_LAPSES) {
            device.cancel_approval("nobody held the top button within 10 minutes");
        }
        // The welcome is on the screen, drawn as the main page so that the device can sleep
        // under it: a press works it as the menu it is.
        if events.iter().any(Option::is_some)
            && device.welcome_due()
            && !device.show_settings
            && device.ap.is_none()
            && device.approval.is_none()
        {
            device.show_settings = true;
            device.menu = WELCOME;
        }
        // Set up or skipped from the web meanwhile: the welcome is over.
        if device.show_settings
            && device.menu.page == Page::Welcome
            && !device.welcome_due()
            && device.ap.is_none()
            && device.approval.is_none()
        {
            device.menu = Menu::default();
            device.close_settings();
        }
        // While a new address waits to be allowed, the buttons answer only that.
        match (events[0], events[1], events[2]) {
            (Some(PressEvent::Hold), _, _) if device.approval.is_some() => device.approve(),
            // As the screen says, another button says no. A short press of the top button does
            // not: a hold that was let go too soon, or bounced, tries again instead of losing the
            // question.
            (_, Some(PressEvent::Short), _) | (_, _, Some(PressEvent::Short)) if device.approval.is_some() => {
                device.cancel_approval("another button was pressed")
            }
            (Some(PressEvent::Short), _, _) if device.approval.is_some() => {
                info!("button: top pressed briefly; hold it 2 s to allow");
            }
            (_, Some(PressEvent::Short), _) if device.ap.is_some() => device.close_settings(),
            // Not under a question, whose screen hides the menu's rows.
            _ if device.show_settings && device.ap.is_none() && device.approval.is_none() => {
                let press = [menu::TOP, menu::MIDDLE, menu::BOTTOM].into_iter().find_map(|i| Some((i, events[i]?)));
                let fetch = press.is_some_and(|(button, event)| device.menu_press(button, event));
                if fetch {
                    // The home screen's data, not that of one a button left it for.
                    device.go_home();
                    if last_refresh.elapsed() >= REFRESH_AT_MOST && (!device.jobs.is_empty() || device.calendar_wanted()) {
                        info!("button: fetch now");
                        last_refresh = Instant::now();
                        device.fetch_soon();
                        device.fetching = true;
                        device.show();
                    } else {
                        // Just fetched, or nothing to fetch.
                        device.close_settings();
                    }
                }
            }
            (_, Some(PressEvent::Hold), _) => device.open_access_point(),
            (_, Some(PressEvent::Short), _) => device.open_settings(),
            // Top: the saved scene before; bottom: the one after. With only one, refresh.
            // Either also shows the status bar for a while.
            (top @ Some(PressEvent::Short), _, _) | (top, _, Some(PressEvent::Short)) if !device.show_settings => {
                let step = if top == Some(PressEvent::Short) { -1 } else { 1 };
                if device.never_set_up() {
                    device.sample += step;
                    device.show();
                    continue;
                }
                let was_shown = device.bar_shown();
                device.bar_for_press();
                if !device.switch_scene(step) {
                    if last_refresh.elapsed() >= REFRESH_AT_MOST {
                        info!("button: refresh");
                        last_refresh = Instant::now();
                        device.fetch_soon();
                    }
                    if device.bar_shown() && !was_shown {
                        device.show_main_if_due(true);
                    }
                }
            }
            _ => {}
        }

        if device.ap.is_some() {
            let hold = rules::holds_access_point(&device.conditions(), !device.config.ssid.is_empty());
            let lapsed = {
                let mut s = device.shared();
                if hold {
                    // Unplugged later, it has the whole time again.
                    s.restart_access_point_clock();
                }
                s.access_point_use().lapsed()
            };
            if lapsed {
                info!("access point: closed, unused");
                device.close_settings();
            }
        }
        if std::mem::take(&mut device.charge_changed) {
            device.show_main_if_due(true);
        }
        if device.close_at.is_some_and(|at| Instant::now() >= at)
            && device.show_settings
            && device.ap.is_none()
            && device.approval.is_none()
        {
            device.close_settings();
        }
        if !device.show_settings && device.approval.is_none() {
            device.follow_schedule();
            if device.home_at.is_some_and(|at| Instant::now() >= at) {
                device.go_home();
            }
        }
        if device.redraw_at.is_some_and(|at| Instant::now() >= at) && !device.show_settings && device.approval.is_none()
        {
            device.redraw_at = None;
            device.show();
        }
        let now = Instant::now();
        // While a question waits, nothing slow runs: a fetch or a redraw stops the buttons being
        // read for seconds, long enough to miss most of a hold. They wait for the answer (at most
        // APPROVAL_LAPSES).
        let asking = device.approval.is_some();
        let fetch_due = device.calendar_wanted() && now >= device.next_calendar;
        if asking {
            // nothing: see above
        } else if fetch_due && device.network_held().is_none() {
            device.update();
        } else {
            device.show_main_if_due(false);
        }
        // The power is watched even when nothing else happens.
        let settled = device.look_at_usb.is_some_and(|at| Instant::now() >= at);
        // At once when a computer comes or goes, but for one that is still connecting.
        let usb_changed = sleep::usb_host() != device.usb_host_read
            && device.epoch.elapsed().as_secs() >= opentabula_core::usbprobe::SETTLE_SECONDS;
        if settled || usb_changed || device.power_read_at.elapsed() >= POWER_EVERY {
            if settled {
                device.look_at_usb = None;
            }
            device.read_sensors();
        }
        // Plugged in or unplugged: the screen may show it, and must not keep the old answer
        // through a sleep. Not while a computer may still be connecting.
        let supply = {
            let c = device.conditions();
            (c.awake >= opentabula_core::usbprobe::SETTLE_SECONDS).then_some((c.usb_host, c.usb_host || device.high_power))
        };
        if !asking && supply.is_some() && device.power_drawn.is_some_and(|drawn| Some(drawn) != supply) {
            device.show_main_if_due(true);
        }
        if device.reading_due().is_some_and(|due| due <= rules::DUE_SLACK) {
            device.take_reading(Why::Awake);
            // Only if the screen shows readings can this change the picture.
            if device.uses.sensors {
                device.show_main_if_due(true);
            }
        }
        if device.next_sources.is_some_and(|at| Instant::now() >= at) && device.network_held().is_none() && !asking {
            device.run_sources(false);
        }
        if device.fetching {
            let due = |at: Instant| Instant::now() >= at;
            let waiting = device.next_sources.is_some_and(due) || device.calendar_wanted() && due(device.next_calendar);
            if !waiting || device.network_held().is_some() {
                device.fetch_done();
            }
        }
        let conditions = device.conditions();
        if device.show_settings
            && device.ap.is_none()
            && device.approval.is_none()
            && rules::settings_lapse(&conditions, device.used_at.elapsed().as_secs())
        {
            info!("settings: closed, unused on battery");
            device.close_settings();
        }
        // A reset page left open must not wait for whoever presses next.
        if device.show_settings
            && device.ap.is_none()
            && device.approval.is_none()
            && device.menu.page == Page::Reset
            && device.used_at.elapsed().as_secs() >= menu::RESET_LAPSES
        {
            device.menu.back();
            device.show();
        }
        let verdict = rules::may_sleep(&conditions);
        let because = verdict.err().unwrap_or("");
        if because != awake_because {
            awake_because = because;
            device.shared().awake_because = because;
        }
        match verdict {
            Ok(()) => device.go_to_sleep(&mut power, down),
            // Something keeps a woken device up: it should be reachable.
            Err(_) if conditions.awake >= rules::MIN_AWAKE => {
                // Woken and staying up on a computer or a charger: on the network too.
                let powered = conditions.usb_host || (conditions.on_mains && !conditions.usb_settling);
                if !went_online && powered && !asking && device.network_held().is_none() {
                    went_online = true;
                    if !device.wifi_on() {
                        info!("wifi: on power after a wake, fetching to go online");
                        device.fetch_soon();
                    }
                }
                if !serving && device.net.is_some() {
                    services = start_services(&shared, &suffix);
                    serving = true;
                }
                if !device.web_copy {
                    device.show(); // refreshes the panel only if the picture changed
                }
            }
            Err(_) => {}
        }
        FreeRtos::delay_ms(20);
    }
}
