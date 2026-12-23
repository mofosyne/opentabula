//! What the USB data lines say about the power on the USB port, from four digital readings of
//! D+ and D− taken while the port is not used for data (the firmware's `usbprobe`). The board
//! has no signal for USB power (docs/sleep.md), so this tries to tell a charger from nothing:
//!
//! - A BC 1.2 dedicated charging port shorts D+ to D− through at most 200 Ω (BC 1.2; Microchip,
//!   "Battery Charging with USB"). Driving D+ moves D−.
//! - Apple-style chargers hold D+ and D− at fixed voltages, such as 2.7 V and 2.0 V, through
//!   resistor dividers (TI TPS2514 datasheet). A line that reads high against a pull-down is
//!   driven by something.
//! - A computer or hub pulls both lines down through 15 kΩ. Against the chip's own pull-ups
//!   (about 45 kΩ, ESP32-S3 datasheet) that is about 0.8 to 1.2 V, near the logic threshold,
//!   so a reading of "pulled down" is only a hint. A computer is seen surely anyway, by its
//!   USB frames.
//! - With nothing on the lines, they follow the chip's pulls.
//!
//! Unverified on the board: the readings each kind of charger gives. Only the logic is here.

/// The four readings, `true` for high. `pulled_down`: D+ and D− each with a pull-down;
/// `pulled_up`: each with a pull-up; `dm_with_dp_high`: D− with a pull-down while D+ is driven
/// high; `dm_with_dp_low`: D− with a pull-up while D+ is driven low.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lines {
    pub pulled_down: (bool, bool),
    pub pulled_up: (bool, bool),
    pub dm_with_dp_high: bool,
    pub dm_with_dp_low: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// D− follows D+: a BC 1.2 charger.
    Shorted,
    /// A line is held high against a pull-down: a charger that drives the lines.
    Driven,
    /// Both lines low against pull-ups: a computer or hub, or a charger that holds them low.
    PulledDown,
    /// The lines follow the chip's pulls: nothing on them (battery alone, a cable without data
    /// wires, or a charger that leaves them open).
    Open,
    /// None of these.
    Unclear,
}

impl Lines {
    /// A short code for a log line: "d01 u11 h1 l0" (D+ then D− in the first two).
    pub fn code(&self) -> String {
        let bit = |b: bool| if b { '1' } else { '0' };
        format!(
            "d{}{} u{}{} h{} l{}",
            bit(self.pulled_down.0),
            bit(self.pulled_down.1),
            bit(self.pulled_up.0),
            bit(self.pulled_up.1),
            bit(self.dm_with_dp_high),
            bit(self.dm_with_dp_low)
        )
    }

    pub fn verdict(&self) -> Verdict {
        if self.dm_with_dp_high && !self.dm_with_dp_low {
            Verdict::Shorted
        } else if self.pulled_down.0 || self.pulled_down.1 {
            Verdict::Driven
        } else if !self.pulled_up.0 && !self.pulled_up.1 {
            Verdict::PulledDown
        } else if self.pulled_up == (true, true) && !self.dm_with_dp_high && self.dm_with_dp_low {
            Verdict::Open
        } else {
            Verdict::Unclear
        }
    }
}

impl Verdict {
    /// Whether this says a charger, as far as the lines can.
    pub fn charger(self) -> bool {
        matches!(self, Verdict::Shorted | Verdict::Driven)
    }

    pub fn describe(self) -> &'static str {
        match self {
            Verdict::Shorted => "D+ and D- shorted: a BC 1.2 charger",
            Verdict::Driven => "a line held high: a charger that drives D+/D- (Apple-style)",
            Verdict::PulledDown => {
                "both lines pulled down: a computer or hub, or a charger holding them low (a hint only)"
            }
            Verdict::Open => "nothing on D+/D-: battery alone, a cable without data, or a charger leaving them open",
            Verdict::Unclear => "unclear",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: Lines =
        Lines { pulled_down: (false, false), pulled_up: (true, true), dm_with_dp_high: false, dm_with_dp_low: true };

    #[test]
    fn tells_the_kinds_apart() {
        assert_eq!(OPEN.verdict(), Verdict::Open);
        // A short: D− follows D+ both ways; the pulls on both lines meet in the middle or agree.
        let short = Lines { dm_with_dp_high: true, dm_with_dp_low: false, ..OPEN };
        assert_eq!(short.verdict(), Verdict::Shorted);
        // Apple-style: D+ at 2.7 V reads high against a pull-down; D− at 2.0 V may not.
        let apple = Lines { pulled_down: (true, false), ..OPEN };
        assert_eq!(apple.verdict(), Verdict::Driven);
        let host = Lines { pulled_up: (false, false), dm_with_dp_low: false, ..OPEN };
        assert_eq!(host.verdict(), Verdict::PulledDown);
        let odd = Lines { pulled_up: (true, false), ..OPEN };
        assert_eq!(odd.verdict(), Verdict::Unclear);
        assert!(short.verdict().charger() && apple.verdict().charger());
        assert!(!host.verdict().charger() && !OPEN.verdict().charger());
    }

    #[test]
    fn codes_for_the_log() {
        assert_eq!(OPEN.code(), "d00 u11 h0 l1");
        assert_eq!(Lines { pulled_down: (true, false), dm_with_dp_high: true, ..OPEN }.code(), "d10 u11 h1 l1");
    }
}
