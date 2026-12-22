//! How long the battery may last: an estimate from what the device is set to do, corrected by
//! how fast the charge has really gone down once there are a few days of readings to go on.
//! The same model and figures as the website's battery page (site/battery.js), from the drain
//! test (docs/experiments/2026-12-20-battery-drain). Pure: the host gives the readings and the
//! settings.

use crate::clock;
use crate::power;
use crate::sensorlog::Reading;

/// The cell, as sold with the kit. Not measured.
pub const CAPACITY_MAH: f64 = 2000.0;
/// Drawn while awake, from the drain test.
pub const AWAKE_MA: f64 = 60.0;
/// Drawn while asleep: a guess, not measured. The website shows 50 and 500 µA either side.
pub const ASLEEP_MA: f64 = 0.2;
/// Seconds awake for a redraw, a fetch, a sensor reading (estimates in the drain test write-up).
pub const REDRAW_S: f64 = 3.3;
pub const FETCH_S: f64 = 10.0;
pub const SENSOR_S: f64 = 1.0;
/// Before this long and this much of the charge gone, the readings say too little: the curve has
/// flat stretches, and a reading moves a few percent with the temperature.
pub const MEASURE_AFTER: i64 = 2 * 86_400;
pub const MEASURE_DROP: i32 = 5;
/// A rise of this much between readings is a charge, not noise.
const CHARGED_RISE: i32 = 5;

const DAY: f64 = 86_400.0;

/// What the device is set to do, on battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    /// It sleeps between wakes (the sleep setting is not "never").
    pub sleeps: bool,
    /// The screen shows the time, so it redraws as the clock goes on, slower as the charge
    /// goes down ([`clock::every`]).
    pub clock: bool,
    /// Seconds between fetches (the shortest of the sources and the calendar); `None`: none.
    pub fetch_every: Option<i64>,
    /// Seconds a day in the quiet hours, when nothing is fetched.
    pub quiet: i64,
    /// Seconds between sensor readings; `None`: the log is off.
    pub sensor_every: Option<i64>,
}

/// mAh a day with the clock redrawing every `clock_every` seconds, if it does.
fn per_day(u: &Use, clock_every: Option<i64>) -> f64 {
    if !u.sleeps {
        return AWAKE_MA * 24.0;
    }
    let times = |every: Option<i64>, span: f64| every.filter(|e| *e > 0).map_or(0.0, |e| span / e as f64);
    let redraws = times(clock_every, DAY);
    let fetches = times(u.fetch_every, (DAY - u.quiet as f64).max(0.0));
    let sensors = times(u.sensor_every, DAY);
    let awake = (redraws * REDRAW_S + fetches * FETCH_S + sensors * SENSOR_S).min(DAY);
    (awake * AWAKE_MA + (DAY - awake) * ASLEEP_MA) / 3600.0
}

/// Days from `percent` to empty by the model alone. The percentages of [`power::percent`] are
/// shares of the run time, so each is a hundredth of the charge.
pub fn model_days(percent: i32, u: &Use) -> f64 {
    let share = CAPACITY_MAH / 100.0;
    (1..=percent.clamp(0, 100)).map(|p| share / per_day(u, u.clock.then(|| clock::every(true, Some(p))))).sum()
}

/// When the battery last came off the charger, as far as the log shows, and the charge then:
/// the last reading at the top of the run of readings since the last charge. Readings without
/// a clock or a voltage are left out; `readings` oldest first.
pub fn discharge_start(readings: &[Reading]) -> Option<(i64, i32)> {
    let known: Vec<(i64, i32)> = readings
        .iter()
        .filter(|r| r.at != 0 && r.millivolts != 0)
        .map(|r| (i64::from(r.at), power::percent(f32::from(r.millivolts) / 1000.0)))
        .collect();
    let mut top = *known.last()?;
    for &(at, percent) in known.iter().rev().skip(1) {
        if percent + CHARGED_RISE < top.1 {
            break; // it was charging up to the top
        }
        if percent > top.1 {
            top = (at, percent);
        }
    }
    Some(top)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub days: f64,
    /// Corrected by the readings since the last charge; otherwise the model alone.
    pub measured: bool,
}

/// Days left at `percent` at time `now` (seconds, as the log's), the battery having come off the
/// charger at `start` ([`discharge_start`]). Once the readings say enough, the model is scaled so
/// that it would have taken as long as it really did to come down from there: what the model
/// gets wrong (above all the current while asleep) is then taken from this device's own use.
pub fn estimate(percent: i32, now: i64, start: Option<(i64, i32)>, u: &Use) -> Estimate {
    let days = model_days(percent, u);
    let measured = start.filter(|&(at, from)| now - at >= MEASURE_AFTER && from - percent >= MEASURE_DROP);
    match measured {
        Some((at, from)) => {
            let modelled = model_days(from, u) - days;
            let took = (now - at) as f64 / DAY;
            Estimate { days: days * took / modelled, measured: true }
        }
        None => Estimate { days, measured: false },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensorlog::Why;

    const WEATHER: Use =
        Use { sleeps: true, clock: false, fetch_every: Some(1800), quiet: 7 * 3600, sensor_every: Some(3600) };

    /// Readings at 0 have no clock.
    const T0: i64 = 1_800_000_000;

    fn reading(at: i64, volts: f32) -> Reading {
        Reading {
            at: (T0 + at) as u32,
            millivolts: (volts * 1000.0).round() as u16,
            panel: None,
            chip: None,
            why: Why::Sensor,
            awake_before: 0,
            room: None,
            wifi_off: None,
        }
    }

    #[test]
    fn the_model_matches_the_website() {
        // The battery page gives about 6 months for its Weather preset, and about 3 for the
        // clock and weather (2026-12-22).
        let weather = model_days(100, &WEATHER);
        assert!((170.0..200.0).contains(&weather), "{weather}");
        let clock = model_days(100, &Use { clock: true, ..WEATHER });
        assert!((80.0..100.0).contains(&clock), "{clock}");
        // Awake all the time, as in the drain test: 2000 mAh at 60 mA.
        let awake = model_days(100, &Use { sleeps: false, ..WEATHER });
        assert!((awake - 2000.0 / 60.0 / 24.0).abs() < 0.01);
        assert_eq!(model_days(0, &WEATHER), 0.0);
        assert!((model_days(50, &WEATHER) * 2.0 - weather).abs() < 0.01, "no clock: straight down");
    }

    #[test]
    fn the_clock_slows_as_the_charge_goes_down() {
        let clock = Use { clock: true, ..WEATHER };
        // The last quarter, with an hourly clock, lasts longer than the first.
        assert!(model_days(25, &clock) > model_days(100, &clock) - model_days(75, &clock));
    }

    #[test]
    fn the_run_starts_where_it_last_left_the_top() {
        let h = 3600;
        let log = [
            reading(0, 3.70), // the last run
            reading(h, 3.65),
            reading(2 * h, 3.90), // charging
            reading(3 * h, 4.15),
            reading(4 * h, 4.15), // still plugged in
            reading(5 * h, 4.14),
            reading(6 * h, 4.10),
            reading(7 * h, 4.11), // a little up: noise
            reading(8 * h, 4.05),
        ];
        assert_eq!(discharge_start(&log), Some((T0 + 4 * h, 100)));
        assert_eq!(discharge_start(&log[..2]), Some((T0, 38)), "no charge in the log: from the first");
        assert_eq!(discharge_start(&[]), None);
        assert_eq!(discharge_start(&[reading(0, 4.0), Reading { at: 0, ..reading(h, 3.9) }]), Some((T0, 80)));
    }

    #[test]
    fn the_readings_correct_the_model() {
        let day = 86_400;
        let full = model_days(100, &WEATHER);
        // Too soon: the model.
        let soon = estimate(98, day, Some((0, 100)), &WEATHER);
        assert!(!soon.measured && soon.days == model_days(98, &WEATHER));
        // Twice as fast as the model said: half as long left.
        let at = ((full - model_days(80, &WEATHER)) / 2.0 * 86_400.0) as i64;
        let fast = estimate(80, at, Some((0, 100)), &WEATHER);
        assert!(fast.measured);
        assert!((fast.days - model_days(80, &WEATHER) / 2.0).abs() < 0.1, "{}", fast.days);
        // Not enough of the charge gone: the model, however long it has been.
        assert!(!estimate(97, 30 * day, Some((0, 100)), &WEATHER).measured);
    }
}
