//! Screen changes that time alone brings, with nothing fetched: a new date, an event that has
//! ended, and the daily refresh a panel wants. A sleeping host wakes for them with the radio
//! off. All times are local, in seconds since 1970-01-01.

use crate::dates::{civil_from_days, parse_date};
use crate::slots::Value;

const DAY: i64 = 86_400;
/// The panel is refreshed at least this often, changed or not (the maker's advice for a panel
/// of this size, docs/boards/seeed-ee04/panel.md, "Partial refresh").
pub const REFRESH_AT_LEAST: i64 = DAY;
/// A wake lands this long after the moment it is for, so that the moment has passed.
const AFTER: i64 = 5;

fn date_text(day: i64) -> String {
    let c = civil_from_days(day);
    format!("{:04}-{:02}-{:02}", c.year, c.month, c.day)
}

/// "HH:MM" as seconds after midnight.
fn clock_seconds(text: &str) -> Option<i64> {
    let (h, m) = text.split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 3600 + m * 60)
}

fn text_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn without(v: &Value, keys: &[&str]) -> Value {
    match v {
        Value::Map(entries) => {
            Value::Map(entries.iter().filter(|(k, _)| !keys.contains(&k.as_str())).cloned().collect())
        }
        other => other.clone(),
    }
}

/// An event of the calendar slot as it stands at `now`, or `None` once it is over.
fn event_at(event: &Value, now: i64) -> Option<Value> {
    let today = now.div_euclid(DAY);
    let Some(date) = text_of(event, "date").and_then(parse_date) else { return Some(event.clone()) };
    let last = text_of(event, "until").and_then(parse_date).unwrap_or(date);
    if last < today {
        return None;
    }
    let mut event = event.clone();
    if date < today {
        // Still running: it moves to today, and its start is no longer today's.
        event = without(&event, &["start"]);
        event.set("date", date_text(today));
        if last == today {
            event = without(&event, &["until"]);
        }
    }
    if date.max(today) == today && last == today {
        let end = text_of(&event, "end").and_then(clock_seconds);
        if end.is_some_and(|end| end <= now.rem_euclid(DAY)) {
            return None;
        }
    }
    Some(event)
}

/// The calendar slot as it reads at `now`: events that have ended are gone, and after
/// midnight "today" and "tomorrow" move on, without fetching again. A slot without events is
/// returned as it is.
pub fn calendar_at(slot: &Value, now: i64) -> Value {
    let Some(Value::List(events)) = slot.get("events") else { return slot.clone() };
    let today = now.div_euclid(DAY);
    // A slot from a day still to come (a clock set back) is left alone.
    if text_of(slot, "today").and_then(parse_date).is_none_or(|fetched| fetched > today) {
        return slot.clone();
    }
    let left: Vec<Value> = events.iter().filter_map(|e| event_at(e, now)).collect();
    let mut out = slot.clone();
    out.set("today", date_text(today)).set("tomorrow", date_text(today + 1)).set("events", left);
    out
}

/// Seconds from `now` until time alone next changes the screen: midnight, or the end of one
/// of today's events in the calendar slot.
pub fn next_change(now: i64, calendar: Option<&Value>) -> i64 {
    let today = now.div_euclid(DAY);
    let mut next = (today + 1) * DAY;
    if let Some(slot) = calendar {
        let slot = calendar_at(slot, now);
        if let Some(Value::List(events)) = slot.get("events") {
            let today_text = date_text(today);
            for event in events {
                if text_of(event, "date") != Some(today_text.as_str()) || event.get("until").is_some() {
                    continue;
                }
                if let Some(end) = text_of(event, "end").and_then(clock_seconds) {
                    next = next.min(today * DAY + end);
                }
            }
        }
    }
    next - now + AFTER
}

/// Whether a panel refreshed `age` seconds ago is due its daily refresh.
pub fn refresh_due(age: i64) -> bool {
    age >= REFRESH_AT_LEAST
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::from_json;

    /// 2026-12-05 at the given time.
    fn at(h: i64, m: i64) -> i64 {
        parse_date("2026-12-05").unwrap() * DAY + h * 3600 + m * 60
    }

    fn slot() -> Value {
        from_json(
            r#"{"today":"2026-12-05","tomorrow":"2026-12-06","more":0,"events":[
            {"date":"2026-12-05","title":"holiday","all_day":true},
            {"date":"2026-12-05","title":"stand-up","all_day":false,"start":"09:00","end":"09:30"},
            {"date":"2026-12-05","title":"trip","all_day":false,"start":"20:00","until":"2026-12-07"},
            {"date":"2026-12-06","title":"lunch","all_day":false,"start":"12:00","end":"13:00"}]}"#,
        )
        .unwrap()
    }

    fn titles(slot: &Value) -> Vec<String> {
        let Some(Value::List(events)) = slot.get("events") else { panic!("no events") };
        events.iter().map(|e| text_of(e, "title").unwrap().to_string()).collect()
    }

    #[test]
    fn ended_events_leave_and_days_move_on() {
        assert_eq!(titles(&calendar_at(&slot(), at(9, 29))), ["holiday", "stand-up", "trip", "lunch"]);
        assert_eq!(titles(&calendar_at(&slot(), at(9, 30))), ["holiday", "trip", "lunch"]);
        let next_day = calendar_at(&slot(), at(24, 1));
        assert_eq!(titles(&next_day), ["trip", "lunch"]);
        assert_eq!(text_of(&next_day, "today"), Some("2026-12-06"));
        assert_eq!(text_of(&next_day, "tomorrow"), Some("2026-12-07"));
        let Some(Value::List(events)) = next_day.get("events") else { panic!() };
        assert_eq!((text_of(&events[0], "date"), text_of(&events[0], "start")), (Some("2026-12-06"), None));
        assert!(events[0].get("until").is_some());
        let last_day = calendar_at(&slot(), at(48, 0));
        let Some(Value::List(events)) = last_day.get("events") else { panic!() };
        assert_eq!(events.len(), 1);
        assert!(events[0].get("until").is_none());
        // A clock behind the fetch, or no events: untouched.
        assert_eq!(calendar_at(&slot(), at(-1, 0)), slot());
        let error = from_json(r#"{"error":"no answer"}"#).unwrap();
        assert_eq!(calendar_at(&error, at(1, 0)), error);
    }

    #[test]
    fn knows_when_time_next_changes_the_screen() {
        assert_eq!(next_change(at(8, 0), Some(&slot())), 90 * 60 + AFTER);
        // Nothing more ends today: midnight.
        assert_eq!(next_change(at(10, 0), Some(&slot())), 14 * 3600 + AFTER);
        assert_eq!(next_change(at(23, 59), None), 60 + AFTER);
        // Tomorrow, the lunch of the fetched slot.
        assert_eq!(next_change(at(24, 0), Some(&slot())), 13 * 3600 + AFTER);
        assert!(!refresh_due(REFRESH_AT_LEAST - 1) && refresh_due(REFRESH_AT_LEAST));
    }
}
