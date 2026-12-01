use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;
use opentabula_core::weather::parse_open_meteo;
use opentabula_script::{run, run_with_libraries, Context, Limits};

const LAYOUT: &str = include_str!("../../../firmware/scripts/weather.lua");
const FORECAST: &str = include_str!("../../../tests/fixtures/open-meteo.json");

fn slots() -> Value {
    let mut weather = parse_open_meteo(FORECAST, "Melbourne").expect("fixture").slot;
    weather.set("updated", "09:00").set("updated_day", "Sat 28 Nov").set("stale", false);
    let mut slots = Value::map();
    slots.set("weather", weather);
    slots
}

fn context() -> Context {
    Context { local_time: 1_795_856_400, battery_volts: 4.05, battery_percent: 87, ..Default::default() }
}

fn draw(script: &str) -> (opentabula_script::Outcome, Vec<u8>) {
    let mut frame = vec![0u8; FRAME_BYTES];
    let outcome = run(script, "test", &mut frame, &slots(), context(), Limits::default());
    (outcome, frame)
}

#[test]
fn weather_layout_matches_the_cpp_drawing() {
    let (outcome, frame) = draw(LAYOUT);
    assert!(outcome.ok, "{}", outcome.error);
    let black = frame.iter().map(|b| b.count_zeros()).sum::<u32>();
    assert!(black > 10_000, "nearly blank: {black}");
    // When the C++ renderer's drawing is given (CI sets it), compare exactly.
    let path = std::env::var("OT_EXPECTED_PBM")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/build/weather.pbm").into());
    if let Ok(expected) = std::fs::read(path) {
        let pixels = &expected[expected.len() - frame.len()..];
        let wrong = frame.iter().zip(pixels).filter(|(a, b)| **a != !**b).count();
        assert_eq!(wrong, 0, "bytes differ from the C++ drawing");
    }
    let _ = to_json(&slots());
}

#[test]
fn errors_come_back() {
    for (script, expected) in [
        ("function render() error('boom') end", "boom"),
        ("function render() rect('a') end", "number expected"),
        ("function (", "test:1:"),
        ("x = 1", "no render"),
        ("function render() text(1, 1, 'x', {font='nope'}) end", "unknown font"),
        ("function render() setmetatable({}, {__gc = print}) end", "__gc"),
        ("function render() local f = io end", "unknown global 'io'"),
        ("function render() local v = undefined_name end", "unknown global 'undefined_name'"),
        ("function render() new_global = 1 end", "cannot create global 'new_global'"),
        ("function render() setmetatable(_G, nil) end", "protected metatable"),
        ("x = 1 local y = not_there function render() x = 2 assert(x == 2 and y == nil) end", ""),
    ] {
        let (outcome, _) = draw(script);
        if expected.is_empty() {
            assert!(outcome.ok, "{script}: {}", outcome.error);
        } else {
            assert!(!outcome.ok && outcome.error.contains(expected), "{script}: {}", outcome.error);
        }
    }
}

#[test]
fn limits_hold() {
    for (script, expected) in [
        ("function render() while true do end end", "limit exceeded"),
        ("function render() while true do pcall(function() while true do end end) end end", "limit exceeded"),
        ("function render() local t = {} while true do t[#t+1] = string.rep('x', 10000) .. #t end end", "memory"),
        ("local function f() return 1 + f() end function render() f() end", "memory"),
    ] {
        let (outcome, _) = draw(script);
        assert!(!outcome.ok && outcome.error.contains(expected), "{script}: {}", outcome.error);
    }
}

#[test]
fn slots_and_context_reach_the_script() {
    let (outcome, _) = draw(
        "function render(ctx) local w = slot('weather') print(w.place, #w.days, slot('none'), ctx.time('%Y'), ctx.battery()) end",
    );
    assert!(outcome.ok, "{}", outcome.error);
    assert!(outcome.log.starts_with("Melbourne"), "{}", outcome.log);
    assert!(
        outcome.log.contains("nil") && outcome.log.contains("2026") && outcome.log.contains("87"),
        "{}",
        outcome.log
    );
}

fn draw_with_libraries(script: &str) -> opentabula_script::Outcome {
    let find = |name: &str| -> Option<String> {
        Some(
            match name {
                "shapes" => "print('loading shapes') return { size = function() return WIDTH end }",
                "nothing" => "local x = 1",
                "loop_a" => "return require('loop_b')",
                "loop_b" => "return require('loop_a')",
                "broken" => "error('broken library')",
                "spin" => "while true do end",
                _ => return None,
            }
            .to_string(),
        )
    };
    let mut frame = vec![0u8; FRAME_BYTES];
    run_with_libraries(script, "test", &mut frame, &slots(), context(), Limits::default(), Some(&find))
}

#[test]
fn require_loads_each_library_once() {
    let outcome = draw_with_libraries(
        "local a = require('shapes') local b = require('shapes') \
         function render() print(a == b, a.size(), require('nothing')) end",
    );
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(outcome.log, "loading shapes\ntrue 800 true\n");
}

#[test]
fn require_refuses_what_it_should() {
    for (script, expected) in [
        ("require('../etc/passwd') function render() end", "bad library name"),
        ("require('Shapes') function render() end", "bad library name"),
        ("require('') function render() end", "bad library name"),
        ("require(string.rep('a', 33)) function render() end", "bad library name"),
        ("require('missing') function render() end", "no library 'missing'"),
        ("require('loop_a') function render() end", "requires itself"),
        ("require('broken') function render() end", "broken library"),
        ("pcall(require, 'broken') require('broken') function render() end", "broken library"),
        ("pcall(require, 'spin') function render() end", "limit exceeded"),
    ] {
        let outcome = draw_with_libraries(script);
        assert!(!outcome.ok && outcome.error.contains(expected), "{script}: {}", outcome.error);
    }
}

#[test]
fn plain_run_has_no_require() {
    let (outcome, _) = draw("function render() print(rawget(_G, 'require')) end");
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(outcome.log, "nil\n");
}
