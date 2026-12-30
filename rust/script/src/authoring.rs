//! Writing a package in the browser, against the device or the emulator (the `/code` page,
//! docs/app-contract.md, "Writing a package on the device"): a draft is the text of a
//! package's files. It is built into the same stored ZIP the package store keeps, previewed,
//! and installed like any package. A draft has a source (which fetches), a widget (which
//! draws) or both. A preview never reaches the network or real private data: the source's
//! requests are answered from text in the request, and the widget sees a made-up calendar.
//! Sources that serve pages or take pushes, and libraries, are refused.

use std::cell::RefCell;

use opentabula_core::encoding::base64;
use opentabula_core::ical::{CalendarReader, CalendarWindow};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;
use opentabula_core::{dates, zip};

use crate::fetch::{FetchEnv, HttpReply};
use crate::manifest::{normalize_secret_site, normalize_secret_text, Kind, Manifest};
use crate::package::{self, Package, PackageKind, Part};
use crate::scene::{self, Placed, SourceSpec, BUILTIN_SLOTS};
use crate::CLOCK;
use crate::{run_fetch, Context, Limits, ZoneName};

/// The most of a previewed data set sent back, as JSON text.
const MAX_SHOWN_DATA: usize = 16 * 1024;
/// The most text a draft's files hold together.
pub const MAX_TEXT: usize = 32 * 1024;
const MAX_FILES: usize = 8;
/// The largest request body that carries a draft (its text, escaped as JSON, and a
/// preview's sample data).
pub const MAX_BODY: usize = 64 * 1024;

fn entries<'a>(value: &'a Value, what: &str) -> Result<&'a [(String, Value)], String> {
    match value {
        Value::Map(entries) => Ok(entries),
        _ => Err(format!("{what} is an object")),
    }
}

fn request(body: &str) -> Result<Value, String> {
    from_json(body).ok_or_else(|| "not JSON".to_string())
}

/// Builds the package of a request `{"files": {NAME: TEXT, ...}}`: the archive and what it
/// reads back as.
pub fn build(body: &str) -> Result<(Vec<u8>, Package), String> {
    build_value(&request(body)?)
}

fn build_value(request: &Value) -> Result<(Vec<u8>, Package), String> {
    let files = entries(request.get("files").ok_or("there are no \"files\"")?, "\"files\"")?;
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("a package written here has 1 to {MAX_FILES} files"));
    }
    let mut list: Vec<(&str, &[u8])> = Vec::new();
    let mut total = 0;
    for (name, text) in files {
        let text = text.as_str().ok_or_else(|| format!("{name}: its text is a string"))?;
        total += text.len();
        if list.iter().any(|(n, _)| n == name) {
            return Err(format!("{name} is there twice"));
        }
        list.push((name.as_str(), text.as_bytes()));
    }
    if total > MAX_TEXT {
        return Err(format!("the files are over {} KB together", MAX_TEXT / 1024));
    }
    // The same files give the same bytes, whatever order they came in.
    list.sort_by_key(|(name, _)| (*name != "manifest.json", *name));
    let bytes = zip::write(&list)?;
    let package = package::parse(&bytes)?;
    writable(&package)?;
    Ok((bytes, package))
}

/// Whether a package is of the sort the editor writes and opens.
pub fn writable(package: &Package) -> Result<(), String> {
    if package.kind != PackageKind::Widget {
        return Err("libraries cannot be written here: only a source, a widget or both".into());
    }
    if let Some(source) = &package.source {
        if source.pages.is_some() || source.manifest.push {
            return Err("only a source that fetches can be written here: leave out \"pages\" and \"push\"".into());
        }
        if source.entry.is_empty() {
            return Err("source: it has an \"entry\", the Lua that fetches".into());
        }
    }
    if package.approval(None, false, &[], true).is_none() {
        return Err("the panel cannot show everything this asks for: use fewer or shorter hosts and secrets".into());
    }
    Ok(())
}

/// Days since 1970 as an iCalendar date.
fn ics_date(day: i64) -> String {
    let c = dates::civil_from_days(day);
    format!("{:04}{:02}{:02}", c.year, c.month, c.day)
}

/// A made-up calendar around today, in the shape of the `cal` slot. A preview never draws
/// the real one. `None` without a clock.
fn sample_calendar(context: &Context) -> Option<Value> {
    if context.local_time == 0 {
        return None;
    }
    let today = context.local_time.div_euclid(86_400);
    let (d0, d1, d2, d3) = (ics_date(today), ics_date(today + 1), ics_date(today + 2), ics_date(today + 3));
    let event = |uid: u32, when: String, title: &str| {
        format!("BEGIN:VEVENT\r\nUID:sample-{uid}\r\n{when}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\n")
    };
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    text += &event(1, format!("DTSTART:{d0}T093000\r\nDTEND:{d0}T100000"), "Sample: team catch-up");
    text += &event(2, format!("DTSTART:{d0}T233000\r\nDTEND:{d0}T235900"), "Sample: late call");
    text += &event(3, format!("DTSTART;VALUE=DATE:{d1}\r\nDTEND;VALUE=DATE:{d2}"), "Sample: bins out");
    text += &event(4, format!("DTSTART:{d2}T123000\r\nDTEND:{d2}T133000\r\nLOCATION:Cafe"), "Sample: lunch");
    text += &event(5, format!("DTSTART:{d3}T180000\r\nDTEND:{d3}T200000"), "Sample: a much longer event title");
    text += "END:VCALENDAR\r\n";
    let window = CalendarWindow {
        now_utc: context.local_time - context.utc_offset,
        utc_offset: context.utc_offset,
        zone: context.zone.as_str().to_string(),
        days: 8,
    };
    let mut reader = CalendarReader::new(window);
    reader.feed(text.as_bytes());
    let mut calendar = reader.finish()?;
    calendar.set("updated", "09:00").set("stale", false);
    Some(calendar)
}

/// The slots a preview draws with: the host's, with its calendar replaced by the made-up one.
pub fn preview_slots(slots: &Value, context: &Context) -> Value {
    let mut out = match slots {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| k != "cal").cloned().collect()),
        _ => Value::map(),
    };
    if let Some(calendar) = sample_calendar(context) {
        out.set("cal", calendar);
    }
    out
}

/// The preview box in grid cells: `"cells": [columns, rows]` (1 to 20 each), or `"size"` in
/// blocks of 5 cells (1 to 4 each), or the smallest the widget allows.
fn size_of(request: &Value, manifest: &Manifest) -> Result<(usize, usize), String> {
    let (c0, r0) = manifest.smallest_cells(scene::BLOCK);
    let (key, scale, most) =
        if request.get("cells").is_some() { ("cells", 1, scene::COLUMNS) } else { ("size", scene::BLOCK, 4) };
    let Some(size) = request.get(key) else { return Ok((c0, r0)) };
    let pair: Vec<i64> = size.items().iter().filter_map(Value::as_int).collect();
    match pair[..] {
        [c, r] if (1..=most as i64).contains(&c) && (1..=most as i64).contains(&r) => {
            let (c, r) = (c as usize * scale, r as usize * scale);
            if c < c0 || r < r0 {
                return Err(format!("the widget says it needs at least {} x {} pixels", c0 * scene::CELL_W, r0 * scene::CELL_H));
            }
            Ok((c, r))
        }
        _ => Err(format!("\"{key}\" is [columns, rows], each 1 to {most}")),
    }
}

/// The made-up answers of `"http": {URL: BODY or {status?, headers?, body?}}`.
fn made_up_replies(value: &Value) -> Result<Vec<(String, HttpReply)>, String> {
    let mut out = Vec::new();
    for (url, answer) in entries(value, "\"source.http\"")? {
        let reply = match answer {
            Value::Str(body) => HttpReply { status: 200, body: body.clone().into_bytes(), headers: Vec::new() },
            Value::Map(fields) => {
                let known = ["status", "headers", "body"];
                if let Some((key, _)) = fields.iter().find(|(k, _)| !known.contains(&k.as_str())) {
                    return Err(format!("{url}: unknown key {key:?} (status, headers, body)"));
                }
                let status = match answer.get("status") {
                    None => 200,
                    Some(s) => s
                        .as_int()
                        .filter(|n| (100..=599).contains(n))
                        .ok_or(format!("{url}: a status is 100 to 599"))? as u16,
                };
                let mut headers = Vec::new();
                if let Some(given) = answer.get("headers") {
                    for (name, v) in entries(given, "\"headers\"")? {
                        let v = v.as_str().ok_or(format!("{url}: header {name} is a string"))?;
                        headers.push((name.clone(), v.to_string()));
                    }
                }
                // A body that is not a string is sent as the JSON it is.
                let body = answer.get("body").map(|v| v.as_str().map_or_else(|| to_json(v), str::to_string));
                HttpReply { status, body: body.unwrap_or_default().into_bytes(), headers }
            }
            _ => return Err(format!("{url}: the answer is the body as a string, or {{status, headers, body}}")),
        };
        out.push((url.clone(), reply));
    }
    Ok(out)
}

/// Checks the made-up secrets of a preview as the device checks a typed one.
fn check_secrets(manifest: &Manifest, given: &Value) -> Result<(), String> {
    for (key, value) in entries(given, "\"source.secrets\"")? {
        let text = value.as_str().unwrap_or("");
        let fits = match manifest.settings.iter().find(|s| s.key == *key).map(|s| &s.kind) {
            Some(Kind::Secret) => normalize_secret_site(text).is_some(),
            Some(Kind::SecretText) => normalize_secret_text(text).is_some(),
            _ => return Err(format!("source.secrets: {key} is not a secret setting")),
        };
        if !fits {
            return Err(format!("source.secrets: {key} is not one the device would take"));
        }
    }
    Ok(())
}

/// What a previewed fetch made: the reply's `source` object, and the data set.
struct Fetched {
    ok: bool,
    status: String,
    log: String,
    reply: Value,
    data: Value,
}

/// Runs the draft source's `fetch(ctx)` once, with the network replaced by the request's own
/// answers. The data set it starts from and any secrets are the request's: nothing kept on
/// the device is read, and a fetch has no slots.
fn preview_source(
    request: &Value,
    package: &Package,
    part: &Part,
    context: Context,
    installed: &[Package],
    builtin_library: &dyn Fn(&str) -> Option<String>,
) -> Result<Fetched, String> {
    let given = request.get("source").cloned().unwrap_or_else(Value::map);
    let known = ["settings", "secrets", "http", "data"];
    if let Some((key, _)) = entries(&given, "\"source\"")?.iter().find(|(k, _)| !known.contains(&k.as_str())) {
        return Err(format!("source: unknown key {key:?} (settings, secrets, http, data)"));
    }
    let part_of = |key: &str| given.get(key).cloned().unwrap_or_else(Value::map);
    let (settings, secrets, data) = (part_of("settings"), part_of("secrets"), part_of("data"));
    entries(&settings, "\"source.settings\"")?;
    entries(&data, "\"source.data\"")?;
    check_secrets(&part.manifest, &secrets)?;
    let replies = made_up_replies(&part_of("http"))?;
    let (lat, lon, place) = Manifest::SAMPLE_LOCATION;
    let resolved = part.manifest.with_location(part.manifest.resolve_with_secrets(&settings, &secrets), lat, lon, place);
    let mut hosts = part.manifest.hosts.clone();
    hosts.extend(part.manifest.site_hosts(&resolved));

    let asked = RefCell::new(Vec::new());
    let answer = |url: &str, _: &[(String, String)]| -> Result<HttpReply, String> {
        asked.borrow_mut().push(url.to_string());
        match replies.iter().find(|(u, _)| u == url) {
            Some((_, r)) => Ok(HttpReply { status: r.status, body: r.body.clone(), headers: r.headers.clone() }),
            None => Err("no made-up answer for this address (a preview does not use the network)".into()),
        }
    };
    let library =
        |name: &str| builtin_library(name).or_else(|| package::library_for(package, installed, name).map(String::from));
    let env = FetchEnv { hosts: &hosts, http: &answer };
    // The web server waits, so a preview gets a draw run's time, not a real fetch's.
    let limits = Limits::default();
    let out = run_fetch(&part.lua, &part.entry, &data, &resolved, &env, context, limits, Some(&library));

    let status = if out.outcome.ok {
        format!("ok, {} ms, {} bytes", out.outcome.milliseconds, out.outcome.peak_memory)
    } else {
        format!("{} (the data set is unchanged)", out.outcome.error.trim_end())
    };
    let log = out.outcome.log.trim_end().to_string();
    let mut shown = to_json(&out.data);
    if shown.len() > MAX_SHOWN_DATA {
        let end = (0..=MAX_SHOWN_DATA).rev().find(|&i| shown.is_char_boundary(i)).unwrap_or(0);
        shown.truncate(end);
        shown.push_str("... (cut)");
    }
    let requests: Vec<Value> = asked.into_inner().into_iter().map(Value::from).collect();
    let mut reply = Value::map();
    reply
        .set("ok", out.outcome.ok)
        .set("status", status.as_str())
        .set("log", log.as_str())
        .set("requests", requests)
        .set("data", shown);
    Ok(Fetched { ok: out.outcome.ok, status, log, reply, data: out.data })
}

/// A data set as a widget gets it: without the source's own `_` values.
fn public_part(data: &Value) -> Value {
    match data {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| !k.starts_with('_')).cloned().collect()),
        other => other.clone(),
    }
}

/// Tries a draft: `{"files": ..., "source": {settings, secrets, http, data}, "size": [c, r],
/// "settings": {...}, "data": {INPUT: DATA SET}}`, all but the files optional. A source
/// half is run first, its requests answered from `source.http`. A widget half is then
/// drawn; `slots` are the host's, and the calendar among them is never drawn. Sample data
/// for an input comes from `data`, else from what the draft's own source just made if the
/// input accepts its kind, else from the built-in slot of that kind. `installed` and
/// `builtin_library` give `require` what the draft would get once installed. The reply is
/// `{ok, status, log, id, version, permissions, hash}`, with `source: {ok, status, log,
/// requests, data}` for a source half, and `image`, `box` and `inputs` for a widget half
/// (`image` is the whole 800 x 480 frame with the widget top left, `box` its size in pixels,
/// `inputs` each slot it read with what it got). `log` holds what each half printed, by half.
pub fn preview(
    body: &str,
    slots: &Value,
    context: Context,
    installed: &[Package],
    builtin_library: &dyn Fn(&str) -> Option<String>,
) -> Result<Value, String> {
    let request = request(body)?;
    let (_, package) = build_value(&request)?;
    let fetched = match &package.source {
        Some(part) => Some(preview_source(&request, &package, part, context, installed, builtin_library)?),
        None => None,
    };
    let mut out = Value::map();
    let mut ok = fetched.as_ref().is_none_or(|f| f.ok);
    let mut status = fetched.as_ref().map(|f| format!("source: {}", f.status));
    let mut logs: Vec<(&str, String)> = fetched.iter().map(|f| ("source", f.log.clone())).collect();
    if let Some(part) = &package.widget {
        let made = fetched.as_ref().and_then(|f| {
            let kind = package.source.as_ref()?.manifest.provides.clone()?;
            Some((kind, public_part(&f.data)))
        });
        let drawn = preview_widget(&request, &package, part, made, slots, context, installed, builtin_library)?;
        ok &= drawn.ok;
        status = Some(match status {
            Some(source) => format!("{source}\nwidget: {}", drawn.status),
            None => drawn.status,
        });
        out.set("image", drawn.image).set("box", drawn.size).set("inputs", drawn.inputs);
        logs.push(("widget", drawn.log));
    }
    if let Some(fetched) = fetched {
        out.set("source", fetched.reply);
    }
    // What the code printed, each half's under its name.
    let mut log = Value::map();
    for (half, text) in logs.into_iter().filter(|(_, text)| !text.is_empty()) {
        log.set(half, text);
    }
    out.set("log", log);
    out.set("ok", ok)
        .set("status", status.unwrap_or_default())
        .set("id", package.id.as_str())
        .set("version", package.version.as_str())
        .set("permissions", package.permissions().into_iter().map(Value::from).collect::<Vec<_>>())
        .set("hash", package.hash.as_str());
    Ok(out)
}

/// Made-up data of a kind, so a widget with no source still draws something to look at in a
/// preview. Never used on the device itself. The same files feed the emulator's previews.
pub fn sample_for_kind(kind: &str) -> Option<Value> {
    let text = match kind {
        "feed-items/1" => include_str!("../../../tests/fixtures/data/news.json"),
        "inventory/1" => include_str!("../../../tests/fixtures/data/inventory.json"),
        "bookings/1" => include_str!("../../../tests/fixtures/data/bookings.json"),
        "note/1" => include_str!("../../../tests/fixtures/data/sticky.json"),
        "readings/1" => include_str!("../../../tests/fixtures/data/home.json"),
        "weather/1" => include_str!("../../../tests/fixtures/data/forecast.json"),
        "air-quality/1" => include_str!("../../../tests/fixtures/data/air.json"),
        "fire-danger/1" => include_str!("../../../tests/fixtures/data/fire.json"),
        "bin-days/1" => include_str!("../../../tests/fixtures/data/bins.json"),
        _ => return None,
    };
    from_json(text)
}

/// For a preview of a scene: an input linked to nothing reads made-up data of its kind, when
/// there is some. The sample goes in `data` under `sample:KIND`, and the widget is linked to it. With the
/// time, its dates are moved so that it is of today. An optional input is left alone once the
/// widget has settings of its own, which are what the owner then wants to see.
pub fn add_sample_inputs(
    placed: &mut [Placed],
    data: &mut Value,
    context: &Context,
    manifests: &dyn Fn(&str) -> Option<String>,
) {
    let today = context.local_time.div_euclid(86_400);
    let later = if context.local_time == 0 { 0 } else { today - sample_context().local_time.div_euclid(86_400) };
    for p in placed.iter_mut() {
        let Some(manifest) = manifests(&p.script).and_then(|text| Manifest::parse(&text).ok()) else { continue };
        let own = manifest.resolve(&p.settings) != manifest.resolve(&Value::map());
        for input in &manifest.inputs {
            if p.inputs.iter().any(|(name, _)| *name == input.name) || (input.optional && own) || !input.sample {
                continue;
            }
            let Some(mut sample) = sample_for_kind(&input.accepts) else { continue };
            move_dates(&mut sample, later);
            let id = format!("sample:{}", input.accepts);
            data.set(&id, sample);
            p.inputs.push((input.name.clone(), id));
        }
    }
}

/// Every text that starts with a date, moved by so many days.
fn move_dates(value: &mut Value, days: i64) {
    match value {
        Value::Str(text) if days != 0 => {
            if let Some(date) = dates::parse_date(text).and_then(|d| dates::format_date(d + days)) {
                text.replace_range(..10, &date);
            }
        }
        Value::List(items) => items.iter_mut().for_each(|v| move_dates(v, days)),
        Value::Map(entries) => entries.iter_mut().for_each(|(_, v)| move_dates(v, days)),
        _ => {}
    }
}

/// For a preview of a scene not yet on the device (a ready-made one): a source that has
/// fetched nothing reads made-up data of the kind it provides, when there is some.
fn add_sample_sources(sources: &[SourceSpec], data: &mut Value, manifests: &dyn Fn(&str) -> Option<String>) {
    for spec in sources {
        if data.get(&spec.id).is_some() {
            continue;
        }
        let provides = manifests(&spec.script).and_then(|text| Manifest::parse(&text).ok()).and_then(|m| m.provides);
        if let Some(sample) = provides.as_deref().and_then(sample_for_kind) {
            data.set(&spec.id, sample);
        }
    }
}

/// Everything a preview draws from when it shows samples.
pub struct MadeUp {
    pub slots: Value,
    pub data: Value,
    pub context: Context,
}

/// The day the made-up data sets are of: Saturday 28 November 2026, 09:00 in Melbourne.
fn sample_context() -> Context {
    Context {
        local_time: 1_795_856_400,
        utc_offset: 39_600,
        zone: ZoneName::new("Australia/Melbourne"),
        battery_volts: 3.98,
        battery_percent: 82,
        ..Default::default()
    }
}

/// Whether a scene sent for a preview is to be drawn with samples: `"sample": true`, or
/// `"auto"` while the device has no clock, which is before it was ever online.
pub fn wants_samples(scene: &Value, context: &Context) -> bool {
    match scene.get("sample") {
        Some(Value::Bool(on)) => *on,
        Some(Value::Str(mode)) => mode == "auto" && context.local_time == 0,
        _ => false,
    }
}

/// Samples for every widget and source of a scene: nothing of the device's own, not even its
/// clock, so that the parts agree on the day and nothing private can show.
pub fn made_up(sources: &[SourceSpec], placed: &mut [Placed], manifests: &dyn Fn(&str) -> Option<String>) -> MadeUp {
    let context = sample_context();
    let mut slots = preview_slots(&Value::map(), &context);
    slots.set("sensors", from_json(include_str!("../../../tests/fixtures/sensors.json")).unwrap_or_else(Value::map));
    let mut page = Value::map();
    page.set("on", true)
        .set("title", "Sample page")
        .set("host", "192.168.1.50")
        .set("path", "/apps/sample/")
        .set("url", "http://192.168.1.50/apps/sample/");
    slots.set("page", page);
    let mut data = Value::map();
    add_sample_sources(sources, &mut data, manifests);
    add_sample_inputs(placed, &mut data, &context, manifests);
    MadeUp { slots, data, context }
}

struct Drawn {
    ok: bool,
    status: String,
    log: String,
    /// Each slot the widget asked for, with what it got (nil if nothing).
    inputs: Value,
    image: String,
    size: Vec<Value>,
}

#[allow(clippy::too_many_arguments)]
fn preview_widget(
    request: &Value,
    package: &Package,
    part: &Part,
    made: Option<(String, Value)>,
    slots: &Value,
    context: Context,
    installed: &[Package],
    builtin_library: &dyn Fn(&str) -> Option<String>,
) -> Result<Drawn, String> {
    let size = size_of(request, &part.manifest)?;
    let settings = request.get("settings").cloned().unwrap_or_else(Value::map);
    entries(&settings, "\"settings\"")?;
    let samples = request.get("data").cloned().unwrap_or_else(Value::map);
    entries(&samples, "\"data\"")?;

    let mut slots = preview_slots(slots, &context);
    let public = slots.clone();
    for input in &part.manifest.inputs {
        let set = samples.get(&input.name).cloned().unwrap_or_else(|| {
            if let Some((_, data)) = made.as_ref().filter(|(kind, _)| *kind == input.accepts) {
                return data.clone();
            }
            let built_in = BUILTIN_SLOTS.iter().find(|(_, kind)| *kind == input.accepts);
            built_in
                .and_then(|(id, _)| public.get(id).cloned())
                .or_else(|| sample_for_kind(&input.accepts))
                .unwrap_or(Value::Nil)
        });
        slots.set(&input.name, set);
    }

    let placed = Placed {
        script: scene::package_script_name(&package.id, scene::PackagePart::Widget),
        at: (0, 0),
        size,
        settings,
        inputs: Vec::new(),
        border: String::new(),
    };
    let source = |_: &str| Some(part.lua.clone());
    let manifests = |_: &str| Some(part.manifest_text.clone());
    let library = |_: &str, name: &str| {
        builtin_library(name).or_else(|| package::library_for(package, installed, name).map(String::from))
    };
    let mut frame = vec![0xFF; opentabula_core::canvas::FRAME_BYTES];
    let outcome = scene::draw(
        std::slice::from_ref(&placed),
        &mut frame,
        &slots,
        &Value::map(),
        context,
        Limits::default(),
        &source,
        &manifests,
        Some(&library),
    );
    let status = if outcome.ok {
        format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
    } else {
        outcome.error.trim_end().to_string()
    };
    let mut inputs = Value::map();
    for name in outcome.read.iter().filter(|n| *n != CLOCK) {
        inputs.set(name, slots.get(name).cloned().unwrap_or(Value::Nil));
    }
    Ok(Drawn {
        ok: outcome.ok,
        status,
        log: outcome.log.trim_end().to_string(),
        inputs,
        image: format!("data:image/png;base64,{}", base64(&encode_png(&frame))),
        size: vec![Value::from((size.0 * scene::CELL_W) as i64), Value::from((size.1 * scene::CELL_H) as i64)],
    })
}

/// What `/code/open` was asked for.
#[derive(Debug, PartialEq)]
pub enum Open {
    /// `{}`: the names that can be opened.
    List,
    /// `{"widget": NAME}`: a copy of a built-in widget, as a new package.
    Widget(String),
    /// `{"source": NAME}`: a copy of a built-in source, as a new package.
    Source(String),
    /// `{"package": ID}`: an installed package.
    Package(String),
    /// `{"library": NAME}`: a built-in library (`require(NAME)`), to read.
    Library(String),
}

pub fn open_request(body: &str) -> Result<Open, String> {
    let request = request(body)?;
    let name = |key: &str| request.get(key).and_then(Value::as_str).map(str::to_string);
    let asked: Vec<_> = ["widget", "source", "package", "library"]
        .into_iter()
        .filter_map(|key| name(key).map(|value| (key, value)))
        .collect();
    Ok(match asked.as_slice() {
        [] => Open::List,
        [("widget", widget)] => Open::Widget(widget.clone()),
        [("source", source)] => Open::Source(source.clone()),
        [("package", package)] => Open::Package(package.clone()),
        [("library", library)] => Open::Library(library.clone()),
        _ => return Err("ask for one \"widget\", \"source\", \"package\" or \"library\"".into()),
    })
}

/// The reply to [`Open::List`]: `{widgets: [NAME], sources: [NAME], packages: [ID], libraries: [NAME]}`.
pub fn list_reply<'a, 'b, 'c, 'd>(
    widgets: impl Iterator<Item = &'a str>,
    sources: impl Iterator<Item = &'b str>,
    packages: impl Iterator<Item = &'c str>,
    libraries: impl Iterator<Item = &'d str>,
) -> Value {
    fn names<'a>(it: impl Iterator<Item = &'a str>) -> Vec<Value> {
        it.map(Value::from).collect()
    }
    let mut out = Value::map();
    out.set("widgets", names(widgets)).set("sources", names(sources)).set("packages", names(packages));
    out.set("libraries", names(libraries));
    out
}

/// The reply to [`Open::Library`]: `{files: {"NAME.lua": TEXT}}`, to read; it is no package.
pub fn library_reply(name: &str, lua: &str) -> Value {
    files_reply(vec![(format!("{name}.lua"), Value::from(lua))])
}

/// Whether a built-in source can be copied into a draft: it only fetches.
pub fn copyable_source(manifest: Option<&str>) -> bool {
    Manifest::parse(manifest.unwrap_or("{}")).is_ok_and(|m| m.fetch && !m.pages && !m.push)
}

fn files_reply(files: Vec<(String, Value)>) -> Value {
    let mut out = Value::map();
    out.set("files", Value::Map(files));
    out
}

/// An installed package as a draft: `{files: {NAME: TEXT}}`.
pub fn open_package(package: &Package) -> Result<Value, String> {
    writable(package)?;
    let mut files = Vec::new();
    for (name, bytes) in &package.files {
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{name} is not text: it cannot be edited here"))?;
        files.push((name.clone(), Value::from(text)));
    }
    Ok(files_reply(files))
}

fn list(items: &[&str]) -> Vec<Value> {
    items.iter().map(|&i| Value::from(i)).collect()
}

const ALL_MODULES: [&str; 5] = ["time/1", "text/1", "json/1", "qr/1", "xml/1"];

/// The draft of a copy: a new package `my-NAME` with one half.
fn copy(name: &str, half: &str, part: Value, entry: &str, lua: &str) -> Value {
    let id: String = format!("my-{}", name.replace('_', "-")).chars().take(32).collect();
    let mut top = Value::map();
    top.set("kind", "widget")
        .set("id", id.trim_end_matches('-'))
        .set("name", format!("My {name}"))
        .set("version", "1.0.0")
        .set(half, part);
    files_reply(vec![("manifest.json".to_string(), Value::from(to_json(&top))), (entry.to_string(), Value::from(lua))])
}

/// A built-in widget copied into a new package `my-NAME`, from its Lua and manifest.
pub fn copy_widget(name: &str, lua: &str, manifest: Option<&str>) -> Result<Value, String> {
    let parsed = Manifest::parse(manifest.unwrap_or("{}")).map_err(|e| format!("{name}: {e}"))?;
    let given = manifest.and_then(from_json).unwrap_or_else(Value::map);
    let min = vec![Value::from(parsed.min_size.0 as i64), Value::from(parsed.min_size.1 as i64)];
    let mut widget = Value::map();
    widget
        .set("entry", "draw.lua")
        .set("sizes", vec![Value::from(min)])
        .set("requires", list(&["core/1", "draw/1", "slots/1"]))
        .set("modules", list(&ALL_MODULES));
    for key in ["inputs", "settings"] {
        if let Some(value) = given.get(key) {
            widget.set(key, value.clone());
        }
    }
    Ok(copy(name, "widget", widget, "draw.lua", lua))
}

/// A built-in source that only fetches, copied into a new package `my-NAME`.
pub fn copy_source(name: &str, lua: &str, manifest: Option<&str>) -> Result<Value, String> {
    if !copyable_source(manifest) {
        return Err(format!("{name}: only a source that just fetches can be copied here"));
    }
    let parsed = Manifest::parse(manifest.unwrap_or("{}")).map_err(|e| format!("{name}: {e}"))?;
    let given = manifest.and_then(from_json).unwrap_or_else(Value::map);
    let online =
        !parsed.hosts.is_empty() || parsed.settings.iter().any(|s| matches!(s.kind, Kind::Site { .. } | Kind::Secret));
    let mut requires = vec!["core/1", "data/1"];
    if online {
        requires.push("http/1");
    }
    let mut source = Value::map();
    source.set("entry", "fetch.lua").set("requires", list(&requires)).set("modules", list(&ALL_MODULES));
    for key in ["title", "provides", "private", "location", "hosts", "hosts_when", "every_minutes", "tolerance_minutes", "settings"] {
        if let Some(value) = given.get(key) {
            source.set(key, value.clone());
        }
    }
    Ok(copy(name, "source", source, "fetch.lua", lua))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{"kind":"widget","id":"mine","name":"Mine","version":"1.0.0",
        "widget":{"entry":"draw.lua","sizes":[[2,1]],"requires":["core/1","draw/1","slots/1"],
        "inputs":[{"name":"agenda","label":"Agenda","accepts":"calendar/1"}]}}"#;

    fn draft(manifest: &str, lua: &str) -> String {
        let mut files = Value::map();
        files.set("draw.lua", lua).set("manifest.json", manifest);
        let mut request = Value::map();
        request.set("files", files);
        to_json(&request)
    }

    fn context() -> Context {
        // 2026-12-05 12:00, local.
        Context { local_time: 1_796_472_000, utc_offset: 36_000, ..Default::default() }
    }

    fn slots_with_a_real_calendar() -> Value {
        from_json(r#"{"cal":{"events":[{"title":"REAL SECRET"}]},"weather":{"temp":20}}"#).unwrap()
    }

    #[test]
    fn builds_the_same_bytes_whatever_the_order() {
        let (bytes, package) = build(&draft(MANIFEST, "function render() end")).unwrap();
        assert_eq!(package.id, "mine");
        let mut files = Value::map();
        files.set("manifest.json", MANIFEST).set("draw.lua", "function render() end");
        let mut request = Value::map();
        request.set("files", files);
        assert_eq!(build(&to_json(&request)).unwrap().0, bytes);
    }

    #[test]
    fn refuses_pages_pushes_libraries_and_oversize() {
        let half = |extra: &str| {
            MANIFEST.replace(
                r#""widget":{"#,
                &format!(r#""source":{{{extra},"provides":"a/1","requires":["data/1"]}},"widget":{{"#),
            )
        };
        for extra in [r#""entry":"draw.lua","push":true"#, r#""entry":"draw.lua","pages":"draw.lua""#, r#""push":true"#]
        {
            assert!(build(&draft(&half(extra), "function render() end")).unwrap_err().contains("fetches"), "{extra}");
        }
        assert!(build(&draft(&half(r#""entry":"draw.lua""#), "function render() end")).is_ok());
        let library = r#"{"kind":"library","id":"l","name":"L","version":"1.0.0","entry":"draw.lua"}"#;
        assert!(build(&draft(library, "return {}")).unwrap_err().contains("libraries"));
        let long = "-".repeat(MAX_TEXT);
        assert!(build(&draft(MANIFEST, &long)).unwrap_err().contains("KB together"));
        assert!(build("{}").unwrap_err().contains("files"));
        assert!(build("nope").unwrap_err().contains("JSON"));
        let hosts: Vec<String> =
            (0..8).map(|i| format!("\"{}{i}.example.com\"", "wide-subdomain-name.".repeat(4))).collect();
        let crowded = half(&format!(r#""entry":"draw.lua","hosts":[{}]"#, hosts.join(",")))
            .replace(r#""requires":["data/1"]"#, r#""requires":["data/1","http/1"]"#);
        assert!(build(&draft(&crowded, "function render() end")).unwrap_err().contains("cannot show"));
    }

    const SOURCE: &str = r#""source":{"entry":"fetch.lua","provides":"count/1","private":true,
        "requires":["data/1","http/1"],"modules":["json/1"],"hosts":["api.example.com"],
        "settings":[{"key":"token","label":"Token","type":"secret_text"}]}"#;
    const WIDGET: &str = r#""widget":{"entry":"draw.lua","sizes":[[1,1]],"requires":["draw/1","slots/1"],
        "inputs":[{"name":"count","label":"Count","accepts":"count/1"}]}"#;
    const FETCH: &str = r#"function fetch(ctx)
        local status, body = http.get("https://api.example.com/n", { Authorization = "Bearer " .. ctx.settings.token })
        if status ~= 200 then data.set("error", status and ("HTTP " .. status) or body) return end
        data.set("n", require("json/1").decode(body).n)
        data.set("_seen", "private working value")
      end"#;
    const DRAW: &str = r#"function render()
        local c = slot("count")
        print("n " .. tostring(c.n) .. " seen " .. tostring(c._seen))
      end"#;

    fn parts(halves: &[&str], files: &[(&str, &str)], extra: &str) -> String {
        let manifest =
            format!(r#"{{"kind":"widget","id":"count","name":"Count","version":"1.0.0",{}}}"#, halves.join(","));
        let mut map = Value::map();
        map.set("manifest.json", manifest);
        for (name, text) in files {
            map.set(name, *text);
        }
        let mut request = from_json(extra).unwrap();
        request.set("files", map);
        to_json(&request)
    }

    fn run(body: &str) -> Value {
        preview(body, &slots_with_a_real_calendar(), context(), &[], &|_| None).unwrap()
    }

    fn text<'a>(value: &'a Value, key: &str) -> &'a str {
        value.get(key).and_then(Value::as_str).unwrap()
    }

    #[test]
    fn a_source_alone_is_tried_against_made_up_answers() {
        let extra = r#"{"source":{"secrets":{"token":"made-up"},"http":{"https://api.example.com/n":"{\"n\":7}"}}}"#;
        let body = parts(&[SOURCE], &[("fetch.lua", FETCH)], extra);
        assert_eq!(build(&body).unwrap().1.id, "count");
        let reply = run(&body);
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{}", text(&reply, "status"));
        assert!(reply.get("image").is_none() && reply.get("box").is_none());
        let source = reply.get("source").unwrap();
        assert_eq!(text(source, "data"), r#"{"n":7,"_seen":"private working value"}"#);
        assert_eq!(to_json(source.get("requests").unwrap()), r#"["https://api.example.com/n"]"#);
        assert!(to_json(reply.get("permissions").unwrap()).contains("api.example.com"));
        // No answer given: the request fails, and is listed so that one can be added.
        let reply = run(&parts(&[SOURCE], &[("fetch.lua", FETCH)], "{}"));
        assert!(text(reply.get("source").unwrap(), "data").contains("does not use the network"));
        // A status and headers of one's own, on a starting data set.
        let extra = r#"{"source":{"data":{"n":1},"http":{"https://api.example.com/n":{"status":503,"body":""}}}}"#;
        let reply = run(&parts(&[SOURCE], &[("fetch.lua", FETCH)], extra));
        assert_eq!(text(reply.get("source").unwrap(), "data"), r#"{"n":1,"error":"HTTP 503"}"#);
    }

    #[test]
    fn a_previewed_source_reaches_only_its_hosts_and_refuses_bad_answers() {
        let other = r#"function fetch() http.get("https://elsewhere.example.org/") end"#;
        let extra = r#"{"source":{"http":{"https://elsewhere.example.org/":"x"}}}"#;
        let reply = run(&parts(&[SOURCE], &[("fetch.lua", other)], extra));
        assert_eq!(reply.get("ok"), Some(&Value::Bool(false)));
        assert!(text(&reply, "status").contains("not an approved host"));
        assert_eq!(to_json(reply.get("source").unwrap().get("requests").unwrap()), "[]");
        for (extra, why) in [
            (r#"{"source":{"http":{"u":1}}}"#, "the body as a string"),
            (r#"{"source":{"http":{"u":{"code":1}}}}"#, "unknown key"),
            (r#"{"source":{"http":{"u":{"status":9}}}}"#, "100 to 599"),
            (r#"{"source":{"secrets":{"nope":"x"}}}"#, "not a secret"),
            (r#"{"source":{"cal":{}}}"#, "unknown key"),
        ] {
            let body = parts(&[SOURCE], &[("fetch.lua", FETCH)], extra);
            let err = preview(&body, &Value::map(), context(), &[], &|_| None).unwrap_err();
            assert!(err.contains(why), "{why}: {err}");
        }
    }

    #[test]
    fn a_previewed_source_cannot_read_slots() {
        let peek = r#"function fetch() data.set("peek", slot("cal")) end"#;
        let reply = run(&parts(&[SOURCE], &[("fetch.lua", peek)], "{}"));
        assert!(text(&reply, "status").contains("unknown global 'slot'"));
        assert!(!to_json(&reply).contains("REAL SECRET"));
    }

    #[test]
    fn both_halves_are_tried_together_and_each_alone_fits_a_scene() {
        let files = [("fetch.lua", FETCH), ("draw.lua", DRAW)];
        let extra = r#"{"source":{"http":{"https://api.example.com/n":{"body":{"n":42}}}}}"#;
        let reply = run(&parts(&[SOURCE, WIDGET], &files, extra));
        let status = text(&reply, "status");
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{status}");
        // The widget draws what the source made, without its `_` values.
        assert!(status.contains("source: ok"), "{status}");
        let printed = |reply: &Value| {
            reply.get("log").and_then(|l| l.get("widget")).and_then(Value::as_str).unwrap_or("").to_string()
        };
        assert_eq!(printed(&reply), "count: n 42 seen nil");
        assert!(reply.get("image").is_some());
        // What the widget read, as it got it.
        let count = reply.get("inputs").and_then(|i| i.get("count"));
        assert_eq!(count.and_then(|c| c.get("n")), Some(&Value::from(42)));
        // Typed sample data for the input wins over the source's.
        let extra = r#"{"data":{"count":{"n":"typed"}}}"#;
        assert_eq!(printed(&run(&parts(&[SOURCE, WIDGET], &files, extra))), "count: n typed seen nil");

        // A source-only package and a widget-only one are linked by a scene, by kind.
        let (_, source) = build(&parts(&[SOURCE], &[("fetch.lua", FETCH)], "{}")).unwrap();
        let widget =
            parts(&[WIDGET], &[("draw.lua", DRAW)], "{}").replace(r#"\"id\":\"count\""#, r#"\"id\":\"shows\""#);
        let (_, widget) = build(&widget).unwrap();
        assert!(source.widget.is_none() && widget.source.is_none() && widget.id == "shows");
        let manifests = |script: &str| match script {
            "package:count/source" => source.source.as_ref().map(|p| p.manifest_text.clone()),
            "package:shows/widget" => widget.widget.as_ref().map(|p| p.manifest_text.clone()),
            _ => None,
        };
        let scene = from_json(
            r#"{"sources":[{"id":"n","script":"package:count/source"}],
                "widgets":[{"script":"package:shows/widget","at":[0,0],"size":[1,1],"inputs":{"count":"n"}}]}"#,
        )
        .unwrap();
        let (sources, placed) =
            scene::validate_scene(&scene::parse_sources(&scene).unwrap(), &scene::parse(&scene).unwrap(), &manifests)
                .unwrap();
        // Its data is private, so showing it makes the screen private.
        assert!(scene::reads_private(&sources, &placed, &manifests));
    }

    #[test]
    fn a_copy_of_a_source_builds_and_opens_again() {
        let manifest =
            r#"{"provides":"calendar/1","private":true,"settings":[{"key":"url","label":"U","type":"secret_site"}]}"#;
        let copy = copy_source("ics", "function fetch() end", Some(manifest)).unwrap();
        let (_, package) = build(&to_json(&copy)).unwrap();
        assert_eq!((package.id.as_str(), package.widget.is_none()), ("my-ics", true));
        assert!(package.source.as_ref().unwrap().manifest.private);
        assert_eq!(build(&to_json(&open_package(&package).unwrap())).unwrap().1.hash, package.hash);
        assert!(copy_source("s", "", Some(r#"{"fetch":false,"push":true}"#)).is_err());
        assert_eq!(open_request(r#"{"source":"ics"}"#).unwrap(), Open::Source("ics".into()));
        assert!(open_request(r#"{"source":"a","widget":"b"}"#).is_err());
    }

    /// The status and everything printed.
    fn said(reply: &Value) -> String {
        let mut all = reply.get("status").and_then(Value::as_str).unwrap_or("").to_string();
        for half in ["source", "widget"] {
            if let Some(text) = reply.get("log").and_then(|l| l.get(half)).and_then(Value::as_str) {
                all = format!("{all}\n{text}");
            }
        }
        all
    }

    #[test]
    fn a_preview_never_sees_the_real_calendar() {
        // Whatever name it reads the calendar by, the widget gets the made-up one.
        let lua = r#"function render()
            for _, name in ipairs({ "cal", "agenda" }) do
              for _, e in ipairs(slot(name).events) do print(name .. " " .. e.title) end
            end
            print("temp " .. slot("weather").temp)
          end"#;
        let reply = preview(&draft(MANIFEST, lua), &slots_with_a_real_calendar(), context(), &[], &|_| None).unwrap();
        let status = said(&reply);
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{status}");
        // Not in what it printed, nor in the inputs it is shown.
        assert!(!to_json(&reply).contains("REAL SECRET"), "{status}");
        assert!(status.contains("cal Sample: ") && status.contains("agenda Sample: "), "{status}");
        assert!(status.contains("temp 20"), "{status}");
        // Without a clock there is no calendar at all, not the real one.
        let none = r#"function render() assert(slot("cal") == nil and slot("agenda") == nil) end"#;
        let reply =
            preview(&draft(MANIFEST, none), &slots_with_a_real_calendar(), Context::default(), &[], &|_| None).unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{:?}", reply.get("status"));
    }

    #[test]
    fn print_shows_tables() {
        let lua = r#"function render()
            print({ 1, "two", name = "x" }, { sub = { deep = { deeper = { x = 1 } } } }, {})
            print({ [2.5] = true, ["a b"] = false })
          end"#;
        let reply = preview(&draft(MANIFEST, lua), &Value::map(), context(), &[], &|_| None).unwrap();
        let printed = said(&reply);
        assert!(printed.contains(r#"{1, "two", name = "x"} {sub = {deep = {deeper = {...}}}} {}"#), "{printed}");
        assert!(printed.contains("[2.5] = true") && printed.contains(r#"["a b"] = false"#), "{printed}");
        // A long one is cut, not dropped.
        let long = r#"function render() local t = {} for i = 1, 500 do t[i] = i end print(t) end"#;
        let printed = said(&preview(&draft(MANIFEST, long), &Value::map(), context(), &[], &|_| None).unwrap());
        assert!(printed.contains("{1, 2, 3") && printed.contains("40, ..."), "{printed}");
    }

    #[test]
    fn a_preview_box_is_given_in_cells_or_blocks() {
        let mut request = from_json(&draft(MANIFEST, "function render() print(WIDTH, HEIGHT) end")).unwrap();
        request.set("cells", from_json("[12,6]").unwrap());
        let reply = preview(&to_json(&request), &Value::map(), context(), &[], &|_| None).unwrap();
        assert!(said(&reply).contains("480 144"), "{}", said(&reply));
        request.set("cells", from_json("[21,3]").unwrap());
        assert!(preview(&to_json(&request), &Value::map(), context(), &[], &|_| None).is_err());
    }

    #[test]
    fn a_preview_makes_up_no_extras() {
        let manifests = |_: &str| {
            let text = r#"{"inputs":[{"name":"air","label":"A","accepts":"air-quality/1","optional":true,"sample":false}]}"#;
            Some(text.to_string())
        };
        let mut placed = vec![Placed { script: "w".into(), ..scene::status_bar(&[], &|_| None) }];
        add_sample_inputs(&mut placed, &mut Value::map(), &sample_context(), &manifests);
        assert!(placed[0].inputs.is_empty());
    }

    #[test]
    fn a_scene_preview_links_loose_inputs_to_samples() {
        let manifests = |_: &str| Some(r#"{"inputs":[{"name":"stock","label":"S","accepts":"inventory/1"}]}"#.to_string());
        let mut placed = vec![Placed {
            script: "w.lua".into(),
            at: (0, 0),
            size: (5, 5),
            settings: Value::map(),
            inputs: Vec::new(),
            border: String::new(),
        }];
        let mut data = Value::map();
        add_sample_inputs(&mut placed, &mut data, &Context::default(), &manifests);
        assert_eq!(placed[0].inputs, vec![("stock".to_string(), "sample:inventory/1".to_string())]);
        assert!(data.get("sample:inventory/1").is_some());
        // A source with nothing fetched gets the sample of its kind; one with data keeps it.
        let spec = |id: &str| SourceSpec { id: id.into(), script: "s.lua".into(), settings: Value::map(), every_minutes: None };
        let manifests = |_: &str| Some(r#"{"provides":"inventory/1"}"#.to_string());
        let mut data = Value::map();
        data.set("kept", "real");
        add_sample_sources(&[spec("new"), spec("kept")], &mut data, &manifests);
        assert!(data.get("new").and_then(|d| d.get("items")).is_some());
        assert_eq!(data.get("kept").and_then(Value::as_str), Some("real"));
        // A linked input is left alone.
        let before = placed.clone();
        add_sample_inputs(&mut placed, &mut data, &Context::default(), &manifests);
        assert_eq!(placed[0].inputs, before[0].inputs);
    }

    #[test]
    fn sample_bins_are_of_today_and_give_way_to_the_widgets_own_settings() {
        let manifests = |_: &str| Some(include_str!("../../../layouts/widgets/bins.json").to_string());
        let mut bins = [Placed {
            script: "w.lua".into(),
            at: (0, 0),
            size: (5, 5),
            settings: Value::map(),
            inputs: Vec::new(),
            border: String::new(),
        }];
        let context = Context { local_time: dates::parse_date("2027-03-01").unwrap() * 86_400 + 60, ..Default::default() };
        let mut data = Value::map();
        add_sample_inputs(&mut bins, &mut data, &context, &manifests);
        let first = data.get("sample:bin-days/1").and_then(|d| d.get("days")).map(|d| d.items()[0].clone()).unwrap();
        assert_eq!(first.get("date").and_then(Value::as_str), Some("2027-03-02"), "tomorrow, as in the sample");
        bins[0].inputs.clear();
        bins[0].settings.set("day", "Monday");
        add_sample_inputs(&mut bins, &mut data, &context, &manifests);
        assert!(bins[0].inputs.is_empty(), "the day that was set shows");
    }

    #[test]
    fn every_data_kind_the_widgets_accept_has_a_sample() {
        for kind in ["feed-items/1", "inventory/1", "bookings/1", "note/1", "readings/1", "weather/1", "air-quality/1", "fire-danger/1", "bin-days/1"] {
            assert!(sample_for_kind(kind).is_some(), "{kind}");
        }
        assert!(sample_for_kind("unknown/1").is_none());
    }

    #[test]
    fn samples_are_asked_for_or_stand_in_before_the_clock_is_set() {
        let (unset, set) = (Context::default(), sample_context());
        let asks = |text: &str, context: &Context| wants_samples(&from_json(text).unwrap(), context);
        assert!(asks(r#"{"sample":true}"#, &set) && asks(r#"{"sample":"auto"}"#, &unset));
        assert!(!asks(r#"{"sample":"auto"}"#, &set) && !asks("{}", &unset) && !asks(r#"{"sample":false}"#, &unset));
        let made_up = made_up(&[], &mut [], &|_| None);
        for slot in ["cal", "sensors", "page"] {
            assert!(made_up.slots.get(slot).is_some(), "{slot}");
        }
        assert!(made_up.slots.get("cal").unwrap().get("events").is_some_and(|e| !e.items().is_empty()));
    }

    #[test]
    fn a_preview_shows_errors_takes_sample_data_and_checks_the_size() {
        let reply = preview(&draft(MANIFEST, "function render() nope() end"), &Value::map(), context(), &[], &|_| None);
        let reply = reply.unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(false)));
        assert!(reply.get("status").and_then(Value::as_str).unwrap().contains("nope"));
        let mut request = from_json(&draft(MANIFEST, r#"function render() print(slot("agenda").word) end"#)).unwrap();
        request.set("data", from_json(r#"{"agenda":{"word":"mine"}}"#).unwrap());
        request.set("size", from_json("[4,2]").unwrap());
        let reply = preview(&to_json(&request), &Value::map(), context(), &[], &|_| None).unwrap();
        assert!(said(&reply).contains("mine"), "{}", said(&reply));
        assert_eq!(reply.get("box"), Some(&from_json("[800,240]").unwrap()));
        request.set("size", from_json("[1,1]").unwrap());
        assert!(preview(&to_json(&request), &Value::map(), context(), &[], &|_| None)
            .unwrap_err()
            .contains("at least"));
    }

    #[test]
    fn a_copy_of_a_widget_builds_and_opens_again() {
        let manifest = r#"{"min_size":[2,1],"settings":[{"key":"on","label":"On","type":"bool","default":true}]}"#;
        let copy = copy_widget("clock", "function render() end", Some(manifest)).unwrap();
        let (_, package) = build(&to_json(&copy)).unwrap();
        assert_eq!((package.id.as_str(), package.name.as_str()), ("my-clock", "My clock"));
        assert_eq!(package.widget.as_ref().unwrap().manifest.min_size, (2, 1));
        let opened = open_package(&package).unwrap();
        assert_eq!(build(&to_json(&opened)).unwrap().1.hash, package.hash);
        assert_eq!(open_request("{}").unwrap(), Open::List);
        assert_eq!(open_request(r#"{"package":"a"}"#).unwrap(), Open::Package("a".into()));
        assert_eq!(open_request(r#"{"library":"chart"}"#).unwrap(), Open::Library("chart".into()));
        assert!(open_request(r#"{"library":"chart","widget":"b"}"#).is_err());
        let reply = library_reply("chart", "return {}");
        assert_eq!(reply.get("files").and_then(|f| f.get("chart.lua")).and_then(Value::as_str), Some("return {}"));
    }
}
