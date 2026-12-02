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
    let mut hosts = manifest_beside(path)?.map(|m| m.hosts).unwrap_or_default();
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

    fn options(extra: &[&str]) -> Options {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut args: Vec<String> = vec![format!("{root}/layouts/sources/inventory.lua")];
        args.extend(extra.iter().map(|s| s.replace("ROOT", root)));
        super::super::parse_args(&args).unwrap()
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
}
