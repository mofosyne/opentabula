//! Scenes: widgets placed on a 4 × 4 grid of 200 × 120 cells (layouts/README.md),
//! and the sources that fill the data sets the widgets draw. Shared by the
//! emulator and the firmware, so both draw a scene the same way.

use opentabula_core::canvas::{Align, Black, Canvas, White, FRAME_BYTES};
use opentabula_core::font::find_font;
use opentabula_core::json::to_json;
use opentabula_core::slots::Value;

use crate::manifest::{Kind, Manifest};
use crate::{run_widget, Context, Limits, Outcome};

/// The grid: 20 columns of 40 pixels, 20 rows of 24 pixels on the 800 x 480 screen. A scene
/// says `"grid": [40, 24]`, the cell size in pixels, so one made for another cell size is
/// refused, not misdrawn. A cell's width is a multiple of 8, as the frame packs 8 pixels to a byte.
pub const COLUMNS: usize = 20;
pub const ROWS: usize = 20;
pub const CELL_W: usize = 40;
pub const CELL_H: usize = 24;
/// Scenes before the fine grid had no `"grid"` and counted blocks of 200 x 120 pixels; each
/// block is this many cells in each direction. A manifest's `min_size` still counts blocks.
pub const BLOCK: usize = 5;
/// A scene holds this many widgets at most.
pub const MAX_WIDGETS: usize = 16;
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
    /// How often to fetch, in minutes, if the scene says (5 to 1440); else the source's own.
    pub every_minutes: Option<u32>,
}

impl SourceSpec {
    /// How often to fetch, in minutes, and the slack allowed: the scene's interval, else
    /// the source's own; the slack never more than the interval.
    pub fn every(&self, own_minutes: u32, own_tolerance: u32) -> (u32, u32) {
        let every = self.every_minutes.unwrap_or(own_minutes);
        (every, own_tolerance.min(every))
    }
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
    /// Lines the host draws on the edges of the widget's box: empty for none, or
    /// "box" (square), "round" (rounded corners), or a comma-separated list of "top", "bottom", "left", "right".
    pub border: String,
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
        let every_minutes = match item.get("every_minutes") {
            None | Some(Value::Nil) => None,
            Some(v) => match v.as_int() {
                Some(n) if (5..=1440).contains(&n) => Some(n as u32),
                _ => return Err(format!("source {id}: \"every_minutes\" is a whole number from 5 to 1440")),
            },
        };
        out.push(SourceSpec {
            id: id.into(),
            script: script.into(),
            settings: read_settings(item, &format!("source {id}"))?,
            every_minutes,
        });
    }
    Ok(out)
}

/// Checks a scene: a "widgets" list, each inside the grid and not overlapping.
/// Checks a border: "", "box", "round", or "top", "bottom", "left", "right" joined by commas.
pub fn valid_border(text: &str) -> Result<(), String> {
    if text.is_empty() || text == "box" || text == "round" {
        return Ok(());
    }
    for part in text.split(',') {
        if !["top", "bottom", "left", "right"].contains(&part.trim()) {
            return Err(format!("\"border\" is box, round, or top, bottom, left, right separated by commas, not \"{text}\""));
        }
    }
    Ok(())
}

/// Which edges (top, bottom, left, right) a border names.
fn border_edges(text: &str) -> [bool; 4] {
    if text == "box" {
        return [true; 4];
    }
    let has = |name: &str| text.split(',').any(|part| part.trim() == name);
    [has("top"), has("bottom"), has("left"), has("right")]
}

pub fn parse(scene: &Value) -> Result<Vec<Placed>, String> {
    let items = scene.get("widgets").map(Value::items).ok_or("the scene has no \"widgets\" list")?;
    if items.len() > MAX_WIDGETS {
        return Err(format!("at most {MAX_WIDGETS} widgets"));
    }
    let scale = match scene.get("grid") {
        None | Some(Value::Nil) => BLOCK, // a scene from before the fine grid: blocks of 200 x 120
        Some(grid) => {
            let cell: Vec<i64> = grid.items().iter().filter_map(Value::as_int).collect();
            if cell != [CELL_W as i64, CELL_H as i64] {
                return Err(format!("\"grid\" is [{CELL_W}, {CELL_H}]: the cell size in pixels this device uses"));
            }
            1
        }
    };
    let mut taken = [[false; COLUMNS]; ROWS];
    let mut out = Vec::new();
    for (i, widget) in items.iter().enumerate() {
        let script = widget.get("script").and_then(Value::as_str).ok_or(format!("widget {i}: no script"))?;
        let pair = |key: &str| -> Option<(usize, usize)> {
            let items = widget.get(key)?.items();
            Some((
                usize::try_from(items.first()?.as_int()?).ok()?.checked_mul(scale)?,
                usize::try_from(items.get(1)?.as_int()?).ok()?.checked_mul(scale)?,
            ))
        };
        let at = pair("at").ok_or(format!("widget {i}: \"at\" must be [column, row]"))?;
        let size = pair("size").ok_or(format!("widget {i}: \"size\" must be [columns, rows]"))?;
        if size.0 == 0 || size.1 == 0 || at.0 + size.0 > COLUMNS || at.1 + size.1 > ROWS {
            return Err(format!("widget {i} ({script}): outside the {COLUMNS} x {ROWS} grid"));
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
        let border = match widget.get("border") {
            None | Some(Value::Nil) => String::new(),
            Some(v) => {
                let text = v.as_str().ok_or(format!("widget {i} ({script}): \"border\" is text"))?;
                valid_border(text).map_err(|e| format!("widget {i} ({script}): {e}"))?;
                text.to_string()
            }
        };
        out.push(Placed { script: script.to_string(), at, size, settings, inputs, border });
    }
    Ok(out)
}

fn manifest_of(manifests: Manifests, script: &str, name: &str) -> Result<Manifest, String> {
    match manifests(script) {
        Some(text) => Manifest::parse(&text).map_err(|e| format!("{name}: its manifest: {e}")),
        None => Ok(Manifest::default()),
    }
}

/// The status widget, as the host's status bar places it: across the bottom row, drawn last,
/// over whatever the scene drew there. Its weather input is the scene's first source that
/// provides weather/1, if there is one; without, it shows no update time and no credit. The
/// name and the indoor temperature are left out.
pub const STATUS_BAR_SCRIPT: &str = "../widgets/status.lua";

pub fn status_bar(sources: &[SourceSpec], manifests: Manifests) -> Placed {
    let weather = sources
        .iter()
        .find(|s| manifest_of(manifests, &s.script, &s.id).is_ok_and(|m| m.provides.as_deref() == Some("weather/1")));
    // The device's state, not readings: the scene shows those.
    let mut settings = Value::map();
    settings.set("indoor", false);
    // Room for the rest: the name is on the device itself.
    settings.set("name", false);
    Placed {
        script: STATUS_BAR_SCRIPT.into(),
        at: (0, ROWS - 1),
        size: (COLUMNS, 1),
        settings,
        inputs: weather.map(|s| vec![("weather".to_string(), s.id.clone())]).unwrap_or_default(),
        border: String::new(),
    }
}

/// A scene with the status bar: each widget that reaches the bottom row ends a row higher,
/// drawn again to its smaller box, and the bar takes that row. A widget only one row high
/// there keeps its box, and the bar covers it.
pub fn with_status_bar(placed: &[Placed], sources: &[SourceSpec], manifests: Manifests) -> Vec<Placed> {
    let mut out: Vec<Placed> = placed
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if p.at.1 + p.size.1 == ROWS && p.size.1 > 1 {
                p.size.1 -= 1;
            }
            p
        })
        .collect();
    out.push(status_bar(sources, manifests));
    out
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
        let (least_w, least_h) = manifest.smallest_cells(BLOCK);
        if p.size.0 < least_w || p.size.1 < least_h {
            return Err(format!("{name}: needs at least {} x {} pixels", least_w * CELL_W, least_h * CELL_H));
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

/// What the device has been given, for [`todo`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Given {
    pub wifi: bool,
    pub location: bool,
    pub calendar: bool,
}

/// What a scene still needs from its owner, in the order to ask: `{what}`, one of `wifi`,
/// `location`, `calendar`, `setting` (a source's blank address), `choice` (one not made; with `kind`, the
/// data it is for) and `secret`. `secrets` is the
/// device's list of the sources' secret settings, `{id, key, label, token, set}` each.
pub fn todo(sources: &[SourceSpec], placed: &[Placed], secrets: &Value, given: Given, manifests: Manifests) -> Vec<Value> {
    let item = |what: &str| {
        let mut item = Value::map();
        item.set("what", what);
        item
    };
    let mut out = Vec::new();
    if !given.wifi {
        out.push(item("wifi"));
    }
    let sources: Vec<_> =
        sources.iter().filter_map(|s| Some((s, manifest_of(manifests, &s.script, &s.id).ok()?))).collect();
    let blank = |s: &SourceSpec, key: &str| s.settings.get(key).and_then(Value::as_str).unwrap_or("").is_empty();
    if !given.location && sources.iter().any(|(s, m)| m.location && blank(s, "latitude")) {
        out.push(item("location"));
    }
    let reads_calendar = |p: &Placed| {
        p.inputs.iter().any(|(_, target)| target == "cal")
            || manifest_of(manifests, &p.script, &p.script).is_ok_and(|m| {
                m.inputs.iter().any(|i| i.accepts == "calendar/1" && !p.inputs.iter().any(|(name, _)| *name == i.name))
            })
    };
    if !given.calendar && placed.iter().any(reads_calendar) {
        out.push(item("calendar"));
    }
    for (s, manifest) in &sources {
        for setting in &manifest.settings {
            let empty_default = matches!(&setting.kind, Kind::Site { default } if default.is_empty());
            if empty_default && blank(s, &setting.key) && manifest.applies(&setting.key, &s.settings) {
                let mut missing = item("setting");
                missing.set("id", s.id.as_str()).set("key", setting.key.as_str()).set("label", setting.label.as_str());
                out.push(missing);
            }
            let unmade = matches!(&setting.kind, Kind::Choice { default, .. }
                if setting.ask && s.settings.get(&setting.key).and_then(Value::as_str).is_none_or(|v| v == default));
            if unmade {
                let mut missing = item("choice");
                missing.set("id", s.id.as_str()).set("key", setting.key.as_str()).set("label", setting.label.as_str());
                missing.set("kind", manifest.provides.as_deref());
                out.push(missing);
            }
        }
    }
    let applies = |secret: &Value| {
        let text = |key: &str| secret.get(key).and_then(Value::as_str);
        let source = sources.iter().find(|(s, _)| Some(s.id.as_str()) == text("id"));
        source.is_none_or(|(s, m)| m.applies(text("key").unwrap_or_default(), &s.settings))
    };
    for secret in secrets.items().iter().filter(|s| s.get("set") == Some(&Value::Bool(false)) && applies(s)) {
        let mut missing = item("secret");
        for key in ["id", "key", "label", "token"] {
            missing.set(key, secret.get(key).cloned().unwrap_or(Value::Nil));
        }
        if secret.get("sensitive") == Some(&Value::Bool(true)) {
            missing.set("sensitive", true);
        }
        out.push(missing);
    }
    out
}

/// The source ids whose kept data must be dropped when a scene's sources go from
/// `old` to `new` (secrets are not dropped: see [`crate::secrets`]): what is kept
/// under an id belongs to one script talking to one set of addresses. An id is listed if it is gone, if it is new,
/// if it names another script, or if the hosts of its `site` settings changed (or
/// its manifest can no longer be read). Otherwise one source's private data would
/// follow the id to another script that can use the network.
pub fn sources_to_reset(old: &[SourceSpec], new: &[SourceSpec], manifests: Manifests) -> Vec<String> {
    let hosts = |s: &SourceSpec| -> Option<Vec<String>> {
        let manifest = Manifest::parse(&manifests(&s.script)?).ok()?;
        Some(manifest.site_hosts(&manifest.resolve(&s.settings)))
    };
    let unchanged = |a: &SourceSpec, b: &SourceSpec| {
        a.script == b.script && matches!((hosts(a), hosts(b)), (Some(x), Some(y)) if x == y)
    };
    let mut out: Vec<String> =
        old.iter().filter(|a| !new.iter().any(|b| a.id == b.id && unchanged(a, b))).map(|a| a.id.clone()).collect();
    out.extend(new.iter().filter(|b| !old.iter().any(|a| a.id == b.id)).map(|b| b.id.clone()));
    out
}

/// Gives the sources of `into` the settings that the same ones, by id and script, have in `from`:
/// for a change meant for every saved scene. Says whether any changed.
pub fn take_settings(into: &mut [SourceSpec], from: &[SourceSpec]) -> bool {
    let mut changed = false;
    for source in into {
        let same = from.iter().find(|s| s.id == source.id && s.script == source.script);
        if let Some(new) = same.filter(|new| new.settings != source.settings) {
            source.settings = new.settings.clone();
            changed = true;
        }
    }
    changed
}

/// How many scenes a device keeps, switched with its buttons.
pub const SCENE_SLOTS: usize = 5;

/// The sources of all saved scenes together, each id once. Scenes share a source's data by
/// its id, so an id must be the same script with the same settings in each.
pub fn merge_sources(scenes: &[Vec<SourceSpec>]) -> Result<Vec<SourceSpec>, String> {
    let mut all: Vec<SourceSpec> = Vec::new();
    for source in scenes.iter().flatten() {
        match all.iter().find(|s| s.id == source.id) {
            None => all.push(source.clone()),
            Some(s) if s.script == source.script && s.settings == source.settings => {}
            Some(_) => {
                return Err(format!("another saved scene uses the source id \"{}\" differently: rename one", source.id))
            }
        }
    }
    Ok(all)
}

/// A scene with a source under the name it had before: `bin-weeks`, for typed-in bin days, is now a
/// mode of `bin-days`. `None` when there is none.
pub fn use_current_sources(scene: &Value) -> Option<Value> {
    let is_old = |s: &Value| s.get("script").and_then(Value::as_str) == Some("../sources/bin-weeks.lua");
    let sources = scene.get("sources")?.items();
    if !sources.iter().any(is_old) {
        return None;
    }
    let renewed = |s: &Value| {
        let mut s = s.clone();
        if is_old(&s) {
            s.set("script", "../sources/bin-days.lua");
            if let Some(settings @ Value::Map(_)) = s.get("settings").filter(|given| given.get("day").is_some()) {
                let mut settings = settings.clone();
                settings.set("mode", "Type them in");
                s.set("settings", settings);
            }
        }
        s
    };
    let mut out = scene.clone();
    out.set("sources", Value::List(sources.iter().map(renewed).collect()));
    Some(out)
}

/// The Lua source that fetches the forecast, and the id a scene gives it when it adds one.
pub const FORECAST_SCRIPT: &str = "../sources/open-meteo.lua";
pub const FORECAST_ID: &str = "forecast";

/// A scene from before the forecast was fetched in Lua, with each widget input that read the
/// device's "weather" (by a link, or by its name in a widget with no links) linked to a
/// forecast source instead: the scene's own, or one added at the device's location. `None`
/// when nothing reads the built-in forecast.
pub fn use_forecast_source(scene: &Value, manifests: Manifests) -> Option<Value> {
    let Value::Map(_) = scene else { return None };
    let widgets = scene.get("widgets")?.items();
    // Each widget's inputs as they would be read: (name, target, accepts).
    let wanted: Vec<Vec<(String, Option<String>, String)>> = widgets
        .iter()
        .map(|w| {
            let script = w.get("script").and_then(Value::as_str).unwrap_or("");
            let inputs = manifests(script).and_then(|text| Manifest::parse(&text).ok()).map(|m| m.inputs).unwrap_or_default();
            let links = w.get("inputs");
            let implicit = !matches!(links, Some(Value::Map(entries)) if !entries.is_empty());
            inputs
                .into_iter()
                .map(|input| {
                    let linked = links.and_then(|l| l.get(&input.name)).and_then(Value::as_str).map(String::from);
                    let by_name = BUILTIN_SLOTS.iter().any(|(n, _)| *n == input.name);
                    let target = linked.or_else(|| (implicit && by_name).then(|| input.name.clone()));
                    (input.name, target, input.accepts)
                })
                .collect()
        })
        .collect();
    let reads_builtin = |(_, target, accepts): &(String, Option<String>, String)| {
        target.as_deref() == Some("weather") && accepts == "weather/1"
    };
    if !wanted.iter().flatten().any(reads_builtin) {
        return None;
    }
    let mut out = scene.clone();
    let mut sources: Vec<Value> = scene.get("sources").map(|s| s.items().to_vec()).unwrap_or_default();
    let id = match sources.iter().find(|s| s.get("script").and_then(Value::as_str) == Some(FORECAST_SCRIPT)) {
        Some(found) => found.get("id").and_then(Value::as_str).unwrap_or(FORECAST_ID).to_string(),
        None => {
            let taken = |id: &str| sources.iter().any(|s| s.get("id").and_then(Value::as_str) == Some(id));
            let id = (1..).map(|n| if n == 1 { FORECAST_ID.to_string() } else { format!("{FORECAST_ID}{n}") }).find(|id| !taken(id)).unwrap();
            let mut source = Value::map();
            source.set("id", id.as_str()).set("script", FORECAST_SCRIPT).set("settings", Value::map());
            sources.push(source);
            id
        }
    };
    let new_widgets: Vec<Value> = widgets
        .iter()
        .zip(&wanted)
        .map(|(w, inputs)| {
            if !inputs.iter().any(reads_builtin) {
                return w.clone();
            }
            // Every link written out, so the widget no longer depends on reading by name.
            let mut links = Value::map();
            for item @ (name, target, _) in inputs {
                match target {
                    _ if reads_builtin(item) => links.set(name, id.as_str()),
                    Some(t) => links.set(name, t.as_str()),
                    None => continue,
                };
            }
            let mut w = w.clone();
            w.set("inputs", links);
            w
        })
        .collect();
    out.set("sources", Value::List(sources)).set("widgets", Value::List(new_widgets));
    Some(out)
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

/// The data a script asks for by name: every `slot("NAME")` (or single quotes) with the name
/// written out, once each, in the order first met. A name built at run time is not found.
pub fn reads(source: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find("slot(") {
        rest = &rest[at + 5..];
        let call = rest.trim_start();
        let Some(quote) = call.chars().next().filter(|c| *c == '"' || *c == '\'') else { continue };
        let name: String = call[1..].chars().take_while(|c| *c != quote).collect();
        let closed = call[1 + name.len()..].starts_with(quote);
        let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if closed && plain && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// What the editor shows about a widget: its name, what it does, the smallest
/// size, the data it reads straight from the device (`reads`; what it draws from a linked source
/// is in `inputs`) and the controls for its settings. A manifest that does not read is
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
    let direct: Vec<Value> =
        reads(source).into_iter().filter(|name| !parsed.inputs.iter().any(|i| &i.name == name)).map(Value::from).collect();
    item.set(
        "min_size",
        vec![
            Value::from(parsed.smallest_cells(BLOCK).0 as i64),
            Value::from(parsed.smallest_cells(BLOCK).1 as i64),
        ],
    )
        .set("settings", parsed.describe())
        .set("inputs", parsed.describe_inputs())
        .set("reads", direct);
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
    let hosts: Vec<Value> = parsed.hosts.iter().map(|h| Value::from(h.as_str())).collect();
    item.set("provides", parsed.provides.clone())
        .set("settings", parsed.describe())
        .set("hosts", hosts)
        .set("private", parsed.private)
        .set("location", parsed.location)
        .set("push", parsed.push);
    if let Some(when) = &parsed.hosts_when {
        item.set("hosts_when", crate::manifest::describe_when(when));
    }
    if let Some(title) = &parsed.title {
        item.set("title", title.as_str());
    }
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
        .map(|s| {
            let every = s.every_minutes.map(|m| format!(", \"every_minutes\": {m}")).unwrap_or_default();
            format!("    {{ \"id\": \"{}\", \"script\": \"{}\"{every}{} }}", s.id, s.script, settings_text(&s.settings))
        })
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
            let border = if p.border.is_empty() { String::new() } else { format!(", \"border\": \"{}\"", p.border) };
            format!(
                "    {{ \"script\": \"{}\", \"at\": [{}, {}], \"size\": [{}, {}]{inputs}{border}{} }}",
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
        return format!("{{\n  \"grid\": [{CELL_W}, {CELL_H}],\n{sources}  \"widgets\": []\n}}\n");
    }
    format!("{{\n  \"grid\": [{CELL_W}, {CELL_H}],\n{sources}  \"widgets\": [\n{}\n  ]\n}}\n", widget_lines.join(",\n"))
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

/// `require(name)` in a scene: `(script, name)`, as what a script may load depends
/// on which script asks.
pub type SceneLibraries<'a> = &'a dyn Fn(&str, &str) -> Option<String>;

/// The built-in page widget: a QR code to the page app, added to the scene when server
/// mode is turned on (docs/app-contract.md, "Server mode").
pub const PAGE_WIDGET: &str = "../widgets/page.lua";

/// The `page` slot the page widget reads: `{on, title?, host?, path?, url?}`. `title` and
/// `path` are there with a page app in the scene, `host` and `url` once the device also
/// has an address (`host` is "192.0.2.7", or with a port).
pub fn page_slot(sources: &[SourceSpec], manifests: Manifests, on: bool, host: &str) -> Value {
    let mut slot = Value::map();
    slot.set("on", on);
    if !host.is_empty() {
        slot.set("host", host);
    }
    let app = sources.iter().find_map(|s| {
        let manifest = manifest_of(manifests, &s.script, &s.id).ok()?;
        manifest.pages.then(|| (s.id.as_str(), manifest.title.unwrap_or_else(|| s.id.clone())))
    });
    if let Some((id, title)) = app {
        let path = format!("/apps/{id}/");
        if !host.is_empty() {
            slot.set("url", format!("http://{host}{path}"));
        }
        slot.set("title", title).set("path", path);
    }
    slot
}

/// The scene with the page widget in a free cell, the one nearest the bottom right;
/// `None` if nothing is to be added: no page app, the widget is there already, no cell is
/// free, or the scene would no longer fit in storage.
pub fn add_page_widget(sources: &[SourceSpec], placed: &[Placed], manifests: Manifests) -> Option<Vec<Placed>> {
    let serves = |s: &SourceSpec| manifest_of(manifests, &s.script, &s.id).is_ok_and(|m| m.pages);
    if !sources.iter().any(serves) || placed.iter().any(|p| p.script == PAGE_WIDGET) {
        return None;
    }
    // A free block of 5 x 5 cells (200 x 120 pixels), the last one in reading order.
    let free = |column: usize, row: usize| {
        !placed.iter().any(|p| {
            p.at.0 < column + BLOCK && column < p.at.0 + p.size.0 && p.at.1 < row + BLOCK && row < p.at.1 + p.size.1
        })
    };
    let at = (0..COLUMNS / BLOCK * ROWS / BLOCK)
        .rev()
        .map(|i| (i % (COLUMNS / BLOCK) * BLOCK, i / (COLUMNS / BLOCK) * BLOCK))
        .find(|&(column, row)| free(column, row))?;
    let mut out = placed.to_vec();
    out.push(Placed { script: PAGE_WIDGET.into(), at, size: (BLOCK, BLOCK),
        settings: Value::map(),
        inputs: Vec::new(),
        border: String::new(),
    });
    (format_scene(sources, &out).len() <= MAX_SCENE_BYTES).then_some(out)
}

/// With server mode on (`slot("page").on`) and no page widget on the screen, draws a small
/// mark in the bottom right corner, so it always shows that the device takes input.
/// [`draw`] does this; a host drawing a full-screen layout calls it with `placed` empty.
pub fn mark_serving(frame: &mut [u8], placed: &[Placed], slots: &Value) {
    let on = matches!(slots.get("page").and_then(|page| page.get("on")), Some(Value::Bool(true)));
    if !on || placed.iter().any(|p| p.script == PAGE_WIDGET) {
        return;
    }
    // A square with a square in it, on a white rim so it shows on black too.
    let mut canvas = Canvas::planes(frame);
    canvas.fill_rect(784, 464, 16, 16, White);
    canvas.fill_rect(786, 466, 12, 12, Black);
    canvas.fill_rect(788, 468, 8, 8, White);
    canvas.fill_rect(790, 470, 4, 4, Black);
}

/// The host's border: a black line, 2 pixels wide, along the named edges of a
/// widget's box, over the outermost pixels of the box.
fn draw_border(frame: &mut [u8], p: &Placed, box_w: usize, box_h: usize) {
    if p.border == "round" {
        let (x, y) = ((p.at.0 * CELL_W) as i32, (p.at.1 * CELL_H) as i32);
        draw_round_box(&mut Canvas::planes(frame), x, y, box_w as i32, box_h as i32);
        return;
    }
    let [top, bottom, left, right] = border_edges(&p.border);
    if !(top || bottom || left || right) {
        return;
    }
    let (x0, y0) = (p.at.0 * CELL_W, p.at.1 * CELL_H);
    let mut canvas = Canvas::planes(frame);
    let (w, h) = (box_w as i32, box_h as i32);
    let (x, y) = (x0 as i32, y0 as i32);
    if top {
        canvas.rect(x, y, w, 2, Black);
    }
    if bottom {
        canvas.rect(x, y + h - 2, w, 2, Black);
    }
    if left {
        canvas.rect(x, y, 2, h, Black);
    }
    if right {
        canvas.rect(x + w - 2, y, 2, h, Black);
    }
}

/// Corner radius of a "round" border.
const ROUND: i32 = 10;

/// A 2 pixel rounded rectangle over the outermost pixels of the box.
fn draw_round_box(canvas: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    let r = ROUND.min(w / 2).min(h / 2);
    canvas.fill_rect(x + r, y, w - 2 * r, 2, Black);
    canvas.fill_rect(x + r, y + h - 2, w - 2 * r, 2, Black);
    canvas.fill_rect(x, y + r, 2, h - 2 * r, Black);
    canvas.fill_rect(x + w - 2, y + r, 2, h - 2 * r, Black);
    // The corners: pixels whose centre is 2 pixels or less inside the circle. Doubled
    // coordinates keep this in whole numbers.
    for j in 0..r {
        for i in 0..r {
            let (dx, dy) = (2 * (r - i) - 1, 2 * (r - j) - 1);
            let d = dx * dx + dy * dy;
            if d <= 4 * r * r && d > 4 * (r - 2) * (r - 2) {
                for (px, py) in [(x + i, y + j), (x + w - 1 - i, y + j), (x + i, y + h - 1 - j), (x + w - 1 - i, y + h - 1 - j)] {
                    canvas.fill_rect(px, py, 1, 1, Black);
                }
            }
        }
    }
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
    libraries: Option<SceneLibraries>,
) -> Outcome {
    // One screen, or two: the frame and its tone plane (docs/grey.md).
    assert!(frame.len() == FRAME_BYTES || frame.len() == 2 * FRAME_BYTES);
    frame.fill(0xFF);
    let mut total = Outcome { ok: true, ..Default::default() };
    let mut own = vec![0xFF; frame.len()];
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
                let find = |library: &str| libraries.and_then(|find| find(&p.script, library));
                run_widget(&lua, &name, &mut own, &own_slots, &settings, context, limits, Some(&find))
            }
            None => Outcome {
                error: if package.is_some() { "package not on this device" } else { "no such widget" }.into(),
                ..Default::default()
            },
        };
        if !outcome.ok {
            own.fill(0xFF);
            let mut canvas = Canvas::planes(&mut own);
            canvas.rect(0, 0, box_w as i32, box_h as i32, Black);
            if let Some(font) = find_font("sans18") {
                let message = format!("{name}: {}", outcome.error);
                canvas.text(font, 6, 6, &message, Black, Align::Left, box_w as i32 - 12);
            }
            total.ok = false;
            total.error.push_str(&format!("{name}: {}\n", outcome.error));
        }
        // A linked input's name stands for what it is linked to.
        for name in &outcome.read {
            let target = p.inputs.iter().find(|(input, _)| input == name).map_or(name, |(_, target)| target);
            if !total.read.contains(target) {
                total.read.push(target.clone());
            }
        }
        for line in outcome.log.lines() {
            total.log.push_str(&format!("{name}: {line}\n"));
        }
        total.milliseconds += outcome.milliseconds;
        total.peak_memory = total.peak_memory.max(outcome.peak_memory);
        // Copy the box: cells are whole bytes wide (200 pixels = 25 bytes).
        let row_bytes = 800 / 8;
        let (x0, y0) = (p.at.0 * CELL_W / 8, p.at.1 * CELL_H);
        for plane in (0..frame.len()).step_by(FRAME_BYTES) {
            for y in 0..box_h {
                let from = plane + y * row_bytes;
                let to = plane + (y0 + y) * row_bytes + x0;
                frame[to..to + box_w / 8].copy_from_slice(&own[from..from + box_w / 8]);
            }
        }
        draw_border(frame, p, box_w, box_h);
    }
    mark_serving(frame, placed, slots);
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
    fn a_scene_may_set_how_often_a_source_fetches() {
        let scene = |every: &str| {
            from_json(&format!(r#"{{"sources":[{{"id":"f","script":"../sources/open-meteo.lua"{every}}}],"widgets":[]}}"#))
                .unwrap()
        };
        let own = parse_sources(&scene("")).unwrap();
        assert_eq!(own[0].every(30, 10), (30, 10), "the source's own, without one");
        let set = parse_sources(&scene(r#","every_minutes":180"#)).unwrap();
        assert_eq!(set[0].every(30, 10), (180, 10));
        assert_eq!(parse_sources(&scene(r#","every_minutes":5"#)).unwrap()[0].every(30, 10), (5, 5));
        for bad in ["1", "2000", "\"3h\"", "2.5"] {
            assert!(parse_sources(&scene(&format!(r#","every_minutes":{bad}"#))).is_err(), "{bad}");
        }
        assert!(format_scene(&set, &[]).contains(r#""every_minutes": 180"#), "kept when written");
    }

    #[test]
    fn the_status_bar_takes_the_bottom_row_and_the_first_weather_source() {
        let kinds = |script: &str| match script {
            "../sources/feed.lua" => Some(r#"{ "provides": "feed-items/1" }"#.to_string()),
            "../sources/open-meteo.lua" => Some(r#"{ "provides": "weather/1" }"#.to_string()),
            _ => None,
        };
        let source = |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map(), every_minutes: None };
        let sources = [source("news", "../sources/feed.lua"), source("forecast", "../sources/open-meteo.lua")];
        let bar = status_bar(&sources, &kinds);
        assert_eq!((bar.at, bar.size), ((0, ROWS - 1), (COLUMNS, 1)));
        assert_eq!(bar.inputs, vec![("weather".to_string(), "forecast".to_string())]);
        assert!(status_bar(&sources[..1], &kinds).inputs.is_empty(), "no weather: nothing linked");
    }

    #[test]
    fn the_status_bar_shortens_what_reaches_the_bottom() {
        let scene = placed(
            r#"{ "grid": [40, 24], "widgets": [
            { "script": "../widgets/clock.lua", "at": [0, 0], "size": [20, 10] },
            { "script": "../widgets/days.lua", "at": [0, 10], "size": [10, 10] },
            { "script": "../widgets/status.lua", "at": [10, 19], "size": [10, 1] } ] }"#,
        );
        let with = with_status_bar(&scene, &[], &manifests);
        let sizes: Vec<_> = with.iter().map(|p| p.size).collect();
        assert_eq!(sizes, [(20, 10), (10, 9), (10, 1), (COLUMNS, 1)], "one row high: kept, and covered");
        assert_eq!(with.last().unwrap().script, STATUS_BAR_SCRIPT);
    }

    #[test]
    fn reports_the_slots_a_scene_reads() {
        let source = |script: &str| {
            Some(match script {
                "a" => "function render() slot('weather') slot('weather') slot('nothing') end".to_string(),
                _ => "function render() slot('events') end".to_string(),
            })
        };
        let widget = |script: &str, at, inputs: Vec<(String, String)>| Placed {
            script: script.into(),
            at: (at, 0),
            size: (1, 1),
            settings: Value::map(),
            inputs,
            border: String::new(),
        };
        let placed = [widget("a", 0, Vec::new()), widget("b", 1, vec![("events".into(), "cal".into())])];
        let mut frame = vec![0; FRAME_BYTES];
        let (slots, data) = (Value::map(), Value::map());
        let outcome =
            draw(&placed, &mut frame, &slots, &data, Context::default(), Limits::default(), &source, &|_| None, None);
        assert!(outcome.ok, "{}", outcome.error);
        assert_eq!(outcome.read, ["weather", "nothing", "cal"]);
    }

    #[test]
    fn settings_round_trip_through_the_scene_file() {
        let scene = placed(
            r#"{"widgets":[{"script":"../widgets/days.lua","at":[0,0],"size":[2,1],"settings":{"days":3,"title":"Hi"}},
                {"script":"../widgets/clock.lua","at":[2,0],"size":[1,1]}]}"#,
        );
        assert_eq!(scene[1].settings, Value::map());
        let text = format(&scene);
        assert!(text.contains(r#""size": [10, 5], "settings": { "days": 3, "title": "Hi" } }"#), "{text}");
        assert!(!text.contains("clock.lua\", \"at\": [10, 0], \"size\": [5, 5], \"settings\""), "{text}");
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
            (r#"{"script":"../widgets/days.lua","at":[0,0],"size":[1,1]}"#, "needs at least 400 x 120 pixels"),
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
        assert_eq!(info.get("min_size").unwrap().items(), [Value::Int(10), Value::Int(5)]);
        let settings = info.get("settings").unwrap().items();
        assert_eq!(settings.len(), 2);
        assert_eq!(settings[0].get("type").and_then(Value::as_str), Some("number"));
        assert_eq!(settings[0].get("max").and_then(Value::as_int), Some(6));
        let none = widget_info("clock", "", None);
        assert_eq!(none.get("settings").unwrap().items().len(), 0);
        assert_eq!(none.get("min_size").unwrap().items(), [Value::Int(5), Value::Int(5)]);
        let bad = widget_info("x", "", Some("{ nope"));
        assert!(bad.get("problem").is_some() && bad.get("settings").unwrap().items().is_empty());
    }

    #[test]
    fn finds_the_data_a_script_reads() {
        let lua = "local a = slot(\"weather\")\nlocal b = slot( 'cal' ) or slot(\"weather\")\nlocal c = slot(name)\n\
                   local d = slot(\"two words\") + slot(\"\") + slot(\"open\n-- slot(\"late\")";
        assert_eq!(reads(lua), ["weather", "cal", "late"]);
        assert!(reads("").is_empty() && reads("slot(").is_empty() && reads("slot(\"x").is_empty());
        // What a widget draws from a linked input is not a read of the device's own data.
        let manifest = r#"{ "inputs": [{ "name": "news", "label": "Feed", "accepts": "feed-items/1" }] }"#;
        let info = widget_info("headlines", "local n = slot(\"news\")\nlocal w = slot(\"weather\")", Some(manifest));
        assert_eq!(info.get("reads").unwrap().items(), [Value::from("weather")]);
        let source = source_info("feed", "", Some(r#"{ "provides": "feed-items/1", "hosts": ["a.example.com"], "private": true }"#));
        assert_eq!(source.get("hosts").unwrap().items(), [Value::from("a.example.com")]);
        assert_eq!(source.get("private"), Some(&Value::Bool(true)));
    }

    #[test]
    fn borders_are_parsed_kept_and_drawn_by_the_host() {
        let scene = from_json(
            r#"{"widgets":[{"script":"../widgets/a.lua","at":[1,1],"size":[2,1],"border":"top,bottom"}]}"#,
        )
        .unwrap();
        let placed = parse(&scene).unwrap();
        assert_eq!(placed[0].border, "top,bottom");
        assert!(format(&placed).contains("\"border\": \"top,bottom\""));
        for bad in ["\"sides\"", "\"top,diagonal\"", "3"] {
            let text = format!(r#"{{"widgets":[{{"script":"../widgets/a.lua","at":[0,0],"size":[1,1],"border":{bad}}}]}}"#);
            assert!(parse(&from_json(&text).unwrap()).unwrap_err().contains("border"), "{bad}");
        }
        let mut frame = vec![0xFF; FRAME_BYTES];
        let source = |_: &str| Some("function render() end".to_string());
        draw(&placed, &mut frame, &Value::map(), &Value::map(), Context::default(), Limits::default(), &source,
            &|_| None, None);
        let black = |x: usize, y: usize| frame[y * 100 + x / 8] & (0x80 >> (x % 8)) == 0;
        assert!(black(250, 120) && black(250, 121) && black(250, 239)); // the top and bottom lines
        assert!(!black(250, 130) && !black(200, 180)); // nothing inside, none at the sides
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
        let expected = "{\n  \"grid\": [40, 24],\n  \"sources\": [\n    { \"id\": \"inventory\", \"script\": \"../sources/inventory.lua\", \"settings\": { \"low_at\": 3 } }\n  ],\n  \"widgets\": [\n    { \"script\": \"../widgets/stock.lua\", \"at\": [0, 0], \"size\": [10, 10], \"inputs\": { \"stock\": \"inventory\" } },\n    { \"script\": \"../widgets/forecast.lua\", \"at\": [10, 0], \"size\": [10, 5], \"inputs\": { \"forecast\": \"weather\" } }\n  ]\n}\n";
        assert_eq!(written, expected);
        assert_eq!(scene_parts(&written), (sources.clone(), placed.clone()));
        // Without sources the older form is unchanged.
        assert_eq!(format(&placed[..0]), "{\n  \"grid\": [40, 24],\n  \"widgets\": []\n}\n");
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
    fn server_mode_shows_a_page_widget_or_a_mark() {
        let manifests = |script: &str| match script {
            "app.lua" => Some(r#"{"pages":true,"fetch":false,"title":"Shed"}"#.to_string()),
            "push.lua" => Some(r#"{"push":true,"fetch":false}"#.to_string()),
            _ => None,
        };
        let source =
            |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map(), every_minutes: None };
        let app = [source("push", "push.lua"), source("list", "app.lua")];
        assert_eq!(
            to_json(&page_slot(&app, &manifests, true, "192.0.2.7")),
            r#"{"on":true,"host":"192.0.2.7","url":"http://192.0.2.7/apps/list/","title":"Shed","path":"/apps/list/"}"#
        );
        assert_eq!(to_json(&page_slot(&app, &manifests, false, "")), r#"{"on":false,"title":"Shed","path":"/apps/list/"}"#);
        assert_eq!(to_json(&page_slot(&app[..1], &manifests, true, "")), r#"{"on":true}"#);

        let widget = |at: (usize, usize), size: (usize, usize)| Placed {
            script: "w.lua".into(),
            at,
            size,
            settings: Value::map(),
            inputs: Vec::new(),
            border: String::new(),
        };
        let some = [widget((0, 0), (20, 15)), widget((15, 15), (5, 5))];
        let added = add_page_widget(&app, &some, &manifests).unwrap();
        assert_eq!((added.len(), added[2].script.as_str(), added[2].at, added[2].size), (3, PAGE_WIDGET, (10, 15), (5, 5)));
        assert!(add_page_widget(&app, &added, &manifests).is_none(), "once");
        assert!(add_page_widget(&app, &[widget((0, 0), (20, 20))], &manifests).is_none(), "no room");
        assert!(add_page_widget(&app[..1], &some, &manifests).is_none(), "no page app");

        let marked = |placed: &[Placed], on: bool| {
            let mut slots = Value::map();
            slots.set("page", page_slot(&app, &manifests, on, ""));
            let mut frame = vec![0xFF; FRAME_BYTES];
            mark_serving(&mut frame, placed, &slots);
            frame.iter().any(|&b| b != 0xFF)
        };
        assert!(marked(&some, true) && marked(&[], true));
        assert!(!marked(&some, false), "off");
        assert!(!marked(&added, true), "the widget shows it");
    }

    #[test]
    fn a_device_serves_one_page_app() {
        let manifests = |script: &str| match script {
            "pages-a.lua" | "pages-b.lua" => Some(r#"{"pages":true,"fetch":false}"#.to_string()),
            "fetching.lua" => Some(r#"{"provides":"a/1"}"#.to_string()),
            _ => None,
        };
        let source =
            |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map(), every_minutes: None };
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
            |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map(), every_minutes: None };
        let widget = |target: &str| Placed {
            script: "w.lua".into(),
            at: (0, 0),
            size: (1, 1),
            settings: Value::map(),
            inputs: vec![("x".into(), target.into())],
            border: String::new(),
        };
        let sources = [source("s", "secret.lua"), source("o", "open.lua")];
        assert!(reads_private(&sources, &[widget("s")], &manifests));
        assert!(!reads_private(&sources, &[widget("o")], &manifests), "a source that is not private");
        assert!(!reads_private(&sources, &[], &manifests), "no widget reads it");
        assert!(reads_private(&[], &[widget("cal")], &manifests), "the calendar is private");
        assert!(!reads_private(&[], &[widget("weather")], &manifests));
        assert!(!reads_private(&sources, &[widget("nope")], &manifests), "an unknown link reads nothing");
    }

    #[test]
    fn what_is_kept_for_a_source_does_not_follow_its_id_elsewhere() {
        let manifests = |script: &str| match script {
            "../sources/home.lua" => Some(
                r#"{"provides":"r/1","settings":[
                {"key":"url","label":"Address","type":"site","default":""},
                {"key":"token","label":"Token","type":"secret_text"},
                {"key":"name","label":"Name","type":"text","default":""}]}"#
                    .to_string(),
            ),
            "../sources/other.lua" => Some(r#"{"provides":"r/1"}"#.to_string()),
            _ => None,
        };
        let source = |id: &str, script: &str, settings: &str| SourceSpec {
            id: id.into(),
            script: script.into(),
            settings: from_json(settings).unwrap(),
            every_minutes: None,
        };
        let home = |settings: &str| source("home", "../sources/home.lua", settings);
        let a = home(r#"{"url":"https://a.example.com/x","name":"one"}"#);
        let reset = |old: &[SourceSpec], new: &[SourceSpec]| sources_to_reset(old, new, &manifests);
        let old = std::slice::from_ref(&a);
        assert!(reset(old, old).is_empty(), "saving the same scene again keeps everything");
        // Another path on the same server, or another setting: the same place gets the token.
        assert!(reset(old, &[home(r#"{"url":"https://a.example.com/y","name":"two"}"#)]).is_empty());
        for (new, why) in [
            (home(r#"{"url":"https://b.example.com/x"}"#), "another server"),
            (home("{}"), "the address removed"),
            (source("home", "../sources/other.lua", "{}"), "another script"),
            (source("home", "package:home/source", "{}"), "a package with the same id"),
        ] {
            assert_eq!(reset(old, std::slice::from_ref(&new)), ["home"], "{why}");
        }
        assert_eq!(reset(old, &[]), ["home"], "gone");
        assert_eq!(reset(&[], old), ["home"], "new: nothing left over is taken up");
        // A script whose manifest cannot be read any more (its package removed).
        let gone = source("p", "package:p/source", "{}");
        assert_eq!(reset(std::slice::from_ref(&gone), std::slice::from_ref(&gone)), ["p"]);
    }

    #[test]
    fn saved_scenes_share_a_source_only_when_it_is_the_same() {
        let spec = |id: &str, script: &str| SourceSpec { id: id.into(), script: script.into(), settings: Value::map(), every_minutes: None };
        let mut other = vec![spec("a", "x"), spec("b", "y")];
        let mut new = vec![spec("a", "x"), spec("b", "z")];
        for source in &mut new {
            source.settings.set("k", "v");
        }
        assert!(merge_sources(&[new.clone(), other.clone()]).is_err());
        assert!(take_settings(&mut other, &new) && !take_settings(&mut other.clone(), &new));
        // The same id for another script is another source.
        assert_eq!((other[0].settings.get("k").is_some(), other[1].settings.get("k").is_some()), (true, false));
        let both = merge_sources(&[vec![spec("a", "x")], vec![spec("a", "x"), spec("b", "y")]]).unwrap();
        assert_eq!(both.len(), 2);
        assert!(merge_sources(&[vec![spec("a", "x")], vec![spec("a", "y")]]).is_err());
    }

    #[test]
    fn a_scene_reading_the_built_in_forecast_gets_the_forecast_source() {
        let manifests = |script: &str| match script {
            "../widgets/now.lua" => Some(r#"{"inputs":[{"name":"weather","label":"W","accepts":"weather/1"}]}"#.to_string()),
            "../widgets/both.lua" => Some(
                r#"{"inputs":[{"name":"weather","label":"W","accepts":"weather/1"},{"name":"cal","label":"C","accepts":"calendar/1"}]}"#
                    .to_string(),
            ),
            _ => None,
        };
        let old = from_json(
            r#"{"widgets":[{"script":"../widgets/now.lua","at":[0,0],"size":[1,1]},
                {"script":"../widgets/both.lua","at":[1,0],"size":[1,1]},
                {"script":"../widgets/clock.lua","at":[2,0],"size":[1,1]}]}"#,
        )
        .unwrap();
        let new = use_forecast_source(&old, &manifests).unwrap();
        let sources = new.get("sources").unwrap().items();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].get("script").and_then(Value::as_str), Some(FORECAST_SCRIPT));
        let widgets = new.get("widgets").unwrap().items();
        let link = |i: usize, name: &str| widgets[i].get("inputs").and_then(|l| l.get(name)).and_then(Value::as_str);
        assert_eq!((link(0, "weather"), link(1, "weather"), link(1, "cal")), (Some("forecast"), Some("forecast"), Some("cal")));
        assert!(widgets[2].get("inputs").is_none());
        // Once moved, nothing is left to move.
        assert!(use_forecast_source(&new, &manifests).is_none());
    }

    #[test]
    fn typed_in_bin_days_from_before_become_a_mode() {
        let old = from_json(
            r#"{"grid":[40,24],"sources":[{"id":"bins","script":"../sources/bin-weeks.lua","settings":{"day":"Tuesday"}},
                {"id":"b2","script":"../sources/bin-weeks.lua"}],"widgets":[]}"#,
        )
        .unwrap();
        let new = use_current_sources(&old).unwrap();
        let sources = parse_sources(&new).unwrap();
        assert!(sources.iter().all(|s| s.script == "../sources/bin-days.lua"));
        assert_eq!(to_json(&sources[0].settings), r#"{"day":"Tuesday","mode":"Type them in"}"#);
        assert_eq!(sources[1].settings.get("mode"), None);
        assert_eq!(use_current_sources(&new), None);
    }

    #[test]
    fn a_secret_of_another_mode_is_not_to_do() {
        let manifests = |_: &str| {
            Some(include_str!("../../../layouts/sources/bin-days.json").to_string())
        };
        let secrets = from_json(r#"[{"id":"bins","key":"address","label":"A","token":true,"set":false}]"#).unwrap();
        for (mode, missing) in [("", 0), (r#","settings":{"mode":"Type them in"}"#, 0), (r#","settings":{"mode":"Look up my address"}"#, 1)] {
            let scene = format!(r#"{{"sources":[{{"id":"bins","script":"../sources/bin-days.lua"{mode}}}],"widgets":[]}}"#);
            let sources = parse_sources(&from_json(&scene).unwrap()).unwrap();
            let given = Given { wifi: true, location: true, calendar: true };
            let left = todo(&sources, &[], &secrets, given, &manifests);
            let is = |what: &str| left.iter().filter(|t| t.get("what").and_then(Value::as_str) == Some(what)).count();
            // Only the way to get them is asked for until it is chosen.
            assert_eq!((is("secret"), is("choice")), (missing, usize::from(mode.is_empty())), "{mode}");
            if mode.is_empty() {
                assert_eq!(left[0].get("kind").and_then(Value::as_str), Some("bin-days/1"));
            }
        }
    }
}
