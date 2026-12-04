//! Page apps: a source that serves pages under `/apps/ID/` (docs/app-contract.md, "Page
//! apps"). The host turns an HTTP request into the `req` table a script's `handle(req,
//! ctx)` gets, checks the table it returns, and wraps it in a page with a content policy
//! that keeps the page from loading scripts or reaching anywhere else. Shared by the
//! emulator and, later, the firmware's web server.
//!
//! An answer is a table with exactly one of:
//! - `html`: the body of a page (the host adds the head, a bar naming the app, a little
//!   style), up to 64 KB;
//! - `json`: any value, sent as JSON;
//! - `ics`: an iCalendar text, sent as `text/calendar` (for a feed such as `/feed.ics`);
//! - `redirect`: a path inside the app, such as `"/"`; the browser is sent there (303).
//!
//! and optionally `status` (200, 400, 403, 404, 405, 409, 422, 429 or 500; 303 comes with
//! `redirect`).

use opentabula_core::json::{from_json, to_json};
use opentabula_core::sha256::{hex, sha256};
use opentabula_core::slots::Value;

use crate::{run_request, Context, Libraries, Limits};

/// The largest request body a page app is given.
pub const BODY_LIMIT: usize = 16 * 1024;
/// The largest answer: the `html` body or the `json` text.
pub const ANSWER_LIMIT: usize = 64 * 1024;
const MAX_FIELDS: usize = 32;
const MAX_NAME: usize = 40;
const MAX_VALUE: usize = 2000;
const MAX_PATH: usize = 200;

/// Sent with every page: nothing but the page itself may load, no scripts run, forms can
/// only post back, and the page cannot be framed.
pub const CONTENT_POLICY: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// What the host sends back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    /// For a redirect: where to.
    pub location: Option<String>,
    pub body: Vec<u8>,
}

impl Reply {
    /// The headers every reply carries besides its type and length.
    pub fn headers() -> [(&'static str, &'static str); 4] {
        [
            ("Content-Security-Policy", CONTENT_POLICY),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
            ("Cache-Control", "no-store"),
        ]
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// The page around an app's `body`: the head, a bar with the app's name, and some style.
pub fn page(title: &str, body: &str) -> String {
    let title = escape(title);
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>{title} · OpenTabula</title><style>{STYLE}</style></head><body>\
<header class=\"bar\"><b>{title}</b><span>an OpenTabula app</span></header><main>{body}</main></body></html>\n"
    )
}

const STYLE: &str = "\
:root{color-scheme:light dark;--bg:#f6f6f3;--fg:#1d1d1b;--muted:#66665f;--line:#cfcfc8;--accent:#2a64a8;--bad:#b42318}\
@media(prefers-color-scheme:dark){:root{--bg:#1b1b1a;--fg:#ecece8;--muted:#a2a29b;--line:#44443f;--accent:#7db0ea;--bad:#f97066}}\
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.45 system-ui,sans-serif}\
.bar{display:flex;justify-content:space-between;align-items:baseline;gap:12px;padding:10px 16px;border-bottom:1px solid var(--line)}\
.bar span{color:var(--muted);font-size:13px}main{max-width:40rem;margin:0 auto;padding:16px}\
h1,h2{margin:.2em 0 .5em}label{display:block;margin:.6em 0 .2em;color:var(--muted);font-size:14px}\
input,select,textarea{font:inherit;padding:6px 8px;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--fg);max-width:100%}\
button{font:inherit;padding:6px 14px;border-radius:6px;border:1px solid var(--accent);background:var(--accent);color:#fff;cursor:pointer}\
button.plain{background:none;color:var(--fg);border-color:var(--line)}ul{padding-left:1.1em}li{margin:.4em 0}\
.error{color:var(--bad)}.muted{color:var(--muted)}";

/// A plain page for when the app failed or could not be reached.
pub fn error_reply(title: &str, status: u16, message: &str) -> Reply {
    let body = format!("<h1>{}</h1><p class=\"error\">{}</p>", status_text(status), escape(message));
    Reply { status, content_type: "text/html; charset=utf-8", location: None, body: page(title, &body).into_bytes() }
}

fn status_text(status: u16) -> &'static str {
    match status {
        400 => "Bad request",
        403 => "Not allowed",
        404 => "Not found",
        405 => "Method not allowed",
        409 => "Conflict",
        413 => "Too large",
        422 => "Not accepted",
        429 => "Too many requests",
        _ => "Something went wrong",
    }
}

fn percent_decode(text: &str, plus_is_space: bool) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
                out.push(hex.ok_or("a bad %-escape")?);
                i += 3;
            }
            b'+' if plus_is_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| "text that is not UTF-8".to_string())
}

/// `a=1&b=two%20words` as pairs, the first of a repeated name kept. At most 32 fields, names
/// up to 40 bytes and values up to 2000, no control characters except in a value's own line
/// breaks.
pub fn parse_form(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in text.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let (name, value) = (percent_decode(name, true)?, percent_decode(value, true)?);
        if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
            return Err("a bad field name".into());
        }
        if value.len() > MAX_VALUE || value.chars().any(|c| c.is_control() && c != '\n' && c != '\r') {
            return Err(format!("the field {name} is too long or has control characters"));
        }
        if out.len() >= MAX_FIELDS {
            return Err("too many fields".into());
        }
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, value));
        }
    }
    Ok(out)
}

fn map_of(pairs: Vec<(String, String)>) -> Value {
    let mut map = Value::map();
    for (name, value) in pairs {
        map.set(&name, value);
    }
    map
}

/// The path below the app's root, decoded and checked: it starts with `/`, has no `..` or
/// empty segments and no control characters. `"/"` for the root.
fn clean_path(path: &str) -> Result<String, String> {
    let decoded = percent_decode(path, false)?;
    if decoded.len() > MAX_PATH || !decoded.starts_with('/') || decoded.chars().any(char::is_control) {
        return Err("a bad path".into());
    }
    let trimmed = decoded.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("/".into());
    }
    if trimmed[1..].split('/').any(|segment| segment.is_empty() || segment == "." || segment == "..") {
        return Err("a bad path".into());
    }
    Ok(trimmed.to_string())
}

/// The `req` table a script gets: `method`, `base` (`/apps/ID`, to build links with), `path` (below `/apps/ID`, `"/"` for the root),
/// `query` and `form` (tables of strings; `form` for a posted form), `body` (the text, up to
/// 16 KB) and `json` (the body decoded, if it was sent as JSON). Fails with a sentence for
/// what the host should answer 400 or 413 to.
pub fn request_value(
    id: &str,
    method: &str,
    path: &str,
    query: &str,
    content_type: &str,
    body: &[u8],
) -> Result<Value, String> {
    if body.len() > BODY_LIMIT {
        return Err("the request is too large".into());
    }
    if !matches!(method, "GET" | "POST") {
        return Err(format!("{method} is not supported"));
    }
    let text = std::str::from_utf8(body).map_err(|_| "the body is not UTF-8".to_string())?;
    let kind = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mut req = Value::map();
    req.set("method", method)
        .set("base", format!("/apps/{id}"))
        .set("path", clean_path(path)?)
        .set("query", map_of(parse_form(query)?));
    req.set("form", if kind == "application/x-www-form-urlencoded" { map_of(parse_form(text)?) } else { Value::map() });
    req.set("body", text);
    if kind == "application/json" && !text.trim().is_empty() {
        req.set("json", from_json(text).ok_or("the body is not valid JSON")?);
    }
    Ok(req)
}

/// The answer a script returned (as JSON text), checked and made into a reply for the app
/// `id` whose pages carry the name `title`.
pub fn reply(id: &str, title: &str, answer: &str) -> Result<Reply, String> {
    let value = from_json(answer).ok_or("the answer is not a table")?;
    let Value::Map(_) = value else { return Err("the answer is not a table".into()) };
    let present: Vec<&str> =
        ["html", "json", "ics", "redirect"].into_iter().filter(|k| value.get(k).is_some()).collect();
    if present.len() != 1 {
        return Err("an answer has exactly one of html, json, ics and redirect".into());
    }
    let status = match value.get("status") {
        None => None,
        Some(Value::Int(n)) if [200, 400, 403, 404, 405, 409, 422, 429, 500].contains(n) => Some(*n as u16),
        Some(_) => return Err("status is one of 200, 400, 403, 404, 405, 409, 422, 429, 500".into()),
    };
    match present[0] {
        "html" => {
            let html = value.get("html").and_then(Value::as_str).ok_or("html is text")?;
            if html.len() > ANSWER_LIMIT {
                return Err(format!("the page is over {} KB", ANSWER_LIMIT / 1024));
            }
            Ok(Reply {
                status: status.unwrap_or(200),
                content_type: "text/html; charset=utf-8",
                location: None,
                body: page(title, html).into_bytes(),
            })
        }
        "ics" => {
            let ics = value.get("ics").and_then(Value::as_str).ok_or("ics is text")?;
            if ics.len() > ANSWER_LIMIT {
                return Err(format!("the calendar is over {} KB", ANSWER_LIMIT / 1024));
            }
            if !ics.starts_with("BEGIN:VCALENDAR") {
                return Err("ics is a calendar: it starts with BEGIN:VCALENDAR".into());
            }
            Ok(Reply {
                status: status.unwrap_or(200),
                content_type: "text/calendar; charset=utf-8",
                location: None,
                body: ics.as_bytes().to_vec(),
            })
        }
        "json" => {
            let json = to_json(value.get("json").unwrap_or(&Value::Nil));
            if json.len() > ANSWER_LIMIT {
                return Err(format!("the answer is over {} KB", ANSWER_LIMIT / 1024));
            }
            Ok(Reply {
                status: status.unwrap_or(200),
                content_type: "application/json",
                location: None,
                body: json.into_bytes(),
            })
        }
        _ => {
            if status.is_some() {
                return Err("a redirect has no status".into());
            }
            let path = value.get("redirect").and_then(Value::as_str).ok_or("redirect is a path")?;
            let ok = path.starts_with('/')
                && !path.starts_with("//")
                && path.len() <= MAX_PATH
                && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_.-?=&%".contains(&b))
                && !path.contains("..");
            if !ok {
                return Err("a redirect is a path in the app, such as \"/\"".into());
            }
            Ok(Reply {
                status: 303,
                content_type: "text/plain; charset=utf-8",
                location: Some(format!("/apps/{id}{}", if path == "/" { "/" } else { path })),
                body: Vec::new(),
            })
        }
    }
}

/// A key for a source that takes pushes, made from 16 random bytes the host supplies: 32
/// hex digits. Shown once; the device keeps only [`key_hash`] of it.
pub fn new_key(random: &[u8; 16]) -> String {
    random.iter().map(|b| format!("{b:02x}")).collect()
}

/// What the device keeps of a key: `sha256:` and the hash, so a copy of the stored list does
/// not give the key away.
pub fn key_hash(key: &str) -> String {
    format!("sha256:{}", hex(&sha256(key.as_bytes())))
}

/// A push: `body` (JSON, an object) sent with `given` as the key, for a source whose stored
/// key hash is `stored` (see [`key_hash`]). The values in the body replace the same names in
/// `data`; `null` removes one; other values stay. Returns the new data set, or the status and
/// a sentence. Nothing changes on an error. A name starting with `_` is the source's own and
/// cannot be pushed.
pub fn push(data: &Value, stored: &str, given: Option<&str>, body: &[u8]) -> Result<Value, (u16, String)> {
    // Compared without stopping at the first difference.
    let same = given.is_some_and(|g| {
        let theirs = key_hash(g);
        theirs.len() == stored.len()
            && !stored.is_empty()
            && theirs.bytes().zip(stored.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    });
    if !same {
        return Err((403, "the key is missing or wrong".into()));
    }
    if body.len() > crate::fetch::MAX_DATA_BYTES {
        return Err((413, "the data is too large".into()));
    }
    let text = std::str::from_utf8(body).map_err(|_| (400, "the body is not UTF-8".to_string()))?;
    let Some(Value::Map(entries)) = from_json(text) else {
        return Err((400, "the body is a JSON object".into()));
    };
    let mut out = data.clone();
    for (name, value) in entries {
        let valid = (1..=32).contains(&name.len())
            && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !name.starts_with('_');
        if !valid {
            return Err((422, format!("{name:?} is not a name a push can set")));
        }
        crate::fetch::set_value(&mut out, &name, value).map_err(|e| (413, e))?;
    }
    Ok(out)
}

/// Where a request to `/apps...` goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Route<'a> {
    /// `/apps` or `/apps/`: the list of apps.
    Index,
    /// `/apps/ID/BELOW?QUERY`: `below` is the path below the app, `/` for its root.
    App { id: &'a str, below: &'a str, query: &'a str },
}

/// Splits a request target (the path and query as sent). `None` if it is not under `/apps`.
pub fn route(target: &str) -> Option<Route<'_>> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let rest = path.strip_prefix("/apps")?;
    if rest.is_empty() || rest == "/" {
        return Some(Route::Index);
    }
    let rest = rest.strip_prefix('/')?;
    Some(match rest.split_once('/') {
        Some((id, tail)) => Route::App { id, below: &path[path.len() - tail.len() - 1..], query },
        None => Route::App { id: rest, below: "/", query },
    })
}

/// The list of apps at `/apps/`: id and title of each.
pub fn index(apps: &[(&str, &str)]) -> Reply {
    let mut body = String::from("<h1>Apps</h1>");
    if apps.is_empty() {
        body.push_str("<p class=\"muted\">This device has no page apps.</p>");
    } else {
        body.push_str("<ul>");
        for (id, title) in apps {
            body.push_str(&format!("<li><a href=\"/apps/{}/\">{}</a></li>", escape(id), escape(title)));
        }
        body.push_str("</ul>");
    }
    Reply {
        status: 200,
        content_type: "text/html; charset=utf-8",
        location: None,
        body: page("Apps", &body).into_bytes(),
    }
}

/// A page app: its Lua and settings.
pub struct App<'a> {
    pub id: &'a str,
    /// The name on the bar of its pages.
    pub title: &'a str,
    /// The script's name, for error messages.
    pub name: &'a str,
    pub source: &'a str,
    pub settings: &'a Value,
}

/// What one request came to.
pub struct Served {
    pub reply: Reply,
    /// The app's data set after the request, if the run succeeded and the answer was good; the
    /// host keeps it (writing only if it changed). `None` leaves the data as it was.
    pub data: Option<Value>,
    /// What the script printed, and why a run failed, for the host's log. Never page contents.
    pub log: String,
}

/// A data set as others may read it: without its private values (names starting with `_`).
pub fn public(data: &Value) -> Value {
    match data {
        Value::Map(entries) => Value::Map(entries.iter().filter(|(k, _)| !k.starts_with('_')).cloned().collect()),
        _ => Value::map(),
    }
}

/// The name of an export's format, in its `opentabula_export` value.
const EXPORT_VERSION: i64 = 1;

/// The backup of a device's own data: each source that serves pages or takes pushes, as
/// `(id, kind, data)`, private values included.
pub fn export(sources: &[(&str, &str, &Value)]) -> String {
    let list = sources
        .iter()
        .map(|(id, kind, data)| {
            let mut item = Value::map();
            item.set("id", *id).set("kind", *kind).set("data", (*data).clone());
            item
        })
        .collect::<Vec<_>>();
    let mut out = Value::map();
    out.set("opentabula_export", EXPORT_VERSION).set("sources", Value::from(list));
    to_json(&out)
}

/// Reads an [`export`] for a device whose own sources are `here`, as `(id, kind)`: the new
/// data set of each source the file fills. An entry goes to the source of the same id and
/// kind, else to the only source of that kind. All of it is taken or none of it.
pub fn import(text: &str, here: &[(&str, &str)]) -> Result<Vec<(String, Value)>, String> {
    let value = from_json(text).ok_or("not JSON")?;
    if !matches!(value.get("opentabula_export"), Some(Value::Int(EXPORT_VERSION))) {
        return Err("not an OpenTabula export".into());
    }
    let Some(Value::List(items)) = value.get("sources") else { return Err("the export lists no sources".into()) };
    let mut out: Vec<(String, Value)> = Vec::new();
    for item in items {
        let part = |key: &str| item.get(key).and_then(Value::as_str).ok_or("an entry is missing its id or kind");
        let (id, kind) = (part("id")?, part("kind")?);
        let of_kind: Vec<&str> = here.iter().filter(|(_, k)| *k == kind).map(|(i, _)| *i).collect();
        let target = match of_kind.iter().find(|i| **i == id) {
            Some(same) => *same,
            None if of_kind.len() == 1 => of_kind[0],
            None => return Err(format!("no source here to take {id} ({kind})")),
        };
        let Some(data @ Value::Map(_)) = item.get("data") else { return Err(format!("{id}: no data")) };
        if to_json(data).len() > crate::fetch::MAX_DATA_BYTES {
            return Err(format!("{id}: the data is too large"));
        }
        if out.iter().any(|(t, _)| t == target) {
            return Err(format!("two entries for {target}"));
        }
        out.push((target.to_string(), data.clone()));
    }
    if out.is_empty() {
        return Err("the export is empty".into());
    }
    Ok(out)
}

/// Answers a request to a page app: checks the request, runs `handle(req, ctx)`, checks its
/// answer and wraps it. Any failure is an error page and leaves the data alone.
#[allow(clippy::too_many_arguments)]
pub fn serve(
    app: &App,
    data: &Value,
    method: &str,
    below: &str,
    query: &str,
    content_type: &str,
    body: &[u8],
    context: Context,
    libraries: Option<Libraries>,
) -> Served {
    let failed = |status: u16, message: &str, log: String| Served {
        reply: error_reply(app.title, status, message),
        data: None,
        log,
    };
    // The read-only local feed is the host's: the same for every app, and no script runs.
    if method == "GET" && below == "/feed.json" {
        let json = to_json(&public(data));
        let reply = Reply { status: 200, content_type: "application/json", location: None, body: json.into_bytes() };
        return Served { reply, data: None, log: String::new() };
    }
    let req = match request_value(app.id, method, below, query, content_type, body) {
        Ok(req) => req,
        Err(e) => {
            let status = if e.contains("too large") {
                413
            } else if e.contains("not supported") {
                405
            } else {
                400
            };
            return failed(status, &e, String::new());
        }
    };
    let out = run_request(app.source, app.name, data, app.settings, &req, context, Limits::request(), libraries);
    let mut log = out.outcome.log.trim_end().to_string();
    let answer = match (out.outcome.ok, out.response) {
        (true, Some(answer)) => answer,
        _ => {
            log.push_str(&format!("\nerror: {}", out.outcome.error));
            return failed(500, &format!("The app failed: {}", out.outcome.error), log);
        }
    };
    match reply(app.id, app.title, &answer) {
        Ok(reply) => Served { reply, data: Some(out.data), log },
        Err(e) => {
            log.push_str(&format!("\nbad answer: {e}"));
            failed(500, &format!("The app gave a bad answer: {e}"), log)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(text: &str) -> Vec<(String, String)> {
        parse_form(text).unwrap()
    }

    #[test]
    fn reads_forms_and_queries() {
        assert_eq!(
            pairs("a=1&b=two+words&c=%C3%A9%21&d="),
            [
                ("a".into(), "1".into()),
                ("b".into(), "two words".into()),
                ("c".into(), "é!".into()),
                ("d".into(), "".into())
            ]
        );
        assert_eq!(pairs("a=1&a=2"), [("a".into(), "1".into())], "the first of a repeated name");
        assert_eq!(pairs(""), []);
        assert_eq!(pairs("flag"), [("flag".into(), "".into())]);
        assert_eq!(pairs("t=line%0Aone"), [("t".into(), "line\none".to_string())]);
        for bad in [
            "a=%zz",
            "a=%4",
            "a=%FF",
            "=1",
            "a%00=1",
            "a=%07",
            &format!("{}=1", "n".repeat(41)),
            &format!("a={}", "v".repeat(2001)),
        ] {
            assert!(parse_form(bad).is_err(), "{bad}");
        }
        let many: Vec<String> = (0..33).map(|i| format!("f{i}=1")).collect();
        assert!(parse_form(&many.join("&")).is_err());
    }

    #[test]
    fn builds_the_request_table() {
        let get = request_value("room", "GET", "/", "day=2026-11-28&x=1", "", b"").unwrap();
        assert_eq!(
            to_json(&get),
            r#"{"method":"GET","base":"/apps/room","path":"/","query":{"day":"2026-11-28","x":"1"},"form":{},"body":""}"#
        );
        let post = request_value(
            "room",
            "POST",
            "/book/",
            "",
            "application/x-www-form-urlencoded; charset=UTF-8",
            b"title=Stand-up&start=09%3A00",
        )
        .unwrap();
        assert_eq!(post.get("path").and_then(Value::as_str), Some("/book"), "a trailing slash is dropped");
        assert_eq!(to_json(post.get("form").unwrap()), r#"{"title":"Stand-up","start":"09:00"}"#);
        let json = request_value("room", "POST", "/api", "", "application/json", br#"{"n":[1,2]}"#).unwrap();
        assert_eq!(to_json(json.get("json").unwrap()), r#"{"n":[1,2]}"#);
        assert_eq!(json.get("form"), Some(&Value::map()));
        // A form sent as plain text is not parsed as one.
        let text = request_value("room", "POST", "/x", "", "text/plain", b"a=1").unwrap();
        assert_eq!((text.get("form"), text.get("body").and_then(Value::as_str)), (Some(&Value::map()), Some("a=1")));
        for (method, path, content_type, body, why) in [
            ("PUT", "/", "", &b""[..], "not supported"),
            ("GET", "/../admin", "", b"", "bad path"),
            ("GET", "/a/../b", "", b"", "bad path"),
            ("GET", "//x", "", b"", "bad path"),
            ("GET", "/a//b", "", b"", "bad path"),
            ("GET", "/a/./b", "", b"", "bad path"),
            ("GET", "x", "", b"", "bad path"),
            ("GET", "/%2e%2e/x", "", b"", "bad path"),
            ("GET", "/%00", "", b"", "bad path"),
            ("GET", "/%zz", "", b"", "%-escape"),
            ("POST", "/", "application/json", b"{nope", "valid JSON"),
            ("POST", "/", "text/plain", &[0xFF, 0xFE][..], "UTF-8"),
        ] {
            let err = request_value("room", method, path, "", content_type, body).unwrap_err();
            assert!(err.contains(why) || err.contains("bad path"), "{method} {path}: {err}");
        }
        assert!(request_value("room", "POST", "/", "", "text/plain", &vec![b'x'; BODY_LIMIT + 1])
            .unwrap_err()
            .contains("too large"));
        assert!(request_value("room", "POST", "/", "", "text/plain", &vec![b'x'; BODY_LIMIT]).is_ok());
        assert!(request_value("room", "GET", "/", "a=%zz", "", b"").is_err());
        assert!(request_value("room", "GET", &format!("/{}", "a".repeat(300)), "", "", b"").is_err());
    }

    #[test]
    fn turns_an_answer_into_a_reply() {
        let html = reply("room", "Meeting room", r#"{"html":"<h1>Hi &amp; bye</h1>"}"#).unwrap();
        assert_eq!((html.status, html.content_type), (200, "text/html; charset=utf-8"));
        let text = String::from_utf8(html.body).unwrap();
        assert!(text.starts_with("<!doctype html>") && text.contains("<main><h1>Hi &amp; bye</h1></main>"));
        assert!(
            text.contains("<title>Meeting room · OpenTabula</title>")
                && text.contains("<header class=\"bar\"><b>Meeting room</b>")
        );
        assert!(!text.contains("<script"), "the wrapper has no script");
        // The name on the bar is escaped.
        let page = String::from_utf8(reply("x", "A <b>&\"app\"", r#"{"html":""}"#).unwrap().body).unwrap();
        assert!(page.contains("A &lt;b&gt;&amp;&quot;app&quot;") && !page.contains("<b>&"), "{page}");
        let invalid = reply("room", "Room", r#"{"status":422,"html":"<p>no</p>"}"#).unwrap();
        assert_eq!(invalid.status, 422);
        let json = reply("room", "Room", r#"{"json":{"free":true,"n":[1]}}"#).unwrap();
        assert_eq!(
            (json.status, json.content_type, String::from_utf8(json.body).unwrap().as_str()),
            (200, "application/json", r#"{"free":true,"n":[1]}"#)
        );
        let back = reply("room", "Room", r#"{"redirect":"/"}"#).unwrap();
        assert_eq!((back.status, back.location.as_deref(), back.body.len()), (303, Some("/apps/room/"), 0));
        let deep = reply("room", "Room", r#"{"redirect":"/day?d=2026-11-28"}"#).unwrap();
        assert_eq!(deep.location.as_deref(), Some("/apps/room/day?d=2026-11-28"));
        for (bad, why) in [
            ("[1]", "not a table"),
            ("nope", "not a table"),
            ("{}", "exactly one"),
            (r#"{"html":"a","json":1}"#, "exactly one"),
            (r#"{"html":5}"#, "html is text"),
            (r#"{"html":"a","status":302}"#, "status is one of"),
            (r#"{"html":"a","status":"200"}"#, "status is one of"),
            (r#"{"redirect":"/","status":200}"#, "no status"),
            (r#"{"redirect":"https://evil.example/"}"#, "a path in the app"),
            (r#"{"redirect":"//evil.example/"}"#, "a path in the app"),
            (r#"{"redirect":"/../admin"}"#, "a path in the app"),
            (r#"{"redirect":"/a\r\nSet-Cookie: x=1"}"#, "a path in the app"),
            (r#"{"redirect":"x"}"#, "a path in the app"),
        ] {
            let err = reply("room", "Room", bad).unwrap_err();
            assert!(err.contains(why), "{bad}: {err}");
        }
        let big = format!(r#"{{"html":"{}"}}"#, "x".repeat(ANSWER_LIMIT + 1));
        assert!(reply("room", "Room", &big).unwrap_err().contains("over 64 KB"));
        let ok = format!(r#"{{"html":"{}"}}"#, "x".repeat(ANSWER_LIMIT));
        assert!(reply("room", "Room", &ok).is_ok());
    }

    #[test]
    fn every_reply_has_a_policy_that_blocks_scripts() {
        let headers = Reply::headers();
        let policy = headers.iter().find(|(n, _)| *n == "Content-Security-Policy").unwrap().1;
        assert!(policy.starts_with("default-src 'none'"), "{policy}");
        assert!(
            !policy.contains("script-src") && !policy.contains("unsafe-eval") && !policy.contains("http"),
            "{policy}"
        );
        assert!(
            policy.contains("form-action 'self'")
                && policy.contains("frame-ancestors 'none'")
                && policy.contains("base-uri 'none'")
        );
        assert!(headers.contains(&("X-Content-Type-Options", "nosniff")));
        assert!(headers.contains(&("Cache-Control", "no-store")));
        let failed = error_reply("Room", 500, "boom <script>alert(1)</script>");
        let text = String::from_utf8(failed.body).unwrap();
        assert_eq!(failed.status, 500);
        assert!(text.contains("&lt;script&gt;") && !text.contains("<script>"), "{text}");
    }

    #[test]
    fn pushes_replace_values_with_the_right_key() {
        let mut data = Value::map();
        data.set("items", from_json("[1]").unwrap()).set("_secret", "mine").set("keep", 1);
        let new = push(&data, &key_hash("k3y"), Some("k3y"), br#"{"items":[1,2],"extra":"x","keep":null}"#).unwrap();
        assert_eq!(to_json(&new), r#"{"items":[1,2],"_secret":"mine","extra":"x"}"#);
        assert_eq!(push(&data, &key_hash("k"), Some("k"), b"{}").unwrap(), data);
        for (key, given, body, status) in [
            ("k3y", None, &br#"{}"#[..], 403),
            ("k3y", Some("wrong"), br#"{}"#, 403),
            ("k3y", Some("k3"), br#"{}"#, 403),
            ("", Some(""), br#"{}"#, 403),
            ("k3y", Some("k3y"), b"nope", 400),
            ("k3y", Some("k3y"), b"[1]", 400),
            ("k3y", Some("k3y"), &[0xFF][..], 400),
            ("k3y", Some("k3y"), br#"{"_secret":"x"}"#, 422),
            ("k3y", Some("k3y"), br#"{"Bad":1}"#, 422),
            ("k3y", Some("k3y"), br#"{"":1}"#, 422),
        ] {
            let stored = if key.is_empty() { String::new() } else { key_hash(key) };
            let err = push(&data, &stored, given, body).unwrap_err();
            assert_eq!(err.0, status, "{key} {given:?} {}: {}", String::from_utf8_lossy(body), err.1);
        }
        let big = vec![b' '; crate::fetch::MAX_DATA_BYTES + 1];
        assert_eq!(push(&data, &key_hash("k"), Some("k"), &big).unwrap_err().0, 413);
        let huge = format!(r#"{{"a":"{}"}}"#, "x".repeat(crate::fetch::MAX_DATA_BYTES));
        assert_eq!(push(&data, &key_hash("k"), Some("k"), huge.as_bytes()).unwrap_err().0, 413);
        // One bad name in the body: nothing is applied.
        assert!(push(&data, &key_hash("k"), Some("k"), br#"{"ok":1,"Bad":2}"#).is_err());
    }

    #[test]
    fn keys_are_made_from_random_bytes_and_only_their_hash_is_kept() {
        let key = new_key(&[0xAB; 16]);
        assert_eq!(key, "abababababababababababababababab");
        let stored = key_hash(&key);
        assert!(stored.starts_with("sha256:") && !stored.contains(&key));
        assert_eq!(opentabula_core::sha256::parse(&stored).map(|h| hex(&h)).as_deref(), stored.strip_prefix("sha256:"));
        assert_ne!(key_hash(&new_key(&[0xAC; 16])), stored);
        assert!(push(&Value::map(), &stored, Some(&key), b"{}").is_ok());
        assert_eq!(push(&Value::map(), &stored, Some(&stored), b"{}").unwrap_err().0, 403, "the hash is not the key");
    }

    #[test]
    fn splits_requests_to_apps() {
        use Route::*;
        assert_eq!(route("/apps"), Some(Index));
        assert_eq!(route("/apps/"), Some(Index));
        assert_eq!(route("/apps?x=1"), Some(Index));
        assert_eq!(route("/apps/room"), Some(App { id: "room", below: "/", query: "" }));
        assert_eq!(route("/apps/room/"), Some(App { id: "room", below: "/", query: "" }));
        assert_eq!(route("/apps/room/book?a=1&b=2"), Some(App { id: "room", below: "/book", query: "a=1&b=2" }));
        assert_eq!(route("/apps/room/a/b/"), Some(App { id: "room", below: "/a/b/", query: "" }));
        assert_eq!(route("/appsx"), None);
        assert_eq!(route("/data/room"), None);
        assert_eq!(route("/"), None);
        let list = String::from_utf8(index(&[("room", "Meeting <room>")]).body).unwrap();
        assert!(list.contains("href=\"/apps/room/\"") && list.contains("Meeting &lt;room&gt;"));
        assert!(String::from_utf8(index(&[]).body).unwrap().contains("no page apps"));
    }

    fn serve_with(source: &str, data: &Value, method: &str, below: &str, body: &[u8]) -> Served {
        let settings = Value::map();
        let app = App { id: "note", title: "Note", name: "note.lua", source, settings: &settings };
        serve(&app, data, method, below, "", "application/x-www-form-urlencoded", body, Context::default(), None)
    }

    #[test]
    fn serves_a_request_and_keeps_only_good_runs() {
        let script = "function handle(req) if req.method == 'POST' then data.set('text', req.form.text) return { redirect = '/' } end \
                      return { html = '<p>' .. (data.get('text') or 'none') .. '</p>' } end";
        let none = Value::map();
        let shown = serve_with(script, &none, "GET", "/", b"");
        assert_eq!((shown.reply.status, shown.data.is_some()), (200, true));
        assert!(String::from_utf8(shown.reply.body).unwrap().contains("<p>none</p>"));
        let posted = serve_with(script, &none, "POST", "/", b"text=hi");
        assert_eq!((posted.reply.status, posted.reply.location.as_deref()), (303, Some("/apps/note/")));
        assert_eq!(to_json(&posted.data.unwrap()), r#"{"text":"hi"}"#);
        // Failures are error pages and leave the data alone.
        for (script, status, why) in [
            ("function handle() error('boom') end", 500, "The app failed"),
            ("function handle() data.set('x', 1) return {} end", 500, "bad answer"),
            ("function handle() return { html = 'a', json = 1 } end", 500, "bad answer"),
            ("function render() end", 500, "The app failed"),
        ] {
            let out = serve_with(script, &none, "GET", "/", b"");
            let text = String::from_utf8(out.reply.body).unwrap();
            assert!(out.data.is_none() && out.reply.status == status && text.contains(why), "{script}: {text}");
            assert!(!out.log.is_empty(), "the log says why");
        }
        assert_eq!(serve_with(script, &none, "PUT", "/", b"").reply.status, 405);
        assert_eq!(serve_with(script, &none, "GET", "/..", b"").reply.status, 400);
        let big = vec![b'x'; BODY_LIMIT + 1];
        assert_eq!(serve_with(script, &none, "POST", "/", &big).reply.status, 413);
    }

    #[test]
    fn exports_and_imports_a_devices_own_data() {
        let data = from_json(r#"{"note":"hi","_who":"Sam"}"#).unwrap();
        assert_eq!(to_json(&public(&data)), r#"{"note":"hi"}"#, "feeds leave private values out");
        let file = export(&[("room", "bookings/1", &data)]);
        let same = import(&file, &[("room", "bookings/1")]).unwrap();
        assert_eq!(same, [("room".to_string(), data.clone())], "a backup keeps them");
        let other = import(&file, &[("door", "bookings/1"), ("n", "note/1")]).unwrap();
        assert_eq!(other[0].0, "door", "the only source of that kind");
        for (text, here) in [
            (file.as_str(), vec![("n", "note/1")]),
            (file.as_str(), vec![("a", "bookings/1"), ("b", "bookings/1")]),
            ("{}", vec![("room", "bookings/1")]),
            ("nonsense", vec![]),
            (r#"{"opentabula_export":1,"sources":[]}"#, vec![]),
            (
                r#"{"opentabula_export":1,"sources":[{"id":"room","kind":"bookings/1","data":5}]}"#,
                vec![("room", "bookings/1")],
            ),
        ] {
            assert!(import(text, &here).is_err(), "{text}");
        }
    }

    #[test]
    fn answers_a_calendar() {
        let ok = reply("room", "Room", r#"{"ics":"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"}"#).unwrap();
        assert_eq!(ok.content_type, "text/calendar; charset=utf-8");
        assert!(reply("room", "Room", r#"{"ics":"<script>"}"#).is_err());
    }
}
