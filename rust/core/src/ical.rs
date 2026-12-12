//! Reads an iCalendar (RFC 5545) file piece by piece, so its size does not
//! matter, and keeps the events of the coming days for the "cal" slot, with which
//! days are busy for a year ahead and short titles for the weeks around today (for
//! month and year views).
//!
//! Repeats: DAILY, WEEKLY, MONTHLY and YEARLY with INTERVAL, COUNT, UNTIL, BYDAY,
//! BYMONTHDAY, BYMONTH, WKST and a single BYSETPOS, plus EXDATE and occurrences
//! that were moved or cancelled. Anything else is counted as skipped, not guessed.
//!
//! Times are shown in the device's own time zone. A time given in another zone is
//! converted with that zone's definition (VTIMEZONE) from the same file.

use std::mem;

use crate::slots::Value;

/// Longer lines are cut.
pub const MAX_LINE: usize = 1024;
/// Events and repeating series near the window.
pub const MAX_KEPT: usize = 300;
pub const MAX_LISTED: usize = 20;

const DAY: i64 = 86400;
/// Days either side, for time zones.
const SLACK: i64 = 2;
/// Days: the longest repeating event followed.
const LOOK_BACK: i64 = 31;
/// Days stepped through to count a COUNT rule.
const MAX_WALK: i64 = 80000;
const MAX_ZONES: usize = 20;
const MAX_OBSERVANCES: usize = 64;
const MAX_EXCEPTIONS: usize = 100;
const MAX_DEPTH: usize = 8;
const MAX_TITLE: usize = 120;
const MAX_ID: usize = 200;
const MAX_FOUND: usize = 400;
/// Days before today kept for the views: the first of this month's grid is at most this far back.
pub const BACK: i64 = 37;
/// Days after today whose events are counted (`busy`).
pub const BUSY_DAYS: i64 = 366;
/// Days after today with titles (`days`): enough for this month's grid and two weeks on.
pub const TITLE_DAYS: i64 = 42;
/// Titles kept per day and in all, and their length in bytes.
const TITLES_PER_DAY: usize = 3;
const MAX_TITLES: usize = 96;
const TITLE_BYTES: usize = 24;

// ---------------------------------------------------------------- dates

use crate::dates::{civil_from_days, days_from_civil, month_length, weekday_of};

fn day_of(seconds: i64) -> i64 {
    seconds.div_euclid(DAY)
}

fn date_text(day: i64) -> String {
    let c = civil_from_days(day);
    format!("{:04}-{:02}-{:02}", c.year, c.month, c.day)
}

/// A title cut to `TITLE_BYTES`, on a character boundary.
fn short_title(title: &[u8]) -> String {
    let text = String::from_utf8_lossy(title);
    let mut end = text.len().min(TITLE_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_end().to_string()
}

fn time_text(seconds: i64) -> String {
    let s = seconds.rem_euclid(DAY);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

// ---------------------------------------------------------------- values

/// A date or date-time as written: in UTC, in a named zone, or floating.
#[derive(Clone, Default)]
struct When {
    /// A whole day.
    date: bool,
    utc: bool,
    day: i64,
    /// Into the day.
    seconds: i64,
    zone: Vec<u8>,
}

impl When {
    fn wall(&self) -> i64 {
        self.day * DAY + self.seconds
    }
}

fn digits(text: &[u8]) -> Option<i64> {
    text.iter().try_fold(0i64, |n, &b| b.is_ascii_digit().then(|| n * 10 + i64::from(b - b'0')))
}

/// "20261130" or "20261130T090000", with an optional Z.
fn parse_when(text: &[u8], zone: &[u8]) -> Option<When> {
    let field = |from: usize, n: usize| text.get(from..from + n).and_then(digits);
    let (year, month, day) = (field(0, 4)?, field(4, 2)?, field(6, 2)?);
    if year < 1 || !(1..=12).contains(&month) || day < 1 || day > month_length(year, month) {
        return None;
    }
    let mut when = When { day: days_from_civil(year, month, day), ..When::default() };
    if text.len() == 8 {
        when.date = true;
        return Some(when);
    }
    if !matches!(text.len(), 15 | 16) || text[8] != b'T' {
        return None;
    }
    let (hour, minute, second) = (field(9, 2)?, field(11, 2)?, field(13, 2)?);
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    if text.len() == 16 {
        if text[15] != b'Z' {
            return None;
        }
        when.utc = true;
    } else {
        when.zone = zone.to_vec();
    }
    when.seconds = hour * 3600 + minute * 60 + second;
    Some(when)
}

/// "+1100", "-0330" or with seconds.
fn parse_offset(text: &[u8]) -> Option<i64> {
    if !matches!(text.len(), 5 | 7) || !matches!(text[0], b'+' | b'-') {
        return None;
    }
    let hours = digits(&text[1..3])?;
    let minutes = digits(&text[3..5])?;
    let seconds = if text.len() == 7 { digits(&text[5..7])? } else { 0 };
    if hours > 23 || minutes > 59 {
        return None;
    }
    let sign = if text[0] == b'-' { -1 } else { 1 };
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// "P1D", "PT1H30M", "P2W". `None` when unreadable or negative.
fn parse_duration(text: &[u8]) -> Option<i64> {
    let text = text.strip_prefix(b"+").unwrap_or(text);
    let rest = text.strip_prefix(b"P")?;
    let mut total = 0i64;
    let mut number: Option<i64> = None;
    for &c in rest {
        if c.is_ascii_digit() {
            let n = number.unwrap_or(0) * 10 + i64::from(c - b'0');
            if n > 10_000_000 {
                return None;
            }
            number = Some(n);
            continue;
        }
        if c == b'T' && number.is_none() {
            continue;
        }
        let unit = match c {
            b'W' => 7 * DAY,
            b'D' => DAY,
            b'H' => 3600,
            b'M' => 60,
            b'S' => 1,
            _ => return None,
        };
        total = total.saturating_add(number.take()?.saturating_mul(unit));
    }
    number.is_none().then_some(total)
}

fn split(text: &[u8], at: u8) -> impl Iterator<Item = &[u8]> {
    text.split(move |&b| b == at)
}

// ---------------------------------------------------------------- repeats

#[derive(Clone, Copy, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

struct Weekday {
    /// 0 = every one; negative counts from the end of the month.
    nth: i64,
    day: i64,
}

struct Rule {
    every: Every,
    interval: i64,
    /// 0 = no limit.
    count: i64,
    until: Option<When>,
    weekdays: Vec<Weekday>,
    month_days: Vec<i64>,
    months: Vec<i64>,
    week_start: i64,
}

fn weekday_named(name: &[u8]) -> Option<i64> {
    [b"SU", b"MO", b"TU", b"WE", b"TH", b"FR", b"SA"].iter().position(|&n| n == name).map(|i| i as i64)
}

fn integer(text: &[u8], low: i64, high: i64) -> Option<i64> {
    if text.len() > 9 {
        return None;
    }
    let n: i64 = std::str::from_utf8(text).ok()?.trim_start().parse().ok()?;
    (low..=high).contains(&n).then_some(n)
}

/// `None` for any rule this reader would not follow exactly.
fn parse_rule(text: &[u8]) -> Option<Rule> {
    let text = text.to_ascii_uppercase();
    let mut every = None;
    let mut set_position = None;
    let mut rule = Rule {
        every: Every::Day,
        interval: 1,
        count: 0,
        until: None,
        weekdays: Vec::new(),
        month_days: Vec::new(),
        months: Vec::new(),
        week_start: 1, // Monday
    };
    for part in split(&text, b';').filter(|p| !p.is_empty()) {
        let equals = part.iter().position(|&b| b == b'=')?;
        let (key, value) = (&part[..equals], &part[equals + 1..]);
        match key {
            b"FREQ" => {
                every = Some(match value {
                    b"DAILY" => Every::Day,
                    b"WEEKLY" => Every::Week,
                    b"MONTHLY" => Every::Month,
                    b"YEARLY" => Every::Year,
                    _ => return None,
                })
            }
            b"INTERVAL" => rule.interval = integer(value, 1, 1000)?,
            b"COUNT" => rule.count = integer(value, 1, 100_000)?,
            b"UNTIL" => rule.until = Some(parse_when(value, b"")?),
            b"WKST" => rule.week_start = weekday_named(value)?,
            b"BYDAY" => {
                for item in split(value, b',') {
                    if item.len() < 2 || rule.weekdays.len() >= 60 {
                        return None;
                    }
                    let (nth, name) = item.split_at(item.len() - 2);
                    let day = weekday_named(name)?;
                    let nth = nth.strip_prefix(b"+").unwrap_or(nth);
                    let nth = if nth.is_empty() { 0 } else { integer(nth, -5, 5).filter(|&n| n != 0)? };
                    rule.weekdays.push(Weekday { nth, day });
                }
            }
            b"BYMONTHDAY" | b"BYMONTH" => {
                let (list, low, high) =
                    if key == b"BYMONTH" { (&mut rule.months, 1, 12) } else { (&mut rule.month_days, -31, 31) };
                for item in split(value, b',') {
                    if list.len() >= 40 {
                        return None;
                    }
                    list.push(integer(item, low, high).filter(|&n| n != 0)?);
                }
            }
            b"BYSETPOS" => set_position = Some(integer(value, -5, 5).filter(|&n| n != 0)?),
            _ => return None,
        }
    }
    rule.every = every?;
    let by_month = rule.every == Every::Month || (rule.every == Every::Year && !rule.months.is_empty());
    if let Some(position) = set_position {
        // "The second Tuesday", written the long way. It counts within the
        // period, so a yearly rule must name one month.
        if !by_month
            || (rule.every == Every::Year && rule.months.len() != 1)
            || rule.weekdays.len() != 1
            || rule.weekdays[0].nth != 0
            || !rule.month_days.is_empty()
        {
            return None;
        }
        rule.weekdays[0].nth = position;
    }
    if !by_month && rule.weekdays.iter().any(|w| w.nth != 0) {
        return None;
    }
    if rule.every == Every::Week && !rule.month_days.is_empty() {
        return None;
    }
    if rule.every == Every::Year && rule.months.is_empty() && (!rule.weekdays.is_empty() || !rule.month_days.is_empty())
    {
        return None;
    }
    Some(rule)
}

/// Whether a series starting on `start` has an occurrence on `day` (>= start).
fn occurs_on(rule: &Rule, start: i64, day: i64) -> bool {
    let (first, c) = (civil_from_days(start), civil_from_days(day));
    if !rule.months.is_empty() && !rule.months.contains(&c.month) {
        return false;
    }
    let weekday = weekday_of(day);
    let no_day_parts = rule.weekdays.is_empty() && rule.month_days.is_empty();
    match rule.every {
        Every::Day => {
            if (day - start) % rule.interval != 0 {
                return false;
            }
        }
        Every::Week => {
            let week = |d: i64| d - (weekday_of(d) - rule.week_start + 7) % 7;
            if (week(day) - week(start)) / 7 % rule.interval != 0 {
                return false;
            }
            if rule.weekdays.is_empty() {
                return weekday == weekday_of(start);
            }
        }
        Every::Month => {
            if ((c.year - first.year) * 12 + c.month - first.month) % rule.interval != 0 {
                return false;
            }
            if no_day_parts {
                return c.day == first.day;
            }
        }
        Every::Year => {
            if (c.year - first.year) % rule.interval != 0 {
                return false;
            }
            if rule.months.is_empty() && c.month != first.month {
                return false;
            }
            if no_day_parts {
                return c.day == first.day;
            }
        }
    }
    let length = month_length(c.year, c.month);
    let by_date =
        rule.month_days.is_empty() || rule.month_days.iter().any(|&n| c.day == if n > 0 { n } else { length + n + 1 });
    let by_weekday = rule.weekdays.is_empty()
        || rule.weekdays.iter().any(|w| {
            weekday == w.day
                && (w.nth == 0
                    || if w.nth > 0 { (c.day - 1) / 7 + 1 == w.nth } else { (length - c.day) / 7 + 1 == -w.nth })
        });
    by_date && by_weekday
}

// ---------------------------------------------------------------- time zones

/// One "STANDARD" or "DAYLIGHT" part: from `start` (wall time) the offset is `to`.
#[derive(Clone, Default)]
struct Observance {
    start: When,
    from: i64,
    to: i64,
    rule: Vec<u8>,
}

#[derive(Default)]
struct Zone {
    name: Vec<u8>,
    observances: Vec<Observance>,
}

fn offset_in(zone: &Zone, wall: i64) -> i64 {
    // The latest onset at or before `wall`, and its offset.
    let mut latest: Option<(i64, i64)> = None;
    let mut consider = |onset: i64, to: i64| {
        if onset <= wall && latest.is_none_or(|(best, _)| onset > best) {
            latest = Some((onset, to));
        }
    };
    let mut earliest: Option<&Observance> = None;
    for o in &zone.observances {
        if earliest.is_none_or(|e| o.start.wall() < e.start.wall()) {
            earliest = Some(o);
        }
        consider(o.start.wall(), o.to);
        let Some(rule) = parse_rule(&o.rule).filter(|r| r.every == Every::Year) else { continue };
        let year = civil_from_days(day_of(wall)).year;
        let month = rule.months.first().copied().unwrap_or_else(|| civil_from_days(o.start.day).month);
        for y in (year - 1..=year).filter(|&y| y >= 1) {
            let first = days_from_civil(y, month, 1);
            for day in first..first + month_length(y, month) {
                if day < o.start.day || !occurs_on(&rule, o.start.day, day) {
                    continue;
                }
                if rule.until.as_ref().is_some_and(|u| day > u.day) {
                    continue;
                }
                consider(day * DAY + o.start.seconds, o.to);
            }
        }
    }
    latest.map(|(_, to)| to).or_else(|| earliest.map(|e| e.from)).unwrap_or(0)
}

// ---------------------------------------------------------------- events

#[derive(Default)]
struct Event {
    start: Option<When>,
    end: Option<When>,
    /// RECURRENCE-ID: the occurrence this stands for.
    replaces: Option<When>,
    duration: Option<i64>,
    title: Vec<u8>,
    id: Vec<u8>,
    rule: Vec<u8>,
    exceptions: Vec<When>,
    cancelled: bool,
    unsupported: bool,
}

struct Found {
    /// Local time.
    start: i64,
    end: i64,
    all_day: bool,
    title: Vec<u8>,
}

fn cut(bytes: &[u8], max: usize) -> Vec<u8> {
    bytes[..bytes.len().min(max)].to_vec()
}

/// Text values escape commas, semicolons and line breaks. Cut at a character
/// boundary.
fn text_value(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bytes = raw.iter().copied();
    while let Some(mut c) = bytes.next() {
        if c == b'\\' {
            if let Some(next) = bytes.next() {
                c = if next == b'n' || next == b'N' { b' ' } else { next };
            }
        }
        out.push(if c < 0x20 { b' ' } else { c });
    }
    if out.len() > MAX_TITLE {
        let mut end = MAX_TITLE;
        while end > 0 && out[end] & 0xC0 == 0x80 {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

#[derive(Clone, Debug)]
pub struct CalendarWindow {
    /// Seconds since 1970.
    pub now_utc: i64,
    /// Of the device's time zone, now.
    pub utc_offset: i64,
    /// Its name, such as "Australia/Melbourne".
    pub zone: String,
    /// Today and the days after it.
    pub days: i64,
}

pub struct CalendarReader {
    window: CalendarWindow,
    /// Local time.
    now: i64,
    today: i64,

    line: Vec<u8>,
    at_line_start: bool,

    /// Component names, outermost first.
    open: Vec<Vec<u8>>,
    too_deep: usize,
    began: bool,
    ended: bool,
    trailing: bool,

    event: Event,
    events: Vec<Event>,
    /// Series id and the occurrence replaced.
    replaced: Vec<(Vec<u8>, When)>,
    zones: Vec<Zone>,
    zone: Zone,
    observance: Observance,
    extra_onsets: Vec<When>,
    observance_ok: bool,
    observance_started: bool,
    skipped: i64,
    incomplete: bool,
    /// Events on each day from `today - BACK`, set in `finish`.
    busy: Vec<u8>,
}

impl CalendarReader {
    pub fn new(window: CalendarWindow) -> Self {
        let now = window.now_utc + window.utc_offset;
        CalendarReader {
            window,
            now,
            today: day_of(now),
            line: Vec::new(),
            at_line_start: false,
            open: Vec::new(),
            too_deep: 0,
            began: false,
            ended: false,
            trailing: false,
            event: Event::default(),
            events: Vec::new(),
            replaced: Vec::new(),
            zones: Vec::new(),
            zone: Zone::default(),
            observance: Observance::default(),
            extra_onsets: Vec::new(),
            observance_ok: false,
            observance_started: false,
            skipped: 0,
            incomplete: false,
            busy: Vec::new(),
        }
    }

    pub fn feed(&mut self, data: &[u8]) {
        for &c in data {
            match c {
                b'\r' => continue,
                b'\n' => {
                    self.at_line_start = true;
                    continue;
                }
                _ => {}
            }
            if self.at_line_start {
                self.at_line_start = false;
                if c == b' ' || c == b'\t' {
                    continue; // a folded line carries on
                }
                self.read_line();
            }
            if self.line.len() < MAX_LINE {
                self.line.push(c);
            }
        }
    }

    fn near(&self, day: i64) -> bool {
        day >= self.today - BACK - LOOK_BACK && day <= self.today + self.horizon() + SLACK
    }

    /// Days after today that matter: the listed ones or the counted ones.
    fn horizon(&self) -> i64 {
        self.window.days.max(BUSY_DAYS)
    }

    fn zone_named(&self, name: &[u8]) -> Option<&Zone> {
        self.zones.iter().find(|z| z.name == name && !z.observances.is_empty())
    }

    fn local_from_utc(&self, utc: i64) -> i64 {
        let Some(here) = self.zone_named(self.window.zone.as_bytes()) else {
            return utc + self.window.utc_offset;
        };
        let guess = offset_in(here, utc + self.window.utc_offset);
        utc + offset_in(here, utc + guess)
    }

    /// The device's local time for `w`; `None` when its zone is unknown.
    fn to_local(&self, w: &When) -> Option<i64> {
        Some(if w.date {
            w.day * DAY
        } else if w.utc {
            self.local_from_utc(w.wall())
        } else if w.zone.is_empty() || w.zone == self.window.zone.as_bytes() {
            w.wall()
        } else {
            let zone = self.zone_named(&w.zone)?;
            self.local_from_utc(w.wall() - offset_in(zone, w.wall()))
        })
    }

    // ------------------------------------------------ reading

    fn read_line(&mut self) {
        let mut line = mem::take(&mut self.line);
        self.read(&line);
        line.clear();
        self.line = line; // keep its capacity
    }

    fn read(&mut self, text: &[u8]) {
        let Some(mut i) = text.iter().position(|&b| b == b';' || b == b':') else { return };
        let name = text[..i].to_ascii_uppercase();
        let mut zone_id = Vec::new();
        let mut range = false;
        while text.get(i) == Some(&b';') {
            i += 1;
            let Some(equals) = text[i..].iter().position(|&b| b == b'=').map(|at| at + i) else { return };
            let key = text[i..equals].to_ascii_uppercase();
            let mut value = Vec::new();
            i = equals + 1;
            while i < text.len() && text[i] != b';' && text[i] != b':' {
                if text[i] == b'"' {
                    let Some(quote) = text[i + 1..].iter().position(|&b| b == b'"').map(|at| at + i + 1) else {
                        return;
                    };
                    value.extend_from_slice(&text[i + 1..quote]);
                    i = quote + 1;
                } else {
                    value.push(text[i]);
                    i += 1;
                }
            }
            if key == b"RANGE" {
                range = !value.is_empty();
            }
            if key == b"TZID" {
                zone_id = value;
            }
        }
        if text.get(i) != Some(&b':') {
            return;
        }
        let value = &text[i + 1..];

        match name.as_slice() {
            b"BEGIN" => return self.begin(value.to_ascii_uppercase()),
            b"END" => return self.end(&value.to_ascii_uppercase()),
            _ => {}
        }
        if self.too_deep > 0 {
            return;
        }
        let Some(component) = self.open.last() else { return };
        let in_zone = self.open.len() >= 2 && self.open[self.open.len() - 2] == b"VTIMEZONE";
        match component.as_slice() {
            b"VEVENT" if self.open.len() == 2 => self.event_property(&name, value, &zone_id, range),
            b"VTIMEZONE" => {
                if name == b"TZID" {
                    self.zone.name = cut(value, MAX_ID);
                }
            }
            b"STANDARD" | b"DAYLIGHT" if in_zone => self.observance_property(&name, value),
            _ => {}
        }
    }

    fn event_property(&mut self, name: &[u8], value: &[u8], zone: &[u8], range: bool) {
        match name {
            b"DTSTART" => self.event.start = parse_when(value, zone),
            b"DTEND" => self.event.end = parse_when(value, zone),
            b"DURATION" => self.event.duration = parse_duration(value),
            b"SUMMARY" => self.event.title = text_value(value),
            b"UID" => self.event.id = cut(value, MAX_ID),
            b"RRULE" => {
                if !self.event.rule.is_empty() {
                    self.event.unsupported = true;
                }
                self.event.rule = value.to_vec();
            }
            b"EXDATE" => {
                for item in split(value, b',') {
                    let Some(when) = parse_when(item, zone).filter(|w| self.near(w.day)) else { continue };
                    if self.event.exceptions.len() < MAX_EXCEPTIONS {
                        self.event.exceptions.push(when);
                    } else {
                        self.event.unsupported = true;
                    }
                }
            }
            b"RECURRENCE-ID" => {
                self.event.replaces = parse_when(value, zone);
                if range || self.event.replaces.is_none() {
                    self.event.unsupported = true;
                }
            }
            b"RDATE" | b"EXRULE" => self.event.unsupported = true,
            b"STATUS" => self.event.cancelled = value.eq_ignore_ascii_case(b"CANCELLED"),
            _ => {}
        }
    }

    fn observance_property(&mut self, name: &[u8], value: &[u8]) {
        match name {
            b"DTSTART" => {
                let start = parse_when(value, b"");
                self.observance_started = start.is_some();
                self.observance.start = start.unwrap_or_default();
            }
            b"TZOFFSETFROM" => {
                if let Some(offset) = parse_offset(value) {
                    self.observance.from = offset;
                }
            }
            b"TZOFFSETTO" => {
                let offset = parse_offset(value);
                self.observance_ok = offset.is_some();
                if let Some(offset) = offset {
                    self.observance.to = offset;
                }
            }
            b"RRULE" => self.observance.rule = cut(value, MAX_ID),
            b"RDATE" => {
                for item in split(value, b',') {
                    if let Some(when) = parse_when(item, b"") {
                        if self.extra_onsets.len() < MAX_OBSERVANCES {
                            self.extra_onsets.push(when);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn begin(&mut self, component: Vec<u8>) {
        if self.ended {
            self.trailing = true;
        }
        if self.too_deep > 0 || self.open.len() >= MAX_DEPTH {
            self.too_deep += 1;
            return;
        }
        if self.open.is_empty() {
            if component != b"VCALENDAR" {
                return;
            }
            self.began = true;
        }
        match component.as_slice() {
            b"VEVENT" if self.open.len() == 1 => self.event = Event::default(),
            b"VTIMEZONE" => self.zone = Zone::default(),
            b"STANDARD" | b"DAYLIGHT" => {
                self.observance = Observance::default();
                self.observance_ok = false;
                self.observance_started = false;
                self.extra_onsets.clear();
            }
            _ => {}
        }
        self.open.push(component);
    }

    /// A zone keeps its newest parts when there are too many.
    fn add_observance(&mut self, o: Observance) {
        let list = &mut self.zone.observances;
        if list.len() < MAX_OBSERVANCES {
            list.push(o);
            return;
        }
        if let Some(oldest) = list.iter_mut().min_by_key(|a| a.start.wall()) {
            if oldest.start.wall() < o.start.wall() {
                *oldest = o;
            }
        }
    }

    fn end(&mut self, component: &[u8]) {
        if self.too_deep > 0 {
            self.too_deep -= 1;
            return;
        }
        if self.open.last().map(Vec::as_slice) != Some(component) {
            return; // finish() then fails
        }
        self.open.pop();
        match component {
            b"VEVENT" if self.open.len() == 1 => self.keep(),
            b"STANDARD" | b"DAYLIGHT" => {
                if !self.observance_ok || !self.observance_started {
                    return;
                }
                let base = self.observance.clone();
                let extra = mem::take(&mut self.extra_onsets);
                self.add_observance(base.clone());
                for start in extra {
                    self.add_observance(Observance { start, from: base.from, to: base.to, rule: Vec::new() });
                }
            }
            b"VTIMEZONE" => {
                if self.zones.len() < MAX_ZONES {
                    let zone = mem::take(&mut self.zone);
                    self.zones.push(zone);
                }
            }
            b"VCALENDAR" if self.open.is_empty() => self.ended = true,
            _ => {}
        }
    }

    /// Drops, as early as possible, what cannot appear in the window.
    fn keep(&mut self) {
        let mut event = mem::take(&mut self.event);
        if let Some(replaces) = event.replaces.as_ref().filter(|r| self.near(r.day)) {
            if self.replaced.len() < MAX_KEPT {
                self.replaced.push((event.id.clone(), replaces.clone()));
            } else {
                self.incomplete = true;
            }
        }
        if event.cancelled {
            return;
        }
        let Some(start) = &event.start else {
            self.skipped += 1;
            return;
        };
        // In days.
        let span = match (&event.end, event.duration) {
            (Some(end), _) => (end.day - start.day).max(0),
            (None, Some(duration)) if duration > 0 => (duration / DAY + 1).min(100_000),
            _ => 0,
        };
        if start.day > self.today + self.horizon() + SLACK {
            return;
        }
        let repeats = !event.rule.is_empty() && event.replaces.is_none();
        if !repeats {
            if start.day + span < self.today - BACK - SLACK {
                return;
            }
        } else {
            let Some(rule) = parse_rule(&event.rule) else {
                self.skipped += 1;
                return;
            };
            if span > LOOK_BACK {
                event.unsupported = true;
            }
            if rule.until.is_some_and(|until| until.day + span.min(LOOK_BACK) < self.today - BACK - SLACK) {
                return;
            }
        }
        if event.unsupported {
            self.skipped += 1;
            return;
        }
        if self.events.len() < MAX_KEPT {
            self.events.push(event);
            return;
        }
        // Full: a single event nearer today takes the place of the farthest one ahead.
        let day = start.day;
        let farthest = self
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| e.rule.is_empty() && e.start.as_ref().is_some_and(|s| s.day > day))
            .max_by_key(|(_, e)| e.start.as_ref().map_or(0, |s| s.day))
            .map(|(i, e)| (i, e.start.as_ref().map_or(0, |s| s.day)));
        let dropped = match farthest {
            Some((i, far)) if !repeats => {
                self.events[i] = event;
                far
            }
            _ => day,
        };
        // Only a loss in the listed days is shown as incomplete; further on, a day is just less busy.
        if dropped <= self.today + self.window.days + SLACK {
            self.incomplete = true;
        }
    }

    // ------------------------------------------------ choosing

    fn add(&mut self, found: &mut Vec<Found>, start: i64, length: i64, all_day: bool, title: &[u8]) {
        let end = start + length;
        let first = self.today - BACK;
        // Counted on each day it covers, from `first` to a year ahead.
        let last_day = if end > start { day_of(end - 1) } else { day_of(start) };
        let from_day = day_of(start).max(first);
        let to_day = last_day.min(self.today + BUSY_DAYS);
        for day in from_day..=to_day {
            if let Some(count) = self.busy.get_mut((day - first) as usize) {
                *count = count.saturating_add(1);
            }
        }
        // Kept with its title near today: for the agenda and the month views.
        let over = if length > 0 { end } else { start + 1 };
        let titles_end = (self.today + self.window.days.max(TITLE_DAYS)) * DAY;
        if over <= first * DAY || start >= titles_end {
            return;
        }
        if found.len() < MAX_FOUND {
            let title = if title.is_empty() { b"(no title)" } else { title };
            found.push(Found { start, end, all_day, title: title.to_vec() });
        } else {
            self.incomplete = true;
        }
    }

    /// How long the event lasts, in seconds, starting at `start`.
    fn length_of(&self, e: &Event, all_day: bool, start: i64) -> Option<i64> {
        let mut length = match &e.end {
            Some(end) => self.to_local(end)? - start,
            None => e.duration.unwrap_or(if all_day { DAY } else { 0 }),
        };
        if all_day && length <= 0 {
            length = DAY;
        }
        Some(length.max(0))
    }

    fn excluded(&self, e: &Event, occurrence: &When, local: i64) -> bool {
        let matches = |x: &When| {
            if x.date || occurrence.date {
                x.day == occurrence.day
            } else {
                self.to_local(x) == Some(local)
            }
        };
        e.exceptions.iter().any(matches) || self.replaced.iter().any(|(id, when)| *id == e.id && matches(when))
    }

    fn expand(&mut self, e: &Event, found: &mut Vec<Found>) {
        let Some(first) = &e.start else { return };
        let start_and_length =
            self.to_local(first).and_then(|start| Some((start, self.length_of(e, first.date, start)?)));
        let Some((start, length)) = start_and_length else {
            self.skipped += 1;
            return;
        };
        if e.rule.is_empty() || e.replaces.is_some() {
            self.add(found, start, length, first.date, &e.title);
            return;
        }
        let Some(rule) = parse_rule(&e.rule) else { return }; // counted in keep()
        let mut until = None;
        if let Some(w) = rule.until.as_ref().filter(|u| !u.date) {
            let mut w = w.clone();
            if !w.utc {
                w.zone = first.zone.clone();
            }
            let Some(local) = self.to_local(&w) else {
                self.skipped += 1;
                return;
            };
            until = Some(local);
        }
        let until_date = rule.until.as_ref().filter(|u| u.date).map(|u| u.day);
        let last = self.today + self.horizon() + SLACK;
        let span = (length / DAY + 1).min(LOOK_BACK);
        let earliest = self.today - BACK - SLACK - span;
        // Counting has to start at the beginning; otherwise only the window matters.
        let from = if rule.count > 0 { first.day } else { first.day.max(earliest) };
        if last - from > MAX_WALK {
            self.skipped += 1;
            return;
        }
        let mut number = 0;
        for day in from..=last {
            if day != first.day && !occurs_on(&rule, first.day, day) {
                continue;
            }
            if rule.count > 0 {
                number += 1;
                if number > rule.count {
                    break;
                }
            }
            if until_date.is_some_and(|until| day > until) {
                break;
            }
            if day < earliest {
                continue;
            }
            let occurrence = When { day, ..first.clone() };
            // Same zone as the start, which converted.
            let Some(local) = self.to_local(&occurrence) else { return };
            if until.is_some_and(|until| local > until) {
                break;
            }
            if !self.excluded(e, &occurrence, local) {
                self.add(found, local, length, first.date, &e.title);
            }
        }
    }

    /// `None` unless the text was one whole calendar. The slot:
    ///
    /// * `today`, `tomorrow`: "YYYY-MM-DD"
    /// * `events`: list, in order: `date`, `title`, `all_day`, and where they
    ///   apply `start` and `end` ("HH:MM", on `date`) and `until` (last date)
    /// * `more`: events beyond `MAX_LISTED`
    /// * `skipped`: events or series that could not be read
    /// * `incomplete`: true when there were too many to keep
    /// * `first`: "YYYY-MM-DD", `BACK` days before today: day 0 of `busy` and `days`
    /// * `busy`: one digit a day from `first` to `BUSY_DAYS` after today, the events
    ///   on it (9 for nine or more)
    /// * `days`: titles from `first` to `TITLE_DAYS` after today, at most three a day:
    ///   `d` (days from `first`), `s` (the title, cut short) and `t` ("HH:MM", if it
    ///   starts that day at a time)
    pub fn finish(mut self) -> Option<Value> {
        self.read_line();
        if !self.began || !self.ended || self.trailing {
            return None;
        }
        // "Now" depends on the zone file, which may have come after the events.
        self.now = self.local_from_utc(self.window.now_utc);
        self.today = day_of(self.now);

        self.busy = vec![0; (BACK + BUSY_DAYS + 1) as usize];
        let mut found = Vec::new();
        let events = mem::take(&mut self.events);
        for event in &events {
            self.expand(event, &mut found);
        }
        let today = self.today;
        let shown_on = |f: &Found| day_of(f.start).max(today);
        found.sort_by(|a, b| {
            (shown_on(a), !a.all_day, a.start, &a.title, a.end).cmp(&(
                shown_on(b),
                !b.all_day,
                b.start,
                &b.title,
                b.end,
            ))
        });

        // The month views: up to three titles a day, from `today - BACK`, in time order. An
        // event over several days has its title on each.
        let first = today - BACK;
        let titles_end = today + self.window.days.max(TITLE_DAYS);
        let mut on_days: Vec<(i64, &Found)> = Vec::new();
        for f in &found {
            let last = if f.end > f.start { day_of(f.end - 1) } else { day_of(f.start) };
            for day in day_of(f.start).max(first)..=last.min(titles_end - 1) {
                on_days.push((day, f));
            }
        }
        // All-day ones first, then by the time on that day (one that began earlier counts as midnight).
        let at = |day: i64, f: &Found| if f.all_day { -1 } else { (f.start - day * DAY).max(0) };
        on_days.sort_by(|(da, a), (db, b)| (*da, at(*da, a), &a.title).cmp(&(*db, at(*db, b), &b.title)));
        let mut days = Vec::new();
        let mut per_day = (i64::MIN, 0);
        for (day, f) in on_days {
            per_day = if per_day.0 == day { (day, per_day.1 + 1) } else { (day, 1) };
            if per_day.1 > TITLES_PER_DAY || days.len() >= MAX_TITLES {
                continue;
            }
            let mut item = Value::map();
            item.set("d", day - first).set("s", short_title(&f.title));
            if !f.all_day && day_of(f.start) == day {
                item.set("t", time_text(f.start));
            }
            days.push(item);
        }
        let busy: String = self.busy.iter().map(|&n| char::from(b'0' + n.min(9))).collect();

        // The agenda: from now, in the listed days.
        let from_now = |f: &&Found| {
            let from = if f.all_day { today * DAY } else { self.now };
            let over = if f.end > f.start { f.end } else { f.start + 1 };
            over > from && f.start < (today + self.window.days) * DAY
        };
        let coming: Vec<&Found> = found.iter().filter(from_now).collect();
        let mut list = Vec::new();
        for f in coming.iter().take(MAX_LISTED) {
            let date = shown_on(f);
            let last = if f.end > f.start { day_of(f.end - 1) } else { day_of(f.start) };
            let mut item = Value::map();
            item.set("date", date_text(date))
                .set("title", String::from_utf8_lossy(&f.title).into_owned())
                .set("all_day", f.all_day);
            if !f.all_day {
                if day_of(f.start) == date {
                    item.set("start", time_text(f.start));
                }
                if last == date && f.end > f.start {
                    item.set("end", time_text(f.end));
                }
            }
            if last > date {
                item.set("until", date_text(last));
            }
            list.push(item);
        }
        let more = coming.len() - list.len();
        let mut slot = Value::map();
        slot.set("today", date_text(today))
            .set("tomorrow", date_text(today + 1))
            .set("events", list)
            .set("first", date_text(first))
            .set("busy", busy)
            .set("days", days)
            .set("more", more as i64)
            .set("skipped", self.skipped)
            .set("incomplete", self.incomplete);
        Some(slot)
    }
}
