//! Scene editor: `opentabula-emu edit SCENE.json` serves a page on 127.0.0.1 for
//! placing and resizing widgets on the 4 x 4 grid, with a preview drawn by the
//! emulator, and saves the scene file. It writes only that one file, and only
//! accepts widgets from the scene's `../widgets` folder.

use crate::code;
use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use opentabula_core::json::{from_json, to_json};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;

use opentabula_core::encoding::base64;
use opentabula_script::scene::{self, source_name, widget_name, Placed, SourceSpec};

use super::{draw_scene_sampled, respond, slots, Options};

const PAGE: &str = include_str!("editor.html");
/// The device page, whose header every page shares.
const INDEX: &str = include_str!("../../../firmware/web/index.html");
const BODY_LIMIT: usize = 64 * 1024;

struct Request {
    method: String,
    path: String,
    /// Whether there was an `X-Code` header.
    code: bool,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next()?.to_string();
    let mut length = 0usize;
    let mut code = false;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).ok()? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().ok()?;
            }
            code |= name.eq_ignore_ascii_case("x-code");
        }
    }
    if length > BODY_LIMIT {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request { method, path, code, body })
}

/// The widgets a scene may use: `*.lua` in `../widgets` next to the scene's
/// folder, by name, each with its source.
pub(crate) fn widgets(scene: &Path) -> Vec<(String, String)> {
    let dir = widgets_dir(scene);
    let mut found: Vec<(String, String)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().strip_suffix(".lua")?.to_string();
            widget_name(&format!("../widgets/{name}.lua"))?;
            let source = std::fs::read_to_string(entry.path()).ok()?;
            Some((name, source))
        })
        .collect();
    found.sort();
    found
}

fn widgets_dir(scene: &Path) -> PathBuf {
    scene.parent().unwrap_or(Path::new("")).join("../widgets")
}

/// The sources a scene may use: `*.lua` in `../sources`, by name, with their source.
fn sources(scene: &Path) -> Vec<(String, String)> {
    let dir = scene.parent().unwrap_or(Path::new("")).join("../sources");
    let mut found: Vec<(String, String)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().strip_suffix(".lua")?.to_string();
            source_name(&format!("../sources/{name}.lua"))?;
            Some((name, std::fs::read_to_string(entry.path()).ok()?))
        })
        .collect();
    found.sort();
    found
}

/// A widget's or source's manifest text: `NAME.json` beside its script, which is
/// `../widgets/NAME.lua` or `../sources/NAME.lua` from the scene's folder.
fn manifest_text(scene: &Path, script: &str) -> Option<String> {
    if widget_name(script).is_none() && source_name(script).is_none() {
        return None;
    }
    std::fs::read_to_string(scene.parent().unwrap_or(Path::new("")).join(script).with_extension("json")).ok()
}

/// Checks a scene sent by the page: inside the grid, no overlap, only widgets and
/// sources from their folders, at least the widgets' smallest size, settings that
/// fit the manifests, and inputs linked to data of the kind they accept. Returns
/// the sources and widgets as the scene file keeps them.
fn check_scene(
    scene_path: &Path,
    scene: &Value,
    known: &[String],
    known_sources: &[String],
) -> Result<(Vec<SourceSpec>, Vec<Placed>), String> {
    let placed = scene::parse(scene)?;
    for p in &placed {
        if !widget_name(&p.script).is_some_and(|n| known.iter().any(|k| k == n)) {
            return Err(format!("{} is not in the widgets folder", p.script));
        }
    }
    let sources = scene::parse_sources(scene)?;
    for s in &sources {
        if !source_name(&s.script).is_some_and(|n| known_sources.iter().any(|k| k == n)) {
            return Err(format!("{} is not in the sources folder", s.script));
        }
    }
    scene::validate_scene(&sources, &placed, &|script| manifest_text(scene_path, script))
}

fn parse_body(body: &[u8]) -> Result<Value, String> {
    std::str::from_utf8(body).ok().and_then(from_json).ok_or_else(|| "not JSON".to_string())
}

pub fn edit(options: &Options) -> Result<bool, String> {
    let scene_path = options.layout.clone();
    if scene_path.extension().is_none_or(|e| e != "json") {
        return Err("edit needs a scene file ending in .json".into());
    }
    if !widgets_dir(&scene_path).is_dir() {
        return Err(format!("no widgets folder at {}", widgets_dir(&scene_path).display()));
    }
    let base = scene_path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let listener = TcpListener::bind(("127.0.0.1", options.port)).map_err(|e| e.to_string())?;
    println!("editing {} at http://127.0.0.1:{}/ (Ctrl+C stops)", scene_path.display(), options.port);
    println!("package editor at http://127.0.0.1:{}/code", options.port);
    let folders = code::Folders::new(Some(base.join("..")), &options.lib);
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let Some(request) = read_request(&stream) else {
            respond(&mut stream, "400 Bad Request", "text/plain", b"bad request");
            continue;
        };
        if let Some(answer) = code::handle(options, &folders, &request.method, &request.path, &request.body, request.code)
        {
            respond(&mut stream, answer.status, answer.content_type, &answer.body);
            continue;
        }
        let known: Vec<(String, String)> = widgets(&scene_path);
        let names: Vec<String> = known.iter().map(|(n, _)| n.clone()).collect();
        let known_sources = sources(&scene_path);
        let source_names: Vec<String> = known_sources.iter().map(|(n, _)| n.clone()).collect();
        let scene_path = &scene_path;
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/" | "/editor") => {
                let html = opentabula_core::webapi::with_header(PAGE, INDEX, "/editor");
                respond(&mut stream, "200 OK", "text/html; charset=utf-8", html.as_bytes())
            }
            ("GET", "/widgets.json") => {
                let list = known
                    .iter()
                    .map(|(name, source)| {
                        let manifest = manifest_text(scene_path, &format!("../widgets/{name}.lua"));
                        scene::widget_info(name, source, manifest.as_deref())
                    })
                    .collect::<Vec<_>>();
                let mut out = Value::map();
                let source_list = known_sources
                    .iter()
                    .map(|(name, source)| {
                        let manifest = manifest_text(scene_path, &format!("../sources/{name}.lua"));
                        scene::source_info(name, source, manifest.as_deref())
                    })
                    .collect::<Vec<_>>();
                let builtin = scene::BUILTIN_SLOTS
                    .iter()
                    .map(|(id, kind)| {
                        let mut item = Value::map();
                        item.set("id", *id).set("kind", *kind);
                        item
                    })
                    .collect::<Vec<_>>();
                out.set("widgets", Value::List(list))
                    .set("sources", Value::List(source_list))
                    .set("builtin", Value::List(builtin))
                    .set("scene", scene_path.display().to_string());
                respond(&mut stream, "200 OK", "application/json", to_json(&out).as_bytes());
            }
            ("GET", "/screens.json") => {
                respond(&mut stream, "200 OK", "application/json", include_str!("../../../layouts/screens.json").as_bytes())
            }
            ("GET", "/scene.json") => match std::fs::read_to_string(scene_path) {
                Ok(text) => respond(&mut stream, "200 OK", "application/json", text.as_bytes()),
                Err(_) => respond(&mut stream, "200 OK", "application/json", b"{\"widgets\": []}"),
            },
            ("POST", "/preview") => {
                let result = parse_body(&request.body).and_then(|scene| {
                    check_scene(scene_path, &scene, &names, &source_names)?;
                    let slots = slots(options)?;
                    draw_scene_sampled(&scene, &base, options, &slots)
                });
                match result {
                    Ok((frame, outcome, sampled)) => {
                        let mut out = Value::map();
                        let status = if outcome.ok {
                            format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
                        } else {
                            outcome.error.trim_end().to_string()
                        };
                        out.set("image", format!("data:image/png;base64,{}", base64(&encode_png(&frame))))
                            .set("ok", outcome.ok)
                            .set("status", status)
                            .set("clock", outcome.read.iter().any(|n| n == opentabula_script::CLOCK))
                            .set("sampled", sampled);
                        respond(&mut stream, "200 OK", "application/json", to_json(&out).as_bytes());
                    }
                    Err(e) => respond(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
                }
            }
            // The device's path, and the one earlier pages used.
            ("POST", "/settings/scene") | ("POST", "/save") => {
                let result = parse_body(&request.body)
                    .and_then(|scene| check_scene(scene_path, &scene, &names, &source_names))
                    .and_then(|(sources, placed)| {
                        std::fs::write(scene_path, scene::format_scene(&sources, &placed))
                            .map_err(|e| format!("{}: {e}", scene_path.display()))
                    });
                match result {
                    Ok(()) => respond(&mut stream, "200 OK", "text/plain", b"saved"),
                    Err(e) => respond(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
                }
            }
            _ => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(text: &str) -> Value {
        from_json(text).unwrap()
    }

    fn example_scene() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/scenes/example.json"))
    }

    /// What the device lists as still to do agrees with what each ready-made screen says it needs.
    #[test]
    fn the_todo_of_each_ready_made_screen_is_what_it_says_it_needs() {
        let layouts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../layouts");
        let manifests = |script: &str| std::fs::read_to_string(layouts.join("scenes").join(script).with_extension("json")).ok();
        let list = from_json(include_str!("../../../layouts/screens.json")).unwrap();
        for screen in list.items() {
            let id = screen.get("id").and_then(Value::as_str).unwrap();
            let scene = screen.get("scene").unwrap();
            let (sources, placed) = (scene::parse_sources(scene).unwrap(), scene::parse(scene).unwrap());
            let todo = |given| {
                let list = scene::todo(&sources, &placed, &Value::Nil, given, &manifests);
                list.iter().map(|t| t.get("what").and_then(Value::as_str).unwrap().to_string()).collect::<Vec<_>>()
            };
            let needs: Vec<_> = screen.get("needs").unwrap().items().iter().filter_map(Value::as_str).collect();
            let mut expected = vec!["wifi"];
            expected.extend(needs.iter().filter(|n| ["location", "calendar"].contains(n)));
            expected.extend(needs.iter().filter(|n| ["feed", "home assistant", "ntfy"].contains(n)).map(|_| "setting"));
            expected.extend(needs.iter().filter(|n| ["bin days", "fire district"].contains(n)).map(|_| "choice"));
            assert_eq!(todo(scene::Given::default()), expected, "{id}");
            let left = todo(scene::Given { wifi: true, location: true, calendar: true });
            assert!(left.iter().all(|what| what == "setting" || what == "choice"), "{id}: {left:?}");
        }
        let secrets = from_json(r#"[{"id":"a","key":"token","label":"Token","token":true,"set":false},
            {"id":"b","key":"url","label":"Address","token":false,"set":true}]"#).unwrap();
        let given = scene::Given { wifi: true, location: true, calendar: true };
        let left = scene::todo(&[], &[], &secrets, given, &manifests);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].get("id").and_then(Value::as_str), Some("a"));
    }

    #[test]
    fn checks_scenes() {
        let known = vec!["clock".to_string(), "days".to_string()];
        let ok = scene(
            r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[2,1]},
                {"script":"../widgets/days.lua","at":[0,1],"size":[4,3]}]}"#,
        );
        let (sources, placed) = check_scene(example_scene(), &ok, &known, &[]).unwrap();
        assert!(sources.is_empty());
        assert_eq!(
            placed[1],
            Placed {
                script: "../widgets/days.lua".into(),
                at: (0, 5),
                size: (20, 15),
                settings: Value::map(),
                inputs: Vec::new(),
                border: String::new()
            }
        );
        assert_eq!(
            scene::format(&placed),
            "{\n  \"grid\": [40, 24],\n  \"widgets\": [\n    { \"script\": \"../widgets/clock.lua\", \"at\": [0, 0], \"size\": [10, 5] },\n    \
             { \"script\": \"../widgets/days.lua\", \"at\": [0, 5], \"size\": [20, 15] }\n  ]\n}\n"
        );
        assert_eq!(scene::format(&[]), "{\n  \"grid\": [40, 24],\n  \"widgets\": []\n}\n");
        for (bad, why) in [
            (r#"{"widgets":[{"script":"../widgets/clock.lua","at":[3,0],"size":[2,1]}]}"#, "outside"),
            (r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[0,1]}]}"#, "outside"),
            (
                r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[2,2]},
                    {"script":"../widgets/days.lua","at":[1,1],"size":[1,1]}]}"#,
                "overlaps",
            ),
            (r#"{"widgets":[{"script":"../../etc/passwd","at":[0,0],"size":[1,1]}]}"#, "not in the widgets folder"),
            (
                r#"{"widgets":[{"script":"../widgets/missing.lua","at":[0,0],"size":[1,1]}]}"#,
                "not in the widgets folder",
            ),
            (r#"{"widgets":[{"script":"../widgets/clock.lua","at":[-1,0],"size":[1,1]}]}"#, "\"at\""),
            (r#"{"nothing":1}"#, "no \"widgets\""),
        ] {
            let err = check_scene(example_scene(), &scene(bad), &known, &[]).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
    }

    /// The value with the keys of each map in order, to compare what they say.
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Map(entries) => {
                let mut entries: Vec<_> = entries.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                Value::Map(entries)
            }
            Value::List(items) => Value::List(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }

    /// A scene that counts blocks, in cells, as `inCells` of the device page does it.
    fn in_cells(scene: &Value) -> Value {
        if scene.get("grid").is_some() {
            return scene.clone();
        }
        let scaled = |v: &Value| Value::List(v.items().iter().map(|n| Value::Int(n.as_int().unwrap() * 5)).collect());
        let widgets: Vec<Value> = scene
            .get("widgets")
            .unwrap()
            .items()
            .iter()
            .map(|w| {
                let mut w = w.clone();
                let (at, size) = (scaled(w.get("at").unwrap()), scaled(w.get("size").unwrap()));
                w.set("at", at).set("size", size);
                w
            })
            .collect();
        let mut out = scene.clone();
        out.set("grid", vec![Value::Int(40), Value::Int(24)]).set("widgets", widgets);
        out
    }

    /// Every ready-made screen the device offers passes the scene checks and draws, with the
    /// sample data. The news screen takes its feed address from the owner. The pictures in
    /// the README and on the website are these drawings: `OT_WRITE_SCREENS=1 cargo test ready`
    /// writes them again after a change.
    #[test]
    fn ready_made_screens_draw() {
        let scene_path = example_scene();
        let layouts = scene_path.parent().unwrap().parent().unwrap();
        let list = from_json(&std::fs::read_to_string(layouts.join("screens.json")).unwrap()).unwrap();
        let widget_names: Vec<String> = widgets(scene_path).into_iter().map(|(n, _)| n).collect();
        let source_names: Vec<String> = sources(scene_path).into_iter().map(|(n, _)| n).collect();
        let mut options = crate::parse_args(&["unused".to_string()]).unwrap();
        let root = layouts.parent().unwrap();
        options.data_dir = Some(root.join("tests/fixtures/data"));
        let slots = crate::slots(&options).unwrap();
        let mut ids = Vec::new();
        for screen in list.items() {
            let id = screen.get("id").and_then(Value::as_str).unwrap();
            for key in ["name", "about"] {
                assert!(screen.get(key).and_then(Value::as_str).is_some_and(|t| !t.is_empty()), "{id}: {key}");
            }
            let needs = screen.get("needs").unwrap().items();
            let value = screen.get("scene").unwrap();
            check_scene(scene_path, value, &widget_names, &source_names).unwrap_or_else(|e| panic!("{id}: {e}"));
            // The page puts the feed address into the source "news".
            if needs.iter().any(|n| n.as_str() == Some("feed")) {
                let source = &value.get("sources").unwrap().items()[0];
                assert_eq!(source.get("id").and_then(Value::as_str), Some("news"), "{id}");
            }
            let base = scene_path.parent().unwrap();
            // No widgets means the full-screen layout.
            let (frame, outcome) = if value.get("widgets").unwrap().items().is_empty() {
                options.layout = root.join("firmware/scripts/weather.lua");
                crate::draw(&options, &slots).unwrap()
            } else {
                crate::draw_scene_value(value, base, &options, &slots).unwrap()
            };
            assert!(outcome.ok, "{id}: {}", outcome.error);
            let picture = root.join(format!("docs/screens/{id}.png"));
            if std::env::var_os("OT_WRITE_SCREENS").is_some() {
                std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
                std::fs::write(&picture, encode_png(&frame)).unwrap();
            }
            assert!(
                std::fs::read(&picture).is_ok_and(|saved| saved == encode_png(&frame)),
                "{} is out of date: OT_WRITE_SCREENS=1 cargo test ready",
                picture.display()
            );
            // The Screens page tells a saved ready-made screen from a changed copy by this.
            let (specs, placed) = (scene::parse_sources(value).unwrap(), scene::parse(value).unwrap());
            let saved = from_json(&scene::format_scene(&specs, &placed)).unwrap();
            assert_eq!(sorted(&saved), sorted(&in_cells(value)), "{id}: reads back changed");
            if id == "indoors" {
                let default = std::fs::read_to_string(layouts.join("scenes/indoors.json")).unwrap();
                assert_eq!(sorted(&in_cells(&from_json(&default).unwrap())), sorted(&in_cells(value)), "the default scene");
            }
            ids.push(id.to_string());
        }
        assert_eq!(ids.first().map(String::as_str), Some("indoors"), "the default, for someone unsure, comes first");
    }

    #[test]
    fn describes_widgets() {
        assert_eq!(
            scene::about("-- Outlook widget: the coming days' low to high temperatures, with the chance of\n-- rain under them. In a box one row high, a sparkline.\nlocal x = 1"),
            "Outlook widget: the coming days' low to high temperatures, with the chance of rain under them."
        );
        assert_eq!(scene::about("local x = 1"), "");
        assert!(scene::about(&format!("-- {}", "word ".repeat(60))).ends_with('\u{2026}'));
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn finds_the_repository_widgets() {
        let scene = example_scene();
        let names: Vec<String> = widgets(scene).into_iter().map(|(n, _)| n).collect();
        assert!(names.iter().any(|n| n == "clock") && names.iter().any(|n| n == "hourly"), "{names:?}");
        let preview = scene.with_file_name("../preview/inventory.json");
        let files = [scene.with_file_name("example.json"), scene.with_file_name("home.json"), preview];
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let sources: Vec<String> = sources(scene).into_iter().map(|(n, _)| n).collect();
            let checked = check_scene(scene, &from_json(&text).unwrap(), &names, &sources);
            assert!(checked.is_ok(), "{}: {checked:?}", file.display());
        }
    }
}
