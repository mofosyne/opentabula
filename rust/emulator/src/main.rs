//! OpenTabula emulator: runs layouts on a PC exactly as the device draws them,
//! with the same Lua host, drawing code, fonts and limits. No board needed.
//!
//!   opentabula-emu render LAYOUT.lua [-o OUT.png] [options]
//!   opentabula-emu check LAYOUT.lua [options]
//!   opentabula-emu serve LAYOUT.lua [--port 8080] [--push-key KEY] [options]
//!   opentabula-emu fetch SOURCE.lua [--data FILE] [--http URL=FILE]... [options]
//!                                    run a source's fetch(ctx) once; the network is files
//!   opentabula-emu simulate SCENE.json [--hours 24] [--down A-B]... [--http URL=FILE]...
//!                                    run the scene's sources on a fake clock, as the device would
//!   opentabula-emu edit SCENE.json [--port 8080] [options]   scene editor in the browser
//!   opentabula-emu package build DIR [-o FILE.zip]   make a package; package check FILE.zip reads one
//!   opentabula-emu gallery layouts/gallery.json -o DIR   a picture of each widget at a few sizes
//!   opentabula-emu api               the API reference, as in docs/api.md
//!
//! Options:
//!   --weather FILE   an Open-Meteo answer (default: tests/fixtures/open-meteo.json)
//!   --no-weather     no weather slot, as before the first update
//!   --calendar FILE  an iCalendar file for the private "cal" slot, read for --time
//!                    (default: tests/fixtures/calendar.ics, all made up)
//!   --no-calendar    no "cal" slot
//!   --sensors FILE   the board's own readings for the "sensors" slot, as JSON
//!                    (default: tests/fixtures/sensors.json, made up)
//!   --no-sensors     no "sensors" slot, as if nothing could be read
//!   --slots FILE     JSON object of extra slots, added to (or replacing) the others
//!   --place NAME     place name for the weather slot (default Melbourne)
//!   --time T         local time: "2026-11-28T09:00", seconds since 1970, "now", or "none"
//!   --battery P      battery percent, or "none" (default 87)
//!   --stale          mark the weather as out of date
//!   --settings       draw the firmware's settings page instead of the layout
//!   --menu PAGE:ROW  one of its pages (main, details, sensors, reset, welcome), with that row marked
//!   --oem            with --menu, as on a device with an OEM setup
//!   --lib DIR        where require("name") finds name.lua (default: layouts/lib)
//!   --set KEY=VALUE  a setting for the widget or source being run (repeatable); its
//!                    manifest, NAME.json beside NAME.lua, says which exist
//!   --secret KEY=VALUE  a `secret_site` setting, as the device keeps it from its access point
//!                    (a scene: ID.KEY=VALUE); --set refuses these, as a scene file does
//!   --data FILE      fetch: the source's data set (JSON), read first, written back on success
//!   --data-dir DIR   scenes: where each source's data set is, DIR/ID.json (default:
//!                    tests/fixtures/data, all made up); `fetch SCENE.json` writes there
//!   --http URL=FILE  fetch: answer a GET for URL with the file (URL=404:FILE for a status)
//!   --bearer URL=TOKEN fetch, simulate: URL answers 401 unless the request has `Authorization: Bearer TOKEN`
//!   --etag URL=VALUE fetch, simulate: URL answers with ETag "VALUE", and with 304 and no body
//!                    to a request whose If-None-Match is that tag (a server that tags its answer)
//!   --allow HOST     fetch: also let the source contact HOST
//!   --hours N        simulate: how long to run, from --time (default 24)
//!   --down A-B       simulate: no network from hour A to hour B after the start (repeatable)

mod apps;
/// The real board's figures, for the battery.
#[allow(dead_code)]
#[path = "../../firmware/src/board.rs"]
mod board;
mod code;
mod editor;
mod fetch;
mod gallery;
mod package;
mod simulate;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::ical::{CalendarReader, CalendarWindow};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::menu::{Menu, Page};
use opentabula_core::pages::{draw_settings, SettingsInfo};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;
use opentabula_core::webapi::api_document;
use opentabula_script::manifest::Manifest;
use opentabula_script::{api_markdown, run_widget, scene, Context, Limits, Outcome, ZoneName};

const DEFAULT_WEATHER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/open-meteo.json");
const DEFAULT_CALENDAR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/calendar.ics");
const DEFAULT_SENSORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/sensors.json");
const DEFAULT_DATA_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/data");
const DEFAULT_LIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/lib");
/// Saturday 28 November 2026, 09:00, the time the fixture tests use.
const DEFAULT_TIME: i64 = 1_795_856_400;

#[derive(Clone)]
struct Options {
    layout: PathBuf,
    out: Option<PathBuf>,
    weather: Option<PathBuf>,
    calendar: Option<PathBuf>,
    sensors: Option<PathBuf>,
    slots: Option<PathBuf>,
    place: String,
    time: i64,
    battery: i32,
    stale: bool,
    settings: bool,
    /// The page and row of the settings menu to draw.
    menu: Menu,
    port: u16,
    /// The key `POST /data/ID` must carry in `X-Key` (the same for every source here).
    push_key: String,
    lib: PathBuf,
    /// `--set KEY=VALUE`, for a single widget or source.
    set: Vec<(String, String)>,
    /// `--secret KEY=VALUE` (a single source) or `ID.KEY=VALUE` (a scene): the addresses a device
    /// keeps from its access point, for `secret_site` settings.
    secret: Vec<(String, String)>,
    /// `fetch`: the data set file, `--http` fixtures and extra `--allow` hosts.
    data: Option<PathBuf>,
    /// `--data-dir`: the data sets of a scene's sources, one `ID.json` each.
    data_dir: Option<PathBuf>,
    http: Vec<String>,
    etag: Vec<String>,
    bearer: Vec<String>,
    allow: Vec<String>,
    /// `simulate`: hours to run, and the hours (from the start) with no network.
    hours: u32,
    down: Vec<(u32, u32)>,
}

fn usage() -> ExitCode {
    eprintln!(
        "{}",
        include_str!("main.rs")
            .lines()
            .take_while(|l| l.starts_with("//!"))
            .map(|l| l.trim_start_matches("//!").strip_prefix(' ').unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n")
    );
    ExitCode::from(2)
}

/// "2026-11-28T09:00" (taken as local time) to seconds since 1970.
fn parse_time(text: &str) -> Option<i64> {
    match text {
        "none" => return Some(0),
        "now" => return SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs() as i64),
        _ => {}
    }
    if let Ok(seconds) = text.parse::<i64>() {
        return Some(seconds);
    }
    let (date, clock) = text.split_once('T').unwrap_or((text, "00:00"));
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut c = clock.split(':').map(|p| p.parse::<i64>().ok());
    let (hour, minute) = (c.next()??, c.next().flatten().unwrap_or(0));
    // Days from civil, after Howard Hinnant.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60)
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        layout: PathBuf::new(),
        out: None,
        weather: Some(PathBuf::from(DEFAULT_WEATHER)),
        calendar: Some(PathBuf::from(DEFAULT_CALENDAR)),
        sensors: Some(PathBuf::from(DEFAULT_SENSORS)),
        slots: None,
        place: "Melbourne".into(),
        time: DEFAULT_TIME,
        battery: 87,
        stale: false,
        settings: false,
        menu: Menu::default(),
        port: 8080,
        push_key: "emulator".to_string(),
        lib: PathBuf::from(DEFAULT_LIB),
        set: Vec::new(),
        secret: Vec::new(),
        data: None,
        data_dir: None,
        http: Vec::new(),
        etag: Vec::new(),
        bearer: Vec::new(),
        allow: Vec::new(),
        hours: 24,
        down: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().cloned().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "-o" | "--out" => options.out = Some(value()?.into()),
            "--weather" => options.weather = Some(value()?.into()),
            "--no-weather" => options.weather = None,
            "--calendar" => options.calendar = Some(value()?.into()),
            "--no-calendar" => options.calendar = None,
            "--sensors" => options.sensors = Some(value()?.into()),
            "--no-sensors" => options.sensors = None,
            "--slots" => options.slots = Some(value()?.into()),
            "--place" => options.place = value()?,
            "--time" => options.time = parse_time(&value()?).ok_or("bad --time")?,
            "--battery" => {
                let v = value()?;
                options.battery = if v == "none" { -1 } else { v.parse().map_err(|_| "bad --battery")? };
            }
            "--stale" => options.stale = true,
            "--settings" => options.settings = true,
            "--menu" => {
                let value = value()?;
                let (page, at) = value.split_once(':').unwrap_or((&value, "0"));
                let page = match page {
                    "main" => Page::Main,
                    "details" => Page::Details,
                    "sensors" => Page::Sensors,
                    "reset" => Page::Reset,
                    "welcome" => Page::Welcome,
                    _ => return Err("--menu wants main, details, sensors, reset or welcome, then :ROW".into()),
                };
                let at = at.parse().ok().filter(|&at: &usize| at < page.items(true).len()).ok_or("--menu: no such row")?;
                (options.settings, options.menu) = (true, Menu { page, at, oem: options.menu.oem });
            }
            "--oem" => options.menu.oem = true,
            "--lib" => options.lib = value()?.into(),
            "--data" => options.data = Some(value()?.into()),
            "--data-dir" => options.data_dir = Some(value()?.into()),
            "--http" => options.http.push(value()?),
            "--etag" => options.etag.push(value()?),
            "--bearer" => options.bearer.push(value()?),
            "--allow" => options.allow.push(value()?),
            "--hours" => {
                options.hours =
                    value()?.parse().ok().filter(|h| (1..=24 * 14).contains(h)).ok_or("--hours is 1 to 336")?
            }
            "--down" => {
                let text = value()?;
                let window = text.split_once('-').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
                options
                    .down
                    .push(window.filter(|(a, b)| a < b).ok_or("--down is A-B, hours from the start, A before B")?);
            }
            "--set" => {
                let pair = value()?;
                let (key, text) = pair.split_once('=').ok_or("--set needs KEY=VALUE")?;
                options.set.push((key.to_string(), text.to_string()));
            }
            "--secret" => {
                let pair = value()?;
                let (key, text) = pair.split_once('=').ok_or("--secret needs KEY=VALUE")?;
                options.secret.push((key.to_string(), text.to_string()));
            }
            "--push-key" => options.push_key = value()?,
            "--port" => options.port = value()?.parse().map_err(|_| "bad --port")?,
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            other => options.layout = other.into(),
        }
    }
    if options.layout.as_os_str().is_empty() && !options.settings {
        return Err("no layout file given".into());
    }
    Ok(options)
}

/// The forecast source the device runs, built in as on the device.
const FORECAST_SOURCE: &str = include_str!("../../../layouts/sources/open-meteo.lua");
const FORECAST_MANIFEST: &str = include_str!("../../../layouts/sources/open-meteo.json");

/// The forecast as the device's forecast source makes it from `--weather FILE`, a saved
/// Open-Meteo answer: the Lua source runs with every request answered by the file.
fn forecast(options: &Options) -> Result<Option<Value>, String> {
    let Some(path) = &options.weather else { return Ok(None) };
    let body = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let manifest = Manifest::parse(FORECAST_MANIFEST)?;
    let (lat, lon, _) = Manifest::SAMPLE_LOCATION;
    let settings = manifest.with_location(manifest.resolve(&Value::map()), lat, lon, &options.place);
    let answer = |_: &str, _: &[(String, String)]| {
        Ok(opentabula_script::fetch::HttpReply { status: 200, body: body.clone(), headers: Vec::new() })
    };
    let env = opentabula_script::fetch::FetchEnv { hosts: &manifest.hosts, http: &answer };
    let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    let context = Context { local_time: options.time, ..Default::default() };
    let out = opentabula_script::run_fetch(
        FORECAST_SOURCE,
        "open-meteo.lua",
        &Value::map(),
        &settings,
        &env,
        context,
        Limits::fetch(),
        Some(&find),
    );
    let failed = !out.outcome.ok || out.data.get("error").is_some_and(|e| !matches!(e, Value::Nil));
    if failed || out.data.get("now").is_none() {
        let why = if out.outcome.ok { "not a forecast".to_string() } else { out.outcome.error };
        return Err(format!("{}: {why}", path.display()));
    }
    Ok(Some(out.data))
}

/// The time zone as the device has it: that of the forecast place (offset and name), or UTC
/// with no name when there is no forecast.
fn time_zone(options: &Options) -> (i64, String) {
    let Ok(Some(forecast)) = forecast(options) else { return (0, String::new()) };
    let offset = match forecast.get("utc_offset") {
        Some(Value::Int(offset)) => *offset,
        _ => 0,
    };
    (offset, forecast.get("zone").and_then(Value::as_str).unwrap_or("").to_string())
}

/// The slots as the device would have them.
fn slots(options: &Options) -> Result<Value, String> {
    let mut slots = Value::map();
    // As on the device, the calendar follows the forecast's time zone.
    let (mut utc_offset, mut zone) = (0, String::new());
    if let Some(mut weather) = forecast(options)? {
        (utc_offset, zone) = time_zone(options);
        weather.set("updated", "09:00").set("updated_day", "Sat 28 Nov").set("stale", options.stale);
        slots.set("weather", weather);
    }
    // The device reads the calendar only with the clock set.
    if let (Some(path), true) = (&options.calendar, options.time != 0) {
        let text = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let window = CalendarWindow { now_utc: options.time - utc_offset, utc_offset, zone, days: 8 };
        let mut reader = CalendarReader::new(window);
        reader.feed(&text);
        let mut calendar = reader.finish().ok_or(format!("{}: not a complete calendar", path.display()))?;
        calendar.set("updated", "09:00").set("stale", options.stale);
        slots.set("cal", calendar);
    }
    // The board's own readings: battery, temperatures and their history.
    if let Some(path) = &options.sensors {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let sensors = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
        slots.set("sensors", sensors);
    }
    if let Some(path) = &options.slots {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let Some(Value::Map(entries)) = from_json(&text) else {
            return Err(format!("{}: not a JSON object", path.display()));
        };
        for (name, value) in entries {
            slots.set(&name, value);
        }
    }
    Ok(slots)
}

fn draw(options: &Options, slots: &Value) -> Result<(Vec<u8>, Outcome), String> {
    draw_live(options, slots, &Value::map())
}

fn draw_live(options: &Options, slots: &Value, live: &Value) -> Result<(Vec<u8>, Outcome), String> {
    // The frame and its tone plane, for grey (docs/grey.md).
    let mut frame = vec![0xFF; 2 * FRAME_BYTES];
    if options.settings {
        let readings = |name: &str| slots.get("sensors").and_then(|s| s.get(name)).cloned().unwrap_or(Value::Nil);
        let info = SettingsInfo {
            history: readings("history"),
            days: readings("days"),
            ssid: "ExampleNetwork".into(),
            ip: "192.168.1.50".into(),
            hostname: "opentabula".into(),
            rssi: -55,
            place: options.place.clone(),
            last_update: "ok".into(),
            battery: (options.battery >= 0).then_some((options.battery as u8, board::BATTERY.volts(options.battery))),
            firmware: "db2dd52, up to date".into(),
            // As the device draws it: its page, with a sample access code.
            qr: opentabula_core::qr::encode(b"http://192.168.1.50/#ABCDEFGH", opentabula_core::qr::Ecc::Medium)
                .unwrap_or_default(),
            code: "ABCD-EFGH".into(),
            no_reset: String::new(),
            met: "Wed 30 Dec, 09:41".into(),
            oem_by: if options.menu.oem { "Sam" } else { "" }.into(),
            oem_message: "The bins and the weather are on it already. Hold the middle button if you get lost. Call me!".into(),
        };
        draw_settings(&mut opentabula_core::canvas::Canvas::planes(&mut frame), &info, &options.menu);
        return Ok((frame, Outcome { ok: true, ..Default::default() }));
    }
    if options.layout.extension().is_some_and(|e| e == "json") {
        return draw_scene(options, slots, live);
    }
    let outcome = run_file(&options.layout, options, slots, &mut frame, 800, 480)?;
    Ok((frame, outcome))
}

fn run_file(
    path: &Path,
    options: &Options,
    slots: &Value,
    frame: &mut [u8],
    width: i32,
    height: i32,
) -> Result<Outcome, String> {
    let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The host has already checked the name: it cannot leave the folder.
    let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    let settings = widget_settings(path, options)?;
    let context = context(options, width, height);
    Ok(run_widget(&source, &name, frame, slots, &settings, context, Limits::default(), Some(&find)))
}

/// A widget's manifest, NAME.json beside NAME.lua, if it has one.
fn manifest_beside(path: &Path) -> Result<Option<Manifest>, String> {
    let manifest_path = path.with_extension("json");
    match std::fs::read_to_string(&manifest_path) {
        Ok(text) => Manifest::parse(&text).map(Some).map_err(|e| format!("{}: {e}", manifest_path.display())),
        Err(_) => Ok(None),
    }
}

/// The settings a single widget gets: its manifest's defaults, with `--set`
/// values checked against it. A script without a manifest has none.
fn widget_settings(path: &Path, options: &Options) -> Result<Value, String> {
    let Some(manifest) = manifest_beside(path)? else {
        return if options.set.is_empty() {
            Ok(Value::map())
        } else {
            Err(format!("--set needs {} to have a manifest", path.with_extension("json").display()))
        };
    };
    let mut given = Value::map();
    for (key, text) in &options.set {
        // 3 and true read as a number and a bool, anything else as text.
        given.set(
            key,
            from_json(text)
                .filter(|v| !matches!(v, Value::Map(_) | Value::List(_)))
                .unwrap_or(Value::Str(text.clone())),
        );
    }
    let mut secrets = Value::map();
    for (key, text) in &options.secret {
        secrets.set(key, text.as_str());
    }
    let (lat, lon, place) = Manifest::SAMPLE_LOCATION;
    Ok(manifest.with_location(manifest.resolve_with_secrets(&manifest.check(&given)?, &secrets), lat, lon, place))
}

fn context(options: &Options, width: i32, height: i32) -> Context {
    let (utc_offset, zone) = time_zone(options);
    Context {
        local_time: options.time,
        utc_offset,
        zone: ZoneName::new(&zone),
        battery_volts: if options.battery >= 0 { board::BATTERY.volts(options.battery) } else { 0.0 },
        battery_percent: options.battery,
        width,
        height,
    }
}

/// A scene file: {"widgets": [{"script": "clock.lua", "at": [0, 0], "size": [2, 1]}, ...]},
/// paths relative to the scene file. Each widget draws in its own box, sees that
/// box as WIDTH x HEIGHT with (0, 0) at its corner, and is clipped to it.
fn draw_scene(options: &Options, slots: &Value, live: &Value) -> Result<(Vec<u8>, Outcome), String> {
    let path = &options.layout;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scene = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
    draw_scene_live(&scene, path.parent().unwrap_or(Path::new(".")), options, slots, live, Samples::None)
}

/// Which parts of a scene draw made-up data.
#[derive(Clone, Copy, PartialEq)]
enum Samples {
    None,
    /// Inputs linked to nothing.
    Unlinked,
    /// Everything, the clock too.
    All,
}

/// Draws a scene already parsed; script paths are relative to `base`.
fn draw_scene_value(
    scene: &Value,
    base: &Path,
    options: &Options,
    slots: &Value,
) -> Result<(Vec<u8>, Outcome), String> {
    draw_scene_live(scene, base, options, slots, &Value::map(), Samples::None)
}

/// As [`draw_scene_value`], for the editor's preview, as the device draws it: all made up when
/// the scene asks for samples, else an input linked to nothing reads made-up data of its kind.
/// Also returns whether it was all made up.
fn draw_scene_sampled(
    scene: &Value,
    base: &Path,
    options: &Options,
    slots: &Value,
) -> Result<(Vec<u8>, Outcome, bool), String> {
    let sampled = opentabula_script::authoring::wants_samples(scene, &context(options, 800, 480));
    let samples = if sampled { Samples::All } else { Samples::Unlinked };
    let (frame, outcome) = draw_scene_live(scene, base, options, slots, &Value::map(), samples)?;
    Ok((frame, outcome, sampled))
}

/// As [`draw_scene_value`], with data sets a page app has changed since the files were
/// read: `live` maps a source's id to its data set and wins over the file.
fn draw_scene_live(
    scene: &Value,
    base: &Path,
    options: &Options,
    slots: &Value,
    live: &Value,
    samples: Samples,
) -> Result<(Vec<u8>, Outcome), String> {
    if !options.set.is_empty() {
        return Err("--set is for a single widget; put settings in the scene file".into());
    }
    let source = |script: &str| std::fs::read_to_string(base.join(script)).ok();
    let manifests = |script: &str| std::fs::read_to_string(base.join(script).with_extension("json")).ok();
    // Strict here: a typo in a setting, a box smaller than the widget allows, or an input
    // linked to the wrong kind of data is an error.
    let (sources, mut placed) = scene::validate_scene(&scene::parse_sources(scene)?, &scene::parse(scene)?, &manifests)?;
    let mut data = load_data_sets(&sources, &options.data_dir())?;
    if samples == Samples::Unlinked {
        opentabula_script::authoring::add_sample_inputs(
            &mut placed,
            &mut data,
            &context(options, 800, 480),
            &manifests,
        );
    }
    if let Value::Map(entries) = live {
        for (id, set) in entries {
            data.set(id, set.clone());
        }
    }
    // The frame and its tone plane, for grey (docs/grey.md).
    let mut frame = vec![0xFF; 2 * FRAME_BYTES];
    // The host has already checked the name: it cannot leave the folder.
    let find = |_: &str, library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    let mut context = context(options, 800, 480);
    let mut slots = slots.clone();
    if samples == Samples::All {
        let made_up = opentabula_script::authoring::made_up(&sources, &mut placed, &manifests);
        (slots, data, context) = (made_up.slots, made_up.data, made_up.context);
    }
    let outcome =
        scene::draw(&placed, &mut frame, &slots, &data, context, Limits::default(), &source, &manifests, Some(&find));
    Ok((frame, outcome))
}

impl Options {
    /// Where the data sets of a scene's sources are read from.
    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone().unwrap_or_else(|| PathBuf::from(DEFAULT_DATA_DIR))
    }
}

/// The data sets of the scene's sources: `DIR/ID.json` each. A source with no file
/// has no data yet, and its widgets read nil.
fn load_data_sets(sources: &[scene::SourceSpec], dir: &Path) -> Result<Value, String> {
    let mut data = Value::map();
    for source in sources {
        let path = dir.join(format!("{}.json", source.id));
        match std::fs::read_to_string(&path) {
            Ok(text) => match from_json(&text) {
                Some(set @ Value::Map(_)) => {
                    data.set(&source.id, set);
                }
                _ => return Err(format!("{}: not a JSON object", path.display())),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(data)
}

fn report(outcome: &Outcome) {
    if outcome.ok {
        println!("ok: {} ms, {} bytes peak", outcome.milliseconds, outcome.peak_memory);
    } else {
        println!("error: {}", outcome.error);
    }
    for line in outcome.log.lines() {
        println!("log: {line}");
    }
}

/// PNG, or PBM for a name ending in .pbm.
fn write_image(path: &Path, frame: &[u8]) -> Result<(), String> {
    let bytes = if path.extension().is_some_and(|e| e == "pbm") {
        let mut pbm = b"P4\n800 480\n".to_vec();
        // Black and white: grey as a device without it shows it.
        pbm.extend(frame[..FRAME_BYTES].iter().map(|b| !b));
        pbm
    } else {
        encode_png(frame)
    };
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn render(options: &Options) -> Result<bool, String> {
    let (frame, outcome) = draw(options, &slots(options)?)?;
    report(&outcome);
    let out = options.out.clone().unwrap_or_else(|| PathBuf::from("screen.png"));
    write_image(&out, &frame)?;
    println!("wrote {}", out.display());
    Ok(outcome.ok)
}

/// A situation to try, as a change to the options.
type Case = (&'static str, fn(&mut Options));

/// Runs the layout in the situations a device meets, and says which fail.
fn check(options: &Options) -> Result<bool, String> {
    let cases: [Case; 7] = [
        ("with a forecast", |_| {}),
        ("before the first update", |o| {
            o.weather = None;
            o.calendar = None;
        }),
        ("no calendar set", |o| o.calendar = None),
        ("no sensor readings", |o| o.sensors = None),
        ("out of date", |o| o.stale = true),
        ("clock not set", |o| o.time = 0),
        ("battery unknown", |o| o.battery = -1),
    ];
    let mut all = true;
    for (name, change) in cases {
        let mut o = Options { out: None, ..options.clone() };
        change(&mut o);
        let (_, outcome) = draw(&o, &slots(&o)?)?;
        let verdict = if outcome.ok {
            format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
        } else {
            all = false;
            format!("FAILED: {}", outcome.error)
        };
        println!("{name}: {verdict}");
    }
    Ok(all)
}

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>OpenTabula emulator</title>\
<style>body{font-family:sans-serif;margin:1em;max-width:840px}img{width:100%;border:1px solid #888;image-rendering:pixelated}\
pre{background:#eee;padding:.5em;white-space:pre-wrap}</style><h1>OpenTabula emulator</h1>\
<p>Redrawn from the layout file every two seconds.</p><img id=s src=/screen.png><pre id=t></pre>\
<p><a href=/status.json>status.json</a> · <a href=/slots.json>slots.json</a> · <a href=/api.md>api.md</a></p>\
<script>setInterval(async()=>{document.getElementById('s').src='/screen.png?'+Date.now();\
document.getElementById('t').textContent=JSON.stringify(await(await fetch('/status.json')).json(),null,1)},2000)</script>";

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body));
}

/// What a client sent: the request line, the two headers a page app needs, and the body.
struct Request {
    method: String,
    target: String,
    content_type: String,
    key: Option<String>,
    /// Whether there was an `X-Code` header, which the package editor sends.
    code: bool,
    body: Vec<u8>,
}

/// Reads one request; `Err` is the status to answer with.
fn read_request(stream: &TcpStream) -> Result<Request, &'static str> {
    use std::io::Read;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|_| "400 Bad Request")?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("/").to_string());
    let (mut length, mut content_type, mut key, mut code) = (0usize, String::new(), None, false);
    for _ in 0..64 {
        let mut header = String::new();
        reader.read_line(&mut header).map_err(|_| "400 Bad Request")?;
        let header = header.trim_end();
        if header.is_empty() {
            let mut body = Vec::new();
            // A draft package is longer than anything a page app takes.
            let limit = if target.starts_with("/code/") || target == "/settings/code" {
                opentabula_script::authoring::MAX_BODY
            } else {
                opentabula_script::pages::BODY_LIMIT
            };
            if length > limit {
                return Err("413 Content Too Large");
            }
            reader.take(length as u64).read_to_end(&mut body).map_err(|_| "400 Bad Request")?;
            return Ok(Request { method, target, content_type, key, code, body });
        }
        if let Some((name, value)) = header.split_once(':') {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().map_err(|_| "400 Bad Request")?,
                "content-type" => content_type = value.trim().to_string(),
                "x-key" => key = Some(value.trim().to_string()),
                "x-code" => code = true,
                _ => {}
            }
        }
    }
    Err("431 Request Header Fields Too Large")
}

fn respond_page(stream: &mut TcpStream, reply: &opentabula_script::pages::Reply) {
    let status = match reply.status {
        200 => "200 OK",
        303 => "303 See Other",
        400 => "400 Bad Request",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        405 => "405 Method Not Allowed",
        409 => "409 Conflict",
        413 => "413 Content Too Large",
        422 => "422 Unprocessable Content",
        429 => "429 Too Many Requests",
        _ => "500 Internal Server Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {}\r\n",
        reply.content_type,
        reply.body.len()
    );
    for (name, value) in opentabula_script::pages::Reply::headers() {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(location) = &reply.location {
        head.push_str(&format!("Location: {location}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&reply.body));
}

/// The `page` slot while `serve` runs the scene's page app.
fn page_slot(options: &Options) -> Result<Value, String> {
    let path = &options.layout;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scene = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
    let base = path.parent().unwrap_or(Path::new("."));
    let manifests = |script: &str| std::fs::read_to_string(base.join(script).with_extension("json")).ok();
    Ok(scene::page_slot(&scene::parse_sources(&scene)?, &manifests, true, &format!("127.0.0.1:{}", options.port)))
}

/// The device's web API, redrawing from the files on each request, and the page apps of
/// the scene under `/apps/`.
fn serve(options: &Options) -> Result<bool, String> {
    let listener = TcpListener::bind(("127.0.0.1", options.port)).map_err(|e| e.to_string())?;
    let mut apps = apps::Apps::load(options)?;
    println!("serving http://127.0.0.1:{}/ (Ctrl+C stops)", options.port);
    println!("package editor at http://127.0.0.1:{}/code", options.port);
    if !apps.is_empty() {
        println!("page apps at http://127.0.0.1:{}/apps/ (their data lives in memory)", options.port);
    }
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let request = match read_request(&stream) {
            Ok(request) => request,
            Err(status) => {
                respond(&mut stream, status, "text/plain", status.as_bytes());
                continue;
            }
        };
        let path = request.target.split('?').next().unwrap_or("/").to_string();
        if path == "/apps" || path.starts_with("/apps/") {
            let reply = apps.answer(options, &request.method, &request.target, &request.content_type, &request.body);
            respond_page(&mut stream, &reply);
            continue;
        }
        if let Some(id) = path.strip_prefix("/data/") {
            let reply = apps.push(options, request.method == "POST", id, request.key.as_deref(), &request.body);
            respond_page(&mut stream, &reply);
            continue;
        }
        let folders = code::Folders::new(None, &options.lib);
        if let Some(answer) = code::handle(options, &folders, &request.method, &path, &request.body, request.code) {
            respond(&mut stream, answer.status, answer.content_type, &answer.body);
            continue;
        }
        if request.method != "GET" {
            respond(&mut stream, "405 Method Not Allowed", "text/plain", b"read only");
            continue;
        }
        let mut slots = match slots(options) {
            Ok(slots) => slots,
            Err(e) => {
                respond(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes());
                continue;
            }
        };
        // The emulator serves its page apps, so it counts as in server mode.
        if !apps.is_empty() && slots.get("page").is_none() {
            slots.set("page", page_slot(options)?);
        }
        match path.as_str() {
            "/" => respond(&mut stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            "/screen.png" | "/status.json" => match draw_live(options, &slots, &apps.live) {
                Ok((frame, outcome)) if path == "/screen.png" => {
                    respond(&mut stream, "200 OK", "image/png", &encode_png(&frame));
                    let _ = outcome;
                }
                Ok((_, outcome)) => {
                    let mut status = Value::map();
                    status
                        .set("firmware", "emulator")
                        .set("layout", options.layout.display().to_string())
                        .set(
                            "script",
                            if outcome.ok {
                                format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
                            } else {
                                format!("error: {}", outcome.error)
                            },
                        )
                        .set("log", outcome.log);
                    respond(&mut stream, "200 OK", "application/json", to_json(&status).as_bytes());
                }
                Err(e) => respond(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes()),
            },
            "/slots.json" => respond(&mut stream, "200 OK", "application/json", to_json(&slots).as_bytes()),
            // The emulator is alone on its network.
            "/devices.json" => respond(&mut stream, "200 OK", "application/json", b"[]"),
            "/api.md" => respond(&mut stream, "200 OK", "text/markdown; charset=utf-8", api_markdown().as_bytes()),
            _ => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
        }
    }
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        return usage();
    };
    if command == "api" {
        print!("{}", api_document(&api_markdown()));
        return ExitCode::SUCCESS;
    }
    if command == "package" {
        return match package::run(rest) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    let options = match parse_args(rest) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return usage();
        }
    };
    let result = match command.as_str() {
        "render" => render(&options),
        "check" => check(&options),
        "serve" => serve(&options),
        "edit" => editor::edit(&options),
        "fetch" => fetch::fetch(&options),
        "simulate" => simulate::simulate(&options),
        "gallery" => gallery::gallery(&options),
        _ => return usage(),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
