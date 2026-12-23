//! Runs the weather layout and a set of misbehaving scripts through the engine.

mod host;

use std::time::Instant;

use opentabula_core::json::to_json;
use opentabula_core::weather::parse_open_meteo;

const ENGINE: &[u8] = include_bytes!("../../build/engine.wasm");
/// The same layout and data drawn by the C++ on the PC.
const EXPECTED: &[u8] = include_bytes!("../../build/native.pbm");
const LAYOUT: &str = include_str!("../../../../../../firmware/scripts/weather.lua");
const FORECAST: &str = include_str!("../../../../../../tests/fixtures/open-meteo.json");
/// About five times what the weather layout needs (found with `--instructions`).
const LIMIT: i32 = 32_000_000;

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

fn state(script: &str) -> host::State {
    host::State {
        frame: Vec::new(),
        script: script.as_bytes().to_vec(),
        weather: weather_slot(),
        local_time: 1_795_856_400,
        battery: (87, 4050),
        log: String::new(),
    }
}

/// The frame differs from the expected PBM (1 = black) in this many bytes.
fn differences(frame: &[u8]) -> usize {
    let pixels = &EXPECTED[EXPECTED.len() - frame.len()..];
    frame.iter().zip(pixels).filter(|(a, b)| **a != !**b).count()
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

enum Expect {
    /// Runs to the end.
    Runs,
    /// The script fails with this in its message.
    Fails(&'static str),
    /// The runtime stops it with this in its reason.
    Stopped(&'static str),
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
        let mut frame = vec![0u8; 48000];
        for round in 0..3 {
            let start = Instant::now();
            let status = unsafe {
                trial_native_draw(
                    frame.as_mut_ptr(),
                    LAYOUT.as_ptr(),
                    LAYOUT.len() as i32,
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
                &format!("run {round}: {:.0} ms, {} bytes differ", ms(start), differences(&frame)),
            );
        }
    }
}

fn run_all() {
    memory("at start");
    if !host::init() {
        return verdict("runtime", false, "cannot start");
    }
    say(&format!("engine module: {} bytes", ENGINE.len()));
    let start = Instant::now();
    let module = match host::Module::load(ENGINE) {
        Ok(module) => module,
        Err(error) => return verdict("load", false, &error),
    };
    verdict("load", true, &format!("{:.0} ms", ms(start)));
    memory("with the module loaded");

    let mut weather = state(LAYOUT);
    for round in 0..3 {
        let start = Instant::now();
        match module.run(&mut weather, LIMIT) {
            Ok((result, bytes)) => {
                let time = ms(start);
                let wrong = differences(&weather.frame);
                verdict(
                    "weather layout",
                    result == 0 && wrong == 0,
                    &format!(
                        "run {round}: {time:.0} ms, {bytes} bytes of module memory, {wrong} bytes differ {}",
                        weather.log
                    ),
                );
            }
            Err(error) => verdict("weather layout", false, &error.to_string()),
        }
    }
    memory("after drawing");
    if option_env!("TRIAL_QUICK").is_some() {
        return say("done");
    }

    // How many instructions the layout needs, to the nearest million.
    if std::env::args().any(|a| a == "--instructions") {
        let (mut low, mut high) = (0, LIMIT);
        while high - low > 1_000_000 {
            let middle = low + (high - low) / 2;
            if module.run(&mut weather, middle).is_ok() {
                high = middle;
            } else {
                low = middle;
            }
        }
        say(&format!("weather layout needs about {high} instructions"));
    }
    native_comparison();

    use Expect::{Fails, Runs, Stopped};
    let deep = format!("x = {}1", "(".repeat(5000));
    let cases: [(&str, &str, Expect); 11] = [
        ("script error", "function render() error('boom') end", Fails("boom")),
        (
            "errors caught by the script",
            "function render() for i = 1, 200 do assert(not pcall(error, i)) \
             assert(pcall(function() assert(not pcall(function() local t; return t.x end)) end)) end end",
            Runs,
        ),
        ("bad argument to a host call", "function render() rect('a') end", Fails("number expected")),
        ("syntax error", "function (", Fails("script:1:")),
        ("endless recursion", "local function f() return 1 + f() end function render() f() end", Fails("")),
        ("deeply nested source", &deep, Fails("stack overflow")),
        ("memory bomb", "function render() local t = {} while true do t[#t+1] = string.rep('x', 10000) .. #t end end", Fails("memory")),
        ("huge allocation", "function render() string.rep('x', 1 << 30) end", Fails("memory")),
        ("endless loop", "function render() while true do end end", Stopped("instruction")),
        ("loop inside pcall", "function render() while true do pcall(function() while true do end end) end end", Stopped("instruction")),
        ("still works afterwards", "function render() rect(0, 0, 10, 10, {fill=true}) end", Runs),
    ];
    for (name, script, expect) in &cases {
        let mut run = state(script);
        let start = Instant::now();
        // The cases that must run out of memory need room to get there.
        let limit = if matches!(expect, Fails(_)) { 8 * LIMIT } else { LIMIT };
        let outcome = module.run(&mut run, limit);
        let time = ms(start);
        let (passed, detail) = match (expect, outcome) {
            (Runs, Ok((0, _))) => (true, String::new()),
            (Fails(text), Ok((1, _))) => (run.log.contains(text), run.log.clone()),
            (Stopped(text), Err(reason)) => (reason.contains(text), reason),
            (_, Ok((code, _))) => (false, format!("result {code} {}", run.log)),
            (_, Err(reason)) => (false, reason),
        };
        let shortened: String = detail.chars().take(110).collect();
        verdict(name, passed, &format!("{time:.0} ms {shortened}"));
    }

    memory("before 100 failing runs");
    let mut failing = state("function render() error('again') end");
    let all = (0..100).all(|_| matches!(module.run(&mut failing, LIMIT), Ok((1, _))));
    verdict("100 failing runs", all, "each came back as an error");
    memory("after 100 failing runs");
    drop(module);
    memory("after unloading");
    say("done");
}

#[cfg(target_os = "espidf")]
fn main() {
    use esp_idf_svc::hal::delay::FreeRtos;
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    FreeRtos::delay_ms(3000); // let the host open the USB port
    // WAMR expects to be called from a POSIX thread.
    std::thread::Builder::new().stack_size(32 * 1024).spawn(run_all).expect("thread").join().ok();
    loop {
        FreeRtos::delay_ms(1000);
    }
}

#[cfg(not(target_os = "espidf"))]
fn main() {
    run_all();
}
