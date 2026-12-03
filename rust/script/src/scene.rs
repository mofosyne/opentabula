//! Scenes: widgets placed on a 4 × 4 grid of 200 × 120 cells (layouts/README.md),
//! and the sources that fill the data sets the widgets draw. Shared by the
//! emulator and the firmware, so both draw a scene the same way.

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

/// At most this many sources in a scene.
pub const MAX_SOURCES: usize = 8;

/// A widget's or source's manifest text by its script path (see
/// [`crate::manifest`]); `None` for one without a manifest.
pub type Manifests<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The data the built-in connectors fill, by name, and its kind. A widget input
/// may be linked to one of these as well as to a source.
pub const BUILTIN_SLOTS: [(&str, &str); 3] = [("weather", "weather/1"), ("cal", "calendar/1"), ("room", "room/1")];

/// A source in a scene: a `fetch` script with its own data set, named by `id`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceSpec {
    pub id: String,
    /// As the scene gives it, for example "../sources/inventory.lua".
    pub script: String,
    /// Its settings as the scene gives them: a map, empty if none.
    pub settings: Value,
}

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
    /// Which data each input of the widget draws: input name, then a source id or
    /// a built-in slot name. [`validate_scene`] checks the links.
    pub inputs: Vec<(String, String)>,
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

/// The source name in a script path of the form "../sources/NAME.lua".
pub fn source_name(script: &str) -> Option<&str> {
    let name = script.strip_prefix("../sources/")?.strip_suffix(".lua")?;
    let ok = !name.is_empty()
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    ok.then_some(name)
}

/// Which half of a package a scene entry names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackagePart {
    Widget,
    Source,
}

/// A package in a scene: `package:ID/widget` or `package:ID/source`, with ID as a
/// package id is (a-z, 0-9 and -, up to 32). One package can have both halves,
/// with their own manifests, so the part is in the name.
pub fn package_script(script: &str) -> Option<(&str, PackagePart)> {
    let rest = script.strip_prefix("package:")?;
    let (id, part) = rest.split_once('/')?;
    let ok = (1..=32).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-');
    let part = match part {
        "widget" => PackagePart::Widget,
        "source" => PackagePart::Source,
        _ => return None,
    };
    ok.then_some((id, part))
}

/// The scene entry for a package's part.
pub fn package_script_name(id: &str, part: PackagePart) -> String {
    format!("package:{id}/{}", if part == PackagePart::Widget { "widget" } else { "source" })
}

fn valid_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    id.len() <= 24
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn read_settings(item: &Value, what: &str) -> Result<Value, String> {
    match item.get("settings") {
        None | Some(Value::Nil) => Ok(Value::map()),
        Some(map @ Value::Map(_)) => Ok(map.clone()),
        Some(_) => Err(format!("{what}: \"settings\" must be an object")),
    }
}

/// The "sources" of a scene (none if it has none): each with an id of its own,
/// not the name of a built-in slot.
pub fn parse_sources(scene: &Value) -> Result<Vec<SourceSpec>, String> {
    let items = match scene.get("sources") {
        None | Some(Value::Nil) => return Ok(Vec::new()),
        Some(list @ Value::List(_)) => list.items(),
        Some(_) => return Err("\"sources\" must be a list".into()),
    };
    if items.len() > MAX_SOURCES {
        return Err(format!("at most {MAX_SOURCES} sources"));
    }
    let mut out: Vec<SourceSpec> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let id = item.get("id").and_then(Value::as_str).ok_or(format!("source {i}: no \"id\""))?;
        if !valid_id(id) {
            return Err(format!("source {i}: an id is a-z, 0-9 and _, starting with a letter, up to 24 characters"));
        }
        if BUILTIN_SLOTS.iter().any(|(name, _)| *name == id) {
            return Err(format!("source {i}: \"{id}\" is the name of built-in data"));
        }
        if out.iter().any(|s| s.id == id) {
            return Err(format!("source {i}: \"{id}\" is used twice"));
        }
        let script = item.get("script").and_then(Value::as_str).ok_or(format!("source {id}: no \"script\""))?;
        if source_name(script).is_none() && !matches!(package_script(script), Some((_, PackagePart::Source))) {
            return Err(format!("source {id}: the script is ../sources/NAME.lua or package:ID/source"));
        }
        out.push(SourceSpec {
            id: id.into(),
            script: script.into(),
            settings: read_settings(item, &format!("source {id}"))?,
        });
    }
    Ok(out)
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
        let settings = read_settings(widget, &format!("widget {i} ({script})"))?;
        let inputs = match widget.get("inputs") {
            None | Some(Value::Nil) => Vec::new(),
            Some(Value::Map(entries)) => {
                let mut links = Vec::new();
                for (name, target) in entries {
                    let target =
                        target.as_str().ok_or(format!("widget {i} ({script}): input {name} names a source"))?;
                    links.push((name.clone(), target.to_string()));
                }
                links
            }
            Some(_) => return Err(format!("widget {i} ({script}): \"inputs\" must be an object")),
        };
        out.push(Placed { script: script.to_string(), at, size, settings, inputs });
    }
    Ok(out)
}

fn manifest_of(manifests: Manifests, script: &str, name: &str) -> Result<Manifest, String> {
    match manifests(script) {
        Some(text) => Manifest::parse(&text).map_err(|e| format!("{name}: its manifest: {e}")),
        None => Ok(Manifest::default()),
    }
}

/// Checks the widgets against their manifests: at least the smallest size, and
/// only settings the widget has, with values that fit. Returns them as the
/// scene file keeps them (settings equal to their default are dropped). A widget
/// without a manifest has no settings. For a scene without sources: a widget may
/// link inputs to built-in data only (the device has no sources yet).
pub fn validate(placed: &[Placed], manifests: Manifests) -> Result<Vec<Placed>, String> {
    validate_scene(&[], placed, manifests).map(|(_, placed)| placed)
}

/// As [`validate`], for a scene with sources: their settings and manifests are
/// checked too, and each input link must name a source of this scene or built-in
/// data, of the kind the widget accepts.
pub fn validate_scene(
    sources: &[SourceSpec],
    placed: &[Placed],
    manifests: Manifests,
) -> Result<(Vec<SourceSpec>, Vec<Placed>), String> {
    let mut kinds: Vec<(String, Option<String>)> = Vec::new();
    let mut checked_sources = Vec::new();
    let mut page_app: Option<&str> = None;
    for source in sources {
        let manifest = manifest_of(manifests, &source.script, &source.id)?;
        if manifest.pages {
            // A device serves one page app: one calendar for the room, one list for the shed.
            if let Some(first) = page_app {
                return Err(format!("a device serves one page app; {first} and {} both do", source.id));
            }
            page_app = Some(&source.id);
        }
        let settings = manifest.check(&source.settings).map_err(|e| format!("source {}: {e}", source.id))?;
        kinds.push((source.id.clone(), manifest.provides));
        checked_sources.push(SourceSpec { settings, ..source.clone() });
    }
    let mut out = Vec::new();
    for p in placed {
        let name = widget_name(&p.script).unwrap_or(&p.script);
        let manifest = manifest_of(manifests, &p.script, name)?;
        if p.size.0 < manifest.min_size.0 || p.size.1 < manifest.min_size.1 {
            return Err(format!("{name}: needs at least {} x {} cells", manifest.min_size.0, manifest.min_size.1));
        }
        let settings = manifest.check(&p.settings).map_err(|e| format!("{name}: {e}"))?;
        // Links in the order of the manifest's inputs.
        let mut inputs = Vec::new();
        for input in &manifest.inputs {
            let Some((_, target)) = p.inputs.iter().find(|(n, _)| *n == input.name) else { continue };
            let kind =
                match (BUILTIN_SLOTS.iter().find(|(n, _)| n == target), kinds.iter().find(|(id, _)| id == target)) {
                    (Some((_, kind)), _) => Some(kind.to_string()),
                    (None, Some((_, provides))) => provides.clone(),
                    (None, None) => {
                        return Err(format!(
                            "{name}: input {} links to \"{target}\", which is not a source of this scene",
                            input.name
                        ))
                    }
                };
            if kind.as_deref() != Some(input.accepts.as_str()) {
                let provides = kind.unwrap_or_else(|| "nothing declared".into());
                return Err(format!(
                    "{name}: input {} accepts {} but \"{target}\" provides {provides}",
                    input.name, input.accepts
                ));
            }
            inputs.push((input.name.clone(), target.clone()));
        }
        if let Some((unknown, _)) = p.inputs.iter().find(|(n, _)| !manifest.inputs.iter().any(|i| i.name == *n)) {
            return Err(format!("{name}: no input called \"{unknown}\""));
        }
        out.push(Placed { settings, inputs, ..p.clone() });
    }
    if format_scene(&checked_sources, &out).len() > MAX_SCENE_BYTES {
        return Err(format!("the scene is too long to store (over {MAX_SCENE_BYTES} bytes); shorten some settings"));
    }
    Ok((checked_sources, out))
}

/// Whether a shown widget reads private data: the calendar, or a source whose manifest says
/// `"private": true`. While it does, the web screen and the data need the device code.
/// Sources and widgets whose manifest cannot be read count as not private; validation reports them.
pub fn reads_private(sources: &[SourceSpec], placed: &[Placed], manifests: Manifests) -> bool {
    let private_source = |id: &str| {
        sources
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| manifest_of(manifests, &s.script, &s.id).ok())
            .is_some_and(|m| m.private)
    };
    placed.iter().flat_map(|p| p.inputs.iter()).any(|(_, target)| target == "cal" || private_source(target))
}

/// The hosts the sources' `site` settings would contact that are not in
/// `approved` and not among the manifest's own `hosts` (those are part of the
/// source itself), as (source id, host), each host once. Sources whose manifest
/// does not read are skipped: validation reports them.
pub fn new_hosts(sources: &[SourceSpec], approved: &[String], manifests: Manifests) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for s in sources {
        let Some(Ok(manifest)) = manifests(&s.script).map(|text| Manifest::parse(&text)) else { continue };
        for host in manifest.site_hosts(&manifest.resolve(&s.settings)) {
            if !approved.contains(&host) && !manifest.hosts.contains(&host) && !out.iter().any(|(_, h)| *h == host) {
                out.push((s.id.clone(), host));
            }
        }
    }
    out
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
        .set("settings", parsed.describe())
        .set("inputs", parsed.describe_inputs());
    item
}

/// What the editor shows about a source: its name, what it does, the kind of data
/// it fills, and the controls for its settings.
pub fn source_info(name: &str, source: &str, manifest: Option<&str>) -> Value {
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
    item.set("provides", parsed.provides.clone()).set("settings", parsed.describe());
    item
}

fn settings_text(settings: &Value) -> String {
    match settings {
        Value::Map(entries) if !entries.is_empty() => {
            let items: Vec<String> =
                entries.iter().map(|(k, v)| format!("{}: {}", to_json(&Value::from(k.as_str())), to_json(v))).collect();
            format!(", \"settings\": {{ {} }}", items.join(", "))
        }
        _ => String::new(),
    }
}

/// A scene as the repository writes them: one widget per line.
pub fn format(placed: &[Placed]) -> String {
    format_scene(&[], placed)
}

/// A scene with its sources, as the repository writes them: one source or widget
/// per line, the sources first.
pub fn format_scene(sources: &[SourceSpec], placed: &[Placed]) -> String {
    let source_lines: Vec<String> = sources
        .iter()
        .map(|s| format!("    {{ \"id\": \"{}\", \"script\": \"{}\"{} }}", s.id, s.script, settings_text(&s.settings)))
        .collect();
    let widget_lines: Vec<String> = placed
        .iter()
        .map(|p| {
            let inputs = if p.inputs.is_empty() {
                String::new()
            } else {
                let links: Vec<String> = p
                    .inputs
                    .iter()
                    .map(|(name, target)| {
                        format!("{}: {}", to_json(&Value::from(name.as_str())), to_json(&Value::from(target.as_str())))
                    })
                    .collect();
                format!(", \"inputs\": {{ {} }}", links.join(", "))
            };
            format!(
                "    {{ \"script\": \"{}\", \"at\": [{}, {}], \"size\": [{}, {}]{inputs}{} }}",
                p.script,
                p.at.0,
                p.at.1,
                p.size.0,
                p.size.1,
                settings_text(&p.settings)
            )
        })
        .collect();
    let sources = if source_lines.is_empty() {
        String::new()
    } else {
        format!("  \"sources\": [\n{}\n  ],\n", source_lines.join(",\n"))
    };
    if widget_lines.is_empty() {
        return format!("{{\n{sources}  \"widgets\": []\n}}\n");
    }
    format!("{{\n{sources}  \"widgets\": [\n{}\n  ]\n}}\n", widget_lines.join(",\n"))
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

/// A data set as widgets get it: without the values a source keeps to itself.
fn public_part(set: &Value) -> Value {
    match set {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| !k.starts_with('_')).cloned().collect()),
        other => other.clone(),
    }
}

/// The slots one widget sees: the global ones, and each of its linked inputs
/// under the input's name.
fn slots_for<'a>(p: &Placed, slots: &'a Value, data: &Value) -> std::borrow::Cow<'a, Value> {
    if p.inputs.is_empty() {
        return std::borrow::Cow::Borrowed(slots);
    }
    let mut merged = slots.clone();
    for (name, target) in &p.inputs {
        let linked = match data.get(target) {
            Some(set) => public_part(set),
            None => slots.get(target).cloned().unwrap_or(Value::Nil),
        };
        merged.set(name, linked);
    }
    std::borrow::Cow::Owned(merged)
}

/// Draws the widgets into `frame`, each run in its own box with WIDTH and
/// HEIGHT set to it. `source` gives a widget's Lua by its script path. A widget
/// that fails, or whose source is missing, shows its error in its own box; the
/// others still draw. Each widget gets `ctx.settings`: its manifest's settings
/// with the scene's values, or the defaults. `data` maps a source id to its data
/// set; a widget's linked inputs read as `slot(name)`: that data set without its
/// private values (names starting with `_`), or the built-in slot linked, or nil.
/// The outcome sums the times and keeps the largest memory.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    placed: &[Placed],
    frame: &mut [u8],
    slots: &Value,
    data: &Value,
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
        // A package's widget is named by its package: "hello", not "widget".
        let package = package_script(&p.script).map(|(id, _)| id.to_string());
        let name = package.clone().unwrap_or_else(|| p.script.rsplit('/').next().unwrap_or(&p.script).to_string());
        let outcome = match source(&p.script) {
            Some(lua) => {
                let context = Context { width: box_w as i32, height: box_h as i32, ..context };
                let settings = match manifests(&p.script).map(|text| Manifest::parse(&text)) {
                    Some(Ok(manifest)) => manifest.resolve(&p.settings),
                    _ => Value::map(),
                };
                let own_slots = slots_for(p, slots, data);
                run_widget(&lua, &name, &mut own, &own_slots, &settings, context, limits, libraries)
            }
            None => Outcome {
                error: if package.is_some() { "package not on this device" } else { "no such widget" }.into(),
                ..Default::default()
            },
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
        let outcome = draw(
            &scene,
            &mut frame,
            &Value::map(),
            &Value::map(),
            Context::default(),
            Limits::default(),
            &source,
            &manifests,
            None,
        );
        assert!(outcome.ok, "{}", outcome.error);
    }

    // ------------------------------------------------------------ sources and links

    const STOCK: &str = r#"{ "inputs": [{ "name": "stock", "label": "Stock list", "accepts": "inventory/1" }] }"#;
    const INVENTORY: &str = r#"{ "provides": "inventory/1", "settings": [{ "key": "low_at", "label": "Low", "type": "number", "min": 0, "max": 100, "default": 5 }] }"#;
    const FORECAST: &str = r#"{ "inputs": [{ "name": "forecast", "label": "Forecast", "accepts": "weather/1" }] }"#;

    fn link_manifests(script: &str) -> Option<String> {
        match script {
            "../widgets/stock.lua" => Some(STOCK.to_string()),
            "../widgets/forecast.lua" => Some(FORECAST.to_string()),
            "../sources/inventory.lua" => Some(INVENTORY.to_string()),
            "../sources/bare.lua" => Some("{}".to_string()),
            _ => None,
        }
    }

    fn scene_parts(text: &str) -> (Vec<SourceSpec>, Vec<Placed>) {
        let value = from_json(text).unwrap();
        (parse_sources(&value).unwrap(), parse(&value).unwrap())
    }

    #[test]
    fn reads_sources() {
        let (sources, _) = scene_parts(
            r#"{"sources":[{"id":"inventory","script":"../sources/inventory.lua","settings":{"low_at":3}},
                {"id":"bare","script":"../sources/bare.lua"}],"widgets":[]}"#,
        );
        assert_eq!((sources[0].id.as_str(), sources[1].script.as_str()), ("inventory", "../sources/bare.lua"));
        assert_eq!(to_json(&sources[0].settings), r#"{"low_at":3}"#);
        assert!(parse_sources(&from_json(r#"{"widgets":[]}"#).unwrap()).unwrap().is_empty());
        let many: Vec<String> = (0..9).map(|i| format!(r#"{{"id":"s{i}","script":"../sources/bare.lua"}}"#)).collect();
        for (bad, why) in [
            (r#"{"sources":"x"}"#.to_string(), "must be a list"),
            (r#"{"sources":[{"script":"../sources/a.lua"}]}"#.into(), "no \"id\""),
            (r#"{"sources":[{"id":"Bad","script":"../sources/a.lua"}]}"#.into(), "an id is"),
            (r#"{"sources":[{"id":"1a","script":"../sources/a.lua"}]}"#.into(), "an id is"),
            (r#"{"sources":[{"id":"weather","script":"../sources/a.lua"}]}"#.into(), "built-in data"),
            (
                r#"{"sources":[{"id":"a","script":"../sources/a.lua"},{"id":"a","script":"../sources/b.lua"}]}"#.into(),
                "used twice",
            ),
            (r#"{"sources":[{"id":"a"}]}"#.into(), "no \"script\""),
            (r#"{"sources":[{"id":"a","script":"../widgets/a.lua"}]}"#.into(), "../sources/NAME.lua"),
            (r#"{"sources":[{"id":"a","script":"../sources/../x.lua"}]}"#.into(), "../sources/NAME.lua"),
            (r#"{"sources":[{"id":"a","script":"../sources/a.lua","settings":3}]}"#.into(), "must be an object"),
            (format!(r#"{{"sources":[{}]}}"#, many.join(",")), "at most 8"),
        ] {
            let err = parse_sources(&from_json(&bad).unwrap()).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
    }

    #[test]
    fn scenes_with_sources_round_trip() {
        let text = r#"{"sources":[{"id":"inventory","script":"../sources/inventory.lua","settings":{"low_at":3}}],
            "widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[2,2],"inputs":{"stock":"inventory"}},
                {"script":"../widgets/forecast.lua","at":[2,0],"size":[2,1],"inputs":{"forecast":"weather"},"settings":{}}]}"#;
        let (sources, placed) = scene_parts(text);
        assert_eq!(placed[0].inputs, [("stock".to_string(), "inventory".to_string())]);
        let written = format_scene(&sources, &placed);
        let expected = "{\n  \"sources\": [\n    { \"id\": \"inventory\", \"script\": \"../sources/inventory.lua\", \"settings\": { \"low_at\": 3 } }\n  ],\n  \"widgets\": [\n    { \"script\": \"../widgets/stock.lua\", \"at\": [0, 0], \"size\": [2, 2], \"inputs\": { \"stock\": \"inventory\" } },\n    { \"script\": \"../widgets/forecast.lua\", \"at\": [2, 0], \"size\": [2, 1], \"inputs\": { \"forecast\": \"weather\" } }\n  ]\n}\n";
        assert_eq!(written, expected);
        assert_eq!(scene_parts(&written), (sources.clone(), placed.clone()));
        // Without sources the older form is unchanged.
        assert_eq!(format(&placed[..0]), "{\n  \"widgets\": []\n}\n");
        assert!(!format(&placed[1..]).contains("sources"));
        // Bad inputs are refused when reading.
        for bad in [r#""inputs": [1]"#, r#""inputs": "x""#, r#""inputs": {"stock": 5}"#] {
            let text = format!(r#"{{"widgets":[{{"script":"../widgets/stock.lua","at":[0,0],"size":[1,1],{bad}}}]}}"#);
            assert!(parse(&from_json(&text).unwrap()).is_err(), "{bad}");
        }
    }

    #[test]
    fn checks_links_and_kinds() {
        let ok = r#"{"sources":[{"id":"inventory","script":"../sources/inventory.lua","settings":{"low_at":5}}],
            "widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[2,2],"inputs":{"stock":"inventory"}},
                {"script":"../widgets/forecast.lua","at":[2,0],"size":[2,1],"inputs":{"forecast":"weather"}}]}"#;
        let (sources, placed) = scene_parts(ok);
        let (checked_sources, checked) = validate_scene(&sources, &placed, &link_manifests).unwrap();
        assert_eq!(checked, placed);
        assert!(
            checked_sources[0].settings == Value::map(),
            "the default is dropped: {:?}",
            checked_sources[0].settings
        );
        for (bad, why) in [
            // A link to a source that is not in the scene, or to the wrong kind of data.
            (
                r#"{"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[1,1],"inputs":{"stock":"inventory"}}]}"#,
                "not a source of this scene",
            ),
            (
                r#"{"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[1,1],"inputs":{"stock":"weather"}}]}"#,
                "accepts inventory/1 but \"weather\" provides weather/1",
            ),
            (
                r#"{"widgets":[{"script":"../widgets/forecast.lua","at":[0,0],"size":[1,1],"inputs":{"forecast":"cal"}}]}"#,
                "provides calendar/1",
            ),
            (
                r#"{"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[1,1],"inputs":{"nothing":"weather"}}]}"#,
                "no input called",
            ),
            (
                r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[1,1],"inputs":{"stock":"weather"}}]}"#,
                "no input called",
            ),
            // A source that does not say what it provides cannot be linked.
            (
                r#"{"sources":[{"id":"bare","script":"../sources/bare.lua"}],"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[1,1],"inputs":{"stock":"bare"}}]}"#,
                "provides nothing declared",
            ),
            // Source settings are checked.
            (
                r#"{"sources":[{"id":"inventory","script":"../sources/inventory.lua","settings":{"low_at":999}}],"widgets":[]}"#,
                "low_at",
            ),
            (
                r#"{"sources":[{"id":"inventory","script":"../sources/inventory.lua","settings":{"colour":1}}],"widgets":[]}"#,
                "no setting called",
            ),
        ] {
            let (sources, placed) = scene_parts(bad);
            let err = validate_scene(&sources, &placed, &link_manifests).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        // Linking to built-in data needs no source; the device (no sources) accepts that only.
        let (_, device) = scene_parts(
            r#"{"widgets":[{"script":"../widgets/forecast.lua","at":[0,0],"size":[2,1],"inputs":{"forecast":"weather"}}]}"#,
        );
        assert!(validate(&device, &link_manifests).is_ok());
        let (_, device) = scene_parts(
            r#"{"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[2,1],"inputs":{"stock":"inventory"}}]}"#,
        );
        assert!(validate(&device, &link_manifests).unwrap_err().contains("not a source of this scene"));
    }

    #[test]
    fn widgets_read_linked_data_sets() {
        let (_, placed) = scene_parts(
            r#"{"widgets":[{"script":"../widgets/stock.lua","at":[0,0],"size":[2,1],"inputs":{"stock":"inventory"}},
                {"script":"../widgets/forecast.lua","at":[2,0],"size":[2,1],"inputs":{"forecast":"weather"}},
                {"script":"../widgets/lonely.lua","at":[0,1],"size":[2,1],"inputs":{"stock":"missing"}},
                {"script":"../widgets/plain.lua","at":[2,1],"size":[2,1]}]}"#,
        );
        let mut data = Value::map();
        data.set("inventory", from_json(r#"{"items":[1,2],"_etag":"secret","updated":"09:00"}"#).unwrap());
        let mut slots = Value::map();
        slots.set("weather", from_json(r#"{"place":"Melbourne"}"#).unwrap());
        slots.set("cal", from_json(r#"{"events":[]}"#).unwrap());
        let source = |script: &str| {
            Some(
                match script {
                    // The data set without its private value, under the input's name; the
                    // global slots stay.
                    "../widgets/stock.lua" => "function render() local s = slot('stock') assert(#s.items == 2 and s.updated == '09:00') assert(s._etag == nil) assert(slot('weather').place == 'Melbourne') end",
                    // A built-in slot linked under another name.
                    "../widgets/forecast.lua" => "function render() assert(slot('forecast').place == 'Melbourne') end",
                    // A link to nothing reads as nil.
                    "../widgets/lonely.lua" => "function render() assert(slot('stock') == nil) end",
                    // No inputs: global slots only, and the source's data set is not among them.
                    _ => "function render() assert(slot('weather').place == 'Melbourne' and slot('inventory') == nil and slot('stock') == nil) end",
                }
                .to_string(),
            )
        };
        let mut frame = vec![0xFF; FRAME_BYTES];
        let outcome = draw(
            &placed,
            &mut frame,
            &slots,
            &data,
            Context::default(),
            Limits::default(),
            &source,
            &link_manifests,
            None,
        );
        assert!(outcome.ok, "{}", outcome.error);
    }

    #[test]
    fn finds_addresses_that_need_approval() {
        let manifests = |script: &str| match script {
            "../sources/feed.lua" => Some(
                r#"{ "provides": "feed-items/1", "fetch": true,
                "settings": [ { "key": "url", "label": "Feed", "type": "site", "default": "" } ] }"#
                    .to_string(),
            ),
            "../sources/own.lua" => {
                Some(r#"{ "provides": "x/1", "fetch": true, "hosts": ["api.example.com"] }"#.to_string())
            }
            _ => None,
        };
        let sources = parse_sources(
            &from_json(
                r#"{"sources":[
                {"id":"a","script":"../sources/feed.lua","settings":{"url":"https://news.example.com/feed.xml"}},
                {"id":"b","script":"../sources/feed.lua","settings":{"url":"https://news.example.com/other.xml"}},
                {"id":"c","script":"../sources/feed.lua","settings":{"url":"https://blog.example.org/rss"}},
                {"id":"d","script":"../sources/feed.lua"},
                {"id":"e","script":"../sources/own.lua"}]}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let got = new_hosts(&sources, &[], &manifests);
        assert_eq!(
            got,
            vec![("a".to_string(), "news.example.com".to_string()), ("c".to_string(), "blog.example.org".to_string())],
            "each host once, none for an unset address or a manifest's own hosts"
        );
        let approved = vec!["news.example.com".to_string()];
        assert_eq!(new_hosts(&sources, &approved, &manifests), vec![("c".to_string(), "blog.example.org".to_string())]);
        let all = vec!["news.example.com".to_string(), "blog.example.org".to_string()];
        assert!(new_hosts(&sources, &all, &manifests).is_empty());
        assert!(new_hosts(&sources, &[], &|_| Some("not a manifest".to_string())).is_empty());
    }

    #[test]
    fn packages_are_named_in_scenes() {
        assert_eq!(package_script("package:hello/widget"), Some(("hello", PackagePart::Widget)));
        assert_eq!(package_script("package:stock-room/source"), Some(("stock-room", PackagePart::Source)));
        assert_eq!(package_script_name("hello", PackagePart::Widget), "package:hello/widget");
        for bad in [
            "package:hello",
            "package:hello/",
            "package:hello/other",
            "package:/widget",
            "package:-a/widget",
            "package:a-/widget",
            "package:Hello/widget",
            "package:he llo/widget",
            "package:../widget",
            "package:a/b/widget",
            "package:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/widget",
            "../widgets/hello.lua",
            "Package:hello/widget",
        ] {
            assert_eq!(package_script(bad), None, "{bad}");
        }
        // A package's source can be listed as a scene source; its widget cannot.
        let ok = from_json(r#"{"sources":[{"id":"s","script":"package:hello/source"}],"widgets":[]}"#).unwrap();
        assert_eq!(parse_sources(&ok).unwrap()[0].script, "package:hello/source");
        let bad = from_json(r#"{"sources":[{"id":"s","script":"package:hello/widget"}],"widgets":[]}"#).unwrap();
        assert!(parse_sources(&bad).unwrap_err().contains("package:ID/source"));
    }

    #[test]
    fn a_scene_validates_against_a_packages_own_manifests() {
        use opentabula_core::zip;
        let files: [(&str, &[u8]); 2] = [
            ("manifest.json", include_bytes!("../../../layouts/packages/hello/manifest.json")),
            ("draw.lua", include_bytes!("../../../layouts/packages/hello/draw.lua")),
        ];
        let package = crate::package::parse(&zip::write(&files).unwrap()).unwrap();
        let widget = package.widget.as_ref().unwrap().manifest_text.clone();
        let manifests = |script: &str| (script == "package:hello/widget").then(|| widget.clone());
        let scene = |size: &str, settings: &str| {
            from_json(&format!(
                r#"{{"widgets":[{{"script":"package:hello/widget","at":[0,0],"size":{size}{settings}}}]}}"#
            ))
            .unwrap()
        };
        let checked =
            validate(&parse(&scene("[1,1]", r#","settings":{"greeting":"Hi"}"#)).unwrap(), &manifests).unwrap();
        assert_eq!(to_json(&checked[0].settings), r#"{"greeting":"Hi"}"#);
        // The package's own limits apply: its text setting is at most 24 characters.
        let long = format!(r#","settings":{{"greeting":"{}"}}"#, "x".repeat(25));
        assert!(validate(&parse(&scene("[1,1]", &long)).unwrap(), &manifests).is_err());
        assert!(validate(&parse(&scene("[1,1]", r#","settings":{"nope":1}"#)).unwrap(), &manifests).is_err());
    }

    #[test]
    fn a_widget_that_is_not_there_says_so_in_its_own_box_and_the_rest_draw() {
        let scene = from_json(
            r#"{"widgets":[
            {"script":"package:hello/widget","at":[0,0],"size":[1,1]},
            {"script":"../widgets/nope.lua","at":[1,0],"size":[1,1]},
            {"script":"../widgets/ok.lua","at":[2,0],"size":[1,1]}]}"#,
        )
        .unwrap();
        let placed = parse(&scene).unwrap();
        let mut frame = vec![0u8; FRAME_BYTES];
        let source =
            |script: &str| (script == "../widgets/ok.lua").then(|| "function render() clear(1) end".to_string());
        let none = |_: &str| None;
        let outcome = draw(
            &placed,
            &mut frame,
            &Value::map(),
            &Value::map(),
            Context::default(),
            Limits::default(),
            &source,
            &none,
            None,
        );
        assert!(!outcome.ok);
        assert!(outcome.error.contains("hello: package not on this device"), "{}", outcome.error);
        assert!(outcome.error.contains("nope.lua: no such widget"), "{}", outcome.error);
        // The third box was drawn white by its own widget; the first two hold an error frame.
        let white = |col: usize| {
            (0..CELL_H).all(|y| frame[y * 100 + col * 25..y * 100 + col * 25 + 25].iter().all(|&b| b == 0xFF))
        };
        assert!(!white(0) && !white(1) && white(2));
    }

    #[test]
    fn a_device_serves_one_page_app() {
        let manifests = |script: &str| match script {
            "pages-a.lua" | "pages-b.lua" => Some(r#"{"pages":true,"fetch":false}"#.to_string()),
            "fetching.lua" => Some(r#"{"provides":"a/1"}"#.to_string()),
            _ => None,
        };
        let source =
            |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map() };
        assert!(validate_scene(&[source("a", "pages-a.lua"), source("f", "fetching.lua")], &[], &manifests).is_ok());
        let err =
            validate_scene(&[source("a", "pages-a.lua"), source("b", "pages-b.lua")], &[], &manifests).unwrap_err();
        assert!(err.contains("one page app") && err.contains('a') && err.contains('b'), "{err}");
    }

    #[test]
    fn a_private_source_makes_the_scene_private_only_while_a_widget_reads_it() {
        let manifests = |script: &str| match script {
            "secret.lua" => Some(r#"{"provides":"a/1","private":true}"#.to_string()),
            "open.lua" => Some(r#"{"provides":"a/1"}"#.to_string()),
            "w.lua" => Some(r#"{"inputs":[{"name":"x","label":"X","accepts":"a/1"}]}"#.to_string()),
            _ => None,
        };
        let source =
            |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map() };
        let widget = |target: &str| Placed {
            script: "w.lua".into(),
            at: (0, 0),
            size: (1, 1),
            settings: Value::map(),
            inputs: vec![("x".into(), target.into())],
        };
        let sources = [source("s", "secret.lua"), source("o", "open.lua")];
        assert!(reads_private(&sources, &[widget("s")], &manifests));
        assert!(!reads_private(&sources, &[widget("o")], &manifests), "a source that is not private");
        assert!(!reads_private(&sources, &[], &manifests), "no widget reads it");
        assert!(reads_private(&[], &[widget("cal")], &manifests), "the calendar is private");
        assert!(!reads_private(&[], &[widget("weather")], &manifests));
        assert!(!reads_private(&sources, &[widget("nope")], &manifests), "an unknown link reads nothing");
    }
}
