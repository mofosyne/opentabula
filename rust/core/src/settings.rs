//! Who may change settings or read private data over the network, and which
//! changes are acceptable.

use crate::password::PasswordRecord;
use crate::webapi::Endpoint;

/// 40 bits.
const CODE_LENGTH: usize = 8;
/// Then refused until reopened.
pub const MAX_FAILURES: u32 = 10;
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // no 0 O 1 I

/// `length` characters from the access code's alphabet.
pub fn random_text(length: usize, random: &mut impl FnMut() -> u32) -> String {
    (0..length).map(|_| ALPHABET[(random() % 32) as usize] as char).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Ok,
    Closed,
    Wrong,
    Locked,
}

/// Wrong passwords tried before the lockout starts.
const PASSWORD_FREE_TRIES: u32 = 5;
/// The lockout after the free tries: this many seconds, doubling with each further miss.
const LOCKOUT_SECONDS: u64 = 30;
const LOCKOUT_MAX_SECONDS: u64 = 3600;

/// Sent in place of the code by someone setting the device up over its own access point, where
/// a change needs none ([`check_change`]). Never a guess: too short to be a code or a password.
/// It has to be sent, because another website's page cannot send this header without asking the
/// device first, which never agrees.
pub const SETUP: &str = "setup";

/// Whether a request belongs to setting up over the device's own access point: it is up (nothing
/// else can reach the device then) and `host`, the request's `Host`, is the device's own. The
/// access point's DNS sends every name to the device, so a page of another site, still open on the
/// phone, would otherwise count as the device's own page.
pub fn is_setup(access_point: bool, host: Option<&str>, ip: &str, names: &[&str]) -> bool {
    let Some(host) = host.filter(|_| access_point) else { return false };
    let host = host.strip_suffix(":80").unwrap_or(host);
    (!ip.is_empty() && host == ip)
        || names.iter().any(|name| {
            !name.is_empty()
                && host.len() == name.len() + ".local".len()
                && host.to_ascii_lowercase().strip_suffix(".local").is_some_and(|h| h.eq_ignore_ascii_case(name))
        })
}

/// Whether two texts are the same, without the time taken saying how much of them is.
pub fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |difference, (a, b)| difference | (a ^ b)) == 0
}

/// Seconds on a clock that only moves forward, from the first time it is asked.
fn steady_seconds() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs()
}

/// Who may change settings or read private data: someone who can see a one-time code shown on
/// the panel while the settings page is open, or, if the owner has chosen one, someone who
/// has the admin password. Without a password nothing works without the device in front of you.
#[derive(Default)]
pub struct AccessCode {
    code: Option<String>,
    failures: u32,
    password: Option<PasswordRecord>,
    password_failures: u32,
    locked_until: u64,
    by_password: bool,
}

impl AccessCode {
    /// A fresh code. `random` must be unpredictable.
    pub fn open(&mut self, random: &mut impl FnMut() -> u32) {
        self.code = Some(random_text(CODE_LENGTH, random));
        self.failures = 0;
    }

    pub fn close(&mut self) {
        self.code = None;
    }

    pub fn text(&self) -> Option<&str> {
        self.code.as_deref()
    }

    /// "ABCD-EFGH"
    pub fn display(&self) -> Option<String> {
        self.code.as_ref().map(|c| format!("{}-{}", &c[..CODE_LENGTH / 2], &c[CODE_LENGTH / 2..]))
    }

    /// The admin password, or none. Wrong tries before this are forgotten.
    pub fn set_password(&mut self, record: Option<PasswordRecord>) {
        self.password = record;
        self.password_failures = 0;
        self.locked_until = 0;
    }

    pub fn password_set(&self) -> bool {
        self.password.is_some()
    }

    /// Whether the last check that passed was the password, not the code on the screen.
    pub fn used_password(&self) -> bool {
        self.by_password
    }

    /// `given` is the code on the screen (case, spaces and dashes do not matter) or the admin
    /// password. Wrong passwords are slowed down: after a few, none is tried for a while, longer
    /// each time; the code on the screen still works then.
    pub fn check(&mut self, given: &str) -> Check {
        self.check_at(given, steady_seconds())
    }

    /// As [`AccessCode::check`], at `now` seconds on a steady clock.
    pub fn check_at(&mut self, given: &str, now: u64) -> Check {
        self.by_password = false;
        let given = if given == SETUP { "" } else { given };
        if let Some(record) = &self.password {
            if !given.is_empty() && now >= self.locked_until && record.matches(given) {
                self.password_failures = 0;
                self.by_password = true;
                return Check::Ok;
            }
        }
        let by_code = self.check_code_only(given);
        if by_code == Check::Ok || self.password.is_none() {
            return by_code;
        }
        if !given.is_empty() && now >= self.locked_until {
            self.password_failures += 1;
            if self.password_failures >= PASSWORD_FREE_TRIES {
                let doublings = (self.password_failures - PASSWORD_FREE_TRIES).min(7);
                self.locked_until = now + (LOCKOUT_SECONDS << doublings).min(LOCKOUT_MAX_SECONDS);
            }
        }
        if now < self.locked_until {
            Check::Locked
        } else {
            Check::Wrong
        }
    }

    /// Case, spaces and dashes in `given` do not matter.
    fn check_code_only(&mut self, given: &str) -> Check {
        let Some(code) = &self.code else { return Check::Closed };
        if self.failures >= MAX_FAILURES {
            return Check::Locked;
        }
        let plain: Vec<u8> =
            given.bytes().filter(|&b| b != b'-' && b != b' ').map(|b| b.to_ascii_uppercase()).collect();
        if plain.is_empty() {
            return Check::Wrong; // not a guess
        }
        // Compare every character, so the time taken says nothing about the code.
        let mut difference = plain.len() ^ code.len();
        for (i, expected) in code.bytes().enumerate() {
            difference |= usize::from(plain.get(i).copied().unwrap_or(0) ^ expected);
        }
        if difference == 0 {
            return Check::Ok;
        }
        self.failures += 1;
        Check::Wrong
    }
}

/// The fields of a request; absent ones are empty.
#[derive(Default, Clone)]
pub struct Form {
    pub latitude: String,
    pub longitude: String,
    pub place: String,
    pub ssid: String,
    pub password: String,
    pub url: String,
    pub remove: String,
    /// The device's chosen name, without ".local".
    pub name: String,
    /// For a package change: "add", "update" or "remove"; and a package id.
    pub action: String,
    pub id: String,
    /// For a secret setting: its key (`id` is the source).
    pub key: String,
    /// Reconnect a saved secret to the source as it is now.
    pub relink: String,
    /// The scene schedule's rules; empty removes them.
    pub schedule: String,
    /// Keep the calendar in flash: "1" or "0".
    pub keep: String,
    /// When the status bar shows: "off", "press" or "always".
    pub mode: String,
    /// For an OEM setup: who made it, their message, and what personal things go in ("1").
    pub by: String,
    pub message: String,
    pub location: String,
    pub details: String,
    /// What a browser knows by itself: [`Here`].
    pub time: String,
    pub offset: String,
    pub zone: String,
}

/// When the firmware's status bar shows, as saved: always (the default), on a button press for
/// a while, or never. A low or empty battery says so on the status line whatever
/// this is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusBar {
    Press,
    #[default]
    Always,
    Off,
}

impl StatusBar {
    pub fn parse(text: &str) -> Option<StatusBar> {
        match text {
            "press" => Some(StatusBar::Press),
            "" | "always" => Some(StatusBar::Always),
            "off" => Some(StatusBar::Off),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StatusBar::Press => "press",
            StatusBar::Always => "always",
            StatusBar::Off => "off",
        }
    }
}

/// Seconds the status bar stays after a press, where the device stays awake; on battery it
/// goes at the next redraw instead, so as not to spend a refresh on hiding it.
pub const STATUS_BAR_SECONDS: u64 = 60;

#[derive(Debug, PartialEq)]
pub enum Change {
    /// Send a saved, disconnected secret to the source as it is now. Asked on
    /// the device: the top button held, or the admin password with `X-Approve`.
    Relink {
        source: String,
        key: String,
    },
    Location {
        /// Latitude and longitude, when given.
        position: Option<(f64, f64)>,
        /// Empty keeps the current name.
        place: String,
    },
    /// The guessed location is right.
    LocationRight,
    /// The time, zone and rough place of the browser.
    Here(Here),
    Wifi {
        ssid: String,
        password: String,
    },
    /// The https address, or `None` to remove it.
    Calendar(Option<String>),
    /// Keep the calendar in flash, so it outlasts a reset or power cut, or stop and forget it.
    CalendarKeep(bool),
    /// A source's secret setting (its `secret_site` address): set, or removed with `None`. The
    /// address is checked against the manifest when it is applied.
    Secret {
        source: String,
        key: String,
        address: Option<String>,
    },
    /// The admin password to set (hashed with a random salt when it is applied; never log
    /// this), or `None` to remove it.
    Password(Option<String>),
    /// The device's chosen name, or `None` to go back to its own name only.
    Name(Option<String>),
    /// When the status bar shows.
    StatusBar(StatusBar),
    /// How long after a button press the first screen comes back: "never", "10" or "60" minutes.
    HomeAfter(String),
    /// The saved scene in this slot (1 to 4) changes places with the first and is shown.
    HomeScene(usize),
    /// Save the screens and settings as the OEM setup, or remove it with `None`.
    Oem(Option<OemOffer>),
    /// The first setup was skipped.
    Welcomed,
    /// Look which Wi-Fi networks are in reach.
    FindNetworks,
    /// A scene, as checked and formatted JSON; no widgets means the full-screen
    /// layout. Checked by the caller, which knows the widgets.
    Scene(String),
    /// The scene schedule, checked and as [`crate::scenesched::Schedule::text`] writes it.
    Schedule(String),
    /// A change to the library of packages. Nothing runs until the owner holds
    /// the top button on the device.
    Package(PackageChange),
    /// Server mode off (at once) or on (after the top button is held, on mains power).
    ServerMode(bool),
    /// Ask the project's website what firmware it publishes; with `install`, also download it.
    /// Starting it is asked on the device.
    FirmwareFromSite {
        install: bool,
    },
    /// New firmware, written to the unused slot and checked. The host makes this itself after
    /// an upload; [`accept_change`] never does. Starting it is asked on the device.
    Firmware(FirmwareOffer),
}

/// What a browser knows without asking anyone. Used only where the device has nothing better.
#[derive(Debug, Clone, PartialEq)]
pub struct Here {
    /// Seconds since 1970.
    pub time: i64,
    /// Seconds east of UTC, now.
    pub offset: i64,
    /// Such as "Australia/Melbourne"; may be empty.
    pub zone: String,
    /// Latitude, longitude and name of the zone's main place.
    pub place: Option<(f64, f64, String)>,
}

impl Here {
    /// `None` if the time or the offset cannot be right. A place that does not read is left out.
    pub fn parse(
        time: &str,
        offset: &str,
        zone: &str,
        (latitude, longitude, place): (&str, &str, &str),
    ) -> Option<Here> {
        // From 2026, when this was written, to 2100.
        let time = time.parse().ok().filter(|t| (1_767_225_600..4_102_444_800).contains(t))?;
        let (offset, zone) = parse_zone(&format!("{offset} {zone}"))?;
        let place = place.trim_matches(' ');
        let named = (1..=32).contains(&place.len()) && !has_control(place);
        let place = degrees(latitude, 90.0)
            .zip(degrees(longitude, 180.0))
            .filter(|_| named)
            .map(|(latitude, longitude)| (latitude, longitude, place.to_string()));
        Some(Here { time, offset, zone, place })
    }

    /// The zone as it is saved: [`parse_zone`] reads it.
    pub fn zone_text(&self) -> String {
        format!("{} {}", self.offset, self.zone)
    }
}

/// "39600 Australia/Melbourne": seconds east of UTC, and the name, empty if it is not one.
pub fn parse_zone(text: &str) -> Option<(i64, String)> {
    let (offset, zone) = text.split_once(' ').unwrap_or((text, ""));
    let offset = offset.parse::<i64>().ok().filter(|o| o.abs() <= 14 * 3600 && o % 900 == 0)?;
    let ok = zone.len() <= 40 && zone.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b));
    Some((offset, if ok { zone.to_string() } else { String::new() }))
}

#[derive(Debug, Clone, PartialEq)]
pub struct OemOffer {
    pub by: String,
    pub message: String,
    /// Include the position.
    pub location: bool,
    /// Include what was typed into the screens.
    pub details: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FirmwareOffer {
    /// As the image describes itself.
    pub version: String,
    pub size: usize,
    /// Of the file received, in hex.
    pub sha256: String,
    /// Where it is in flash.
    pub slot: u32,
}

#[derive(Debug, PartialEq)]
pub enum PackageChange {
    /// Download from an https address.
    Add(String),
    /// Download again from the address the package came from.
    Update(String),
    Remove(String),
    /// Delete the file; the entry, its approval and saved data stay.
    Unload(String),
    /// Download an unloaded package again: only the very file approved is taken.
    Load(String),
    /// Keep a package written in the editor: its archive. The host makes this itself;
    /// [`accept_change`] never does. Only the top button approves it.
    Write(Vec<u8>),
}

/// An HTTP status and a sentence for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub message: &'static str,
}

const fn reply(status: u16, message: &'static str) -> Reply {
    Reply { status, message }
}

fn has_control(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7F)
}

fn degrees(field: &str, limit: f64) -> Option<f64> {
    let s = field.trim_matches(' ');
    if s.is_empty() || !s.bytes().all(|b| b"+-.0123456789".contains(&b)) {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.abs() <= limit)
}

fn valid_password(s: &str) -> bool {
    match s.len() {
        0 => true, // open network
        64 => s.bytes().all(|b| b.is_ascii_hexdigit()),
        8..=63 => !has_control(s),
        _ => false,
    }
}

/// Tidies a calendar address ("webcal://" becomes "https://"). `None` unless it
/// is a usable https one.
pub fn normalize_calendar_url(url: &str) -> Option<String> {
    let s = url.trim_matches(' ');
    let rest = ["webcal://", "https://"].iter().find_map(|scheme| {
        s.get(..scheme.len()).filter(|start| start.eq_ignore_ascii_case(scheme)).map(|_| &s[scheme.len()..])
    })?;
    let url = format!("https://{rest}");
    if url.len() > 1000 || rest.is_empty() || rest.starts_with('/') || !url.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(url)
}

/// A chosen device name, tidied (lower case, no ".local"): 1 to 63 letters,
/// digits and hyphens, not starting or ending with a hyphen. `opentabula` and
/// `opentabula-...` belong to the device's own names. `None` if unusable.
pub fn normalize_name(name: &str) -> Option<String> {
    let name = name.trim_matches(' ').to_ascii_lowercase();
    let name = name.strip_suffix(".local").unwrap_or(&name);
    let ok = (1..=63).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name != "opentabula"
        && !name.starts_with("opentabula-");
    ok.then(|| name.to_string())
}

/// Whether a change may be made: the settings page is open and `code` is its
/// code.
pub fn check_code(access: &mut AccessCode, code: &str) -> Result<(), Reply> {
    let result = access.check(code);
    let password = access.password_set();
    match result {
        Check::Ok => Ok(()),
        Check::Closed => Err(reply(403, "Open the settings page on the device first (middle button).")),
        Check::Locked if password => {
            Err(reply(429, "Too many wrong tries. Wait a while, or use the code on the device's screen."))
        }
        Check::Locked => Err(reply(429, "Too many wrong codes. Close and reopen the settings page on the device.")),
        Check::Wrong if password => Err(reply(
            401,
            "Wrong password. The code on the device's screen works too, while its settings page is open.",
        )),
        Check::Wrong => Err(reply(401, "Wrong code. Use the one on the device's screen.")),
    }
}

/// As [`check_code`], but while setting up over the access point ([`is_setup`]) no code is needed:
/// joining took the password on the panel, and one at a time can join.
pub fn check_change(access: &mut AccessCode, code: &str, setup: bool) -> Result<(), Reply> {
    if setup && code == SETUP {
        access.by_password = false;
        return Ok(());
    }
    check_code(access, code)
}

/// Whether the screen and slot data may be read: freely while nothing private is
/// set, otherwise only with the code.
pub fn allow_reading(private_data: bool, access: &mut AccessCode, code: &str) -> Result<(), Reply> {
    if !private_data {
        return Ok(());
    }
    let password = access.password_set();
    check_code(access, code).map_err(|refusal| match refusal.status {
        429 => refusal,
        status if password => reply(status, "Hidden because private data is set. Send the admin password in X-Code."),
        status => reply(
            status,
            "Hidden because a calendar is set. To view, open the settings page on the device (middle button) and use \
             its code.",
        ),
    })
}

/// The reply to a request whose question the admin password and `X-Approve: 1` answer, in place of
/// one that asks for the top button. `None` for a change that asks nothing. The answer comes after
/// the reply, so it does not promise that the change worked.
pub fn approved_reply(change: &Change) -> Option<&'static str> {
    match change {
        Change::ServerMode(true) => {
            Some("Accepted, and the password approves it. It turns on only on mains power: see the status.")
        }
        Change::Relink { .. } => Some("Accepted, and the password approves reconnecting it."),
        Change::Package(PackageChange::Add(_) | PackageChange::Update(_)) => {
            Some("Downloading. The password approves what the package asks for: see the status.")
        }
        _ => None,
    }
}

/// Checks the code, then the fields. Applying an accepted change is the caller's
/// job. `own_link` says the request came over the device's own access point, the
/// only way a calendar address is taken from the web: anyone on a shared network
/// could read it on the way. `setup`: see [`is_setup`].
pub fn accept_change(
    endpoint: Endpoint,
    access: &mut AccessCode,
    code: &str,
    form: &Form,
    own_link: bool,
    setup: bool,
) -> Result<(Change, Reply), Reply> {
    check_change(access, code, setup)?;
    // With the password, the person has shown who they are without being at the device: the
    // password-protected owner chose to trust their network, so the access-point rule is waived.
    let own_link = own_link || access.used_password();
    match endpoint {
        Endpoint::Location if form.mode == "right" => Ok((Change::LocationRight, reply(202, "Saved."))),
        Endpoint::Here => {
            let place = (form.latitude.as_str(), form.longitude.as_str(), form.place.as_str());
            let here = Here::parse(&form.time, &form.offset, &form.zone, place)
                .ok_or(reply(400, "time is in seconds since 1970, offset in seconds east of UTC."))?;
            Ok((Change::Here(here), reply(202, "Thank you.")))
        }
        Endpoint::Location => {
            let place = form.place.trim_matches(' ');
            let moved = !form.latitude.trim_matches(' ').is_empty() || !form.longitude.trim_matches(' ').is_empty();
            let position = if moved {
                let latitude = degrees(&form.latitude, 90.0).ok_or(reply(
                    400,
                    "Latitude must be from -90 to 90. Leave both blank to keep the current position.",
                ))?;
                let longitude = degrees(&form.longitude, 180.0).ok_or(reply(
                    400,
                    "Longitude must be from -180 to 180. Leave both blank to keep the current position.",
                ))?;
                Some((latitude, longitude))
            } else if place.is_empty() {
                return Err(reply(400, "Nothing to change: fill in a name, or a latitude and longitude."));
            } else {
                None
            };
            if place.len() > 40 || has_control(place) {
                return Err(reply(400, "Place name must be at most 40 bytes."));
            }
            let message = if moved {
                "Saved. Fetching the forecast for the new position."
            } else {
                "Saved the name. The forecast still uses the same latitude and longitude."
            };
            Ok((Change::Location { position, place: place.to_string() }, reply(202, message)))
        }
        Endpoint::Wifi => {
            if form.ssid.is_empty() || form.ssid.len() > 32 || has_control(&form.ssid) {
                return Err(reply(400, "Network name must be 1 to 32 bytes."));
            }
            if !valid_password(&form.password) {
                return Err(reply(
                    400,
                    "Password must be 8 to 63 characters, 64 hex digits, or empty for an open network.",
                ));
            }
            Ok((
                Change::Wifi { ssid: form.ssid.clone(), password: form.password.clone() },
                reply(
                    202,
                    "Trying the new network. If that fails, the device returns to the current one. Its address may \
                     change; check the settings page.",
                ),
            ))
        }
        Endpoint::Calendar => {
            if !form.remove.is_empty() {
                return Ok((Change::Calendar(None), reply(202, "Calendar removed.")));
            }
            match form.keep.as_str() {
                "1" => return Ok((Change::CalendarKeep(true), reply(202, "The calendar is now kept in flash."))),
                "0" => {
                    return Ok((Change::CalendarKeep(false), reply(202, "The calendar is no longer kept in flash.")))
                }
                "" => {}
                _ => return Err(reply(400, "keep is 1 or 0.")),
            }
            if !own_link {
                return Err(reply(
                    403,
                    "To keep the address private, add a calendar over the device's own access point (hold its \
                     middle button) or over USB.",
                ));
            }
            let url = normalize_calendar_url(&form.url)
                .ok_or(reply(400, "Paste the calendar's address. It starts with https:// or webcal://."))?;
            Ok((Change::Calendar(Some(url)), reply(202, "Saved. Loading the calendar.")))
        }
        Endpoint::Password => {
            if !form.remove.is_empty() {
                return Ok((Change::Password(None), reply(202, "The admin password is removed.")));
            }
            if !own_link {
                return Err(reply(
                    403,
                    "Set a password over the device's own access point (hold its middle button), over USB, \
                     or while using the current password.",
                ));
            }
            crate::password::acceptable(&form.password).map_err(|e| reply(400, e))?;
            Ok((Change::Password(Some(form.password.clone())), reply(202, "Saved. Send it in X-Code from now on.")))
        }
        Endpoint::Secret => {
            let plain = |t: &str, max: usize| {
                !t.is_empty()
                    && t.len() <= max
                    && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            };
            if !plain(&form.id, 40) || !plain(&form.key, 24) {
                return Err(reply(400, "Fields `id` (the source) and `key` (the setting) are needed."));
            }
            let (source, key) = (form.id.clone(), form.key.clone());
            if !form.remove.is_empty() {
                return Ok((Change::Secret { source, key, address: None }, reply(202, "Removed.")));
            }
            if !form.relink.is_empty() {
                return Ok((
                    Change::Relink { source, key },
                    reply(202, "Hold the top button on the device to reconnect it."),
                ));
            }
            if !own_link {
                return Err(reply(
                    403,
                    "To keep the address private, enter it over the device's own access point (hold its middle \
                     button) or over USB.",
                ));
            }
            // An address (https://, webcal://, or http:// on the local network) or a token (printable
            // characters, single spaces between them); the device checks which one the source's setting wants.
            let address = form.url.trim_matches(' ');
            let scheme_ok = ["https://", "webcal://"]
                .iter()
                .any(|s| address.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)))
                || (address.starts_with("http://") && crate::address::origin(address).is_ok());
            let token_ok = !address.contains("://")
                && address.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                && !address.contains("  ");
            if address.is_empty() || address.len() > 200 || !(scheme_ok || token_ok) {
                return Err(reply(
                    400,
                    "Paste the address (https://, webcal:// or a local http://) or the text (plain characters, up to \
                     200).",
                ));
            }
            Ok((Change::Secret { source, key, address: Some(address.to_string()) }, reply(202, "Saved.")))
        }
        Endpoint::Schedule => {
            let schedule = crate::scenesched::Schedule::parse(&form.schedule).ok_or(reply(
                400,
                "Each rule is days (1 Monday to 7 Sunday), a time and a scene 1 to 5; 8 rules at most.",
            ))?;
            let message = if schedule.is_empty() { "Schedule removed." } else { "Schedule saved." };
            Ok((Change::Schedule(schedule.text()), reply(202, message)))
        }
        Endpoint::Name => {
            if form.name.trim_matches(' ').is_empty() {
                return Ok((Change::Name(None), reply(202, "Name removed. The device answers to its own name.")));
            }
            let name = normalize_name(&form.name).ok_or(reply(
                400,
                "Use 1 to 63 letters, digits and hyphens, not starting or ending with a hyphen, and not \
                 \"opentabula\".",
            ))?;
            Ok((
                Change::Name(Some(name)),
                reply(
                    202,
                    "Saved. The device first checks that nothing else on the network uses the name; see the status.",
                ),
            ))
        }
        Endpoint::StatusBar => {
            let mode = StatusBar::parse(&form.mode)
                .filter(|_| !form.mode.is_empty())
                .ok_or(reply(400, "mode is off, press or always."))?;
            let message = match mode {
                StatusBar::Press => "Saved. The status bar shows for a while after a button press.",
                StatusBar::Always => "Saved. The status bar always shows, across the bottom row.",
                StatusBar::Off => "Saved. The status bar shows only for a low or empty battery.",
            };
            Ok((Change::StatusBar(mode), reply(202, message)))
        }
        Endpoint::HomeAfter => {
            let message = match form.mode.as_str() {
                "never" => "Saved. A screen chosen with the buttons stays.",
                "10" | "60" => "Saved. The home screen comes back by itself after the buttons were used.",
                _ => return Err(reply(400, "mode is never, 10 or 60.")),
            };
            Ok((Change::HomeAfter(form.mode.clone()), reply(202, message)))
        }
        Endpoint::HomeScene => {
            let scene = form.mode.parse::<usize>().ok().filter(|n| (2..=5).contains(n));
            let scene = scene.ok_or(reply(400, "mode is the number of a saved scene, 2 to 5."))?;
            Ok((Change::HomeScene(scene - 1), reply(202, "Saved. It is the home screen now.")))
        }
        Endpoint::Oem if form.action == "remove" => Ok((Change::Oem(None), reply(202, "Removing the OEM setup."))),
        Endpoint::Oem => {
            let (by, message) = (form.by.trim_matches(' '), form.message.trim_matches(' '));
            if by.is_empty() || by.len() > 40 || has_control(by) {
                return Err(reply(400, "Say who made it, in 1 to 40 bytes."));
            }
            if message.len() > 160 || has_control(message) {
                return Err(reply(400, "The message is one line of at most 160 bytes."));
            }
            let offer = OemOffer {
                by: by.to_string(),
                message: message.to_string(),
                location: form.location == "1",
                details: form.details == "1",
            };
            Ok((Change::Oem(Some(offer)), reply(202, "Saving the OEM setup.")))
        }
        Endpoint::FindNetworks => Ok((Change::FindNetworks, reply(202, "Looking..."))),
        Endpoint::Welcomed => {
            Ok((Change::Welcomed, reply(202, "Skipped. The device shows sample screens until it is set up.")))
        }
        Endpoint::Package => {
            let id_ok = |id: &str| {
                (1..=32).contains(&id.len())
                    && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            };
            match form.action.as_str() {
                "add" => {
                    let url = form.url.trim_matches(' ');
                    if !url.starts_with("https://") || url.len() > 200 || url.bytes().any(|b| b <= b' ' || b == 0x7F) {
                        return Err(reply(400, "Paste the package's address. It starts with https://."));
                    }
                    Ok((
                        Change::Package(PackageChange::Add(url.to_string())),
                        reply(
                            202,
                            "Downloading. The device then shows what the package asks for: hold its top button to allow it.",
                        ),
                    ))
                }
                "update" | "remove" | "unload" | "load" if !id_ok(&form.id) => {
                    Err(reply(400, "Give the package's id."))
                }
                "update" => Ok((
                    Change::Package(PackageChange::Update(form.id.clone())),
                    reply(
                        202,
                        "Downloading again. A changed package shows what it asks for: hold the top button to allow it.",
                    ),
                )),
                "remove" => Ok((Change::Package(PackageChange::Remove(form.id.clone())), reply(202, "Removing it."))),
                "unload" => Ok((Change::Package(PackageChange::Unload(form.id.clone())), reply(202, "Unloading it."))),
                "load" => Ok((
                    Change::Package(PackageChange::Load(form.id.clone())),
                    reply(202, "Downloading it again. Only the approved file is taken."),
                )),
                _ => Err(reply(400, "The action is add, update, remove, unload or load.")),
            }
        }
        Endpoint::Update => match form.action.as_str() {
            "check" => Ok((
                Change::FirmwareFromSite { install: false },
                reply(202, "Asking the website: see the status in a moment."),
            )),
            "install" => Ok((
                Change::FirmwareFromSite { install: true },
                reply(202, "Downloading. Then hold the top button on the device to install it: see the status."),
            )),
            _ => Err(reply(400, "The action is check or install.")),
        },
        Endpoint::ServerMode => match form.action.as_str() {
            "off" => Ok((Change::ServerMode(false), reply(202, "Server mode is off."))),
            "on" => {
                Ok((Change::ServerMode(true), reply(202, "Hold the top button on the device to turn server mode on.")))
            }
            _ => Err(reply(400, "The action is on or off.")),
        },
        _ => Err(reply(404, "No such setting.")),
    }
}
