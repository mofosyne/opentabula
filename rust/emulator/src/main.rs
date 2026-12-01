//! OpenTabula emulator: runs layouts on a PC exactly as the device draws them,
//! with the same Lua host, drawing code, fonts and limits. No board needed.
//!
//!   opentabula-emu render LAYOUT.lua [-o OUT.png] [options]
//!   opentabula-emu check LAYOUT.lua [options]
//!   opentabula-emu serve LAYOUT.lua [--port 8080] [options]
//!   opentabula-emu edit SCENE.json [--port 8080] [options]   scene editor in the browser
//!   opentabula-emu api               the API reference, as in docs/api.md
//!
//! Options:
//!   --weather FILE   an Open-Meteo answer (default: tests/fixtures/open-meteo.json)
//!   --no-weather     no weather slot, as before the first update
//!   --calendar FILE  an iCalendar file for the private "cal" slot, read for --time
//!                    (default: tests/fixtures/calendar.ics, all made up)
//!   --no-calendar    no "cal" slot
//!   --slots FILE     JSON object of extra slots, added to (or replacing) the others
//!   --place NAME     place name for the weather slot (default Melbourne)
//!   --time T         local time: "2026-11-28T09:00", seconds since 1970, "now", or "none"
//!   --battery P      battery percent, or "none" (default 87)
//!   --stale          mark the weather as out of date
//!   --settings       draw the firmware's settings page instead of the layout
//!   --lib DIR        where require("name") finds name.lua (default: layouts/lib)

mod editor;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::ical::{CalendarReader, CalendarWindow};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::pages::{draw_settings, SettingsInfo};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;
use opentabula_core::weather::parse_open_meteo;
use opentabula_core::webapi::api_document;
use opentabula_script::{api_markdown, run_with_libraries, Context, Limits, Outcome};

const DEFAULT_WEATHER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/open-meteo.json");
const DEFAULT_CALENDAR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/calendar.ics");
const DEFAULT_LIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/lib");
/// Saturday 28 November 2026, 09:00, the time the fixture tests use.
const DEFAULT_TIME: i64 = 1_795_856_400;

#[derive(Clone)]
struct Options {
    layout: PathBuf,
    out: Option<PathBuf>,
    weather: Option<PathBuf>,
    calendar: Option<PathBuf>,
    slots: Option<PathBuf>,
    place: String,
    time: i64,
    battery: i32,
    stale: bool,
    settings: bool,
    port: u16,
    lib: PathBuf,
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
        slots: None,
        place: "Melbourne".into(),
        time: DEFAULT_TIME,
        battery: 87,
        stale: false,
        settings: false,
        port: 8080,
        lib: PathBuf::from(DEFAULT_LIB),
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
            "--slots" => options.slots = Some(value()?.into()),
            "--place" => options.place = value()?,
            "--time" => options.time = parse_time(&value()?).ok_or("bad --time")?,
            "--battery" => {
                let v = value()?;
                options.battery = if v == "none" { -1 } else { v.parse().map_err(|_| "bad --battery")? };
            }
            "--stale" => options.stale = true,
            "--settings" => options.settings = true,
            "--lib" => options.lib = value()?.into(),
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

/// The slots as the device would have them.
fn slots(options: &Options) -> Result<Value, String> {
    let mut slots = Value::map();
    // As on the device, the calendar follows the forecast's time zone.
    let (mut utc_offset, mut zone) = (0, String::new());
    if let Some(path) = &options.weather {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let forecast = parse_open_meteo(&text, &options.place).ok_or(format!("{}: not a forecast", path.display()))?;
        (utc_offset, zone) = (forecast.utc_offset, forecast.zone);
        let mut weather = forecast.slot;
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
    let mut frame = vec![0xFF; FRAME_BYTES];
    if options.settings {
        let info = SettingsInfo {
            ssid: "ExampleNetwork".into(),
            ip: "192.168.1.50".into(),
            hostname: "opentabula".into(),
            rssi: -55,
            place: options.place.clone(),
            last_update: "ok".into(),
            battery: (options.battery >= 0).then_some((options.battery as u8, 4.0)),
            // As the device draws it: its page, with a sample access code.
            qr: opentabula_core::qr::encode(b"http://192.168.1.50/#ABCDEFGH", opentabula_core::qr::Ecc::Medium)
                .unwrap_or_default(),
            code: "ABCD-EFGH".into(),
        };
        draw_settings(&mut opentabula_core::canvas::Canvas::new(&mut frame), &info);
        return Ok((frame, Outcome { ok: true, ..Default::default() }));
    }
    if options.layout.extension().is_some_and(|e| e == "json") {
        return draw_scene(options, slots);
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
    let context = Context {
        local_time: options.time,
        battery_volts: if options.battery >= 0 { 3.3 + 0.009 * options.battery as f32 } else { 0.0 },
        battery_percent: options.battery,
        width,
        height,
    };
    // The host has already checked the name: it cannot leave the folder.
    let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    Ok(run_with_libraries(&source, &name, frame, slots, context, Limits::default(), Some(&find)))
}

/// Grid of the proposed widget layout (docs/app-contract.md): 4 x 4 cells.
const CELL_W: usize = 200;
const CELL_H: usize = 120;
const GRID: usize = 4;

/// A scene file: {"widgets": [{"script": "clock.lua", "at": [0, 0], "size": [2, 1]}, ...]},
/// paths relative to the scene file. Each widget draws in its own box, sees that
/// box as WIDTH x HEIGHT with (0, 0) at its corner, and is clipped to it.
fn draw_scene(options: &Options, slots: &Value) -> Result<(Vec<u8>, Outcome), String> {
    let path = &options.layout;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scene = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
    draw_scene_value(&scene, path.parent().unwrap_or(Path::new(".")), options, slots)
}

/// Draws a scene already parsed; script paths are relative to `base`.
fn draw_scene_value(
    scene: &Value,
    base: &Path,
    options: &Options,
    slots: &Value,
) -> Result<(Vec<u8>, Outcome), String> {
    let mut frame = vec![0xFF; FRAME_BYTES];
    let mut taken = [[false; GRID]; GRID];
    let mut total = Outcome { ok: true, ..Default::default() };
    for (i, widget) in scene.get("widgets").map(Value::items).unwrap_or(&[]).iter().enumerate() {
        let script = widget.get("script").and_then(Value::as_str).ok_or(format!("widget {i}: no script"))?;
        let pair = |key: &str| -> Option<(usize, usize)> {
            let items = widget.get(key)?.items();
            Some((usize::try_from(items.first()?.as_int()?).ok()?, usize::try_from(items.get(1)?.as_int()?).ok()?))
        };
        let (col, row) = pair("at").ok_or(format!("widget {i}: \"at\" must be [column, row]"))?;
        let (w, h) = pair("size").ok_or(format!("widget {i}: \"size\" must be [columns, rows]"))?;
        if w == 0 || h == 0 || col + w > GRID || row + h > GRID {
            return Err(format!("widget {i} ({script}): outside the 4 x 4 grid"));
        }
        for cells in &mut taken[row..row + h] {
            for cell in &mut cells[col..col + w] {
                if *cell {
                    return Err(format!("widget {i} ({script}): overlaps another widget"));
                }
                *cell = true;
            }
        }
        let (box_w, box_h) = (w * CELL_W, h * CELL_H);
        let mut own = vec![0xFF; FRAME_BYTES];
        let outcome = run_file(&base.join(script), options, slots, &mut own, box_w as i32, box_h as i32)?;
        if !outcome.ok {
            // The error stays in the widget's box; the others still draw.
            own.fill(0xFF);
            let mut canvas = opentabula_core::canvas::Canvas::new(&mut own);
            let font = opentabula_core::font::find_font("sans18").unwrap();
            let rect_w = box_w as i32 - 2;
            canvas.rect(0, 0, box_w as i32, box_h as i32, opentabula_core::canvas::Black);
            canvas.text(
                font,
                6,
                6,
                &format!("{script}: {}", outcome.error),
                opentabula_core::canvas::Black,
                opentabula_core::canvas::Align::Left,
                rect_w - 10,
            );
            total.ok = false;
            total.error.push_str(&format!("{script}: {}\n", outcome.error));
        }
        for line in outcome.log.lines() {
            total.log.push_str(&format!("{script}: {line}\n"));
        }
        total.milliseconds += outcome.milliseconds;
        total.peak_memory = total.peak_memory.max(outcome.peak_memory);
        // Copy the box: cells are whole bytes wide (200 pixels = 25 bytes).
        let row_bytes = 800 / 8;
        let (x0, y0) = (col * CELL_W / 8, row * CELL_H);
        for y in 0..box_h {
            let from = y * row_bytes;
            let to = (y0 + y) * row_bytes + x0;
            frame[to..to + box_w / 8].copy_from_slice(&own[from..from + box_w / 8]);
        }
    }
    Ok((frame, total))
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
        pbm.extend(frame.iter().map(|b| !b));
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
    let cases: [Case; 6] = [
        ("with a forecast", |_| {}),
        ("before the first update", |o| {
            o.weather = None;
            o.calendar = None;
        }),
        ("no calendar set", |o| o.calendar = None),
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

/// The device's read-only web API, redrawing from the files on each request.
fn serve(options: &Options) -> Result<bool, String> {
    let listener = TcpListener::bind(("127.0.0.1", options.port)).map_err(|e| e.to_string())?;
    println!("serving http://127.0.0.1:{}/ (Ctrl+C stops)", options.port);
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let path = line.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
        let slots = match slots(options) {
            Ok(slots) => slots,
            Err(e) => {
                respond(&mut stream, "500 Internal Server Error", "text/plain", e.as_bytes());
                continue;
            }
        };
        match path.as_str() {
            "/" => respond(&mut stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            "/screen.png" | "/status.json" => match draw(options, &slots) {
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
