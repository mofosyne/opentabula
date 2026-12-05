//! Writing a package in the browser, against the device or the emulator (the `/code` page,
//! docs/app-contract.md, "Writing a package on the device"): a draft is the text of a
//! package's files. It is built into the same stored ZIP the package store keeps, previewed
//! with made-up private data, and installed like any package. Widgets only: a draft with a
//! source, which could use the network, is refused.

use opentabula_core::encoding::base64;
use opentabula_core::ical::{CalendarReader, CalendarWindow};
use opentabula_core::json::{from_json, to_json};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;
use opentabula_core::{dates, zip};

use crate::package::{self, Package, PackageKind};
use crate::scene::{self, Placed, BUILTIN_SLOTS};
use crate::{manifest::Manifest, Context, Limits};

/// The most text a draft's files hold together.
pub const MAX_TEXT: usize = 32 * 1024;
const MAX_FILES: usize = 8;
/// The largest request body that carries a draft (its text, escaped as JSON, and a
/// preview's sample data).
pub const MAX_BODY: usize = 64 * 1024;

fn entries<'a>(value: &'a Value, what: &str) -> Result<&'a [(String, Value)], String> {
    match value {
        Value::Map(entries) => Ok(entries),
        _ => Err(format!("{what} is an object")),
    }
}

fn request(body: &str) -> Result<Value, String> {
    from_json(body).ok_or_else(|| "not JSON".to_string())
}

/// Builds the package of a request `{"files": {NAME: TEXT, ...}}`: the archive and what it
/// reads back as.
pub fn build(body: &str) -> Result<(Vec<u8>, Package), String> {
    build_value(&request(body)?)
}

fn build_value(request: &Value) -> Result<(Vec<u8>, Package), String> {
    let files = entries(request.get("files").ok_or("there are no \"files\"")?, "\"files\"")?;
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(format!("a package written here has 1 to {MAX_FILES} files"));
    }
    let mut list: Vec<(&str, &[u8])> = Vec::new();
    let mut total = 0;
    for (name, text) in files {
        let text = text.as_str().ok_or_else(|| format!("{name}: its text is a string"))?;
        total += text.len();
        if list.iter().any(|(n, _)| n == name) {
            return Err(format!("{name} is there twice"));
        }
        list.push((name.as_str(), text.as_bytes()));
    }
    if total > MAX_TEXT {
        return Err(format!("the files are over {} KB together", MAX_TEXT / 1024));
    }
    // The same files give the same bytes, whatever order they came in.
    list.sort_by_key(|(name, _)| (*name != "manifest.json", *name));
    let bytes = zip::write(&list)?;
    let package = package::parse(&bytes)?;
    writable(&package)?;
    Ok((bytes, package))
}

/// Whether a package is of the sort the editor writes and opens.
pub fn writable(package: &Package) -> Result<(), String> {
    if package.kind != PackageKind::Widget || package.widget.is_none() {
        return Err("only widget packages can be written here".into());
    }
    if package.source.is_some() {
        return Err("sources, which use the network, cannot be written here yet: leave out \"source\"".into());
    }
    Ok(())
}

/// Days since 1970 as an iCalendar date.
fn ics_date(day: i64) -> String {
    let c = dates::civil_from_days(day);
    format!("{:04}{:02}{:02}", c.year, c.month, c.day)
}

/// A made-up calendar around today, in the shape of the `cal` slot. A preview never draws
/// the real one. `None` without a clock.
fn sample_calendar(context: &Context) -> Option<Value> {
    if context.local_time == 0 {
        return None;
    }
    let today = context.local_time.div_euclid(86_400);
    let (d0, d1, d2, d3) = (ics_date(today), ics_date(today + 1), ics_date(today + 2), ics_date(today + 3));
    let event = |uid: u32, when: String, title: &str| {
        format!("BEGIN:VEVENT\r\nUID:sample-{uid}\r\n{when}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\n")
    };
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    text += &event(1, format!("DTSTART:{d0}T093000\r\nDTEND:{d0}T100000"), "Sample: team catch-up");
    text += &event(2, format!("DTSTART:{d0}T233000\r\nDTEND:{d0}T235900"), "Sample: late call");
    text += &event(3, format!("DTSTART;VALUE=DATE:{d1}\r\nDTEND;VALUE=DATE:{d2}"), "Sample: bins out");
    text += &event(4, format!("DTSTART:{d2}T123000\r\nDTEND:{d2}T133000\r\nLOCATION:Cafe"), "Sample: lunch");
    text += &event(5, format!("DTSTART:{d3}T180000\r\nDTEND:{d3}T200000"), "Sample: a much longer event title");
    text += "END:VCALENDAR\r\n";
    let window = CalendarWindow {
        now_utc: context.local_time - context.utc_offset,
        utc_offset: context.utc_offset,
        zone: context.zone.as_str().to_string(),
        days: 8,
    };
    let mut reader = CalendarReader::new(window);
    reader.feed(text.as_bytes());
    let mut calendar = reader.finish()?;
    calendar.set("updated", "09:00").set("stale", false);
    Some(calendar)
}

/// The slots a preview draws with: the host's, with its calendar replaced by the made-up one.
fn preview_slots(slots: &Value, context: &Context) -> Value {
    let mut out = match slots {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| k != "cal").cloned().collect()),
        _ => Value::map(),
    };
    if let Some(calendar) = sample_calendar(context) {
        out.set("cal", calendar);
    }
    out
}

fn size_of(request: &Value, manifest: &Manifest) -> Result<(usize, usize), String> {
    let Some(size) = request.get("size") else { return Ok(manifest.min_size) };
    let pair: Vec<i64> = size.items().iter().filter_map(Value::as_int).collect();
    match pair[..] {
        [c, r] if (1..=4).contains(&c) && (1..=4).contains(&r) => {
            let (c, r) = (c as usize, r as usize);
            if c < manifest.min_size.0 || r < manifest.min_size.1 {
                let (c0, r0) = manifest.min_size;
                return Err(format!("the widget says it needs at least {c0} x {r0} cells"));
            }
            Ok((c, r))
        }
        _ => Err("\"size\" is [columns, rows], each 1 to 4".into()),
    }
}

/// Draws a draft's widget: `{"files": ..., "size": [c, r], "settings": {...}, "data": {INPUT:
/// DATA SET}}`, the last three optional. `slots` are the host's; the calendar among them is
/// never drawn. Sample data for an input comes from `data`, else the built-in slot of the
/// kind it accepts. `installed` and `builtin_library` give `require` what the draft would
/// get once installed. The reply is `{image, ok, status, box, id, version, permissions,
/// hash}`; `image` is the whole 800 x 480 frame with the widget top left, `box` its size in
/// pixels.
pub fn preview(
    body: &str,
    slots: &Value,
    context: Context,
    installed: &[Package],
    builtin_library: &dyn Fn(&str) -> Option<String>,
) -> Result<Value, String> {
    let request = request(body)?;
    let (_, package) = build_value(&request)?;
    let part = package.widget.as_ref().ok_or("there is no widget")?;
    let size = size_of(&request, &part.manifest)?;
    let settings = request.get("settings").cloned().unwrap_or_else(Value::map);
    entries(&settings, "\"settings\"")?;
    let samples = request.get("data").cloned().unwrap_or_else(Value::map);
    entries(&samples, "\"data\"")?;

    let mut slots = preview_slots(slots, &context);
    let public = slots.clone();
    for input in &part.manifest.inputs {
        let set = samples.get(&input.name).cloned().unwrap_or_else(|| {
            let built_in = BUILTIN_SLOTS.iter().find(|(_, kind)| *kind == input.accepts);
            built_in.and_then(|(id, _)| public.get(id).cloned()).unwrap_or(Value::Nil)
        });
        slots.set(&input.name, set);
    }

    let placed = Placed {
        script: scene::package_script_name(&package.id, scene::PackagePart::Widget),
        at: (0, 0),
        size,
        settings,
        inputs: Vec::new(),
    };
    let source = |_: &str| Some(part.lua.clone());
    let manifests = |_: &str| Some(part.manifest_text.clone());
    let library = |_: &str, name: &str| {
        builtin_library(name).or_else(|| package::library_for(&package, installed, name).map(String::from))
    };
    let mut frame = vec![0xFF; opentabula_core::canvas::FRAME_BYTES];
    let outcome = scene::draw(
        std::slice::from_ref(&placed),
        &mut frame,
        &slots,
        &Value::map(),
        context,
        Limits::default(),
        &source,
        &manifests,
        Some(&library),
    );
    let mut status = if outcome.ok {
        format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
    } else {
        outcome.error.trim_end().to_string()
    };
    if !outcome.log.is_empty() {
        status.push('\n');
        status.push_str(outcome.log.trim_end());
    }
    let mut out = Value::map();
    out.set("image", format!("data:image/png;base64,{}", base64(&encode_png(&frame))))
        .set("ok", outcome.ok)
        .set("status", status)
        .set("box", vec![Value::from((size.0 * scene::CELL_W) as i64), Value::from((size.1 * scene::CELL_H) as i64)])
        .set("id", package.id.as_str())
        .set("version", package.version.as_str())
        .set("permissions", package.permissions().into_iter().map(Value::from).collect::<Vec<_>>())
        .set("hash", package.hash.as_str());
    Ok(out)
}

/// What `/code/open` was asked for.
#[derive(Debug, PartialEq)]
pub enum Open {
    /// `{}`: the names that can be opened.
    List,
    /// `{"widget": NAME}`: a copy of a built-in widget, as a new package.
    Widget(String),
    /// `{"package": ID}`: an installed package.
    Package(String),
}

pub fn open_request(body: &str) -> Result<Open, String> {
    let request = request(body)?;
    let name = |key: &str| request.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(match (name("widget"), name("package")) {
        (Some(widget), None) => Open::Widget(widget),
        (None, Some(package)) => Open::Package(package),
        (None, None) => Open::List,
        _ => return Err("ask for a \"widget\" or a \"package\", not both".into()),
    })
}

/// The reply to [`Open::List`]: `{widgets: [NAME], packages: [ID]}`.
pub fn list_reply<'a>(widgets: impl Iterator<Item = &'a str>, packages: impl Iterator<Item = &'a str>) -> Value {
    let names = |it: &mut dyn Iterator<Item = &'a str>| it.map(Value::from).collect::<Vec<_>>();
    let (mut widgets, mut packages) = (widgets, packages);
    let mut out = Value::map();
    out.set("widgets", names(&mut widgets)).set("packages", names(&mut packages));
    out
}

fn files_reply(files: Vec<(String, Value)>) -> Value {
    let mut out = Value::map();
    out.set("files", Value::Map(files));
    out
}

/// An installed package as a draft: `{files: {NAME: TEXT}}`.
pub fn open_package(package: &Package) -> Result<Value, String> {
    writable(package)?;
    let mut files = Vec::new();
    for (name, bytes) in &package.files {
        let text = std::str::from_utf8(bytes).map_err(|_| format!("{name} is not text: it cannot be edited here"))?;
        files.push((name.clone(), Value::from(text)));
    }
    Ok(files_reply(files))
}

/// A built-in widget copied into a new package `my-NAME`, from its Lua and manifest.
pub fn copy_widget(name: &str, lua: &str, manifest: Option<&str>) -> Result<Value, String> {
    let parsed = Manifest::parse(manifest.unwrap_or("{}")).map_err(|e| format!("{name}: {e}"))?;
    let source = manifest.and_then(from_json).unwrap_or_else(Value::map);
    let id: String = format!("my-{}", name.replace('_', "-")).chars().take(32).collect();
    let list = |items: &[&str]| items.iter().map(|&i| Value::from(i)).collect::<Vec<_>>();
    let min = vec![Value::from(parsed.min_size.0 as i64), Value::from(parsed.min_size.1 as i64)];
    let mut widget = Value::map();
    widget
        .set("entry", "draw.lua")
        .set("sizes", vec![Value::from(min)])
        .set("requires", list(&["core/1", "draw/1", "slots/1"]))
        .set("modules", list(&["time/1", "text/1", "json/1", "qr/1", "xml/1"]));
    for key in ["inputs", "settings"] {
        if let Some(value) = source.get(key) {
            widget.set(key, value.clone());
        }
    }
    let mut top = Value::map();
    top.set("kind", "widget")
        .set("id", id.trim_end_matches('-'))
        .set("name", format!("My {name}"))
        .set("version", "1.0.0")
        .set("widget", widget);
    Ok(files_reply(vec![
        ("manifest.json".to_string(), Value::from(to_json(&top))),
        ("draw.lua".to_string(), Value::from(lua)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{"kind":"widget","id":"mine","name":"Mine","version":"1.0.0",
        "widget":{"entry":"draw.lua","sizes":[[2,1]],"requires":["core/1","draw/1","slots/1"],
        "inputs":[{"name":"agenda","label":"Agenda","accepts":"calendar/1"}]}}"#;

    fn draft(manifest: &str, lua: &str) -> String {
        let mut files = Value::map();
        files.set("draw.lua", lua).set("manifest.json", manifest);
        let mut request = Value::map();
        request.set("files", files);
        to_json(&request)
    }

    fn context() -> Context {
        // 2026-12-05 12:00, local.
        Context { local_time: 1_796_472_000, utc_offset: 36_000, ..Default::default() }
    }

    fn slots_with_a_real_calendar() -> Value {
        from_json(r#"{"cal":{"events":[{"title":"REAL SECRET"}]},"weather":{"temp":20}}"#).unwrap()
    }

    #[test]
    fn builds_the_same_bytes_whatever_the_order() {
        let (bytes, package) = build(&draft(MANIFEST, "function render() end")).unwrap();
        assert_eq!(package.id, "mine");
        let mut files = Value::map();
        files.set("manifest.json", MANIFEST).set("draw.lua", "function render() end");
        let mut request = Value::map();
        request.set("files", files);
        assert_eq!(build(&to_json(&request)).unwrap().0, bytes);
    }

    #[test]
    fn refuses_sources_libraries_and_oversize() {
        let source = MANIFEST.replace(
            r#""widget":{"#,
            r#""source":{"entry":"draw.lua","provides":"a/1","requires":["data/1"]},"widget":{"#,
        );
        assert!(build(&draft(&source, "function render() end")).unwrap_err().contains("sources"));
        let library = r#"{"kind":"library","id":"l","name":"L","version":"1.0.0","entry":"draw.lua"}"#;
        assert!(build(&draft(library, "return {}")).unwrap_err().contains("only widget"));
        let long = "-".repeat(MAX_TEXT);
        assert!(build(&draft(MANIFEST, &long)).unwrap_err().contains("KB together"));
        assert!(build("{}").unwrap_err().contains("files"));
        assert!(build("nope").unwrap_err().contains("JSON"));
    }

    #[test]
    fn a_preview_never_sees_the_real_calendar() {
        // Whatever name it reads the calendar by, the widget gets the made-up one.
        let lua = r#"function render()
            for _, name in ipairs({ "cal", "agenda" }) do
              for _, e in ipairs(slot(name).events) do print(name .. " " .. e.title) end
            end
            print("temp " .. slot("weather").temp)
          end"#;
        let reply = preview(&draft(MANIFEST, lua), &slots_with_a_real_calendar(), context(), &[], &|_| None).unwrap();
        let status = reply.get("status").and_then(Value::as_str).unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{status}");
        assert!(!status.contains("REAL SECRET"), "{status}");
        assert!(status.contains("cal Sample: ") && status.contains("agenda Sample: "), "{status}");
        assert!(status.contains("temp 20"), "{status}");
        // Without a clock there is no calendar at all, not the real one.
        let none = r#"function render() assert(slot("cal") == nil and slot("agenda") == nil) end"#;
        let reply =
            preview(&draft(MANIFEST, none), &slots_with_a_real_calendar(), Context::default(), &[], &|_| None).unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{:?}", reply.get("status"));
    }

    #[test]
    fn a_preview_shows_errors_takes_sample_data_and_checks_the_size() {
        let reply = preview(&draft(MANIFEST, "function render() nope() end"), &Value::map(), context(), &[], &|_| None);
        let reply = reply.unwrap();
        assert_eq!(reply.get("ok"), Some(&Value::Bool(false)));
        assert!(reply.get("status").and_then(Value::as_str).unwrap().contains("nope"));
        let mut request = from_json(&draft(MANIFEST, r#"function render() print(slot("agenda").word) end"#)).unwrap();
        request.set("data", from_json(r#"{"agenda":{"word":"mine"}}"#).unwrap());
        request.set("size", from_json("[4,2]").unwrap());
        let reply = preview(&to_json(&request), &Value::map(), context(), &[], &|_| None).unwrap();
        assert!(reply.get("status").and_then(Value::as_str).unwrap().contains("mine"));
        assert_eq!(reply.get("box"), Some(&from_json("[800,240]").unwrap()));
        request.set("size", from_json("[1,1]").unwrap());
        assert!(preview(&to_json(&request), &Value::map(), context(), &[], &|_| None)
            .unwrap_err()
            .contains("at least"));
    }

    #[test]
    fn a_copy_of_a_widget_builds_and_opens_again() {
        let manifest = r#"{"min_size":[2,1],"settings":[{"key":"on","label":"On","type":"bool","default":true}]}"#;
        let copy = copy_widget("clock", "function render() end", Some(manifest)).unwrap();
        let (_, package) = build(&to_json(&copy)).unwrap();
        assert_eq!((package.id.as_str(), package.name.as_str()), ("my-clock", "My clock"));
        assert_eq!(package.widget.as_ref().unwrap().manifest.min_size, (2, 1));
        let opened = open_package(&package).unwrap();
        assert_eq!(build(&to_json(&opened)).unwrap().1.hash, package.hash);
        assert_eq!(open_request("{}").unwrap(), Open::List);
        assert_eq!(open_request(r#"{"package":"a"}"#).unwrap(), Open::Package("a".into()));
    }
}
