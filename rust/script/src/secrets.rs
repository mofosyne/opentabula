//! The secrets a device keeps for its sources, each against what it was entered
//! for: the source's id, its script, the hosts its `site` settings name and, for a
//! package, the address it came from (a [`binding`]). A source is handed only what
//! was entered for exactly that. Change any of it and the secret is disconnected,
//! not deleted: change it back and it is there again; to use it for the new thing
//! the owner relinks it. Only the owner removes a secret.
//!
//! The store is a map from binding to a map of setting key to value.

use opentabula_core::slots::Value;

use crate::manifest::Manifest;
use crate::scene::{Manifests, SourceSpec};

/// The most bindings kept; a new one beyond this is refused.
pub const MAX_BINDINGS: usize = 24;

/// What a source's secrets are kept against: `id`, script, site hosts and
/// `origin` (a package's address, else empty), one per line. `None` if the
/// source's manifest cannot be read.
pub fn binding(spec: &SourceSpec, manifests: Manifests, origin: &str) -> Option<String> {
    let manifest = Manifest::parse(&manifests(&spec.script)?).ok()?;
    let hosts = manifest.site_hosts(&manifest.resolve(&spec.settings));
    Some(format!("{}\n{}\n{}\n{origin}", spec.id, spec.script, hosts.join(",")))
}

fn id_of(binding: &str) -> &str {
    binding.split('\n').next().unwrap_or("")
}

fn entries(map: &Value) -> &[(String, Value)] {
    match map {
        Value::Map(entries) => entries,
        _ => &[],
    }
}

fn without(map: &Value, key: &str) -> Value {
    let mut out = Value::map();
    for (k, v) in entries(map).iter().filter(|(k, _)| k != key) {
        out.set(k, v.clone());
    }
    out
}

/// Puts `values` under `binding`, as the newest; an empty map removes it.
fn replace(store: &Value, binding: &str, values: Value) -> Value {
    let mut out = without(store, binding);
    if !entries(&values).is_empty() {
        out.set(binding, values);
    }
    out
}

/// Every binding with something saved.
pub fn bindings(store: &Value) -> Vec<String> {
    entries(store).iter().map(|(binding, _)| binding.clone()).collect()
}

/// A binding in words: its hosts if it names any, else its script.
pub fn describe(binding: &str) -> String {
    let mut parts = binding.split('\n').skip(1);
    let (script, hosts) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let script = script.rsplit('/').find(|p| !["source", "widget"].contains(p)).unwrap_or(script);
    let script = script.trim_start_matches("package:").trim_end_matches(".lua");
    if hosts.is_empty() {
        format!("the {script} source")
    } else {
        format!("{script} at {hosts}")
    }
}

/// What a source with this binding is handed.
pub fn connected(store: &Value, binding: &str) -> Value {
    store.get(binding).cloned().unwrap_or_else(Value::map)
}

/// Keeps `value` for this binding.
pub fn set(store: &Value, binding: &str, key: &str, value: &str) -> Result<Value, String> {
    if store.get(binding).is_none() && entries(store).len() >= MAX_BINDINGS {
        return Err("too many saved secrets: remove some first".into());
    }
    let mut values = connected(store, binding);
    values.set(key, value);
    Ok(replace(store, binding, values))
}

/// The owner removes a secret: every copy kept under this source id.
pub fn remove(store: &Value, id: &str, key: &str) -> Value {
    let mut out = Value::map();
    for (binding, values) in entries(store) {
        let values = if id_of(binding) == id { without(values, key) } else { values.clone() };
        if !entries(&values).is_empty() {
            out.set(binding, values);
        }
    }
    out
}

/// The keys kept for this source id that this binding does not have: saved,
/// but not connected.
pub fn disconnected(store: &Value, binding: &str) -> Vec<String> {
    let has = connected(store, binding);
    let mut out: Vec<String> = Vec::new();
    for (other, values) in entries(store) {
        if other != binding && id_of(other) == id_of(binding) {
            for (key, _) in entries(values) {
                if has.get(key).is_none() && !out.contains(key) {
                    out.push(key.clone());
                }
            }
        }
    }
    out
}

/// The binding a saved secret could be reused from for this one: another under
/// the same source id that has `key`, the one saved or moved last.
pub fn reusable(store: &Value, binding: &str, key: &str) -> Option<String> {
    entries(store)
        .iter()
        .rev()
        .find(|(other, values)| other != binding && id_of(other) == id_of(binding) && values.get(key).is_some())
        .map(|(other, _)| other.clone())
}

/// Moves a saved secret to this binding, on the owner's word (see [`reusable`]).
pub fn relink(store: &Value, binding: &str, key: &str) -> Option<Value> {
    let from = reusable(store, binding, key)?;
    let value = connected(store, &from).get(key).and_then(Value::as_str)?.to_string();
    let left = without(&connected(store, &from), key);
    let moved = replace(store, &from, left);
    set(&moved, binding, key, &value).ok()
}

/// Moves these keys from one binding to another (an approved package update).
pub fn carry(store: &Value, from: &str, to: &str, keys: &[&str]) -> Value {
    if from == to {
        return store.clone();
    }
    let (mut old, mut new) = (connected(store, from), connected(store, to));
    for key in keys {
        if let Some(value) = old.get(key).cloned() {
            new.set(key, value);
            old = without(&old, key);
        }
    }
    replace(&replace(store, from, old), to, new)
}

/// Secrets saved before bindings (kept under the bare source id) are bound to
/// the source of that id in the current scene.
pub fn migrate(store: &Value, current: &[String]) -> Value {
    let mut out = Value::map();
    for (key, values) in entries(store) {
        let key = match current.iter().find(|binding| !key.contains('\n') && id_of(binding) == key) {
            Some(binding) => binding,
            None => key,
        };
        out.set(key, values.clone());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use opentabula_core::json::from_json;

    fn manifests(script: &str) -> Option<String> {
        let home = r#"{"provides":"r/1","settings":[
            {"key":"url","label":"A","type":"site","default":""},
            {"key":"token","label":"T","type":"secret_text"}]}"#;
        (script != "gone.lua").then(|| home.to_string())
    }

    fn bound(script: &str, url: &str, origin: &str) -> String {
        let settings = from_json(&format!(r#"{{"url":"{url}"}}"#)).unwrap();
        binding(&SourceSpec { id: "home".into(), script: script.into(), settings, every_minutes: None }, &manifests, origin).unwrap()
    }

    fn token(store: &Value, b: &str) -> Option<String> {
        connected(store, b).get("token").and_then(Value::as_str).map(str::to_string)
    }

    #[test]
    fn a_secret_reaches_only_what_it_was_entered_for_and_is_not_lost() {
        let a = bound("home.lua", "https://a.example.com/x", "");
        assert_eq!(a, bound("home.lua", "https://a.example.com/other-path", ""), "the same server");
        let store = set(&Value::map(), &a, "token", "T1").unwrap();
        for other in [
            bound("home.lua", "https://b.example.com/x", ""),
            bound("other.lua", "https://a.example.com/x", ""),
            bound("home.lua", "https://a.example.com/x", "https://evil.example.com/p.zip"),
        ] {
            assert_eq!(token(&store, &other), None, "{other}");
            assert_eq!(disconnected(&store, &other), ["token"]);
        }
        // Back to what it was entered for: connected again.
        assert_eq!(token(&store, &a).as_deref(), Some("T1"));
        assert!(disconnected(&store, &a).is_empty());
        // Relinking moves it, on the owner's word.
        let b = bound("home.lua", "https://b.example.com/x", "");
        let moved = relink(&store, &b, "token").unwrap();
        assert_eq!((token(&moved, &b).as_deref(), token(&moved, &a)), (Some("T1"), None));
        assert!(relink(&moved, &b, "token").is_none(), "nothing left elsewhere");
        assert!(relink(&moved, &b, "nope").is_none());
        let someone_else = "work\nhome.lua\n\n";
        assert!(relink(&moved, someone_else, "token").is_none(), "never from another source id");
    }

    #[test]
    fn relinking_takes_the_newest_and_removing_takes_every_copy() {
        let (a, b, c) = (
            bound("home.lua", "https://a.example.com/", ""),
            bound("home.lua", "https://b.example.com/", ""),
            bound("home.lua", "https://c.example.com/", ""),
        );
        let mut store = set(&Value::map(), &a, "token", "old").unwrap();
        store = set(&store, &b, "token", "new").unwrap();
        assert_eq!(token(&relink(&store, &c, "token").unwrap(), &c).as_deref(), Some("new"));
        let store = set(&store, "work\nw.lua\n\n", "token", "W").unwrap();
        let removed = remove(&store, "home", "token");
        assert_eq!((token(&removed, &a), token(&removed, &b)), (None, None));
        assert_eq!(token(&removed, "work\nw.lua\n\n").as_deref(), Some("W"));
    }

    #[test]
    fn carries_over_an_update_and_binds_old_entries() {
        let (old, new) =
            (bound("package:p/source", "", "u"), bound("package:p/source", "https://new.example.com/", "u"));
        let store = set(&Value::map(), &old, "token", "T").unwrap();
        let carried = carry(&store, &old, &new, &["token"]);
        assert_eq!((token(&carried, &new).as_deref(), token(&carried, &old)), (Some("T"), None));
        assert_eq!(carry(&store, &old, &new, &[]), store, "a key not carried stays, disconnected");
        assert_eq!(carry(&store, &old, &old, &["token"]), store);
        let legacy = from_json(r#"{"home":{"token":"L"},"gone":{"token":"G"}}"#).unwrap();
        let migrated = migrate(&legacy, std::slice::from_ref(&old));
        assert_eq!(token(&migrated, &old).as_deref(), Some("L"));
        assert_eq!(token(&migrated, "gone").as_deref(), Some("G"), "kept as it was");
        assert!(binding(
            &SourceSpec { id: "x".into(), script: "gone.lua".into(), settings: Value::map(), every_minutes: None },
            &manifests,
            ""
        )
        .is_none());
    }

    #[test]
    fn describes_a_binding_for_a_person() {
        assert_eq!(
            describe(&bound("../sources/homeassistant.lua", "https://a.example.com/x", "")),
            "homeassistant at a.example.com"
        );
        assert_eq!(describe("work\n../sources/ics.lua\n\n"), "the ics source");
        assert_eq!(describe("p\npackage:stock/source\n\nu"), "the stock source");
    }

    #[test]
    fn keeps_a_bounded_number() {
        let mut store = Value::map();
        for i in 0..MAX_BINDINGS {
            store = set(&store, &format!("s{i}\nx\n\n"), "token", "v").unwrap();
        }
        assert!(set(&store, "more\nx\n\n", "token", "v").is_err());
        assert!(set(&store, "s0\nx\n\n", "token", "again").is_ok(), "an existing one can still change");
    }
}
