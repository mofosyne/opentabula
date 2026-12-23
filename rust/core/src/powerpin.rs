//! A pin that says whether USB power is there, on a board that has one. Today's boards do not
//! (docs/CONTEXT.md); a divider from USB's 5 V to GPIO8 (100 kΩ, and 150 kΩ to ground) has been
//! drafted as a request to Seeed. A board gives no revision number to read, so the pin is
//! asked: pulled low and let go, then pulled high and let go. A bare pin stays where it was
//! left for a moment; resistors take it to their level at once.
//!
//! Anything else that holds the pin reads as a divider too, and a capacitor on it as a bare
//! pin. Only the logic is here.

/// GPIO8 (D9): not connected on the v1.2 schematic, and able to wake the chip.
pub const PIN: i32 = 8;

/// What the pin read just after it was let go, `true` for high.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub after_low: bool,
    pub after_high: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerPin {
    /// The board has no such pin, or its readings disagree: look at the USB data lines instead.
    Absent,
    Power,
    NoPower,
}

/// Judges several readings: they must all agree, as one may be disturbed by an interrupt.
pub fn judge(readings: &[Reading]) -> PowerPin {
    let all =
        |low, high| !readings.is_empty() && readings.iter().all(|r| *r == Reading { after_low: low, after_high: high });
    if all(true, true) {
        PowerPin::Power
    } else if all(false, false) {
        PowerPin::NoPower
    } else {
        PowerPin::Absent
    }
}

impl PowerPin {
    /// Whether there is USB power, on a board whose pin can say so.
    pub fn power(self) -> Option<bool> {
        match self {
            PowerPin::Absent => None,
            PowerPin::Power => Some(true),
            PowerPin::NoPower => Some(false),
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            PowerPin::Absent => "none on this board, USB data lines used",
            PowerPin::Power => "USB power",
            PowerPin::NoPower => "no USB power",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(after_low: bool, after_high: bool) -> Reading {
        Reading { after_low, after_high }
    }

    #[test]
    fn a_bare_pin_is_absent() {
        assert_eq!(judge(&[r(false, true); 3]), PowerPin::Absent);
        assert_eq!(judge(&[r(false, true); 3]).power(), None);
    }

    #[test]
    fn resistors_decide_both_ways() {
        assert_eq!(judge(&[r(true, true); 3]).power(), Some(true));
        assert_eq!(judge(&[r(false, false); 3]).power(), Some(false));
    }

    #[test]
    fn doubt_falls_back_to_the_data_lines() {
        assert_eq!(judge(&[r(true, true), r(false, true), r(true, true)]), PowerPin::Absent);
        assert_eq!(judge(&[r(true, false); 3]), PowerPin::Absent);
        assert_eq!(judge(&[]), PowerPin::Absent);
    }
}
