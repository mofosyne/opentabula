//! `opentabula-emu fetch SOURCE.lua`: runs a source's `fetch(ctx)` once, on the
//! source's data set (a JSON file), with the network replaced by files:
//! `--http URL=FILE` answers a request for URL with 200 and the file's contents
//! (`URL=404:FILE` for another status). A request for any other URL fails; the
//! emulator never touches the network. The source may contact only the hosts of
//! its manifest, `SOURCE.json` beside it, and those given with `--allow`.

use std::path::{Path, PathBuf};

use opentabula_core::json::{from_json, to_json};
use opentabula_core::slots::Value;
use opentabula_script::fetch::{FetchEnv, HttpReply};
use opentabula_script::{run_fetch, Limits};

use opentabula_script::scene;

use super::{context, manifest_beside, widget_settings, Options};

/// `URL=FILE` or `URL=STATUS:FILE`. The last `=` separates them, so the URL may
/// have a query string.
pub fn parse_fixture(text: &str) -> Result<(String, u16, PathBuf), String> {
    let (url, rest) = text.rsplit_once('=').ok_or("--http needs URL=FILE")?;
    let (status, file) = match rest.split_once(':') {
        Some((code, file)) if !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit()) => {
            (code.parse().map_err(|_| "--http: a status is 100 to 599")?, file)
        }
        _ => (200, rest),
    };
    if !(100..=599).contains(&status) || url.is_empty() || file.is_empty() {
        return Err("--http needs URL=FILE or URL=STATUS:FILE".into());
    }
    Ok((url.to_string(), status, PathBuf::from(file)))
}

fn read_data(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => match from_json(&text) {
            Some(map @ Value::Map(_)) => Ok(map),
            _ => Err(format!("{}: not a JSON object", path.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::map()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Runs one source's `fetch(ctx)`: its manifest's hosts and `--allow`, the network
/// answered from the `--http` fixtures. Prints what it did; the data set comes
/// back changed only if the run succeeded.
fn run_source(
    options: &Options,
    path: &Path,
    label: &str,
    settings: &Value,
    data: &Value,
) -> Result<opentabula_script::fetch::FetchOutcome, String> {
    let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // The manifest's hosts, those of its `site` settings, and any --allow.
    let mut hosts = Vec::new();
    if let Some(manifest) = manifest_beside(path)? {
        hosts.extend(manifest.hosts.iter().cloned());
        hosts.extend(manifest.site_hosts(settings));
    }
    hosts.extend(options.allow.iter().map(|h| h.to_ascii_lowercase()));
    let fixtures: Vec<(String, u16, PathBuf)> =
        options.http.iter().map(|f| parse_fixture(f)).collect::<Result<_, _>>()?;
    let answer = |url: &str, _headers: &[(String, String)]| -> Result<HttpReply, String> {
        let (_, status, file) = fixtures
            .iter()
            .find(|(u, _, _)| u == url)
            .ok_or_else(|| "no --http fixture for that URL (the emulator does not use the network)".to_string())?;
        let body = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(HttpReply { status: *status, body })
    };
    let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    let env = FetchEnv { hosts: &hosts, http: &answer };
    let out = run_fetch(&source, &name, data, settings, &env, context(options, 0, 0), Limits::fetch(), Some(&find));
    for line in out.outcome.log.lines() {
        println!("{label}log: {line}");
    }
    Ok(out)
}

fn requests(n: u32) -> String {
    format!("{n} request{}", if n == 1 { "" } else { "s" })
}

pub fn fetch(options: &Options) -> Result<bool, String> {
    if options.layout.extension().is_some_and(|e| e == "json") {
        return fetch_scene(options);
    }
    let path = &options.layout;
    let settings = widget_settings(path, options)?;
    let data = match &options.data {
        Some(file) => read_data(file)?,
        None => Value::map(),
    };
    let out = run_source(options, path, "", &settings, &data)?;
    if !out.outcome.ok {
        println!("FAILED: {} (the data set is unchanged)", out.outcome.error);
        return Ok(false);
    }
    println!("ok: {} ms, {} bytes, {}", out.outcome.milliseconds, out.outcome.peak_memory, requests(out.requests));
    println!("data: {}", to_json(&out.data));
    if let Some(file) = &options.data {
        std::fs::write(file, to_json(&out.data) + "\n").map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(true)
}

/// `fetch SCENE.json --data-dir DIR`: runs every source of the scene, each on
/// `DIR/ID.json`, which is written back when its run succeeds.
fn fetch_scene(options: &Options) -> Result<bool, String> {
    let dir =
        options.data_dir.clone().ok_or("fetch SCENE.json needs --data-dir DIR, where the data sets are written")?;
    if !options.set.is_empty() {
        return Err("--set is for a single source; put settings in the scene file".into());
    }
    let path = &options.layout;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let scene_value = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
    let base = path.parent().unwrap_or(Path::new("."));
    let manifests = |script: &str| std::fs::read_to_string(base.join(script).with_extension("json")).ok();
    let placed = scene::parse(&scene_value)?;
    let (sources, _) = scene::validate_scene(&scene::parse_sources(&scene_value)?, &placed, &manifests)?;
    if sources.is_empty() {
        println!("no sources in {}", path.display());
        return Ok(true);
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut all = true;
    for source in &sources {
        let file = dir.join(format!("{}.json", source.id));
        let data = read_data(&file)?;
        let script = base.join(&source.script);
        let settings = match manifest_beside(&script)? {
            Some(manifest) => manifest.resolve(&source.settings),
            None => Value::map(),
        };
        let label = format!("{}: ", source.id);
        let out = run_source(options, &script, &label, &settings, &data)?;
        if out.outcome.ok {
            println!("{label}ok, {}, {}", requests(out.requests), file.display());
            std::fs::write(&file, to_json(&out.data) + "\n").map_err(|e| format!("{}: {e}", file.display()))?;
        } else {
            all = false;
            println!("{label}FAILED: {} (its data set is unchanged)", out.outcome.error);
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options_for(script: &str, extra: &[&str]) -> Options {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut args: Vec<String> = vec![format!("{root}/layouts/sources/{script}")];
        args.extend(extra.iter().map(|s| s.replace("ROOT", root)));
        super::super::parse_args(&args).unwrap()
    }

    fn options(extra: &[&str]) -> Options {
        options_for("inventory.lua", extra)
    }

    #[test]
    fn reads_fixture_arguments() {
        assert_eq!(parse_fixture("https://a.example.com/x=data.json").unwrap().1, 200);
        let (url, status, file) = parse_fixture("https://a.example.com/x?y=1=404:out/err.json").unwrap();
        assert_eq!((url.as_str(), status, file.to_str()), ("https://a.example.com/x?y=1", 404, Some("out/err.json")));
        for bad in [
            "nothing",
            "=file",
            "https://a.example.com/=",
            "https://a.example.com/=99:f",
            "https://a.example.com/=600:f",
        ] {
            assert!(parse_fixture(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_sample_data_set_is_what_the_source_makes() {
        // tests/fixtures/data/inventory.json is the data the preview scene draws; if
        // the source changes, regenerate it: opentabula-emu fetch
        // layouts/sources/inventory.lua --http https://inventory.example.com/stock.json=
        // tests/fixtures/stock.json --data tests/fixtures/data/inventory.json
        let dir = std::env::temp_dir().join(format!("ot-sample-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("inventory.json");
        let _ = std::fs::remove_file(&data);
        let stock = "https://inventory.example.com/stock.json=ROOT/tests/fixtures/stock.json";
        assert!(fetch(&options(&["--http", stock, "--data", data.to_str().unwrap()])).unwrap());
        let made = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/data/inventory.json");
        let kept = from_json(&std::fs::read_to_string(sample).unwrap()).unwrap();
        assert_eq!(made, kept, "tests/fixtures/data/inventory.json is out of date");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_scene_refreshes_all_its_sources() {
        let dir = std::env::temp_dir().join(format!("ot-scene-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let stock = format!("https://inventory.example.com/stock.json={root}/tests/fixtures/stock.json");
        let scene = format!("{root}/layouts/preview/inventory.json");
        let args = |extra: &[&str]| -> Options {
            let mut a: Vec<String> = vec![scene.clone(), "--http".into(), stock.clone()];
            a.extend(extra.iter().map(|s| s.to_string()));
            super::super::parse_args(&a).unwrap()
        };
        // Without --data-dir nothing is written into the repository's samples.
        assert!(fetch(&args(&[])).unwrap_err().contains("--data-dir"));
        let dir_text = dir.to_str().unwrap().to_string();
        assert!(fetch(&args(&["--data-dir", &dir_text])).unwrap());
        let written = from_json(&std::fs::read_to_string(dir.join("inventory.json")).unwrap()).unwrap();
        assert_eq!(to_json(written.get("low").unwrap()), r#"["Toner","Staples"]"#);
        // The scene then draws from that directory.
        let options = args(&["--data-dir", &dir_text]);
        let text = std::fs::read_to_string(&scene).unwrap();
        let value = from_json(&text).unwrap();
        let slots = super::super::slots(&options).unwrap();
        let (frame, outcome) =
            super::super::draw_scene_value(&value, Path::new(&scene).parent().unwrap(), &options, &slots).unwrap();
        assert!(outcome.ok, "{}", outcome.error);
        assert!(frame.iter().any(|b| *b != 0xFF));
        // --set is for a single source.
        assert!(fetch(&args(&["--data-dir", &dir_text, "--set", "low_at=1"])).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_example_source_runs_on_its_fixture() {
        let dir = std::env::temp_dir().join(format!("ot-fetch-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("inventory-data.json");
        let _ = std::fs::remove_file(&data);
        let stock = "https://inventory.example.com/stock.json=ROOT/tests/fixtures/stock.json";
        let args = ["--http", stock, "--data", data.to_str().unwrap()];

        assert!(fetch(&options(&args)).unwrap());
        let first = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        assert_eq!(to_json(first.get("low").unwrap()), r#"["Toner","Staples"]"#, "{}", to_json(&first));
        assert_eq!(first.get("items").unwrap().items().len(), 4, "the broken entry is skipped");
        assert!(first.get("error").is_none());

        // With a stricter limit (a setting), fewer items are low.
        assert!(fetch(&options(&["--set", "low_at=1", "--http", stock, "--data", data.to_str().unwrap()])).unwrap());
        let strict = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        assert_eq!(to_json(strict.get("low").unwrap()), r#"["Staples"]"#);

        // The service answers 503: the earlier items stay and the error is recorded.
        let down = "https://inventory.example.com/stock.json=503:ROOT/tests/fixtures/stock.json";
        assert!(fetch(&options(&["--http", down, "--data", data.to_str().unwrap()])).unwrap());
        let after = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        assert_eq!(after.get("error").and_then(Value::as_str), Some("HTTP 503"));
        assert_eq!(after.get("items").unwrap().items().len(), 4);

        // No fixture for the URL: a failed request, recorded the same way.
        assert!(fetch(&options(&["--data", data.to_str().unwrap()])).unwrap());
        let offline = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        assert!(offline.get("error").and_then(Value::as_str).is_some_and(|e| e.contains("no --http fixture")));

        // A setting that does not fit is refused before anything runs.
        assert!(fetch(&options(&["--set", "low_at=-1"])).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------ the feed source

    const FEED_URL: &str = "https://news.example.com/feed.xml";

    /// Runs the feed source on `data_file`, answering FEED_URL with `fixture` (a path,
    /// optionally `STATUS:path`). Returns whether it ran, and the data set after.
    fn run_feed(data_file: &Path, fixture: &str, extra: &[&str]) -> Result<(bool, Value), String> {
        let http = format!("{FEED_URL}={fixture}");
        let mut args = vec!["--set", "url=https://news.example.com/feed.xml", "--http", &http, "--data"];
        let data_text = data_file.to_str().unwrap().to_string();
        args.push(&data_text);
        args.extend_from_slice(extra);
        let ran = fetch(&options_for("feed.lua", &args))?;
        Ok((ran, from_json(&std::fs::read_to_string(data_file).unwrap()).unwrap()))
    }

    fn feed_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ot-feed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn titles(data: &Value) -> Vec<String> {
        data.get("items")
            .unwrap()
            .items()
            .iter()
            .map(|i| i.get("title").and_then(Value::as_str).unwrap().into())
            .collect()
    }

    fn field(data: &Value, index: usize, name: &str) -> String {
        data.get("items").unwrap().items()[index].get(name).and_then(Value::as_str).unwrap().to_string()
    }

    #[test]
    fn the_feed_source_reads_rss_atom_and_rdf() {
        let dir = feed_dir("formats");
        let cases = [
            ("rss", "The Made-up Gazette", 4, "Council & library agree on longer opening hours", "2026-11-27"),
            ("atom", "Made-up Atom Journal", 2, "Harbour ferry timetable changes", "2026-11-27"),
            ("rdf", "Made-up RDF Weekly", 2, "Seed library opens on Main Street", "2026-11-26"),
        ];
        for (name, feed_title, count, first, date) in cases {
            let data = dir.join(format!("{name}.json"));
            let fixture = format!("ROOT/tests/fixtures/feeds/{name}.xml")
                .replace("ROOT", concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
            let (ran, got) = run_feed(&data, &fixture, &[]).unwrap();
            assert!(ran, "{name}");
            assert_eq!(got.get("title").and_then(Value::as_str), Some(feed_title), "{name}");
            assert_eq!(titles(&got).len(), count, "{name}: {:?}", titles(&got));
            assert_eq!((titles(&got)[0].as_str(), field(&got, 0, "date").as_str()), (first, date), "{name}");
            assert!(got.get("error").is_none(), "{name}");
        }
        // The details that are easy to get wrong.
        let rss = from_json(&std::fs::read_to_string(dir.join("rss.json")).unwrap()).unwrap();
        assert_eq!(
            field(&rss, 0, "summary"),
            "The library will open until 8 pm on weekdays from January, after a vote on Thursday."
        );
        assert_eq!(field(&rss, 0, "link"), "https://news.example.com/2026/11/27/opening-hours");
        assert_eq!(field(&rss, 1, "summary"), "Services run every ten minutes again \u{2014} first tram at 5:10 am.");
        assert_eq!(field(&rss, 2, "date"), "", "an item without a date has an empty one");
        assert_eq!(field(&rss, 3, "date"), "2026-11-24", "a date in GMT");
        assert_eq!(titles(&rss)[3], "Cafe wins \"best flat white\"", "CDATA, tags dropped");
        assert!(!to_json(&rss).contains("Long body"), "the full content is not kept");
        assert!(!to_json(&rss).contains("Gazette logo"), "the image's title is not the feed's");
        let atom = from_json(&std::fs::read_to_string(dir.join("atom.json")).unwrap()).unwrap();
        assert_eq!(field(&atom, 0, "link"), "https://atom.example.org/2026/ferry", "the alternate link, not rel=self");
        assert_eq!(field(&atom, 1, "summary"), "Only content, no summary: the first words are used.");
        assert_eq!(field(&atom, 1, "date"), "2026-11-25");
        let rdf = from_json(&std::fs::read_to_string(dir.join("rdf.json")).unwrap()).unwrap();
        assert_eq!(field(&rdf, 1, "date"), "2026-11-20", "a date with no time");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_feed_source_keeps_old_items_when_things_go_wrong() {
        let dir = feed_dir("failures");
        let data = dir.join("news.json");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let rss = format!("{root}/tests/fixtures/feeds/rss.xml");
        run_feed(&data, &rss, &[]).unwrap();
        let good = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        let reason = |got: &Value| got.get("error").and_then(Value::as_str).unwrap_or("").to_string();

        // The service answers 500.
        let (_, got) = run_feed(&data, &format!("500:{rss}"), &[]).unwrap();
        assert_eq!(reason(&got), "HTTP 500");
        assert_eq!(got.get("items"), good.get("items"), "the items stay");
        // It answers with a web page.
        let page = dir.join("page.html");
        std::fs::write(&page, "<html><body><p>Sign in</p></body></html>").unwrap();
        let (_, got) = run_feed(&data, page.to_str().unwrap(), &[]).unwrap();
        assert!(reason(&got).starts_with("not a feed: "), "{}", reason(&got));
        assert_eq!(got.get("items"), good.get("items"));
        // A feed cut off half way.
        let cut = dir.join("cut.xml");
        let text = std::fs::read_to_string(&rss).unwrap();
        std::fs::write(&cut, &text[..text.len() / 2]).unwrap();
        let (_, got) = run_feed(&data, cut.to_str().unwrap(), &[]).unwrap();
        assert!(
            reason(&got).starts_with("not a feed: ")
                && (reason(&got).contains("ends with tags open") || reason(&got).contains("unterminated")),
            "{}",
            reason(&got)
        );
        assert_eq!(got.get("items"), good.get("items"));
        // A hostile one: a DTD that tries to read a file and to blow up. Refused, nothing leaks.
        let (_, got) = run_feed(&data, &format!("{root}/tests/fixtures/feeds/evil.xml"), &[]).unwrap();
        assert!(reason(&got).contains("DTDs are not allowed"), "{}", reason(&got));
        assert_eq!(got.get("items"), good.get("items"));
        assert!(!to_json(&got).contains("root:"));
        // No fixture at all: a failed request, recorded.
        let (_, got) = run_feed(&data, "/no/such/file.xml", &[]).unwrap();
        assert!(reason(&got).contains("No such file") || reason(&got).contains("no such file"), "{}", reason(&got));
        // And a good answer clears the error.
        let (_, got) = run_feed(&data, &rss, &[]).unwrap();
        assert!(got.get("error").is_none());
        assert_eq!(got.get("items"), good.get("items"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_feed_source_uses_its_settings() {
        let dir = feed_dir("settings");
        let data = dir.join("news.json");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let rss = format!("{root}/tests/fixtures/feeds/rss.xml");
        let (_, got) = run_feed(&data, &rss, &["--set", "count=2"]).unwrap();
        assert_eq!(titles(&got).len(), 2);
        // No address yet: nothing is fetched, and it says so.
        let empty = dir.join("empty.json");
        let args = ["--http", &format!("{FEED_URL}={rss}"), "--data", empty.to_str().unwrap()];
        assert!(fetch(&options_for("feed.lua", &args)).unwrap());
        let got = from_json(&std::fs::read_to_string(&empty).unwrap()).unwrap();
        assert_eq!(got.get("error").and_then(Value::as_str), Some("no feed address set"));
        // The source may contact only the host of its address: another address is refused
        // at the setting, and a script cannot reach a host it was not given.
        for bad in [
            "url=http://news.example.com/feed.xml",
            "url=https://127.0.0.1/feed.xml",
            "url=https://news.example.com:8443/f",
            "count=0",
        ] {
            assert!(fetch(&options_for("feed.lua", &["--set", bad])).is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_news_sample_data_set_is_what_the_feed_source_makes() {
        // tests/fixtures/data/news.json is what the news preview scene draws; regenerate it with
        // opentabula-emu fetch layouts/sources/feed.lua --set url=https://news.example.com/feed.xml
        // --http https://news.example.com/feed.xml=tests/fixtures/feeds/rss.xml --data tests/fixtures/data/news.json
        let dir = feed_dir("sample");
        let data = dir.join("news.json");
        let rss = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/feeds/rss.xml");
        let (_, made) = run_feed(&data, rss, &[]).unwrap();
        let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/data/news.json");
        let kept = from_json(&std::fs::read_to_string(sample).unwrap()).unwrap();
        assert_eq!(made, kept, "tests/fixtures/data/news.json is out of date");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
