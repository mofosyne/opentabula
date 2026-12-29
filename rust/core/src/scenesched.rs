//! The scene schedule: which saved scene to show from when, by weekday and time of day.
//!
//! Written as rules joined by ";", each "DAYS HH:MM SCENE": DAYS are digits 1 (Monday) to 7
//! (Sunday), SCENE is 1 to 5. "12345 07:00 2; 1234567 09:00 1" shows scene 2 at 7 on
//! working days and scene 1 from 9 every day. A scene stays until the next rule; a button
//! press holds until then too. Times are local seconds since 1970.

use crate::dates::weekday_of;

pub const MAX_RULES: usize = 8;
const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rule {
    /// Bit 0 is Monday.
    days: u8,
    minute: u16,
    /// 0 to 4.
    slot: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schedule {
    rules: Vec<Rule>,
}

fn parse_rule(text: &str) -> Option<Rule> {
    let mut words = text.split_whitespace();
    let (days, time, scene) = (words.next()?, words.next()?, words.next()?);
    if words.next().is_some() {
        return None;
    }
    let mut mask = 0u8;
    for c in days.chars() {
        let day = c.to_digit(10).filter(|d| (1..=7).contains(d))?;
        mask |= 1 << (day - 1);
    }
    let (hour, minute) = time.split_once(':')?;
    let digits = |s: &str, most: u16| {
        (s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<u16>().ok())
            .flatten()
            .filter(|&n| n <= most)
    };
    let scene = scene.parse::<u8>().ok().filter(|n| (1..=5).contains(n))?;
    Some(Rule { days: mask, minute: digits(hour, 23)? * 60 + digits(minute, 59)?, slot: scene - 1 })
}

impl Rule {
    /// When it applies on the day `day` (days since 1970), if it does.
    fn on(&self, day: i64) -> Option<i64> {
        let from_monday = (weekday_of(day) + 6) % 7;
        (self.days >> from_monday & 1 == 1).then(|| day * DAY + i64::from(self.minute) * 60)
    }
}

impl Schedule {
    /// `None` when a rule does not read or there are too many; empty text is no rules.
    pub fn parse(text: &str) -> Option<Schedule> {
        let parts = text.split(';').map(str::trim).filter(|p| !p.is_empty());
        let rules = parts.map(parse_rule).collect::<Option<Vec<_>>>()?;
        (rules.len() <= MAX_RULES).then_some(Schedule { rules })
    }

    /// The rules as [`Schedule::parse`] reads them.
    pub fn text(&self) -> String {
        let one = |r: &Rule| {
            let days: String = (0..7).filter(|d| r.days >> d & 1 == 1).map(|d| char::from(b'1' + d)).collect();
            format!("{days} {:02}:{:02} {}", r.minute / 60, r.minute % 60, r.slot + 1)
        };
        self.rules.iter().map(one).collect::<Vec<_>>().join("; ")
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// The latest rule at or before `now`: when it applied, and its scene (0 to 4). Of rules
    /// for the same minute, the last written wins.
    pub fn last(&self, now: i64) -> Option<(i64, usize)> {
        let today = now.div_euclid(DAY);
        (today - 7..=today)
            .flat_map(|day| self.rules.iter().filter_map(move |r| r.on(day).map(|at| (at, usize::from(r.slot)))))
            .filter(|&(at, _)| at <= now)
            .max_by_key(|&(at, _)| at)
    }

    /// Seconds from `now` to the next rule.
    pub fn next_in(&self, now: i64) -> Option<i64> {
        let today = now.div_euclid(DAY);
        (today..=today + 7)
            .flat_map(|day| self.rules.iter().filter_map(move |r| r.on(day)))
            .filter(|&at| at > now)
            .min()
            .map(|at| at - now)
    }
}

/// The screen the device goes back to after its buttons were used: the one the schedule has put
/// up, else the first. `held` says which slots hold a scene; the first always does.
pub fn home(schedule: &Schedule, now: Option<i64>, held: &[bool]) -> usize {
    let scheduled = now.and_then(|now| schedule.last(now)).map(|(_, slot)| slot);
    scheduled.filter(|&slot| held.get(slot) == Some(&true)).unwrap_or(0)
}

/// The saved screens as the buttons go through them, the first in the middle: with five, slots
/// 3 4 0 1 2. Bottom goes right, top goes left, and past either end it goes round.
pub fn row(held: &[bool]) -> Vec<usize> {
    let mut saved: Vec<usize> = (0..held.len()).filter(|&i| i == 0 || held[i]).collect();
    let before = saved.len().saturating_sub(1) / 2;
    saved.rotate_right(before);
    saved
}

/// Minutes after a button press until the first screen is back: "never" (0), "10" (also when
/// not set) or "60".
pub fn home_after(text: &str) -> Option<u64> {
    match text {
        "" | "10" => Some(10),
        "60" => Some(60),
        "never" => Some(0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::days_from_civil;

    /// Local seconds on a day of December 2026; the 7th is a Monday.
    fn at(day: i64, hour: i64, minute: i64) -> i64 {
        days_from_civil(2026, 12, day) * DAY + hour * 3600 + minute * 60
    }

    #[test]
    fn rules_apply_by_weekday_and_time() {
        let s = Schedule::parse("12345 07:00 2; 1234567 9:00 1").unwrap();
        assert_eq!(s.text(), "12345 07:00 2; 1234567 09:00 1");
        assert_eq!(s.last(at(7, 7, 0)), Some((at(7, 7, 0), 1)));
        assert_eq!(s.last(at(7, 8, 59)), Some((at(7, 7, 0), 1)));
        assert_eq!(s.last(at(7, 9, 0)), Some((at(7, 9, 0), 0)));
        // Saturday morning: still Friday's 9 o'clock.
        assert_eq!(s.last(at(12, 8, 0)), Some((at(11, 9, 0), 0)));
        assert_eq!(s.next_in(at(7, 6, 0)), Some(3600));
        assert_eq!(s.next_in(at(11, 9, 0)), Some(DAY));
    }

    #[test]
    fn home_is_the_first_screen_or_the_scheduled_one() {
        let s = Schedule::parse("1234567 07:00 3; 1234567 09:00 1").unwrap();
        let held = [true, true, true, false, false];
        assert_eq!(home(&s, Some(at(7, 8, 0)), &held), 2);
        assert_eq!(home(&s, Some(at(7, 9, 0)), &held), 0);
        assert_eq!(home(&s, None, &held), 0);
        assert_eq!(home(&s, Some(at(7, 8, 0)), &held[..2]), 0); // removed since
        assert_eq!(home(&Schedule::default(), Some(at(7, 8, 0)), &held), 0);
    }

    #[test]
    fn the_first_screen_is_in_the_middle_of_the_row() {
        assert_eq!(row(&[true; 5]), [3, 4, 0, 1, 2]);
        assert_eq!(row(&[true, true, true, false, false]), [2, 0, 1]);
        assert_eq!(row(&[true, false, true, true, true]), [4, 0, 2, 3]);
        assert_eq!(row(&[false; 5]), [0]);
    }

    #[test]
    fn a_weekly_rule_is_found_across_the_week_and_bad_text_is_refused() {
        let s = Schedule::parse("3 12:00 4").unwrap();
        assert_eq!(s.last(at(9, 11, 59)), Some((at(2, 12, 0), 3)));
        assert_eq!(s.next_in(at(9, 12, 0)), Some(7 * DAY));
        assert_eq!(Schedule::parse(" ; "), Some(Schedule::default()));
        assert_eq!(Schedule::default().last(at(7, 0, 0)), None);
        for bad in
            ["8 07:00 1", "1 24:00 1", "1 07:60 1", "1 07:00 6", "1 07:00", "1 07:00 1 x", &"1 07:00 1;".repeat(9)]
        {
            assert_eq!(Schedule::parse(bad), None, "{bad}");
        }
    }
}
