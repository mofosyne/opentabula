//! Page apps in the emulator: `serve` answers `/apps/ID/...` for each source of the scene
//! whose manifest says `"pages": true`, running its `handle(req, ctx)` exactly as the
//! device will. The data sets start from the data directory and live in memory: what an
//! app changes shows on the screen the emulator draws, and is gone when it stops, so the
//! sample files stay as they are.

use std::path::Path;

use opentabula_core::json::from_json;
use opentabula_core::slots::Value;
use opentabula_script::manifest::Manifest;
use opentabula_script::pages::{self, Reply};
use opentabula_script::{run_request, scene, Limits};

use super::{context, Options};

struct App {
    id: String,
    title: String,
    script: String,
    settings: Value,
}

pub struct Apps {
    apps: Vec<App>,
    base: std::path::PathBuf,
    /// Sources that take pushes.
    pushable: Vec<String>,
    /// Each page app's data set, by source id.
    pub live: Value,
}

impl Apps {
    /// The page apps of the layout, if it is a scene; none for a single script.
    pub fn load(options: &Options) -> Result<Apps, String> {
        let path = &options.layout;
        let base = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let mut apps = Apps { apps: Vec::new(), base: base.clone(), pushable: Vec::new(), live: Value::map() };
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            return Ok(apps);
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let value = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
        let manifests = |script: &str| std::fs::read_to_string(base.join(script).with_extension("json")).ok();
        let (sources, _) = scene::validate_scene(&scene::parse_sources(&value)?, &scene::parse(&value)?, &manifests)?;
        for source in sources {
            let manifest_text = manifests(&source.script).unwrap_or_default();
            let manifest = Manifest::parse(&manifest_text).map_err(|e| format!("{}: {e}", source.script))?;
            if !manifest.pages && !manifest.push {
                continue;
            }
            let data_path = options.data_dir().join(format!("{}.json", source.id));
            let data = match std::fs::read_to_string(&data_path) {
                Ok(text) => from_json(&text)
                    .filter(|v| matches!(v, Value::Map(_)))
                    .ok_or_else(|| format!("{}: not a JSON object", data_path.display()))?,
                Err(_) => Value::map(),
            };
            apps.live.set(&source.id, data);
            if manifest.push {
                apps.pushable.push(source.id.clone());
            }
            if !manifest.pages {
                continue;
            }
            apps.apps.push(App {
                title: manifest.title.clone().unwrap_or_else(|| source.id.clone()),
                settings: manifest.resolve(&source.settings),
                id: source.id,
                script: source.script,
            });
        }
        Ok(apps)
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// `POST /data/ID`: data pushed to a source that takes it (see [`pages::push`]).
    pub fn push(&mut self, options: &Options, post: bool, id: &str, key: Option<&str>, body: &[u8]) -> Reply {
        let plain = |status: u16, message: &str| Reply {
            status,
            content_type: "text/plain; charset=utf-8",
            location: None,
            body: message.as_bytes().to_vec(),
        };
        if !post {
            return plain(405, "push is a POST");
        }
        if !self.pushable.iter().any(|p| p == id) {
            return plain(404, "no such source takes pushes");
        }
        let data = self.live.get(id).cloned().unwrap_or_else(Value::map);
        match pages::push(&data, &options.push_key, key, body) {
            Ok(new) => {
                self.live.set(id, new);
                plain(200, "ok")
            }
            Err((status, why)) => plain(status, &why),
        }
    }

    /// The list of apps at `/apps/`.
    fn index(&self) -> Reply {
        let mut body = String::from("<h1>Apps</h1><ul>");
        for app in &self.apps {
            body.push_str(&format!("<li><a href=\"/apps/{0}/\">{1}</a></li>", app.id, app.title));
        }
        body.push_str("</ul>");
        if self.apps.is_empty() {
            body = "<h1>Apps</h1><p class=\"muted\">This layout has no page apps.</p>".into();
        }
        Reply {
            status: 200,
            content_type: "text/html; charset=utf-8",
            location: None,
            body: pages::page("Apps", &body).into_bytes(),
        }
    }

    /// Answers a request for `target` (the path and query as sent).
    pub fn answer(&mut self, options: &Options, method: &str, target: &str, content_type: &str, body: &[u8]) -> Reply {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let rest = path.strip_prefix("/apps").unwrap_or("");
        if rest.is_empty() || rest == "/" {
            return self.index();
        }
        let rest = rest.strip_prefix('/').unwrap_or(rest);
        let (id, below) =
            rest.split_once('/').map_or((rest, "/"), |(id, tail)| (id, &path[path.len() - tail.len() - 1..]));
        let Some(index) = self.apps.iter().position(|a| a.id == id) else {
            return pages::error_reply("Apps", 404, "There is no such app.");
        };
        let title = self.apps[index].title.clone();
        let req = match pages::request_value(id, method, below, query, content_type, body) {
            Ok(req) => req,
            Err(e) => {
                let status = if e.contains("too large") {
                    413
                } else if e.contains("not supported") {
                    405
                } else {
                    400
                };
                return pages::error_reply(&title, status, &e);
            }
        };
        let app = &self.apps[index];
        let source = match std::fs::read_to_string(self.base.join(&app.script)) {
            Ok(text) => text,
            Err(e) => return pages::error_reply(&title, 500, &format!("{}: {e}", app.script)),
        };
        let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
        let data = self.live.get(id).cloned().unwrap_or_else(Value::map);
        let out = run_request(
            &source,
            &app.script,
            &data,
            &app.settings,
            &req,
            context(options, 0, 0),
            Limits::request(),
            Some(&find),
        );
        if !out.outcome.log.is_empty() {
            eprintln!("[{id}] {}", out.outcome.log.trim_end());
        }
        let answer = match (out.outcome.ok, out.response) {
            (true, Some(answer)) => answer,
            _ => {
                eprintln!("[{id}] error: {}", out.outcome.error);
                return pages::error_reply(&title, 500, &format!("The app failed: {}", out.outcome.error));
            }
        };
        match pages::reply(id, &title, &answer) {
            Ok(reply) => {
                self.live.set(id, out.data);
                reply
            }
            Err(e) => {
                eprintln!("[{id}] bad answer: {e}");
                pages::error_reply(&title, 500, &format!("The app gave a bad answer: {e}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> (Apps, Options) {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let args = [format!("{root}/layouts/preview/room.json"), "--time".into(), "2026-11-28T10:40".into()];
        let options = super::super::parse_args(&args).unwrap();
        (Apps::load(&options).unwrap(), options)
    }

    const FORM: &str = "application/x-www-form-urlencoded";

    fn ask(
        apps: &mut Apps,
        options: &Options,
        method: &str,
        target: &str,
        body: &str,
    ) -> (u16, String, Option<String>) {
        let r = apps.answer(options, method, target, FORM, body.as_bytes());
        (r.status, String::from_utf8(r.body).unwrap(), r.location)
    }

    fn bookings(apps: &Apps) -> String {
        opentabula_core::json::to_json(apps.live.get("bookings").unwrap().get("bookings").unwrap())
    }

    #[test]
    fn books_cancels_and_keeps_a_note() {
        let (mut apps, options) = apps();
        let day = "day=2026-11-28";
        let (status, page, _) = ask(&mut apps, &options, "GET", "/apps/bookings/", "");
        assert_eq!(status, 200);
        assert!(page.contains("Design review") && page.contains("Book the room"));
        assert!(page.contains(r#"action="/apps/bookings/book""#), "links are built from req.base");

        let (status, _, location) = ask(
            &mut apps,
            &options,
            "POST",
            "/apps/bookings/book",
            &format!("title=Retro&{day}&start=16:00&till=17:00"),
        );
        assert_eq!((status, location.as_deref()), (303, Some("/apps/bookings/")));
        assert!(bookings(&apps).contains(r#""title":"Retro""#) && bookings(&apps).contains(r#""id":5"#));

        // Refused, and nothing changes.
        let before = bookings(&apps);
        for (form, status, why) in [
            (format!("title=Clash&{day}&start=10:45&till=11:15"), 409, "overlaps Design review"),
            (format!("title=Edge&{day}&start=09:00&till=09:45"), 409, "overlaps Stand-up"),
            (format!("title=Long&{day}&start=18:00&till=23:30"), 422, "at most 240"),
            (format!("title=Back&{day}&start=18:00&till=17:00"), 422, "after the start"),
            (format!("title=&{day}&start=18:00&till=19:00"), 422, "short name"),
            ("title=Old&day=2026-11-01&start=10:00&till=11:00".to_string(), 422, "has passed"),
            ("title=Odd&day=nonsense&start=10:00&till=11:00".to_string(), 422, "Pick a day"),
            (format!("title=Odd&{day}&start=25:00&till=26:00"), 422, "after the start"),
        ] {
            let (got, page, _) = ask(&mut apps, &options, "POST", "/apps/bookings/book", &form);
            assert!(got == status && page.contains(why), "{form}: {got} {why}");
        }
        assert_eq!(bookings(&apps), before);
        // Back to back is fine.
        let (status, ..) = ask(
            &mut apps,
            &options,
            "POST",
            "/apps/bookings/book",
            &format!("title=After&{day}&start=17:00&till=17:30"),
        );
        assert_eq!(status, 303);

        // What people type is escaped in the page.
        ask(
            &mut apps,
            &options,
            "POST",
            "/apps/bookings/book",
            &format!("title=%3Cb%3Ebold%3C%2Fb%3E&{day}&start=20:00&till=20:30"),
        );
        let (_, page, _) = ask(&mut apps, &options, "GET", "/apps/bookings/", "");
        assert!(page.contains("&lt;b&gt;bold&lt;/b&gt;") && !page.contains("<b>bold"));

        let (status, ..) = ask(&mut apps, &options, "POST", "/apps/bookings/cancel", "id=1");
        assert_eq!(status, 303);
        assert!(!bookings(&apps).contains("Stand-up"));
        assert_eq!(ask(&mut apps, &options, "POST", "/apps/bookings/cancel", "id=1").0, 404, "already gone");

        ask(&mut apps, &options, "POST", "/apps/bookings/note", "note=Back+at+3%0Aperhaps");
        assert_eq!(apps.live.get("bookings").unwrap().get("note").and_then(Value::as_str), Some("Back at 3 perhaps"));
        ask(&mut apps, &options, "POST", "/apps/bookings/note", "note=");
        assert!(apps.live.get("bookings").unwrap().get("note").is_none(), "an empty note removes it");
        // The private counter stays in the data set, but widgets never read it.
        assert!(apps.live.get("bookings").unwrap().get("_next").is_some());
    }

    #[test]
    fn refuses_what_it_should() {
        let (mut apps, options) = apps();
        assert_eq!(ask(&mut apps, &options, "GET", "/apps/", "").0, 200);
        assert_eq!(ask(&mut apps, &options, "GET", "/apps/nope/", "").0, 404);
        assert_eq!(ask(&mut apps, &options, "GET", "/apps/bookings/elsewhere", "").0, 404);
        assert_eq!(ask(&mut apps, &options, "GET", "/apps/bookings/%2e%2e/x", "").0, 400);
        assert_eq!(ask(&mut apps, &options, "PUT", "/apps/bookings/", "").0, 405);
        assert_eq!(ask(&mut apps, &options, "GET", "/apps/bookings/?a=%zz", "").0, 400);
        let big = "x".repeat(opentabula_script::pages::BODY_LIMIT + 1);
        assert_eq!(ask(&mut apps, &options, "POST", "/apps/bookings/note", &big).0, 413);
        // GET never changes anything.
        let before = apps.live.clone();
        ask(&mut apps, &options, "GET", "/apps/bookings/book?title=x&day=2026-11-28&start=18:00&till=19:00", "");
        assert_eq!(apps.live, before);
    }

    #[test]
    fn the_sample_data_on_disk_is_not_touched() {
        let (mut apps, options) = apps();
        let path = options.data_dir().join("bookings.json");
        let before = std::fs::read_to_string(&path).unwrap();
        ask(&mut apps, &options, "POST", "/apps/bookings/cancel", "id=2");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    #[test]
    fn a_single_script_has_no_apps() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let options = super::super::parse_args(&[format!("{root}/layouts/widgets/clock.lua")]).unwrap();
        assert!(Apps::load(&options).unwrap().is_empty());
        let scene = super::super::parse_args(&[format!("{root}/layouts/preview/inventory.json")]).unwrap();
        assert!(Apps::load(&scene).unwrap().is_empty(), "sources that only fetch are not apps");
    }

    #[test]
    fn takes_pushes_with_the_key() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let args = [format!("{root}/layouts/preview/push.json"), "--push-key".into(), "secret".into()];
        let options = super::super::parse_args(&args).unwrap();
        let mut apps = Apps::load(&options).unwrap();
        assert!(apps.is_empty(), "no pages, but it takes pushes");
        let body = br#"{"items":[{"name":"Toner","count":1}],"low":["Toner"]}"#;
        assert_eq!(apps.push(&options, true, "stock", Some("wrong"), body).status, 403);
        assert_eq!(apps.push(&options, true, "stock", None, body).status, 403);
        assert_eq!(apps.push(&options, false, "stock", Some("secret"), body).status, 405);
        assert_eq!(apps.push(&options, true, "nope", Some("secret"), body).status, 404);
        assert_eq!(apps.push(&options, true, "stock", Some("secret"), b"nope").status, 400);
        assert_eq!(apps.live.get("stock").unwrap(), &Value::map(), "refused pushes change nothing");
        assert_eq!(apps.push(&options, true, "stock", Some("secret"), body).status, 200);
        assert_eq!(opentabula_core::json::to_json(apps.live.get("stock").unwrap()), String::from_utf8_lossy(body));
        // A source that only fetches takes no pushes.
        let inventory = super::super::parse_args(&[format!("{root}/layouts/preview/inventory.json")]).unwrap();
        assert_eq!(
            Apps::load(&inventory).unwrap().push(&inventory, true, "inventory", Some("emulator"), b"{}").status,
            404
        );
    }
}
