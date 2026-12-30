//! An OEM setup: the screens and settings someone prepared for whoever gets the device. It lies in
//! a part of flash a reset leaves alone, and "Reset to the setup by ..." starts from it.
//!
//! What it can hold is listed in [`Setup`]: there is no place in it for Wi-Fi, a calendar
//! address, secrets, passwords or allowed addresses. What was typed into the screens is left out
//! unless asked for ([`scrub`]).

use opentabula_core::json::{from_json, to_json};
use opentabula_core::scenesched::{self, Schedule};
use opentabula_core::settings::StatusBar;
use opentabula_core::sha256::sha256;
use opentabula_core::slots::Value;

use crate::manifest::{Kind, Manifest};
use crate::scene::{self, Manifests, MAX_SCENE_BYTES, SCENE_SLOTS};

const MAGIC: [u8; 8] = *b"OTOEM001";
/// Magic, length (4 bytes, little endian) and SHA-256, before the JSON.
pub const HEADER: usize = 8 + 4 + 32;
/// The longest JSON: five of the longest scenes, their quotes escaped, and the rest.
pub const MAX_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    /// Who made it, and a few words for whoever starts from it.
    pub by: String,
    pub message: String,
    /// The home screen first; an empty home screen is the built-in one.
    pub scenes: [String; SCENE_SLOTS],
    pub schedule: String,
    pub status_bar: String,
    pub home_after: String,
    pub sleep: String,
    pub quiet: String,
    pub sensors: String,
    pub room: bool,
    pub calendar_every: String,
    /// Latitude, longitude and the name shown.
    pub location: Option<(f64, f64, String)>,
}

impl Setup {
    /// As it is kept in flash.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Value::map();
        v.set("by", self.by.as_str())
            .set("message", self.message.as_str())
            .set("scenes", self.scenes.iter().map(|s| Value::from(s.as_str())).collect::<Vec<_>>())
            .set("schedule", self.schedule.as_str())
            .set("status_bar", self.status_bar.as_str())
            .set("home_after", self.home_after.as_str())
            .set("sleep", self.sleep.as_str())
            .set("quiet", self.quiet.as_str())
            .set("sensors", self.sensors.as_str())
            .set("room", self.room)
            .set("calendar_every", self.calendar_every.as_str());
        if let Some((latitude, longitude, place)) = &self.location {
            // As text: the number format of the JSON writer is for drawing.
            v.set("latitude", latitude.to_string())
                .set("longitude", longitude.to_string())
                .set("place", place.as_str());
        }
        let json = to_json(&v).into_bytes();
        let mut out = MAGIC.to_vec();
        out.extend((json.len() as u32).to_le_bytes());
        out.extend(sha256(&json));
        out.extend(json);
        out
    }

    /// The length of the JSON after this header; `None` if there is no setup.
    pub fn length(header: &[u8]) -> Option<usize> {
        let length = header.strip_prefix(&MAGIC)?.get(..4)?;
        let length = u32::from_le_bytes(length.try_into().ok()?) as usize;
        (1..=MAX_BYTES).contains(&length).then_some(length)
    }

    /// `None` for anything damaged. A value this firmware does not take is left at its default,
    /// so a setup of newer or older firmware still starts.
    pub fn from_bytes(bytes: &[u8]) -> Option<Setup> {
        let json = bytes.get(HEADER..HEADER + Setup::length(bytes)?)?;
        if sha256(json)[..] != bytes[12..HEADER] {
            return None;
        }
        let v = from_json(core::str::from_utf8(json).ok()?)?;
        let text = |key: &str, most: usize| {
            let text = v.get(key).and_then(Value::as_str).unwrap_or("");
            if text.len() <= most {
                text.to_string()
            } else {
                String::new()
            }
        };
        let degrees = |key: &str, limit: f64| text(key, 32).parse::<f64>().ok().filter(|d| d.abs() <= limit);
        let mut scenes: [String; SCENE_SLOTS] = Default::default();
        for (scene, saved) in scenes.iter_mut().zip(v.get("scenes").map(Value::items).unwrap_or(&[])) {
            let reads = |s: &&str| {
                s.len() <= MAX_SCENE_BYTES
                    && from_json(s).is_some_and(|v| scene::parse(&v).is_ok() && scene::parse_sources(&v).is_ok())
            };
            *scene = saved.as_str().filter(reads).unwrap_or("").to_string();
        }
        Some(Setup {
            by: text("by", 40),
            message: text("message", 160),
            scenes,
            schedule: Schedule::parse(&text("schedule", 400)).map(|s| s.text()).unwrap_or_default(),
            status_bar: Some(text("status_bar", 16)).filter(|s| StatusBar::parse(s).is_some()).unwrap_or_default(),
            home_after: Some(text("home_after", 16))
                .filter(|s| scenesched::home_after(s).is_some())
                .unwrap_or_default(),
            // Read with a default for what is not known, wherever they are used.
            sleep: text("sleep", 16),
            quiet: text("quiet", 32),
            sensors: text("sensors", 16),
            room: v.get("room") == Some(&Value::Bool(true)),
            calendar_every: text("calendar_every", 16),
            location: degrees("latitude", 90.0)
                .zip(degrees("longitude", 180.0))
                .map(|(latitude, longitude)| (latitude, longitude, text("place", 40))),
        })
    }
}

/// A saved scene as an OEM setup keeps it. Without `location`, a position typed into a source is
/// left out; without `details`, so is all else that was typed or says something of the person:
/// text and addresses, what a source was set to fetch, and choices that start as "Not set".
/// An error names what an OEM setup cannot hold.
pub fn scrub(text: &str, location: bool, details: bool, manifests: Manifests) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let value = from_json(text).ok_or("a screen does not read")?;
    let (mut sources, mut placed) = (scene::parse_sources(&value)?, scene::parse(&value)?);
    let scripts = sources.iter().map(|s| &s.script).chain(placed.iter().map(|p| &p.script));
    for script in scripts {
        if let Some((id, _)) = scene::package_script(script) {
            return Err(format!("a screen uses the package {id}, which an OEM setup cannot hold yet"));
        }
    }
    let clean = |script: &str, settings: &mut Value, source: bool| -> Result<(), String> {
        let manifest = Manifest::parse(&manifests(script).ok_or(format!("{script} is not on this device"))?)?;
        let Value::Map(entries) = settings else { return Ok(()) };
        entries.retain(|(key, _)| {
            if source && manifest.location && ["latitude", "longitude", "place"].contains(&key.as_str()) {
                return location;
            }
            match manifest.settings.iter().find(|s| s.key == *key).map(|s| &s.kind) {
                Some(Kind::Number { .. } | Kind::Bool { .. }) => true,
                Some(Kind::Choice { default, .. }) => details || !(source || default == "Not set"),
                Some(Kind::Text { .. } | Kind::Site { .. }) => details,
                // A scene holds no secrets, but never pass one on.
                Some(Kind::Secret | Kind::SecretText) | None => false,
            }
        });
        Ok(())
    };
    for s in &mut sources {
        clean(&s.script, &mut s.settings, true)?;
    }
    for p in &mut placed {
        clean(&p.script, &mut p.settings, false)?;
    }
    Ok(scene::format_scene(&sources, &placed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built_in(script: &str) -> Option<String> {
        let path = script.strip_prefix("../")?.replace(".lua", ".json");
        std::fs::read_to_string(format!("{}/../../layouts/{path}", env!("CARGO_MANIFEST_DIR"))).ok()
    }

    const SCENE: &str = r#"{"grid": [40, 24], "sources": [
        {"id": "forecast", "script": "../sources/open-meteo.lua", "every_minutes": 180,
         "settings": {"latitude": "-38.15", "longitude": "144.36", "place": "Geelong", "days": 5}},
        {"id": "fire", "script": "../sources/cfa-fire.lua", "settings": {"district": "Mallee"}},
        {"id": "bins", "script": "../sources/bin-days.lua", "settings": {"mode": "Type them in", "day": "Tuesday", "date_a": "2026-12-29"}},
        {"id": "news", "script": "../sources/feed.lua", "settings": {"url": "https://news.example.com"}}],
        "widgets": [
        {"script": "../widgets/hourly.lua", "at": [0, 0], "size": [10, 10], "inputs": {"weather": "forecast"},
         "settings": {"hours": 12, "title": "Our house"}},
        {"script": "../widgets/bins.lua", "at": [10, 0], "size": [10, 10], "settings": {"day": "Tuesday"}}]}"#;

    #[test]
    fn personal_details_stay_out_unless_asked_for() {
        let scrubbed = |location, details| scrub(SCENE, location, details, &built_in).unwrap();
        let (place, typed) =
            (["-38.15", "144.36", "Geelong"], ["Mallee", "Tuesday", "2026-12-29", "news.example.com", "Our house"]);
        for (location, details) in [(false, false), (true, false), (false, true), (true, true)] {
            let text = scrubbed(location, details);
            assert!(place.iter().all(|p| text.contains(p) == location), "{text}");
            assert!(typed.iter().all(|p| text.contains(p) == details), "{text}");
            // What a screen looks like always stays.
            for kept in ["\"hours\": 12", "\"days\": 5", "\"every_minutes\": 180", "\"weather\": \"forecast\""] {
                assert!(text.replace("\":", "\": ").replace(":  ", ": ").contains(kept), "{kept}: {text}");
            }
        }
        assert_eq!(scrub("", false, false, &built_in), Ok(String::new()));
        let package =
            r#"{"grid": [40, 24], "widgets": [{"script": "package:hello/widget", "at": [0, 0], "size": [10, 10]}]}"#;
        assert!(scrub(package, true, true, &built_in).unwrap_err().contains("package hello"));
    }

    #[test]
    fn comes_back_as_saved_and_never_damaged() {
        let mut setup = Setup {
            by: "Sam".into(),
            message: "Hold \"middle\" for Wi-Fi".into(),
            schedule: "12345 07:00 2".into(),
            status_bar: "press".into(),
            home_after: "60".into(),
            sleep: "auto".into(),
            room: true,
            location: Some((-38.1499, 144.3617, "Geelong".into())),
            ..Default::default()
        };
        setup.scenes[0] = scrub(SCENE, true, true, &built_in).unwrap();
        let bytes = setup.to_bytes();
        assert_eq!(Setup::length(&bytes[..HEADER]), Some(bytes.len() - HEADER));
        assert_eq!(Setup::from_bytes(&bytes), Some(setup.clone()));
        // Blank flash after it is ignored; a changed or missing byte is not.
        assert_eq!(Setup::from_bytes(&[&bytes[..], &[0xFF; 64]].concat()), Some(setup.clone()));
        for at in [0, 9, 20, HEADER, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[at] ^= 1;
            assert_eq!(Setup::from_bytes(&bad), None, "byte {at}");
        }
        assert_eq!(Setup::from_bytes(&bytes[..bytes.len() - 1]), None);
        assert_eq!(Setup::from_bytes(&[0xFF; 100]), None);
        // The longest a device can save still fits.
        setup.scenes = std::array::from_fn(|_| "\"".repeat(MAX_SCENE_BYTES));
        assert!(Setup::length(&setup.to_bytes()).is_some());
        // Values from other firmware fall back one by one.
        let odd = Setup {
            by: "Sam".into(),
            schedule: "99".into(),
            status_bar: "blink".into(),
            home_after: "5".into(),
            ..Default::default()
        };
        assert_eq!(Setup::from_bytes(&odd.to_bytes()), Some(Setup { by: "Sam".into(), ..Default::default() }));
    }
}
