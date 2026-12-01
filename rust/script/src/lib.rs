//! Runs a Lua layout script: `render(ctx)` draws one frame through the draw API.
//!
//! The Lua side is C (`csrc/host.c`), so Lua's error jumps never cross a Rust
//! frame. It calls back into the `ot_*` functions here, which never raise.

pub mod manifest;
pub mod scene;

use core::ffi::{c_char, c_int, c_void, CStr};
use std::time::Instant;

use opentabula_core::canvas::{text_width, Align, Canvas, Color, FRAME_BYTES};
use opentabula_core::dates::{format_date, parse_date, parse_date_time};
use opentabula_core::font::find_font;
use opentabula_core::json::from_json;
use opentabula_core::slots::Value;
use opentabula_core::text::{shorten, wrap};

/// What a script may read besides its slots.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Seconds since 1970 in local time; 0 when the clock is not set.
    pub local_time: i64,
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
        Context { local_time: 0, battery_volts: 0.0, battery_percent: -1, width: 800, height: 480 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub memory_bytes: usize,
    pub instructions: i64,
    pub milliseconds: u32,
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
}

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
    libraries: Option<Libraries<'a>>,
    library_source: String,
    encoded: Vec<u8>,
    log: String,
    started: Instant,
}

/// Draws `source` into `frame` (800x480, 1 bit). `slots` is a map of slot name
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
    assert_eq!(frame.len(), FRAME_BYTES);
    let mut run = Run {
        frame,
        slots,
        settings,
        libraries,
        library_source: String::new(),
        encoded: Vec::new(),
        log: String::new(),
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
            &mut result,
        );
    }
    let error = unsafe { CStr::from_ptr(result.error.as_ptr()) }.to_string_lossy().into_owned();
    Outcome {
        ok: result.ok != 0,
        error,
        peak_memory: result.peak_memory,
        milliseconds: result.milliseconds,
        log: run.log,
    }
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

fn color(c: c_int) -> Color {
    if c == 0 {
        Color::Black
    } else {
        Color::White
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
    Canvas::new(run_of(ctx).frame).clear(color(c));
}

#[no_mangle]
unsafe extern "C" fn ot_draw_rect(ctx: *mut c_void, x: c_int, y: c_int, w: c_int, h: c_int, c: c_int, fill: c_int) {
    let mut canvas = Canvas::new(run_of(ctx).frame);
    if fill != 0 {
        canvas.fill_rect(x, y, w, h, color(c));
    } else {
        canvas.rect(x, y, w, h, color(c));
    }
}

#[no_mangle]
unsafe extern "C" fn ot_draw_line(ctx: *mut c_void, x0: c_int, y0: c_int, x1: c_int, y1: c_int, w: c_int, c: c_int) {
    Canvas::new(run_of(ctx).frame).line(x0, y0, x1, y1, w, color(c));
}

#[no_mangle]
unsafe extern "C" fn ot_draw_circle(ctx: *mut c_void, x: c_int, y: c_int, r: c_int, c: c_int, fill: c_int) {
    let mut canvas = Canvas::new(run_of(ctx).frame);
    if fill != 0 {
        canvas.fill_circle(x, y, r, color(c));
    } else {
        canvas.circle(x, y, r, color(c));
    }
}

#[no_mangle]
unsafe extern "C" fn ot_draw_polygon(ctx: *mut c_void, xs: *const c_int, ys: *const c_int, n: c_int, c: c_int) {
    let points: Vec<(i32, i32)> = (0..n.max(0) as usize).map(|i| (*xs.add(i), *ys.add(i))).collect();
    Canvas::new(run_of(ctx).frame).fill_polygon(&points, color(c));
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
    Canvas::new(run_of(ctx).frame).text(font, x, y, &text, color(c), align, max_w)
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
    let Some(value) = run.slots.get(name) else { return -1 };
    // Kept until the next call; the C side copies it into Lua straight away.
    run.encoded.clear();
    encode(value, &mut run.encoded);
    *data = run.encoded.as_ptr();
    *len = run.encoded.len();
    0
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
             ellipsis. Returns the width drawn.",
        ),
        ("text_width(str [, font])", "Width of the text in pixels."),
        ("slot(name)", "Data from a connector, or nil when there is none."),
        ("print(...)", "Write to the device log."),
        (
            "ctx.time([format])",
            "Local time with strftime codes aAbBdeHIjmMpSyY%. Default \"%H:%M\". nil if the clock is not set.",
        ),
        ("ctx.battery()", "Returns percent, volts. nil if unknown."),
        (
            "ctx.settings",
            "A table of the widget's settings, by key, as its manifest declares them (layouts/README.md). \
             Empty for a full-screen layout.",
        ),
    ];
    let modules: [(&str, &str); 16] = [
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
        ("text.height(font)", "The font's line height in pixels."),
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
    let mut out = String::from(
        "# Draw API\n\nGenerated from `rust/script/src/lib.rs`.\n\nA script defines `render(ctx)`. The screen is WIDTH x HEIGHT (800 x 480), colours are \
         BLACK and WHITE, and (0, 0) is the top left.\n\n| Call | What it does |\n|---|---|\n",
    );
    for (signature, doc) in entries {
        out.push_str(&format!("| `{signature}` | {doc} |\n"));
    }
    out.push_str(
        "\n## Modules\n\nLoaded with `local time = require(\"time/1\")`, `require(\"text/1\")`, `require(\"json/1\")` or `require(\"qr/1\")`. Dates are \
         \"YYYY-MM-DD\" text in local time. The font defaults to sans18.\n\n| Call | What it does |\n|---|---|\n",
    );
    for (signature, doc) in modules {
        out.push_str(&format!("| `{signature}` | {doc} |\n"));
    }
    out.push_str(
        "\nFonts: `sans18`, `sans24`, `bold24`, `bold32`, `bold48`, `digits128` (`digits128` has only digits \
         and `% - . : ? °`).\n\nAvailable Lua libraries: base (without dofile, loadfile, load), table, string, \
         math, utf8.\n",
    );
    out
}
