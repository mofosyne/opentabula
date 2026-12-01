use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;
use opentabula_core::weather::parse_open_meteo;
use opentabula_script::{run, run_widget, run_with_libraries, Context, Limits};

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
        ("require('../etc/passwd') function render() end", "bad module name"),
        ("require('time/') function render() end", "bad module name"),
        ("require('time/1/x') function render() end", "bad module name"),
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
fn plain_run_has_modules_but_no_libraries() {
    let (outcome, _) = draw("local t = require('time/1') require('shapes') function render() end");
    assert!(!outcome.ok && outcome.error.contains("no library 'shapes'"), "{}", outcome.error);
    let (outcome, _) = draw("require('time/9') function render() end");
    assert!(!outcome.ok && outcome.error.contains("no module 'time/9'"), "{}", outcome.error);
}

#[test]
fn time_module() {
    let (outcome, _) = draw(
        "local time = require('time/1') \
         function render() \
           assert(require('time/1') == time) \
           assert(time.today() == '2026-11-28' and time.now() == 1795856400) \
           assert(time.weekday('2026-11-28') == 'Sat' and time.weekday('2026-11-29T10:00', 'long') == 'Sunday') \
           assert(time.weekday('1969-12-31') == 'Wed' and time.weekday('not a date') == nil) \
           assert(time.add_days('2026-12-31', 1) == '2027-01-01' and time.add_days('2024-03-01', -1) == '2024-02-29') \
           assert(time.days_between('2026-11-28', '2027-01-01') == 34 and time.days_between('x', '2027-01-01') == nil) \
           assert(time.parse('2026-11-28T09:00') == time.now() and time.parse('2026-02-30') == nil) \
           assert(time.date(time.now()) == '2026-11-28' and time.date(-1) == '1969-12-31') \
           assert(time.format(time.now(), '%a %d %b %H:%M') == 'Sat 28 Nov 09:00') \
           assert(not pcall(time.format, 0, '%Z') and not pcall(time.weekday, {})) \
         end",
    );
    assert!(outcome.ok, "{}", outcome.error);
    let mut frame = vec![0u8; FRAME_BYTES];
    let no_clock = Context { local_time: 0, ..context() };
    let src = "local time = require('time/1') function render() assert(time.now() == nil and time.today() == nil) end";
    let outcome = run(src, "test", &mut frame, &slots(), no_clock, Limits::default());
    assert!(outcome.ok, "{}", outcome.error);
}

#[test]
fn text_module() {
    let (outcome, _) = draw(
        "local text = require('text/1') \
         function render() \
           local lines = text.wrap('The quick brown fox jumps over the lazy dog', 120) \
           assert(#lines > 1) \
           for _, l in ipairs(lines) do assert(text_width(l, 'sans18') <= 120, l) end \
           local two = text.wrap('The quick brown fox jumps over the lazy dog', 120, { lines = 2, font = 'sans24' }) \
           assert(#two == 2 and two[2]:sub(-3) == '\\u{2026}' and text_width(two[2], 'sans24') <= 120) \
           assert(text.shorten('fits', 400) == 'fits') \
           local cut = text.shorten('this will not fit at all', 60) \
           assert(cut:sub(-3) == '\\u{2026}' and text_width(cut, 'sans18') <= 60) \
           assert(text.fit('Hi', 800) == 'bold48' and text.fit(string.rep('W', 200), 100) == nil) \
           assert(text.fit('Hello', 800, { 'sans24', 'sans18' }) == 'sans24') \
           assert(text.height('sans18') == 22 and text.height() == 22) \
           assert(not pcall(text.height, 'nope') and not pcall(text.fit, 'x', 10, { 'nope' })) \
           assert(not pcall(text.wrap, string.rep('x', 5000), 100)) \
         end",
    );
    assert!(outcome.ok, "{}", outcome.error);
}

#[test]
fn json_module() {
    let (outcome, _) = draw(
        r#"local json = require('json/1')
         function render()
           local v = json.decode([[{"b":[1,2.5,"x",true,null,{"c":false}],"a":"q\"\\n"}]])
           assert(v.a == [[q"\n]] and v.b[1] == 1 and math.type(v.b[1]) == 'integer' and v.b[2] == 2.5)
           assert(v.b[3] == 'x' and v.b[4] == true and v.b[5] == nil and v.b[6].c == false)
           local bad, why = json.decode('{"a":')
           assert(bad == nil and why == 'not valid JSON')
           assert(json.decode('[1] 2') == nil)
           assert(json.encode({b = 1, a = {1, 2, 3}, c = 'x"y\n'}) == [[{"a":[1,2,3],"b":1,"c":"x\"y\n"}]])
           assert(json.encode({}) == '{}' and json.encode(0.1) == '0.1' and json.encode(1/3) == '0.33333333333333331')
           assert(json.encode('\1') == '"\\u0001"' and json.encode(nil) == 'null' and json.encode(-7) == '-7')
           local again = json.decode(json.encode({ list = {1, 2}, name = 'Paper A4', n = 12 }))
           assert(again.list[2] == 2 and again.name == 'Paper A4' and again.n == 12)
           local loop = {} loop.me = loop
           assert(not pcall(json.encode, loop))
           assert(not pcall(json.encode, { print }))
           assert(not pcall(json.encode, { 1, 2, x = 3 }))
           assert(not pcall(json.encode, { [1.5] = 1 }))
           assert(not pcall(json.encode, math.huge))
           assert(not pcall(json.decode, string.rep(' ', 300000)))
         end"#,
    );
    assert!(outcome.ok, "{}", outcome.error);
}

#[test]
fn json_stays_inside_the_limits() {
    // A big list decodes into Lua memory, so the run's memory limit applies.
    let mut frame = vec![0u8; FRAME_BYTES];
    let small = Limits { memory_bytes: 256 * 1024, ..Limits::default() };
    let src = "local json = require('json/1') \
               function render() local t = json.decode('[' .. string.rep('[1,2,3],', 20000) .. '0]') end";
    let outcome = run(src, "test", &mut frame, &slots(), context(), small);
    assert!(!outcome.ok && outcome.error.contains("memory"), "{}", outcome.error);
}

#[test]
fn qr_module() {
    let (outcome, frame) = draw(
        r#"local qr = require('qr/1')
         function render()
           clear()
           local n, bits = qr.encode('http://192.168.1.50/')
           assert(n == 25 and #bits == 625 and bits:match('^[01]+$'))
           assert(bits:sub(1, 7) == '1111111', 'finder pattern in the corner')
           assert(qr.encode('x', 'H') and qr.encode(string.rep('x', 2953), 'L'))
           assert(qr.encode(string.rep('x', 2332), 'M') == nil, 'too long at M')
           assert(not pcall(qr.encode, 'x', 'Z'))
           assert(not pcall(qr.encode, string.rep('x', 2954)))
           -- 25 modules + 2 * 2 border = 29; 4 px each.
           assert(qr.draw('http://192.168.1.50/', 10, 10, { scale = 4 }) == 116)
           assert(qr.draw('http://192.168.1.50/', 200, 10, { size = 100 }) == 87, 'largest scale that fits 100')
           assert(qr.draw('http://192.168.1.50/', 300, 10, { size = 20 }) == nil, 'too small to draw')
           assert(qr.draw(string.rep('x', 2000), 300, 10, { level = 'H' }) == nil, 'does not fit at H')
         end"#,
    );
    assert!(outcome.ok, "{}", outcome.error);
    // The code drawn at 10,10 with 4 px modules: its quiet zone is white and its
    // top left finder dark, matching the encoder in rust/core.
    let code = opentabula_core::qr::encode(b"http://192.168.1.50/", opentabula_core::qr::Ecc::Medium).unwrap();
    let pixel = |x: usize, y: usize| frame[y * 100 + x / 8] & (0x80 >> (x % 8)) == 0; // true = black
    for (i, &dark) in code.modules.iter().enumerate() {
        let (mx, my) = (i % code.size, i / code.size);
        let (x, y) = (10 + 8 + mx * 4 + 1, 10 + 8 + my * 4 + 1);
        assert_eq!(pixel(x, y), dark, "module {mx},{my}");
    }
    assert!(!pixel(12, 12), "quiet zone is white");
}

#[test]
fn settings_reach_the_widget() {
    let mut settings = Value::map();
    settings.set("days", 3).set("title", "Hi").set("icons", false);
    let mut frame = vec![0u8; FRAME_BYTES];
    let src = "function render(ctx) local s = ctx.settings \
               assert(s.days == 3 and s.title == 'Hi' and s.icons == false and s.nothing == nil) \
               s.days = 99 end";
    let outcome = run_widget(src, "test", &mut frame, &slots(), &settings, context(), Limits::default(), None);
    assert!(outcome.ok, "{}", outcome.error);
    // A plain run, and a widget with no settings, get an empty table.
    let (outcome, _) =
        draw("function render(ctx) assert(type(ctx.settings) == 'table' and next(ctx.settings) == nil) end");
    assert!(outcome.ok, "{}", outcome.error);
}
