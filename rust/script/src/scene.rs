//! Scenes: widgets placed on a 4 × 4 grid of 200 × 120 cells (layouts/README.md).
//! Shared by the emulator and the firmware, so both draw a scene the same way.

use opentabula_core::canvas::{Align, Black, Canvas, FRAME_BYTES};
use opentabula_core::font::find_font;
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;

use crate::manifest::Manifest;
use crate::{run_widget, Context, Libraries, Limits, Outcome};

pub const GRID: usize = 4;
pub const CELL_W: usize = 200;
pub const CELL_H: usize = 120;
/// No more than the grid has cells.
pub const MAX_WIDGETS: usize = GRID * GRID;
/// The longest scene text the device stores (its slot holds 4000 bytes).
pub const MAX_SCENE_BYTES: usize = 3800;

/// A widget's manifest text by its script path (see [`crate::manifest`]); `None`
/// for a widget without one.
pub type Manifests<'a> = &'a dyn Fn(&str) -> Option<String>;

/// One widget of a scene, checked: inside the grid, not overlapping others.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// As the scene gives it, for example "../widgets/clock.lua".
    pub script: String,
    /// Column and row of the top left cell.
    pub at: (usize, usize),
    /// Columns and rows.
    pub size: (usize, usize),
    /// The widget's settings as the scene gives them: a map, empty if none.
    /// [`validate`] checks them against the manifest.
    pub settings: Value,
}

/// The widget name in a script path of the form "../widgets/NAME.lua", the
/// form scenes in the repository and on the device use.
pub fn widget_name(script: &str) -> Option<&str> {
    let name = script.strip_prefix("../widgets/")?.strip_suffix(".lua")?;
    let ok = !name.is_empty()
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    ok.then_some(name)
}

/// Checks a scene: a "widgets" list, each inside the grid and not overlapping.
pub fn parse(scene: &Value) -> Result<Vec<Placed>, String> {
    let items = scene.get("widgets").map(Value::items).ok_or("the scene has no \"widgets\" list")?;
    if items.len() > MAX_WIDGETS {
        return Err(format!("at most {MAX_WIDGETS} widgets"));
    }
    let mut taken = [[false; GRID]; GRID];
    let mut out = Vec::new();
    for (i, widget) in items.iter().enumerate() {
        let script = widget.get("script").and_then(Value::as_str).ok_or(format!("widget {i}: no script"))?;
        let pair = |key: &str| -> Option<(usize, usize)> {
            let items = widget.get(key)?.items();
            Some((usize::try_from(items.first()?.as_int()?).ok()?, usize::try_from(items.get(1)?.as_int()?).ok()?))
        };
        let at = pair("at").ok_or(format!("widget {i}: \"at\" must be [column, row]"))?;
        let size = pair("size").ok_or(format!("widget {i}: \"size\" must be [columns, rows]"))?;
        if size.0 == 0 || size.1 == 0 || at.0 + size.0 > GRID || at.1 + size.1 > GRID {
            return Err(format!("widget {i} ({script}): outside the 4 x 4 grid"));
        }
        for row in &mut taken[at.1..at.1 + size.1] {
            for cell in &mut row[at.0..at.0 + size.0] {
                if *cell {
                    return Err(format!("widget {i} ({script}): overlaps another widget"));
                }
                *cell = true;
            }
        }
        let settings = match widget.get("settings") {
            None | Some(Value::Nil) => Value::map(),
            Some(map @ Value::Map(_)) => map.clone(),
            Some(_) => return Err(format!("widget {i} ({script}): \"settings\" must be an object")),
        };
        out.push(Placed { script: script.to_string(), at, size, settings });
    }
    Ok(out)
}

/// Checks the widgets against their manifests: at least the smallest size, and
/// only settings the widget has, with values that fit. Returns them as the
/// scene file keeps them (settings equal to their default are dropped). A widget
/// without a manifest has no settings.
pub fn validate(placed: &[Placed], manifests: Manifests) -> Result<Vec<Placed>, String> {
    let mut out = Vec::new();
    for p in placed {
        let name = widget_name(&p.script).unwrap_or(&p.script);
        let manifest = match manifests(&p.script) {
            Some(text) => Manifest::parse(&text).map_err(|e| format!("{name}: its manifest: {e}"))?,
            None => Manifest::default(),
        };
        if p.size.0 < manifest.min_size.0 || p.size.1 < manifest.min_size.1 {
            return Err(format!("{name}: needs at least {} x {} cells", manifest.min_size.0, manifest.min_size.1));
        }
        let settings = manifest.check(&p.settings).map_err(|e| format!("{name}: {e}"))?;
        out.push(Placed { settings, ..p.clone() });
    }
    if format(&out).len() > MAX_SCENE_BYTES {
        return Err(format!("the scene is too long to store (over {MAX_SCENE_BYTES} bytes); shorten some settings"));
    }
    Ok(out)
}

/// What the editor shows about a widget: its name, what it does, the smallest
/// size and the controls for its settings. A manifest that does not read is
/// reported in `problem` and the widget has no settings.
pub fn widget_info(name: &str, source: &str, manifest: Option<&str>) -> Value {
    let mut item = Value::map();
    item.set("name", name).set("about", about(source));
    let parsed = match manifest.map(Manifest::parse) {
        Some(Ok(m)) => m,
        Some(Err(e)) => {
            item.set("problem", e);
            Manifest::default()
        }
        None => Manifest::default(),
    };
    item.set("min_size", vec![Value::from(parsed.min_size.0 as i64), Value::from(parsed.min_size.1 as i64)])
        .set("settings", parsed.describe());
    item
}

/// A scene as the repository writes them: one widget per line.
pub fn format(placed: &[Placed]) -> String {
    let lines: Vec<String> = placed
        .iter()
        .map(|p| {
            let settings = match &p.settings {
                Value::Map(entries) if !entries.is_empty() => {
                    let items: Vec<String> = entries
                        .iter()
                        .map(|(k, v)| format!("{}: {}", to_json(&Value::from(k.as_str())), to_json(v)))
                        .collect();
                    format!(", \"settings\": {{ {} }}", items.join(", "))
                }
                _ => String::new(),
            };
            format!(
                "    {{ \"script\": \"{}\", \"at\": [{}, {}], \"size\": [{}, {}]{settings} }}",
                p.script, p.at.0, p.at.1, p.size.0, p.size.1
            )
        })
        .collect();
    if lines.is_empty() {
        return "{\n  \"widgets\": []\n}\n".into();
    }
    format!("{{\n  \"widgets\": [\n{}\n  ]\n}}\n", lines.join(",\n"))
}

/// The first sentence of a script's leading `--` comment, at most 140
/// characters: what the editor shows about a widget.
pub fn about(source: &str) -> String {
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

/// Draws the widgets into `frame`, each run in its own box with WIDTH and
/// HEIGHT set to it. `source` gives a widget's Lua by its script path. A widget
/// that fails, or whose source is missing, shows its error in its own box; the
/// others still draw. Each widget gets `ctx.settings`: its manifest's settings
/// with the scene's values, or the defaults. The outcome sums the times and
/// keeps the largest memory.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    placed: &[Placed],
    frame: &mut [u8],
    slots: &Value,
    context: Context,
    limits: Limits,
    source: &dyn Fn(&str) -> Option<String>,
    manifests: Manifests,
    libraries: Option<Libraries>,
) -> Outcome {
    assert_eq!(frame.len(), FRAME_BYTES);
    frame.fill(0xFF);
    let mut total = Outcome { ok: true, ..Default::default() };
    let mut own = vec![0xFF; FRAME_BYTES];
    for p in placed {
        let (box_w, box_h) = (p.size.0 * CELL_W, p.size.1 * CELL_H);
        own.fill(0xFF);
        let name = p.script.rsplit('/').next().unwrap_or(&p.script).to_string();
        let outcome = match source(&p.script) {
            Some(lua) => {
                let context = Context { width: box_w as i32, height: box_h as i32, ..context };
                let settings = match manifests(&p.script).map(|text| Manifest::parse(&text)) {
                    Some(Ok(manifest)) => manifest.resolve(&p.settings),
                    _ => Value::map(),
                };
                run_widget(&lua, &name, &mut own, slots, &settings, context, limits, libraries)
            }
            None => Outcome { error: "no such widget".into(), ..Default::default() },
        };
        if !outcome.ok {
            own.fill(0xFF);
            let mut canvas = Canvas::new(&mut own);
            canvas.rect(0, 0, box_w as i32, box_h as i32, Black);
            if let Some(font) = find_font("sans18") {
                let message = format!("{name}: {}", outcome.error);
                canvas.text(font, 6, 6, &message, Black, Align::Left, box_w as i32 - 12);
            }
            total.ok = false;
            total.error.push_str(&format!("{name}: {}\n", outcome.error));
        }
        for line in outcome.log.lines() {
            total.log.push_str(&format!("{name}: {line}\n"));
        }
        total.milliseconds += outcome.milliseconds;
        total.peak_memory = total.peak_memory.max(outcome.peak_memory);
        // Copy the box: cells are whole bytes wide (200 pixels = 25 bytes).
        let row_bytes = 800 / 8;
        let (x0, y0) = (p.at.0 * CELL_W / 8, p.at.1 * CELL_H);
        for y in 0..box_h {
            let from = y * row_bytes;
            let to = (y0 + y) * row_bytes + x0;
            frame[to..to + box_w / 8].copy_from_slice(&own[from..from + box_w / 8]);
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentabula_core::json::from_json;

    const MANIFEST: &str = r#"{ "min_size": [2, 1], "settings": [
        { "key": "days", "label": "Days", "type": "number", "min": 1, "max": 6, "default": 6 },
        { "key": "title", "label": "Title", "type": "text", "max_len": 10, "default": "" } ] }"#;

    fn manifests(script: &str) -> Option<String> {
        (script == "../widgets/days.lua").then(|| MANIFEST.to_string())
    }

    fn placed(text: &str) -> Vec<Placed> {
        parse(&from_json(text).unwrap()).unwrap()
    }

    #[test]
    fn settings_round_trip_through_the_scene_file() {
        let scene = placed(
            r#"{"widgets":[{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"days":3,"title":"Hi"}},
                {"script":"../widgets/clock.lua","at":[2,0],"size":[1,1]}]}"#,
        );
        assert_eq!(scene[1].settings, Value::map());
        let text = format(&scene);
        assert!(text.contains(r#""size": [2, 1], "settings": { "days": 3, "title": "Hi" } }"#), "{text}");
        assert!(!text.contains("clock.lua\", \"at\": [2, 0], \"size\": [1, 1], \"settings\""), "{text}");
        assert_eq!(placed(&text), scene);
        for bad in [r#""settings": [1]"#, r#""settings": "x""#, r#""settings": 3"#] {
            let text = format!(r#"{{"widgets":[{{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],{bad}}}]}}"#);
            let err = parse(&from_json(&text).unwrap()).unwrap_err();
            assert!(err.contains("must be an object"), "{err}");
        }
        // null is the same as no settings.
        let text = r#"{"widgets":[{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":null}]}"#;
        assert_eq!(placed(text)[0].settings, Value::map());
    }

    #[test]
    fn validates_against_manifests() {
        let ok = placed(
            r#"{"widgets":[{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"days":6,"title":"Hi"}}]}"#,
        );
        let checked = validate(&ok, &manifests).unwrap();
        // The default is dropped, the rest kept.
        assert_eq!(opentabula_core::json::to_json(&checked[0].settings), r#"{"title":"Hi"}"#);
        for (bad, why) in [
            (r#"{"script":"../widgets/days.lua","at":[0,0],"size":[1,1]}"#, "needs at least 2 x 1"),
            (
                r#"{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"days":9}}"#,
                "days: a whole number",
            ),
            (
                r#"{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"colour":"red"}}"#,
                "no setting called",
            ),
            (r#"{"script":"../widgets/clock.lua","at":[0,0],"size":[1,1],"settings":{"days":1}}"#, "no setting called"),
        ] {
            let scene = placed(&format!(r#"{{"widgets":[{bad}]}}"#));
            let err = validate(&scene, &manifests).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        // A widget without a manifest has any size and no settings.
        let plain = placed(r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[1,1]}]}"#);
        assert_eq!(validate(&plain, &manifests).unwrap(), plain);
        // Settings that would not fit the device's storage are refused.
        let long = |_: &str| {
            let text = |key: &str| format!(r#"{{"key":"{key}","label":"T","type":"text","max_len":80,"default":""}}"#);
            Some(format!(r#"{{"settings":[{},{},{}]}}"#, text("a"), text("b"), text("c")))
        };
        let big = "x".repeat(80);
        let widgets: Vec<String> = (0..16)
            .map(|i| {
                format!(
                    r#"{{"script":"../widgets/w{i}.lua","at":[{},{}],"size":[1,1],"settings":{{"a":"{big}","b":"{big}","c":"{big}"}}}}"#,
                    i % 4,
                    i / 4
                )
            })
            .collect();
        let crowded = placed(&format!(r#"{{"widgets":[{}]}}"#, widgets.join(",")));
        let err = validate(&crowded, &long).unwrap_err();
        assert!(err.contains("too long to store"), "{err}");
        // A broken manifest is reported with the widget's name.
        let broken = |_: &str| Some("{ not json".to_string());
        let err = validate(&plain, &broken).unwrap_err();
        assert!(err.starts_with("clock: its manifest:"), "{err}");
    }

    #[test]
    fn describes_widgets_for_the_editor() {
        let info = widget_info("days", "-- Forecast widget. More text.\nlocal x = 1", Some(MANIFEST));
        assert_eq!(info.get("about").and_then(Value::as_str), Some("Forecast widget."));
        assert_eq!(info.get("min_size").unwrap().items(), [Value::Int(2), Value::Int(1)]);
        let settings = info.get("settings").unwrap().items();
        assert_eq!(settings.len(), 2);
        assert_eq!(settings[0].get("type").and_then(Value::as_str), Some("number"));
        assert_eq!(settings[0].get("max").and_then(Value::as_int), Some(6));
        let none = widget_info("clock", "", None);
        assert_eq!(none.get("settings").unwrap().items().len(), 0);
        assert_eq!(none.get("min_size").unwrap().items(), [Value::Int(1), Value::Int(1)]);
        let bad = widget_info("x", "", Some("{ nope"));
        assert!(bad.get("problem").is_some() && bad.get("settings").unwrap().items().is_empty());
    }

    #[test]
    fn draws_with_settings_and_defaults() {
        let scene = placed(
            r#"{"widgets":[{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"days":2}},
                {"script":"../widgets/other.lua","at":[2,0],"size":[2,1]}]}"#,
        );
        let source = |script: &str| {
            Some(
                match script {
                    // The first checks the value from the scene, the second the default.
                    "../widgets/days.lua" => {
                        "function render(ctx) assert(ctx.settings.days == 2 and ctx.settings.title == '') end"
                    }
                    _ => "function render(ctx) assert(next(ctx.settings) == nil) end",
                }
                .to_string(),
            )
        };
        let mut frame = vec![0xFF; FRAME_BYTES];
        let outcome =
            draw(&scene, &mut frame, &Value::map(), Context::default(), Limits::default(), &source, &manifests, None);
        assert!(outcome.ok, "{}", outcome.error);
    }
}
