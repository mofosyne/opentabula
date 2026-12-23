//! The daily summary of the sensor log: for each local day, the temperature's low, high and mean,
//! the mean humidity, the battery at the end of the day and how many wakes there were. Kept for
//! over a year, where the readings themselves (`sensorlog`) last about two months.
//!
//! Days are made from the readings, not counted as they come: when the device sees a new day it
//! summarises every finished day that is not yet stored, as long as its readings are still in
//! the log. So nothing needs to survive sleep, and a first run fills in the days already logged.
//! Pure: the host stores the days.

use crate::dates::civil_from_days;
use crate::sensorlog::{best_temperature, Reading, Why};
use crate::slots::Value;
use std::collections::BTreeMap;

/// Days in one stored chunk, and how many chunks are kept, the oldest reused: 460 days.
pub const CHUNK: usize = 92;
pub const CHUNKS: u32 = 5;
/// Bytes of one day as stored.
pub const RECORD: usize = 17;
/// Days the `sensors` slot gives widgets.
pub const SLOT_DAYS: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// Days since 1970-01-01, in local time.
    pub day: i32,
    /// The temperature, tenths of a degree: the room sensor's where there is one, else the
    /// panel's (`sensorlog::best_temperature`); `None` if the day has neither.
    pub low: Option<i16>,
    pub high: Option<i16>,
    pub mean: Option<i16>,
    /// Mean humidity in tenths of a percent, with a room sensor.
    pub humidity: Option<u16>,
    /// The last battery reading of the day; 0 if none.
    pub millivolts: u16,
    /// Readings taken on waking (start, timer, button, sensor): how often it woke.
    pub wakes: u16,
}

/// The local day of a reading taken at `at` (seconds since 1970, UTC).
pub fn day_of(at: u32, utc_offset: i64) -> i32 {
    (i64::from(at) + utc_offset).div_euclid(86_400) as i32
}

/// The days after `after` (if any) and before `before`, from `readings` (taken with the clock
/// set; others are left out). Days with no readings are left out.
pub fn summarize(readings: &[Reading], utc_offset: i64, after: Option<i32>, before: i32) -> Vec<Day> {
    #[derive(Default)]
    struct Sums {
        low: Option<i16>,
        high: Option<i16>,
        temp: (i64, i64),
        humidity: (i64, i64),
        last: (u32, u16),
        wakes: u16,
    }
    let mut days: BTreeMap<i32, Sums> = BTreeMap::new();
    for r in readings.iter().filter(|r| r.at != 0) {
        let day = day_of(r.at, utc_offset);
        if day >= before || after.is_some_and(|a| day <= a) {
            continue;
        }
        let sums = days.entry(day).or_default();
        if let Some((t, _)) = best_temperature(r.room, r.panel) {
            sums.low = Some(sums.low.map_or(t, |l| l.min(t)));
            sums.high = Some(sums.high.map_or(t, |h| h.max(t)));
            sums.temp = (sums.temp.0 + i64::from(t), sums.temp.1 + 1);
        }
        if let Some(c) = r.room {
            sums.humidity = (sums.humidity.0 + i64::from(c.humidity), sums.humidity.1 + 1);
        }
        if r.millivolts != 0 && r.at >= sums.last.0 {
            sums.last = (r.at, r.millivolts);
        }
        if r.why != Why::Awake {
            sums.wakes = sums.wakes.saturating_add(1);
        }
    }
    let mean = |(sum, n): (i64, i64)| (n > 0).then(|| (sum as f64 / n as f64).round() as i64);
    days.into_iter()
        .map(|(day, s)| Day {
            day,
            low: s.low,
            high: s.high,
            mean: mean(s.temp).map(|m| m as i16),
            humidity: mean(s.humidity).map(|m| m as u16),
            millivolts: s.last.1,
            wakes: s.wakes,
        })
        .collect()
}

/// The first byte of every stored day, so that erased or foreign bytes are not one.
const MARK: u8 = 0xD7;
const NONE: i16 = i16::MIN;
const NO_HUMIDITY: u16 = u16::MAX;

pub fn encode(days: &[Day]) -> Vec<u8> {
    let mut out = Vec::with_capacity(days.len() * RECORD);
    for d in days {
        out.push(MARK);
        out.extend_from_slice(&d.day.to_le_bytes());
        for t in [d.low, d.high, d.mean] {
            out.extend_from_slice(&t.unwrap_or(NONE).to_le_bytes());
        }
        out.extend_from_slice(&d.humidity.unwrap_or(NO_HUMIDITY).to_le_bytes());
        out.extend_from_slice(&d.millivolts.to_le_bytes());
        out.extend_from_slice(&d.wakes.to_le_bytes());
    }
    out
}

/// What `encode` wrote; anything else is skipped.
pub fn decode(bytes: &[u8]) -> Vec<Day> {
    let temperature = |b: &[u8], at: usize| Some(i16::from_le_bytes([b[at], b[at + 1]])).filter(|t| *t != NONE);
    let pair = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    bytes
        .as_chunks::<RECORD>()
        .0
        .iter()
        .filter(|b| b[0] == MARK)
        .map(|b| Day {
            day: i32::from_le_bytes([b[1], b[2], b[3], b[4]]),
            low: temperature(b, 5),
            high: temperature(b, 7),
            mean: temperature(b, 9),
            humidity: Some(pair(b, 11)).filter(|h| *h != NO_HUMIDITY),
            millivolts: pair(b, 13),
            wakes: pair(b, 15),
        })
        .collect()
}

/// The `days` a widget draws: the [`SLOT_DAYS`] days before `today`, oldest first, as lists
/// `low`, `high`, `mean` (°C), `volts`, each `false` for a day with nothing, and `count`.
pub fn slot(days: &[Day], today: i32) -> Value {
    let first = today - SLOT_DAYS as i32;
    let mut lists: [Vec<Value>; 4] = Default::default();
    for day in first..today {
        let found = days.iter().rev().find(|d| d.day == day);
        let celsius = |t: Option<i16>| t.map_or(Value::from(false), |t| Value::from(f64::from(t) / 10.0));
        let values = [
            celsius(found.and_then(|d| d.low)),
            celsius(found.and_then(|d| d.high)),
            celsius(found.and_then(|d| d.mean)),
            found
                .filter(|d| d.millivolts != 0)
                .map_or(Value::from(false), |d| Value::from(f64::from(d.millivolts) / 1000.0)),
        ];
        for (list, value) in lists.iter_mut().zip(values) {
            list.push(value);
        }
    }
    let mut out = Value::map();
    out.set("count", SLOT_DAYS as i64);
    for (name, list) in ["low", "high", "mean", "volts"].into_iter().zip(lists) {
        out.set(name, Value::from(list));
    }
    out
}

pub const CSV_HEADER: &str = "date,temp_low,temp_high,temp_mean,humidity_mean,battery_volts,wakes\n";

/// A line of CSV for each day; a value that is not known is left empty.
pub fn csv(days: &[Day]) -> String {
    let tenths = |t: Option<i16>| t.map_or(String::new(), |t| format!("{:.1}", f32::from(t) / 10.0));
    let mut out = String::new();
    for d in days {
        let c = civil_from_days(i64::from(d.day));
        let volts = if d.millivolts == 0 {
            String::new()
        } else {
            format!("{}.{:03}", d.millivolts / 1000, d.millivolts % 1000)
        };
        let humidity = d.humidity.map_or(String::new(), |h| format!("{:.1}", f32::from(h) / 10.0));
        out.push_str(&format!(
            "{:04}-{:02}-{:02},{},{},{},{humidity},{volts},{}\n",
            c.year,
            c.month,
            c.day,
            tenths(d.low),
            tenths(d.high),
            tenths(d.mean),
            d.wakes
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::Climate;

    // 2026-12-05 00:00 UTC.
    const DEC5: u32 = 1_796_428_800;

    fn reading(at: u32, panel: Option<i16>, millivolts: u16, why: Why) -> Reading {
        Reading {
            at,
            millivolts,
            chip: Some(360),
            panel,
            why,
            awake_before: 0,
            room: None,
            wifi_off: None,
            totals: None,
        }
    }

    #[test]
    fn sums_up_each_local_day() {
        let day = day_of(DEC5, 0);
        let readings = [
            reading(DEC5 + 3600, Some(200), 4100, Why::Start),
            reading(DEC5 + 7200, Some(260), 4050, Why::Awake),
            reading(DEC5 + 10_800, Some(230), 4000, Why::Sensor),
            // The next day, and one with the clock unset.
            reading(DEC5 + 86_400 + 60, Some(180), 3950, Why::Timer),
            reading(0, Some(990), 1, Why::Timer),
        ];
        let days = summarize(&readings, 0, None, day + 2);
        assert_eq!(days.len(), 2);
        assert_eq!(
            days[0],
            Day { day, low: Some(200), high: Some(260), mean: Some(230), humidity: None, millivolts: 4000, wakes: 2 }
        );
        assert_eq!((days[1].low, days[1].wakes), (Some(180), 1));
        // Only finished days not stored yet.
        assert_eq!(summarize(&readings, 0, Some(day), day + 2).len(), 1);
        assert_eq!(summarize(&readings, 0, None, day + 1).len(), 1);
        // Local time moves the day: 01:00 UTC is still the 4th, ten hours behind.
        assert_eq!(day_of(DEC5 + 3600, -10 * 3600), day - 1);
    }

    #[test]
    fn a_room_sensor_wins_and_the_chip_never_counts() {
        let day = day_of(DEC5, 0);
        let room = Reading {
            room: Some(Climate { temperature: 215, humidity: 456 }),
            ..reading(DEC5 + 60, Some(250), 4000, Why::Awake)
        };
        let chip_only = reading(DEC5 + 120, None, 4000, Why::Awake);
        let days = summarize(&[room, chip_only], 0, None, day + 1);
        assert_eq!((days[0].low, days[0].high, days[0].humidity), (Some(215), Some(215), Some(456)));
        let days = summarize(&[chip_only], 0, None, day + 1);
        assert_eq!((days[0].low, days[0].mean, days[0].millivolts), (None, None, 4000));
    }

    #[test]
    fn days_round_trip_print_and_fill_the_slot() {
        let day = day_of(DEC5, 0);
        let full = Day {
            day,
            low: Some(-15),
            high: Some(262),
            mean: Some(118),
            humidity: Some(456),
            millivolts: 3905,
            wakes: 24,
        };
        let empty = Day { day: day + 1, low: None, high: None, mean: None, humidity: None, millivolts: 0, wakes: 0 };
        let bytes = encode(&[full, empty]);
        assert_eq!(bytes.len(), 2 * RECORD);
        assert_eq!(decode(&bytes), [full, empty]);
        assert_eq!(decode(&[0xFF; RECORD]), []);
        assert_eq!(csv(&[full, empty]), "2026-12-05,-1.5,26.2,11.8,45.6,3.905,24\n2026-12-06,,,,,,0\n");
        let slot = slot(&[full], day + 2);
        let low = slot.get("low").unwrap().items();
        assert_eq!(low.len(), SLOT_DAYS);
        assert_eq!((&low[SLOT_DAYS - 2], &low[SLOT_DAYS - 1]), (&Value::from(-1.5), &Value::from(false)));
        assert_eq!(slot.get("volts").unwrap().items()[SLOT_DAYS - 2], Value::from(3.905));
    }
}
