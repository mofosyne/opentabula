//! Page apps and pushed data on the device: `/apps/...` and `POST /data/ID`. The rules
//! and the request path are shared with the emulator (`opentabula_script::pages`,
//! `opentabula_core::servermode`); this only finds the app in the scene, runs it with its kept
//! data and keeps the result. See docs/app-contract.md, "As built on the device".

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

/// Why a request's new data was not kept.
enum NotKept {
    /// The data set changed since the request read it: run it again.
    Changed,
    /// A status and a sentence for the person.
    Refused(u16, String),
}

/// Writes a data set and asks for a redraw. The caller holds [`keep::lock_data`].
fn store(shared: &Mutex<Shared>, id: &str, data: Value) -> Result<(), String> {
    let at = net::unix_time() as i64;
    keep::save(&schedule::store_key(id), &data, at).map_err(|e| {
        log::info!("apps: cannot keep the data of {id}: {e}");
        format!("The device could not save it: {e}.")
    })?;
    let mut s = shared.lock().unwrap();
    s.data.set(id, data);
    s.redraw = true;
    Ok(())
}

/// Keeps what a request made of the data set `base`, if the set is still that (a fetch or
/// another change may have come in while the request ran) and requests have not written
/// too much lately.
fn keep_data(shared: &Mutex<Shared>, id: &str, base: &Value, data: Value) -> Result<(), NotKept> {
    if data == *base {
        return Ok(());
    }
    let _data = keep::lock_data();
    {
        let mut s = shared.lock().unwrap();
        // Another set, or the source has left the scene.
        if find(&s, id).is_none() || s.data.get(id).cloned().unwrap_or_else(Value::map) != *base {
            return Err(NotKept::Changed);
        }
        let now = s.started.elapsed().as_secs();
        if let Err(wait) = s.write_budget.take(to_json(&data).len(), now) {
            log::info!("apps: {id}: too many changes, refused for {wait} s");
            return Err(NotKept::Refused(429, format!("Too many changes lately. Try again in {wait} seconds.")));
        }
    }
    store(shared, id, data).map_err(|why| NotKept::Refused(500, why))
}

/// How often a request is run again when the data changed under it.
const ATTEMPTS: u32 = 3;
const BUSY: &str = "The data kept changing. Try again.";

/// Answers a request under `/apps`.
pub fn answer(shared: &Mutex<Shared>, method: &str, target: &str, content_type: &str, body: &[u8]) -> Reply {
    for _ in 0..ATTEMPTS {
        if let Some(reply) = answer_once(shared, method, target, content_type, body) {
            return reply;
        }
    }
    pages::error_reply("Apps", 409, BUSY)
}

/// One run of the request; `None` if the data changed while it ran.
fn answer_once(shared: &Mutex<Shared>, method: &str, target: &str, content_type: &str, body: &[u8]) -> Option<Reply> {
    let Some(route) = pages::route(target) else {
        return Some(pages::error_reply("Apps", 404, "There is no such page."));
    };
    let prepared = {
        let s = shared.lock().unwrap();
        if let Err(refusal) = servermode::serving(s.server_mode, s.may_serve()) {
            return Some(pages::error_reply("Apps", refusal.status, refusal.message));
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
                return Some(pages::index(&list));
            }
            Route::App { id, .. } => find(&s, id).filter(|(f, _)| f.manifest.pages).map(|(f, script)| (f, script, s.context())),
        }
    };
    let (Some((found, script, context)), Route::App { id, below, query }) = (prepared, route) else {
        return Some(pages::error_reply("Apps", 404, "There is no such app."));
    };
    // The Lua is read after the lock is dropped: a run may take a second.
    let Some(source) = builtin::page_source(&script) else {
        return Some(pages::error_reply("Apps", 500, "The app's code is not on the device."));
    };
    let title = found.manifest.title.clone().unwrap_or_else(|| id.to_string());
    let app = App { id, title: &title, name: &script, source: &source, settings: &found.settings };
    let library = |name: &str| builtin::library(&script, name);
    let served = pages::serve(&app, &found.data, method, below, query, content_type, body, context, Some(&library));
    if !served.log.is_empty() {
        log::info!("apps: {id}: {}", served.log.lines().last().unwrap_or(""));
    }
    if let Some(data) = served.data {
        match keep_data(shared, id, &found.data, data) {
            Ok(()) => {}
            Err(NotKept::Changed) => return None,
            Err(NotKept::Refused(status, why)) => return Some(pages::error_reply(&title, status, &why)),
        }
    }
    Some(served.reply)
}

/// Answers `POST /data/ID` (the part of the path after `/data/` is `id`).
pub fn push(shared: &Mutex<Shared>, id: &str, key: Option<&str>, body: &[u8]) -> Reply {
    for _ in 0..ATTEMPTS {
        let (found, stored) = {
            let s = shared.lock().unwrap();
            if let Err(refusal) = servermode::serving(s.server_mode, s.may_serve()) {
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
            Ok(data) => match keep_data(shared, id, &found.data, data) {
                Ok(()) => return plain(200, "ok"),
                Err(NotKept::Changed) => {}
                Err(NotKept::Refused(status, why)) => return plain(status, &why),
            },
            Err((status, why)) => return plain(status, &why),
        }
    }
    plain(409, BUSY)
}

/// The scene's sources whose data is the device's own (they serve pages or take pushes):
/// `(id, kind, data)`.
fn own_data(s: &Shared) -> Vec<(String, String, Value)> {
    s.sources
        .iter()
        .filter_map(|spec| {
            let manifest = Manifest::parse(&builtin::manifest(&spec.script)?).ok()?;
            let own = manifest.pages || manifest.push;
            let data = s.data.get(&spec.id).cloned().unwrap_or_else(Value::map);
            own.then(|| (spec.id.clone(), manifest.provides.unwrap_or_default(), data))
        })
        .collect()
}

/// The backup file, or `None` with nothing to back up.
pub fn export(shared: &Mutex<Shared>) -> Option<String> {
    let held = own_data(&shared.lock().unwrap());
    let list: Vec<(&str, &str, &Value)> = held.iter().map(|(i, k, d)| (i.as_str(), k.as_str(), d)).collect();
    (!list.is_empty()).then(|| pages::export(&list))
}

/// Replaces data sets from a backup file; says which.
pub fn import(shared: &Mutex<Shared>, text: &str) -> Result<String, String> {
    let held = own_data(&shared.lock().unwrap());
    let here: Vec<(&str, &str)> = held.iter().map(|(i, k, _)| (i.as_str(), k.as_str())).collect();
    let sets = pages::import(text, &here)?;
    let names: Vec<String> = sets.iter().map(|(id, _)| id.clone()).collect();
    // The owner's own restore: not counted against what requests may write.
    let _data = keep::lock_data();
    for (id, data) in sets {
        store(shared, &id, data)?;
    }
    log::info!("apps: imported {}", names.join(", "));
    Ok(format!("Imported {}.", names.join(", ")))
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
