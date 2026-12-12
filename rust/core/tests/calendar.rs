//! The calendar reader. All calendar data here is made up. Mirrors
//! tests/test_ical.cpp.

use opentabula_core::ical::{CalendarReader, CalendarWindow, MAX_LISTED};
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;

/// Saturday 2026-11-28 09:00 in a place 11 hours ahead of UTC.
fn window() -> CalendarWindow {
    CalendarWindow { now_utc: 1_795_856_400 - 39600, utc_offset: 39600, zone: "Australia/Melbourne".into(), days: 8 }
}

const MELBOURNE: &str = "BEGIN:VTIMEZONE\nTZID:Australia/Melbourne\n\
    BEGIN:STANDARD\nDTSTART:19700405T030000\nTZOFFSETFROM:+1100\nTZOFFSETTO:+1000\n\
    RRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU\nEND:STANDARD\n\
    BEGIN:DAYLIGHT\nDTSTART:19701004T020000\nTZOFFSETFROM:+1000\nTZOFFSETTO:+1100\n\
    RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=1SU\nEND:DAYLIGHT\nEND:VTIMEZONE\n";

fn calendar(inside: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\n{inside}END:VCALENDAR\n")
}

fn event(lines: &str) -> String {
    format!("BEGIN:VEVENT\n{lines}\nEND:VEVENT\n")
}

fn read_in(text: &[u8], window: CalendarWindow, chunk: usize) -> Option<Value> {
    let mut reader = CalendarReader::new(window);
    for piece in text.chunks(chunk.max(1)) {
        reader.feed(piece);
    }
    reader.finish()
}

fn read(text: &str) -> Option<Value> {
    read_in(text.as_bytes(), window(), usize::MAX)
}

fn field<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or("")
}

/// "28 09:00-10:00 Title; 30 Title" with "..30" for a later last day.
fn listing_in(inside: &str, window: CalendarWindow) -> String {
    let Some(slot) = read_in(calendar(inside).as_bytes(), window, usize::MAX) else { return "(unreadable)".into() };
    let mut parts = Vec::new();
    for item in slot.get("events").unwrap().items() {
        let mut part = field(item, "date")[8..].to_string();
        let (start, end, until) = (field(item, "start"), field(item, "end"), field(item, "until"));
        if !start.is_empty() || !end.is_empty() {
            part += &format!(" {start}-{end}");
        }
        if !until.is_empty() {
            part += &format!(" ..{}", &until[8..]);
        }
        part += &format!(" {}", field(item, "title"));
        parts.push(part);
    }
    let mut out = parts.join("; ");
    let skipped = slot.get("skipped").unwrap().as_int().unwrap();
    if skipped > 0 {
        out += &format!(" [skipped {skipped}]");
    }
    out
}

#[track_caller]
fn expect(inside: &str, wanted: &str) {
    assert_eq!(listing_in(inside, window()), wanted, "calendar:\n{inside}");
}

#[test]
fn single_events() {
    expect("", "");
    expect(&event("DTSTART:20261128T100000\nDTEND:20261128T113000\nSUMMARY:Floating"), "28 10:00-11:30 Floating");
    expect(
        &event("DTSTART;TZID=Australia/Melbourne:20261129T100000\nDURATION:PT45M\nSUMMARY:Here"),
        "29 10:00-10:45 Here",
    );
    expect(&event("DTSTART:20261128T230000Z\nDTEND:20261129T000000Z\nSUMMARY:UTC"), "29 10:00-11:00 UTC");
    expect(&event("DTSTART:20261129T100000\nSUMMARY:No end"), "29 10:00- No end");
    // Ended earlier today, still going, and beyond the window.
    expect(&event("DTSTART:20261128T070000\nDTEND:20261128T090000\nSUMMARY:Over"), "");
    expect(&event("DTSTART:20261128T080000\nDTEND:20261128T093000\nSUMMARY:Now"), "28 08:00-09:30 Now");
    expect(&event("DTSTART:20261127T220000\nDTEND:20261128T100000\nSUMMARY:Overnight"), "28 -10:00 Overnight");
    expect(&event("DTSTART:20261205T230000\nDTEND:20261206T010000\nSUMMARY:Edge"), "05 23:00- ..06 Edge");
    expect(&event("DTSTART:20261206T000000\nSUMMARY:Too far"), "");
    expect(&event("DTSTART;VALUE=DATE:20261128\nSUMMARY:Today"), "28 Today");
    expect(&event("DTSTART;VALUE=DATE:20261127\nDTEND;VALUE=DATE:20261128\nSUMMARY:Yesterday"), "");
    expect(&event("DTSTART;VALUE=DATE:20261101\nDTEND;VALUE=DATE:20261201\nSUMMARY:Long"), "28 ..30 Long");
    expect(&event("DTSTART;VALUE=DATE:20261130\nDURATION:P2D\nSUMMARY:Two"), "30 ..01 Two");
    expect(&event("DTSTART:20261129T100000\nSTATUS:CANCELLED\nSUMMARY:Off"), "");
    expect(&event("DTSTART:20261129T100000"), "29 10:00- (no title)");
    expect(&event("SUMMARY:No time"), " [skipped 1]");
    expect(&event("DTSTART:20261332T100000\nSUMMARY:Bad date"), " [skipped 1]");
    // All-day events come first within a day.
    let three = event("DTSTART:20261129T080000\nSUMMARY:B")
        + &event("DTSTART;VALUE=DATE:20261129\nSUMMARY:A")
        + &event("DTSTART:20261128T180000\nSUMMARY:C");
    expect(&three, "28 18:00- C; 29 A; 29 08:00- B");
}

#[test]
fn text() {
    expect(
        &event(concat!("DTSTART:20261129T100000\n", r"SUMMARY:One\, two\; three\\ four\nfive")),
        "29 10:00- One, two; three\\ four five",
    );
    expect(
        "BEGIN:VEVENT\r\nDTSTART:20261129T1\r\n 00000\r\nSUMMARY:Fol\r\n ded \r\n\tline\r\nEND:VEVENT\r\n",
        "29 10:00- Folded line",
    );
    expect(
        &event("dtstart;tzid=\"Australia/Melbourne\":20261129T100000\nSummary;LANGUAGE=en;X=\"a:b;c\":Case"),
        "29 10:00- Case",
    );
    // An event inside an event is not one, and changes nothing.
    expect(
        &event(
            "DTSTART:20261129T100000\nSUMMARY:Outer\nBEGIN:VEVENT\nDTSTART:20261130T100000\nSUMMARY:Inner\nEND:VEVENT",
        ),
        "29 10:00- Outer",
    );
    // An alarm inside an event has its own fields.
    expect(
        &event(
            "DTSTART:20261129T100000\nSUMMARY:Real\nBEGIN:VALARM\nSUMMARY:Alarm\nDTSTART:20261201T000000\nEND:VALARM",
        ),
        "29 10:00- Real",
    );
    let long = format!("DTSTART:20261129T100000\nSUMMARY:{}\u{e9}yz", "x".repeat(119));
    let slot = read(&calendar(&event(&long))).unwrap();
    assert_eq!(field(&slot.get("events").unwrap().items()[0], "title"), "x".repeat(119)); // not half a character
    let huge = format!("DESCRIPTION:{}\nDTSTART:20261129T100000", "d".repeat(100_000));
    assert_eq!(read(&calendar(&event(&huge))).unwrap().get("events").unwrap().items().len(), 1);
    // Only what the screen needs is kept.
    let private = "DTSTART:20261129T100000\nSUMMARY:S\nDESCRIPTION:secret-notes\nLOCATION:secret-place\n\
                   ATTENDEE:mailto:someone@example.com\nUID:secret-id";
    let json = to_json(&read(&calendar(&event(private))).unwrap());
    assert!(!json.contains("secret") && !json.contains("someone"), "{json}");
}

#[test]
fn repeats() {
    let at = |rule: &str| event(&format!("DTSTART:20200101T100000\nSUMMARY:R\nRRULE:{rule}")); // a Wednesday
    expect(&at("FREQ=DAILY;INTERVAL=1;UNTIL=20261130T100000"), "28 10:00- R; 29 10:00- R; 30 10:00- R");
    expect(&at("FREQ=WEEKLY;BYDAY=MO,WE"), "30 10:00- R; 02 10:00- R");
    expect(&at("FREQ=WEEKLY"), "02 10:00- R");
    expect(&at("FREQ=MONTHLY"), "01 10:00- R");
    expect(&at("FREQ=MONTHLY;BYDAY=-1MO"), "30 10:00- R");
    expect(&at("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=1"), "01 10:00- R");
    expect(&at("FREQ=MONTHLY;BYMONTHDAY=-1"), "30 10:00- R");
    expect(&event("DTSTART;VALUE=DATE:19901203\nRRULE:FREQ=YEARLY\nSUMMARY:Birthday"), "03 Birthday");
    expect(&event("DTSTART:20261126T100000\nRRULE:FREQ=DAILY;COUNT=4\nSUMMARY:R"), "28 10:00- R; 29 10:00- R");
    expect(&event("DTSTART:20261129T100000\nRRULE:FREQ=DAILY;COUNT=1\nSUMMARY:R"), "29 10:00- R");
    expect(&event("DTSTART:20261129T100000\nRRULE:FREQ=DAILY;UNTIL=20261128T230000Z\nSUMMARY:R"), "29 10:00- R");
    expect(&event("DTSTART;VALUE=DATE:20261129\nRRULE:FREQ=DAILY;UNTIL=20261130\nSUMMARY:R"), "29 R; 30 R");
    // Ended long ago: neither shown nor counted.
    expect(&at("FREQ=DAILY;UNTIL=20210101T000000Z"), "");
    // A multi-day repeat that began before today.
    expect(
        &event("DTSTART;VALUE=DATE:20261113\nDTEND;VALUE=DATE:20261116\nRRULE:FREQ=WEEKLY;INTERVAL=2\nSUMMARY:W"),
        "28 ..29 W",
    );
    for rule in [
        "FREQ=HOURLY",
        "FREQ=DAILY;BYHOUR=9",
        "FREQ=YEARLY;BYWEEKNO=3",
        "FREQ=WEEKLY;BYDAY=2MO",
        "FREQ=YEARLY;BYDAY=1MO",
        "FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=1",
        "INTERVAL=2",
        "FREQ=YEARLY;BYMONTH=1,12;BYDAY=TU;BYSETPOS=1",
        "FREQ=DAILY;INTERVAL=0",
        "FREQ=DAILY;COUNT=x",
        "FREQ=DAILY;NEW=1",
    ] {
        expect(&at(rule), " [skipped 1]");
    }
    expect(&at("FREQ=WEEKLY\nRDATE:20261129T100000"), " [skipped 1]");
}

#[test]
fn exceptions() {
    let series = event(
        "UID:s\nDTSTART;TZID=Australia/Melbourne:20261127T100000\nRRULE:FREQ=DAILY;UNTIL=20261201T000000Z\n\
         EXDATE;TZID=Australia/Melbourne:20261129T100000\nSUMMARY:R",
    );
    expect(&series, "28 10:00- R; 30 10:00- R; 01 10:00- R");
    // One occurrence moved, one cancelled; given before or after the series.
    let moved = event(
        "UID:s\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\n\
         DTSTART;TZID=Australia/Melbourne:20261202T150000\nSUMMARY:Moved",
    );
    let cancelled = event("UID:s\nRECURRENCE-ID:20261130T230000Z\nSTATUS:CANCELLED\nDTSTART:20261201T100000");
    expect(&format!("{series}{moved}{cancelled}"), "28 10:00- R; 02 15:00- Moved");
    expect(&format!("{moved}{cancelled}{series}"), "28 10:00- R; 02 15:00- Moved");
    // Moved out of the window: the original still disappears.
    let later =
        event("UID:s\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\nDTSTART:20270301T150000\nSUMMARY:Later");
    expect(&format!("{series}{later}"), "28 10:00- R; 01 10:00- R");
    // Another series is not affected.
    let other = event(
        "UID:other\nRECURRENCE-ID;TZID=Australia/Melbourne:20261130T100000\nSTATUS:CANCELLED\n\
         DTSTART:20261130T100000",
    );
    expect(&format!("{series}{other}"), "28 10:00- R; 30 10:00- R; 01 10:00- R");
    expect(
        &event("DTSTART;VALUE=DATE:20261128\nRRULE:FREQ=DAILY;COUNT=3\nEXDATE;VALUE=DATE:20261129\nSUMMARY:D"),
        "28 D; 30 D",
    );
}

#[test]
fn zones() {
    let tokyo = "BEGIN:VTIMEZONE\nTZID:Tokyo Standard Time\nBEGIN:STANDARD\nDTSTART:16010101T000000\n\
                 TZOFFSETFROM:+0900\nTZOFFSETTO:+0900\nEND:STANDARD\nEND:VTIMEZONE\n";
    let there = event(
        "DTSTART;TZID=Tokyo Standard Time:20261129T100000\nDTEND;TZID=Tokyo Standard Time:20261129T110000\n\
         SUMMARY:There",
    );
    expect(&format!("{tokyo}{there}"), "29 12:00-13:00 There");
    expect(&format!("{there}{tokyo}"), "29 12:00-13:00 There"); // the definition may come last
    expect(&there, " [skipped 1]"); // never guessed
                                    // Daylight saving, from the file: UTC times either side of 2027-04-04.
    let april = CalendarWindow { now_utc: 1_806_624_000, ..window() };
    let weekend = event("DTSTART:20270402T230000Z\nSUMMARY:Before") + &event("DTSTART:20270404T230000Z\nSUMMARY:After");
    assert_eq!(listing_in(&format!("{MELBOURNE}{weekend}"), april.clone()), "03 10:00- Before; 05 09:00- After");
    // No definition: today's offset.
    assert_eq!(listing_in(&weekend, april.clone()), "03 10:00- Before; 05 10:00- After");
    // A repeating time in another zone keeps that zone's clock.
    let series = event("DTSTART;TZID=Tokyo Standard Time:20270326T100000\nRRULE:FREQ=DAILY;COUNT=12\nSUMMARY:T");
    let got = listing_in(&format!("{MELBOURNE}{tokyo}{series}"), april);
    assert!(got.starts_with("02 12:00- T; 03 12:00- T; 04 11:00- T; 05 11:00- T"), "{got}");
}

#[test]
fn whole_files() {
    let text =
        calendar(&format!("{MELBOURNE}{}", event("UID:a\nDTSTART:20261129T100000\nSUMMARY:One\nRRULE:FREQ=DAILY")));
    let whole = read(&text).unwrap();
    for chunk in [1, 2, 7, 64] {
        assert_eq!(read_in(text.as_bytes(), window(), chunk).unwrap(), whole);
    }
    assert_eq!(field(&whole, "today"), "2026-11-28");
    assert_eq!(field(&whole, "tomorrow"), "2026-11-29");
    for cut in 0..text.len() - 1 {
        assert!(read(&text[..cut]).is_none(), "cut at {cut}");
    }
    assert!(read("<html>Sign in</html>").is_none());
    assert!(read("BEGIN:VEVENT\nEND:VEVENT\n").is_none());
    assert!(read(&format!("{text}BEGIN:VCALENDAR\n")).is_none());

    let mut many: String = (0..30).map(|i| event(&format!("DTSTART:20261129T100000\nSUMMARY:E{}", 100 + i))).collect();
    let slot = read(&calendar(&many)).unwrap();
    assert_eq!(slot.get("events").unwrap().items().len(), MAX_LISTED);
    assert_eq!(slot.get("more").unwrap().as_int(), Some(10));
    assert_eq!(slot.get("incomplete"), Some(&Value::Bool(false)));
    many += &event("DTSTART:20261129T100000\nSUMMARY:F").repeat(400);
    assert_eq!(read(&calendar(&many)).unwrap().get("incomplete"), Some(&Value::Bool(true)));
    // Past events cost nothing.
    let old = event("DTSTART:20200101T100000\nSUMMARY:Old").repeat(5000);
    let slot = read(&calendar(&(old + &event("DTSTART:20261129T100000\nSUMMARY:New")))).unwrap();
    assert_eq!(slot.get("events").unwrap().items().len(), 1);
    assert_eq!(slot.get("incomplete"), Some(&Value::Bool(false)));
}

/// Damaged input must not panic, with overflow checks on.
#[test]
fn noise() {
    let text = calendar(&format!(
        "{MELBOURNE}{}{}",
        event(
            "UID:a\nDTSTART;TZID=Australia/Melbourne:20261127T100000\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;COUNT=40\n\
             EXDATE:20261127T100000\nSUMMARY:\"x\\\nDURATION:P1DT2H"
        ),
        event("UID:a\nRECURRENCE-ID:20261128T000000Z\nDTSTART;VALUE=DATE:20261128\nDTEND;VALUE=DATE:20261130")
    ));
    let pieces = [
        ":",
        ";",
        "=",
        "\"",
        "\n",
        "\n ",
        "BEGIN:VEVENT\n",
        "END:VEVENT\n",
        "9999",
        "00000101",
        "-",
        ",",
        "TZID=",
        "BEGIN:VTIMEZONE\n",
        "RRULE:FREQ=YEARLY;COUNT=100000\n",
        "99991231T235959",
        "DURATION:P10000000W10000000W\n",
    ];
    let mut seed = 1u32;
    let mut random = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed / 65536) as usize % n
    };
    for _ in 0..20000 {
        let mut changed = text.clone().into_bytes();
        for _ in 0..1 + random(8) {
            let at = random(changed.len());
            match random(4) {
                0 => {
                    let end = (at + 1 + random(30)).min(changed.len());
                    changed.drain(at..end);
                }
                1 => {
                    let piece = pieces[random(pieces.len())].bytes();
                    changed.splice(at..at, piece);
                }
                2 => changed[at] = random(256) as u8,
                _ => changed[at] = b'0' + random(10) as u8,
            }
            if changed.is_empty() {
                changed.push(b'x');
            }
        }
        read_in(&changed, window(), usize::MAX);
    }
}

/// The month and year views: which days are busy for a year, titles near today.
#[test]
fn busy_days_and_titles_for_the_views() {
    // Today is Saturday 28 November; `first` is 37 days before.
    let text = calendar(
        &[
            event("DTSTART:20261123T090000\nDTEND:20261123T100000\nSUMMARY:Last Monday"),
            event("DTSTART;VALUE=DATE:20261201\nDTEND;VALUE=DATE:20261203\nSUMMARY:Two days away"),
            event("DTSTART:20261202T080000\nDTEND:20261202T083000\nSUMMARY:A very long title that will be cut short"),
            event("DTSTART:20270615T120000\nDTEND:20270615T130000\nSUMMARY:Next June"),
            event("DTSTART:20261130T070000\nDTEND:20261130T073000\nRRULE:FREQ=WEEKLY;BYDAY=MO\nSUMMARY:Gym"),
        ]
        .concat(),
    );
    let slot = read(&text).unwrap();
    assert_eq!(field(&slot, "first"), "2026-10-22");
    let busy = field(&slot, "busy");
    assert_eq!(busy.len(), 37 + 366 + 1);
    let on = |date: &str| {
        let day = |d: &str| {
            let (y, m, dd) =
                (d[..4].parse::<i64>().unwrap(), d[5..7].parse::<i64>().unwrap(), d[8..].parse::<i64>().unwrap());
            opentabula_core::dates::days_from_civil(y, m, dd)
        };
        busy.as_bytes()[(day(date) - day("2026-10-22")) as usize] - b'0'
    };
    assert_eq!((on("2026-11-23"), on("2026-11-24")), (1, 0));
    // Two whole days, and on the second the 08:00 meeting too.
    assert_eq!((on("2026-12-01"), on("2026-12-02"), on("2026-12-03")), (1, 2, 0));
    assert_eq!(on("2027-06-15"), 1);
    // The weekly gym, all year, from its start.
    assert_eq!((on("2026-11-30"), on("2027-11-22"), on("2026-11-16")), (1, 1, 0));
    let days = slot.get("days").unwrap().items();
    let titles: Vec<(i64, &str, &str)> =
        days.iter().map(|d| (d.get("d").unwrap().as_int().unwrap(), field(d, "t"), field(d, "s"))).collect();
    assert!(titles.contains(&(32, "09:00", "Last Monday")), "{titles:?}");
    assert!(titles.contains(&(40, "", "Two days away")));
    assert!(titles.contains(&(41, "08:00", "A very long title that w")));
    // Titles stop six weeks ahead; June is only counted.
    assert!(!titles.iter().any(|t| t.2 == "Next June"));
    // The agenda is as before: from now, eight days.
    let listed: Vec<&str> = slot.get("events").unwrap().items().iter().map(|e| field(e, "title")).collect();
    assert_eq!(listed, ["Gym", "Two days away", "A very long title that will be cut short"]);
}
