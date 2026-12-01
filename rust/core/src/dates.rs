//! Calendar dates as days since 1970-01-01, for the iCal parser and the `time`
//! module. Proleptic Gregorian, no time zones: callers pass local dates.

/// Days since 1970-01-01 (H. Hinnant, "chrono-Compatible Low-Level Date
/// Algorithms").
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}

pub fn civil_from_days(days: i64) -> Civil {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    Civil { year: yoe + era * 400 + i64::from(month <= 2), month, day }
}

pub fn month_length(year: i64, month: i64) -> i64 {
    let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)
}

/// 0 = Sunday.
pub fn weekday_of(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// The years `time` accepts: wide enough for any calendar, small enough that
/// day counts and seconds never overflow.
const YEARS: core::ops::RangeInclusive<i64> = 1..=9999;

/// "YYYY-MM-DD" (anything after the day, such as "T09:00", is ignored) to days
/// since 1970-01-01; `None` if it is not a real date.
pub fn parse_date(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let number = |range: core::ops::Range<usize>| -> Option<i64> {
        let part = text.get(range)?;
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    if !YEARS.contains(&year) || !(1..=12).contains(&month) || day < 1 || day > month_length(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// "YYYY-MM-DD", optionally followed by "THH:MM" or "THH:MM:SS", to seconds since
/// 1970-01-01 00:00 (local time in, local time out); `None` if it is not valid.
pub fn parse_date_time(text: &str) -> Option<i64> {
    let days = parse_date(text)?;
    let rest = &text[10..];
    if rest.is_empty() {
        return Some(days * 86_400);
    }
    let clock = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let mut parts = clock.split(':');
    let mut field = |max: i64| -> Option<i64> {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse::<i64>().ok().filter(|v| *v <= max)
    };
    let (hour, minute) = (field(23)?, field(59)?);
    let second = if clock.len() > 5 { field(59)? } else { 0 };
    if parts.next().is_some() {
        return None;
    }
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Days since 1970-01-01 to "YYYY-MM-DD"; `None` outside years 1 to 9999.
pub fn format_date(days: i64) -> Option<String> {
    let c = civil_from_days(days);
    YEARS.contains(&c.year).then(|| format!("{:04}-{:02}-{:02}", c.year, c.month, c.day))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert_eq!(parse_date("2026-11-28T09:00"), Some(20_785));
        assert_eq!(weekday_of(20_785), 6); // a Saturday
        assert_eq!(format_date(20_785).as_deref(), Some("2026-11-28"));
        assert_eq!(parse_date("2024-02-29").and_then(format_date).as_deref(), Some("2024-02-29"));
        for bad in ["2023-02-29", "2026-13-01", "2026-00-10", "2026-1-01", "+026-01-01", "0000-01-01", "", "2026-01-3"]
        {
            assert_eq!(parse_date(bad), None, "{bad}");
        }
        assert_eq!(format_date(i64::MAX / 4), None);
        assert_eq!(parse_date_time("1970-01-02"), Some(86_400));
        assert_eq!(parse_date_time("1970-01-01T01:02"), Some(3720));
        assert_eq!(parse_date_time("1970-01-01 01:02:03"), Some(3723));
        for bad in
            ["1970-01-01T24:00", "1970-01-01T1:00", "1970-01-01T01:60", "1970-01-01X01:00", "1970-01-01T01:02:03:04"]
        {
            assert_eq!(parse_date_time(bad), None, "{bad}");
        }
    }
}
