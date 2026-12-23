//! The sensor log: readings of the battery voltage, the panel controller's and the chip's
//! temperatures and, if there is a sensor for it, the room's climate, taken on a schedule of their own so that there is a history whatever the screen shows. A wake that
//! only takes a reading does nothing else. Pure: the host reads the sensors, holds the
//! readings not yet saved in memory that survives sleep, and writes them to flash in chunks.

use crate::dates::civil_from_days;
use crate::room::Climate;
use crate::slots::Value;

/// The longest gap between readings on battery unless the owner chooses otherwise: seconds.
/// Each reading may wake the board, and redraw a screen that shows it.
pub const DEFAULT_EVERY: i64 = 3600;
/// The same on mains, where a reading costs nothing that matters (owner, 2026-12-13).
pub const MAINS_EVERY: i64 = 15 * 60;
const MIN_MINUTES: i64 = 1;
const MAX_MINUTES: i64 = 24 * 60;
/// Readings held in RTC memory before they are written to flash. A reset or a power cut
/// loses those not yet written.
pub const BATCH: usize = 6;
/// Flash holds this many chunks of this many readings each, the oldest chunk reused: two
/// months at one an hour.
pub const CHUNKS: u32 = 32;
pub const CHUNK: usize = 48;
/// Bytes of one reading as stored. Readings stored before the panel's temperature was logged
/// have [`OLD_RECORD`] bytes and are still read.
pub const RECORD: usize = 40;
/// Without the totals, and older still, without the panel's temperature.
pub const PANEL_RECORD: usize = 20;
pub const OLD_RECORD: usize = 18;

/// The owner's setting: "" for the default, "off", or minutes. `None`: off. A text that is
/// none of these counts as the default, which is shorter on mains.
pub fn every(setting: &str, on_mains: bool) -> Option<i64> {
    let default = if on_mains { MAINS_EVERY } else { DEFAULT_EVERY };
    match setting {
        "off" => None,
        text => Some(parse_minutes(text).map_or(default, |m| m * 60)),
    }
}

/// Minutes between readings, if `text` names an allowed number of them.
pub fn parse_minutes(text: &str) -> Option<i64> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten().filter(|m| (MIN_MINUTES..=MAX_MINUTES).contains(m))
}

/// Seconds until the next reading, the last being `age` seconds old, if there was one.
pub fn due_in(age: Option<i64>, every: i64) -> i64 {
    age.map_or(0, |age| (every - age).max(0))
}

/// What the device was doing when it took a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A reset or power-on.
    Start,
    /// A wake on the timer for the screen or the network.
    Timer,
    Button,
    /// A wake for the reading alone.
    Sensor,
    /// While awake.
    Awake,
}

const WHYS: [Why; 5] = [Why::Start, Why::Timer, Why::Button, Why::Sensor, Why::Awake];

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::Start => "start",
            Why::Timer => "timer",
            Why::Button => "button",
            Why::Sensor => "sensor",
            Why::Awake => "awake",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Seconds since 1970, UTC; 0 if the clock was not set.
    pub at: u32,
    /// The battery; 0 if it could not be read.
    pub millivolts: u16,
    /// The panel controller's temperature in tenths of a degree Celsius, if read. The panel
    /// sits away from the chip and the radio, so this is nearer the room's than `chip`.
    pub panel: Option<i16>,
    /// The chip's temperature in tenths of a degree Celsius, if read.
    pub chip: Option<i16>,
    pub why: Why,
    /// How long the device was awake before the sleep that this reading ends, in tenths of
    /// a second; 0 if it did not sleep. What the wakes cost depends on it.
    pub awake_before: u16,
    /// The room sensor, if one is turned on and answered.
    pub room: Option<Climate>,
    /// Seconds since Wi-Fi was last on, 0 while it is; `None` if it has not been since the
    /// reset (or the reading is that old). Wi-Fi warms the chip, so this says how far to
    /// trust its temperature, and shows how fast it cools.
    pub wifi_off: Option<u16>,
    /// What the device has done since its last reset; `None` in readings stored before this
    /// was logged.
    pub totals: Option<Totals>,
}

/// What costs charge, counted since the last reset: the difference between two readings is
/// what happened between them, whatever it was (a button, the web page, a fetch).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Seconds awake (the bootloader's time not included), and with the radio on.
    pub awake: u32,
    pub wifi: u32,
    /// Panel refreshes of each kind.
    pub partial: u32,
    pub full: u16,
    pub grey: u16,
    /// Wakes of every kind, and those by a button.
    pub wakes: u16,
    pub buttons: u16,
}

const NO_WIFI_AGE: u16 = u16::MAX;

/// `seconds` since Wi-Fi was last on, as a reading holds it.
pub fn wifi_age(seconds: Option<i64>) -> Option<u16> {
    seconds.and_then(|s| u16::try_from(s.max(0)).ok()).filter(|s| *s != NO_WIFI_AGE)
}

const NO_CHIP: i16 = i16::MIN;
/// The first byte of every stored reading, so that erased or foreign bytes are not one; the
/// older marks start readings of [`PANEL_RECORD`] and [`OLD_RECORD`] bytes.
const MARK: u8 = 0xA9;
const PANEL_MARK: u8 = 0xA8;
const OLD_MARK: u8 = 0xA7;
const NO_HUMIDITY: u16 = u16::MAX;

pub fn encode(readings: &[Reading]) -> Vec<u8> {
    let mut out = Vec::with_capacity(readings.len() * RECORD);
    for r in readings {
        let why = WHYS.iter().position(|w| *w == r.why).unwrap_or(0) as u8;
        out.extend_from_slice(&[MARK, why]);
        out.extend_from_slice(&r.at.to_le_bytes());
        out.extend_from_slice(&r.millivolts.to_le_bytes());
        out.extend_from_slice(&r.chip.unwrap_or(NO_CHIP).to_le_bytes());
        out.extend_from_slice(&r.awake_before.to_le_bytes());
        out.extend_from_slice(&r.room.map_or(NO_CHIP, |c| c.temperature).to_le_bytes());
        out.extend_from_slice(&r.room.map_or(NO_HUMIDITY, |c| c.humidity).to_le_bytes());
        out.extend_from_slice(&r.wifi_off.unwrap_or(NO_WIFI_AGE).to_le_bytes());
        out.extend_from_slice(&r.panel.unwrap_or(NO_CHIP).to_le_bytes());
        let t = r.totals.unwrap_or_default();
        for n in [t.awake, t.wifi, t.partial] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        for n in [t.full, t.grey, t.wakes, t.buttons] {
            out.extend_from_slice(&n.to_le_bytes());
        }
    }
    out
}

/// What `encode` wrote, old readings included; anything else is skipped.
pub fn decode(bytes: &[u8]) -> Vec<Reading> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let Some(&mark) = rest.first() {
        let size = match mark {
            MARK => RECORD,
            PANEL_MARK => PANEL_RECORD,
            OLD_MARK => OLD_RECORD,
            // Erased flash or something foreign: look for a reading at the next byte.
            _ => {
                rest = &rest[1..];
                continue;
            }
        };
        let Some(b) = rest.get(..size) else { break };
        rest = &rest[size..];
        let temperature = |at: usize| Some(i16::from_le_bytes([b[at], b[at + 1]])).filter(|t| *t != NO_CHIP);
        let long = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let short = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        let Some(&why) = WHYS.get(usize::from(b[1])) else { continue };
        out.push(Reading {
            why,
            at: u32::from_le_bytes([b[2], b[3], b[4], b[5]]),
            millivolts: u16::from_le_bytes([b[6], b[7]]),
            chip: temperature(8),
            awake_before: u16::from_le_bytes([b[10], b[11]]),
            room: Some(Climate {
                temperature: i16::from_le_bytes([b[12], b[13]]),
                humidity: u16::from_le_bytes([b[14], b[15]]),
            })
            .filter(|c| c.humidity != NO_HUMIDITY),
            wifi_off: Some(u16::from_le_bytes([b[16], b[17]])).filter(|s| *s != NO_WIFI_AGE),
            panel: if size >= PANEL_RECORD { temperature(18) } else { None },
            totals: (size == RECORD).then(|| Totals {
                awake: long(20),
                wifi: long(24),
                partial: long(28),
                full: short(32),
                grey: short(34),
                wakes: short(36),
                buttons: short(38),
            }),
        });
    }
    out
}

/// The history a widget draws: the last [`HISTORY_HOURS`] in steps of [`HISTORY_STEP_MINUTES`],
/// the shortest gap between readings (on mains).
pub const HISTORY_HOURS: i64 = 48;
pub const HISTORY_STEP_MINUTES: i64 = 15;
/// Empty steps between two readings at most this far apart are filled in a straight line
/// between them: readings taken less often (hourly on battery) still draw as one line. A
/// longer gap stays a gap.
pub const HISTORY_FILL_MINUTES: i64 = 3 * 60;

/// The readings of the last two days as lists ready to draw, ending at `now` (UTC): `volts`,
/// `chip`, `panel`, `room` and `humidity`, each the mean of every step, `false` where there was
/// none (see [`HISTORY_FILL_MINUTES`]), and `temp`, the best guess at the room's temperature: the
/// room sensor's where there is one, otherwise the panel's (see [`best_temperature`]).
/// Also `hours`, `step_minutes` and `step_hours`. Readings taken with the clock unset are left out.
pub fn history(readings: &[Reading], now: i64) -> Value {
    const STEPS: usize = (HISTORY_HOURS * 60 / HISTORY_STEP_MINUTES) as usize;
    // On the heap: 18 KB would overflow the device's stack.
    let mut sums = vec![vec![(0.0f64, 0u32); STEPS]; 6];
    for r in readings.iter().filter(|r| r.at != 0) {
        let age = now - i64::from(r.at);
        if !(0..HISTORY_HOURS * 3600).contains(&age) {
            continue;
        }
        let step = STEPS - 1 - (age / (HISTORY_STEP_MINUTES * 60)) as usize;
        let values = [
            (r.millivolts != 0).then(|| f64::from(r.millivolts) / 1000.0),
            r.chip.map(|t| f64::from(t) / 10.0),
            r.room.map(|c| f64::from(c.temperature) / 10.0),
            r.room.map(|c| f64::from(c.humidity) / 10.0),
            r.panel.map(|t| f64::from(t) / 10.0),
            best_temperature(r.room, r.panel).map(|(t, _)| f64::from(t) / 10.0),
        ];
        for (series, value) in sums.iter_mut().zip(values) {
            if let Some(value) = value {
                series[step].0 += value;
                series[step].1 += 1;
            }
        }
    }
    let mut out = Value::map();
    out.set("hours", HISTORY_HOURS)
        .set("step_minutes", HISTORY_STEP_MINUTES)
        .set("step_hours", HISTORY_STEP_MINUTES as f64 / 60.0);
    for (name, series) in ["volts", "chip", "room", "humidity", "panel", "temp"].into_iter().zip(sums) {
        let means: Vec<Option<f64>> = series.iter().map(|&(sum, n)| (n > 0).then(|| sum / f64::from(n))).collect();
        let list: Vec<Value> = filled(&means, (HISTORY_FILL_MINUTES / HISTORY_STEP_MINUTES) as usize)
            .into_iter()
            .map(|v| v.map_or(Value::from(false), |v| Value::from((v * 1000.0).round() / 1000.0)))
            .collect();
        out.set(name, Value::from(list));
    }
    out
}

/// `steps` with each run of `None` between two values at most `reach` steps apart filled in a
/// straight line between them. Runs at either end, and longer ones, stay `None`.
fn filled(steps: &[Option<f64>], reach: usize) -> Vec<Option<f64>> {
    let mut out = steps.to_vec();
    let mut last: Option<(usize, f64)> = None;
    for (i, step) in steps.iter().enumerate() {
        let Some(value) = *step else { continue };
        if let Some((j, before)) = last {
            if i - j > 1 && i - j <= reach {
                for (k, slot) in out.iter_mut().enumerate().take(i).skip(j + 1) {
                    *slot = Some(before + (value - before) * (k - j) as f64 / (i - j) as f64);
                }
            }
        }
        last = Some((i, value));
    }
    out
}

/// The panel controller's answer to its temperature command (TSC, 0x40), as tenths of a degree
/// Celsius. The UC8179's own sensor answers whole degrees, two's complement, in the first byte
/// (-25 to 50 °C, ± 2 °C); an external LM75 would add eighths in the top three bits of the
/// second (UC8179 datasheet v0.6, "Temperature Sensor Calibration"). Two bytes of all ones are
/// what the data line reads with no panel answering.
pub fn panel_tenths(raw: [u8; 2]) -> Option<i16> {
    let sixteenths = i32::from(raw[0] as i8) * 256 + i32::from(raw[1]);
    (raw != [0xFF, 0xFF]).then(|| ((sixteenths * 10 + 128).div_euclid(256)) as i16)
}

/// The room's temperature as best known, in tenths of a degree, and where it came from: the
/// room sensor if there is one, otherwise the panel controller's. Never the chip's, which
/// Wi-Fi and the processor warm.
pub fn best_temperature(room: Option<Climate>, panel: Option<i16>) -> Option<(i16, &'static str)> {
    room.map(|c| (c.temperature, "room")).or(panel.map(|t| (t, "panel")))
}

pub const CSV_HEADER: &str =
    "time_utc,battery_volts,chip_celsius,room_celsius,room_humidity,why,awake_before_s,wifi_off_s,panel_celsius,\
     awake_total_s,wifi_total_s,wakes,button_wakes,partial_refreshes,full_refreshes,grey_refreshes\n";

/// A line of CSV for each reading; a value that is not known is left empty.
pub fn csv(readings: &[Reading]) -> String {
    let mut out = String::new();
    for r in readings {
        if r.at != 0 {
            let (day, second) = (i64::from(r.at / 86_400), r.at % 86_400);
            let c = civil_from_days(day);
            let (h, m, s) = (second / 3600, second / 60 % 60, second % 60);
            out.push_str(&format!("{:04}-{:02}-{:02}T{h:02}:{m:02}:{s:02}Z", c.year, c.month, c.day));
        }
        out.push(',');
        if r.millivolts != 0 {
            out.push_str(&format!("{}.{:03}", r.millivolts / 1000, r.millivolts % 1000));
        }
        out.push(',');
        if let Some(chip) = r.chip {
            out.push_str(&format!("{:.1}", f32::from(chip) / 10.0));
        }
        out.push(',');
        if let Some(room) = r.room {
            out.push_str(&format!("{:.1},{:.1}", f32::from(room.temperature) / 10.0, f32::from(room.humidity) / 10.0));
        } else {
            out.push(',');
        }
        out.push_str(&format!(",{},{}.{},", r.why.name(), r.awake_before / 10, r.awake_before % 10));
        if let Some(seconds) = r.wifi_off {
            out.push_str(&seconds.to_string());
        }
        out.push(',');
        if let Some(panel) = r.panel {
            out.push_str(&format!("{:.1}", f32::from(panel) / 10.0));
        }
        match r.totals {
            Some(t) => out.push_str(&format!(
                ",{},{},{},{},{},{},{}",
                t.awake, t.wifi, t.wakes, t.buttons, t.partial, t.full, t.grey
            )),
            None => out.push_str(",,,,,,,"),
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading() -> Reading {
        Reading {
            at: 1_796_428_800 + 3723,
            millivolts: 3905,
            chip: Some(-53),
            panel: Some(-12),
            why: Why::Sensor,
            awake_before: 31,
            room: Some(Climate { temperature: 214, humidity: 456 }),
            wifi_off: Some(300),
            totals: Some(Totals {
                awake: 100_000,
                wifi: 4000,
                partial: 70_000,
                full: 5,
                grey: 6,
                wakes: 48,
                buttons: 2,
            }),
        }
    }

    #[test]
    fn setting_and_schedule() {
        assert_eq!(
            (every("", false), every("", true), every("off", true), every("15", false), every("1440", true)),
            (Some(3600), Some(900), None, Some(900), Some(86_400))
        );
        assert_eq!(
            (wifi_age(Some(0)), wifi_age(Some(-3)), wifi_age(Some(70_000)), wifi_age(None)),
            (Some(0), Some(0), None, None)
        );
        for bad in ["0", "1441", "+10", "ten", " 10"] {
            assert_eq!(parse_minutes(bad), None, "{bad}");
            assert_eq!(every(bad, false), Some(DEFAULT_EVERY));
        }
        assert_eq!((due_in(None, 3600), due_in(Some(600), 3600), due_in(Some(9000), 3600)), (0, 3000, 0));
    }

    #[test]
    fn gathers_two_days_for_drawing() {
        let now = i64::from(reading().at);
        let at = |age: i64, millivolts| Reading { at: (now - age) as u32, millivolts, room: None, ..reading() };
        let readings = [at(60, 3900), at(120, 4000), at(5 * 3600, 3800), at(HISTORY_HOURS * 3600, 3000), at(-60, 3000)];
        let unset = Reading { at: 0, ..reading() };
        let h = history(&[&readings[..], &[unset]].concat(), now);
        let volts = h.get("volts").unwrap().items();
        assert_eq!(volts.len(), 192);
        assert_eq!(volts[191], Value::from(3.95), "the mean of a step");
        // 5 h old: step 191 - 20, too far from the others to be joined (3 h = 12 steps).
        assert_eq!(volts[171], Value::from(3.8));
        assert_eq!(volts.iter().filter(|v| **v != Value::from(false)).count(), 2, "too old, future, unset: left out");
        assert_eq!(h.get("step_minutes"), Some(&Value::from(15)));
        assert!(h.get("room").unwrap().items().iter().all(|v| *v == Value::from(false)));
    }

    #[test]
    fn hourly_readings_draw_as_one_line() {
        let now = i64::from(reading().at);
        let at = |age: i64, millivolts| Reading { at: (now - age) as u32, millivolts, room: None, ..reading() };
        // Hourly, as on battery: three empty steps between readings, filled in a line.
        let h = history(&[at(60, 4000), at(3600 + 60, 4040), at(2 * 3600 + 60, 4000)], now);
        let volts = h.get("volts").unwrap().items();
        let wanted = [4.0, 4.01, 4.02, 4.03, 4.04, 4.03, 4.02, 4.01, 4.0].map(Value::from);
        assert_eq!(&volts[183..], &wanted[..]);
        assert_eq!(volts[182], Value::from(false), "nothing before the first reading");
        // Four hours apart: past the reach, so a gap.
        let h = history(&[at(60, 4000), at(4 * 3600 + 60, 4040)], now);
        let volts = h.get("volts").unwrap().items();
        assert_eq!(volts.iter().filter(|v| **v != Value::from(false)).count(), 2);
    }

    #[test]
    fn readings_round_trip_and_print() {
        let unknown = Reading {
            at: 0,
            millivolts: 0,
            chip: None,
            panel: None,
            why: Why::Start,
            awake_before: 0,
            room: None,
            wifi_off: None,
            totals: Some(Totals::default()),
        };
        let bytes = encode(&[reading(), unknown]);
        assert_eq!(bytes.len(), 2 * RECORD);
        assert_eq!(decode(&bytes), [reading(), unknown]);
        assert_eq!(
            csv(&decode(&bytes)),
            "2026-12-05T01:02:03Z,3.905,-5.3,21.4,45.6,sensor,3.1,300,-1.2,100000,4000,48,2,70000,5,6\n\
             ,,,,,start,0.0,,,0,0,0,0,0,0,0\n"
        );
        // Erased flash, a cut-off record and an unknown reason are not readings.
        assert_eq!(decode(&[0xFF; 3 * RECORD]), []);
        assert_eq!(decode(&bytes[..RECORD - 1]), []);
        let mut odd = encode(&[reading()]);
        odd[1] = 9;
        assert_eq!(decode(&odd), []);
    }

    #[test]
    fn reads_readings_stored_by_older_firmware() {
        // Older readings: the first of the same bytes, under their own marks.
        let mut old = encode(&[reading()])[..OLD_RECORD].to_vec();
        old[0] = OLD_MARK;
        let mut panel = encode(&[reading()])[..PANEL_RECORD].to_vec();
        panel[0] = PANEL_MARK;
        // A chunk written partly before each update and partly after, with erased flash after.
        let chunk = [&old[..], &panel, &encode(&[reading()]), &[0xFF; 5]].concat();
        let no_totals = Reading { totals: None, ..reading() };
        assert_eq!(decode(&chunk), [Reading { panel: None, ..no_totals }, no_totals, reading()]);
        assert!(csv(&[no_totals]).ends_with(",-1.2,,,,,,,\n"));
        let columns = |line: &str| line.trim_end().split(',').count();
        assert_eq!(columns(&csv(&[no_totals])), columns(CSV_HEADER));
        assert_eq!(columns(&csv(&[reading()])), columns(CSV_HEADER));
    }

    #[test]
    fn reads_the_panel_controllers_answer() {
        assert_eq!(panel_tenths([0x19, 0x00]), Some(250));
        assert_eq!(panel_tenths([0x19, 0x80]), Some(255));
        assert_eq!(panel_tenths([0xFE, 0x00]), Some(-20));
        assert_eq!(panel_tenths([0x00, 0x00]), Some(0));
        assert_eq!(panel_tenths([0xFF, 0xFF]), None);
    }

    #[test]
    fn the_best_temperature_is_the_room_sensor_then_the_panel() {
        let room = Some(Climate { temperature: 214, humidity: 456 });
        assert_eq!(best_temperature(room, Some(250)), Some((214, "room")));
        assert_eq!(best_temperature(None, Some(250)), Some((250, "panel")));
        assert_eq!(best_temperature(None, None), None);
        let now = i64::from(reading().at);
        let h = history(&[Reading { room: None, panel: Some(250), at: now as u32 - 60, ..reading() }], now);
        assert_eq!(h.get("temp").unwrap().items()[191], Value::from(25.0));
        assert_eq!(h.get("panel").unwrap().items()[191], Value::from(25.0));
    }
}
