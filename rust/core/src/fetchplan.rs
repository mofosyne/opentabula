//! What to fetch and how often, from what the screen reads: the calendar is fetched on its
//! schedule only while something drawn uses it. (Sources, the forecast among them, keep
//! their own schedules: `schedule`.) Pure.

const CALENDAR_DEFAULT: i64 = 30 * 60;
const MIN_MINUTES: i64 = 15;
const MAX_MINUTES: i64 = 24 * 60;
/// Data this old is out of date, or older where it is fetched seldom.
const STALE_AT_LEAST: i64 = 2 * 3600;

/// The built-in data the screen read when it was last drawn. Until it has been drawn,
/// everything counts as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uses {
    pub calendar: bool,
    /// The `sensors` or `room` slot: a new reading may then change the screen.
    pub sensors: bool,
    /// The time of day (hours or minutes): the screen changes as the clock goes on.
    pub clock: bool,
}

impl Default for Uses {
    fn default() -> Self {
        Uses { calendar: true, sensors: true, clock: false }
    }
}

impl Uses {
    /// From the names of the slots a drawing asked for.
    pub fn from_read<'a>(names: impl IntoIterator<Item = &'a str>) -> Uses {
        let mut uses = Uses { calendar: false, sensors: false, clock: false };
        for name in names {
            uses.clock |= name == "@clock";
            uses.calendar |= name == "cal";
            uses.sensors |= name == "sensors" || name == "room";
        }
        uses
    }
}

/// Minutes between calendar fetches, if `text` names an allowed number of them.
pub fn parse_minutes(text: &str) -> Option<i64> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten().filter(|m| (MIN_MINUTES..=MAX_MINUTES).contains(m))
}

/// Seconds between calendar fetches, from the owner's setting ("" for the default).
pub fn calendar_every(setting: &str) -> i64 {
    parse_minutes(setting).map_or(CALENDAR_DEFAULT, |m| m * 60)
}

/// The age at which data fetched every `every` seconds is out of date.
pub fn stale_after(every: i64) -> i64 {
    STALE_AT_LEAST.max(2 * every)
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;

    #[test]
    fn fetches_what_the_screen_reads() {
        assert_eq!(Uses::from_read(["cal", "page"]), Uses { calendar: true, sensors: false, clock: false });
        assert_eq!(Uses::from_read(["weather", "@clock"]), Uses { calendar: false, sensors: false, clock: true });
        assert_eq!(Uses::from_read([]), Uses { calendar: false, sensors: false, clock: false });
        assert!(Uses::from_read(["room"]).sensors && Uses::from_read(["sensors"]).sensors);
        assert_eq!(Uses::default(), Uses { calendar: true, sensors: true, clock: false });
    }

    #[test]
    fn calendar_interval() {
        assert_eq!((calendar_every(""), calendar_every("1440"), calendar_every("5")), (1800, 86_400, 1800));
        assert_eq!((parse_minutes("15"), parse_minutes("14"), parse_minutes("1441")), (Some(15), None, None));
        assert_eq!((stale_after(1800), stale_after(86_400)), (2 * H, 2 * 86_400));
    }
}
