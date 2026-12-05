//! What to fetch and how often, from what the screen reads: the forecast and the calendar are
//! fetched on their schedules only while something drawn uses them. Pure.

const DAY: i64 = 86_400;

/// The forecast's interval while the screen shows weather: seconds.
pub const FORECAST_EVERY: i64 = 30 * 60;
/// With no weather shown, the forecast is still asked once a day, at this local time: it is
/// where the device gets its time zone, and clocks that change for summer have by then.
const ZONE_AT: i64 = 3 * 3600 + 30 * 60;
const CALENDAR_DEFAULT: i64 = 30 * 60;
const MIN_MINUTES: i64 = 15;
const MAX_MINUTES: i64 = 24 * 60;
/// Data this old is out of date, or older where it is fetched seldom.
const STALE_AT_LEAST: i64 = 2 * 3600;

/// The built-in data the screen read when it was last drawn. Until it has been drawn,
/// everything counts as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uses {
    pub weather: bool,
    pub calendar: bool,
    /// The `sensors` or `room` slot: a new reading may then change the screen.
    pub sensors: bool,
}

impl Default for Uses {
    fn default() -> Self {
        Uses { weather: true, calendar: true, sensors: true }
    }
}

impl Uses {
    /// From the names of the slots a drawing asked for.
    pub fn from_read<'a>(names: impl IntoIterator<Item = &'a str>) -> Uses {
        let mut uses = Uses { weather: false, calendar: false, sensors: false };
        for name in names {
            uses.weather |= name == "weather";
            uses.calendar |= name == "cal";
            uses.sensors |= name == "sensors" || name == "room";
        }
        uses
    }
}

/// Seconds from a good forecast to the next. `local`: the local time, if known.
pub fn forecast_wait(uses: Uses, local: Option<i64>) -> i64 {
    match local {
        _ if uses.weather => FORECAST_EVERY,
        Some(now) => match (ZONE_AT - now.rem_euclid(DAY)).rem_euclid(DAY) {
            // Just asked, at about that time: tomorrow.
            soon if soon < 3600 => soon + DAY,
            wait => wait,
        },
        None => DAY,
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
        assert_eq!(Uses::from_read(["cal", "page"]), Uses { weather: false, calendar: true, sensors: false });
        assert_eq!(Uses::from_read(["weather"]), Uses { weather: true, calendar: false, sensors: false });
        assert_eq!(Uses::from_read([]), Uses { weather: false, calendar: false, sensors: false });
        assert!(Uses::from_read(["room"]).sensors && Uses::from_read(["sensors"]).sensors);
        assert_eq!(Uses::default(), Uses { weather: true, calendar: true, sensors: true });
    }

    #[test]
    fn asks_the_forecast_daily_when_no_weather_is_shown() {
        let shown = Uses::default();
        let hidden = Uses::from_read(["cal"]);
        assert_eq!(forecast_wait(shown, Some(12 * H)), FORECAST_EVERY);
        assert_eq!(forecast_wait(hidden, Some(12 * H)), 15 * H + 1800);
        assert_eq!(forecast_wait(hidden, Some(DAY + H)), 2 * H + 1800);
        // At 03:30, or a little before: the next day's.
        assert_eq!(forecast_wait(hidden, Some(3 * H + 1800)), DAY);
        assert_eq!(forecast_wait(hidden, Some(3 * H)), DAY + 1800);
        assert_eq!(forecast_wait(hidden, None), DAY);
    }

    #[test]
    fn calendar_interval() {
        assert_eq!((calendar_every(""), calendar_every("1440"), calendar_every("5")), (1800, DAY, 1800));
        assert_eq!((parse_minutes("15"), parse_minutes("14"), parse_minutes("1441")), (Some(15), None, None));
        assert_eq!((stale_after(1800), stale_after(DAY)), (2 * H, 2 * DAY));
    }
}
