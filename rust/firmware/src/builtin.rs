//! Widgets, sources, libraries and scenes: the ones from `layouts/` built into
//! the firmware (see build.rs), and the packages the owner approved (phase 4),
//! which scenes name as `package:ID/widget` or `package:ID/source`.

use std::sync::{Arc, Mutex, OnceLock};

use opentabula_script::package::{library_for, Package};
use opentabula_script::scene::{package_script, PackagePart};

include!(concat!(env!("OUT_DIR"), "/builtin.rs"));

static PACKAGES: OnceLock<Mutex<Arc<Vec<Package>>>> = OnceLock::new();

/// The approved packages that are on the device with the file approved (see
/// `Device::load_packages`).
pub fn packages() -> Arc<Vec<Package>> {
    PACKAGES.get_or_init(|| Mutex::new(Arc::new(Vec::new()))).lock().unwrap().clone()
}

pub fn set_packages(list: Vec<Package>) {
    *PACKAGES.get_or_init(|| Mutex::new(Arc::new(Vec::new()))).lock().unwrap() = Arc::new(list);
}

/// A package's Lua, or a script that says why it cannot run: it `uses` a library
/// that is not there. `entry` is the function the host calls.
fn runnable(package: &Package, lua: &str, entry: &str) -> String {
    let all = packages();
    let find = |id: &str| all.iter().find(|p| p.id == id).map(|p| (p.kind, p.version.clone()));
    let missing = package.missing_libraries(&find);
    if missing.is_empty() {
        lua.to_string()
    } else {
        format!("function {entry}() error({:?}) end", format!("needs the library {}", missing.join(", ")))
    }
}

fn find(table: &[(&str, &'static str)], name: &str) -> Option<&'static str> {
    table.iter().find(|(n, _)| *n == name).map(|(_, source)| *source)
}

/// A widget's Lua by its script in a scene: "../widgets/NAME.lua", or a package's
/// widget.
pub fn widget(script: &str) -> Option<String> {
    if let Some((id, PackagePart::Widget)) = package_script(script) {
        let all = packages();
        let package = all.iter().find(|p| p.id == id)?;
        let part = package.widget.as_ref()?;
        return Some(runnable(package, &part.lua, "render"));
    }
    opentabula_script::scene::widget_name(script).and_then(|name| find(WIDGETS, name)).map(String::from)
}

/// A source's Lua by its script in a scene: "../sources/NAME.lua", or a package's
/// source that fetches.
pub fn source(script: &str) -> Option<String> {
    if let Some((id, PackagePart::Source)) = package_script(script) {
        let all = packages();
        let package = all.iter().find(|p| p.id == id)?;
        let part = package.source.as_ref().filter(|part| !part.entry.is_empty())?;
        return Some(runnable(package, &part.lua, "fetch"));
    }
    opentabula_script::scene::source_name(script).and_then(|name| find(SOURCES, name)).map(String::from)
}

/// Whether a scene may list this source: a built-in one, or a package's source part,
/// whatever it does (fetch, serve pages, take pushes).
pub fn has_source(script: &str) -> bool {
    if let Some((id, PackagePart::Source)) = package_script(script) {
        return packages().iter().any(|p| p.id == id && p.source.is_some());
    }
    opentabula_script::scene::source_name(script).is_some_and(|name| find(SOURCES, name).is_some())
}

/// The Lua of a page app (its `handle(req, ctx)`) by its script in a scene: the built-in
/// source's file, or a package's `pages` file.
pub fn page_source(script: &str) -> Option<String> {
    if let Some((id, PackagePart::Source)) = package_script(script) {
        let all = packages();
        let package = all.iter().find(|p| p.id == id)?;
        let (_, lua) = package.source.as_ref()?.pages.as_ref()?;
        return Some(runnable(package, lua, "handle"));
    }
    opentabula_script::scene::source_name(script).and_then(|name| find(SOURCES, name)).map(String::from)
}

/// A widget's or source's manifest (`layouts/widgets/NAME.json`, or in
/// `sources/`) by its script path in a scene; none for one without a manifest.
pub fn manifest(script: &str) -> Option<String> {
    use opentabula_script::scene::{source_name, widget_name};
    if let Some((id, part)) = package_script(script) {
        let all = packages();
        let package = all.iter().find(|p| p.id == id)?;
        let part = if part == PackagePart::Widget { package.widget.as_ref() } else { package.source.as_ref() }?;
        return Some(part.manifest_text.clone());
    }
    if let Some(name) = widget_name(script) {
        return find(MANIFESTS, name).map(String::from);
    }
    source_name(script).and_then(|name| find(SOURCE_MANIFESTS, name)).map(String::from)
}

/// The names of the libraries built into the firmware, for `require`.
pub fn library_names() -> impl Iterator<Item = &'static str> {
    LIBRARIES.iter().map(|(name, _)| *name)
}

/// A library for `require(name)` in `script`: one built into the firmware, else, for
/// a package's script, a library package it `uses` (`package::library_for`).
pub fn library(script: &str, name: &str) -> Option<String> {
    if let Some(lua) = find(LIBRARIES, name) {
        return Some(lua.to_string());
    }
    let (id, _) = package_script(script)?;
    let all = packages();
    let package = all.iter().find(|p| p.id == id)?;
    library_for(package, &all, name).map(String::from)
}

/// The scene a device shows until the owner saves one: the date, the weather now and for the
/// week, and the temperature inside. No clock, so nothing to redraw each minute.
pub const DEFAULT_SCENE: &str = "indoors";

/// A scene from `layouts/scenes/NAME.json`.
pub fn scene(name: &str) -> Option<&'static str> {
    find(SCENES, name)
}

pub fn widget_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    WIDGETS.iter().copied()
}

pub fn source_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    SOURCES.iter().copied()
}
