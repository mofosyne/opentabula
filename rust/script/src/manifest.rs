//! Widget manifests: `layouts/widgets/NAME.json` beside `NAME.lua`. A manifest
//! says how small the widget may be and which settings it has; the editor draws a
//! form from it, the scene file holds the values, and the widget reads them from
//! `ctx.settings`. A widget without a manifest has no settings and any size.
//!
//! ```json
//! { "min_size": [2, 1],
//!   "settings": [
//!     { "key": "days", "label": "Days shown", "type": "number", "min": 1, "max": 6, "default": 6 },
//!     { "key": "icons", "label": "Weather icons", "type": "bool", "default": true },
//!     { "key": "units", "label": "Units", "type": "choice", "options": ["C", "F"], "default": "C" },
//!     { "key": "title", "label": "Title", "type": "text", "max_len": 24, "default": "" },
//!     { "key": "url", "label": "Feed address", "type": "site", "default": "" } ] }
//! ```
//!
//! A `site` is an address you choose (empty until you do): `https://`, or `http://` and ports on
//! the local network (`opentabula_core::address`). Its host is
//! added to the hosts a source may contact, as if the manifest listed it. A `secret_site`
//! is the same for an address that is a secret itself (a calendar's secret address): it has no
//! default, is refused in a scene, is entered over the device's own access point, and only the
//! source's fetch run reads it (`ctx.settings.KEY`).
//!
//! A source that serves pages (a page app: `"pages": true`, a `handle(req)` in its
//! script, shown under `/apps/ID/`) has a `"title"` for the bar on its pages; one that
//! never fetches says `"fetch": false` and is not scheduled. `"push": true` lets a system
//! of yours send it data (`POST /data/ID` with the source's key). `"private": true` marks
//! what the source keeps as private, like the calendar: while a widget shows it, the web
//! screen and data need the device code. `"location": true` gives the source the device's own
//! location, a setting shared by the whole device: its settings `latitude`, `longitude` and
//! `place`, where it has them, get the device's when left blank.
//! A source (a widget's `fetch`) also says how often it wants to run, `"every_minutes":
//! 60` (5 to 1440) and how far from that a fetch may move to share a Wi-Fi session
//! with another, `"tolerance_minutes": 15` (0 up to every_minutes); the lists the hosts
//! it may contact, exact lower case names: `"hosts": ["api.example.com"]`, and the kind of data it fills:
//! `"provides": "inventory/1"`. A widget lists the data sets it draws, each with
//! the kind it accepts: `"inputs": [{ "name": "stock", "label": "Stock list",
//! "accepts": "inventory/1" }]`; the scene links each input to a source, and the
//! widget reads it with `slot("stock")`. Numbers are whole. Shared by the emulator
//! and the firmware.

use opentabula_core::address;
use opentabula_core::json::from_json;
use opentabula_core::slots::Value;

const MAX_SETTINGS: usize = 12;
const MAX_HOSTS: usize = 8;
pub const DEFAULT_EVERY_MINUTES: u32 = 60;
pub const DEFAULT_TOLERANCE_MINUTES: u32 = 15;
const MAX_INPUTS: usize = 4;
const MAX_OPTIONS: usize = 12;
const MAX_KEY: usize = 24;
const MAX_LABEL: usize = 40;
const MAX_OPTION: usize = 24;
const MAX_TEXT: usize = 80;
const MAX_SITE: usize = 200;
const MAX_HELP: usize = 240;
const DEFAULT_TEXT: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Number {
        min: i64,
        max: i64,
        default: i64,
    },
    Bool {
        default: bool,
    },
    Choice {
        options: Vec<String>,
        default: String,
    },
    Text {
        max_len: usize,
        default: String,
    },
    /// An `https://` address chosen by the user, or empty.
    Site {
        default: String,
    },
    /// An `https://` address that is itself a secret (a calendar's secret address, a URL with
    /// a token): never in the scene or in anything the web shows; entered over the device's
    /// own access point and handed only to this source's fetch run.
    Secret,
    /// A token or password (a Home Assistant access token, an ntfy token): kept like a
    /// [`Kind::Secret`], handed only to this source's fetch run, never a host to approve. A
    /// script sends it in a header (`Authorization = "Bearer " .. ctx.settings.token`).
    SecretText,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    /// Matters only while the choice setting of this key has this value.
    pub when: Option<(String, String)>,
    /// For a kept secret that is personal and no key, such as a street address: a form shows it as it is typed, and marks it.
    pub sensitive: bool,
    /// Where to find the value, in a sentence or two, and a page about it: for the forms, never on the display.
    pub help: String,
    pub help_url: String,
    /// For a choice: its default means that the owner has not chosen, so it is still to do.
    pub ask: bool,
}

/// A data set a widget draws; the scene links it to a source.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: String,
    pub label: String,
    /// The kind of data it accepts, such as `inventory/1`.
    pub accepts: String,
    /// The widget can do without, by its own settings.
    pub optional: bool,
    /// Whether a preview fills it with made-up data while nothing is linked. Not for an extra
    /// (`"sample": false`), which would then show what the screen will not have.
    pub sample: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// Columns and rows of the smallest box the widget draws in.
    pub min_size: (usize, usize),
    /// The smallest box in grid cells (40 x 24 pixels), for a widget that fits in less than
    /// `min_size`'s blocks of 200 x 120 pixels, such as a strip one row high. Takes the
    /// place of `min_size` when present.
    pub min_cells: Option<(usize, usize)>,
    pub settings: Vec<Setting>,
    /// Hosts a fetch run may contact (exact, lower case); none by default.
    pub hosts: Vec<String>,
    /// The hosts are open to it only while the choice setting of this key has this value.
    pub hosts_when: Option<(String, String)>,
    /// For a source: the kind of data it fills.
    pub provides: Option<String>,
    /// For a source: about how often it runs, and how far a run may move to join another.
    pub every_minutes: u32,
    pub tolerance_minutes: u32,
    /// For a source: whether it has a `fetch(ctx)` to run on a schedule.
    pub fetch: bool,
    /// For a source: whether it serves pages under `/apps/ID/` (a `handle(req)`).
    pub pages: bool,
    /// For a source: whether data may be pushed to it (`POST /data/ID`, with its key).
    pub push: bool,
    /// For a source: whether its data is private, treated like the calendar: while a widget
    /// shows it, the web screen and the data need the device code.
    pub private: bool,
    /// For a source: whether blank `latitude`, `longitude` and `place` settings get the device's.
    pub location: bool,
    /// For a source that serves pages: the name on the bar of its pages.
    pub title: Option<String>,
    /// For a widget: the data sets it draws.
    pub inputs: Vec<Input>,
}

impl Default for Manifest {
    fn default() -> Self {
        Manifest {
            min_size: (1, 1),
            min_cells: None,
            settings: Vec::new(),
            hosts: Vec::new(),
            hosts_when: None,
            provides: None,
            every_minutes: DEFAULT_EVERY_MINUTES,
            tolerance_minutes: DEFAULT_TOLERANCE_MINUTES,
            fetch: true,
            pages: false,
            push: false,
            private: false,
            location: false,
            title: None,
            inputs: Vec::new(),
        }
    }
}

/// A kind of data: a name and a version, such as `inventory/1` or `feed-items/2`.
/// The host of a `site`, as it is approved: see [`address::origin`].
pub fn site_host(url: &str) -> Result<String, String> {
    if url.len() > MAX_SITE || url.bytes().any(|b| b <= b' ' || b == 0x7F) {
        return Err(format!("an address of up to {MAX_SITE} characters, without spaces"));
    }
    address::origin(url)
}

/// A secret address as it is kept: `webcal://` becomes `https://`; `None` unless the result is an
/// address [`site_host`] accepts.
pub fn normalize_secret_site(text: &str) -> Option<String> {
    let text = text.trim();
    let url = match text.get(..9) {
        Some(prefix) if prefix.eq_ignore_ascii_case("webcal://") => format!("https://{}", &text[9..]),
        _ => text.to_string(),
    };
    site_host(&url).ok().map(|_| url)
}

/// A secret text as it is kept: up to 200 printable ASCII characters, with single spaces
/// inside it (a street address has them), so it is fit for a header; `None` otherwise.
pub fn normalize_secret_text(text: &str) -> Option<String> {
    let text = text.trim();
    let ok = !text.is_empty() && text.len() <= MAX_SITE && text.bytes().all(|b| b.is_ascii_graphic() || b == b' ') && !text.contains("  ");
    ok.then(|| text.to_string())
}

pub fn valid_kind(kind: &str) -> bool {
    let Some((name, version)) = kind.split_once('/') else { return false };
    !name.is_empty()
        && name.len() <= 24
        && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !version.is_empty()
        && version.len() <= 3
        && version.bytes().all(|b| b.is_ascii_digit())
}

/// A host name a manifest's own `hosts` may list: on the internet only. The local
/// network is reached only through a `site` setting the owner fills in.
fn valid_host(host: &str) -> bool {
    host.len() <= 100 && address::is_public(host)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(crate) fn plain(text: &str, max_chars: usize) -> bool {
    text.chars().count() <= max_chars && !text.chars().any(char::is_control)
}

impl Setting {
    fn default_value(&self) -> Value {
        match &self.kind {
            Kind::Number { default, .. } => Value::Int(*default),
            Kind::Bool { default } => Value::Bool(*default),
            Kind::Choice { default, .. } | Kind::Text { default, .. } | Kind::Site { default } => {
                Value::Str(default.clone())
            }
            Kind::Secret | Kind::SecretText => Value::Str(String::new()),
        }
    }

    /// The value as given if it fits this setting: a whole number in range,
    /// a bool, one of the options, or plain text no longer than allowed.
    fn accept(&self, value: &Value) -> Result<Value, String> {
        let wrong = |what: &str| format!("{}: {what}", self.key);
        match (&self.kind, value) {
            (Kind::Number { min, max, .. }, Value::Int(n)) if (*min..=*max).contains(n) => Ok(Value::Int(*n)),
            (Kind::Number { min, max, .. }, Value::Number(n))
                if n.fract() == 0.0 && (*min as f64..=*max as f64).contains(n) =>
            {
                Ok(Value::Int(*n as i64))
            }
            (Kind::Number { min, max, .. }, _) => Err(wrong(&format!("a whole number from {min} to {max}"))),
            (Kind::Bool { .. }, Value::Bool(b)) => Ok(Value::Bool(*b)),
            (Kind::Bool { .. }, _) => Err(wrong("true or false")),
            (Kind::Choice { options, .. }, Value::Str(s)) if options.contains(s) => Ok(Value::Str(s.clone())),
            (Kind::Choice { options, .. }, _) => Err(wrong(&format!("one of {}", options.join(", ")))),
            (Kind::Text { max_len, .. }, Value::Str(s)) if plain(s, *max_len) => Ok(Value::Str(s.clone())),
            (Kind::Text { max_len, .. }, _) => Err(wrong(&format!("plain text up to {max_len} characters"))),
            (Kind::Site { .. }, Value::Str(s)) if s.is_empty() => Ok(Value::Str(String::new())),
            (Kind::Site { .. }, Value::Str(s)) => site_host(s).map(|_| Value::Str(s.clone())).map_err(|e| wrong(&e)),
            (Kind::Site { .. }, _) => Err(wrong("an https:// address")),
            (Kind::Secret | Kind::SecretText, _) => {
                Err(wrong("a secret: set it over the device's own access point, never in a scene or a package"))
            }
        }
    }

    /// What the editor needs to draw this setting's control.
    fn describe(&self) -> Value {
        let mut item = Value::map();
        item.set("key", self.key.as_str()).set("label", self.label.as_str());
        match &self.kind {
            Kind::Number { min, max, default } => {
                item.set("type", "number").set("min", *min).set("max", *max).set("default", *default);
            }
            Kind::Bool { default } => {
                item.set("type", "bool").set("default", *default);
            }
            Kind::Choice { options, default } => {
                let list: Vec<Value> = options.iter().map(|o| Value::from(o.as_str())).collect();
                item.set("type", "choice").set("options", list).set("default", default.as_str());
            }
            Kind::Text { max_len, default } => {
                item.set("type", "text").set("max_len", *max_len as i64).set("default", default.as_str());
            }
            Kind::Site { default } => {
                item.set("type", "site").set("max_len", MAX_SITE as i64).set("default", default.as_str());
            }
            Kind::Secret => {
                item.set("type", "secret_site").set("max_len", MAX_SITE as i64);
            }
            Kind::SecretText => {
                item.set("type", "secret_text").set("max_len", MAX_SITE as i64);
            }
        }
        if self.sensitive {
            item.set("sensitive", true);
        }
        if self.ask {
            item.set("ask", true);
        }
        for (name, text) in [("help", &self.help), ("help_url", &self.help_url)] {
            if !text.is_empty() {
                item.set(name, text.as_str());
            }
        }
        if let Some(when) = &self.when {
            item.set("when", describe_when(when));
        }
        item
    }
}

/// `{"KEY": "OPTION"}`: only while the choice setting KEY, one of `settings`, is OPTION.
fn read_when(given: Option<&Value>, settings: &[Setting]) -> Result<Option<(String, String)>, String> {
    let Some(given) = given else { return Ok(None) };
    if let Value::Map(entries) = given {
        if let [(key, Value::Str(value))] = entries.as_slice() {
            let fits = |s: &Setting| &s.key == key && matches!(&s.kind, Kind::Choice { options, .. } if options.contains(value));
            if settings.iter().any(fits) {
                return Ok(Some((key.clone(), value.clone())));
            }
        }
    }
    Err("names one choice setting listed before it and one of its options".into())
}

pub(crate) fn describe_when((key, value): &(String, String)) -> Value {
    let mut when = Value::map();
    when.set(key, value.as_str());
    when
}

fn read_setting(item: &Value) -> Result<Setting, String> {
    let text = |name: &str| item.get(name).and_then(Value::as_str);
    let key = text("key").ok_or("a setting has no \"key\"")?;
    if !valid_key(key) {
        return Err(format!("{key}: a key is 1 to {MAX_KEY} characters of a-z, 0-9 and _"));
    }
    let label = text("label").ok_or(format!("{key}: no \"label\""))?;
    if label.is_empty() || !plain(label, MAX_LABEL) {
        return Err(format!("{key}: the label is 1 to {MAX_LABEL} plain characters"));
    }
    let kind_name = text("type").ok_or(format!("{key}: no \"type\""))?;
    let whole = |name: &str| item.get(name).and_then(Value::as_int);
    let kind = match kind_name {
        "number" => {
            let (min, max) =
                (whole("min").ok_or(format!("{key}: no \"min\""))?, whole("max").ok_or(format!("{key}: no \"max\""))?);
            let default = whole("default").ok_or(format!("{key}: no \"default\""))?;
            if min > max || !(min..=max).contains(&default) {
                return Err(format!("{key}: needs min <= default <= max"));
            }
            Kind::Number { min, max, default }
        }
        "bool" => match item.get("default") {
            Some(Value::Bool(default)) => Kind::Bool { default: *default },
            _ => return Err(format!("{key}: \"default\" must be true or false")),
        },
        "choice" => {
            let options: Vec<String> = item
                .get("options")
                .map(Value::items)
                .unwrap_or(&[])
                .iter()
                .map_while(|o| o.as_str().map(String::from))
                .collect();
            let declared = item.get("options").map_or(0, |o| o.items().len());
            if options.len() != declared || !(2..=MAX_OPTIONS).contains(&options.len()) {
                return Err(format!("{key}: \"options\" is a list of 2 to {MAX_OPTIONS} strings"));
            }
            if options.iter().any(|o| o.is_empty() || !plain(o, MAX_OPTION)) {
                return Err(format!("{key}: an option is 1 to {MAX_OPTION} plain characters"));
            }
            let default = text("default").ok_or(format!("{key}: no \"default\""))?;
            if !options.iter().any(|o| o == default) {
                return Err(format!("{key}: the default is not one of the options"));
            }
            Kind::Choice { options, default: default.to_string() }
        }
        "text" => {
            let max_len = match whole("max_len") {
                None => DEFAULT_TEXT,
                Some(n) if (1..=MAX_TEXT as i64).contains(&n) => n as usize,
                Some(_) => return Err(format!("{key}: \"max_len\" is 1 to {MAX_TEXT}")),
            };
            let default = text("default").ok_or(format!("{key}: no \"default\""))?;
            if !plain(default, max_len) {
                return Err(format!("{key}: the default is not plain text of up to {max_len} characters"));
            }
            Kind::Text { max_len, default: default.to_string() }
        }
        "site" => {
            let default = text("default").ok_or(format!("{key}: no \"default\""))?;
            // A default comes with the script, so it never points into the owner's network.
            if !default.is_empty() && !site_host(default).is_ok_and(|h| address::is_public(&h)) {
                return Err(format!("{key}: the default is empty or an https:// address"));
            }
            Kind::Site { default: default.to_string() }
        }
        "secret_site" => {
            if item.get("default").is_some() {
                return Err(format!("{key}: a secret has no \"default\""));
            }
            Kind::Secret
        }
        "secret_text" => {
            if item.get("default").is_some() {
                return Err(format!("{key}: a secret has no \"default\""));
            }
            Kind::SecretText
        }
        other => {
            return Err(format!(
                "{key}: unknown type \"{other}\" (number, bool, choice, text, site, secret_site or secret_text)"
            ))
        }
    };
    let sensitive = match item.get("sensitive") {
        None => false,
        Some(Value::Bool(on)) if matches!(kind, Kind::Secret | Kind::SecretText) => *on,
        Some(_) => return Err(format!("{key}: \"sensitive\" is true or false, for a secret")),
    };
    let ask = match item.get("ask") {
        None => false,
        Some(Value::Bool(on)) if matches!(kind, Kind::Choice { .. }) => *on,
        Some(_) => return Err(format!("{key}: \"ask\" is true or false, for a choice")),
    };
    let help = match item.get("help") {
        None => "",
        Some(h) => h.as_str().filter(|h| plain(h, MAX_HELP)).ok_or(format!("{key}: \"help\" is up to {MAX_HELP} plain characters"))?,
    };
    let help_url = match item.get("help_url") {
        None => "",
        Some(u) => u
            .as_str()
            .filter(|u| site_host(u).is_ok_and(|host| address::is_public(&host)))
            .ok_or(format!("{key}: \"help_url\" is an https:// address"))?,
    };
    Ok(Setting {
        key: key.to_string(),
        label: label.to_string(),
        kind,
        when: None,
        sensitive,
        help: help.to_string(),
        help_url: help_url.to_string(),
        ask,
    })
}

impl Manifest {
    /// The smallest box in grid cells: `min_cells`, or `min_size`'s blocks.
    pub fn smallest_cells(&self, block: usize) -> (usize, usize) {
        self.min_cells.unwrap_or((self.min_size.0 * block, self.min_size.1 * block))
    }

    /// Reads a manifest from its JSON text.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let value = from_json(text).ok_or("not valid JSON")?;
        if !matches!(value, Value::Map(_)) {
            return Err("a manifest is a JSON object".into());
        }
        let mut manifest = Manifest::default();
        if let Some(size) = value.get("min_size") {
            let cell = |i: usize| size.items().get(i).and_then(Value::as_int).filter(|n| (1..=4).contains(n));
            let (Some(columns), Some(rows), 2) = (cell(0), cell(1), size.items().len()) else {
                return Err("\"min_size\" is [columns, rows], each 1 to 4".into());
            };
            manifest.min_size = (columns as usize, rows as usize);
        }
        if let Some(size) = value.get("min_cells") {
            let cell = |i: usize| size.items().get(i).and_then(Value::as_int).filter(|n| (1..=20).contains(n));
            let (Some(columns), Some(rows), 2) = (cell(0), cell(1), size.items().len()) else {
                return Err("\"min_cells\" is [columns, rows], each 1 to 20".into());
            };
            manifest.min_cells = Some((columns as usize, rows as usize));
        }
        if let Some(every) = value.get("every_minutes") {
            match every.as_int() {
                Some(n) if (5..=1440).contains(&n) => manifest.every_minutes = n as u32,
                _ => return Err("\"every_minutes\" is a whole number from 5 to 1440".into()),
            }
        }
        if let Some(tolerance) = value.get("tolerance_minutes") {
            match tolerance.as_int() {
                Some(n) if n >= 0 => manifest.tolerance_minutes = n as u32,
                _ => return Err("\"tolerance_minutes\" is a whole number, 0 or more".into()),
            }
        }
        // The default tolerance cannot be longer than the interval it moves.
        if value.get("tolerance_minutes").is_none() {
            manifest.tolerance_minutes = manifest.tolerance_minutes.min(manifest.every_minutes);
        }
        if manifest.tolerance_minutes > manifest.every_minutes {
            return Err("\"tolerance_minutes\" cannot be more than \"every_minutes\"".into());
        }
        for (key, field) in [
            ("fetch", &mut manifest.fetch),
            ("pages", &mut manifest.pages),
            ("push", &mut manifest.push),
            ("private", &mut manifest.private),
            ("location", &mut manifest.location),
        ] {
            match value.get(key) {
                None => {}
                Some(Value::Bool(b)) => *field = *b,
                Some(_) => return Err(format!("\"{key}\" is true or false")),
            }
        }
        if let Some(title) = value.get("title") {
            match title.as_str() {
                Some(t) if !t.is_empty() && plain(t, MAX_LABEL) => manifest.title = Some(t.to_string()),
                _ => return Err(format!("\"title\" is 1 to {MAX_LABEL} plain characters")),
            }
        }
        if manifest.private && value.get("inputs").is_some() {
            return Err(
                "\"private\" is for a source; a widget shows private data when its input is linked to some".into()
            );
        }
        if !manifest.fetch && !manifest.pages && !manifest.push {
            return Err("a source that does not fetch must serve pages or take pushes".into());
        }
        if let Some(kind) = value.get("provides") {
            match kind.as_str() {
                Some(k) if valid_kind(k) => manifest.provides = Some(k.to_string()),
                _ => return Err("\"provides\" is a kind of data such as inventory/1".into()),
            }
        }
        if let Some(list) = value.get("inputs") {
            let items = list.items();
            if !matches!(list, Value::List(_)) || items.len() > MAX_INPUTS {
                return Err(format!("\"inputs\" is a list of at most {MAX_INPUTS}"));
            }
            for item in items {
                let text = |name: &str| item.get(name).and_then(Value::as_str);
                let name =
                    text("name").filter(|n| valid_key(n)).ok_or("an input needs a \"name\" of a-z, 0-9 and _")?;
                let label = text("label").filter(|l| !l.is_empty() && plain(l, MAX_LABEL));
                let label = label.ok_or(format!("{name}: the label is 1 to {MAX_LABEL} plain characters"))?;
                let accepts = text("accepts").filter(|k| valid_kind(k));
                let accepts = accepts.ok_or(format!("{name}: \"accepts\" is a kind of data such as inventory/1"))?;
                let optional = match item.get("optional") {
                    None => false,
                    Some(Value::Bool(on)) => *on,
                    Some(_) => return Err(format!("{name}: \"optional\" is true or false")),
                };
                let sample = match item.get("sample") {
                    None => true,
                    Some(Value::Bool(on)) => *on,
                    Some(_) => return Err(format!("{name}: \"sample\" is true or false")),
                };
                if manifest.inputs.iter().any(|i| i.name == name) {
                    return Err(format!("{name}: listed twice"));
                }
                manifest.inputs.push(Input {
                    name: name.into(),
                    label: label.into(),
                    accepts: accepts.into(),
                    optional,
                    sample,
                });
            }
        }
        if let Some(list) = value.get("hosts") {
            let items = list.items();
            if !matches!(list, Value::List(_)) || items.len() > MAX_HOSTS {
                return Err(format!("\"hosts\" is a list of at most {MAX_HOSTS} host names"));
            }
            for item in items {
                let host = item.as_str().filter(|h| valid_host(h));
                let host =
                    host.ok_or("a host is a lower case name such as api.example.com (no address, port or wildcard)")?;
                if manifest.hosts.iter().any(|h| h == host) {
                    return Err(format!("{host}: listed twice"));
                }
                manifest.hosts.push(host.to_string());
            }
        }
        if let Some(list) = value.get("settings") {
            let items = list.items();
            if !matches!(list, Value::List(_)) || items.len() > MAX_SETTINGS {
                return Err(format!("\"settings\" is a list of at most {MAX_SETTINGS}"));
            }
            for item in items {
                let mut setting = read_setting(item)?;
                setting.when = read_when(item.get("when"), &manifest.settings)
                    .map_err(|e| format!("{}: \"when\" {e}", setting.key))?;
                if manifest.settings.iter().any(|s| s.key == setting.key) {
                    return Err(format!("{}: listed twice", setting.key));
                }
                manifest.settings.push(setting);
            }
        }
        manifest.hosts_when =
            read_when(value.get("hosts_when"), &manifest.settings).map_err(|e| format!("\"hosts_when\" {e}"))?;
        Ok(manifest)
    }

    /// Every declared setting with a value: the one given if it fits (a number
    /// out of range is pulled into range), else the default. For drawing, so
    /// bad data in a stored scene never stops a widget.
    pub fn resolve(&self, given: &Value) -> Value {
        let mut out = Value::map();
        for setting in &self.settings {
            let value = match (given.get(&setting.key), &setting.kind) {
                (Some(Value::Int(n)), Kind::Number { min, max, .. }) => Value::Int(*n.clamp(min, max)),
                (Some(v), _) => setting.accept(v).unwrap_or_else(|_| setting.default_value()),
                (None, _) => setting.default_value(),
            };
            out.set(&setting.key, value);
        }
        out
    }

    /// As [`Manifest::resolve`], and the secret settings take the addresses in `secrets` (a
    /// map of setting key to address, as the device keeps them for this source). An address
    /// that does not pass [`normalize_secret_site`] counts as not set. Only a source's own fetch
    /// run gets the result: never a scene, a widget or the web.
    /// The location previews and the emulator give a source that asks for the device's.
    pub const SAMPLE_LOCATION: (f64, f64, &'static str) = (-37.81, 144.96, "Melbourne");

    /// `settings` (resolved) with the device's location in its blank `latitude`, `longitude`
    /// and `place`, for a source that asks for it; the others as they are.
    pub fn with_location(&self, mut settings: Value, latitude: f64, longitude: f64, place: &str) -> Value {
        if !self.location {
            return settings;
        }
        for (key, value) in [("latitude", format!("{latitude:.4}")), ("longitude", format!("{longitude:.4}")), ("place", place.to_string())] {
            let blank = settings.get(key).and_then(Value::as_str).is_some_and(|s| s.trim().is_empty());
            if blank && self.settings.iter().any(|s| s.key == key) {
                settings.set(key, value);
            }
        }
        settings
    }

    pub fn resolve_with_secrets(&self, given: &Value, secrets: &Value) -> Value {
        let mut out = self.resolve(given);
        for setting in &self.settings {
            let text = secrets.get(&setting.key).and_then(Value::as_str);
            let kept = match setting.kind {
                Kind::Secret => text.and_then(normalize_secret_site),
                Kind::SecretText => text.and_then(normalize_secret_text),
                _ => None,
            };
            if let Some(kept) = kept {
                out.set(&setting.key, kept);
            }
        }
        out
    }

    /// The secret settings a new version of a source still has, as the same kind
    /// of secret as in `old`: the ones an update may hand on, once the owner has
    /// approved it. A secret the new version lacks, or now means as another kind,
    /// is not carried over.
    pub fn secrets_carried_from(&self, old: &Manifest) -> Vec<&str> {
        self.settings
            .iter()
            .filter(|s| matches!(s.kind, Kind::Secret | Kind::SecretText))
            .filter(|s| {
                old.settings
                    .iter()
                    .any(|o| o.key == s.key && core::mem::discriminant(&o.kind) == core::mem::discriminant(&s.kind))
            })
            .map(|s| s.key.as_str())
            .collect()
    }

    /// The keys of the secret settings, in manifest order.
    pub fn secret_keys(&self) -> Vec<&str> {
        self.settings
            .iter()
            .filter(|s| matches!(s.kind, Kind::Secret | Kind::SecretText))
            .map(|s| s.key.as_str())
            .collect()
    }

    /// Whether a form may show the secret setting `key` as it is typed.
    pub fn secret_is_sensitive(&self, key: &str) -> bool {
        self.settings.iter().any(|s| s.key == key && s.sensitive)
    }

    /// Whether the secret setting `key` holds a token and not an address.
    pub fn secret_is_text(&self, key: &str) -> bool {
        self.settings.iter().any(|s| s.key == key && s.kind == Kind::SecretText)
    }

    /// Checks settings sent by a person or a page: known keys, fitting values.
    /// Returns them as the scene file keeps them: in manifest order, without
    /// the ones equal to their default.
    pub fn check(&self, given: &Value) -> Result<Value, String> {
        let entries: &[(String, Value)] = match given {
            Value::Map(entries) => entries,
            Value::Nil => &[],
            _ => return Err("\"settings\" must be an object".into()),
        };
        if let Some((key, _)) = entries.iter().find(|(k, _)| !self.settings.iter().any(|s| &s.key == k)) {
            return Err(format!("no setting called \"{key}\""));
        }
        let mut out = Value::map();
        for setting in &self.settings {
            let Some(value) = given.get(&setting.key) else { continue };
            let accepted = setting.accept(value)?;
            if accepted != setting.default_value() {
                out.set(&setting.key, accepted);
            }
        }
        Ok(out)
    }

    fn holds(&self, when: &Option<(String, String)>, given: &Value) -> bool {
        when.as_ref().is_none_or(|(key, wanted)| {
            self.settings.iter().find(|s| &s.key == key).is_some_and(|s| {
                let value = given.get(key).and_then(|v| s.accept(v).ok()).unwrap_or_else(|| s.default_value());
                value.as_str() == Some(wanted)
            })
        })
    }

    /// Whether the setting `key` matters with the settings `given`, resolved or not.
    pub fn applies(&self, key: &str, given: &Value) -> bool {
        self.settings.iter().find(|s| s.key == key).is_some_and(|s| self.holds(&s.when, given))
    }

    /// The manifest's own hosts, if its settings open them (`hosts_when`).
    pub fn open_hosts(&self, given: &Value) -> Vec<String> {
        if self.holds(&self.hosts_when, given) {
            self.hosts.clone()
        } else {
            Vec::new()
        }
    }

    /// The hosts of the `site` settings in `resolved` (a map as [`Manifest::resolve`]
    /// gives it): what a source may contact besides the manifest's `hosts`.
    pub fn site_hosts(&self, resolved: &Value) -> Vec<String> {
        let mut hosts: Vec<String> = Vec::new();
        for setting in &self.settings {
            if let (Kind::Site { .. } | Kind::Secret, Some(Value::Str(url))) =
                (&setting.kind, resolved.get(&setting.key))
            {
                if let Ok(host) = site_host(url) {
                    if !hosts.contains(&host) {
                        hosts.push(host);
                    }
                }
            }
        }
        hosts
    }

    /// The settings as the editor reads them: a list of controls.
    pub fn describe(&self) -> Vec<Value> {
        self.settings.iter().map(Setting::describe).collect()
    }

    /// The inputs as the editor reads them.
    pub fn describe_inputs(&self) -> Vec<Value> {
        self.inputs
            .iter()
            .map(|i| {
                let mut item = Value::map();
                item.set("name", i.name.as_str()).set("label", i.label.as_str()).set("accepts", i.accepts.as_str());
                if i.optional {
                    item.set("optional", true);
                }
                item
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYS: &str = r#"{ "min_size": [2, 1], "settings": [
        { "key": "days", "label": "Days shown", "type": "number", "min": 1, "max": 6, "default": 6 },
        { "key": "icons", "label": "Weather icons", "type": "bool", "default": true },
        { "key": "units", "label": "Units", "type": "choice", "options": ["C", "F"], "default": "C" },
        { "key": "title", "label": "Title", "type": "text", "max_len": 8, "default": "" } ] }"#;

    fn map(text: &str) -> Value {
        from_json(text).unwrap()
    }

    #[test]
    fn reads_a_manifest() {
        let m = Manifest::parse(DAYS).unwrap();
        assert_eq!(m.min_size, (2, 1));
        assert_eq!(m.settings.len(), 4);
        assert_eq!(Manifest::parse("{}").unwrap(), Manifest::default());
        assert_eq!(m.describe()[2].get("options").unwrap().items().len(), 2);
    }

    #[test]
    fn refuses_bad_manifests() {
        for (bad, why) in [
            ("[]", "JSON object"),
            ("nope", "not valid JSON"),
            (r#"{"min_size":[0,1]}"#, "min_size"),
            (r#"{"min_size":[5,1]}"#, "min_size"),
            (r#"{"min_size":[1]}"#, "min_size"),
            (r#"{"settings":{}}"#, "list"),
            (r#"{"settings":[{"label":"x","type":"bool","default":true}]}"#, "no \"key\""),
            (r#"{"settings":[{"key":"Bad","label":"x","type":"bool","default":true}]}"#, "key is"),
            (r#"{"settings":[{"key":"a","type":"bool","default":true}]}"#, "no \"label\""),
            (r#"{"settings":[{"key":"a","label":"x","type":"float","default":1}]}"#, "unknown type"),
            (r#"{"settings":[{"key":"a","label":"x","type":"number","min":3,"max":1,"default":2}]}"#, "min <= default"),
            (r#"{"settings":[{"key":"a","label":"x","type":"number","min":1,"max":3,"default":9}]}"#, "min <= default"),
            (r#"{"settings":[{"key":"a","label":"x","type":"number","min":1,"max":3}]}"#, "no \"default\""),
            (r#"{"settings":[{"key":"a","label":"x","type":"bool","default":"yes"}]}"#, "true or false"),
            (r#"{"settings":[{"key":"a","label":"x","type":"choice","options":["a"],"default":"a"}]}"#, "2 to"),
            (r#"{"settings":[{"key":"a","label":"x","type":"choice","options":["a",2],"default":"a"}]}"#, "2 to"),
            (
                r#"{"settings":[{"key":"a","label":"x","type":"choice","options":["a","b"],"default":"c"}]}"#,
                "not one of",
            ),
            (r#"{"settings":[{"key":"a","label":"x","type":"text","max_len":500,"default":""}]}"#, "max_len"),
            (
                r#"{"settings":[{"key":"a","label":"x","type":"bool","default":true},
                    {"key":"a","label":"y","type":"bool","default":false}]}"#,
                "twice",
            ),
        ] {
            let err = Manifest::parse(bad).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        let many: Vec<String> =
            (0..13).map(|i| format!(r#"{{"key":"k{i}","label":"x","type":"bool","default":true}}"#)).collect();
        assert!(Manifest::parse(&format!(r#"{{"settings":[{}]}}"#, many.join(","))).is_err());
    }

    #[test]
    fn a_secret_text_is_kept_like_a_secret_address_but_is_no_host() {
        let m = Manifest::parse(
            r#"{"provides":"a/1","settings":[
                {"key":"token","label":"Token","type":"secret_text"},
                {"key":"url","label":"Address","type":"secret_site"}]}"#,
        )
        .unwrap();
        assert_eq!(m.secret_keys(), ["token", "url"]);
        assert!(m.secret_is_text("token") && !m.secret_is_text("url") && !m.secret_is_text("nope"));
        assert_eq!(m.describe()[0].get("type").and_then(Value::as_str), Some("secret_text"));
        assert!(Manifest::parse(r#"{"settings":[{"key":"t","label":"T","type":"secret_text","default":""}]}"#).is_err());
        let err = m.check(&from_json(r#"{"token":"abc"}"#).unwrap()).unwrap_err();
        assert!(err.contains("secret") && err.contains("access point"), "{err}");
        let stored = from_json(r#"{"token":"from-a-scene"}"#).unwrap();
        assert_eq!(m.resolve(&stored).get("token").and_then(Value::as_str), Some(""));
        let secrets = from_json(r#"{"token":" eyJ0.abc-DEF_1 ","url":"https://ha.example.com/"}"#).unwrap();
        let resolved = m.resolve_with_secrets(&stored, &secrets);
        assert_eq!(resolved.get("token").and_then(Value::as_str), Some("eyJ0.abc-DEF_1"));
        assert_eq!(m.site_hosts(&resolved), ["ha.example.com"]); // the token is not a host
        assert_eq!(normalize_secret_text(" 1 Example Street ").as_deref(), Some("1 Example Street"));
        for bad in ["", "two  spaces", "a\r\nline", "tab\there", "caf\u{e9}", "x".repeat(201).as_str()] {
            assert_eq!(normalize_secret_text(bad), None, "{bad:?}");
        }
        let r = m.resolve_with_secrets(&Value::map(), &from_json(r#"{"token":"bad  token"}"#).unwrap());
        assert_eq!(r.get("token").and_then(Value::as_str), Some(""));
    }

    #[test]
    fn a_secret_setting_never_comes_from_a_scene() {
        let m = Manifest::parse(
            r#"{"provides":"a/1","settings":[
                {"key":"url","label":"Address","type":"secret_site"},
                {"key":"days","label":"Days","type":"number","min":1,"max":9,"default":3}]}"#,
        )
        .unwrap();
        assert_eq!(m.secret_keys(), ["url"]);
        assert_eq!(m.describe()[0].get("type").and_then(Value::as_str), Some("secret_site"));
        // No default; and a scene or page cannot carry one, not even an empty one.
        assert!(Manifest::parse(r#"{"settings":[{"key":"u","label":"U","type":"secret_site","default":""}]}"#).is_err());
        for given in [r#"{"url":"https://calendar.example.com/s.ics"}"#, r#"{"url":""}"#, r#"{"url":5}"#] {
            let err = m.check(&from_json(given).unwrap()).unwrap_err();
            assert!(err.contains("secret") && err.contains("access point"), "{given}: {err}");
        }
        assert!(m.check(&from_json(r#"{"days":5}"#).unwrap()).is_ok());
        // resolve never lets a stored scene supply it either.
        let stored = from_json(r#"{"url":"https://evil.example.com/x"}"#).unwrap();
        assert_eq!(m.resolve(&stored).get("url").and_then(Value::as_str), Some(""));
        assert!(m.site_hosts(&m.resolve(&stored)).is_empty());
        // The device's own copy is handed in separately, tidied, and only if it is an address.
        let secrets = from_json(r#"{"url":"webcal://Calendar.Example.com/s.ics"}"#).unwrap();
        let resolved = m.resolve_with_secrets(&stored, &secrets);
        assert_eq!(resolved.get("url").and_then(Value::as_str), Some("https://Calendar.Example.com/s.ics"));
        assert_eq!(m.site_hosts(&resolved), ["calendar.example.com"]);
        assert_eq!(resolved.get("days").and_then(Value::as_int), Some(3));
        for bad in [
            r#"{"url":"http://calendar.example.com/s.ics"}"#,
            r#"{"url":"https://127.0.0.1/x"}"#,
            r#"{"url":7}"#,
            r#"{}"#,
        ] {
            let r = m.resolve_with_secrets(&Value::map(), &from_json(bad).unwrap());
            assert_eq!(r.get("url").and_then(Value::as_str), Some(""), "{bad}");
        }
        assert_eq!(normalize_secret_site(" WEBCAL://a.example.com/x "), Some("https://a.example.com/x".into()));
        assert_eq!(normalize_secret_site("webcal://"), None);
        assert_eq!(normalize_secret_site("ftp://a.example.com"), None);
    }

    #[test]
    fn reads_private() {
        assert!(!Manifest::parse("{}").unwrap().private);
        assert!(Manifest::parse(r#"{"private":true,"provides":"a/1"}"#).unwrap().private);
        assert!(Manifest::parse(r#"{"private":"yes"}"#).is_err());
        let m = Manifest::parse(r#"{"location":true,"settings":[{"key":"latitude","label":"L","type":"text","default":""},
            {"key":"place","label":"P","type":"text","default":""}]}"#).unwrap();
        let given = from_json(r#"{"place":"Home"}"#).unwrap();
        let out = m.with_location(m.resolve(&given), -37.81, 144.96, "Melbourne");
        assert_eq!((out.get("latitude").and_then(Value::as_str), out.get("place").and_then(Value::as_str)), (Some("-37.8100"), Some("Home")));
        assert!(out.get("longitude").is_none());
        assert!(Manifest::default().with_location(Value::map(), 1.0, 2.0, "x").get("latitude").is_none());
        let err =
            Manifest::parse(r#"{"private":true,"inputs":[{"name":"a","label":"A","accepts":"a/1"}]}"#).unwrap_err();
        assert!(err.contains("private"), "{err}");
    }

    #[test]
    fn reads_pages_and_fetch() {
        let m = Manifest::parse(r#"{"pages":true,"fetch":false,"title":"Meeting room"}"#).unwrap();
        assert_eq!((m.pages, m.fetch, m.title.as_deref()), (true, false, Some("Meeting room")));
        let none = Manifest::parse("{}").unwrap();
        assert_eq!((none.pages, none.fetch, none.title), (false, true, None));
        assert!(Manifest::parse(r#"{"pages":true}"#).unwrap().fetch, "a page app can fetch too");
        for bad in [
            r#"{"pages":"yes"}"#,
            r#"{"fetch":1}"#,
            r#"{"fetch":false}"#,
            r#"{"push":1}"#,
            r#"{"title":""}"#,
            r#"{"title":5}"#,
            r#"{"pages":true,"title":"a\nb"}"#,
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_the_schedule() {
        let none = Manifest::parse("{}").unwrap();
        assert_eq!((none.every_minutes, none.tolerance_minutes), (60, 15));
        let m = Manifest::parse(r#"{"every_minutes":30,"tolerance_minutes":10}"#).unwrap();
        assert_eq!((m.every_minutes, m.tolerance_minutes), (30, 10));
        // A short interval keeps the default tolerance within it.
        let m = Manifest::parse(r#"{"every_minutes":10}"#).unwrap();
        assert_eq!((m.every_minutes, m.tolerance_minutes), (10, 10));
        assert_eq!(Manifest::parse(r#"{"every_minutes":5,"tolerance_minutes":0}"#).unwrap().tolerance_minutes, 0);
        for bad in [
            r#"{"every_minutes":4}"#,
            r#"{"every_minutes":1441}"#,
            r#"{"every_minutes":"60"}"#,
            r#"{"every_minutes":60.5}"#,
            r#"{"tolerance_minutes":-1}"#,
            r#"{"every_minutes":30,"tolerance_minutes":31}"#,
            r#"{"tolerance_minutes":61}"#,
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_sites() {
        let m = Manifest::parse(
            r#"{"settings":[
                {"key":"url","label":"Feed","type":"site","default":""},
                {"key":"other","label":"Other","type":"site","default":"https://News.Example.com/rss.xml"}]}"#,
        )
        .unwrap();
        // Empty is allowed (not set yet); a good address is kept as given.
        let kept = m.check(&map(r#"{"url":"https://feeds.example.org/a.xml?x=1","other":""}"#)).unwrap();
        assert_eq!(to_string(&kept), r#"{"url":"https://feeds.example.org/a.xml?x=1","other":""}"#);
        assert_eq!(m.check(&map(r#"{"url":""}"#)).unwrap(), Value::map(), "the default is dropped");
        for bad in [
            r#"{"url":"http://feeds.example.org/a.xml"}"#,
            r#"{"url":"feeds.example.org"}"#,
            r#"{"url":"https://127.0.0.1/a"}"#,
            r#"{"url":"https://localhost/a"}"#,
            r#"{"url":"https://192.168.1.1.example.com:8443/a"}"#,
            r#"{"url":"https://example.com:8443/a"}"#,
            r#"{"url":"https://user@example.com/a"}"#,
            r#"{"url":"https://exam ple.com/a"}"#,
            r#"{"url":"https://nodot/a"}"#,
            r#"{"url":5}"#,
        ] {
            assert!(m.check(&map(bad)).is_err(), "{bad}");
        }
        assert!(m.check(&map(&format!(r#"{{"url":"https://example.com/{}"}}"#, "a".repeat(200)))).is_err());
        // The hosts a source may contact come from its sites, lower case, once each.
        let resolved = m.resolve(&map(r#"{"url":"https://Feeds.example.org/a.xml"}"#));
        assert_eq!(m.site_hosts(&resolved), ["feeds.example.org", "news.example.com"]);
        let same = m.resolve(&map(r#"{"url":"https://news.example.com/a","other":"https://news.example.com/b"}"#));
        assert_eq!(m.site_hosts(&same), ["news.example.com"]);
        assert!(m.site_hosts(&m.resolve(&map(r#"{"other":""}"#))).is_empty());
        assert_eq!(m.describe()[0].get("type").and_then(Value::as_str), Some("site"));
        // A bad default is refused when the manifest is read.
        for bad in [
            r#"{"settings":[{"key":"u","label":"U","type":"site","default":"http://x.example.com"}]}"#,
            r#"{"settings":[{"key":"u","label":"U","type":"site"}]}"#,
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(site_host("https://A.b.example/x").unwrap(), "a.b.example");
        // The owner may point a site at the local network; a script's own default may not.
        let local = m.check(&map(r#"{"url":"http://192.168.1.5:8123"}"#)).unwrap();
        assert_eq!(m.site_hosts(&m.resolve(&local)), ["http://192.168.1.5:8123", "news.example.com"]);
        assert!(Manifest::parse(
            r#"{"settings":[{"key":"u","label":"U","type":"site","default":"https://printer.local/"}]}"#
        )
        .is_err());
    }

    #[test]
    fn reads_hosts() {
        let m = Manifest::parse(r#"{"hosts":["api.example.com","feeds.example.org"]}"#).unwrap();
        assert_eq!(m.hosts, ["api.example.com", "feeds.example.org"]);
        assert!(Manifest::parse("{}").unwrap().hosts.is_empty());
        for bad in [
            r#"{"hosts":"api.example.com"}"#,
            r#"{"hosts":["API.example.com"]}"#,
            r#"{"hosts":["*.example.com"]}"#,
            r#"{"hosts":["example.com:8443"]}"#,
            r#"{"hosts":["https://example.com"]}"#,
            r#"{"hosts":["example.com/path"]}"#,
            r#"{"hosts":["localhost"]}"#,
            r#"{"hosts":["printer.local"]}"#,
            r#"{"hosts":["192.168.1.10"]}"#,
            r#"{"hosts":["single"]}"#,
            r#"{"hosts":[".example.com"]}"#,
            r#"{"hosts":["a..example.com"]}"#,
            r#"{"hosts":["-a.example.com"]}"#,
            r#"{"hosts":["a.example.com","a.example.com"]}"#,
            r#"{"hosts":[5]}"#,
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad}");
        }
        let nine: Vec<String> = (0..9).map(|i| format!(r#""h{i}.example.com""#)).collect();
        assert!(Manifest::parse(&format!(r#"{{"hosts":[{}]}}"#, nine.join(","))).is_err());
    }

    #[test]
    fn reads_kinds_and_inputs() {
        let m = Manifest::parse(
            r#"{"provides":"inventory/1","inputs":[{"name":"stock","label":"Stock list","accepts":"inventory/1"}]}"#,
        )
        .unwrap();
        assert_eq!(m.provides.as_deref(), Some("inventory/1"));
        assert_eq!(m.inputs[0].accepts, "inventory/1");
        assert_eq!(m.describe_inputs()[0].get("name").and_then(Value::as_str), Some("stock"));
        assert!(m.describe_inputs()[0].get("optional").is_none());
        for ok in ["inventory/1", "feed-items/12", "a/0"] {
            assert!(valid_kind(ok), "{ok}");
        }
        for bad in ["inventory", "/1", "Inventory/1", "1a/1", "a/", "a/x", "a/1234", "a b/1", "a/1/2", ""] {
            assert!(!valid_kind(bad), "{bad}");
        }
        for bad in [
            r#"{"provides":"inventory"}"#,
            r#"{"provides":5}"#,
            r#"{"inputs":"x"}"#,
            r#"{"inputs":[{"label":"L","accepts":"a/1"}]}"#,
            r#"{"inputs":[{"name":"Bad","label":"L","accepts":"a/1"}]}"#,
            r#"{"inputs":[{"name":"a","accepts":"a/1"}]}"#,
            r#"{"inputs":[{"name":"a","label":"L"}]}"#,
            r#"{"inputs":[{"name":"a","label":"L","accepts":"nope"}]}"#,
            r#"{"inputs":[{"name":"a","label":"L","accepts":"a/1","optional":"yes"}]}"#,
            r#"{"inputs":[{"name":"a","label":"L","accepts":"a/1"},{"name":"a","label":"M","accepts":"b/1"}]}"#,
        ] {
            assert!(Manifest::parse(bad).is_err(), "{bad}");
        }
        let five: Vec<String> = (0..5).map(|i| format!(r#"{{"name":"i{i}","label":"L","accepts":"a/1"}}"#)).collect();
        assert!(Manifest::parse(&format!(r#"{{"inputs":[{}]}}"#, five.join(","))).is_err());
    }

    #[test]
    fn resolves_for_drawing() {
        let m = Manifest::parse(DAYS).unwrap();
        let all = m.resolve(&Value::map());
        assert_eq!(to_string(&all), r#"{"days":6,"icons":true,"units":"C","title":""}"#);
        // Given values win; a number out of range is pulled in; anything else bad falls back.
        let given = map(r#"{"days": 99, "icons": "yes", "units": "F", "title": "Hi", "stray": 1}"#);
        assert_eq!(to_string(&m.resolve(&given)), r#"{"days":6,"icons":true,"units":"F","title":"Hi"}"#);
        assert_eq!(to_string(&m.resolve(&map(r#"{"days": 0}"#))), r#"{"days":1,"icons":true,"units":"C","title":""}"#);
        assert_eq!(
            to_string(&m.resolve(&map(r#"{"days": 3.0}"#))),
            r#"{"days":3,"icons":true,"units":"C","title":""}"#
        );
        assert_eq!(to_string(&m.resolve(&Value::Nil)), to_string(&all));
        assert_eq!(Manifest::default().resolve(&map(r#"{"a":1}"#)), Value::map());
    }

    #[test]
    fn checks_what_people_send() {
        let m = Manifest::parse(DAYS).unwrap();
        // Defaults are dropped, the rest keeps the manifest's order.
        let kept = m.check(&map(r#"{"title": "Hi", "icons": true, "days": 3, "units": "C"}"#)).unwrap();
        assert_eq!(to_string(&kept), r#"{"days":3,"title":"Hi"}"#);
        assert_eq!(m.check(&Value::Nil).unwrap(), Value::map());
        assert_eq!(m.check(&map("{}")).unwrap(), Value::map());
        for (bad, why) in [
            (r#"{"days": 0}"#, "whole number from 1 to 6"),
            (r#"{"days": 7}"#, "whole number from 1 to 6"),
            (r#"{"days": 2.5}"#, "whole number"),
            (r#"{"days": "3"}"#, "whole number"),
            (r#"{"icons": 1}"#, "true or false"),
            (r#"{"units": "K"}"#, "one of C, F"),
            (r#"{"title": "too long!!"}"#, "up to 8"),
            (r#"{"title": "tab\there"}"#, "plain text"),
            (r#"{"title": 5}"#, "plain text"),
            (r#"{"nothing": 1}"#, "no setting called \"nothing\""),
            (r#"[1]"#, "must be an object"),
        ] {
            let err = m.check(&map(bad)).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        assert!(Manifest::default().check(&map(r#"{"a":1}"#)).is_err());
    }

    fn to_string(value: &Value) -> String {
        opentabula_core::json::to_json(value)
    }

    #[test]
    fn an_update_carries_on_only_secrets_it_still_has_as_the_same_kind() {
        let read =
            |settings: &str| Manifest::parse(&format!(r#"{{"provides":"a/1","settings":[{settings}]}}"#)).unwrap();
        let token = r#"{"key":"token","label":"T","type":"secret_text"}"#;
        let url = r#"{"key":"url","label":"U","type":"secret_site"}"#;
        let url_as_text = r#"{"key":"url","label":"U","type":"secret_text"}"#;
        let more = r#"{"key":"extra","label":"E","type":"secret_text"}"#;
        let old = read(&format!("{token},{url}"));
        assert_eq!(read(&format!("{token},{url},{more}")).secrets_carried_from(&old), ["token", "url"]);
        assert_eq!(read(url).secrets_carried_from(&old), ["url"]);
        assert_eq!(read(&format!("{token},{url_as_text}")).secrets_carried_from(&old), ["token"]);
        assert!(read("").secrets_carried_from(&old).is_empty());
    }

    #[test]
    fn hosts_open_only_with_the_choice_that_needs_them() {
        let bins = Manifest::parse(include_str!("../../../layouts/sources/bin-days.json")).unwrap();
        let hosts = |given: &str| bins.open_hosts(&bins.resolve(&map(given)));
        assert_eq!(hosts(r#"{"mode":"Look up my address"}"#), ["bindays.au"]);
        for closed in ["{}", r#"{"mode":"Type them in"}"#, r#"{"mode":"nonsense"}"#] {
            assert!(hosts(closed).is_empty(), "{closed}");
        }
        assert!(bins.secret_is_sensitive("address") && !bins.secret_is_sensitive("day"));
        assert!(Manifest::parse(r#"{"settings":[{"key":"a","label":"A","type":"bool","default":true,"sensitive":true}]}"#).is_err());
        // Where to find a value, for the forms, and a choice that has to be made.
        let described = bins.describe();
        assert_eq!(described[0].get("ask"), Some(&Value::Bool(true)));
        assert_eq!(described[0].get("help_url").and_then(Value::as_str), Some("https://bindays.au"));
        for wrong in [r#""ask":true"#, r#""help":4"#, r#""help":"a\nb""#, r#""help_url":"http://example.com""#, r#""help_url":"https://192.168.1.1/""#] {
            let text = format!(r#"{{"settings":[{{"key":"a","label":"A","type":"bool","default":true,{wrong}}}]}}"#);
            assert!(Manifest::parse(&text).is_err(), "{wrong}");
        }
        assert!(bins.applies("day", &map(r#"{"mode":"Type them in"}"#)) && !bins.applies("day", &map("{}")));
        assert_eq!(Manifest::parse(r#"{"hosts":["a.example.com"]}"#).unwrap().open_hosts(&Value::map()), ["a.example.com"]);
        for wrong in [r#"{"mode":"Fly"}"#, r#"{"other":"A"}"#, "{}", "true"] {
            let text = format!(
                r#"{{"hosts_when":{wrong},"settings":[{{"key":"mode","label":"M","type":"choice","options":["A","B"],"default":"A"}}]}}"#
            );
            assert!(Manifest::parse(&text).is_err(), "{wrong}");
        }
    }
}
