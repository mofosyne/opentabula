//! Saving the battery: the hours without Wi-Fi the owner chooses, and what to do as the
//! charge runs out. Pure: the host reads the clock and the voltage.

use crate::sleep::DUE_SLACK;

const DAY: i64 = 86_400;

/// Hours in which a sleeping device does not use Wi-Fi on its own, as minutes after local
/// midnight. A button still does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet {
    start: u16,
    end: u16,
}

impl Quiet {
    /// "23:00-06:00"; the end may be earlier in the day than the start.
    pub fn parse(text: &str) -> Option<Quiet> {
        let time = |t: &str| {
            let (h, m) = t.split_once(':')?;
            let number = |s: &str| {
                let plain = !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit());
                plain.then(|| s.parse::<u16>().ok()).flatten()
            };
            let (h, m) = (number(h)?, number(m)?);
            (h < 24 && m < 60).then_some(h * 60 + m)
        };
        let (start, end) = text.split_once('-')?;
        let (start, end) = (time(start)?, time(end)?);
        (start != end).then_some(Quiet { start, end })
    }

    pub fn text(self) -> String {
        format!("{:02}:{:02}-{:02}:{:02}", self.start / 60, self.start % 60, self.end / 60, self.end % 60)
    }

    /// Their length in seconds.
    pub fn seconds(self) -> i64 {
        (i64::from(self.end) - i64::from(self.start)).rem_euclid(24 * 60) * 60
    }

    /// Seconds until the quiet hours end, at local time `now`; 0 outside them.
    pub fn left(self, now: i64) -> i64 {
        let second = now.rem_euclid(DAY);
        let (start, end) = (i64::from(self.start) * 60, i64::from(self.end) * 60);
        let inside = if start < end { (start..end).contains(&second) } else { second >= start || second < end };
        if inside {
            (end - second).rem_euclid(DAY)
        } else {
            0
        }
    }

    /// When something due in `due_in` seconds may use Wi-Fi: then, or at the end of the quiet
    /// hours it would fall in.
    pub fn defer(self, due_in: i64, now: i64) -> i64 {
        let due_in = due_in.max(0);
        due_in + self.left(now + due_in)
    }

    /// Whether Wi-Fi is to wait now. The last moments do not count: a wake timed for the end
    /// may come a little early.
    pub fn holds(self, now: i64) -> bool {
        self.left(now) > DUE_SLACK
    }
}

/// How the battery stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charge {
    #[default]
    Fine,
    /// The screen says so.
    Low,
    /// The screen asks to be charged, and the device stops using Wi-Fi.
    Empty,
}

impl Charge {
    pub fn name(self) -> &'static str {
        match self {
            Charge::Fine => "fine",
            Charge::Low => "low",
            Charge::Empty => "empty",
        }
    }
}

/// A board's battery, and what the device draws from it. The host gives the figures: they
/// differ from board to board and cell to cell.
#[derive(Clone, Copy, Debug)]
pub struct Battery {
    /// Volts, read while awake, and the charge left in percent: rising, from 0 at
    /// `empty_volts` (where the device stops, not where the cell is flat) to 100.
    pub curve: &'static [(f32, i32)],
    pub low_volts: f32,
    pub empty_volts: f32,
    pub capacity_mah: f64,
    /// Drawn while awake and while asleep.
    pub awake_ma: f64,
    pub asleep_ma: f64,
    /// Seconds awake for a redraw, a fetch and a sensor reading.
    pub redraw_s: f64,
    pub fetch_s: f64,
    pub sensor_s: f64,
}

/// A state is left only this far above where it was entered.
const RECOVER_VOLTS: f32 = 0.08;
/// Readings in a row at or below [`Battery::empty_volts`] before the device gives up: one dip while
/// something draws hard is not an empty battery.
pub const EMPTY_READINGS: u8 = 2;
/// Readings closer together than this count as one.
pub const EMPTY_APART: i64 = 60;
/// How often an empty device looks whether it has been charged.
pub const EMPTY_CHECK: i64 = 3600;

impl Battery {
    /// The charge left, in percent, from volts read while awake: between the points of the curve,
    /// a straight line. A reading while charging is high.
    pub fn percent(&self, volts: f32) -> i32 {
        let curve = self.curve;
        let (first, last) = (curve[0], curve[curve.len() - 1]);
        if volts <= first.0 {
            return first.1;
        }
        if volts >= last.0 {
            return last.1;
        }
        let i = curve.iter().position(|&(v, _)| v > volts).unwrap_or(curve.len() - 1);
        let ((v0, p0), (v1, p1)) = (curve[i - 1], curve[i]);
        (p0 as f32 + (volts - v0) / (v1 - v0) * (p1 - p0) as f32).round() as i32
    }

    /// The volts for a charge in percent: [`Battery::percent`] turned round, for the emulator.
    pub fn volts(&self, percent: i32) -> f32 {
        let curve = self.curve;
        let p = percent.clamp(0, 100);
        let i = curve.iter().position(|&(_, q)| q >= p).unwrap_or(curve.len() - 1).max(1);
        let ((v0, p0), (v1, p1)) = (curve[i - 1], curve[i]);
        v0 + (p - p0) as f32 / (p1 - p0) as f32 * (v1 - v0)
    }
}

/// The charge as judged over readings; carried across sleep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChargeWatch {
    pub charge: Charge,
    pub empty_readings: u8,
    /// When the last of them was counted, on a clock that runs through sleep.
    pub counted_at: i64,
}

impl ChargeWatch {
    /// Takes a reading. `powered`: on USB or mains, where an empty battery is no concern.
    /// A missing reading changes nothing. `now`: seconds on that clock.
    pub fn observe(&mut self, battery: &Battery, volts: Option<f32>, powered: bool, now: i64) -> Charge {
        if powered {
            *self = ChargeWatch::default();
            return self.charge;
        }
        let Some(v) = volts else { return self.charge };
        if v > battery.empty_volts {
            self.empty_readings = 0;
        } else if self.empty_readings == 0 || now - self.counted_at >= EMPTY_APART {
            self.empty_readings = self.empty_readings.saturating_add(1);
            self.counted_at = now;
        }
        self.charge = if self.empty_readings >= EMPTY_READINGS
            || (self.charge == Charge::Empty && v < battery.empty_volts + RECOVER_VOLTS)
        {
            Charge::Empty
        } else if v <= battery.low_volts || (self.charge != Charge::Fine && v < battery.low_volts + RECOVER_VOLTS) {
            Charge::Low
        } else {
            Charge::Fine
        };
        self.charge
    }
}

/// The kit's battery, for tests.
#[cfg(test)]
pub(crate) const CELL: Battery = Battery {
    curve: &[
        (3.40, 0),
        (3.46, 5),
        (3.55, 13),
        (3.60, 20),
        (3.70, 38),
        (3.80, 47),
        (3.90, 68),
        (4.00, 80),
        (4.09, 95),
        (4.15, 100),
    ],
    low_volts: 3.55,
    empty_volts: 3.40,
    capacity_mah: 2000.0,
    awake_ma: 60.0,
    asleep_ma: 0.2,
    redraw_s: 3.3,
    fetch_s: 10.0,
    sensor_s: 1.0,
};

#[cfg(test)]
mod tests {
    #[test]
    fn percent_follows_the_curve() {
        assert_eq!(CELL.percent(3.0), 0);
        assert_eq!(CELL.percent(3.40), 0);
        assert_eq!(CELL.percent(3.80), 47);
        assert_eq!(CELL.percent(3.65), 29);
        assert_eq!(CELL.percent(4.05), 88);
        assert_eq!(CELL.percent(4.15), 100);
        assert_eq!(CELL.percent(4.30), 100);
        let mut last = -1;
        for mv in 3200..4300 {
            let p = CELL.percent(mv as f32 / 1000.0);
            assert!(p >= last, "{mv} mV");
            last = p;
        }
        for p in [0, 5, 10, 33, 50, 87, 100] {
            assert_eq!(CELL.percent(CELL.volts(p)), p, "{p} %");
        }
    }

    use super::*;

    const H: i64 = 3600;

    #[test]
    fn quiet_hours_cross_midnight() {
        let night = Quiet::parse("23:00-6:30").unwrap();
        assert_eq!(night.text(), "23:00-06:30");
        assert_eq!(night.seconds(), 7 * H + 1800);
        assert_eq!(night.left(23 * H), 7 * H + 1800);
        assert_eq!(night.left(DAY + 5 * H), H + 1800);
        assert_eq!((night.left(6 * H + 1800), night.left(12 * H), night.left(23 * H - 1)), (0, 0, 0));
        // Due inside the hours waits for their end; due before or after does not.
        assert_eq!(night.defer(1800, 23 * H), 7 * H + 1800);
        assert_eq!(night.defer(1800, 22 * H + 2400), 1200 + 7 * H + 1800);
        assert_eq!(night.defer(600, 22 * H), 600);
        assert_eq!(night.defer(-50, 12 * H), 0);
        assert!(night.holds(2 * H) && !night.holds(6 * H + 1800 - 5));
        let noon = Quiet::parse("12:00-13:00").unwrap();
        assert_eq!((noon.left(12 * H), noon.left(13 * H), noon.left(0)), (H, 0, 0));
        assert_eq!(noon.seconds(), H);
        for bad in ["", "23:00", "23-06", "24:00-06:00", "23:60-06:00", "07:00-07:00", "+1:00-06:00", "off"] {
            assert_eq!(Quiet::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn gives_up_only_on_repeated_low_readings() {
        let mut w = ChargeWatch::default();
        let mut now = 0;
        let mut see = |w: &mut ChargeWatch, v: Option<f32>, powered: bool| {
            now += EMPTY_APART;
            w.observe(&CELL, v, powered, now)
        };
        assert_eq!(see(&mut w, Some(3.9), false), Charge::Fine);
        assert_eq!(see(&mut w, Some(3.55), false), Charge::Low);
        assert_eq!(see(&mut w, Some(3.60), false), Charge::Low, "not yet recovered");
        assert_eq!(see(&mut w, Some(3.70), false), Charge::Fine);
        assert_eq!(see(&mut w, Some(3.30), false), Charge::Low, "one reading");
        assert_eq!(see(&mut w, Some(3.45), false), Charge::Low);
        assert_eq!(see(&mut w, Some(3.40), false), Charge::Low);
        assert_eq!(see(&mut w, None, false), Charge::Low);
        assert_eq!(see(&mut w, Some(3.39), false), Charge::Empty);
        assert_eq!(see(&mut w, Some(3.45), false), Charge::Empty, "not yet recovered");
        assert_eq!(see(&mut w, Some(3.49), false), Charge::Low);
        see(&mut w, Some(3.3), false);
        see(&mut w, Some(3.3), false);
        assert_eq!(see(&mut w, Some(3.3), true), Charge::Fine, "on power");
        // Readings a moment apart count once.
        let mut quick = ChargeWatch::default();
        for t in 0..EMPTY_APART {
            assert_eq!(quick.observe(&CELL, Some(3.3), false, 1000 + t), Charge::Low);
        }
        assert_eq!(quick.observe(&CELL, Some(3.3), false, 1000 + EMPTY_APART), Charge::Empty);
    }
}
