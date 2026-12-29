//! Deep sleep rules: when the device may sleep, for how long, what a waking button press
//! means, and what is carried across sleep. Pure: the host reads the pins and the power,
//! holds the bytes in memory that survives sleep, and puts the chip to sleep.

use crate::fetchplan::Uses;
use crate::json::{from_json, to_json};
use crate::power::{Charge, ChargeWatch};
use crate::press::PressEvent;
use crate::schedule::{retry_delay, Status};
use crate::sensorlog::{self, Reading, Totals};
use crate::slots::Value;

/// After a reset or power-on, time to reach the device before it first sleeps.
pub const GRACE_AFTER_START: u64 = 60;
/// After a press, time for the next one.
pub const GRACE_AFTER_PRESS: u64 = 30;
/// The shortest wake: a computer on USB needs a moment to be noticed.
pub const MIN_AWAKE: u64 = 3;
/// On battery, a settings page nobody uses closes after this long.
pub const SETTINGS_IDLE: u64 = 10 * 60;
/// Something due sooner than this is not worth sleeping before.
pub const MIN_SLEEP: i64 = 30;
/// The longest sleep.
pub const MAX_SLEEP: i64 = 24 * 3600;
/// Something due this soon after a wake counts as due.
pub const DUE_SLACK: i64 = 30;

/// The owner's choice of when to sleep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Policy {
    /// Sleep unless the power reading says mains.
    #[default]
    Auto,
    /// Sleep even if the reading says mains (a full battery reads like it).
    Always,
    Never,
}

impl Policy {
    pub fn parse(text: &str) -> Option<Policy> {
        match text {
            "auto" => Some(Policy::Auto),
            "always" => Some(Policy::Always),
            "never" => Some(Policy::Never),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Policy::Auto => "auto",
            Policy::Always => "always",
            Policy::Never => "never",
        }
    }
}

/// Everything that bears on sleeping now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Conditions {
    pub policy: Policy,
    /// A computer is talking to the device over USB.
    pub usb_host: bool,
    /// On power, as far as the USB port shows it, or was within the last minute or two.
    pub on_mains: bool,
    /// A test from the USB console: behave as on battery.
    pub test: bool,
    /// New firmware not yet kept.
    pub on_trial: bool,
    /// An update is arriving or waits for the owner.
    pub firmware_busy: bool,
    pub approval_waiting: bool,
    pub access_point: bool,
    pub settings_open: bool,
    pub server_mode: bool,
    /// A change from the web, or data pushed, not yet applied.
    pub work_waiting: bool,
    /// Seconds since this start or wake.
    pub awake: u64,
    /// This start was not a wake from sleep.
    pub fresh_start: bool,
    /// Something was plugged into USB and woke the device; what it is, is not known yet.
    pub usb_settling: bool,
    /// Seconds since a button was last pressed, if one was since this start.
    pub since_press: Option<u64>,
    /// The battery reads empty: sleep, whatever the setting or the pages open, so as not to
    /// run the cell down further. Not with a computer on USB, which powers it.
    pub battery_empty: bool,
}

impl Conditions {
    /// Whether the power, as far as it can be told, lets the device sleep.
    pub fn on_battery_terms(&self) -> bool {
        self.test
            || (!self.usb_host
                && match self.policy {
                    Policy::Always => true,
                    Policy::Auto => !self.on_mains,
                    Policy::Never => false,
                })
    }
}

/// Whether the device may sleep now, or what keeps it awake. A test never overrides a
/// firmware trial or anything the owner is in the middle of: sleeping is a reset, which
/// would roll new firmware back.
pub fn may_sleep(c: &Conditions) -> Result<(), &'static str> {
    if c.on_trial {
        Err("new firmware is on trial")
    } else if c.firmware_busy {
        Err("a firmware update is under way")
    } else if c.approval_waiting {
        Err("a question waits on the screen")
    } else if c.battery_empty && !c.usb_host {
        Ok(())
    } else if c.access_point {
        Err("the access point is on")
    } else if c.settings_open {
        Err("the settings page is open")
    } else if c.server_mode {
        Err("server mode is on")
    } else if c.work_waiting {
        Err("a change waits to be applied")
    } else if c.usb_settling {
        Err("something was plugged into USB")
    } else if c.since_press.is_some_and(|s| s < GRACE_AFTER_PRESS) {
        Err("a button was just pressed")
    } else if c.awake < if c.fresh_start { GRACE_AFTER_START } else { MIN_AWAKE } {
        Err("just started")
    } else if c.on_battery_terms() {
        Ok(())
    } else if c.usb_host {
        Err("a computer is connected over USB")
    } else if c.policy == Policy::Never {
        Err("sleep is set to never")
    } else {
        Err("on mains power")
    }
}

/// The access point closes when nobody has used it for this long.
pub const ACCESS_POINT_IDLE: u64 = 10 * 60;
/// An open page alone keeps it up no longer than this, so a forgotten one cannot empty the battery.
pub const ACCESS_POINT_WATCHED: u64 = 60 * 60;

/// The device's own access point: seconds since a change or a preview, since a page last asked
/// for anything, and since it came up.
pub struct AccessPointUse {
    pub since_change: u64,
    pub since_seen: u64,
    pub open_for: u64,
}

impl AccessPointUse {
    pub fn lapsed(&self) -> bool {
        let watched = self.since_seen < ACCESS_POINT_IDLE && self.open_for < ACCESS_POINT_WATCHED;
        self.since_change >= ACCESS_POINT_IDLE && !watched
    }
}

/// Whether the access point stays up however long it is unused: on power, until a network is set.
pub fn holds_access_point(c: &Conditions, has_network: bool) -> bool {
    !has_network && !c.test && (c.usb_host || c.on_mains)
}

/// Whether a settings page left alone for `idle` seconds closes itself.
pub fn settings_lapse(c: &Conditions, idle: u64) -> bool {
    c.on_battery_terms() && idle >= SETTINGS_IDLE
}

/// How long to sleep before the soonest of `due_in` (seconds from now), or `None` if
/// something is due too soon to be worth it. With nothing due, the longest sleep.
pub fn sleep_for(due_in: &[i64]) -> Option<i64> {
    let soonest = due_in.iter().copied().min().unwrap_or(MAX_SLEEP);
    (soonest >= MIN_SLEEP).then_some(soonest.min(MAX_SLEEP))
}

/// Whether something due in `due_in` seconds runs in this wake: it is due, or the radio is
/// on anyway and it is due within `tolerance`.
pub fn runs_now(due_in: i64, tolerance: i64, radio_on: bool) -> bool {
    due_in <= DUE_SLACK || (radio_on && due_in <= tolerance)
}

/// The wait after a failed forecast. Awake on mains, a short retry costs little; on battery
/// it backs off as a source does.
pub fn forecast_retry(every: i64, failures: u32, on_battery: bool) -> i64 {
    if on_battery {
        retry_delay(every, failures)
    } else {
        2 * 60
    }
}

/// The pins that may wake the device: not one that is down already (held or stuck), which
/// would wake it at once, again and again. `buttons`: their pins, top to bottom.
pub fn wake_mask(buttons: [u8; 3], down: [bool; 3]) -> u64 {
    buttons.iter().zip(down).filter(|(_, down)| !down).fold(0, |mask, (pin, _)| mask | 1 << pin)
}

/// The button that woke the device, from the pins that did: the middle one first.
pub fn woken_by(buttons: [u8; 3], pins: u64) -> Option<usize> {
    [1, 0, 2].into_iter().find(|&i| pins & (1 << buttons[i]) != 0)
}

/// What the press that woke the device was. The device takes a while to start, so a button
/// already up at the first look was a short press.
#[derive(Debug, Default)]
pub struct WakePress {
    seen_down: bool,
}

/// Held this long from the start counts as a hold, as `press` has it.
const HOLD_MS: u32 = 1500;
const MAX_SHORT_MS: u32 = 800;

impl WakePress {
    /// Takes a look at the button `ms` after the start. `None`: look again. `Some(None)`:
    /// it was neither a short press nor a hold.
    pub fn look(&mut self, down: bool, ms: u32) -> Option<Option<PressEvent>> {
        if down {
            self.seen_down = true;
            (ms >= HOLD_MS).then_some(Some(PressEvent::Hold))
        } else {
            Some((!self.seen_down || ms <= MAX_SHORT_MS).then_some(PressEvent::Short))
        }
    }
}

/// A hash of the picture on the panel, so that a wake does not refresh an unchanged one.
pub fn picture_hash(frame: &[u8]) -> u64 {
    fnv(frame)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| u8::from_str_radix(core::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// Whether a wake on the timer, `slept` seconds into what was carried, is for a sensor
/// reading alone: nothing else is due yet.
pub fn reading_only(slept: i64, other_due: i64) -> bool {
    slept < other_due - DUE_SLACK
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Counts since the last reset or power-on, for the status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub timer_wakes: i64,
    pub button_wakes: i64,
    /// Wakes for a sensor reading alone.
    pub sensor_wakes: i64,
    /// How long the device was awake before the last sleep, from start to sleeping.
    pub last_awake_ms: i64,
    /// How long the last sleep was meant to be.
    pub last_sleep_s: i64,
    /// Awake, and with the radio on, in all the wakes before this one.
    pub awake_ms: i64,
    pub wifi_ms: i64,
    pub partial: i64,
    pub full: i64,
    pub grey: i64,
}

impl Counts {
    /// For the sensor log: these and this wake's own time so far.
    pub fn totals(&self, awake_ms: i64, wifi_ms: i64) -> Totals {
        let long = |n: i64| u32::try_from(n.max(0)).unwrap_or(u32::MAX);
        let short = |n: i64| u16::try_from(n.max(0)).unwrap_or(u16::MAX);
        Totals {
            awake: long((self.awake_ms + awake_ms) / 1000),
            wifi: long((self.wifi_ms + wifi_ms) / 1000),
            partial: long(self.partial),
            full: short(self.full),
            grey: short(self.grey),
            wakes: short(self.timer_wakes + self.button_wakes + self.sensor_wakes),
            buttons: short(self.button_wakes),
        }
    }
}

/// What is carried across sleep, besides what is in flash. It is held in memory that a
/// reset or a power cut empties, never written to flash: the calendar is private.
/// All times are relative to the moment of saving, `saved_at` on a clock that runs through
/// sleep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub saved_at: i64,
    /// The picture on the panel, if one has reached it.
    pub picture: Option<u64>,
    pub drawn_stale: bool,
    /// Seconds until the calendar is due, and its failed fetches in a row.
    pub calendar_in: i64,
    pub calendar_failures: u32,
    /// Seconds until the home screen comes back, after a button left it.
    pub home_in: Option<i64>,
    /// The built-in data the screen reads.
    pub uses: Uses,
    /// Seconds since the last sensor reading, if there was one.
    pub reading_age: Option<i64>,
    /// Readings not yet written to flash.
    pub readings: Vec<Reading>,
    /// Seconds until something other than a sensor reading needs the device awake.
    pub other_due: i64,
    /// Seconds since Wi-Fi was last on, if it has been since the reset.
    pub wifi_age: Option<i64>,
    /// The USB port showed power when it went to sleep.
    pub high_power: bool,
    pub zone: String,
    pub last_update: String,
    /// The Wi-Fi signal at the last connection, in dBm.
    pub rssi: Option<i64>,
    /// When a source last fetched, UTC seconds; 0 if not since the reset or without a clock.
    pub fetched_at: i64,
    /// Seconds since the panel was last refreshed.
    pub refreshed_age: Option<i64>,
    /// Seconds since its last full refresh, and partial refreshes since then.
    pub full_age: Option<i64>,
    pub partials: u32,
    /// The local time and battery (millivolts) the picture on the panel was drawn with, so it
    /// can be drawn again as the old picture of a partial refresh.
    pub drawn_time: i64,
    pub drawn_millivolts: Option<i64>,
    pub charge: ChargeWatch,
    /// A console test: the battery voltage to pretend, in millivolts.
    pub test_millivolts: Option<i64>,
    /// The private calendar slot, if it fits.
    pub calendar: Option<Value>,
    pub calendar_age: Option<i64>,
    pub last_calendar: String,
    /// Each source's runs, with times as seconds before saving.
    pub sources: Vec<(String, Status)>,
    pub counts: Counts,
    /// Sleeps left of a console test, and the longest each may be.
    pub test_left: u32,
    pub test_seconds: i64,
}

/// A source's status with its times turned into ages at `now`.
pub fn to_ages(status: Status, now: i64) -> Status {
    Status {
        last_attempt: status.last_attempt.map(|at| now - at),
        last_success: status.last_success.map(|at| now - at),
        ..status
    }
}

/// The reverse, `slept` seconds later, on a clock that reads `now`.
pub fn from_ages(status: Status, slept: i64, now: i64) -> Status {
    let at = |age: i64| now.saturating_sub(age.saturating_add(slept));
    Status { last_attempt: status.last_attempt.map(at), last_success: status.last_success.map(at), ..status }
}

const MAGIC: &[u8; 4] = b"OTz1";
/// Magic, length, hash.
const HEADER: usize = 4 + 4 + 8;

impl Carried {
    /// Seconds slept, from the clock that runs through sleep; never negative.
    pub fn slept(&self, now: i64) -> i64 {
        (now - self.saved_at).max(0)
    }

    fn to_value(&self) -> Value {
        let mut v = Value::map();
        v.set("at", self.saved_at)
            .set("picture", self.picture.map(|h| h as i64))
            .set("drawn_stale", self.drawn_stale)
            .set("calendar_in", self.calendar_in)
            .set("calendar_failures", i64::from(self.calendar_failures))
            .set("home_in", self.home_in)
            .set("uses_calendar", self.uses.calendar)
            .set("uses_sensors", self.uses.sensors)
            .set("uses_clock", self.uses.clock)
            .set("full_age", self.full_age)
            .set("partials", i64::from(self.partials))
            .set("drawn_time", self.drawn_time)
            .set("drawn_millivolts", self.drawn_millivolts)
            .set("reading_age", self.reading_age)
            .set("readings", hex(&sensorlog::encode(&self.readings)))
            .set("other_due", self.other_due)
            .set("high_power", self.high_power)
            .set("wifi_age", self.wifi_age)
            .set("sensor_wakes", self.counts.sensor_wakes)
            .set("zone", self.zone.as_str())
            .set("last_update", self.last_update.as_str())
            .set("rssi", self.rssi)
            .set("fetched_at", self.fetched_at)
            .set("refreshed_age", self.refreshed_age)
            .set("charge", self.charge.charge.name())
            .set("empty_readings", i64::from(self.charge.empty_readings))
            .set("counted_at", self.charge.counted_at)
            .set("test_millivolts", self.test_millivolts)
            .set("calendar_age", self.calendar_age)
            .set("last_calendar", self.last_calendar.as_str())
            .set("timer_wakes", self.counts.timer_wakes)
            .set("button_wakes", self.counts.button_wakes)
            .set("last_awake_ms", self.counts.last_awake_ms)
            .set("last_sleep_s", self.counts.last_sleep_s)
            .set("awake_ms", self.counts.awake_ms)
            .set("wifi_ms", self.counts.wifi_ms)
            .set("partial", self.counts.partial)
            .set("full", self.counts.full)
            .set("grey", self.counts.grey)
            .set("test_left", i64::from(self.test_left))
            .set("test_seconds", self.test_seconds);
        if let Some(calendar) = &self.calendar {
            v.set("calendar", calendar.clone());
        }
        let sources: Vec<Value> = self
            .sources
            .iter()
            .map(|(id, s)| {
                let mut item = Value::map();
                item.set("id", id.as_str())
                    .set("attempt", s.last_attempt)
                    .set("success", s.last_success)
                    .set("failures", i64::from(s.failures));
                item
            })
            .collect();
        v.set("sources", Value::from(sources));
        v
    }

    fn from_value(v: &Value) -> Option<Carried> {
        let int = |v: &Value, k: &str| v.get(k).and_then(Value::as_int);
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let count = |v: &Value, k: &str| int(v, k).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        let Some(Value::List(list)) = v.get("sources") else { return None };
        let sources = list
            .iter()
            .filter_map(|item| {
                let status = Status {
                    last_attempt: int(item, "attempt"),
                    last_success: int(item, "success"),
                    failures: count(item, "failures"),
                };
                Some((item.get("id")?.as_str()?.to_string(), status))
            })
            .collect();
        Some(Carried {
            saved_at: int(v, "at")?,
            picture: int(v, "picture").map(|h| h as u64),
            drawn_stale: matches!(v.get("drawn_stale"), Some(Value::Bool(true))),
            calendar_in: int(v, "calendar_in").unwrap_or(0),
            calendar_failures: count(v, "calendar_failures"),
            home_in: int(v, "home_in"),
            uses: Uses {
                calendar: !matches!(v.get("uses_calendar"), Some(Value::Bool(false))),
                sensors: !matches!(v.get("uses_sensors"), Some(Value::Bool(false))),
                clock: matches!(v.get("uses_clock"), Some(Value::Bool(true))),
            },
            reading_age: int(v, "reading_age"),
            readings: sensorlog::decode(&unhex(&text("readings"))),
            other_due: int(v, "other_due").unwrap_or(0),
            high_power: matches!(v.get("high_power"), Some(Value::Bool(true))),
            wifi_age: int(v, "wifi_age"),
            zone: text("zone"),
            last_update: text("last_update"),
            rssi: int(v, "rssi"),
            fetched_at: int(v, "fetched_at").unwrap_or(0),
            refreshed_age: int(v, "refreshed_age"),
            full_age: int(v, "full_age"),
            partials: count(v, "partials"),
            drawn_time: int(v, "drawn_time").unwrap_or(0),
            drawn_millivolts: int(v, "drawn_millivolts"),
            charge: ChargeWatch {
                charge: [Charge::Low, Charge::Empty]
                    .into_iter()
                    .find(|c| c.name() == text("charge"))
                    .unwrap_or_default(),
                empty_readings: count(v, "empty_readings").min(255) as u8,
                counted_at: int(v, "counted_at").unwrap_or(0),
            },
            test_millivolts: int(v, "test_millivolts"),
            calendar: v.get("calendar").filter(|c| matches!(c, Value::Map(_))).cloned(),
            calendar_age: int(v, "calendar_age"),
            last_calendar: text("last_calendar"),
            sources,
            counts: Counts {
                timer_wakes: int(v, "timer_wakes").unwrap_or(0),
                button_wakes: int(v, "button_wakes").unwrap_or(0),
                sensor_wakes: int(v, "sensor_wakes").unwrap_or(0),
                last_awake_ms: int(v, "last_awake_ms").unwrap_or(0),
                last_sleep_s: int(v, "last_sleep_s").unwrap_or(0),
                awake_ms: int(v, "awake_ms").unwrap_or(0),
                wifi_ms: int(v, "wifi_ms").unwrap_or(0),
                partial: int(v, "partial").unwrap_or(0),
                full: int(v, "full").unwrap_or(0),
                grey: int(v, "grey").unwrap_or(0),
            },
            test_left: count(v, "test_left"),
            test_seconds: int(v, "test_seconds").unwrap_or(0),
        })
    }

    /// Writes into `room`. A calendar too large for it is left out (it is then fetched
    /// again on waking); `false` if even the rest does not fit, and `room` is emptied.
    pub fn pack(&self, room: &mut [u8]) -> bool {
        room.fill(0);
        let mut json = to_json(&self.to_value());
        if HEADER + json.len() > room.len() && self.calendar.is_some() {
            let without = Carried { calendar: None, calendar_age: None, ..self.clone() };
            json = to_json(&without.to_value());
        }
        if HEADER + json.len() > room.len() {
            return false;
        }
        room[..4].copy_from_slice(MAGIC);
        room[4..8].copy_from_slice(&(json.len() as u32).to_le_bytes());
        room[8..HEADER].copy_from_slice(&fnv(json.as_bytes()).to_le_bytes());
        room[HEADER..HEADER + json.len()].copy_from_slice(json.as_bytes());
        true
    }

    /// What `pack` wrote; `None` for anything else.
    pub fn unpack(room: &[u8]) -> Option<Carried> {
        if room.len() < HEADER || &room[..4] != MAGIC {
            return None;
        }
        let length = u32::from_le_bytes(room[4..8].try_into().ok()?) as usize;
        let json = room.get(HEADER..HEADER.checked_add(length)?)?;
        if fnv(json).to_le_bytes() != room[8..HEADER] {
            return None;
        }
        Carried::from_value(&from_json(core::str::from_utf8(json).ok()?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensorlog::Why;

    fn battery() -> Conditions {
        Conditions { awake: 100, ..Default::default() }
    }

    #[test]
    fn sleeps_on_battery_only_when_nothing_is_going_on() {
        assert_eq!(may_sleep(&battery()), Ok(()));
        let blocked: [fn(&mut Conditions); 10] = [
            |c| c.on_trial = true,
            |c| c.firmware_busy = true,
            |c| c.approval_waiting = true,
            |c| c.access_point = true,
            |c| c.settings_open = true,
            |c| c.server_mode = true,
            |c| c.work_waiting = true,
            |c| c.usb_settling = true,
            |c| c.since_press = Some(GRACE_AFTER_PRESS - 1),
            |c| c.awake = MIN_AWAKE - 1,
        ];
        for (i, block) in blocked.iter().enumerate() {
            let mut c = battery();
            block(&mut c);
            assert!(may_sleep(&c).is_err(), "{i}");
            // A test from the console overrides the power, and nothing else.
            c.test = true;
            assert!(may_sleep(&c).is_err(), "{i} in a test");
        }
        let mut pressed = battery();
        pressed.since_press = Some(GRACE_AFTER_PRESS);
        assert!(may_sleep(&pressed).is_ok());
        let mut fresh = battery();
        fresh.fresh_start = true;
        fresh.awake = GRACE_AFTER_START - 1;
        assert!(may_sleep(&fresh).is_err());
        fresh.awake = GRACE_AFTER_START;
        assert!(may_sleep(&fresh).is_ok());
    }

    #[test]
    fn power_decides_as_the_owner_chose() {
        let with = |policy, usb_host, on_mains, test| {
            may_sleep(&Conditions { policy, usb_host, on_mains, test, ..battery() }).is_ok()
        };
        assert!(with(Policy::Auto, false, false, false));
        assert!(!with(Policy::Auto, false, true, false));
        assert!(with(Policy::Always, false, true, false));
        assert!(!with(Policy::Never, false, false, false));
        let empty = Conditions { policy: Policy::Never, settings_open: true, battery_empty: true, ..battery() };
        assert!(may_sleep(&empty).is_ok(), "an empty battery sleeps even when set to never");
        assert!(may_sleep(&Conditions { usb_host: true, ..empty }).is_err(), "unless USB powers it");
        assert!(may_sleep(&Conditions { on_trial: true, ..empty }).is_err(), "or new firmware is on trial");
        for policy in [Policy::Auto, Policy::Always, Policy::Never] {
            assert!(!with(policy, true, false, false), "a computer on USB keeps it awake");
            assert!(with(policy, true, true, true), "unless testing");
            assert_eq!(Policy::parse(policy.name()), Some(policy));
        }
        assert_eq!(Policy::parse("sometimes"), None);
        assert!(settings_lapse(&battery(), SETTINGS_IDLE));
        assert!(!settings_lapse(&battery(), SETTINGS_IDLE - 1));
        assert!(!settings_lapse(&Conditions { on_mains: true, ..battery() }, 10 * SETTINGS_IDLE));
    }

    #[test]
    fn the_access_point_closes_when_unused() {
        let lapsed =
            |since_change, since_seen, open_for| AccessPointUse { since_change, since_seen, open_for }.lapsed();
        assert!(!lapsed(599, 599, 599));
        assert!(lapsed(600, 600, 600));
        assert!(!lapsed(1800, 10, 1800), "a page is open");
        assert!(lapsed(3600, 10, 3600), "but not for ever");
        assert!(!lapsed(30, 10, 7200), "still being changed");

        let on_power = Conditions { on_mains: true, ..battery() };
        assert!(holds_access_point(&on_power, false));
        assert!(holds_access_point(&Conditions { usb_host: true, ..battery() }, false));
        assert!(!holds_access_point(&on_power, true));
        assert!(!holds_access_point(&battery(), false));
        assert!(!holds_access_point(&Conditions { test: true, ..on_power }, false));
    }

    #[test]
    fn sleeps_until_the_soonest_thing_due() {
        assert_eq!(sleep_for(&[]), Some(MAX_SLEEP));
        assert_eq!(sleep_for(&[1800, 600, 7200]), Some(600));
        assert_eq!(sleep_for(&[10 * MAX_SLEEP]), Some(MAX_SLEEP));
        assert_eq!(sleep_for(&[MIN_SLEEP]), Some(MIN_SLEEP));
        assert_eq!(sleep_for(&[1800, MIN_SLEEP - 1]), None);
        assert_eq!(sleep_for(&[-5]), None);
        assert!(runs_now(DUE_SLACK, 0, false) && !runs_now(DUE_SLACK + 1, 600, false));
        assert!(runs_now(600, 600, true) && !runs_now(601, 600, true));
        assert_eq!(forecast_retry(1800, 1, false), 120);
        assert_eq!(forecast_retry(1800, 9, false), 120);
        assert_eq!(forecast_retry(1800, 1, true), 600);
        assert_eq!(forecast_retry(1800, 9, true), 7200);
    }

    #[test]
    fn buttons_wake_unless_held_down() {
        const PINS: [u8; 3] = [2, 3, 5];
        assert_eq!(wake_mask(PINS, [false; 3]), 0b10_1100);
        assert_eq!(wake_mask(PINS, [false, true, false]), 0b10_0100);
        assert_eq!(wake_mask(PINS, [true; 3]), 0);
        assert_eq!(woken_by(PINS, 1 << 2), Some(0));
        assert_eq!(woken_by(PINS, 1 << 3), Some(1));
        assert_eq!(woken_by(PINS, 1 << 5), Some(2));
        assert_eq!(woken_by(PINS, 0b10_1100), Some(1));
        assert_eq!(woken_by(PINS, 1 << 4), None);
    }

    #[test]
    fn reads_the_press_that_woke_it() {
        // Already released, however long the start took.
        assert_eq!(WakePress::default().look(false, 2500), Some(Some(PressEvent::Short)));
        let mut quick = WakePress::default();
        assert_eq!(quick.look(true, 500), None);
        assert_eq!(quick.look(false, 700), Some(Some(PressEvent::Short)));
        let mut between = WakePress::default();
        assert_eq!(between.look(true, 500), None);
        assert_eq!(between.look(false, 1200), Some(None));
        let mut held = WakePress::default();
        assert_eq!(held.look(true, 800), None);
        assert_eq!(held.look(true, 1500), Some(Some(PressEvent::Hold)));
    }

    fn carried() -> Carried {
        let mut calendar = Value::map();
        calendar.set("events", "x".repeat(500));
        Carried {
            saved_at: 1_800_000_000,
            picture: Some(u64::MAX - 3),
            drawn_stale: true,
            calendar_in: 40_000,
            calendar_failures: 1,
            home_in: Some(540),
            uses: Uses { calendar: true, sensors: true, clock: true },
            reading_age: Some(12),
            readings: vec![Reading {
                at: 5,
                millivolts: 3900,
                chip: Some(215),
                panel: Some(240),
                why: Why::Sensor,
                awake_before: 9,
                room: None,
                wifi_off: Some(0),
                totals: Some(Totals { awake: 9, ..Totals::default() }),
            }],
            other_due: 7000,
            high_power: true,
            wifi_age: Some(40),
            rssi: Some(-62),
            fetched_at: 1_766_000_000,
            zone: "Australia/Melbourne".into(),
            last_update: "ok".into(),
            refreshed_age: Some(4000),
            full_age: Some(1200),
            partials: 4,
            drawn_time: 1_799_990_000,
            drawn_millivolts: Some(3950),
            charge: ChargeWatch { charge: Charge::Empty, empty_readings: 3, counted_at: 77 },
            test_millivolts: Some(3300),
            calendar: Some(calendar),
            calendar_age: Some(30),
            last_calendar: "ok".into(),
            sources: vec![("news".into(), Status { last_attempt: Some(5), last_success: None, failures: 1 })],
            counts: Counts {
                timer_wakes: 3,
                button_wakes: 1,
                sensor_wakes: 2,
                last_awake_ms: 8000,
                last_sleep_s: 1800,
                awake_ms: 90_500,
                wifi_ms: 30_000,
                partial: 7,
                full: 2,
                grey: 3,
            },
            test_left: 2,
            test_seconds: 60,
        }
    }

    #[test]
    fn totals_add_this_wake() {
        let t = carried().counts.totals(1_600, 500);
        assert_eq!((t.awake, t.wifi, t.wakes, t.buttons), (92, 30, 6, 1));
        assert_eq!((t.partial, t.full, t.grey), (7, 2, 3));
    }

    #[test]
    fn carries_state_across_sleep() {
        let mut room = [0u8; 2048];
        assert!(carried().pack(&mut room));
        assert_eq!(Carried::unpack(&room), Some(carried()));
        // Too small for the calendar: the rest still goes.
        let mut small = [0u8; 1000];
        assert!(carried().pack(&mut small));
        let back = Carried::unpack(&small).unwrap();
        assert_eq!((back.calendar, back.calendar_age, back.calendar_in), (None, None, 40_000));
        let mut tiny = [7u8; 64];
        assert!(!carried().pack(&mut tiny));
        assert_eq!(Carried::unpack(&tiny), None);
        // Empty or damaged memory is not state.
        assert_eq!(Carried::unpack(&[0; 2048]), None);
        assert_eq!(Carried::unpack(&[]), None);
        room[40] ^= 1;
        assert_eq!(Carried::unpack(&room), None);
        let mut long = [0u8; 2048];
        carried().pack(&mut long);
        long[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(Carried::unpack(&long), None);
    }

    #[test]
    fn knows_a_wake_for_a_reading_alone() {
        assert!(reading_only(3600, 7000));
        assert!(!reading_only(7000 - DUE_SLACK, 7000));
        assert!(!reading_only(10, 0));
    }

    #[test]
    fn ages_survive_a_clock_that_restarts() {
        let status = Status { last_attempt: Some(40), last_success: Some(-100), failures: 2 };
        let ages = to_ages(status, 100);
        assert_eq!((ages.last_attempt, ages.last_success), (Some(60), Some(200)));
        // Woken after 1000 s, with the new clock reading 2.
        let back = from_ages(ages, 1000, 2);
        assert_eq!((back.last_attempt, back.last_success, back.failures), (Some(-1058), Some(-1198), 2));
        assert_eq!(carried().slept(1_800_000_100), 100);
        assert_eq!(carried().slept(0), 0);
        assert_ne!(picture_hash(&[0, 1]), picture_hash(&[1, 0]));
    }
}
