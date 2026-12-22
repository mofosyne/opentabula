//! `opentabula-emu gallery layouts/gallery.json -o DIR`: one picture of each built-in widget at
//! a few box sizes, drawn with made-up data, and `DIR/index.json` describing them. The website's
//! widget page is these; nothing here is kept in the repository.

use std::path::Path;

use opentabula_core::canvas::FRAME_BYTES;
use opentabula_core::json::{from_json, to_json};
use opentabula_core::png::encode_region;
use opentabula_core::slots::Value;
use opentabula_script::scene;

use crate::{draw_scene_value, slots, Options};

/// One grid cell is 200 x 120 pixels.
const CELL: (u32, u32) = (200, 120);

pub fn gallery(options: &Options) -> Result<bool, String> {
    let out = options.out.as_ref().ok_or("gallery needs -o DIR")?;
    let count = write(options, out)?;
    println!("{count} pictures in {}", out.display());
    Ok(true)
}

/// Draws every picture into `out` and writes the index. Returns how many pictures.
fn write(options: &Options, out: &Path) -> Result<usize, String> {
    let list_path = &options.layout;
    let text = std::fs::read_to_string(list_path).map_err(|e| format!("{}: {e}", list_path.display()))?;
    let list = from_json(&text).ok_or(format!("{}: not JSON", list_path.display()))?;
    let layouts = list_path.parent().unwrap_or(Path::new("."));
    // Scripts are named from the scenes folder, as in a scene file.
    let base = layouts.join("scenes");
    let widgets = crate::editor::widgets(&base.join("gallery.json"));
    let mut options = options.clone();
    if options.slots.is_none() {
        options.slots = Some(layouts.join("../tests/fixtures/gallery-slots.json"));
    }
    let slots = slots(&options)?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (mut index, mut count) = (Vec::new(), 0);
    for entry in list.items() {
        let id = entry.get("widget").and_then(Value::as_str).ok_or("an entry has no \"widget\"")?;
        let source = widgets.iter().find(|(name, _)| name == id).map(|(_, text)| text.as_str());
        let source = source.ok_or(format!("{id}: not in layouts/widgets"))?;
        let mut pictures = Vec::new();
        for size in entry.get("sizes").map(Value::items).unwrap_or_default() {
            let at = |i: usize| size.items().get(i).and_then(Value::as_int).filter(|n| (1..=4).contains(n));
            let (Some(w), Some(h)) = (at(0), at(1)) else {
                return Err(format!("{id}: a size is [columns, rows], each 1 to 4"));
            };
            let link = match entry.get("input").and_then(Value::as_str) {
                Some(input) => {
                    let from = entry.get("source").and_then(|s| s.get("id")).and_then(Value::as_str);
                    format!(r#","inputs":{{"{input}":"{}"}}"#, from.ok_or(format!("{id}: an input needs a source"))?)
                }
                None => String::new(),
            };
            let sources = entry.get("source").map(|s| format!(r#""sources":[{}],"#, to_json(s))).unwrap_or_default();
            let scene = from_json(&format!(
                r#"{{{sources}"widgets":[{{"script":"../widgets/{id}.lua","at":[0,0],"size":[{w},{h}]{link}}}]}}"#
            ))
            .ok_or(format!("{id}: the scene did not read"))?;
            let (frame, outcome) = draw_scene_value(&scene, &base, &options, &slots)?;
            if !outcome.ok {
                return Err(format!("{id} at {w} x {h}: {}", outcome.error));
            }
            let (width, height) = (w as u32 * CELL.0, h as u32 * CELL.1);
            // The gallery's pictures are black and white, as the device draws now.
            let png = encode_region(&frame[..FRAME_BYTES], 0, 0, width, height);
            let file = format!("{id}-{w}x{h}.png");
            std::fs::write(out.join(&file), png).map_err(|e| format!("{file}: {e}"))?;
            let mut picture = Value::map();
            picture.set("file", file).set("columns", w).set("rows", h);
            pictures.push(picture);
            count += 1;
        }
        let manifest = std::fs::read_to_string(layouts.join(format!("widgets/{id}.json"))).ok().and_then(|t| from_json(&t));
        let settings: Vec<Value> = manifest
            .as_ref()
            .and_then(|m| m.get("settings"))
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .map(|s| {
                let mut one = Value::map();
                one.set("label", s.get("label").and_then(Value::as_str).unwrap_or(""));
                if let Some(default) = s.get("default") {
                    one.set("default", default.clone());
                }
                one
            })
            .collect();
        let mut item = Value::map();
        item.set("id", id)
            .set("about", scene::about(source))
            .set("needs", entry.get("needs").cloned().unwrap_or(Value::Nil))
            .set("settings", settings)
            .set("pictures", pictures);
        index.push(item);
    }
    std::fs::write(out.join("index.json"), to_json(&Value::from(index))).map_err(|e| format!("index.json: {e}"))?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every widget in the gallery draws at every size listed, with something on it, and every
    /// widget in the folder is in the gallery.
    #[test]
    fn every_widget_draws_at_every_size() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let mut options = crate::parse_args(&["unused".to_string()]).unwrap();
        options.layout = root.join("layouts/gallery.json");
        let out = std::env::temp_dir().join(format!("opentabula-gallery-{}", std::process::id()));
        let count = write(&options, &out).unwrap();
        let index = from_json(&std::fs::read_to_string(out.join("index.json")).unwrap()).unwrap();
        let ids: Vec<&str> = index.items().iter().filter_map(|i| i.get("id").and_then(Value::as_str)).collect();
        let mut folder: Vec<String> = crate::editor::widgets(&root.join("layouts/scenes/x.json")).into_iter().map(|(n, _)| n).collect();
        folder.sort();
        let mut listed: Vec<&str> = ids.clone();
        listed.sort();
        assert_eq!(listed, folder, "layouts/gallery.json lists exactly the widgets in layouts/widgets");
        assert!(count >= ids.len());
        for item in index.items() {
            assert!(item.get("about").and_then(Value::as_str).is_some_and(|a| !a.is_empty()));
            for picture in item.get("pictures").unwrap().items() {
                let file = picture.get("file").and_then(Value::as_str).unwrap();
                let png = std::fs::read(out.join(file)).unwrap();
                // A blank picture (all white) has the same bytes after the header: look for ink.
                assert!(png.windows(8).any(|w| w != [0xFF; 8]) && png.len() > 100, "{file}");
                let ink = png[41..png.len() - 16].iter().filter(|&&b| b != 0xFF).count();
                assert!(ink > 20, "{file} is blank");
            }
        }
        std::fs::remove_dir_all(&out).ok();
    }
}
