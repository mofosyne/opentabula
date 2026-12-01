//! Scene editor: `opentabula-emu edit SCENE.json` serves a page on 127.0.0.1 for
//! placing and resizing widgets on the 4 x 4 grid, with a preview drawn by the
//! emulator, and saves the scene file. It writes only that one file, and only
//! accepts widgets from the scene's `../widgets` folder.

use std::io::{BufRead, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use opentabula_core::json::{from_json, to_json};
use opentabula_core::png::encode_png;
use opentabula_core::slots::Value;

use opentabula_core::encoding::base64;
use opentabula_script::scene::{self, widget_name, Placed};

use super::{draw_scene_value, respond, slots, Options};

const PAGE: &str = include_str!("editor.html");
const BODY_LIMIT: usize = 64 * 1024;

struct Request {
    method: String,
    path: String,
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
        }
    }
    if length > BODY_LIMIT {
        return None;
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request { method, path, body })
}

/// The widgets a scene may use: `*.lua` in `../widgets` next to the scene's
/// folder, by name, each with its source.
fn widgets(scene: &Path) -> Vec<(String, String)> {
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

/// A widget's manifest text, `../widgets/NAME.json` next to the scene's folder.
fn manifest_text(scene: &Path, script: &str) -> Option<String> {
    let name = widget_name(script)?;
    std::fs::read_to_string(widgets_dir(scene).join(format!("{name}.json"))).ok()
}

/// Checks a scene sent by the page: inside the grid, no overlap, only widgets
/// from the widgets folder, at least their smallest size, and settings that fit
/// their manifests. Returns the widgets as the scene file keeps them.
fn check_scene(scene_path: &Path, scene: &Value, known: &[String]) -> Result<Vec<Placed>, String> {
    let placed = scene::parse(scene)?;
    for p in &placed {
        if !widget_name(&p.script).is_some_and(|n| known.iter().any(|k| k == n)) {
            return Err(format!("{} is not in the widgets folder", p.script));
        }
    }
    scene::validate(&placed, &|script| manifest_text(scene_path, script))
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
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let Some(request) = read_request(&stream) else {
            respond(&mut stream, "400 Bad Request", "text/plain", b"bad request");
            continue;
        };
        let known: Vec<(String, String)> = widgets(&scene_path);
        let names: Vec<String> = known.iter().map(|(n, _)| n.clone()).collect();
        let scene_path = &scene_path;
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/") => respond(&mut stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            ("GET", "/widgets.json") => {
                let list = known
                    .iter()
                    .map(|(name, source)| {
                        let manifest = manifest_text(scene_path, &format!("../widgets/{name}.lua"));
                        scene::widget_info(name, source, manifest.as_deref())
                    })
                    .collect::<Vec<_>>();
                let mut out = Value::map();
                out.set("widgets", Value::List(list)).set("scene", scene_path.display().to_string());
                respond(&mut stream, "200 OK", "application/json", to_json(&out).as_bytes());
            }
            ("GET", "/scene.json") => match std::fs::read_to_string(scene_path) {
                Ok(text) => respond(&mut stream, "200 OK", "application/json", text.as_bytes()),
                Err(_) => respond(&mut stream, "200 OK", "application/json", b"{\"widgets\": []}"),
            },
            ("POST", "/preview") => {
                let result = parse_body(&request.body).and_then(|scene| {
                    check_scene(scene_path, &scene, &names)?;
                    let slots = slots(options)?;
                    draw_scene_value(&scene, &base, options, &slots)
                });
                match result {
                    Ok((frame, outcome)) => {
                        let mut out = Value::map();
                        let status = if outcome.ok {
                            format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
                        } else {
                            outcome.error.trim_end().to_string()
                        };
                        out.set("image", format!("data:image/png;base64,{}", base64(&encode_png(&frame))))
                            .set("ok", outcome.ok)
                            .set("status", status);
                        respond(&mut stream, "200 OK", "application/json", to_json(&out).as_bytes());
                    }
                    Err(e) => respond(&mut stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
                }
            }
            // The device's path, and the one earlier pages used.
            ("POST", "/settings/scene") | ("POST", "/save") => {
                let result = parse_body(&request.body)
                    .and_then(|scene| check_scene(scene_path, &scene, &names))
                    .and_then(|placed| {
                        std::fs::write(scene_path, scene::format(&placed))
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

    #[test]
    fn checks_scenes() {
        let known = vec!["clock".to_string(), "days".to_string()];
        let ok = scene(
            r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[2,1]},
                {"script":"../widgets/days.lua","at":[0,1],"size":[4,3]}]}"#,
        );
        let placed = check_scene(example_scene(), &ok, &known).unwrap();
        assert_eq!(
            placed[1],
            Placed { script: "../widgets/days.lua".into(), at: (0, 1), size: (4, 3), settings: Value::map() }
        );
        assert_eq!(
            scene::format(&placed),
            "{\n  \"widgets\": [\n    { \"script\": \"../widgets/clock.lua\", \"at\": [0, 0], \"size\": [2, 1] },\n    \
             { \"script\": \"../widgets/days.lua\", \"at\": [0, 1], \"size\": [4, 3] }\n  ]\n}\n"
        );
        assert_eq!(scene::format(&[]), "{\n  \"widgets\": []\n}\n");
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
            let err = check_scene(example_scene(), &scene(bad), &known).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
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
        for file in ["example.json", "home.json"] {
            let text = std::fs::read_to_string(scene.with_file_name(file)).unwrap();
            let checked = check_scene(scene, &from_json(&text).unwrap(), &names);
            assert!(checked.is_ok(), "{file}: {checked:?}");
        }
    }
}
