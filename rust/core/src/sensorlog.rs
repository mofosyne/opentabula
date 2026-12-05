//! The sensor log: readings of the battery voltage, the chip's temperature and, if there is a
//! sensor for it, the room's climate, taken on a schedule of their own so that there is a history whatever the screen shows. A wake that
//! only takes a reading does nothing else. Pure: the host reads the sensors, holds the
//! readings not yet saved in memory that survives sleep, and writes them to flash in chunks.

use crate::dates::civil_from_days;
use crate::room::Climate;
use crate::slots::Value;

/// The longest gap between readings unless the owner chooses otherwise: seconds.
pub const DEFAULT_EVERY: i64 = 3600;
const MIN_MINUTES: i64 = 1;
const MAX_MINUTES: i64 = 24 * 60;
/// Readings held in RTC memory before they are written to flash. A reset or a power cut
/// loses those not yet written.
pub const BATCH: usize = 6;
/// Flash holds this many chunks of this many readings each, the oldest chunk reused: two
/// months at one an hour.
pub const CHUNKS: u32 = 32;
pub const CHUNK: usize = 48;
/// Bytes of one reading as stored.
pub const RECORD: usize = 18;

/// The owner's setting: "" for the default, "off", or minutes. `None`: off. A text that is
/// none of these counts as the default.
pub fn every(setting: &str) -> Option<i64> {
    match setting {
        "off" => None,
        text => Some(parse_minutes(text).map_or(DEFAULT_EVERY, |m| m * 60)),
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
}

const NO_WIFI_AGE: u16 = u16::MAX;

/// `seconds` since Wi-Fi was last on, as a reading holds it.
pub fn wifi_age(seconds: Option<i64>) -> Option<u16> {
    seconds.and_then(|s| u16::try_from(s.max(0)).ok()).filter(|s| *s != NO_WIFI_AGE)
}

const NO_CHIP: i16 = i16::MIN;
/// The first byte of every stored reading, so that erased or foreign bytes are not one.
const MARK: u8 = 0xA7;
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
    }
    out
}

/// What `encode` wrote; anything else is skipped.
pub fn decode(bytes: &[u8]) -> Vec<Reading> {
    bytes
        .as_chunks::<RECORD>()
        .0
        .iter()
        .filter(|b| b[0] == MARK)
        .filter_map(|b| {
            let chip = i16::from_le_bytes([b[8], b[9]]);
            Some(Reading {
                why: *WHYS.get(usize::from(b[1]))?,
                at: u32::from_le_bytes([b[2], b[3], b[4], b[5]]),
                millivolts: u16::from_le_bytes([b[6], b[7]]),
                chip: (chip != NO_CHIP).then_some(chip),
                awake_before: u16::from_le_bytes([b[10], b[11]]),
                room: Some(Climate {
                    temperature: i16::from_le_bytes([b[12], b[13]]),
                    humidity: u16::from_le_bytes([b[14], b[15]]),
                })
                .filter(|c| c.humidity != NO_HUMIDITY),
                wifi_off: Some(u16::from_le_bytes([b[16], b[17]])).filter(|s| *s != NO_WIFI_AGE),
            })
        })
        .collect()
}

/// The history a widget draws: the last [`HISTORY_HOURS`] in steps of [`HISTORY_STEP_HOURS`].
pub const HISTORY_HOURS: i64 = 48;
pub const HISTORY_STEP_HOURS: i64 = 2;

/// The readings of the last two days as lists ready to draw, ending at `now` (UTC): `volts`,
/// `chip`, `room` and `humidity`, each the mean of every step, `false` where there was none.
/// Also `hours` and `step_hours`. Readings taken with the clock unset are left out.
pub fn history(readings: &[Reading], now: i64) -> Value {
    const STEPS: usize = (HISTORY_HOURS / HISTORY_STEP_HOURS) as usize;
    let mut sums = [[(0.0f64, 0u32); STEPS]; 4];
    for r in readings.iter().filter(|r| r.at != 0) {
        let age = now - i64::from(r.at);
        if !(0..HISTORY_HOURS * 3600).contains(&age) {
            continue;
        }
        let step = STEPS - 1 - (age / (HISTORY_STEP_HOURS * 3600)) as usize;
        let values = [
            (r.millivolts != 0).then(|| f64::from(r.millivolts) / 1000.0),
            r.chip.map(|t| f64::from(t) / 10.0),
            r.room.map(|c| f64::from(c.temperature) / 10.0),
            r.room.map(|c| f64::from(c.humidity) / 10.0),
        ];
        for (series, value) in sums.iter_mut().zip(values) {
            if let Some(value) = value {
                series[step].0 += value;
                series[step].1 += 1;
            }
        }
    }
    let mut out = Value::map();
    out.set("hours", HISTORY_HOURS).set("step_hours", HISTORY_STEP_HOURS);
    for (name, series) in ["volts", "chip", "room", "humidity"].into_iter().zip(sums) {
        let list: Vec<Value> = series
            .into_iter()
            .map(|(sum, n)| match n {
                0 => Value::from(false),
                n => Value::from((sum / f64::from(n) * 1000.0).round() / 1000.0),
            })
            .collect();
        out.set(name, Value::from(list));
    }
    out
}

pub const CSV_HEADER: &str =
    "time_utc,battery_volts,chip_celsius,room_celsius,room_humidity,why,awake_before_s,wifi_off_s\n";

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
            why: Why::Sensor,
            awake_before: 31,
            room: Some(Climate { temperature: 214, humidity: 456 }),
            wifi_off: Some(300),
        }
    }

    #[test]
    fn setting_and_schedule() {
        assert_eq!((every(""), every("off"), every("15"), every("1440")), (Some(3600), None, Some(900), Some(86_400)));
        assert_eq!(
            (wifi_age(Some(0)), wifi_age(Some(-3)), wifi_age(Some(70_000)), wifi_age(None)),
            (Some(0), Some(0), None, None)
        );
        for bad in ["0", "1441", "+10", "ten", " 10"] {
            assert_eq!(parse_minutes(bad), None, "{bad}");
            assert_eq!(every(bad), Some(DEFAULT_EVERY));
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
        assert_eq!(volts.len(), 24);
        assert_eq!(volts[23], Value::from(3.95), "the mean of a step");
        assert_eq!(volts[21], Value::from(3.8));
        assert_eq!(volts.iter().filter(|v| **v != Value::from(false)).count(), 2, "too old, future, unset: left out");
        assert!(h.get("room").unwrap().items().iter().all(|v| *v == Value::from(false)));
    }

    #[test]
    fn readings_round_trip_and_print() {
        let unknown =
            Reading { at: 0, millivolts: 0, chip: None, why: Why::Start, awake_before: 0, room: None, wifi_off: None };
        let bytes = encode(&[reading(), unknown]);
        assert_eq!(bytes.len(), 2 * RECORD);
        assert_eq!(decode(&bytes), [reading(), unknown]);
        assert_eq!(csv(&decode(&bytes)), "2026-12-05T01:02:03Z,3.905,-5.3,21.4,45.6,sensor,3.1,300\n,,,,,start,0.0,\n");
        // Erased flash, a cut-off record and an unknown reason are not readings.
        assert_eq!(decode(&[0xFF; 3 * RECORD]), []);
        assert_eq!(decode(&bytes[..RECORD - 1]), []);
        let mut odd = encode(&[reading()]);
        odd[1] = 9;
        assert_eq!(decode(&odd), []);
    }
}
