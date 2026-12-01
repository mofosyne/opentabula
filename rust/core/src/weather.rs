//! Open-Meteo forecast (<https://open-meteo.com>): request URL and parser.
//! Adapted from mofosyne/crosspoint-reader lib/FeedReader/Weather (MIT).

use crate::slots::Value;

pub fn open_meteo_url(latitude: f64, longitude: f64, days: u32) -> String {
    // Two decimals: about 1 km, so the exact position is not sent.
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={latitude:.2}&longitude={longitude:.2}\
         &current=temperature_2m,weather_code&hourly=temperature_2m\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max\
         &timezone=auto&forecast_days={days}"
    )
}

#[derive(Debug)]
pub struct Forecast {
    /// The "weather" slot.
    pub slot: Value,
    /// Offset of the location's time zone.
    pub utc_offset: i64,
    /// Its name; empty when the answer has none.
    pub zone: String,
}

// Not a general JSON parser: it finds the keys of this one flat answer.

/// The text between the brackets of `"key":[...]`; empty when absent.
fn array_of<'a>(json: &'a str, key: &str) -> &'a str {
    let needle = format!("\"{key}\":[");
    json.find(&needle)
        .map(|at| &json[at + needle.len()..])
        .and_then(|rest| rest.find(']').map(|end| &rest[..end]))
        .unwrap_or("")
}

fn items(list: &str) -> Vec<&str> {
    if list.is_empty() {
        return Vec::new();
    }
    // A quoted item loses its first and last character.
    list.split(',')
        .map(|item| if item.starts_with('"') { item.get(1..item.len() - 1).unwrap_or(item) } else { item })
        .collect()
}

/// The number at the start of `text`.
fn leading_number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let end = text.find(|c: char| !matches!(c, '0'..='9' | '+' | '-' | '.' | 'e' | 'E')).unwrap_or(text.len());
    (1..=end).rev().find_map(|n| text[..n].parse().ok())
}

fn number_of(json: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\":");
    json.find(&needle).and_then(|at| leading_number(&json[at + needle.len()..]))
}

/// The string under `key`, with "\/" unescaped; empty when absent.
fn text_of(json: &str, key: &str) -> String {
    let needle = format!("\"{key}\":\"");
    json.find(&needle)
        .map(|at| json[at + needle.len()..].chars().take_while(|&c| c != '"').filter(|&c| c != '\\').take(64).collect())
        .unwrap_or_default()
}

/// A numeric item, rounded; absent or "null" gives nil.
fn rounded(list: &[&str], i: usize) -> Value {
    match list.get(i).and_then(|item| leading_number(item)) {
        Some(v) if v.abs() < 1e6 => Value::Int(v.round() as i64),
        _ => Value::Nil,
    }
}

/// A numeric item to one decimal place; absent or "null" gives nil.
fn tenths(list: &[&str], i: usize) -> Value {
    match list.get(i).and_then(|item| leading_number(item)) {
        Some(v) if v.abs() < 1e6 => Value::Number((v * 10.0).round() / 10.0),
        _ => Value::Nil,
    }
}

/// `None` when the answer holds no daily forecast.
pub fn parse_open_meteo(json: &str, place: &str) -> Option<Forecast> {
    let daily = &json[json.find("\"daily\":{")?..];
    let dates = items(array_of(daily, "time"));
    if dates.is_empty() {
        return None;
    }
    let utc_offset = match number_of(json, "utc_offset_seconds") {
        Some(v) if v.abs() <= 18.0 * 3600.0 => v as i64,
        _ => 0,
    };

    let mut slot = Value::map();
    slot.set("place", place);

    if let Some(current) = json.find("\"current\":{").map(|at| &json[at..]) {
        if let Some(temperature) = number_of(current, "temperature_2m").filter(|t| t.abs() < 1e6) {
            let mut now = Value::map();
            now.set("temp", temperature.round() as i64);
            if let Some(code) = number_of(current, "weather_code") {
                now.set("code", code as i64);
            }
            slot.set("now", now);
        }
    }

    let list = |key| items(array_of(daily, key));
    let codes = list("weather_code");
    let maxes = list("temperature_2m_max");
    let mins = list("temperature_2m_min");
    let rain = list("precipitation_probability_max");
    let uv = list("uv_index_max");
    let (times, temperatures) = match json.find("\"hourly\":{").map(|at| &json[at..]) {
        Some(hourly) => (items(array_of(hourly, "time")), items(array_of(hourly, "temperature_2m"))),
        None => (Vec::new(), Vec::new()),
    };

    let mut days = Vec::new();
    for (i, date) in dates.iter().take(16).enumerate() {
        let mut day = Value::map();
        day.set("date", *date)
            .set("code", rounded(&codes, i))
            .set("max", rounded(&maxes, i))
            .set("min", rounded(&mins, i))
            .set("rain", rounded(&rain, i))
            .set("uv", rounded(&uv, i));
        // From the hourly list: `temps`, one per hour of the day by the hour in
        // its time (temps[1] is 00:00; nil where missing; on a daylight saving
        // day a repeated hour keeps its first value), and 08:00, 12:00, 16:00.
        let mut hours = vec![Value::Nil; 24];
        let mut filled = [false; 24];
        for (h, time) in times.iter().take(temperatures.len()).enumerate() {
            if time.len() < 13 || time.get(..10) != Some(*date) {
                continue;
            }
            let Some(hour) = time.get(11..13).and_then(leading_number).map(|hour| hour as i64) else { continue };
            if !(0..24).contains(&hour) {
                continue;
            }
            if !filled[hour as usize] {
                hours[hour as usize] = tenths(&temperatures, h);
                filled[hour as usize] = true;
            }
            let name = match hour {
                8 => "morning",
                12 => "midday",
                16 => "afternoon",
                _ => continue,
            };
            day.set(name, rounded(&temperatures, h));
        }
        day.set("temps", Value::List(hours));
        days.push(day);
    }
    slot.set("days", days);

    Some(Forecast { slot, utc_offset, zone: text_of(json, "timezone") })
}
