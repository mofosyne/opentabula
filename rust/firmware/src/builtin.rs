//! Widgets, libraries and scenes from `layouts/`, built into the firmware (see
//! build.rs). Packages loaded by URL come later (phase 4).

include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

fn find(table: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    table.iter().find(|(n, _)| *n == name).map(|(_, source)| *source)
}

/// A widget's Lua by its script path in a scene, "../widgets/NAME.lua".
pub fn widget(script: &str) -> Option<String> {
    opentabula_script::scene::widget_name(script).and_then(|name| find(WIDGETS, name)).map(String::from)
}

/// A widget's manifest (`layouts/widgets/NAME.json`) by its script path in a
/// scene; none for a widget without one.
pub fn manifest(script: &str) -> Option<String> {
    opentabula_script::scene::widget_name(script).and_then(|name| find(MANIFESTS, name)).map(String::from)
}

/// A library for `require(name)`.
pub fn library(name: &str) -> Option<String> {
    find(LIBRARIES, name).map(String::from)
}

/// A scene from `layouts/scenes/NAME.json`.
pub fn scene(name: &str) -> Option<&'static str> {
    find(SCENES, name)
}

pub fn widget_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    WIDGETS.iter().copied()
}
