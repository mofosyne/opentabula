//! Page apps and pushed data on the device: `/apps/...` and `POST /data/ID`. The rules
//! and the request path are shared with the emulator (`opentabula_script::pages`,
//! `opentabula_core::servermode`); this only finds the app in the scene, runs it with its kept
//! data and keeps the result. Not tried on the board yet (docs/app-contract.md, "As built on
//! the device").

use std::sync::Mutex;

use opentabula_core::json::{from_json, to_json};
use opentabula_core::schedule;
use opentabula_core::servermode;
use opentabula_core::slots::Value;
use opentabula_script::manifest::Manifest;
use opentabula_script::pages::{self, App, Reply, Route};

use crate::{builtin, keep, net, Shared};

/// A reply that is only a sentence, for the push route.
fn plain(status: u16, message: &str) -> Reply {
    Reply {
        status,
        content_type: "text/plain; charset=utf-8",
        location: None,
        body: format!("{message}\n").into_bytes(),
    }
}

/// The scene's source `id`, if it serves pages (or, for a push, takes them): its manifest,
/// settings and Lua.
struct Found {
    manifest: Manifest,
    settings: Value,
    data: Value,
}

fn find(s: &Shared, id: &str) -> Option<(Found, String)> {
    let spec = s.sources.iter().find(|spec| spec.id == id)?;
    let manifest = Manifest::parse(&builtin::manifest(&spec.script)?).ok()?;
    let settings = manifest.resolve(&spec.settings);
    let data = s.data.get(id).cloned().unwrap_or_else(Value::map);
    Some((Found { manifest, settings, data }, spec.script.clone()))
}

/// Keeps a data set an app or a push changed, and asks for a redraw.
fn keep_data(shared: &Mutex<Shared>, id: &str, data: Value) {
    let at = net::unix_time() as i64;
    if let Err(e) = keep::save(&schedule::store_key(id), &data, at) {
        log::info!("apps: cannot keep the data of {id}: {e}");
    }
    let mut s = shared.lock().unwrap();
    s.data.set(id, data);
    s.redraw = true;
}

/// Answers a request under `/apps`.
pub fn answer(shared: &Mutex<Shared>, method: &str, target: &str, content_type: &str, body: &[u8]) -> Reply {
    let Some(route) = pages::route(target) else {
        return pages::error_reply("Apps", 404, "There is no such page.");
    };
    let prepared = {
        let s = shared.lock().unwrap();
        if let Err(refusal) = servermode::serving(s.server_mode, s.on_mains) {
            return pages::error_reply("Apps", refusal.status, refusal.message);
        }
        match &route {
            Route::Index => {
                let apps: Vec<(String, String)> = s
                    .sources
                    .iter()
                    .filter_map(|spec| {
                        let manifest = Manifest::parse(&builtin::manifest(&spec.script)?).ok()?;
                        manifest.pages.then(|| (spec.id.clone(), manifest.title.unwrap_or_else(|| spec.id.clone())))
                    })
                    .collect();
                let list: Vec<(&str, &str)> = apps.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
                return pages::index(&list);
            }
            Route::App { id, .. } => find(&s, id).filter(|(f, _)| f.manifest.pages).map(|(f, script)| (f, script, s.context())),
        }
    };
    let (Some((found, script, context)), Route::App { id, below, query }) = (prepared, route) else {
        return pages::error_reply("Apps", 404, "There is no such app.");
    };
    // The Lua is read after the lock is dropped: a run may take a second.
    let Some(source) = builtin::page_source(&script) else {
        return pages::error_reply("Apps", 500, "The app's code is not on the device.");
    };
    let title = found.manifest.title.clone().unwrap_or_else(|| id.to_string());
    let app = App { id, title: &title, name: &script, source: &source, settings: &found.settings };
    let library = |name: &str| builtin::library(name);
    let served = pages::serve(&app, &found.data, method, below, query, content_type, body, context, Some(&library));
    if !served.log.is_empty() {
        log::info!("apps: {id}: {}", served.log.lines().last().unwrap_or(""));
    }
    if let Some(data) = served.data {
        keep_data(shared, id, data);
    }
    served.reply
}

/// Answers `POST /data/ID` (the part of the path after `/data/` is `id`).
pub fn push(shared: &Mutex<Shared>, id: &str, key: Option<&str>, body: &[u8]) -> Reply {
    let (found, stored) = {
        let s = shared.lock().unwrap();
        if let Err(refusal) = servermode::serving(s.server_mode, s.on_mains) {
            return plain(refusal.status, refusal.message);
        }
        match find(&s, id).filter(|(f, _)| f.manifest.push) {
            Some((f, _)) => {
                let stored = s.push_keys.iter().find(|(k, _)| k == id).map(|(_, h)| h.clone());
                (f, stored)
            }
            None => return plain(404, "No such source takes pushes."),
        }
    };
    let Some(stored) = stored else {
        return plain(403, "This source has no key yet. Make one on the device's console: key ID.");
    };
    match pages::push(&found.data, &stored, key, body) {
        Ok(data) => {
            keep_data(shared, id, data);
            plain(200, "ok")
        }
        Err((status, why)) => plain(status, &why),
    }
}

/// The keys' hashes by source id, as kept in flash.
pub fn load_keys() -> Vec<(String, String)> {
    let Some(text) = keep::load_keys() else { return Vec::new() };
    match from_json(&text) {
        Some(Value::Map(entries)) => {
            entries.into_iter().filter_map(|(id, v)| v.as_str().map(|h| (id, h.to_string()))).collect()
        }
        _ => Vec::new(),
    }
}

pub fn save_keys(keys: &[(String, String)]) -> Result<(), String> {
    let mut map = Value::map();
    for (id, hash) in keys {
        map.set(id, hash.as_str());
    }
    keep::save_keys(&to_json(&map))
}
