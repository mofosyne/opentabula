//! Drawing, data and web rules. Mirrors the parts of tests/test_core.cpp that do
//! not need the layout script host.

use opentabula_core::canvas::{self, Align, Black, Canvas, Color, Dark, Light, White, FRAME_BYTES};
use opentabula_core::font::{find_font, FONTS};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::menu::{Menu, Page};
use opentabula_core::pages::*;
use opentabula_core::png::{encode_png, encode_region};
use opentabula_core::press::{Press, PressEvent};
use opentabula_core::settings::*;
use opentabula_core::slots::Value;
use opentabula_core::webapi::{api_document, Endpoint, ROUTES};

fn black_pixels(frame: &[u8]) -> u32 {
    frame.iter().map(|b| b.count_zeros()).sum()
}

fn drawn(draw: impl FnOnce(&mut Canvas)) -> Vec<u8> {
    let mut frame = vec![0u8; FRAME_BYTES];
    let mut canvas = Canvas::new(&mut frame);
    canvas.clear(White);
    draw(&mut canvas);
    frame
}

/// The frame and tone plane after drawing on white, with a tone plane.
fn drawn_grey(draw: impl FnOnce(&mut Canvas)) -> (Vec<u8>, Vec<u8>) {
    let (mut frame, mut tone) = (vec![0u8; FRAME_BYTES], vec![0u8; FRAME_BYTES]);
    let mut canvas = Canvas::with_tone(&mut frame, &mut tone);
    canvas.clear(White);
    draw(&mut canvas);
    (frame, tone)
}

#[test]
fn grey_levels() {
    // Each level's bits, frame then tone: white 1 1, light 1 0, dark 0 1, black 0 0. A
    // 3-pixel square goes through single pixels; a 40-pixel row also through whole bytes.
    let levels: [(Color, u32, u32); 4] = [(White, 0, 0), (Light, 0, 1), (Dark, 1, 0), (Black, 1, 1)];
    for (color, frame_black, tone_black) in levels {
        let (frame, tone) = drawn_grey(|c| c.fill_rect(5, 5, 3, 3, color));
        assert_eq!((black_pixels(&frame), black_pixels(&tone)), (9 * frame_black, 9 * tone_black), "{color:?}");
        let (frame, tone) = drawn_grey(|c| c.fill_rect(3, 0, 40, 1, color));
        assert_eq!((black_pixels(&frame), black_pixels(&tone)), (40 * frame_black, 40 * tone_black), "{color:?}");
        let (mut frame, mut tone) = (vec![0u8; FRAME_BYTES], vec![0u8; FRAME_BYTES]);
        Canvas::with_tone(&mut frame, &mut tone).clear(color);
        let all = FRAME_BYTES as u32 * 8;
        assert_eq!((black_pixels(&frame), black_pixels(&tone)), (all * frame_black, all * tone_black), "{color:?}");
    }
    // Without a tone plane, light draws as white and dark as black.
    assert_eq!(black_pixels(&drawn(|c| c.fill_rect(0, 0, 10, 10, Light))), 0);
    assert_eq!(black_pixels(&drawn(|c| c.fill_rect(0, 0, 10, 10, Dark))), 100);
    // The frame alone is the same picture either way.
    let (frame, _) = drawn_grey(|c| c.fill_circle(100, 100, 30, Dark));
    assert_eq!(frame, drawn(|c| c.fill_circle(100, 100, 30, Dark)));
    // Grey over black, and black over grey: the last drawn wins in both planes.
    let (frame, tone) = drawn_grey(|c| {
        c.fill_rect(0, 0, 16, 1, Black);
        c.fill_rect(0, 0, 8, 1, Light);
    });
    assert_eq!((frame[0], tone[0], frame[1], tone[1]), (0xFF, 0x00, 0x00, 0x00));
    // No grey: the planes are equal.
    let (frame, tone) = drawn_grey(|c| {
        c.text(&FONTS[0], 10, 10, "Hello", Black, Align::Left, 0);
    });
    assert!(!canvas::has_grey(&frame, &tone));
    let (frame, tone) = drawn_grey(|c| c.line(0, 0, 50, 50, 2, Light));
    assert!(canvas::has_grey(&frame, &tone));
    // A PNG of both planes: 2 bits a pixel with grey (byte 24 is the depth), 1 without.
    let both = [frame.clone(), tone].concat();
    assert_eq!(encode_png(&both)[24], 2);
    assert_eq!(encode_png(&[frame.clone(), frame.clone()].concat()), encode_png(&frame));
    assert_eq!(encode_png(&frame)[24], 1);
}

#[test]
fn drawing() {
    assert_eq!(black_pixels(&drawn(|c| c.fill_rect(0, 0, 10, 10, Black))), 100);
    assert_eq!(black_pixels(&drawn(|c| c.fill_rect(-5, -5, 10, 10, Black))), 25);
    assert_eq!(black_pixels(&drawn(|c| c.fill_rect(3, 0, 20, 1, Black))), 20);
    assert_eq!(black_pixels(&drawn(|c| c.fill_polygon(&[(0, 0), (10, 0), (10, 10), (0, 10)], Black))), 100);
    // Any number may come from a script: nothing panics or loops for long.
    drawn(|c| {
        for v in [i32::MIN, -9999, -1, 0, 479, 799, 9999, i32::MAX] {
            c.fill_rect(v, v, v, v, Black);
            c.rect(v, v, v, v, Black);
            c.line(v, v.saturating_neg(), v.saturating_neg(), v, i32::MAX, Black);
            c.fill_circle(v, v, v, Black);
            c.circle(v, v, v, Black);
            c.fill_polygon(&[(v, v), (v.saturating_neg(), v), (v, v.saturating_neg())], Black);
            for font in &FONTS {
                c.text(font, v, v, "Hello", Black, Align::Right, v);
            }
        }
        c.text(&FONTS[0], 0, 0, &"a".repeat(100_000), Black, Align::Center, 0);
    });
    let font = find_font("sans24").unwrap();
    drawn(|c| assert!(c.text(font, 0, 0, "a long line of text", Black, Align::Left, 60) <= 60));
    assert!(find_font("nope").is_none());
    assert!(canvas::text_width(font, "ab") > canvas::text_width(font, "a"));
}

/// Samples every 10 ms; '#' is down, '.' is up. Returns the events, S or H.
fn presses(samples: &str) -> String {
    let mut press = Press::default();
    samples
        .chars()
        .enumerate()
        .filter_map(|(i, c)| press.sample(c == '#', (i as u32 + 1) * 10))
        .map(|e| if e == PressEvent::Short { 'S' } else { 'H' })
        .collect()
}

#[test]
fn buttons() {
    let up = ".".repeat(10);
    let held = |n: usize| "#".repeat(n);
    assert_eq!(presses(&format!("{up}{}{up}", held(25))), "S");
    assert_eq!(presses(&format!("{up}#.#.####################.#.#.{up}")), "S"); // bounce at both ends
    assert_eq!(presses(&format!("{up}{}..#..{up}", held(25))), "S"); // chatter on release
    assert_eq!(presses(&format!("{up}##{up}")), ""); // glitch
    assert_eq!(presses(&format!("{up}{}{up}", held(110))), ""); // neither short nor held
    assert_eq!(presses(&format!("{up}{}", held(500))), "H"); // reported while held, once
    assert_eq!(presses(&format!("{up}{}{up}", held(500))), "H"); // and nothing on release
    assert_eq!(presses(&format!("{up}{}..#.#{}{up}", held(350), held(40))), "H");
    assert_eq!(presses(&format!("{up}{h}{up}{h}{up}", h = held(25))), "SS");
    assert_eq!(presses(&format!("{}{up}{}{up}", held(500), held(25))), "HS"); // works after a hold

    // A busy loop missed the samples during a hold: it counts when the button is let go.
    let mut press = Press::default();
    let mut seen: Vec<_> = (1..=3).filter_map(|i| press.sample(true, i * 10)).collect();
    seen.extend((0..3).filter_map(|i| press.sample(false, 3500 + i * 10)));
    assert_eq!(seen, [PressEvent::Hold]);
}

#[test]
fn json_and_png() {
    let mut m = Value::map();
    m.set("a", 1).set("b", 2).set("a", 3); // replaces, not repeats
    assert_eq!(to_json(&m), r#"{"a":3,"b":2}"#);
    assert_eq!(m.get("b").and_then(Value::as_int), Some(2));
    assert!(m.get("c").is_none());
    let mut v = Value::map();
    v.set("a", 1).set("b", true).set("c", 2.5).set("d", Value::Nil).set("e", vec![Value::from("x"), Value::map()]);
    assert_eq!(to_json(&v), r#"{"a":1,"b":true,"c":2.5,"d":null,"e":["x",{}]}"#);
    assert_eq!(to_json(&Value::from("q\"\\\n\u{1}")), r#""q\"\\\u000a\u0001""#);
    assert_eq!(to_json(&Value::from(f64::NAN)), "null");
    for (number, text) in [
        (0.0, "0"),
        (4.145999908, "4.145999908"),
        (f64::from(4.146_f32), "4.145999908"),
        (-1234.5, "-1234.5"),
        (1e10, "1e+10"),
        (1.5e-7, "1.5e-07"),
        (0.0001, "0.0001"),
        (9999999999.5, "1e+10"),
        (100.0, "100"),
    ] {
        assert_eq!(to_json(&Value::Number(number)), text);
    }
    let png = encode_png(&vec![0xFF; FRAME_BYTES]);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(png.len() > FRAME_BYTES && png.len() < FRAME_BYTES + 1024);
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    // A box of the screen is the same picture, smaller: 200 x 120 here, header and rows.
    let part = encode_region(&vec![0xFF; FRAME_BYTES], 8, 16, 200, 120);
    assert_eq!(&part[16..24], [0, 0, 0, 200, 0, 0, 0, 120]);
    assert_eq!(part.len(), png.len() - 480 * 101 + 120 * 26);
    assert_eq!(encode_region(&vec![0xFF; FRAME_BYTES], 0, 0, 800, 480), png);
}

fn counting() -> impl FnMut() -> u32 {
    let mut n = 0;
    move || {
        n += 1;
        n - 1
    }
}

#[test]
fn access_code() {
    let mut access = AccessCode::default();
    assert!(access.text().is_none() && access.display().is_none());
    assert_eq!(access.check(""), Check::Closed);
    assert_eq!(access.check("ABCDEFGH"), Check::Closed);
    let mut random = counting();
    access.open(&mut random);
    assert_eq!(access.text(), Some("ABCDEFGH"));
    assert_eq!(access.display().as_deref(), Some("ABCD-EFGH"));
    assert_eq!(access.check("ABCDEFGH"), Check::Ok);
    assert_eq!(access.check(" abcd-efgh "), Check::Ok);
    assert_eq!(access.check("ABCDEFG"), Check::Wrong);
    assert_eq!(access.check("ABCDEFGHA"), Check::Wrong);
    for _ in 0..20 {
        assert_eq!(access.check(""), Check::Wrong); // empty never locks
    }
    for _ in 2..MAX_FAILURES {
        assert_eq!(access.check("ZZZZZZZZ"), Check::Wrong);
    }
    assert_eq!(access.check("ABCDEFGH"), Check::Locked);
    access.open(&mut random); // reopening gives a new code
    assert_eq!(access.text(), Some("JKLMNPQR"));
    assert_eq!(access.check("ABCDEFGH"), Check::Wrong);
    assert_eq!(access.check("JKLMNPQR"), Check::Ok);
    access.close();
    assert_eq!(access.check("JKLMNPQR"), Check::Closed);
}

fn status(access: &mut AccessCode, endpoint: Endpoint, code: &str, form: &Form, own_link: bool) -> u16 {
    match accept_change(endpoint, access, code, form, own_link, false) {
        Ok((_, reply)) => {
            assert_eq!(reply.status, 202);
            202
        }
        Err(reply) => {
            assert_ne!(reply.status, 202);
            reply.status
        }
    }
}

#[test]
fn a_saved_scene_becomes_the_home_screen() {
    let mut access = AccessCode::default();
    access.open(&mut counting());
    let mut ask = |mode: &str| {
        let form = Form { mode: mode.into(), ..Form::default() };
        accept_change(Endpoint::HomeScene, &mut access, "ABCD-EFGH", &form, false, false).map(|(change, _)| change)
    };
    assert_eq!(ask("2").unwrap(), Change::HomeScene(1));
    assert_eq!(ask("5").unwrap(), Change::HomeScene(4));
    for wrong in ["", "0", "1", "6", "x"] {
        assert_eq!(ask(wrong).unwrap_err().status, 400);
    }
}

#[test]
fn changes() {
    let mut access = AccessCode::default();
    let mut form = Form {
        latitude: " -37.81 ".into(),
        longitude: "144.96".into(),
        place: " Home ".into(),
        ssid: "net".into(),
        password: "example-password".into(),
        ..Form::default()
    };
    assert_eq!(status(&mut access, Endpoint::Location, "ABCDEFGH", &form, false), 403);
    access.open(&mut counting());
    assert_eq!(status(&mut access, Endpoint::Location, "", &form, false), 401);
    assert_eq!(status(&mut access, Endpoint::Wifi, "nope", &form, false), 401);
    let (change, _) = accept_change(Endpoint::Location, &mut access, "ABCD-EFGH", &form, false, false).unwrap();
    assert_eq!(change, Change::Location { position: Some((-37.81, 144.96)), place: "Home".into() });
    let ok = "ABCDEFGH";
    for bad in ["", "91", "-90.1", "1e1", "nan", "inf", "0x10", "12abc", "--1", "."] {
        form.latitude = bad.into();
        assert_eq!(status(&mut access, Endpoint::Location, ok, &form, false), 400, "{bad}");
    }
    form.latitude = "0".into();
    form.longitude = "180.5".into();
    assert_eq!(status(&mut access, Endpoint::Location, ok, &form, false), 400);
    form.longitude = "-180".into();
    for bad in ["x".repeat(41), "a\nb".into()] {
        form.place = bad;
        assert_eq!(status(&mut access, Endpoint::Location, ok, &form, false), 400);
    }
    form.place = "  ".into(); // keeps the name
    let (change, _) = accept_change(Endpoint::Location, &mut access, ok, &form, false, false).unwrap();
    assert_eq!(change, Change::Location { position: Some((0.0, -180.0)), place: String::new() });
    form.latitude = " ".into();
    form.longitude = " ".into();
    assert_eq!(status(&mut access, Endpoint::Location, ok, &form, false), 400); // nothing to change
    form.place = "Name only".into();
    let (change, _) = accept_change(Endpoint::Location, &mut access, ok, &form, false, false).unwrap();
    assert_eq!(change, Change::Location { position: None, place: "Name only".into() });
    form.longitude = "10".into(); // one without the other
    assert_eq!(status(&mut access, Endpoint::Location, ok, &form, false), 400);
    for good in [String::new(), "p".repeat(8), "p".repeat(63), "a".repeat(64)] {
        form.password = good;
        assert_eq!(status(&mut access, Endpoint::Wifi, ok, &form, false), 202);
    }
    for bad in ["p".repeat(7), "p".repeat(64), "a".repeat(65), "abc\tdefgh".into()] {
        form.password = bad;
        assert_eq!(status(&mut access, Endpoint::Wifi, ok, &form, false), 400);
    }
    form.password = String::new();
    for bad in [String::new(), "s".repeat(33), "a\0b".into()] {
        form.ssid = bad;
        assert_eq!(status(&mut access, Endpoint::Wifi, ok, &form, false), 400);
    }
    assert_eq!(status(&mut access, Endpoint::Screen, ok, &form, false), 404);
}

#[test]
fn calendar_setting() {
    let url = |s: &str| normalize_calendar_url(s);
    assert_eq!(url("  webcal://example.com/a%20b.ics?key=1 ").as_deref(), Some("https://example.com/a%20b.ics?key=1"));
    assert_eq!(url("HTTPS://example.com/c.ics").as_deref(), Some("https://example.com/c.ics"));
    let long = format!("https://{}", "a".repeat(1000));
    for bad in [
        "",
        "http://example.com/a",
        "https://",
        "https:///a",
        "example.com/a.ics",
        "https://a b",
        "https://a\nb",
        "https://a\0b",
        "https://\u{e9}",
        "https:/\u{e9}",
        long.as_str(),
    ] {
        assert_eq!(url(bad), None, "{bad:?}");
    }

    let mut access = AccessCode::default();
    let mut form = Form { url: "https://example.com/private.ics".into(), ..Form::default() };
    let send = |access: &mut AccessCode, code: &str, form: &Form, own_link: bool| {
        let result = accept_change(Endpoint::Calendar, access, code, form, own_link, false);
        let message = result.as_ref().map_or_else(|r| r.message, |(_, r)| r.message);
        assert!(!message.contains("example.com")); // never repeated back
        result.map_or_else(|r| r.status, |_| 202)
    };
    assert_eq!(send(&mut access, "ABCDEFGH", &form, true), 403); // settings page closed
    access.open(&mut counting());
    assert_eq!(send(&mut access, "ZZZZZZZZ", &form, true), 401);
    assert_eq!(send(&mut access, "ABCDEFGH", &form, false), 403); // not over a shared network
    let (change, _) = accept_change(Endpoint::Calendar, &mut access, "ABCDEFGH", &form, true, false).unwrap();
    assert_eq!(change, Change::Calendar(Some(form.url.clone())));
    form.url = "ftp://example.com".into();
    assert_eq!(send(&mut access, "ABCDEFGH", &form, true), 400);
    form.url = String::new();
    assert_eq!(send(&mut access, "ABCDEFGH", &form, true), 400);
    form.remove = "1".into();
    let (change, _) = accept_change(Endpoint::Calendar, &mut access, "ABCDEFGH", &form, false, false).unwrap();
    assert_eq!(change, Change::Calendar(None)); // Keeping it in flash is the owner's choice, from anywhere: it sends no address.
    form.remove = String::new();
    form.keep = "1".into();
    let (change, _) = accept_change(Endpoint::Calendar, &mut access, "ABCDEFGH", &form, false, false).unwrap();
    assert_eq!(change, Change::CalendarKeep(true));
    form.keep = "0".into();
    let (change, _) = accept_change(Endpoint::Calendar, &mut access, "ABCDEFGH", &form, false, false).unwrap();
    assert_eq!(change, Change::CalendarKeep(false));
    form.keep = "yes".into();
    assert_eq!(send(&mut access, "ABCDEFGH", &form, false), 400);
}

#[test]
fn a_secret_setting_is_taken_only_over_the_access_point() {
    let mut access = AccessCode::default();
    let form = Form {
        id: "work".into(),
        key: "url".into(),
        url: "webcal://calendar.example.com/secret-token.ics".into(),
        ..Form::default()
    };
    let send = |access: &mut AccessCode, code: &str, form: &Form, own_link: bool| {
        let result = accept_change(Endpoint::Secret, access, code, form, own_link, false);
        let message = result.as_ref().map_or_else(|r| r.message, |(_, r)| r.message);
        assert!(!message.contains("secret-token")); // never repeated back
        result.map_or_else(|r| r.status, |_| 202)
    };
    assert_eq!(send(&mut access, "ABCDEFGH", &form, true), 403); // settings page closed
    access.open(&mut counting());
    assert_eq!(send(&mut access, "ZZZZZZZZ", &form, true), 401);
    assert_eq!(send(&mut access, "ABCDEFGH", &form, false), 403); // not over a shared network
    let (change, _) = accept_change(Endpoint::Secret, &mut access, "ABCDEFGH", &form, true, false).unwrap();
    assert_eq!(change, Change::Secret { source: "work".into(), key: "url".into(), address: Some(form.url.clone()) });
    for bad in
        ["ftp://calendar.example.com/x", "http://calendar.example.com/x", "", &"https://a.example.com/".repeat(20)]
    {
        let f = Form { url: bad.into(), ..form.clone() };
        assert_eq!(send(&mut access, "ABCDEFGH", &f, true), 400, "{bad:?}");
    }
    // The local network may be plain http, with a port.
    for good in ["http://192.168.1.5:8123/x", "http://homeassistant.local:8123"] {
        let f = Form { url: good.into(), ..form.clone() };
        assert_eq!(send(&mut access, "ABCDEFGH", &f, true), 202, "{good:?}");
    }
    // A token is taken too (the device checks it against the setting's type), as is a street
    // address, but not with two spaces together, a line break or an odd scheme, and only over the access point like an address.
    let token = Form { id: "home".into(), key: "token".into(), url: "eyJ0.abc-DEF_1".into(), ..form.clone() };
    let (change, _) = accept_change(Endpoint::Secret, &mut access, "ABCDEFGH", &token, true, false).unwrap();
    assert_eq!(change, Change::Secret { source: "home".into(), key: "token".into(), address: Some(token.url.clone()) });
    assert_eq!(send(&mut access, "ABCDEFGH", &token, false), 403);
    let street = Form { url: "1 Example Street, Sampleton VIC".into(), ..token.clone() };
    assert_eq!(send(&mut access, "ABCDEFGH", &street, true), 202);
    assert_eq!(send(&mut access, "ABCDEFGH", &street, false), 403);
    for bad in ["two  spaces", "a\nline", "tab\there", "caf\u{e9}", "ssh://x"] {
        let f = Form { url: bad.into(), ..token.clone() };
        assert_eq!(send(&mut access, "ABCDEFGH", &f, true), 400, "{bad:?}");
    }
    for (id, key) in [("", "url"), ("work", ""), ("wo rk", "url"), ("work", "u/rl"), ("../x", "url")] {
        let f = Form { id: id.into(), key: key.into(), ..form.clone() };
        assert_eq!(send(&mut access, "ABCDEFGH", &f, true), 400, "{id:?} {key:?}");
    }
    // Removing is allowed from anywhere with the code.
    let f = Form { remove: "1".into(), url: String::new(), ..form.clone() };
    let (change, _) = accept_change(Endpoint::Secret, &mut access, "ABCDEFGH", &f, false, false).unwrap();
    assert_eq!(change, Change::Secret { source: "work".into(), key: "url".into(), address: None });
}

fn with_password(password: &str) -> AccessCode {
    use opentabula_core::password::PasswordRecord;
    let mut access = AccessCode::default();
    access.set_password(Some(PasswordRecord::new(password, [3; 16]).unwrap()));
    access
}

#[test]
fn the_admin_password_works_without_the_settings_page_open() {
    use opentabula_core::settings::Check;
    let mut access = with_password("correct horse");
    assert!(access.password_set());
    // The settings page is closed, and the password still works; and it says which one passed.
    assert_eq!(access.check_at("correct horse", 0), Check::Ok);
    assert!(access.used_password());
    assert_eq!(access.check_at("wrong horse", 1), Check::Wrong);
    assert!(!access.used_password());
    // The code on the screen works as well, while the page is open.
    access.open(&mut counting());
    assert_eq!(access.check_at("ABCDEFGH", 2), Check::Ok);
    assert!(!access.used_password(), "that was the code");
    // Without a password the page must be open, as before.
    let mut none = AccessCode::default();
    assert_eq!(none.check_at("correct horse", 0), Check::Closed);
    assert!(!none.password_set());
    access.set_password(None);
    assert_eq!(access.check_at("correct horse", 3), Check::Wrong);
}

#[test]
fn wrong_passwords_are_slowed_down_and_the_code_still_works() {
    use opentabula_core::settings::Check;
    let mut access = with_password("correct horse");
    access.open(&mut counting());
    // Five wrong tries are free, the fifth starts a lockout of 30 s.
    for i in 0..4 {
        assert_eq!(access.check_at("nope nope", i), Check::Wrong, "{i}");
    }
    assert_eq!(access.check_at("nope nope", 4), Check::Locked);
    // Even the right password is refused while locked, but the code on the screen works.
    assert_eq!(access.check_at("correct horse", 10), Check::Locked);
    assert_eq!(access.check_at("ABCDEFGH", 11), Check::Ok);
    // After the lockout it works again, and a success clears the count.
    assert_eq!(access.check_at("correct horse", 40), Check::Ok);
    for i in 0..4 {
        assert_eq!(access.check_at("nope nope", 100 + i), Check::Wrong, "after a success the tries start again");
    }
    // Each further miss doubles the wait: 30, 60, 120 ... up to an hour.
    assert_eq!(access.check_at("nope nope", 200), Check::Locked); // 5th: 30 s
    assert_eq!(access.check_at("nope nope", 231), Check::Locked); // 6th: 60 s, until 291
    assert_eq!(access.check_at("correct horse", 290), Check::Locked);
    assert_eq!(access.check_at("correct horse", 291), Check::Ok);
}

#[test]
fn a_password_waives_the_access_point_rule_and_can_be_set_and_removed() {
    let mut access = with_password("correct horse");
    let secret = Form {
        id: "work".into(),
        key: "url".into(),
        url: "https://calendar.example.com/x.ics".into(),
        ..Form::default()
    };
    // From the network, the password is enough for a secret address; the screen's code is not.
    let (change, _) = accept_change(Endpoint::Secret, &mut access, "correct horse", &secret, false, false).unwrap();
    assert!(matches!(change, Change::Secret { address: Some(_), .. }));
    access.open(&mut counting());
    assert_eq!(
        accept_change(Endpoint::Secret, &mut access, "ABCDEFGH", &secret, false, false).unwrap_err().status,
        403
    );
    // Setting a new password: allowed over the access point, or with the current password.
    let new = Form { password: "another one".into(), ..Form::default() };
    assert_eq!(accept_change(Endpoint::Password, &mut access, "ABCDEFGH", &new, false, false).unwrap_err().status, 403);
    let (change, reply) = accept_change(Endpoint::Password, &mut access, "ABCDEFGH", &new, true, false).unwrap();
    assert_eq!(change, Change::Password(Some("another one".into())));
    assert!(!reply.message.contains("another"));
    let (change, _) = accept_change(Endpoint::Password, &mut access, "correct horse", &new, false, false).unwrap();
    assert_eq!(change, Change::Password(Some("another one".into())));
    // Too short, or with a control character, is refused; so is no password at all.
    for bad in ["short", "", "tab\there1234"] {
        let f = Form { password: bad.into(), ..Form::default() };
        assert_eq!(
            accept_change(Endpoint::Password, &mut access, "correct horse", &f, false, false).unwrap_err().status,
            400,
            "{bad:?}"
        );
    }
    // Removing it needs the password or the code, from anywhere.
    let gone = Form { remove: "1".into(), ..Form::default() };
    let (change, _) = accept_change(Endpoint::Password, &mut access, "correct horse", &gone, false, false).unwrap();
    assert_eq!(change, Change::Password(None));
    assert_eq!(accept_change(Endpoint::Password, &mut access, "wrong", &gone, false, false).unwrap_err().status, 401);
    // With no password set the rule is as it was: the secret needs the access point.
    let mut plain = AccessCode::default();
    plain.open(&mut counting());
    assert_eq!(accept_change(Endpoint::Secret, &mut plain, "ABCDEFGH", &secret, false, false).unwrap_err().status, 403);
}

#[test]
fn private_data_can_be_read_with_the_password() {
    let mut access = with_password("correct horse");
    assert!(allow_reading(false, &mut access, "").is_ok(), "nothing private: open to all");
    assert!(allow_reading(true, &mut access, "correct horse").is_ok());
    let refusal = allow_reading(true, &mut access, "").unwrap_err();
    assert_eq!(refusal.status, 401);
    assert!(refusal.message.contains("password"), "{}", refusal.message);
}

#[test]
fn reading_private_data() {
    let mut access = AccessCode::default();
    let status = |r: Result<(), Reply>| r.map_or_else(|r| r.status, |_| 200);
    assert_eq!(status(allow_reading(false, &mut access, "")), 200);
    assert_eq!(status(allow_reading(true, &mut access, "")), 403);
    assert_eq!(status(allow_reading(true, &mut access, "ABCDEFGH")), 403); // settings page closed
    access.open(&mut counting());
    for _ in 0..20 {
        assert_eq!(status(allow_reading(true, &mut access, "")), 401); // never locks
    }
    assert_eq!(status(allow_reading(true, &mut access, "abcd-efgh")), 200);
    for _ in 0..MAX_FAILURES {
        assert_eq!(status(allow_reading(true, &mut access, "ZZZZZZZZ")), 401);
    }
    assert_eq!(status(allow_reading(true, &mut access, "ABCDEFGH")), 429);
}

fn code(size: usize, dark: bool) -> QrCode {
    QrCode { size, modules: vec![dark; size * size] }
}

/// Moving the mark must stay a quick, partial refresh: no grey anywhere on the settings pages,
/// and at most half the screen changed.
#[test]
fn the_sample_note_fits() {
    let width = canvas::text_width(opentabula_core::font::sans18(), &sample_note(14, 14));
    assert!(width <= 780, "{width}");
}

/// Readings with gaps, extremes and lists of one or none.
fn readings() -> Value {
    from_json(
        r#"{"temp":[false,-40,false,85.5,20],"volts":[4.1],"humidity":[],"low":[-5,false,3],"high":[30,31,false]}"#,
    )
    .unwrap()
}

#[test]
fn the_settings_menu_redraws_in_part() {
    use opentabula_core::clock;
    for connected in [true, false] {
        let info = SettingsInfo {
            ssid: "W".repeat(32),
            ip: if connected { "192.168.1.50".into() } else { String::new() },
            last_update: "W".repeat(60),
            firmware: "W".repeat(60),
            no_reset: "W".repeat(80),
            qr: code(33, true),
            code: "WWWW-WWWW".into(),
            oem_by: "W".repeat(40),
            oem_message: "W".repeat(160),
            met: "W".repeat(40),
            history: readings(),
            days: readings(),
            ..SettingsInfo::default()
        };
        // The graphs change all over, but not to grey.
        for at in 0..2 {
            let mut planes = vec![0xFF; 2 * canvas::FRAME_BYTES];
            draw_settings(&mut Canvas::planes(&mut planes), &info, &Menu { page: Page::Sensors, at, oem: false });
            let (frame, tone) = planes.split_at(canvas::FRAME_BYTES);
            assert!(!canvas::has_grey(frame, tone));
        }
        for page in [Page::Main, Page::Details, Page::Reset, Page::Welcome] {
            let draw = |at: usize| {
                let mut planes = vec![0xFF; 2 * canvas::FRAME_BYTES];
                draw_settings(&mut Canvas::planes(&mut planes), &info, &Menu { page, at, oem: true });
                let (frame, tone) = planes.split_at(canvas::FRAME_BYTES);
                assert!(!canvas::has_grey(frame, tone), "{page:?}");
                frame.to_vec()
            };
            let count = page.items(true).len();
            for at in 0..count {
                if let Some(window) = clock::changed_window(&draw(at), &draw((at + 1) % count)) {
                    assert!(clock::worth_partial(window), "{page:?} {at}: {window:?}");
                }
            }
        }
    }
}

/// Two pages that differ only in their secrets must look the same once hidden,
/// or the web copy would leak them.
#[test]
fn hidden_secrets() {
    let bold = find_font("bold24").unwrap();
    assert!(canvas::text_width(bold, "WWWW-WWWW") <= 232); // shown uncut
    assert!(canvas::text_width(bold, "WWWWWWWWWW") <= 360);
    for n in [21, 25, 29, 33, 41] {
        let settings = |dark: bool, secret: &str| SettingsInfo {
            ssid: "W".repeat(32),
            ip: "255.255.255.255".into(),
            hostname: "opentabula".into(),
            place: "W".repeat(40),
            last_update: "W".repeat(60),
            qr: code(n, dark),
            code: secret.into(),
            ..SettingsInfo::default()
        };
        for page in [Page::Main, Page::Details] {
            let menu = Menu { page, at: 0, oem: false };
            let mut a = drawn(|c| draw_settings(c, &settings(true, "WWWW-WWWW"), &menu));
            let mut b = drawn(|c| draw_settings(c, &settings(false, "2222-2222"), &menu));
            assert!(a != b);
            hide_settings_secrets(&mut Canvas::new(&mut a));
            hide_settings_secrets(&mut Canvas::new(&mut b));
            assert!(a == b, "settings page {page:?}, QR size {n}");
        }
        // The web copies of these are not painted over: they must hold no secret.
        for page in [Page::Reset, Page::Sensors] {
            let menu = Menu { page, at: 1, oem: false };
            let a = drawn(|c| draw_settings(c, &settings(true, "WWWW-WWWW"), &menu));
            assert!(a == drawn(|c| draw_settings(c, &settings(false, "2222-2222"), &menu)));
        }

        let access_point = |dark: bool, password: &str| AccessPointInfo {
            ssid: "OpenTabula-WWWW".into(),
            address: "http://192.168.4.1/".into(),
            message: "W".repeat(100),
            join: code(n, dark),
            password: password.into(),
            closes_after_min: 10,
            first_setup: false,
        };
        let mut a = drawn(|c| draw_access_point(c, &access_point(true, "WWWWWWWWWW")));
        let mut b = drawn(|c| draw_access_point(c, &access_point(false, "2222222222")));
        assert!(a != b);
        hide_access_point_secrets(&mut Canvas::new(&mut a));
        hide_access_point_secrets(&mut Canvas::new(&mut b));
        assert!(a == b, "access point page, QR size {n}");
    }
}

#[test]
fn api() {
    let text = api_document("# Layout API\n");
    for route in &ROUTES {
        assert!(text.contains(&format!("| `{}` |", route.path)), "{}", route.path);
    }
    assert!(text.ends_with("# Layout API\n"));
}

#[test]
fn json_reads_back_what_it_writes() {
    use opentabula_core::json::{from_json, to_json};
    use opentabula_core::slots::Value;
    let mut value = Value::map();
    value
        .set("text", "a \"quote\", tab\t, é and \u{1F600}")
        .set("int", -42)
        .set("number", 2.5)
        .set("none", Value::Nil)
        .set("list", vec![Value::Bool(true), Value::Int(1), Value::Str("x".into())]);
    assert_eq!(from_json(&to_json(&value)), Some(value));
    assert_eq!(
        from_json(" [1, 2.0e1, \"\\u00e9\\ud83d\\ude00\"] "),
        Some(Value::List(vec![Value::Int(1), Value::Number(20.0), Value::Str("é😀".into())]))
    );
    for bad in ["", "{", "[1,]", "{\"a\" 1}", "tru", "1 2", "\"\u{1}\"", "[1e999]", "nan"] {
        assert_eq!(from_json(bad), None, "{bad:?}");
    }
    assert_eq!(from_json(&"[".repeat(100_000)), None);
}

#[test]
fn chosen_name() {
    for (given, expected) in [
        ("kitchen", Some("kitchen")),
        (" Meeting-Room-2 ", Some("meeting-room-2")),
        ("hall.local", Some("hall")),
        ("a", Some("a")),
        ("opentabulas", Some("opentabulas")),
        ("", None),
        ("-kitchen", None),
        ("kitchen-", None),
        ("kitchen room", None),
        ("küche", None),
        ("opentabula", None),
        ("OpenTabula-1a2b", None),
        ("x.y", None),
    ] {
        assert_eq!(normalize_name(given).as_deref(), expected, "{given:?}");
    }
    assert!(normalize_name(&"a".repeat(63)).is_some());
    assert!(normalize_name(&"a".repeat(64)).is_none());

    let mut access = AccessCode::default();
    let mut counter = 0u32;
    access.open(&mut || {
        counter += 1;
        counter
    });
    let code = access.text().unwrap().to_string();
    let mut form = Form { name: "Kitchen".into(), ..Form::default() };
    let (change, reply) = accept_change(Endpoint::Name, &mut access, &code, &form, false, false).unwrap();
    assert_eq!(change, Change::Name(Some("kitchen".into())));
    assert_eq!(reply.status, 202);
    form.name = " ".into();
    let (change, _) = accept_change(Endpoint::Name, &mut access, &code, &form, false, false).unwrap();
    assert_eq!(change, Change::Name(None), "blank removes it");
    form.name = "opentabula".into();
    assert_eq!(accept_change(Endpoint::Name, &mut access, &code, &form, false, false).unwrap_err().status, 400);
    assert_eq!(accept_change(Endpoint::Name, &mut access, "wrong", &form, false, false).unwrap_err().status, 401);
}

#[test]
fn base64_encoding() {
    use opentabula_core::encoding::base64;
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64(&[0xff, 0xfe]), "//4=");
}

#[test]
fn package_changes() {
    let mut access = AccessCode::default();
    let mut counter = 0u32;
    access.open(&mut || {
        counter += 1;
        counter
    });
    let code = access.text().unwrap().to_string();
    let form = |action: &str, url: &str, id: &str| Form {
        action: action.into(),
        url: url.into(),
        id: id.into(),
        ..Form::default()
    };
    let take =
        |access: &mut AccessCode, form: &Form| accept_change(Endpoint::Package, access, &code, form, false, false);
    let (change, reply) = take(&mut access, &form("add", " https://example.com/hello.zip ", "")).unwrap();
    assert_eq!(change, Change::Package(PackageChange::Add("https://example.com/hello.zip".into())));
    assert_eq!(reply.status, 202);
    let (change, _) = take(&mut access, &form("update", "", "hello")).unwrap();
    assert_eq!(change, Change::Package(PackageChange::Update("hello".into())));
    let (change, _) = take(&mut access, &form("remove", "", "hello")).unwrap();
    assert_eq!(change, Change::Package(PackageChange::Remove("hello".into())));
    let (change, _) = take(&mut access, &form("unload", "", "hello")).unwrap();
    assert_eq!(change, Change::Package(PackageChange::Unload("hello".into())));
    let (change, _) = take(&mut access, &form("load", "", "hello")).unwrap();
    assert_eq!(change, Change::Package(PackageChange::Load("hello".into())));
    assert_eq!(take(&mut access, &form("load", "", "../x")).unwrap_err().status, 400);
    for bad in [
        form("add", "http://example.com/hello.zip", ""),
        form("add", "https://exa mple.com/x.zip", ""),
        form("add", "", ""),
        form("add", &format!("https://example.com/{}", "a".repeat(200)), ""),
        form("update", "", ""),
        form("remove", "", "Bad Id"),
        form("remove", "", &"a".repeat(33)),
        form("delete", "", "hello"),
        form("", "", ""),
    ] {
        assert_eq!(take(&mut access, &bad).unwrap_err().status, 400, "{} {} {}", bad.action, bad.url, bad.id);
    }
    // Like every change, it needs the right code.
    let wrong = accept_change(
        Endpoint::Package,
        &mut access,
        "nope",
        &form("add", "https://example.com/x.zip", ""),
        false,
        false,
    );
    assert_eq!(wrong.unwrap_err().status, 401);
}

#[test]
fn reconnecting_a_secret_needs_the_code_and_names_the_setting() {
    let mut access = AccessCode::default();
    let mut counter = 0u32;
    access.open(&mut || {
        counter += 1;
        counter
    });
    let code = access.text().unwrap().to_string();
    let form = Form { id: "home".into(), key: "token".into(), relink: "1".into(), ..Form::default() };
    // Not only over the access point: nothing secret travels.
    let (change, reply) = accept_change(Endpoint::Secret, &mut access, &code, &form, false, false).unwrap();
    assert_eq!(change, Change::Relink { source: "home".into(), key: "token".into() });
    assert!(reply.status == 202 && reply.message.contains("top button"));
    assert_eq!(accept_change(Endpoint::Secret, &mut access, "wrong", &form, false, false).unwrap_err().status, 401);
    let bad = Form { id: "".into(), key: "token".into(), relink: "1".into(), ..Form::default() };
    assert_eq!(accept_change(Endpoint::Secret, &mut access, &code, &bad, false, false).unwrap_err().status, 400);
}

#[test]
fn an_approved_request_is_not_told_to_hold_the_button() {
    let asking = [
        Change::ServerMode(true),
        Change::Relink { source: "home".into(), key: "token".into() },
        Change::Package(PackageChange::Add("https://example.com/x.zip".into())),
        Change::Package(PackageChange::Update("x".into())),
    ];
    for change in &asking {
        let message = approved_reply(change).unwrap();
        assert!(message.contains("password approves") && !message.contains("hold"), "{message}");
    }
    assert!(approved_reply(&Change::ServerMode(false)).is_none());
    assert!(approved_reply(&Change::Package(PackageChange::Remove("x".into()))).is_none());
}

/// A question that replaces another while the top button is being held is not allowed by
/// that hold: only a press that began with it on the screen counts.
#[test]
fn a_hold_begun_before_a_question_does_not_answer_it() {
    let mut press = Press::default();
    let mut at = 0;
    let mut run = |press: &mut Press, down: bool, ms: u32| {
        let mut events = Vec::new();
        for _ in 0..ms / 10 {
            at += 10;
            events.extend(press.sample(down, at));
        }
        events
    };
    assert_eq!(run(&mut press, true, 1000), []);
    press.new_question(true);
    assert_eq!(run(&mut press, true, 5000), [], "the old press");
    assert_eq!(run(&mut press, false, 100), [], "nor its release");
    assert_eq!(run(&mut press, true, 3500), [PressEvent::Hold], "a new one counts");
    // A question while nothing is down changes nothing.
    assert_eq!(run(&mut press, false, 100), []);
    press.new_question(false);
    assert_eq!(run(&mut press, true, 3500), [PressEvent::Hold]);
}

/// The editor and code pages get the device page's header, with their own link marked.
#[test]
fn pages_share_one_header() {
    let index = include_str!("../../../firmware/web/index.html");
    for (page, current) in [
        (include_str!("../../emulator/src/editor.html"), "/editor"),
        (include_str!("../../emulator/src/code.html"), "/code"),
    ] {
        let html = opentabula_core::webapi::with_header(page, index, current);
        assert!(!html.contains("<!--header-->"), "{current}: the header went in");
        assert!(html.contains("<h1><a href=\"/\">OpenTabula</a></h1>"), "{current}");
        assert!(html.contains("/#tab=log"), "{current}: every tab");
        assert_eq!(html.matches("aria-current=\"page\"").count(), 1, "{current}");
        assert!(html.contains(&format!("href=\"{current}\" aria-current=\"page\"")), "{current}");
    }
}

#[test]
fn status_bar_modes_read_back() {
    use opentabula_core::settings::StatusBar;
    assert_eq!(StatusBar::parse(""), Some(StatusBar::Always), "the default");
    for mode in [StatusBar::Press, StatusBar::Always, StatusBar::Off] {
        assert_eq!(StatusBar::parse(mode.name()), Some(mode));
    }
    assert_eq!(StatusBar::parse("sometimes"), None);
}

#[test]
fn setup_over_the_access_point() {
    use opentabula_core::password::PasswordRecord;
    let names = ["opentabula-1a2b", "kitchen", ""];
    let setup = |ap: bool, host: Option<&str>| is_setup(ap, host, "192.168.4.1", &names);
    for host in ["192.168.4.1", "192.168.4.1:80", "opentabula-1a2b.local", "Kitchen.local"] {
        assert!(setup(true, Some(host)), "{host}");
        assert!(!setup(false, Some(host)), "{host}: on the owner's network");
    }
    // The access point's DNS answers any name, so another site's page can reach the device.
    for host in ["example.com", "192.168.4.1.example.com", "kitchen.local.example.com", ".local", "kitchen", ""] {
        assert!(!setup(true, Some(host)), "{host}");
    }
    assert!(!setup(true, None));
    assert!(!is_setup(true, Some(""), "", &names), "no address yet");

    let mut access = AccessCode::default();
    let mut counter = 0u32;
    access.open(&mut || {
        counter += 1;
        counter - 1
    });
    let wifi = Form { ssid: "Home".into(), password: "12345678".into(), ..Form::default() };
    let calendar = Form { url: "https://example.com/c.ics".into(), ..Form::default() };
    let status = |r: Result<(Change, Reply), Reply>| r.map_or_else(|e| e.status, |(_, r)| r.status);
    // Said in setup only, and only if said: an empty or missing header is not enough.
    assert_eq!(status(accept_change(Endpoint::Wifi, &mut access, SETUP, &wifi, true, true)), 202);
    assert_eq!(status(accept_change(Endpoint::Calendar, &mut access, SETUP, &calendar, true, true)), 202);
    assert_eq!(status(accept_change(Endpoint::Wifi, &mut access, "", &wifi, true, true)), 401);
    assert_eq!(status(accept_change(Endpoint::Wifi, &mut access, "ZZZZZZZZ", &wifi, true, true)), 401);
    assert_eq!(status(accept_change(Endpoint::Wifi, &mut access, SETUP, &wifi, true, false)), 401);
    let password = Form { password: "correct horse".into(), ..Form::default() };
    assert_eq!(status(accept_change(Endpoint::Password, &mut access, SETUP, &password, true, true)), 202);
    // Never a wrong guess, however often it is sent.
    for _ in 0..MAX_FAILURES + 5 {
        assert_eq!(allow_reading(true, &mut access, SETUP).unwrap_err().status, 401);
    }
    assert!(allow_reading(true, &mut access, "ABCDEFGH").is_ok());
    // An earlier request's password does not approve what this one asks.
    access.set_password(Some(PasswordRecord::new("correct horse", [7; 16]).unwrap()));
    assert_eq!(access.check("correct horse"), Check::Ok);
    assert!(check_change(&mut access, SETUP, true).is_ok() && !access.used_password());
}

#[test]
fn an_oem_setup_is_checked() {
    use opentabula_core::settings::{accept_change, AccessCode, Change, Form, OemOffer};
    use opentabula_core::webapi::Endpoint;
    let take = |form: &Form| accept_change(Endpoint::Oem, &mut AccessCode::default(), "setup", form, true, true);
    let form = Form { by: " Sam ".into(), message: "Hello".into(), details: "1".into(), ..Form::default() };
    let offer = OemOffer { by: "Sam".into(), message: "Hello".into(), location: false, details: true };
    assert_eq!(take(&form).unwrap().0, Change::Oem(Some(offer)));
    assert_eq!(take(&Form { action: "remove".into(), ..Form::default() }).unwrap().0, Change::Oem(None));
    for bad in [
        Form::default(),
        Form { by: "W".repeat(41), ..Form::default() },
        Form { by: "Sam".into(), message: "W".repeat(161), ..Form::default() },
        Form { by: "Sam".into(), message: "a\nb".into(), ..Form::default() },
    ] {
        assert_eq!(take(&bad).unwrap_err().status, 400);
    }
    // Like any change, it needs the code away from the device's own link.
    assert!(accept_change(Endpoint::Oem, &mut AccessCode::default(), "setup", &form, false, false).is_err());
}

#[test]
fn what_a_browser_says_is_checked() {
    use opentabula_core::settings::{accept_change, parse_zone, AccessCode, Change, Form, Here};
    use opentabula_core::webapi::Endpoint;
    let take = |endpoint, form: &Form| accept_change(endpoint, &mut AccessCode::default(), "setup", form, true, true);
    let form = Form {
        time: "1798585260".into(),
        offset: "39600".into(),
        zone: "Australia/Melbourne".into(),
        latitude: "-37.82".into(),
        longitude: "144.97".into(),
        place: "Melbourne".into(),
        ..Form::default()
    };
    let here = Here {
        time: 1_798_585_260,
        offset: 39_600,
        zone: "Australia/Melbourne".into(),
        place: Some((-37.82, 144.97, "Melbourne".into())),
    };
    assert_eq!(parse_zone(&here.zone_text()), Some((39_600, "Australia/Melbourne".into())));
    assert_eq!(take(Endpoint::Here, &form).unwrap().0, Change::Here(here.clone()));
    // The time alone is worth having.
    let alone = Form { latitude: String::new(), zone: "<b>".into(), ..form.clone() };
    assert_eq!(
        take(Endpoint::Here, &alone).unwrap().0,
        Change::Here(Here { zone: String::new(), place: None, ..here })
    );
    for (time, offset) in [("", "0"), ("0", "0"), ("99999999999", "0"), ("1798585260", "x"), ("1798585260", "90000")] {
        let bad = Form { time: time.into(), offset: offset.into(), ..form.clone() };
        assert_eq!(take(Endpoint::Here, &bad).unwrap_err().status, 400, "{time} {offset}");
    }
    let right = Form { mode: "right".into(), ..Form::default() };
    assert_eq!(take(Endpoint::Location, &right).unwrap().0, Change::LocationRight);
    assert_eq!(take(Endpoint::FindNetworks, &Form::default()).unwrap().0, Change::FindNetworks);
}
