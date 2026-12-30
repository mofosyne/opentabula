//! Packages (docs/app-contract.md, "Packages"): a stored ZIP with a `manifest.json`, Lua
//! files and static files, named by the SHA-256 of its bytes. [`parse`] checks everything
//! that can be checked without running it, and [`Package::permissions`] says in plain words
//! what it may do, for the approval screen. Nothing here runs a package.

use opentabula_core::approval;
use opentabula_core::font::sans18;
use opentabula_core::json::{from_json, to_json};
use opentabula_core::sha256::{hex, sha256};
use opentabula_core::slots::Value;
use opentabula_core::zip;

use crate::manifest::{plain, valid_kind, Kind, Manifest};

/// Capabilities a source and a widget may ask for, and the modules any run may load.
const SOURCE_REQUIRES: [&str; 3] = ["core/1", "data/1", "http/1"];
const WIDGET_REQUIRES: [&str; 3] = ["core/1", "draw/1", "slots/1"];
const MODULES: [&str; 5] = ["time/1", "text/1", "json/1", "qr/1", "xml/1"];
const MAX_USES: usize = 8;
const MAX_NAME: usize = 40;
/// The room for the list on the panel's question: pixels across, and lines of 18 point text.
pub const APPROVAL_WIDTH: i32 = 724;
pub const APPROVAL_ROWS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    Widget,
    Library,
}

/// The source or the widget half of a package.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The Lua file, and its text; empty for a push-only source.
    pub entry: String,
    pub lua: String,
    /// For a source that serves pages: its file, and the text.
    pub pages: Option<(String, String)>,
    pub requires: Vec<String>,
    pub modules: Vec<String>,
    pub manifest: Manifest,
    /// The text `manifest` was read from, in the form scenes and the editor read
    /// manifests (`Manifest::parse`): the part of `manifest.json` that describes
    /// settings, inputs, hosts and schedule. Empty for a library.
    pub manifest_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: PackageKind,
    /// Library packages this one loads, as `id@major`.
    pub uses: Vec<String>,
    pub source: Option<Part>,
    pub widget: Option<Part>,
    /// For a library: its Lua.
    pub library: Option<Part>,
    /// `sha256:` and 64 hex digits, of the archive's bytes.
    pub hash: String,
    /// Every file, for the ones a script may read.
    pub files: Vec<(String, Vec<u8>)>,
}

fn id_ok(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-')
}

fn version_ok(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn strings(value: &Value, key: &str, allowed: &[&str], what: &str) -> Result<Vec<String>, String> {
    let Some(list) = value.get(key) else { return Ok(Vec::new()) };
    let Value::List(items) = list else { return Err(format!("{what}: \"{key}\" is a list")) };
    let mut out = Vec::new();
    for item in items {
        let name = item.as_str().ok_or(format!("{what}: \"{key}\" is a list of names"))?;
        if !allowed.contains(&name) {
            return Err(format!("{what}: {name:?} is not something a package can ask for ({})", allowed.join(", ")));
        }
        if out.iter().any(|o| o == name) {
            return Err(format!("{what}: {name:?} is listed twice"));
        }
        out.push(name.to_string());
    }
    Ok(out)
}

fn lua_file(files: &[(String, Vec<u8>)], name: &str, what: &str) -> Result<String, String> {
    if !name.ends_with(".lua") || !zip::safe_name(name) {
        return Err(format!("{what}: {name:?} is not a Lua file in the package"));
    }
    let (_, bytes) = files.iter().find(|(n, _)| n == name).ok_or(format!("{what}: {name} is not in the package"))?;
    String::from_utf8(bytes.clone()).map_err(|_| format!("{name} is not UTF-8 text"))
}

fn text_of(value: &Value, key: &str, max: usize) -> Result<String, String> {
    match value.get(key).and_then(Value::as_str) {
        Some(t) if !t.is_empty() && plain(t, max) => Ok(t.to_string()),
        _ => Err(format!("\"{key}\" is 1 to {max} plain characters")),
    }
}

/// Reads and checks a package from the bytes of its archive: a stored ZIP or a ROMFS image.
pub fn parse(bytes: &[u8]) -> Result<Package, String> {
    let entries =
        if opentabula_core::romfs::is_romfs(bytes) { opentabula_core::romfs::read(bytes)? } else { zip::read(bytes)? };
    let files: Vec<(String, Vec<u8>)> = entries.iter().map(|e| (e.name.clone(), e.data.to_vec())).collect();
    // Only source: Lua bytecode could do what the checks cannot see.
    if let Some((name, _)) = files.iter().find(|(n, d)| n.ends_with(".lua") && d.first() == Some(&0x1B)) {
        return Err(format!("{name} is compiled Lua; only source is accepted"));
    }
    let (_, manifest_bytes) = files.iter().find(|(n, _)| n == "manifest.json").ok_or("there is no manifest.json")?;
    let text = std::str::from_utf8(manifest_bytes).map_err(|_| "manifest.json is not UTF-8")?;
    let top = from_json(text).ok_or("manifest.json is not valid JSON")?;
    if !matches!(top, Value::Map(_)) {
        return Err("manifest.json is a JSON object".into());
    }

    let kind = match top.get("kind").and_then(Value::as_str) {
        Some("widget") => PackageKind::Widget,
        Some("library") => PackageKind::Library,
        _ => return Err("\"kind\" is \"widget\" or \"library\"".into()),
    };
    let id = top.get("id").and_then(Value::as_str).filter(|i| id_ok(i)).ok_or("\"id\" is 1 to 32 of a-z, 0-9 and -")?;
    let name = text_of(&top, "name", MAX_NAME)?;
    let version =
        top.get("version").and_then(Value::as_str).filter(|v| version_ok(v)).ok_or("\"version\" is like 1.0.0")?;
    let mut uses = Vec::new();
    if let Some(list) = top.get("uses") {
        let Value::List(items) = list else { return Err("\"uses\" is a list".into()) };
        for item in items {
            let u = item.as_str().ok_or("\"uses\" is a list of id@major")?;
            let (lib, major) = u.split_once('@').ok_or("\"uses\" is a list of id@major")?;
            if !id_ok(lib) || major.is_empty() || !major.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!("\"uses\": {u:?} is not id@major"));
            }
            uses.push(u.to_string());
        }
        if uses.len() > MAX_USES {
            return Err(format!("\"uses\" has at most {MAX_USES} libraries"));
        }
    }
    let known = ["kind", "id", "name", "version", "uses", "source", "widget", "entry", "modules"];
    if let Value::Map(entries) = &top {
        if let Some((key, _)) = entries.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            return Err(format!("manifest.json: unknown key {key:?}"));
        }
    }

    let mut package = Package {
        id: id.to_string(),
        name,
        version: version.to_string(),
        kind,
        uses,
        source: None,
        widget: None,
        library: None,
        hash: format!("sha256:{}", hex(&sha256(bytes))),
        files: Vec::new(),
    };
    match kind {
        PackageKind::Library => {
            if top.get("source").is_some() || top.get("widget").is_some() {
                return Err("a library has no source or widget".into());
            }
            let entry = top.get("entry").and_then(Value::as_str).ok_or("a library has an \"entry\"")?;
            let lua = lua_file(&files, entry, "library")?;
            let modules = strings(&top, "modules", &MODULES, "library")?;
            package.library = Some(Part {
                entry: entry.to_string(),
                lua,
                pages: None,
                requires: Vec::new(),
                modules,
                manifest: Manifest::default(),
                manifest_text: String::new(),
            });
        }
        PackageKind::Widget => {
            if top.get("entry").is_some() || top.get("modules").is_some() {
                return Err(
                    "\"entry\" and \"modules\" are for a library; a widget has a source or a widget part".into()
                );
            }
            if top.get("source").is_none() && top.get("widget").is_none() {
                return Err("a widget package has a \"source\", a \"widget\" or both".into());
            }
            if let Some(source) = top.get("source") {
                package.source = Some(source_part(source, &files)?);
            }
            if let Some(widget) = top.get("widget") {
                package.widget = Some(widget_part(widget, &files)?);
            }
        }
    }
    package.files = files;
    Ok(package)
}

fn check_keys(part: &Value, known: &[&str], what: &str) -> Result<(), String> {
    let Value::Map(entries) = part else { return Err(format!("\"{what}\" is an object")) };
    match entries.iter().find(|(k, _)| !known.contains(&k.as_str())) {
        Some((key, _)) => Err(format!("{what}: unknown key {key:?}")),
        None => Ok(()),
    }
}

fn source_part(value: &Value, files: &[(String, Vec<u8>)]) -> Result<Part, String> {
    check_keys(
        value,
        &[
            "entry",
            "pages",
            "push",
            "provides",
            "requires",
            "modules",
            "hosts",
            "every_minutes",
            "tolerance_minutes",
            "hosts_when",
            "settings",
            "title",
            "private",
            "location",
        ],
        "source",
    )?;
    let requires = strings(value, "requires", &SOURCE_REQUIRES, "source")?;
    let modules = strings(value, "modules", &MODULES, "source")?;
    let entry = value.get("entry").and_then(Value::as_str);
    let pages = match value.get("pages") {
        None => None,
        Some(Value::Str(file)) => Some((file.clone(), lua_file(files, file, "source")?)),
        Some(_) => return Err("source: \"pages\" is the name of a Lua file".into()),
    };
    let push = value.get("push") == Some(&Value::Bool(true));
    if entry.is_none() && pages.is_none() && !push {
        return Err("source: it has no \"entry\", no \"pages\" and does not take pushes, so it does nothing".into());
    }
    if pages.is_some() && !requires.iter().any(|r| r == "data/1") {
        return Err("source: pages need \"data/1\" in \"requires\"".into());
    }
    if entry.is_some() && !requires.iter().any(|r| r == "data/1") {
        return Err("source: a fetch needs \"data/1\" in \"requires\"".into());
    }
    let (entry, lua) = match entry {
        Some(e) => (e.to_string(), lua_file(files, e, "source")?),
        None => (String::new(), String::new()),
    };
    // The existing manifest reader checks the rest: hosts, schedule, settings, provides.
    let mut section = value.clone();
    if let Value::Map(entries) = &mut section {
        entries.retain(|(k, _)| !["entry", "pages", "requires", "modules"].contains(&k.as_str()));
    }
    section.set("fetch", !entry.is_empty());
    section.set("pages", pages.is_some());
    let manifest_text = to_json(&section);
    let manifest = Manifest::parse(&manifest_text).map_err(|e| format!("source: {e}"))?;
    let own_address = |k: &Kind| matches!(k, Kind::Site { .. } | Kind::Secret);
    if manifest.hosts.is_empty() && !manifest.settings.iter().any(|s| own_address(&s.kind)) {
        if requires.iter().any(|r| r == "http/1") {
            return Err("source: it asks for \"http/1\" but lists no hosts and has no site setting".into());
        }
    } else if !requires.iter().any(|r| r == "http/1") {
        return Err("source: hosts or a site setting need \"http/1\" in \"requires\"".into());
    }
    Ok(Part { entry, lua, pages, requires, modules, manifest, manifest_text })
}

fn widget_part(value: &Value, files: &[(String, Vec<u8>)]) -> Result<Part, String> {
    check_keys(value, &["entry", "sizes", "inputs", "requires", "modules", "shared", "settings"], "widget")?;
    let requires = strings(value, "requires", &WIDGET_REQUIRES, "widget")?;
    let modules = strings(value, "modules", &MODULES, "widget")?;
    let entry = value.get("entry").and_then(Value::as_str).ok_or("widget: it has an \"entry\"")?;
    let lua = lua_file(files, entry, "widget")?;
    let sizes = match value.get("sizes") {
        Some(Value::List(items)) if !items.is_empty() && items.len() <= 16 => items,
        _ => return Err("widget: \"sizes\" is a list of [columns, rows], smallest first".into()),
    };
    let cell = |item: &Value| -> Option<(i64, i64)> {
        let pair = item.items();
        let (c, r) = (pair.first()?.as_int()?, pair.get(1)?.as_int()?);
        ((1..=4).contains(&c) && (1..=4).contains(&r) && pair.len() == 2).then_some((c, r))
    };
    let mut parsed = Vec::new();
    for item in sizes {
        parsed.push(cell(item).ok_or("widget: a size is [columns, rows], each 1 to 4")?);
    }
    let (c0, r0) = parsed[0];
    if parsed.iter().any(|&(c, r)| c < c0 || r < r0) {
        return Err("widget: the first size is the smallest in both ways".into());
    }
    let mut section = value.clone();
    if let Value::Map(entries) = &mut section {
        entries.retain(|(k, _)| !["entry", "sizes", "requires", "modules", "shared"].contains(&k.as_str()));
    }
    section.set("min_size", Value::List(vec![Value::from(c0), Value::from(r0)]));
    let manifest_text = to_json(&section);
    let manifest = Manifest::parse(&manifest_text).map_err(|e| format!("widget: {e}"))?;
    if let Some(i) = manifest.inputs.iter().find(|i| !valid_kind(&i.accepts)) {
        return Err(format!("widget: input {}: not a kind of data", i.name));
    }
    Ok(Part { entry: entry.to_string(), lua, pages: None, requires, modules, manifest, manifest_text })
}

/// The Lua of the library a script of `package` gets for `require(name)`: a library
/// package that it lists in `uses` (same major version), or that one of those lists in
/// turn. Any other installed package is out of its reach. A name has `_` where the
/// id has `-`.
pub fn library_for<'a>(package: &Package, all: &'a [Package], name: &str) -> Option<&'a str> {
    let wanted = name.replace('_', "-");
    let mut todo: Vec<&str> = package.uses.iter().map(String::as_str).collect();
    let mut seen: Vec<&str> = Vec::new();
    while let Some(entry) = todo.pop() {
        let (id, major) = entry.split_once('@').unwrap_or((entry, ""));
        if seen.contains(&id) {
            continue;
        }
        let found = all
            .iter()
            .find(|p| p.id == id && p.kind == PackageKind::Library && p.version.split('.').next() == Some(major));
        let Some(found) = found else { continue };
        if id == wanted {
            return found.library.as_ref().map(|part| part.lua.as_str());
        }
        seen.push(id);
        todo.extend(found.uses.iter().map(String::as_str));
    }
    None
}

impl Package {
    /// The libraries this package `uses` that `find` cannot supply, as `id@major`:
    /// `find(id)` gives the kind and version of an approved, loaded package of that
    /// id. A library is supplied only if it is a library of the same major version.
    pub fn missing_libraries(&self, find: &dyn Fn(&str) -> Option<(PackageKind, String)>) -> Vec<String> {
        self.uses
            .iter()
            .filter(|u| {
                let (id, major) = u.split_once('@').unwrap_or((u, ""));
                !find(id).is_some_and(|(kind, version)| {
                    kind == PackageKind::Library && version.split('.').next() == Some(major)
                })
            })
            .cloned()
            .collect()
    }

    /// What the package may do, one plain line each, for the approval screen.
    pub fn permissions(&self) -> Vec<String> {
        let (mut out, may) = self.allows(None, false);
        out.extend(may);
        out
    }

    /// What approving it allows: the lines that must be read in full (what it sends and
    /// where, what it is given), and the lesser ones. With `update`, `old` is the version it
    /// replaces, if that is to hand: what the new one adds is marked.
    fn allows(&self, old: Option<&Package>, update: bool) -> (Vec<String>, Vec<String>) {
        let (mut must, mut may) = (Vec::new(), Vec::new());
        let before = old.filter(|_| update).map(|old| old.source.as_ref().map(|s| &s.manifest));
        // " (new)" for what an earlier version at hand did not have.
        let new = |had: &dyn Fn(&Manifest) -> bool| match before {
            Some(m) if !m.is_some_and(had) => " (new)",
            _ => "",
        };
        if let Some(source) = &self.source {
            let m = &source.manifest;
            if !m.hosts.is_empty() {
                let hosts: Vec<String> =
                    m.hosts.iter().map(|h| format!("{h}{}", new(&|o| o.hosts.contains(h)))).collect();
                must.push(format!("Sends requests to {}", hosts.join(", ")));
            }
            for s in &m.settings {
                let what = match s.kind {
                    Kind::Site { .. } => "Sends requests to the address you enter for",
                    Kind::Secret => "Sends requests to the secret address you enter for",
                    Kind::SecretText => "Is given the secret you enter for",
                    _ => continue,
                };
                let same = |o: &Manifest| {
                    o.settings
                        .iter()
                        .any(|x| x.key == s.key && core::mem::discriminant(&x.kind) == core::mem::discriminant(&s.kind))
                };
                must.push(format!("{what} \"{}\"{}", s.label, new(&same)));
            }
            if source.pages.is_some() {
                must.push(format!("Serves pages to anyone on your network at /apps/{}/", self.id));
            }
            if m.push {
                must.push("Takes data pushed to it with a key".to_string());
            }
            if !m.private && before.flatten().is_some_and(|o| o.private) {
                must.push("No longer keeps its data private".to_string());
            }
            if m.location {
                must.push(format!("Is given the device's location{}", new(&|o| o.location)));
            }
            if m.private {
                may.push("Keeps its data private: the web screen then needs the code".to_string());
            }
            if !source.entry.is_empty() {
                may.push(format!("Fetches about every {} minutes", m.every_minutes));
            }
            if let Some(kind) = &m.provides {
                may.push(format!("Fills a data set of kind {kind}"));
            }
        }
        if let Some(widget) = &self.widget {
            for i in &widget.manifest.inputs {
                may.push(format!("Draws data of kind {} ({})", i.accepts, i.label));
            }
        }
        if must.iter().all(|l| !l.starts_with("Sends requests")) {
            must.push("Sends nothing anywhere".to_string());
        }
        (must, may)
    }

    /// The list on the panel's question, or `None` if what must be read does not fit: such a
    /// package is not offered. `update` says it replaces a version, `old` is that one if it
    /// is to hand, `keeps` the saved secrets it would be handed, and `written` says it was
    /// written in the device's own editor.
    pub fn approval(
        &self,
        old: Option<&Package>,
        update: bool,
        keeps: &[String],
        written: bool,
    ) -> Option<Vec<String>> {
        let (mut must, mut may) = self.allows(old, update);
        if written && self.widget.is_some() {
            must.push("Its widget reads what the screen can show, your calendar included".to_string());
        }
        if !keeps.is_empty() {
            must.push(format!("It gets what you saved: {}", keeps.join(", ")));
        }
        if update && self.source.is_some() {
            must.push("It keeps the data its source already fetched".to_string());
        }
        if written && self.source.is_some() {
            may.push("Its source cannot read your calendar or other data sets".to_string());
        }
        approval::list(sans18(), &must, &may, APPROVAL_WIDTH, APPROVAL_ROWS)
    }

    /// The Lua files this package needs, as `(name, text)`: for the host to give `require`.
    pub fn lua_files(&self) -> Vec<(&str, &str)> {
        let mut out = Vec::new();
        for part in [&self.source, &self.widget, &self.library].into_iter().flatten() {
            if !part.entry.is_empty() {
                out.push((part.entry.as_str(), part.lua.as_str()));
            }
            if let Some((name, text)) = &part.pages {
                out.push((name.as_str(), text.as_str()));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
      "kind": "widget", "id": "stock-room", "name": "Stock room", "version": "1.2.0",
      "source": { "entry": "fetch.lua", "provides": "inventory/1", "requires": ["core/1", "data/1", "http/1"],
                  "modules": ["json/1"], "hosts": ["inventory.example.com"], "every_minutes": 120,
                  "settings": [{ "key": "low_at", "label": "Low stock below", "type": "number", "min": 0, "max": 100, "default": 5 }] },
      "widget": { "entry": "draw.lua", "sizes": [[2, 1], [4, 2]], "requires": ["core/1", "draw/1", "slots/1"],
                  "inputs": [{ "name": "stock", "label": "Stock", "accepts": "inventory/1" }] }
    }"#;

    fn build(manifest: &str) -> Vec<u8> {
        zip::write(&[
            ("manifest.json", manifest.as_bytes()),
            ("fetch.lua", b"function fetch() end"),
            ("draw.lua", b"function render() end"),
            ("pages.lua", b"function handle() return {} end"),
            ("lib.lua", b"return {}"),
        ])
        .unwrap()
    }

    #[test]
    fn reads_a_package_with_a_source_and_a_widget() {
        let bytes = build(MANIFEST);
        let p = parse(&bytes).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.version.as_str()), ("stock-room", "Stock room", "1.2.0"));
        assert_eq!(p.hash, format!("sha256:{}", hex(&sha256(&bytes))));
        let source = p.source.as_ref().unwrap();
        assert_eq!(
            (source.manifest.every_minutes, source.manifest.hosts.clone()),
            (120, vec!["inventory.example.com".to_string()])
        );
        assert_eq!(source.manifest.provides.as_deref(), Some("inventory/1"));
        assert!(source.manifest.fetch && !source.manifest.pages);
        let widget = p.widget.as_ref().unwrap();
        assert_eq!(widget.manifest.min_size, (2, 1));
        assert_eq!(widget.manifest.inputs[0].accepts, "inventory/1");
        assert_eq!(
            p.permissions(),
            [
                "Sends requests to inventory.example.com",
                "Fetches about every 120 minutes",
                "Fills a data set of kind inventory/1",
                "Draws data of kind inventory/1 (Stock)",
            ]
        );
        assert_eq!(parse(&bytes).unwrap().hash, p.hash, "the same bytes, the same hash");
        assert_ne!(parse(&build(&MANIFEST.replace("1.2.0", "1.2.1"))).unwrap().hash, p.hash);
    }

    #[test]
    fn reads_page_apps_pushes_and_libraries() {
        let pages = r#"{"kind":"widget","id":"room","name":"Room","version":"1.0.0",
          "source":{"pages":"pages.lua","push":true,"provides":"bookings/1","requires":["core/1","data/1"],"title":"Meeting room"}}"#;
        let p = parse(&build(pages)).unwrap();
        let s = p.source.as_ref().unwrap();
        assert!(s.manifest.pages && s.manifest.push && !s.manifest.fetch && s.entry.is_empty());
        assert_eq!(s.manifest.title.as_deref(), Some("Meeting room"));
        assert_eq!(
            p.permissions(),
            [
                "Serves pages to anyone on your network at /apps/room/",
                "Takes data pushed to it with a key",
                "Sends nothing anywhere",
                "Fills a data set of kind bookings/1",
            ]
        );
        let push_only =
            r#"{"kind":"widget","id":"p","name":"P","version":"1.0.0","source":{"push":true,"provides":"any/1"}}"#;
        assert!(parse(&build(push_only)).unwrap().source.unwrap().entry.is_empty());
        let site = r#"{"kind":"widget","id":"f","name":"F","version":"1.0.0","source":{"entry":"fetch.lua","requires":["data/1","http/1"],
          "settings":[{"key":"url","label":"Feed","type":"site","default":""}]}}"#;
        assert!(parse(&build(site)).unwrap().permissions()[0].contains("address you enter for \"Feed\""));
        let library = r#"{"kind":"library","id":"charts","name":"Charts","version":"2.0.0","entry":"lib.lua","modules":["text/1"]}"#;
        let l = parse(&build(library)).unwrap();
        assert_eq!(
            (l.kind, l.library.as_ref().unwrap().modules.clone()),
            (PackageKind::Library, vec!["text/1".to_string()])
        );
        assert_eq!(l.permissions(), ["Sends nothing anywhere"]);
        let uses = MANIFEST.replace(r#""version": "1.2.0","#, r#""version": "1.2.0", "uses": ["charts@2"],"#);
        assert_eq!(parse(&build(&uses)).unwrap().uses, ["charts@2"]);
    }

    #[test]
    fn secrets_and_private_data_are_said() {
        let manifest = r#"{"kind":"widget","id":"cal2","name":"Cal","version":"1.0.0",
          "source":{"entry":"fetch.lua","private":true,"requires":["data/1","http/1"],
          "settings":[{"key":"url","label":"Address","type":"secret_site"}]}}"#;
        let p = parse(&build(manifest)).unwrap();
        assert!(p.source.as_ref().unwrap().manifest.private);
        let lines = p.permissions();
        assert_eq!(lines[0], "Sends requests to the secret address you enter for \"Address\"");
        assert!(lines.iter().any(|l| l.contains("private")) && !lines.iter().any(|l| l.contains("nothing")));
        let token = MANIFEST
            .replace(r#""default": 5 }]"#, r#""default": 5 }, {"key":"token","label":"Token","type":"secret_text"}]"#);
        let said = "Is given the secret you enter for \"Token\"".to_string();
        assert!(parse(&build(&token)).unwrap().permissions().contains(&said));
    }

    #[test]
    fn the_question_shows_every_host_and_marks_what_an_update_adds() {
        let old = parse(&build(MANIFEST)).unwrap();
        let changed = MANIFEST.replace(
            r#""hosts": ["inventory.example.com"]"#,
            r#""hosts": ["inventory.example.com", "other.example.org"]"#,
        );
        let new = parse(&build(&changed)).unwrap();
        let keeps = ["stock token".to_string()];
        let text = new.approval(Some(&old), true, &keeps, true).unwrap().join(" ");
        for want in ["other.example.org (new)", "calendar", "It gets what you saved: stock token", "keeps the data"] {
            assert!(text.contains(want), "{want}: {text}");
        }
        assert!(!text.contains("inventory.example.com (new)"), "{text}");
        // A first install marks nothing; replacing a widget-only version marks the hosts.
        let first = new.approval(None, false, &[], false).unwrap().join(" ");
        assert!(!first.contains("(new)") && !first.contains("keeps the data"), "{first}");
        let widget_only = Package { source: None, ..old.clone() };
        let text = new.approval(Some(&widget_only), true, &[], false).unwrap().join(" ");
        assert!(text.contains("inventory.example.com (new)"), "{text}");
        // Hosts too long to show whole: no question at all.
        let long: Vec<String> =
            (0..8).map(|i| format!("\"{}{i}.example.com\"", "wide-subdomain-name.".repeat(4))).collect();
        let crowded = MANIFEST.replace(r#"["inventory.example.com"]"#, &format!("[{}]", long.join(",")));
        assert!(parse(&build(&crowded)).unwrap().approval(None, false, &[], false).is_none());
    }

    #[test]
    fn refuses_what_it_should() {
        let cases: Vec<(String, &str)> = vec![
            (MANIFEST.replace("\"widget\", \"id\"", "\"gadget\", \"id\""), "\"kind\""),
            (MANIFEST.replace("stock-room", "Stock Room"), "\"id\""),
            (MANIFEST.replace("stock-room", "-x"), "\"id\""),
            (MANIFEST.replace("1.2.0", "1.2"), "\"version\""),
            (MANIFEST.replace("Stock room", "a\\nb"), "\"name\""),
            (MANIFEST.replace("\"kind\"", "\"extra\": 1, \"kind\""), "unknown key"),
            (MANIFEST.replace("\"hosts\"", "\"surprise\": 1, \"hosts\""), "unknown key"),
            (MANIFEST.replace("fetch.lua", "missing.lua"), "not in the package"),
            (MANIFEST.replace("fetch.lua", "manifest.json"), "not a Lua file"),
            (MANIFEST.replace("fetch.lua", "../fetch.lua"), "not a Lua file"),
            (MANIFEST.replace("\"json/1\"", "\"os/1\""), "not something a package can ask for"),
            (
                MANIFEST.replace("\"core/1\", \"data/1\", \"http/1\"", "\"core/1\", \"draw/1\""),
                "not something a package can ask for",
            ),
            (MANIFEST.replace("\"http/1\"", "\"data/1\""), "listed twice"),
            (MANIFEST.replace("\"core/1\", \"data/1\", \"http/1\"", "\"core/1\", \"http/1\""), "needs \"data/1\""),
            (MANIFEST.replace("\"core/1\", \"data/1\", \"http/1\"", "\"core/1\", \"data/1\""), "need \"http/1\""),
            (MANIFEST.replace("\"hosts\": [\"inventory.example.com\"],", ""), "lists no hosts"),
            (MANIFEST.replace("[[2, 1], [4, 2]]", "[[4, 2], [2, 1]]"), "smallest"),
            (MANIFEST.replace("[[2, 1], [4, 2]]", "[[5, 1]]"), "each 1 to 4"),
            (MANIFEST.replace("[[2, 1], [4, 2]]", "[]"), "\"sizes\""),
            (MANIFEST.replace("\"accepts\": \"inventory/1\"", "\"accepts\": \"nonsense\""), "kind"),
            (MANIFEST.replace("\"every_minutes\": 120", "\"every_minutes\": 1"), "every_minutes"),
            ("[]".to_string(), "JSON object"),
            ("{".to_string(), "not valid JSON"),
            (r#"{"kind":"widget","id":"x","name":"X","version":"1.0.0"}"#.to_string(), "a \"source\", a \"widget\""),
            (
                r#"{"kind":"widget","id":"x","name":"X","version":"1.0.0","source":{"provides":"a/1"}}"#.to_string(),
                "does nothing",
            ),
            (
                r#"{"kind":"library","id":"x","name":"X","version":"1.0.0","entry":"lib.lua","source":{}}"#.to_string(),
                "no source or widget",
            ),
            (r#"{"kind":"library","id":"x","name":"X","version":"1.0.0"}"#.to_string(), "\"entry\""),
            (MANIFEST.replace("\"version\": \"1.2.0\",", "\"version\": \"1.2.0\", \"uses\": [\"nope\"],"), "id@major"),
        ];
        for (manifest, why) in cases {
            let err = parse(&build(&manifest)).unwrap_err();
            assert!(err.contains(why), "{why}: {err}");
        }
        assert!(parse(b"nope").is_err());
        let no_manifest = zip::write(&[("draw.lua", b"x")]).unwrap();
        assert!(parse(&no_manifest).unwrap_err().contains("no manifest.json"));
        let bytecode =
            zip::write(&[("manifest.json", MANIFEST.as_bytes()), ("fetch.lua", b"\x1bLua"), ("draw.lua", b"x")])
                .unwrap();
        assert!(parse(&bytecode).unwrap_err().contains("compiled Lua"));
        let utf8 =
            zip::write(&[("manifest.json", MANIFEST.as_bytes()), ("fetch.lua", &[0x66, 0xFF]), ("draw.lua", b"x")])
                .unwrap();
        assert!(parse(&utf8).unwrap_err().contains("UTF-8"));
    }

    #[test]
    fn keeps_the_manifest_text_and_names_missing_libraries() {
        let p = parse(&build(MANIFEST)).unwrap();
        // The text a scene's manifest closure hands to `Manifest::parse` again.
        let widget = p.widget.as_ref().unwrap();
        assert_eq!(Manifest::parse(&widget.manifest_text).unwrap().min_size, (2, 1));
        let source = p.source.as_ref().unwrap();
        assert_eq!(Manifest::parse(&source.manifest_text).unwrap().hosts, ["inventory.example.com"]);

        let uses = MANIFEST.replace(r#""kind": "widget","#, r#""kind": "widget", "uses": ["feed@1", "icons@2"],"#);
        let p = parse(&build(&uses)).unwrap();
        let none = |_: &str| None;
        assert_eq!(p.missing_libraries(&none), ["feed@1", "icons@2"]);
        let have = |id: &str| match id {
            "feed" => Some((PackageKind::Library, "1.4.0".to_string())),
            "icons" => Some((PackageKind::Library, "1.9.9".to_string())), // wrong major
            _ => None,
        };
        assert_eq!(p.missing_libraries(&have), ["icons@2"]);
        let not_a_library = |_: &str| Some((PackageKind::Widget, "1.0.0".to_string()));
        assert_eq!(p.missing_libraries(&not_a_library), ["feed@1", "icons@2"]);
        assert!(parse(&build(MANIFEST)).unwrap().missing_libraries(&none).is_empty());
    }

    #[test]
    fn require_reaches_only_what_uses_lists() {
        let library = |id: &str, version: &str, uses: &str| {
            let manifest = format!(
                r#"{{"kind":"library","id":"{id}","name":"L","version":"{version}","uses":[{uses}],"entry":"lib.lua"}}"#
            );
            parse(&build(&manifest)).unwrap()
        };
        let all = [
            library("line-charts", "1.0.0", r#""shapes@2""#),
            library("shapes", "2.1.0", r#""line-charts@1""#), // a loop ends
            library("secrets", "1.0.0", ""),
        ];
        let widget = |uses: &str| {
            let manifest =
                MANIFEST.replace(r#""version": "1.2.0","#, &format!(r#""version": "1.2.0", "uses": [{uses}],"#));
            parse(&build(&manifest)).unwrap()
        };
        let p = widget(r#""line-charts@1""#);
        assert!(library_for(&p, &all, "line_charts").is_some());
        assert!(library_for(&p, &all, "shapes").is_some(), "what a used library uses");
        assert!(library_for(&p, &all, "secrets").is_none(), "installed, but not listed");
        assert!(library_for(&p, &all, "missing").is_none());
        assert!(library_for(&widget(r#""line-charts@2""#), &all, "line_charts").is_none(), "another major version");
        assert!(library_for(&widget(""), &all, "line_charts").is_none());
    }
}
