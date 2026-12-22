use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::json::from_json;
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;
use opentabula_script::fetch::{FetchEnv, FetchOutcome, HttpReply};
use opentabula_script::{run, run_fetch, run_request, run_widget, run_with_libraries, Context, Limits};

const LAYOUT: &str = include_str!("../../../firmware/scripts/weather.lua");
// What layouts/sources/open-meteo.lua makes from tests/fixtures/open-meteo.json (the
// emulator's tests keep it up to date), which the C++ renderer parses itself.
const FORECAST: &str = include_str!("../../../tests/fixtures/data/forecast.json");

fn slots() -> Value {
    let mut weather = from_json(FORECAST).expect("fixture");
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

// ---------------------------------------------------------------- fetch runs

/// Runs `script` as a fetch run over `data`, answering requests from `answer`
/// (which also gets to see what was asked). Allows api.example.com only.
fn fetch_with(script: &str, data: &Value, answer: opentabula_script::fetch::Http) -> FetchOutcome {
    let hosts = vec!["api.example.com".to_string()];
    let env = FetchEnv { hosts: &hosts, http: answer };
    let mut settings = Value::map();
    settings.set("count", 2);
    run_fetch(script, "source", data, &settings, &env, context(), Limits::fetch(), None)
}

fn reply(status: u16, body: &str) -> Result<HttpReply, String> {
    Ok(HttpReply { status, body: body.as_bytes().to_vec(), headers: Vec::new() })
}

fn fetch(script: &str, data: &Value) -> FetchOutcome {
    fetch_with(script, data, &|_, _| {
        reply(200, r#"{"items":[{"name":"Paper A4","count":12},{"name":"Toner","count":1}]}"#)
    })
}

#[test]
fn a_fetch_run_fills_its_data_set() {
    let mut data = Value::map();
    data.set("kept", "from before").set("_etag", "old");
    let out = fetch(
        r#"local json = require('json/1')
           function fetch(ctx)
             assert(data.get('kept') == 'from before' and data.get('missing') == nil)
             local status, body = http.get('https://api.example.com/items', { Accept = 'application/json' })
             assert(status == 200)
             local items = json.decode(body).items
             data.set('items', items)
             data.set('count', #items)
             data.set('updated', ctx.time('%H:%M'))
             data.set('_etag', 'new')
             data.set('kept', nil)
             assert(ctx.settings.count == 2 and #data.keys() == 4 and data.keys()[1] == '_etag')
             print('fetched', #items)
           end"#,
        &data,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(out.outcome.log, "fetched 2\n");
    assert_eq!(out.requests, 1);
    let json = opentabula_core::json::to_json(&out.data);
    assert_eq!(
        json,
        r#"{"_etag":"new","items":[{"count":12,"name":"Paper A4"},{"count":1,"name":"Toner"}],"count":2,"updated":"09:00"}"#
    );
}

#[test]
fn a_failed_fetch_run_changes_nothing() {
    let mut data = Value::map();
    data.set("kept", "from before");
    for script in [
        "function fetch() data.set('kept', 'changed') data.set('new', 1) error('boom') end",
        "function fetch() data.set('kept', 'changed') while true do end end",
        "function fetch() data.set('kept', nil) local x = nil + 1 end",
    ] {
        let out = fetch(script, &data);
        assert!(!out.outcome.ok, "{script}");
        assert_eq!(out.data, data, "{script}");
    }
}

#[test]
fn a_fetch_run_cannot_draw_or_read_slots() {
    let out = fetch(
        "function fetch() for _, name in ipairs({'clear','rect','text','slot','text_width','WIDTH','HEIGHT','BLACK'}) do \
           assert(rawget(_G, name) == nil, name) end \
           assert(type(data) == 'table' and type(http) == 'table' and type(print) == 'function') end",
        &Value::map(),
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    // And a draw run has neither data nor http.
    let (outcome, _) = draw("function render() assert(rawget(_G, 'data') == nil and rawget(_G, 'http') == nil) end");
    assert!(outcome.ok, "{}", outcome.error);
}

#[test]
fn entry_function_matches_the_run() {
    let out = fetch("function render() end", &Value::map());
    assert!(!out.outcome.ok && out.outcome.error.contains("no fetch(ctx) function"), "{}", out.outcome.error);
    let (outcome, _) = draw("function fetch() end");
    assert!(!outcome.ok && outcome.error.contains("no render(ctx) function"), "{}", outcome.error);
}

#[test]
fn http_is_limited_to_approved_hosts_and_four_requests() {
    // Refusals are errors in the script (nothing reaches the network).
    let asked = std::cell::RefCell::new(Vec::<String>::new());
    let answer = |url: &str, _: &[(String, String)]| {
        asked.borrow_mut().push(url.to_string());
        reply(200, "ok")
    };
    for (url, why) in [
        ("http://api.example.com/", "https://"),
        ("https://evil.com/", "not an approved host"),
        ("https://api.example.com@evil.com/", "login or a port"),
        ("https://api.example.com:8443/", "login or a port"),
        ("https://192.168.1.1/", "not an approved host"),
    ] {
        let out = fetch_with(&format!("function fetch() http.get('{url}') end"), &Value::map(), &answer);
        assert!(!out.outcome.ok && out.outcome.error.contains(why), "{url}: {}", out.outcome.error);
    }
    assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
    for (script, why) in [
        ("function fetch() http.get('https://api.example.com/', { Host = 'evil.com' }) end", "cannot be set"),
        ("function fetch() http.get('https://api.example.com/', { A = 1 }) end", "must be a string"),
        ("function fetch() http.get('https://api.example.com/', 'x') end", "table expected"),
        ("function fetch() http.get() end", "string expected"),
    ] {
        let out = fetch_with(script, &Value::map(), &answer);
        assert!(!out.outcome.ok && out.outcome.error.contains(why), "{script}: {}", out.outcome.error);
    }
    // Four requests, then the fifth is refused.
    let out = fetch_with(
        "function fetch() for i = 1, 4 do assert(http.get('https://api.example.com/' .. i)) end \
           local ok, err = pcall(http.get, 'https://api.example.com/5') \
           assert(not ok and err:find('at most 4 requests')) end",
        &Value::map(),
        &answer,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!((out.requests, asked.borrow().len()), (4, 4));
}

#[test]
fn http_failures_come_back_to_the_script() {
    let down = |_: &str, _: &[(String, String)]| Err("no route to host".to_string());
    let out = fetch_with(
        "function fetch() local status, why = http.get('https://api.example.com/') \
           assert(status == nil and why == 'no route to host') data.set('error', why) end",
        &Value::map(),
        &down,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(opentabula_core::json::to_json(&out.data), r#"{"error":"no route to host"}"#);
    // A status other than 200 is still a reply; a body too large is a failure.
    let out = fetch_with(
        "function fetch() local status, body = http.get('https://api.example.com/') \
           assert(status == 404 and body == 'nothing here') end",
        &Value::map(),
        &|_, _| reply(404, "nothing here"),
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    let huge = |_: &str, _: &[(String, String)]| {
        Ok(HttpReply { status: 200, body: vec![b'x'; 600 * 1024], headers: Vec::new() })
    };
    let out = fetch_with(
        "function fetch() local status, why = http.get('https://api.example.com/') assert(status == nil and why:find('too large')) end",
        &Value::map(),
        &huge,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
}

#[test]
fn headers_reach_the_network() {
    let seen = std::cell::RefCell::new(Vec::new());
    let answer = |_: &str, headers: &[(String, String)]| {
        *seen.borrow_mut() = headers.to_vec();
        reply(200, "")
    };
    let out = fetch_with(
        "function fetch() http.get('https://api.example.com/', { ['X-Api-Key'] = 'k', Accept = 'text/plain' }) end",
        &Value::map(),
        &answer,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    let mut got = seen.borrow().clone();
    got.sort();
    assert_eq!(got, [("Accept".to_string(), "text/plain".to_string()), ("X-Api-Key".to_string(), "k".to_string())]);
}

#[test]
fn data_names_and_sizes_are_checked() {
    for (script, why) in [
        ("function fetch() data.set('Bad', 1) end", "a data name is"),
        ("function fetch() data.set('', 1) end", "a data name is"),
        ("function fetch() data.set(string.rep('a', 33), 1) end", "a data name is"),
        ("function fetch() data.set('a b', 1) end", "a data name is"),
        ("function fetch() data.get('../x') end", "a data name is"),
        ("function fetch() data.set('f', print) end", "cannot hold a function"),
        ("function fetch() data.set('big', string.rep('x', 300000)) end", "too long"),
        (
            "function fetch() data.set('a', string.rep('x', 200000)) data.set('b', string.rep('x', 200000)) end",
            "over 256 KB",
        ),
        ("function fetch() local loop = {} loop.me = loop data.set('loop', loop) end", "nested too deep"),
    ] {
        let out = fetch(script, &Value::map());
        assert!(!out.outcome.ok && out.outcome.error.contains(why), "{script}: {}", out.outcome.error);
    }
    // A leading underscore is allowed (values the source keeps to itself).
    let out = fetch("function fetch() data.set('_x', 1) data.set('x_1', 2) end", &Value::map());
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(opentabula_core::json::to_json(&out.data), r#"{"_x":1,"x_1":2}"#);
}

#[test]
fn fetch_runs_stay_inside_the_limits() {
    for script in [
        "function fetch() while true do end end",
        "function fetch() while true do pcall(function() while true do end end) end end",
    ] {
        let hosts: Vec<String> = Vec::new();
        let none = |_: &str, _: &[(String, String)]| reply(200, "");
        let env = FetchEnv { hosts: &hosts, http: &none };
        let out = run_fetch(script, "t", &Value::map(), &Value::map(), &env, context(), Limits::fetch(), None);
        assert!(!out.outcome.ok && out.outcome.error.contains("limit exceeded"), "{}", out.outcome.error);
    }
    // Strict globals, modules and libraries work in a fetch run too.
    let out = fetch("function fetch() local x = undefined_name end", &Value::map());
    assert!(!out.outcome.ok && out.outcome.error.contains("unknown global"), "{}", out.outcome.error);
    let out = fetch("local time = require('time/1') function fetch() data.set('d', time.today()) end", &Value::map());
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(opentabula_core::json::to_json(&out.data), r#"{"d":"2026-11-28"}"#);
}

// ---------------------------------------------------------------- xml/1

/// Runs `body` with `xml` and `log(text)` (which prints) defined, and returns the log.
fn xml_run(body: &str) -> (opentabula_script::Outcome, String) {
    let script =
        format!("local xml = require('xml/1') local function log(...) print(...) end function render() {body} end");
    let (outcome, _) = draw(&script);
    let log = outcome.log.clone();
    (outcome, log)
}

#[test]
fn xml_events_come_one_at_a_time() {
    let (outcome, log) = xml_run(
        r#"local doc = '<?xml version="1.0"?><a x="1" y="&lt;2"><b>t &amp; u<![CDATA[<c>]]></b><d/><!-- no --></a>'
           for kind, value, attributes in xml.events(doc) do
             local extra = ''
             if attributes then
               local names = {}
               for k in pairs(attributes) do names[#names + 1] = k .. '=' .. attributes[k] end
               table.sort(names)
               extra = ' ' .. table.concat(names, ',')
             end
             log(kind, value, extra)
           end"#,
    );
    assert!(outcome.ok, "{}", outcome.error);
    // print puts a space between its arguments; a start tag has an (empty) attribute table.
    let expected =
        ["start a  x=1,y=<2", "start b  ", "text t & u ", "text <c> ", "end b ", "start d  ", "end d ", "end a "];
    assert_eq!(log, expected.join("\n") + "\n");
}

#[test]
fn xml_refuses_what_it_should() {
    for (doc, why) in [
        ("<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><a>&x;</a>", "DTDs are not allowed"),
        ("<a><b></a>", "ends with tags open"),
        ("<a b=1/>", "quoted"),
        ("</a>", "nothing open"),
        ("<a>", "ends with tags open"),
    ] {
        let (outcome, _) = xml_run(&format!("for _ in xml.events([=[{doc}]=]) do end"));
        assert!(!outcome.ok && outcome.error.contains(why), "{doc}: {}", outcome.error);
        assert!(outcome.error.contains("xml: ") && outcome.error.contains("at byte"), "{}", outcome.error);
    }
    // Events before the problem are delivered, then the error is raised.
    let (outcome, log) = xml_run("for kind, value in xml.events('<a><b>text</b><c d=1/></a>') do log(kind, value) end");
    assert!(!outcome.ok && outcome.error.contains("quoted"), "{}", outcome.error);
    assert_eq!(log, "start a\nstart b\ntext text\nend b\n");
    // And a script can catch it.
    let (outcome, _) = xml_run("local ok, why = pcall(function() for _ in xml.events('<a') do end end) assert(not ok and why:find('unterminated'))");
    assert!(outcome.ok, "{}", outcome.error);
    // Text that is not UTF-8, or too long, is refused at once; wrong types are errors.
    for (body, why) in [
        ("xml.events('\\255<a/>')", "not valid UTF-8"),
        ("xml.events()", "string expected"),
        ("xml.events({})", "string expected"),
    ] {
        let (outcome, _) = xml_run(body);
        assert!(!outcome.ok && outcome.error.contains(why), "{body}: {}", outcome.error);
    }
}

#[test]
fn xml_iterators_are_independent_and_repeat_the_end() {
    let (outcome, _) = xml_run(
        "local a, b = xml.events('<x><y/></x>'), xml.events('<p/>') \
         assert(a() == 'start' and b() == 'start' and a() == 'start' and b() == 'end') \
         assert(b() == nil and b() == nil) \
         assert(a() == 'end' and a() == 'end' and a() == nil and a() == nil)",
    );
    assert!(outcome.ok, "{}", outcome.error);
}

#[test]
fn xml_reads_a_large_feed_within_the_limits() {
    // 2500 items, about 250 KB: the events stream, so memory stays near the size of the
    // text (the document itself is built twice over in Lua, once by rep and once by ..).
    let (outcome, _) = xml_run(
        r#"local item = '<item><title>Item &amp; more</title><link>https://example.com/x</link>' ..
             '<description><![CDATA[<p>Some words about it</p>]]></description></item>'
           local doc = '<rss><channel>' .. string.rep(item, 2500) .. '</channel></rss>'
           assert(#doc > 250000 and #doc < 512 * 1024)
           local items, titles = 0, 0
           for kind, value in xml.events(doc) do
             if kind == 'start' and value == 'item' then items = items + 1 end
             if kind == 'text' and value == 'Item & more' then titles = titles + 1 end
           end
           assert(items == 2500 and titles == 2500)"#,
    );
    assert!(outcome.ok, "{}", outcome.error);
    assert!(outcome.peak_memory < 900 * 1024, "{}", outcome.peak_memory);
}

#[test]
fn xml_text_over_512_kb_is_refused() {
    // A bigger memory budget, so the text can be built at all.
    let limits = Limits { memory_bytes: 4 * 1024 * 1024, ..Limits::default() };
    let run_with = |len: usize| {
        let script = format!("local xml = require('xml/1') function render() xml.events(string.rep(' ', {len})) end");
        let mut frame = vec![0u8; FRAME_BYTES];
        run_with_libraries(&script, "test", &mut frame, &slots(), context(), limits, None)
    };
    assert!(run_with(512 * 1024).ok);
    let over = run_with(512 * 1024 + 1);
    assert!(!over.ok && over.error.contains("text too long"), "{}", over.error);
}

#[test]
fn http_get_gives_a_few_response_headers() {
    let answer = |_: &str, sent: &[(String, String)]| {
        let tagged = sent.iter().any(|(n, v)| n == "If-None-Match" && v == "\"v1\"");
        Ok(HttpReply {
            status: if tagged { 304 } else { 200 },
            body: if tagged { Vec::new() } else { b"feed".to_vec() },
            headers: vec![
                ("ETag".to_string(), "\"v1\"".to_string()),
                ("Set-Cookie".to_string(), "secret=1".to_string()),
                ("Last-Modified".to_string(), "Fri, 27 Nov 2026 08:30:00 GMT".to_string()),
            ],
        })
    };
    let out = fetch_with(
        r#"function fetch()
             local status, body, headers = http.get('https://api.example.com/')
             assert(status == 200 and body == 'feed')
             assert(headers.etag == '"v1"' and headers['last-modified'] == 'Fri, 27 Nov 2026 08:30:00 GMT')
             assert(headers['set-cookie'] == nil and headers['Set-Cookie'] == nil)
             -- Ask again with what it said: the server answers 304 and nothing to read.
             local status, body, again = http.get('https://api.example.com/', { ['If-None-Match'] = headers.etag })
             assert(status == 304 and body == '' and again.etag == '"v1"')
             data.set('_etag', headers.etag)
           end"#,
        &Value::map(),
        &answer,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(out.requests, 2);
    assert_eq!(opentabula_core::json::to_json(&out.data), r#"{"_etag":"\"v1\""}"#);
    // A reply with no headers gives an empty table, and a failed request still gives nil and the reason.
    let out = fetch_with(
        "function fetch() local status, body, headers = http.get('https://api.example.com/') \
           assert(status == 200 and type(headers) == 'table' and next(headers) == nil) end",
        &Value::map(),
        &|_, _| reply(200, "x"),
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
}

fn request_with(script: &str, data: &Value, req: &Value) -> opentabula_script::RequestOutcome {
    run_request(script, "app", data, &Value::map(), req, context(), Limits::request(), None)
}

fn get_request() -> Value {
    let mut req = Value::map();
    req.set("method", "GET").set("path", "/").set("query", Value::map()).set("form", Value::map()).set("body", "");
    req
}

#[test]
fn a_request_run_answers_with_a_table() {
    let mut data = Value::map();
    data.set("count", 2);
    let mut req = get_request();
    req.set("path", "/book");
    let out = request_with(
        "function handle(req, ctx) data.set('count', data.get('count') + 1) \
           return { html = '<p>' .. req.method .. ' ' .. req.path .. ' ' .. data.get('count') .. '</p>' } end",
        &data,
        &req,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(out.response.as_deref(), Some(r#"{"html":"<p>GET /book 3</p>"}"#));
    assert_eq!(out.data.get("count"), Some(&Value::from(3)));
}

#[test]
fn a_request_run_has_data_but_neither_network_nor_drawing() {
    let out = request_with(
        "function handle() for _, name in ipairs({'http','clear','rect','text','slot','WIDTH'}) do \
           assert(rawget(_G, name) == nil, name) end \
           assert(type(data) == 'table' and type(print) == 'function') return {json = {}} end",
        &Value::map(),
        &get_request(),
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
}

#[test]
fn a_failed_request_run_changes_nothing() {
    let mut data = Value::map();
    data.set("kept", "from before");
    for script in [
        "function handle() data.set('kept', 'changed') error('boom') end",
        "function handle() data.set('kept', 'changed') return 5 end",
        "function handle() data.set('kept', 'changed') return 'text' end",
        "function handle() data.set('kept', 'changed') while true do end end",
        "function render() end",
    ] {
        let out = request_with(script, &data, &get_request());
        assert!(!out.outcome.ok, "{script}");
        assert_eq!((out.data == data, out.response), (true, None), "{script}");
    }
    let out = request_with("function handle() return 1 end", &data, &get_request());
    assert!(out.outcome.error.contains("must return a table"), "{}", out.outcome.error);
    let out = request_with("function render() end", &data, &get_request());
    assert!(out.outcome.error.contains("no handle(req, ctx) function"), "{}", out.outcome.error);
}

#[test]
fn the_request_reaches_the_script_as_tables() {
    let mut req = get_request();
    let mut form = Value::map();
    form.set("title", "Stand-up").set("start", "09:00");
    req.set("method", "POST").set("form", form);
    let out = request_with(
        "function handle(req) return { json = { m = req.method, t = req.form.title, s = req.form.start, \
           q = next(req.query) == nil } } end",
        &Value::map(),
        &req,
    );
    assert!(out.outcome.ok, "{}", out.outcome.error);
    assert_eq!(out.response.as_deref(), Some(r#"{"json":{"m":"POST","q":true,"s":"09:00","t":"Stand-up"}}"#));
}

// ---------------------------------------------------------------- ical/1

const CALENDAR: &str = include_str!("../../../tests/fixtures/calendar.ics");

/// Runs `body` (with `ical` defined) in a context with the clock at 2026-11-28 10:40 in a zone
/// 11 hours east of UTC, and returns what it printed.
fn ical_run(body: &str, context: Context) -> (opentabula_script::Outcome, String) {
    let script = format!("local ical = require('ical/1') local json = require('json/1') function render() {body} end");
    let mut frame = vec![0u8; FRAME_BYTES];
    let outcome = run(&script, "test", &mut frame, &Value::map(), context, Limits::default());
    let log = outcome.log.clone();
    (outcome, log)
}

fn melbourne() -> Context {
    use opentabula_script::ZoneName;
    Context {
        local_time: 1_795_856_400 + 6000,
        utc_offset: 11 * 3600,
        zone: ZoneName::new("Australia/Melbourne"),
        ..Default::default()
    }
}

#[test]
fn ical_parse_gives_what_the_calendar_slot_holds() {
    let calendar = CALENDAR.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "");
    let (outcome, log) =
        ical_run(&format!("local c = assert(ical.parse(\"{calendar}\")) print(json.encode(c))"), melbourne());
    assert!(outcome.ok, "{}", outcome.error);
    // The same reader the device's calendar connector uses, for the same moment and zone.
    use opentabula_core::ical::{CalendarReader, CalendarWindow};
    let now = melbourne();
    let window = CalendarWindow {
        now_utc: now.local_time - now.utc_offset,
        utc_offset: now.utc_offset,
        zone: "Australia/Melbourne".into(),
        days: 8,
    };
    let mut reader = CalendarReader::new(window);
    reader.feed(CALENDAR.as_bytes());
    let want = to_json(&reader.finish().unwrap());
    // json.encode sorts keys; the reader's own value keeps its order, so sort it the same way.
    let escaped = want.replace('\\', "\\\\").replace('"', "\\\"");
    let (outcome, sorted) = ical_run(&format!("print(json.encode(json.decode(\"{escaped}\")))"), melbourne());
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(log.trim(), sorted.trim());
}

#[test]
fn ical_parse_refuses_what_it_should() {
    // Not a calendar: nil and a message.
    let (outcome, log) = ical_run("local c, why = ical.parse('<html>Sign in</html>') print(c, why)", melbourne());
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(log.trim(), "nil not one whole calendar");
    // A calendar cut off before END:VCALENDAR is not one either.
    let cut = CALENDAR[..CALENDAR.len() / 2].replace('\n', "\\n").replace('"', "\\\"").replace('\r', "");
    let (_, log) = ical_run(&format!("local c = ical.parse(\"{cut}\") print(c)"), melbourne());
    assert_eq!(log.trim(), "nil");
    // No clock: an error, since "today" would be meaningless.
    let (outcome, _) =
        ical_run("ical.parse('BEGIN:VCALENDAR\\nEND:VCALENDAR\\n')", Context { local_time: 0, ..melbourne() });
    assert!(!outcome.ok && outcome.error.contains("clock is not set"), "{}", outcome.error);
    // Arguments.
    for call in ["ical.parse()", "ical.parse('x', 0)", "ical.parse('x', 32)", "ical.parse(('x'):rep(600 * 1024))"] {
        let (outcome, _) = ical_run(call, melbourne());
        assert!(!outcome.ok, "{call}");
    }
    // A minimal calendar with no events is fine.
    let (outcome, log) = ical_run(
        "local c = ical.parse('BEGIN:VCALENDAR\\nVERSION:2.0\\nEND:VCALENDAR\\n', 3) print(#c.events, c.today)",
        melbourne(),
    );
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(log.trim(), "0 2026-11-28");
}

#[test]
fn grey_colours() {
    // LIGHT and DARK, with a tone plane (docs/grey.md): the frame then the tone plane.
    let script = "function render() rect(0, 0, 8, 1, {fill = true, color = LIGHT}) \
                  rect(8, 0, 8, 1, {fill = true, color = DARK}) end";
    let mut planes = vec![0xFF; 2 * FRAME_BYTES];
    let outcome = run(script, "grey.lua", &mut planes, &slots(), context(), Limits::default());
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!((planes[0], planes[1]), (0xFF, 0x00), "the frame: light white, dark black");
    assert_eq!((planes[FRAME_BYTES], planes[FRAME_BYTES + 1]), (0x00, 0xFF), "the tone plane: the other way");
    // One plane: the same frame. A colour that is none of the four draws white, as before.
    let (outcome, frame) = draw(script);
    assert!(outcome.ok, "{}", outcome.error);
    assert_eq!(frame[..2], planes[..2]);
    let (_, frame) = draw("function render() clear(BLACK) rect(0, 0, 8, 1, {fill = true, color = 7}) end");
    assert_eq!((frame[0], frame[1]), (0xFF, 0x00));
}
