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

use super::{draw_scene_value, respond, slots, Options, GRID};

const PAGE: &str = include_str!("editor.html");
const BODY_LIMIT: usize = 64 * 1024;
const MAX_WIDGETS: usize = GRID * GRID;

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
/// folder, by name, each with the first line of its leading comment.
fn widgets(scene: &Path) -> Vec<(String, String)> {
    let dir = widgets_dir(scene);
    let mut found: Vec<(String, String)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().strip_suffix(".lua")?.to_string();
            if !valid_name(&name) {
                return None;
            }
            let source = std::fs::read_to_string(entry.path()).ok()?;
            let about = first_sentence(&source);
            Some((name, about))
        })
        .collect();
    found.sort();
    found
}

/// The first sentence of a script's leading `--` comment, at most 140 characters.
fn first_sentence(source: &str) -> String {
    let comment: Vec<&str> =
        source.lines().map_while(|l| l.strip_prefix("--")).map(str::trim).take_while(|l| !l.is_empty()).collect();
    let text = comment.join(" ");
    let end = text.find(". ").map_or(text.len(), |i| i + 1);
    let sentence = &text[..end];
    if sentence.chars().count() <= 140 {
        return sentence.to_string();
    }
    let mut cut: String = sentence.chars().take(139).collect();
    cut.push('\u{2026}');
    cut
}

fn widgets_dir(scene: &Path) -> PathBuf {
    scene.parent().unwrap_or(Path::new("")).join("../widgets")
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// One placed widget, checked.
#[derive(Debug, PartialEq)]
struct Placed {
    name: String,
    at: (usize, usize),
    size: (usize, usize),
}

/// Checks a scene sent by the page: known widgets only, inside the grid, no
/// overlap. Returns the widgets in order.
fn check_scene(scene: &Value, known: &[String]) -> Result<Vec<Placed>, String> {
    let items = scene.get("widgets").map(Value::items).ok_or("the scene has no \"widgets\" list")?;
    if items.len() > MAX_WIDGETS {
        return Err(format!("at most {MAX_WIDGETS} widgets"));
    }
    let mut taken = [[false; GRID]; GRID];
    let mut out = Vec::new();
    for (i, widget) in items.iter().enumerate() {
        let script = widget.get("script").and_then(Value::as_str).ok_or(format!("widget {i}: no script"))?;
        let name = script
            .strip_prefix("../widgets/")
            .and_then(|s| s.strip_suffix(".lua"))
            .filter(|n| known.iter().any(|k| k == n))
            .ok_or(format!("widget {i}: {script} is not in the widgets folder"))?;
        let pair = |key: &str| -> Option<(usize, usize)> {
            let items = widget.get(key)?.items();
            Some((usize::try_from(items.first()?.as_int()?).ok()?, usize::try_from(items.get(1)?.as_int()?).ok()?))
        };
        let at = pair("at").ok_or(format!("widget {i}: \"at\" must be [column, row]"))?;
        let size = pair("size").ok_or(format!("widget {i}: \"size\" must be [columns, rows]"))?;
        if size.0 == 0 || size.1 == 0 || at.0 + size.0 > GRID || at.1 + size.1 > GRID {
            return Err(format!("{name}: outside the 4 x 4 grid"));
        }
        for row in &mut taken[at.1..at.1 + size.1] {
            for cell in &mut row[at.0..at.0 + size.0] {
                if *cell {
                    return Err(format!("{name}: overlaps another widget"));
                }
                *cell = true;
            }
        }
        out.push(Placed { name: name.to_string(), at, size });
    }
    Ok(out)
}

/// The scene file as the repository writes them: one widget per line.
fn format_scene(placed: &[Placed]) -> String {
    let lines: Vec<String> = placed
        .iter()
        .map(|p| {
            format!(
                "    {{ \"script\": \"../widgets/{}.lua\", \"at\": [{}, {}], \"size\": [{}, {}] }}",
                p.name, p.at.0, p.at.1, p.size.0, p.size.1
            )
        })
        .collect();
    if lines.is_empty() {
        return "{\n  \"widgets\": []\n}\n".into();
    }
    format!("{{\n  \"widgets\": [\n{}\n  ]\n}}\n", lines.join(",\n"))
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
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
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/") => respond(&mut stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            ("GET", "/widgets.json") => {
                let list = known
                    .iter()
                    .map(|(name, about)| {
                        let mut item = Value::map();
                        item.set("name", name.as_str()).set("about", about.as_str());
                        item
                    })
                    .collect::<Vec<_>>();
                let mut out = Value::map();
                out.set("widgets", Value::List(list)).set("scene", scene_path.display().to_string());
                respond(&mut stream, "200 OK", "application/json", to_json(&out).as_bytes());
            }
            ("GET", "/scene.json") => match std::fs::read_to_string(&scene_path) {
                Ok(text) => respond(&mut stream, "200 OK", "application/json", text.as_bytes()),
                Err(_) => respond(&mut stream, "200 OK", "application/json", b"{\"widgets\": []}"),
            },
            ("POST", "/preview") => {
                let result = parse_body(&request.body).and_then(|scene| {
                    check_scene(&scene, &names)?;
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
            ("POST", "/save") => {
                let result =
                    parse_body(&request.body).and_then(|scene| check_scene(&scene, &names)).and_then(|placed| {
                        std::fs::write(&scene_path, format_scene(&placed))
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

    #[test]
    fn checks_scenes() {
        let known = vec!["clock".to_string(), "days".to_string()];
        let ok = scene(
            r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[2,1]},
                {"script":"../widgets/days.lua","at":[0,1],"size":[4,3]}]}"#,
        );
        let placed = check_scene(&ok, &known).unwrap();
        assert_eq!(placed[1], Placed { name: "days".into(), at: (0, 1), size: (4, 3) });
        assert_eq!(
            format_scene(&placed),
            "{\n  \"widgets\": [\n    { \"script\": \"../widgets/clock.lua\", \"at\": [0, 0], \"size\": [2, 1] },\n    \
             { \"script\": \"../widgets/days.lua\", \"at\": [0, 1], \"size\": [4, 3] }\n  ]\n}\n"
        );
        assert_eq!(format_scene(&[]), "{\n  \"widgets\": []\n}\n");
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
            let err = check_scene(&scene(bad), &known).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
    }

    #[test]
    fn describes_widgets() {
        assert_eq!(
            first_sentence("-- Outlook widget: the coming days' low to high temperatures, with the chance of\n-- rain under them. In a box one row high, a sparkline.\nlocal x = 1"),
            "Outlook widget: the coming days' low to high temperatures, with the chance of rain under them."
        );
        assert_eq!(first_sentence("local x = 1"), "");
        assert!(first_sentence(&format!("-- {}", "word ".repeat(60))).ends_with('\u{2026}'));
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
        let scene = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/scenes/example.json"));
        let names: Vec<String> = widgets(scene).into_iter().map(|(n, _)| n).collect();
        assert!(names.iter().any(|n| n == "clock") && names.iter().any(|n| n == "hourly"), "{names:?}");
        let text = std::fs::read_to_string(scene).unwrap();
        assert!(check_scene(&from_json(&text).unwrap(), &names).is_ok());
    }
}
