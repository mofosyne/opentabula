//! Scenes: widgets placed on a 4 × 4 grid of 200 × 120 cells (layouts/README.md).
//! Shared by the emulator and the firmware, so both draw a scene the same way.

use opentabula_core::canvas::{Align, Black, Canvas, FRAME_BYTES};
use opentabula_core::font::find_font;
use opentabula_core::slots::Value;

use crate::{run_with_libraries, Context, Libraries, Limits, Outcome};

pub const GRID: usize = 4;
pub const CELL_W: usize = 200;
pub const CELL_H: usize = 120;
/// No more than the grid has cells.
pub const MAX_WIDGETS: usize = GRID * GRID;

/// One widget of a scene, checked: inside the grid, not overlapping others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// As the scene gives it, for example "../widgets/clock.lua".
    pub script: String,
    /// Column and row of the top left cell.
    pub at: (usize, usize),
    /// Columns and rows.
    pub size: (usize, usize),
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
        out.push(Placed { script: script.to_string(), at, size });
    }
    Ok(out)
}

/// A scene as the repository writes them: one widget per line.
pub fn format(placed: &[Placed]) -> String {
    let lines: Vec<String> = placed
        .iter()
        .map(|p| {
            format!(
                "    {{ \"script\": \"{}\", \"at\": [{}, {}], \"size\": [{}, {}] }}",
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
/// others still draw. The outcome sums the times and keeps the largest memory.
pub fn draw(
    placed: &[Placed],
    frame: &mut [u8],
    slots: &Value,
    context: Context,
    limits: Limits,
    source: &dyn Fn(&str) -> Option<String>,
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
                run_with_libraries(&lua, &name, &mut own, slots, context, limits, libraries)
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
