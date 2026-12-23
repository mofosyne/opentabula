//! Runs the weather layout and a set of misbehaving scripts through Berry, and on
//! the board compares with native Lua running the same layout.

use core::ffi::{c_char, c_void, CStr};
use std::time::Instant;

use opentabula_core::canvas::{text_width, Align, Black, Canvas, Color, White, FRAME_BYTES};
use opentabula_core::font::find_font;
use opentabula_core::json::to_json;
use opentabula_core::weather::parse_open_meteo;

const LAYOUT: &str = include_str!("../../scripts/weather.be");
const LUA_LAYOUT: &str = include_str!("../../../../../../firmware/scripts/weather.lua");
/// The Lua layout and the same data drawn by the C++ on the PC.
const EXPECTED: &[u8] = include_bytes!("../../../wasm-trial/build/native.pbm");
const FORECAST: &str = include_str!("../../../../../../tests/fixtures/open-meteo.json");
const MEMORY: usize = 512 * 1024;
/// Berry instructions; set after measuring the layout.
const LIMIT: u32 = 2_000_000;

#[repr(C)]
struct Report {
    error: [c_char; 160],
    peak_memory: usize,
    leaked: usize,
    instructions: u32,
}

extern "C" {
    fn ot_berry_run(
        script: *const c_char,
        len: i32,
        ctx: *mut c_void,
        memory_limit: usize,
        instruction_limit: u32,
        report: *mut Report,
    ) -> i32;
}

/// What one run is given, and what it produces.
struct State {
    frame: Vec<u8>,
    weather: String,
    local_time: i64,
    battery: i32,
    log: String,
}

enum Outcome {
    Drawn,
    Failed(String),
    Stopped(String),
}

struct Run {
    outcome: Outcome,
    peak: usize,
    leaked: usize,
    instructions: u32,
}

fn run(script: &str, state: &mut State, memory: usize, limit: u32) -> Run {
    state.frame.clear();
    state.frame.resize(FRAME_BYTES, 0xFF);
    state.log.clear();
    let mut report = Report { error: [0; 160], peak_memory: 0, leaked: 0, instructions: 0 };
    let status = unsafe {
        ot_berry_run(
            script.as_ptr() as *const c_char,
            script.len() as i32,
            state as *mut State as *mut c_void,
            memory,
            limit,
            &mut report,
        )
    };
    let error = unsafe { CStr::from_ptr(report.error.as_ptr()) }.to_string_lossy().into_owned();
    let outcome = match status {
        0 => Outcome::Drawn,
        1 => Outcome::Failed(error),
        _ => Outcome::Stopped(error),
    };
    Run { outcome, peak: report.peak_memory, leaked: report.leaked, instructions: report.instructions }
}

// ---------------------------------------------------------------- called by the C binding

unsafe fn state<'a>(ctx: *mut c_void) -> &'a mut State {
    &mut *(ctx as *mut State)
}
unsafe fn bytes<'a>(s: *const c_char, len: i32) -> &'a [u8] {
    if s.is_null() || len <= 0 {
        &[]
    } else {
        core::slice::from_raw_parts(s as *const u8, len as usize)
    }
}
fn color(c: i32) -> Color {
    if c == 0 {
        Black
    } else {
        White
    }
}

#[no_mangle]
unsafe extern "C" fn ot_clear(ctx: *mut c_void, c: i32) {
    Canvas::new(&mut state(ctx).frame).clear(color(c));
}
#[no_mangle]
unsafe extern "C" fn ot_rect(ctx: *mut c_void, x: i32, y: i32, w: i32, h: i32, c: i32, fill: i32) {
    let mut canvas = Canvas::new(&mut state(ctx).frame);
    if fill != 0 {
        canvas.fill_rect(x, y, w, h, color(c));
    } else {
        canvas.rect(x, y, w, h, color(c));
    }
}
#[no_mangle]
unsafe extern "C" fn ot_line(ctx: *mut c_void, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, c: i32) {
    Canvas::new(&mut state(ctx).frame).line(x0, y0, x1, y1, width, color(c));
}
#[no_mangle]
unsafe extern "C" fn ot_circle(ctx: *mut c_void, x: i32, y: i32, r: i32, c: i32, fill: i32) {
    let mut canvas = Canvas::new(&mut state(ctx).frame);
    if fill != 0 {
        canvas.fill_circle(x, y, r, color(c));
    } else {
        canvas.circle(x, y, r, color(c));
    }
}
#[no_mangle]
unsafe extern "C" fn ot_polygon(ctx: *mut c_void, xs: *const i32, ys: *const i32, n: i32, c: i32) {
    let list: Vec<(i32, i32)> = (0..n as usize).map(|i| (*xs.add(i), *ys.add(i))).collect();
    Canvas::new(&mut state(ctx).frame).fill_polygon(&list, color(c));
}
#[no_mangle]
unsafe extern "C" fn ot_text(
    ctx: *mut c_void,
    x: i32,
    y: i32,
    s: *const c_char,
    len: i32,
    font: *const c_char,
    align: i32,
    max_w: i32,
    c: i32,
) -> i32 {
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    let align = match align {
        1 => Align::Center,
        2 => Align::Right,
        _ => Align::Left,
    };
    let text = String::from_utf8_lossy(bytes(s, len));
    Canvas::new(&mut state(ctx).frame).text(font, x, y, &text, color(c), align, max_w)
}
#[no_mangle]
unsafe extern "C" fn ot_text_width(_: *mut c_void, s: *const c_char, len: i32, font: *const c_char) -> i32 {
    let Some(font) = find_font(&CStr::from_ptr(font).to_string_lossy()) else { return -1 };
    text_width(font, &String::from_utf8_lossy(bytes(s, len)))
}
#[no_mangle]
unsafe extern "C" fn ot_slot(ctx: *mut c_void, name: *const c_char, json: *mut *const c_char, len: *mut i32) -> i32 {
    if CStr::from_ptr(name).to_bytes() != b"weather" {
        return -1;
    }
    let weather = &state(ctx).weather;
    *json = weather.as_ptr() as *const c_char;
    *len = weather.len() as i32;
    0
}
#[no_mangle]
unsafe extern "C" fn ot_local_time(ctx: *mut c_void) -> i64 {
    state(ctx).local_time
}
#[no_mangle]
unsafe extern "C" fn ot_log(ctx: *mut c_void, s: *const c_char, len: i32) {
    let state = state(ctx);
    if state.log.len() < 4096 {
        state.log.push_str(&String::from_utf8_lossy(bytes(s, len)));
    }
}
#[no_mangle]
unsafe extern "C" fn ot_battery_percent(ctx: *mut c_void) -> i32 {
    state(ctx).battery
}

// ---------------------------------------------------------------- the trial

fn say(line: &str) {
    #[cfg(target_os = "espidf")]
    log::info!("trial: {line}");
    #[cfg(not(target_os = "espidf"))]
    println!("{line}");
}

fn verdict(name: &str, passed: bool, detail: &str) {
    say(&format!("{} {name}: {detail}", if passed { "PASS" } else { "FAIL" }));
}

fn weather_slot() -> String {
    let mut slot = parse_open_meteo(FORECAST, "Melbourne").expect("fixture").slot;
    slot.set("updated", "09:00").set("updated_day", "Sat 28 Nov").set("stale", false);
    to_json(&slot)
}

fn fresh_state() -> State {
    State { frame: Vec::new(), weather: weather_slot(), local_time: 1_795_856_400, battery: 87, log: String::new() }
}

/// The frame differs from the expected PBM (1 = black) in this many bytes.
fn differences(frame: &[u8]) -> usize {
    let pixels = &EXPECTED[EXPECTED.len() - frame.len()..];
    frame.iter().zip(pixels).filter(|(a, b)| **a != !**b).count()
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn memory(label: &str) {
    #[cfg(target_os = "espidf")]
    unsafe {
        use esp_idf_svc::sys;
        say(&format!(
            "memory {label}: {} internal, {} PSRAM free",
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL),
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM)
        ));
    }
    let _ = label;
}

#[cfg(target_os = "espidf")]
extern "C" {
    fn trial_native_draw(
        frame: *mut u8,
        script: *const u8,
        script_len: i32,
        weather: *const u8,
        weather_len: i32,
        local_time: i64,
        percent: i32,
        millivolts: i32,
    ) -> i32;
}

fn native_comparison() {
    #[cfg(target_os = "espidf")]
    {
        let weather = weather_slot();
        let mut frame = vec![0u8; FRAME_BYTES];
        for round in 0..3 {
            let start = Instant::now();
            let status = unsafe {
                trial_native_draw(
                    frame.as_mut_ptr(),
                    LUA_LAYOUT.as_ptr(),
                    LUA_LAYOUT.len() as i32,
                    weather.as_ptr(),
                    weather.len() as i32,
                    1_795_856_400,
                    87,
                    4050,
                )
            };
            verdict(
                "native Lua on this chip",
                status == 0 && differences(&frame) == 0,
                &format!("run {round}: {:.1} ms, {} bytes differ", ms(start), differences(&frame)),
            );
        }
    }
    let _ = LUA_LAYOUT;
}

enum Expect {
    Runs,
    Fails(&'static str),
    Stopped(&'static str),
}

fn run_all() {
    memory("at start");
    let mut weather = fresh_state();
    for round in 0..3 {
        let start = Instant::now();
        let result = run(LAYOUT, &mut weather, MEMORY, LIMIT);
        let time = ms(start);
        let wrong = differences(&weather.frame);
        let detail = format!(
            "run {round}: {time:.1} ms, {} instructions, peak {} bytes, {wrong} bytes differ",
            result.instructions, result.peak
        );
        match result.outcome {
            Outcome::Drawn => verdict("weather layout", wrong == 0 && result.leaked == 0, &detail),
            Outcome::Failed(e) | Outcome::Stopped(e) => verdict("weather layout", false, &format!("{detail} {e}")),
        }
    }
    if std::env::args().any(|a| a == "--frame") {
        std::fs::write("../build/berry.raw", &weather.frame).ok();
    }
    memory("after drawing");
    native_comparison();

    use Expect::{Fails, Runs, Stopped};
    let deep = format!("x = {}1", "(".repeat(5000));
    let cases: [(&str, &str, Expect); 16] = [
        ("script error", "def render(ctx) raise 'value_error', 'boom' end", Fails("boom")),
        (
            "errors caught by the script",
            "def render(ctx) for i: 1 .. 200 try raise 'value_error', str(i) except .. end \
             try var t = nil t.x() except .. end end end",
            Runs,
        ),
        ("bad argument to a host call", "def render(ctx) rect('a') end", Fails("number expected")),
        ("bad options", "def render(ctx) rect(1, 2, 3, 4, 5) end", Fails("options must be a map")),
        ("syntax error", "def (", Fails("script:1:")),
        ("endless recursion", "def f() return 1 + f() end def render(ctx) f() end", Fails("")),
        ("deeply nested source", &deep, Fails("")),
        ("memory bomb", "BIG = 'x' for i: 1 .. 13 BIG += BIG end def render(ctx) var t = [] while true t.push(BIG + str(t.size())) end end", Fails("memory")),
        ("out of memory cannot be caught", "BIG = 'x' for i: 1 .. 13 BIG += BIG end def render(ctx) var t = [] while true try t.push(BIG + str(t.size())) except .. t = [] end end end", Fails("memory")),
        ("huge allocation", "def render(ctx) var s = 'x' while true s = s + s end end", Fails("memory")),
        ("endless loop", "def render(ctx) while true end end", Stopped("instruction")),
        ("loop inside try", "def render(ctx) while true try while true end except .. end end end", Stopped("instruction")),
        ("exit", "def render(ctx) import os os.exit(1) end", Fails("")),
        ("no file access", "def render(ctx) var f = open('berry-trial-file', 'w') end", Fails("")),
        ("print goes to the log", "def render(ctx) print('hello') if true raise 'value_error', 'logged' end end", Fails("logged")),
        ("still works afterwards", "def render(ctx) rect(0, 0, 10, 10, {'fill': true}) end", Runs),
    ];
    for (name, script, expect) in &cases {
        let mut state = fresh_state();
        let start = Instant::now();
        let result = run(script, &mut state, MEMORY, LIMIT);
        let time = ms(start);
        let stopped = matches!(result.outcome, Outcome::Stopped(_));
        let leak = if result.leaked > 0 && !stopped { format!(", {} bytes left after delete", result.leaked) } else { String::new() };
        let (passed, detail) = match (expect, result.outcome) {
            (Runs, Outcome::Drawn) => (true, String::new()),
            (Fails(text), Outcome::Failed(e)) => (e.contains(text), e),
            (Stopped(text), Outcome::Stopped(e)) => (e.contains(text), e),
            (_, Outcome::Drawn) => (false, "drawn".into()),
            (_, Outcome::Failed(e)) => (false, format!("failed: {e}")),
            (_, Outcome::Stopped(e)) => (false, format!("stopped: {e}")),
        };
        let detail = if state.log.is_empty() { detail } else { format!("{detail} [log: {}]", state.log.trim()) };
        let shortened: String = detail.chars().take(100).collect();
        verdict(name, passed, &format!("{time:.0} ms, peak {}{leak} {shortened}", result.peak));
    }

    memory("before 100 failing runs");
    let mut failing = fresh_state();
    let all = (0..100).all(|_| {
        matches!(run("def render(ctx) raise 'value_error', 'again' end", &mut failing, MEMORY, LIMIT).outcome, Outcome::Failed(_))
    });
    verdict("100 failing runs", all, "each came back as an error");
    memory("after 100 failing runs");
    let all = (0..100).all(|_| {
        matches!(run("def render(ctx) while true end end", &mut failing, MEMORY, 100_000).outcome, Outcome::Stopped(_))
    });
    verdict("100 stopped runs", all, "each stopped");
    memory("after 100 stopped runs");
    say("done");
}

#[cfg(target_os = "espidf")]
fn main() {
    use esp_idf_svc::hal::delay::FreeRtos;
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    FreeRtos::delay_ms(3000); // let the host open the USB port
    std::thread::Builder::new().stack_size(32 * 1024).spawn(run_all).expect("thread").join().ok();
    loop {
        FreeRtos::delay_ms(1000);
    }
}

#[cfg(not(target_os = "espidf"))]
fn main() {
    run_all();
}
