//! The package editor (`/code`) in `serve` and `edit`: the device's page and requests, with
//! the repository's folders in place of the package store. "Install" writes the package's
//! files into `PACKAGES/ID/`, the form `package build` takes; there is no code and no button.

use std::path::{Path, PathBuf};

use opentabula_core::json::to_json;
use opentabula_core::slots::Value;
use opentabula_script::authoring::{self, Open};
use opentabula_script::package::{self, Package};

use crate::{context, slots, Options};

const PAGE: &str = include_str!("code.html");
/// The device page, whose header every page shares.
const INDEX: &str = include_str!("../../../firmware/web/index.html");

const LAYOUTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts");

pub struct Folders {
    pub widgets: PathBuf,
    pub sources: PathBuf,
    pub libraries: PathBuf,
    pub packages: PathBuf,
}

impl Folders {
    /// The repository's, or with `layouts` those beside an edited scene.
    pub fn new(layouts: Option<PathBuf>, libraries: &Path) -> Self {
        let layouts = layouts.unwrap_or_else(|| PathBuf::from(LAYOUTS));
        Folders {
            widgets: layouts.join("widgets"),
            sources: layouts.join("sources"),
            libraries: libraries.to_path_buf(),
            packages: layouts.join("packages"),
        }
    }
}

pub struct Answer {
    pub status: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

fn answer(status: &'static str, content_type: &'static str, body: impl Into<Vec<u8>>) -> Answer {
    Answer { status, content_type, body: body.into() }
}

fn json(value: &Value) -> Answer {
    answer("200 OK", "application/json", to_json(value))
}

const TEXT: &str = "text/plain; charset=utf-8";

/// A package folder's files, if they read as a package.
fn read_folder(dir: &Path) -> Result<Package, String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.path().is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            files.push((name, std::fs::read(entry.path()).map_err(|e| e.to_string())?));
        }
    }
    files.sort();
    let list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    package::parse(&opentabula_core::zip::write(&list)?)
}

/// The packages in the folder, each under its folder's name.
fn packages(folders: &Folders) -> Vec<(String, Package)> {
    let mut found: Vec<(String, Package)> = std::fs::read_dir(&folders.packages)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), read_folder(&e.path()).ok()?)))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// The names of the Lua files in a folder.
fn lua_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".lua").map(str::to_string))
        .collect();
    names.sort();
    names
}

fn widget_names(folders: &Folders) -> Vec<String> {
    lua_names(&folders.widgets)
}

/// The sources that only fetch: the ones a draft can start from.
fn source_names(folders: &Folders) -> Vec<String> {
    let copyable = |name: &String| {
        let manifest = std::fs::read_to_string(folders.sources.join(format!("{name}.json"))).ok();
        authoring::copyable_source(manifest.as_deref())
    };
    lua_names(&folders.sources).into_iter().filter(copyable).collect()
}

/// A built-in script's Lua and manifest, by a name found in its folder.
fn read_script(folder: &Path, name: &str) -> Result<(String, Option<String>), String> {
    let path = folder.join(format!("{name}.lua"));
    let lua = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((lua, std::fs::read_to_string(path.with_extension("json")).ok()))
}

fn open(folders: &Folders, body: &str) -> Result<Value, String> {
    let installed = packages(folders);
    match authoring::open_request(body)? {
        Open::List => {
            let (widgets, sources) = (widget_names(folders), source_names(folders));
            let editable = installed.iter().filter(|(_, p)| authoring::writable(p).is_ok());
            Ok(authoring::list_reply(
                widgets.iter().map(String::as_str),
                sources.iter().map(String::as_str),
                editable.map(|(name, _)| name.as_str()),
                lua_names(&folders.libraries).iter().map(String::as_str),
            ))
        }
        // Only names found in the folder are read: a request cannot name a path.
        Open::Library(name) => {
            if !lua_names(&folders.libraries).contains(&name) {
                return Err("there is no such library".into());
            }
            let path = folders.libraries.join(format!("{name}.lua"));
            let lua = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(authoring::library_reply(&name, &lua))
        }
        // Only names found in the folders are read: a request cannot name a path.
        Open::Widget(name) => {
            if !widget_names(folders).contains(&name) {
                return Err("there is no such widget".into());
            }
            let (lua, manifest) = read_script(&folders.widgets, &name)?;
            authoring::copy_widget(&name, &lua, manifest.as_deref())
        }
        Open::Source(name) => {
            if !source_names(folders).contains(&name) {
                return Err("there is no such source".into());
            }
            let (lua, manifest) = read_script(&folders.sources, &name)?;
            authoring::copy_source(&name, &lua, manifest.as_deref())
        }
        Open::Package(id) => {
            let (_, package) = installed.iter().find(|(name, _)| *name == id).ok_or("there is no such package")?;
            authoring::open_package(package)
        }
    }
}

fn install(folders: &Folders, body: &str) -> Result<String, String> {
    let (_, package) = authoring::build(body)?;
    let dir = folders.packages.join(&package.id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, bytes) in &package.files {
        // The ZIP reader has refused names that leave the folder; folders inside it are made.
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(format!("Written to {}.", dir.display()))
}

/// Answers a package editor request; `None` for any other path. `has_code` says the request
/// carried an `X-Code` header: any value will do here, but another site's page cannot send
/// one without asking first, so it cannot write files through a browser on this computer.
pub fn handle(
    options: &Options,
    folders: &Folders,
    method: &str,
    path: &str,
    body: &[u8],
    has_code: bool,
) -> Option<Answer> {
    if (method, path) == ("GET", "/code") {
        return Some(answer("200 OK", "text/html; charset=utf-8", opentabula_core::webapi::with_header(PAGE, INDEX, "/code")));
    }
    if method != "POST" || !["/code/open", "/code/preview", "/code/package", "/settings/code"].contains(&path) {
        return None;
    }
    if !has_code {
        return Some(answer("403 Forbidden", TEXT, "Send an X-Code header (any value here)."));
    }
    let result = std::str::from_utf8(body).map_err(|_| "not UTF-8".to_string()).and_then(|body| {
        if body.len() > authoring::MAX_BODY {
            return Err("Request too large.".into());
        }
        match path {
            "/code/open" => open(folders, body).map(|v| json(&v)),
            "/code/preview" => {
                let installed: Vec<Package> = packages(folders).into_iter().map(|(_, p)| p).collect();
                let library = |name: &str| {
                    // `require` has checked the name: it cannot leave the folder.
                    std::fs::read_to_string(folders.libraries.join(format!("{name}.lua"))).ok()
                };
                authoring::preview(body, &slots(options)?, context(options, 800, 480), &installed, &library)
                    .map(|v| json(&v))
            }
            "/code/package" => authoring::build(body).map(|(bytes, _)| answer("200 OK", "application/zip", bytes)),
            _ => install(folders, body).map(|done| answer("200 OK", TEXT, done)),
        }
    });
    Some(result.unwrap_or_else(|e| answer("400 Bad Request", TEXT, e)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentabula_core::json::from_json;

    fn folders() -> Folders {
        Folders::new(None, &Path::new(LAYOUTS).join("lib"))
    }

    #[test]
    fn every_widget_in_the_repository_can_be_copied_into_a_package() {
        let folders = folders();
        for name in widget_names(&folders) {
            let copy = open(&folders, &format!(r#"{{"widget":"{name}"}}"#)).unwrap_or_else(|e| panic!("{name}: {e}"));
            authoring::build(&to_json(&copy)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    #[test]
    fn every_fetching_source_in_the_repository_can_be_copied_into_a_package() {
        let folders = folders();
        let names = source_names(&folders);
        assert!(names.iter().any(|n| n == "feed") && !names.iter().any(|n| n == "sticky"));
        for name in names {
            let copy = open(&folders, &format!(r#"{{"source":"{name}"}}"#)).unwrap_or_else(|e| panic!("{name}: {e}"));
            authoring::build(&to_json(&copy)).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        assert!(open(&folders, r#"{"source":"sticky"}"#).is_err());
    }

    #[test]
    fn opens_the_sample_package_and_nothing_outside_the_folders() {
        let folders = folders();
        let opened = open(&folders, r#"{"package":"hello"}"#).unwrap();
        assert!(to_json(&opened).contains("Hello"));
        assert!(open(&folders, r#"{"package":"../widgets"}"#).is_err());
        assert!(open(&folders, r#"{"widget":"../lib/chart"}"#).is_err());
        let list = from_json(&to_json(&open(&folders, "{}").unwrap())).unwrap();
        assert!(!list.get("widgets").unwrap().items().is_empty());
        // Libraries, to read: by name, never a path.
        assert!(list.get("libraries").unwrap().items().iter().any(|n| n.as_str() == Some("chart")));
        assert!(to_json(&open(&folders, r#"{"library":"chart"}"#).unwrap()).contains("chart.lua"));
        assert!(open(&folders, r#"{"library":"../widgets/clock"}"#).is_err());
    }
}
