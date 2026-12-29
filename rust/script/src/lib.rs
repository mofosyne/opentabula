//! Runs a Lua layout script: `render(ctx)` draws one frame through the draw API.
//!
//! The Lua side is C (`csrc/host.c`), so Lua's error jumps never cross a Rust
//! frame. It calls back into the `ot_*` functions here, which never raise.

pub mod authoring;
pub mod fetch;
pub mod library;
pub mod manifest;
pub mod oem;
pub mod package;
pub mod pages;
pub mod scene;
pub mod secrets;

use core::ffi::{c_char, c_int, c_void, CStr};
use std::time::Instant;

use opentabula_core::canvas::{text_width, Align, Canvas, Color, FRAME_BYTES};
use opentabula_core::dates::{format_date, parse_date, parse_date_time};
use opentabula_core::font::find_font;
use opentabula_core::json::from_json;
use opentabula_core::slots::Value;

use crate::fetch::{FetchEnv, FetchOutcome, FetchResult, FetchState};
use opentabula_core::text::{shorten, wrap};
use opentabula_core::xml;

/// A time zone's name such as "Australia/Melbourne", up to 40 bytes, kept in a fixed array so
/// that [`Context`] stays `Copy`. Empty when unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneName {
    len: u8,
    bytes: [u8; ZoneName::MAX],
}

impl ZoneName {
    pub const MAX: usize = 40;

    /// The name, or an empty one if it is too long or not plain ASCII (a zone name is both).
    pub fn new(name: &str) -> Self {
        let mut bytes = [0; Self::MAX];
        if name.len() > Self::MAX || !name.is_ascii() {
            return ZoneName { len: 0, bytes };
        }
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        ZoneName { len: name.len() as u8, bytes }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}

/// What a script may read besides its slots.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Seconds since 1970 in local time; 0 when the clock is not set.
    pub local_time: i64,
    /// Seconds east of UTC at `local_time`, and the zone's name, when known (for `ical.parse`).
    pub utc_offset: i64,
    pub zone: ZoneName,
    pub battery_volts: f32,
    /// -1 when unknown.
    pub battery_percent: i32,
    /// The drawing area the script sees as `WIDTH` and `HEIGHT`: the screen, or
    /// a widget's box. The frame is always full size; the caller clips.
    pub width: i32,
    pub height: i32,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            local_time: 0,
            utc_offset: 0,
            zone: ZoneName::new(""),
            battery_volts: 0.0,
            battery_percent: -1,
            width: 800,
            height: 480,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub memory_bytes: usize,
    pub instructions: i64,
    pub milliseconds: u32,
}

impl Limits {
    /// For a fetch run: the same memory and instructions, and 20 s, since a
    /// request takes time.
    pub fn fetch() -> Self {
        Limits { milliseconds: 20_000, ..Limits::default() }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Limits { memory_bytes: 1024 * 1024, instructions: 5_000_000, milliseconds: 3000 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub ok: bool,
    pub error: String,
    pub peak_memory: usize,
    pub milliseconds: u32,
    /// What the script printed.
    pub log: String,
    /// The slots a draw run asked for, each once, there or not; and [`CLOCK`] if it read the
    /// time of day.
    pub read: Vec<String>,
}

/// Among [`Outcome::read`]: the script read the hour or minute, so its drawing changes as the
/// clock goes on. Not a slot name (those cannot start with "@").
pub const CLOCK: &str = "@clock";

#[repr(C)]
struct CContext {
    local_time: i64,
    battery_volts: f32,
    battery_percent: c_int,
    width: c_int,
    height: c_int,
}

#[repr(C)]
struct CLimits {
    memory_bytes: usize,
    instructions: core::ffi::c_long,
    milliseconds: u32,
}

#[repr(C)]
struct CResult {
    ok: c_int,
    error: [c_char; 256],
    peak_memory: usize,
    milliseconds: u32,
}

extern "C" {
    fn ot_script_run(
        source: *const c_char,
        len: usize,
        name: *const c_char,
        ctx: *mut c_void,
        context: *const CContext,
        limits: *const CLimits,
        libraries: c_int,
        mode: c_int,
        result: *mut CResult,
    ) -> c_int;
}

/// Finds a library's Lua source by name for `require`; `None` if there is none.
/// Names are already checked: 1 to 32 of `a-z`, `0-9` and `_`. Must not panic.
pub type Libraries<'a> = &'a dyn Fn(&str) -> Option<String>;

/// One run's state, reached from the callbacks.
struct Run<'a> {
    frame: &'a mut [u8],
    slots: &'a Value,
    settings: &'a Value,
    /// Set for a fetch run or a request run.
    fetch: Option<FetchState<'a>>,
    /// Set for a request run: the request, and (once it has answered) the answer as JSON.
    request: Option<&'a Value>,
    response: Option<String>,
    libraries: Option<Libraries<'a>>,
    context: Context,
    library_source: String,
    encoded: Vec<u8>,
    log: String,
    read: Vec<String>,
    started: Instant,
}

/// Draws `source` into `frame` (800x480, 1 bit; or two screens, the frame and its tone
/// plane for grey, docs/grey.md). `slots` is a map of slot name
/// to value. On failure the frame holds whatever was drawn; the caller decides.
pub fn run(source: &str, name: &str, frame: &mut [u8], slots: &Value, context: Context, limits: Limits) -> Outcome {
    run_with_libraries(source, name, frame, slots, context, limits, None)
}

/// As [`run`]; with `libraries` the script also gets `require(name)`, which runs
/// the library once per run and returns what it returns.
pub fn run_with_libraries(
    source: &str,
    name: &str,
    frame: &mut [u8],
    slots: &Value,
    context: Context,
    limits: Limits,
    libraries: Option<Libraries>,
) -> Outcome {
    run_widget(source, name, frame, slots, &Value::map(), context, limits, libraries)
}

/// As [`run_with_libraries`], and `ctx.settings` is the table `settings` (a map
/// of the widget's settings; see [`manifest`]).
#[allow(clippy::too_many_arguments)]
pub fn run_widget(
    source: &str,
    name: &str,
    frame: &mut [u8],
    slots: &Value,
    settings: &Value,
    context: Context,
    limits: Limits,
    libraries: Option<Libraries>,
) -> Outcome {
    assert!(frame.len() == FRAME_BYTES || frame.len() == 2 * FRAME_BYTES, "one screen, or with its tone plane");
    run_inner(0, source, name, frame, slots, settings, None, None, context, limits, libraries).0
}

/// Runs a source's `fetch(ctx)`: it has `data` (a copy of `data`, the source's own
/// data set) and `http` (GET to `env.hosts` only, at most
/// [`fetch::MAX_REQUESTS`] times), and cannot draw or read slots. The data set
/// comes back changed only if the run succeeded. Fetch runs get a longer time
/// than draw runs by default: pass [`Limits::fetch`].
#[allow(clippy::too_many_arguments)]
pub fn run_fetch(
    source: &str,
    name: &str,
    data: &Value,
    settings: &Value,
    env: &FetchEnv,
    context: Context,
    limits: Limits,
    libraries: Option<Libraries>,
) -> FetchOutcome {
    let state = FetchState { data: data.clone(), hosts: env.hosts, http: env.http, requests: 0, body: Vec::new() };
    let mut no_frame: [u8; 0] = [];
    let (outcome, result) = run_inner(
        1,
        source,
        name,
        &mut no_frame,
        &Value::map(),
        settings,
        Some(state),
        None,
        context,
        limits,
        libraries,
    );
    let result = result.unwrap_or(FetchResult { data: data.clone(), requests: 0, response: None });
    let data = if outcome.ok { result.data } else { data.clone() };
    FetchOutcome { outcome, data, requests: result.requests }
}

/// What a request run did.
#[derive(Debug)]
pub struct RequestOutcome {
    pub outcome: Outcome,
    /// The source's data set after the run: the new one if the run succeeded, else the one it
    /// started with.
    pub data: Value,
    /// The table `handle` returned, as JSON text; `None` if the run failed. See [`pages`].
    pub response: Option<String>,
}

impl Limits {
    /// For a request run: someone is waiting for the answer, so one second.
    pub fn request() -> Self {
        Limits { milliseconds: 1000, ..Limits::default() }
    }
}

/// Runs a page app's `handle(req, ctx)` for one request: `request` is the table it gets (see
/// [`pages::request_value`]). It has `data` (a copy of `data`, the source's own data set) and
/// no network, cannot draw or read slots, and returns a table, its answer. The data set comes back
/// changed only if the run succeeded. Pass [`Limits::request`].
#[allow(clippy::too_many_arguments)]
pub fn run_request(
    source: &str,
    name: &str,
    data: &Value,
    settings: &Value,
    request: &Value,
    context: Context,
    limits: Limits,
    libraries: Option<Libraries>,
) -> RequestOutcome {
    let no_network = |_: &str, _: &[(String, String)]| Err("a request run cannot use the network".to_string());
    let hosts: [String; 0] = [];
    let state = FetchState { data: data.clone(), hosts: &hosts, http: &no_network, requests: 0, body: Vec::new() };
    let mut no_frame: [u8; 0] = [];
    let (outcome, result) = run_inner(
        2,
        source,
        name,
        &mut no_frame,
        &Value::map(),
        settings,
        Some(state),
        Some(request),
        context,
        limits,
        libraries,
    );
    let result = result.unwrap_or(FetchResult { data: data.clone(), requests: 0, response: None });
    let ok = outcome.ok;
    RequestOutcome {
        outcome,
        data: if ok { result.data } else { data.clone() },
        response: if ok { result.response } else { None },
    }
}

#[allow(clippy::too_many_arguments)]
fn run_inner(
    mode: c_int,
    source: &str,
    name: &str,
    frame: &mut [u8],
    slots: &Value,
    settings: &Value,
    fetch: Option<FetchState>,
    request: Option<&Value>,
    context: Context,
    limits: Limits,
    libraries: Option<Libraries>,
) -> (Outcome, Option<FetchResult>) {
    let mut run = Run {
        frame,
        slots,
        settings,
        fetch,
        request,
        response: None,
        libraries,
        context,
        library_source: String::new(),
        encoded: Vec::new(),
        log: String::new(),
        read: Vec::new(),
        started: Instant::now(),
    };
    let c_name = std::ffi::CString::new(format!("={name}")).unwrap_or_default();
    let ccontext = CContext {
        local_time: context.local_time,
        battery_volts: context.battery_volts,
        battery_percent: context.battery_percent,
        width: context.width,
        height: context.height,
    };
    let climits = CLimits {
        memory_bytes: limits.memory_bytes,
        instructions: limits.instructions as core::ffi::c_long,
        milliseconds: limits.milliseconds,
    };
    let mut result = CResult { ok: 0, error: [0; 256], peak_memory: 0, milliseconds: 0 };
    unsafe {
        ot_script_run(
            source.as_ptr() as *const c_char,
            source.len(),
            c_name.as_ptr(),
            &mut run as *mut Run as *mut c_void,
            &ccontext,
            &climits,
            run.libraries.is_some() as c_int,
            mode,
            &mut result,
        );
    }
    let error = unsafe { CStr::from_ptr(result.error.as_ptr()) }.to_string_lossy().into_owned();
    let response = run.response.take();
    let fetched = run.fetch.take().map(|state| FetchResult { data: state.data, requests: state.requests, response });
    let outcome = Outcome {
        ok: result.ok != 0,
        error,
        peak_memory: result.peak_memory,
        milliseconds: result.milliseconds,
        log: run.log,
        read: run.read,
    };
    (outcome, fetched)
}

// ---------------------------------------------------------------- slot encoding

fn encode(value: &Value, out: &mut Vec<u8>) {
    fn string(s: &str, out: &mut Vec<u8>) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    match value {
        Value::Nil => out.push(0),
        Value::Bool(false) => out.push(1),
        Value::Bool(true) => out.push(2),
        Value::Int(i) => {
            out.push(3);
            out.extend_from_slice(&i.to_le_bytes());
        }
        Value::Number(n) => {
            out.push(4);
            out.extend_from_slice(&n.to_bits().to_le_bytes());
        }
        Value::Str(s) => {
            out.push(5);
            string(s, out);
        }
        Value::List(items) => {
            out.push(6);
            out.extend_from_slice(&(items.len() as u32).to_le_bytes());
            for item in items {
                encode(item, out);
            }
        }
        Value::Map(entries) => {
            out.push(7);
            out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for (key, item) in entries {
                string(key, out);
                encode(item, out);
            }
        }
    }
}

// ---------------------------------------------------------------- callbacks

unsafe fn run_of<'a>(ctx: *mut c_void) -> &'a mut Run<'a> {
    &mut *(ctx as *mut Run)
}

unsafe fn bytes<'a>(s: *const c_char, len: usize) -> &'a [u8] {
    if s.is_null() || len == 0 {
        &[]
    } else {
        core::slice::from_raw_parts(s as *const u8, len)
    }
}

/// BLACK 0, WHITE 1, LIGHT 2, DARK 3 (host.c); anything else as white, as before grey.
fn color(c: c_int) -> Color {
    match c {
        0 => Color::Black,
        2 => Color::Light,
        3 => Color::Dark,
        _ => Color::White,
    }
}

#[no_mangle]
unsafe extern "C" fn ot_realloc(_: *mut c_void, ptr: *mut c_void, size: usize) -> *mut c_void {
    platform::reallocate(ptr, size)
}

#[no_mangle]
unsafe extern "C" fn ot_millis(ctx: *mut c_void) -> u32 {
    run_of(ctx).started.elapsed().as_millis() as u32
}

#[no_mangle]
unsafe extern "C" fn ot_log(ctx: *mut c_void, s: *const c_char, len: usize) {
    let run = run_of(ctx);
    if run.log.len() < 4096 {
        run.log.push_str(&String::from_utf8_lossy(bytes(s, len.min(512))));
        run.log.push('\n');
    }
}

#[no_mangle]
unsafe extern "C" fn ot_draw_clear(ctx: *mut c_void, c: c_int) {
    Canvas::planes(run_of(ctx).frame).clear(color(c));
}

#[no_mangle]
unsafe extern "C" fn ot_draw_rect(ctx: *mut c_void, x: c_int, y: c_int, w: c_int, h: c_int, c: c_int, fill: c_int) {
    let mut canvas = Canvas::planes(run_of(ctx).frame);
    if fill != 0 {
        canvas.fill_rect(x, y, w, h, color(c));
    } else {
        canvas.rect(x, y, w, h, color(c));
    }
}

#[no_mangle]
unsafe extern "C" fn ot_draw_line(ctx: *mut c_void, x0: c_int, y0: c_int, x1: c_int, y1: c_int, w: c_int, c: c_int) {
    Canvas::planes(run_of(ctx).frame).line(x0, y0, x1, y1, w, color(c));
}

#[no_mangle]
unsafe extern "C" fn ot_draw_circle(ctx: *mut c_void, x: c_int, y: c_int, r: c_int, c: c_int, fill: c_int) {
    let mut canvas = Canvas::planes(run_of(ctx).frame);
    if fill != 0 {
        canvas.fill_circle(x, y, r, color(c));
    } else {
        canvas.circle(x, y, r, color(c));
    }
}

#[no_mangle]
unsafe extern "C" fn ot_draw_polygon(ctx: *mut c_void, xs: *const c_int, ys: *const c_int, n: c_int, c: c_int) {
    let points: Vec<(i32, i32)> = (0..n.max(0) as usize).map(|i| (*xs.add(i), *ys.add(i))).collect();
    Canvas::planes(run_of(ctx).frame).fill_polygon(&points, color(c));
}

#[no_mangle]
unsafe extern "C" fn ot_draw_text(
    ctx: *mut c_void,
    x: c_int,
    y: c_int,
    s: *const c_char,
    len: usize,
    font: *const c_char,
    align: c_int,
    max_w: c_int,
    c: c_int,
) -> c_int {
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    let align = match align {
        1 => Align::Center,
        2 => Align::Right,
        _ => Align::Left,
    };
    let text = String::from_utf8_lossy(bytes(s, len));
    Canvas::planes(run_of(ctx).frame).text(font, x, y, &text, color(c), align, max_w)
}

#[no_mangle]
unsafe extern "C" fn ot_text_width(_: *mut c_void, s: *const c_char, len: usize, font: *const c_char) -> c_int {
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    text_width(font, &String::from_utf8_lossy(bytes(s, len)))
}

#[no_mangle]
unsafe extern "C" fn ot_slot(ctx: *mut c_void, name: *const c_char, data: *mut *const u8, len: *mut usize) -> c_int {
    let run = run_of(ctx);
    let Ok(name) = CStr::from_ptr(name).to_str() else { return -1 };
    // Bounded: a script may ask for any number of names.
    if run.read.len() < 32 && name.len() <= 32 && !run.read.iter().any(|n| n == name) {
        run.read.push(name.to_string());
    }
    let Some(value) = run.slots.get(name) else { return -1 };
    // Kept until the next call; the C side copies it into Lua straight away.
    run.encoded.clear();
    encode(value, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
}

/// Noted as the name [`CLOCK`] among the slots read: the drawing changes by the minute.
#[no_mangle]
unsafe extern "C" fn ot_read_clock(ctx: *mut c_void) {
    let run = run_of(ctx);
    if !run.read.iter().any(|n| n == CLOCK) {
        run.read.push(CLOCK.to_string());
    }
}

#[no_mangle]
unsafe extern "C" fn ot_library(
    ctx: *mut c_void,
    name: *const c_char,
    source: *mut *const u8,
    len: *mut usize,
) -> c_int {
    let run = run_of(ctx);
    let Ok(name) = CStr::from_ptr(name).to_str() else { return -1 };
    let Some(found) = run.libraries.and_then(|find| find(name)) else { return -1 };
    // Kept until the next call; the C side loads it into Lua straight away.
    run.library_source = found;
    *source = run.library_source.as_ptr();
    *len = run.library_source.len();
    0
}

// ---------------------------------------------------------------- time/1 and text/1

unsafe fn text_of<'a>(s: *const c_char, len: usize) -> std::borrow::Cow<'a, str> {
    String::from_utf8_lossy(bytes(s, len))
}

#[no_mangle]
unsafe extern "C" fn ot_date_parse(s: *const c_char, len: usize, days: *mut i64) -> c_int {
    match parse_date(&text_of(s, len)) {
        Some(d) => {
            *days = d;
            0
        }
        None => -1,
    }
}

#[no_mangle]
unsafe extern "C" fn ot_date_time_parse(s: *const c_char, len: usize, seconds: *mut i64) -> c_int {
    match parse_date_time(&text_of(s, len)) {
        Some(t) => {
            *seconds = t;
            0
        }
        None => -1,
    }
}

/// Writes "YYYY-MM-DD" and a NUL into `out`, which holds 11 bytes.
#[no_mangle]
unsafe extern "C" fn ot_date_format(days: i64, out: *mut c_char) -> c_int {
    let Some(text) = format_date(days) else { return -1 };
    let bytes = text.as_bytes();
    if bytes.len() != 10 {
        return -1;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, 10);
    *out.add(10) = 0;
    0
}

#[no_mangle]
unsafe extern "C" fn ot_text_wrap(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    font: *const c_char,
    max_w: c_int,
    max_lines: c_int,
    data: *mut *const u8,
    data_len: *mut usize,
) -> c_int {
    let run = run_of(ctx);
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    let lines = wrap(font, &text_of(s, len), max_w, max_lines.max(0) as usize);
    // Kept until the next call; the C side copies it into Lua straight away.
    run.encoded.clear();
    encode(&Value::List(lines.into_iter().map(Value::Str).collect()), &mut run.encoded);
    *data = run.encoded.as_ptr();
    *data_len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_text_shorten(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    font: *const c_char,
    max_w: c_int,
    data: *mut *const u8,
    data_len: *mut usize,
) -> c_int {
    let run = run_of(ctx);
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    run.encoded.clear();
    run.encoded.extend_from_slice(shorten(font, &text_of(s, len), max_w).as_bytes());
    *data = run.encoded.as_ptr();
    *data_len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_json_decode(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    data: *mut *const u8,
    data_len: *mut usize,
) -> c_int {
    let run = run_of(ctx);
    let Ok(text) = core::str::from_utf8(bytes(s, len)) else { return -1 };
    let Some(value) = from_json(text) else { return -1 };
    run.encoded.clear();
    encode(&value, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *data_len = run.encoded.len();
    0
}

/// `ical.parse`: reads a whole iCalendar text in the device's time zone, as the calendar slot
/// does, and gives the value in the encoding read by `push_value`. Nonzero with a sentence in
/// `err`: the clock is not set, or the text is not one whole calendar.
#[no_mangle]
unsafe extern "C" fn ot_ical_parse(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    days: c_int,
    data: *mut *const u8,
    data_len: *mut usize,
    err: *mut c_char,
) -> c_int {
    use opentabula_core::ical::{CalendarReader, CalendarWindow};
    let run = run_of(ctx);
    let context = run.context;
    if context.local_time == 0 {
        put_err(err, "the clock is not set");
        return 1;
    }
    let window = CalendarWindow {
        now_utc: context.local_time - context.utc_offset,
        utc_offset: context.utc_offset,
        zone: context.zone.as_str().to_string(),
        days: i64::from(days),
    };
    let mut reader = CalendarReader::new(window);
    reader.feed(bytes(s, len));
    let Some(calendar) = reader.finish() else {
        put_err(err, "not one whole calendar");
        return 1;
    };
    run.encoded.clear();
    encode(&calendar, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *data_len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_qr_encode(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    level: c_char,
    modules: *mut *const u8,
    size: *mut c_int,
) -> c_int {
    use opentabula_core::qr::{encode, Ecc};
    let run = run_of(ctx);
    let ecc = match level as u8 {
        b'L' => Ecc::Low,
        b'Q' => Ecc::Quartile,
        b'H' => Ecc::High,
        _ => Ecc::Medium,
    };
    let Some(code) = encode(bytes(s, len), ecc) else { return -1 };
    run.encoded.clear();
    run.encoded.extend(code.modules.iter().map(|&dark| u8::from(dark)));
    *modules = run.encoded.as_ptr();
    *size = code.size as c_int;
    0
}

#[no_mangle]
unsafe extern "C" fn ot_settings(ctx: *mut c_void, data: *mut *const u8, len: *mut usize) -> c_int {
    let run = run_of(ctx);
    run.encoded.clear();
    encode(run.settings, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
}

// ---------------------------------------------------------------- fetch runs

/// Copies `msg` into the 128-byte `err` buffer, cut to fit.
unsafe fn put_err(err: *mut c_char, msg: &str) {
    let n = msg.len().min(127);
    core::ptr::copy_nonoverlapping(msg.as_ptr(), err as *mut u8, n);
    *err.add(n) = 0;
}

#[no_mangle]
unsafe extern "C" fn ot_request(ctx: *mut c_void, data: *mut *const u8, len: *mut usize) -> c_int {
    let run = run_of(ctx);
    let Some(request) = run.request else { return -1 };
    run.encoded.clear();
    encode(request, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_response(ctx: *mut c_void, json: *const c_char, len: usize) {
    run_of(ctx).response = Some(String::from_utf8_lossy(bytes(json, len)).into_owned());
}

#[no_mangle]
unsafe extern "C" fn ot_data_get(
    ctx: *mut c_void,
    name: *const c_char,
    data: *mut *const u8,
    len: *mut usize,
) -> c_int {
    let run = run_of(ctx);
    let (Some(state), Ok(name)) = (run.fetch.as_ref(), CStr::from_ptr(name).to_str()) else { return -1 };
    let Some(value) = state.data.get(name) else { return -1 };
    run.encoded.clear();
    encode(value, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_data_set(
    ctx: *mut c_void,
    name: *const c_char,
    json: *const c_char,
    len: usize,
    err: *mut c_char,
) -> c_int {
    let run = run_of(ctx);
    let (Some(state), Ok(name)) = (run.fetch.as_mut(), CStr::from_ptr(name).to_str()) else {
        put_err(err, "this run has no data set");
        return 1;
    };
    let Some(value) = core::str::from_utf8(bytes(json, len)).ok().and_then(from_json) else {
        put_err(err, "that value cannot be stored");
        return 1;
    };
    match crate::fetch::set_value(&mut state.data, name, value) {
        Ok(()) => 0,
        Err(e) => {
            put_err(err, &e);
            1
        }
    }
}

#[no_mangle]
unsafe extern "C" fn ot_data_keys(ctx: *mut c_void, data: *mut *const u8, len: *mut usize) -> c_int {
    let run = run_of(ctx);
    let Some(state) = run.fetch.as_ref() else { return -1 };
    run.encoded.clear();
    encode(&crate::fetch::keys(&state.data), &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_http_get(
    ctx: *mut c_void,
    url: *const c_char,
    url_len: usize,
    headers: *const c_char,
    headers_len: usize,
    status: *mut c_int,
    body: *mut *const u8,
    body_len: *mut usize,
    response_headers: *mut *const u8,
    response_headers_len: *mut usize,
    err: *mut c_char,
) -> c_int {
    use crate::fetch::{check_url, public_headers, read_headers, MAX_BODY, MAX_REQUESTS};
    let run = run_of(ctx);
    let Some(state) = run.fetch.as_mut() else {
        put_err(err, "this run cannot use the network");
        return 2;
    };
    let url = String::from_utf8_lossy(bytes(url, url_len));
    let headers = String::from_utf8_lossy(bytes(headers, headers_len));
    // Refusals first: they are errors in the script, whatever the network does.
    if let Err(e) = check_url(&url, state.hosts) {
        put_err(err, &e);
        return 2;
    }
    let pairs = match read_headers(&headers) {
        Ok(pairs) => pairs,
        Err(e) => {
            put_err(err, &e);
            return 2;
        }
    };
    if state.requests >= MAX_REQUESTS {
        put_err(err, &format!("at most {MAX_REQUESTS} requests in one fetch run"));
        return 2;
    }
    state.requests += 1;
    match (state.http)(&url, &pairs) {
        Ok(reply) if reply.body.len() > MAX_BODY => {
            put_err(err, "the response is too large");
            1
        }
        Ok(reply) => {
            state.body = reply.body;
            *status = c_int::from(reply.status);
            *body = state.body.as_ptr();
            *body_len = state.body.len();
            // The few response headers a script may see, as a table; kept until the next call.
            let mut table = Value::map();
            for (name, value) in public_headers(&reply.headers) {
                table.set(&name, value);
            }
            run.encoded.clear();
            encode(&table, &mut run.encoded);
            *response_headers = run.encoded.as_ptr();
            *response_headers_len = run.encoded.len();
            0
        }
        Err(e) => {
            put_err(err, &e);
            1
        }
    }
}

#[no_mangle]
unsafe extern "C" fn ot_xml_valid(s: *const c_char, len: usize) -> c_int {
    c_int::from(core::str::from_utf8(bytes(s, len)).is_err())
}

/// The next event of an XML text, as a list of kind, value and attributes (encoded for
/// Lua). The text was checked as UTF-8 when the iterator was made, and a Lua string
/// cannot change, so it is not checked again for every event (that would make a
/// document of n events cost n times its size).
#[no_mangle]
unsafe extern "C" fn ot_xml_next(
    ctx: *mut c_void,
    s: *const c_char,
    len: usize,
    pos: *mut usize,
    depth: *mut usize,
    pending: *mut c_char,
    data: *mut *const u8,
    data_len: *mut usize,
    err: *mut c_char,
) -> c_int {
    let run = run_of(ctx);
    let text = core::str::from_utf8_unchecked(bytes(s, len));
    let pending_name = CStr::from_ptr(pending).to_string_lossy().into_owned();
    let mut state =
        xml::State { pos: *pos, depth: *depth, pending_end: (!pending_name.is_empty()).then_some(pending_name) };
    let event = match xml::next(text, &mut state) {
        Ok(Some(event)) => event,
        Ok(None) => return 1,
        Err(e) => {
            put_err(err, &format!("{} at byte {}", e.message, e.at));
            return 2;
        }
    };
    *pos = state.pos;
    *depth = state.depth;
    // A name is at most 64 bytes, so it fits the 65-byte buffer with its NUL.
    let name = state.pending_end.unwrap_or_default();
    core::ptr::copy_nonoverlapping(name.as_ptr(), pending as *mut u8, name.len());
    *pending.add(name.len()) = 0;
    let item = match event {
        xml::Event::Start { name, attributes } => {
            let mut map = Value::map();
            for (key, value) in attributes {
                map.set(&key, value);
            }
            vec![Value::from("start"), Value::from(name), map]
        }
        xml::Event::End { name } => vec![Value::from("end"), Value::from(name), Value::Nil],
        xml::Event::Text(text) => vec![Value::from("text"), Value::from(text), Value::Nil],
    };
    run.encoded.clear();
    encode(&Value::List(item), &mut run.encoded);
    *data = run.encoded.as_ptr();
    *data_len = run.encoded.len();
    0
}

#[no_mangle]
unsafe extern "C" fn ot_font_height(font: *const c_char) -> c_int {
    find_font(&CStr::from_ptr(font).to_string_lossy()).map_or(-1, |f| f.line_height)
}

// ---------------------------------------------------------------- memory

#[cfg(target_os = "espidf")]
mod platform {
    use core::ffi::c_void;
    extern "C" {
        fn heap_caps_realloc(ptr: *mut c_void, size: usize, caps: u32) -> *mut c_void;
        fn heap_caps_free(ptr: *mut c_void);
    }
    const MALLOC_CAP_SPIRAM: u32 = 1 << 10;
    /// Script memory lives in PSRAM.
    pub unsafe fn reallocate(ptr: *mut c_void, size: usize) -> *mut c_void {
        if size == 0 {
            heap_caps_free(ptr);
            core::ptr::null_mut()
        } else {
            heap_caps_realloc(ptr, size, MALLOC_CAP_SPIRAM)
        }
    }
}

#[cfg(not(target_os = "espidf"))]
mod platform {
    use core::ffi::c_void;
    extern "C" {
        fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
        fn free(ptr: *mut c_void);
    }
    pub unsafe fn reallocate(ptr: *mut c_void, size: usize) -> *mut c_void {
        if size == 0 {
            free(ptr);
            core::ptr::null_mut()
        } else {
            realloc(ptr, size)
        }
    }
}

/// The draw API reference, for `/api.md`.
pub fn api_markdown() -> String {
    let entries: [(&str, &str); 12] = [
        ("clear([color])", "Fill the screen. Default WHITE."),
        ("rect(x, y, w, h [, {fill=, color=}])", "Rectangle outline, or filled with fill=true."),
        ("line(x1, y1, x2, y2 [, {width=, color=}])", "Straight line, width 1 to 32."),
        ("circle(x, y, r [, {fill=, color=}])", "Circle outline, or filled with fill=true."),
        ("polygon({x1,y1, x2,y2, ...} [, {color=}])", "Filled polygon, 3 to 32 points."),
        (
            "text(x, y, value [, {font=, align=, max_w=, color=}])",
            "Text with y at the top of the line. align is left, center or right about x. max_w cuts with an \
             ellipsis. The font is sans24 unless named. Returns the width drawn.",
        ),
        ("text_width(str [, font])", "Width of the text in pixels. The font is sans24 unless named."),
        (
            "slot(name)",
            "Data from a built-in connector (`weather`, `cal`, `sensors`), or the data set linked to this widget's input of that name (without \
             a source's private values); nil when there is none. The board's own sensors are \
             `slot(\"sensors\")` (`temp`, the room's temperature as best known, from a room sensor or else \
             the panel's controller, and `temp_from`, `room` or `panel`; `panel_temp`, `chip_temp`, \
             `battery_volts`, `battery_percent`, `battery_days` (about how many days the battery has left, on battery only; `battery_days_from` says `settings` or, after a few days of readings, `measured`), `powered` (on USB or mains power), `computer` (a computer is connected over USB), `wifi_rssi` (the last connection's signal, dBm), `last_fetch` (`ok`, or which sources failed), `fetched_at` (`HH:MM`, local, when a source last fetched), `read_at`, `history` for two days, `days` for 30) and, with a \
             room sensor, `slot(\"room\")` \
             (`temp`, `humidity`, `read_at`). Temperatures are in °C; the chip's is not the room's.",
        ),
        ("print(...)", "Write to the device log; in a preview, to its Log. Tables show their contents, three levels deep."),
        (
            "ctx.time([format])",
            "Local time with strftime codes aAbBdeHIjmMpSyY%. Default \"%H:%M\". nil if the clock is not set. \
             Reading the hour or minute (H I M p S) makes the screen a clock: the device redraws it with a partial \
             refresh every minute plugged in, every 3 minutes on battery, every 15 minutes or hourly on a low one.",
        ),
        ("ctx.battery()", "Returns percent, volts. nil if unknown."),
        (
            "ctx.settings",
            "A table of the widget's settings, by key, as its manifest declares them (layouts/README.md). \
             Empty for a full-screen layout.",
        ),
    ];
    let modules: [(&str, &str); 18] = [
        ("time.now()", "Local time in seconds since 1970, or nil if the clock is not set."),
        ("time.today()", "Today as \"YYYY-MM-DD\", or nil if the clock is not set."),
        ("time.date(seconds)", "The date of a time, as \"YYYY-MM-DD\"."),
        ("time.parse(text)", "\"YYYY-MM-DD\" with optional \"THH:MM[:SS]\" to seconds, or nil."),
        ("time.weekday(date [, \"long\"])", "\"Sat\" (or \"Saturday\"), or nil if it is not a date."),
        ("time.add_days(date, n)", "The date n days later (or earlier), or nil."),
        ("time.days_between(a, b)", "Days from date a to date b, or nil."),
        ("time.format(seconds, format)", "Like ctx.time, for any time."),
        (
            "text.wrap(str, max_w [, {font=, lines=}])",
            "Lines no wider than max_w; with lines, the last kept ends in an ellipsis if text is left over.",
        ),
        ("text.shorten(str, max_w [, font])", "The text cut to fit, ending in an ellipsis when cut."),
        (
            "text.fit(str, max_w [, fonts])",
            "The first font, largest first, in which the text fits on one line, or nil. Default: bold48, \
             bold32, bold24, sans24, sans18.",
        ),
        ("text.height(font)", "The font's line height in pixels: sans18 22, sans24 and bold24 29, bold32 38, bold48 57, digits128 150."),
        (
            "xml.events(text)",
            "An iterator, `for kind, value, attributes in xml.events(text)`: \"start\", the tag's name and a table of \
             its attributes; \"end\" and the name; \"text\" and the text (entities decoded; CDATA included). No \
             tree: a feed costs no more memory than its largest text. Names are as written (`dc:creator`). A \
             document with a DTD, or one that is not well formed, is an error where it is found. Up to 512 KB, \
             32 tags deep.",
        ),
        (
            "ical.parse(text [, days])",
            "Reads one whole iCalendar text in the device's time zone, as the calendar slot is read, and gives the \
             same table: `today`, `tomorrow` (\"YYYY-MM-DD\"), `events` (each `date`, `title`, `all_day`, and where \
             they apply `start`, `end` and `until`), `more`, `skipped`, `incomplete`, and for month and year views \
             `first` (\"YYYY-MM-DD\", 37 days ago), `busy` (a digit a day from `first` to a year ahead: the \
             events that day, 9 for nine or more) and `days` (up to three titles a day from `first` to six weeks \
             ahead: `d` days from `first`, `s` the title cut to 24 bytes, `t` its start). `days` (1 to 31, \
             default 8) is how far ahead events are listed. nil and a message if the text is not one whole calendar; an error \
             if the clock is not set. Up to 512 KB.",
        ),
        ("json.decode(text)", "A Lua value, or nil and a message if it is not valid JSON. null becomes nil."),
        (
            "json.encode(value)",
            "JSON text. Tables with keys 1 to n become lists, others objects with sorted string keys; an empty \
             table becomes {}.",
        ),
        (
            "qr.encode(text [, level])",
            "A QR code: its size in modules and a string of \"1\" (dark) and \"0\", row by row; nil if the text \
             does not fit. Level \"L\", \"M\" (default), \"Q\" or \"H\" (more survives damage, less fits).",
        ),
        (
            "qr.draw(text, x, y [, {size, scale, border, level}])",
            "Draws a QR code with its top left at x, y: black on a white quiet zone of `border` modules (default \
             2). `scale` is pixels per module (default 2), or `size` picks the largest scale that fits that many \
             pixels. The width drawn, or nil if it does not fit.",
        ),
    ];
    let fetch_api: [(&str, &str); 5] = [
        ("data.get(name)", "The value in the source's data set, or nil."),
        (
            "data.set(name, value)",
            "Sets a value (anything json.encode takes); nil removes it. Over 256 KB is an error.",
        ),
        ("data.keys()", "The names in the data set, sorted."),
        (
            "http.get(url [, headers])",
            "status, body, response headers of a GET; or nil and a reason when the request failed. Only https:// \
             on the manifest's hosts, or the address of a `site` setting, which on the local network may be \
             http:// with a port: anything else is an error. headers: a table of strings. \
             The response headers are a table of the few a script may see, names in lower case: etag, \
             last-modified, content-type, retry-after. Send `If-None-Match` with a kept etag to get 304 and no \
             body when nothing changed.",
        ),
        ("print(...)", "Write to the device log; in a preview, to its Log. Tables show their contents, three levels deep."),
    ];
    let mut out = String::from(
        "# Draw API\n\nGenerated from `rust/script/src/lib.rs`.\n\nHow to start, the forecast's fields and a whole example: docs/make-a-widget.md.\n\nA script defines `render(ctx)`. WIDTH x HEIGHT is the area it draws in: a widget's own box, or the whole screen (800 x 480) for a full-screen layout. Colours are \
         BLACK, WHITE, LIGHT and DARK, and (0, 0) is the top left of that area. LIGHT and DARK are greys; drawn in black and white (the device until it draws grey, docs/grey.md), LIGHT shows as white and DARK as black.\n\n| Call | What it does |\n|---|---|\n",
    );
    for (signature, doc) in entries {
        out.push_str(&format!("| `{signature}` | {doc} |\n"));
    }
    out.push_str(
        "\n## Modules\n\nLoaded with `local time = require(\"time/1\")`, `require(\"text/1\")`, `require(\"json/1\")`, `require(\"qr/1\")`, `require(\"xml/1\")` or, in built-in code only and not in packages, `require(\"ical/1\")`. Give text/1 another local name (`local words = ...`): `text` would hide the `text()` call. Dates are \
         \"YYYY-MM-DD\" text in local time. In these calls (not in `text()`) the font defaults to sans18.\n\n| Call | What it does |\n|---|---|\n",
    );
    for (signature, doc) in modules {
        out.push_str(&format!("| `{signature}` | {doc} |\n"));
    }
    out.push_str(
        "\n## Fetch runs\n\nA source defines `fetch(ctx)` instead of `render(ctx)`, and is run when its data is due. \
         It cannot draw and has no slots: it has its own data set and, for the hosts its manifest lists, HTTP. \
         `ctx` has `time`, `battery` and `settings`; the modules and libraries work as in a draw run. A run that \
         fails changes nothing; one that returns normally keeps what it set. At most 4 requests, 512 KB a \
         response, 256 KB of data, 20 s.\n\n| Call | What it does |\n|---|---|\n",
    );
    for (signature, doc) in fetch_api {
        out.push_str(&format!("| `{signature}` | {doc} |\n"));
    }
    out.push_str(
        "\nA name is 1 to 32 of a-z, 0-9 and _; one starting with _ stays with the source (widgets never get it).\n",
    );
    out.push_str(
        "\n## Request runs (page apps)\n\nA source whose manifest has `\"pages\": true` defines `handle(req, ctx)`; it is \
         run for each request to `/apps/ID/...`, one at a time. It has `data` (its own data set, changed only if the \
         run returns normally) and `ctx` as in a fetch run, but no `http`: it cannot reach the network. \
         `\"fetch\": false` in the manifest says the source has no `fetch(ctx)`. 1 s, 1 MB, 5 million instructions.\n\n\
         `req` is a table: `method` (`GET` or `POST`), `base` (`/apps/ID`, to build links with), `path` (below the \
         app, `/` for its root, no `..`), `query` and `form` (tables of text; up to 32 fields; `form` only for a \
         posted form), `body` (up to 16 KB) and `json` (the body decoded, if it was sent as JSON).\n\n\
         `handle` returns a table with exactly one of `html` (the body of a page, up to 64 KB; the host adds the \
         head, a bar naming the app and some style), `json` (any value) or `redirect` (a path in the app, such as \
         `\"/\"`; the browser is sent there with 303), and optionally `status` (200, 400, 403, 404, 405, 409, 422, \
         429 or 500). Every page is sent with a policy that blocks scripts and anything loaded from elsewhere: use \
         plain HTML and forms, and escape what people typed (`layouts/lib/html.lua` has `esc`).\n",
    );
    out.push_str(
        "\nFonts: `sans18`, `sans24`, `bold24`, `bold32`, `bold48`, `digits128` (`digits128` has only digits \
         and `% - . : ? °`).\n\nAvailable Lua libraries: base (without dofile, loadfile, load), table, string, \
         math, utf8.\n",
    );
    out
}
