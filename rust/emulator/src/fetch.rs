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

/// The network, as files: `--http URL=FILE` answers a GET for URL with 200 and the file's
/// contents (`URL=STATUS:FILE` for another status), and any other URL fails. `--etag
/// URL=VALUE` makes a URL behave like a server that tags its answers: it sends `ETag:
/// "VALUE"`, and answers a request whose `If-None-Match` is that tag with 304 and no body
/// (the file is not even read). `--bearer URL=TOKEN` makes a URL answer 401 (and read no
/// file) unless the request carries `Authorization: Bearer TOKEN`.
pub struct Fixtures {
    entries: Vec<(String, u16, PathBuf)>,
    etags: Vec<(String, String)>,
    bearers: Vec<(String, String)>,
    /// How many requests were answered with 304.
    pub not_modified: std::cell::Cell<u32>,
}

impl Fixtures {
    pub fn from_options(options: &Options) -> Result<Fixtures, String> {
        let entries = options.http.iter().map(|f| parse_fixture(f)).collect::<Result<_, _>>()?;
        let mut etags = Vec::new();
        for text in &options.etag {
            let (url, value) = text
                .rsplit_once('=')
                .filter(|(u, v)| !u.is_empty() && !v.is_empty())
                .ok_or("--etag needs URL=VALUE")?;
            etags.push((url.to_string(), value.to_string()));
        }
        let mut bearers = Vec::new();
        for text in &options.bearer {
            let (url, token) = text
                .rsplit_once('=')
                .filter(|(u, t)| !u.is_empty() && !t.is_empty())
                .ok_or("--bearer needs URL=TOKEN")?;
            bearers.push((url.to_string(), token.to_string()));
        }
        Ok(Fixtures { entries, etags, bearers, not_modified: std::cell::Cell::new(0) })
    }

    pub fn answer(&self, url: &str, request_headers: &[(String, String)]) -> Result<HttpReply, String> {
        let (_, status, file) = self
            .entries
            .iter()
            .find(|(u, _, _)| u == url)
            .ok_or_else(|| "no --http fixture for that URL (the emulator does not use the network)".to_string())?;
        if let Some((_, token)) = self.bearers.iter().find(|(u, _)| u == url) {
            let want = format!("Bearer {token}");
            let sent = request_headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("authorization") && *v == want);
            if !sent {
                return Ok(HttpReply { status: 401, body: Vec::new(), headers: Vec::new() });
            }
        }
        let tag = self.etags.iter().find(|(u, _)| u == url).map(|(_, v)| format!("\"{v}\""));
        let mut headers = Vec::new();
        if let Some(tag) = &tag {
            headers.push(("ETag".to_string(), tag.clone()));
            let asked = request_headers.iter().any(|(n, v)| n.eq_ignore_ascii_case("if-none-match") && v == tag);
            if asked && *status == 200 {
                self.not_modified.set(self.not_modified.get() + 1);
                return Ok(HttpReply { status: 304, body: Vec::new(), headers });
            }
        }
        let body = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(HttpReply { status: *status, body, headers })
    }
}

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
        hosts.extend(manifest.open_hosts(settings));
        hosts.extend(manifest.site_hosts(settings));
    }
    hosts.extend(options.allow.iter().map(|h| h.to_ascii_lowercase()));
    let fixtures = Fixtures::from_options(options)?;
    let answer = |url: &str, headers: &[(String, String)]| fixtures.answer(url, headers);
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
    if let Some((key, _)) = options.secret.iter().find(|(k, _)| !k.contains('.')) {
        return Err(format!("--secret {key}=...: for a scene, name the source: ID.KEY=VALUE"));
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
        let manifest = manifest_beside(&script)?;
        if manifest.as_ref().is_some_and(|m| !m.fetch) {
            println!("{}: serves pages, has no fetch", source.id);
            continue;
        }
        let settings = match manifest {
            Some(manifest) => {
                // `--secret ID.KEY=VALUE` stands for what the device keeps from its access point.
                let mut secrets = Value::map();
                for (key, text) in &options.secret {
                    if let Some(own) = key.strip_prefix(&format!("{}.", source.id)) {
                        secrets.set(own, text.as_str());
                    }
                }
                let (lat, lon, place) = opentabula_script::manifest::Manifest::SAMPLE_LOCATION;
                manifest.with_location(manifest.resolve_with_secrets(&source.settings, &secrets), lat, lon, place)
            }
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

    fn options_for_scene(scene: &Path, extra: &[&str]) -> Options {
        let mut args: Vec<String> = vec![scene.display().to_string()];
        args.extend(extra.iter().map(|s| s.to_string()));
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
    fn the_forecast_sample_data_is_what_the_source_makes() {
        // tests/fixtures/data/forecast.json is what layouts/sources/open-meteo.lua makes from
        // tests/fixtures/open-meteo.json; regenerate it with opentabula-emu fetch
        // layouts/preview/forecast.json --http URL=tests/fixtures/open-meteo.json --data-dir DIR
        let dir = std::env::temp_dir().join(format!("ot-forecast-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let scene = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/preview/forecast.json");
        let url = "https://api.open-meteo.com/v1/forecast?latitude=-37.81&longitude=144.96\
                   &current=temperature_2m,weather_code&hourly=temperature_2m\
                   &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max\
                   &timezone=auto&forecast_days=7=ROOT/tests/fixtures/open-meteo.json";
        assert!(fetch(&options(&[scene, "--http", url, "--data-dir", dir.to_str().unwrap()])).unwrap());
        let made = from_json(&std::fs::read_to_string(dir.join("forecast.json")).unwrap()).unwrap();
        let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/data/forecast.json");
        let kept = from_json(&std::fs::read_to_string(sample).unwrap()).unwrap();
        assert_eq!(made, kept, "tests/fixtures/data/forecast.json is out of date");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The three sources of layouts/preview/victoria.json on their made-up answers.
    #[test]
    fn the_victoria_samples_are_what_the_sources_make() {
        // To regenerate tests/fixtures/data/{fire,air,bins}.json: OT_WRITE_SAMPLES=1 cargo test victoria
        let samples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/data");
        let temp = std::env::temp_dir().join(format!("ot-victoria-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let write = std::env::var_os("OT_WRITE_SAMPLES").is_some();
        let dir = if write { Path::new(samples).to_path_buf() } else { temp.clone() };
        let scene = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/preview/victoria.json");
        let air = "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=-37.81&longitude=144.96\
                   &current=us_aqi,european_aqi,pm2_5,pm10&hourly=us_aqi,european_aqi&timezone=auto&forecast_days=5\
                   =ROOT/tests/fixtures/air-quality.json";
        // The address is escaped, and four weeks are asked for.
        let bins = "https://bindays.au/v1/collections?address=1%20Example%20Street%2C%20Sampleton%20VIC&to=2026-12-25\
                    =ROOT/tests/fixtures/bin-days.json";
        let fire =
            "https://www.cfa.vic.gov.au/cfa/rssfeed/central-firedistrict_rss.xml=ROOT/tests/fixtures/cfa-fire.xml";
        let secret = "bins.address=1 Example Street, Sampleton VIC";
        let args = [
            scene,
            "--secret",
            secret,
            "--http",
            air,
            "--http",
            bins,
            "--http",
            fire,
            "--data-dir",
            dir.to_str().unwrap(),
        ];
        assert!(fetch(&options(&args)).unwrap());
        for name in ["fire", "air", "bins"] {
            let made = std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap();
            let kept = std::fs::read_to_string(Path::new(samples).join(format!("{name}.json"))).unwrap();
            assert_eq!(from_json(&made).unwrap(), from_json(&kept).unwrap(), "{name}.json is out of date");
            assert!(!made.contains("Example Street") && !made.contains("error"), "{made}");
        }
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// Runs Lua as a layout, with layouts/lib, at a local time; its `assert`s are the test.
    fn runs(name: &str, time: &str, body: &str) {
        let path = std::env::temp_dir().join(format!("ot-lib-{name}-{}.lua", std::process::id()));
        std::fs::write(&path, format!("function render(ctx)\n{body}\nend\n")).unwrap();
        let lib = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/lib");
        let options = options(&[path.to_str().unwrap(), "--time", time, "--lib", lib]);
        let (_, outcome) = super::super::draw(&options, &Value::map()).unwrap();
        assert!(outcome.ok, "{name}: {}", outcome.error);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn notices_say_what_matters_most() {
        let setup = r#"
            local notices = require("notices")
            local bins = { days = { { date = "2026-11-28", bins = { "Rubbish" } }, { date = "2026-11-29", bins = { "Mixed recycling", "FOGO" } } } }
            local fire = { checked = "2026-11-28 08:00", days = { { date = "2026-11-28", rating = "HIGH", ban = false },
              { date = "2026-11-29", rating = "EXTREME", ban = true } } }
            local hours = {}
            for i = 1, 48 do hours[i] = 40 end
            local air = { date = "2026-11-28", hours = { us_aqi = hours, european_aqi = hours } }
            local function words(list)
              local out = {}
              for _, n in ipairs(list) do out[#out + 1] = n.kind .. ":" .. n.words end
              return table.concat(out, ", ")
            end
            local function same(a, b) if a ~= b then error("got " .. tostring(a) .. ", not " .. tostring(b)) end end
        "#;
        let run = |name: &str, time: &str, body: &str| runs(name, time, &format!("{setup}{body}"));
        run(
            "days",
            "2026-11-28T09:00",
            r#"
            local found = notices.read(ctx, { bins = bins, fire = fire, air = air })
            same(words(found.on("2026-11-28")), "fire:Fire: high, general:Rubbish")
            same(words(found.on("2026-11-29")), "fire:Total fire ban, recycling:Mixed recycling, garden:FOGO")
            same(words(found.on("2026-11-30")), "")
            local alert, others = found.alert()
            same(alert, "Fire ban tomorrow") same(others, 1)
            -- Harmful air earlier today is over; later today it counts, and comes second to a ban.
            hours[5] = 200
            same(select(2, notices.read(ctx, { fire = fire, air = air }).alert()), 0)
            hours[21] = 160
            same(words(notices.read(ctx, { air = air }).on("2026-11-28")), "air:Air: harmful")
            same(notices.read(ctx, { air = air, bins = bins }).alert(), "Harmful air today")
            hours[21] = 101
            same(notices.read(ctx, { air = air, bins = bins }).alert(), "Bins today")
            same(notices.air_now(air, "US"), "good") same(notices.air_now(air, "European"), "fair")
            same(notices.air_now(nil, "US"), nil)
            -- A day's number is its worst; none for a day the forecast only begins.
            same(notices.read(ctx, { air = air }).air("2026-11-28"), 101) same(notices.read(ctx, {}).air("2026-11-28"), nil)
            hours[49] = 20
            same(notices.read(ctx, { air = air }).air("2026-11-30"), nil)
            hours[49] = nil
            -- Not known is never shown as no ban, nor an old check as a new one.
            fire.days[1].ban = nil
            same(words(notices.read(ctx, { fire = fire }).on("2026-11-28")), "fire:Fire: high, fire:Fire ban unknown")
            fire.days[1] = { date = "2026-11-28", rating = "MODERATE", ban = false }
            same(words(notices.read(ctx, { fire = fire }).on("2026-11-28")), "")
            same(words(notices.read(ctx, { fire = { district = "Not set" } }).on("2026-11-28")), "")
            fire.checked = "2026-11-27 20:00"
            same(words(notices.read(ctx, { fire = fire }).on("2026-11-28")), "fire:Fire ban unknown")
            same(words(notices.read(ctx, { fire = {} }).on("2026-11-28")), "fire:Fire ban unknown")
            same(words(notices.read(ctx, { bins = { error = "HTTP 500" } }).on("2026-11-28")), "general:No bin days")
            same(words(notices.read(ctx, { bins = { error = "set the dates" } }).on("2026-11-28")), "")
            -- A shorter name for a narrow column; none for what is not the usual bins.
            local named = { ["Household waste"] = "Rubbish", ["Food and garden waste"] = "Food and garden", ["Recycling bin"] = "Recycling",
              ["Hard waste"] = false, ["Bulk garden waste"] = false, ["Christmas trees"] = false }
            for name, short in pairs(named) do
              same(notices.read(ctx, { bins = { days = { { date = "2026-11-28", bins = { name } } } } }).on("2026-11-28")[1].short or false, short)
            end
            same(notices.read(ctx, { bins = {}, air = {}, fire = {} }).alert(), nil)"#,
        );
        run(
            "noon",
            "2026-11-28T12:00",
            r#"
            same(notices.read(ctx, { bins = bins }).alert(), "Bins out tonight")
            bins.days[2] = nil
            same(notices.read(ctx, { bins = bins }).alert(), nil)"#,
        );
        run(
            "clockless",
            "none",
            r#"
            local found = notices.read(ctx, { bins = bins, fire = fire, air = air })
            same(#found.on("2026-11-28"), 0) same(found.alert(), nil) same(notices.air_now(air, "US"), nil)"#,
        );
    }

    #[test]
    fn typed_in_bin_days_take_their_turns() {
        let dir = std::env::temp_dir().join(format!("ot-weeks-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("bins.json");
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/sources/bin-days.lua");
        let made = |set: &[&str]| -> Value {
            let _ = std::fs::remove_file(&data);
            let mut args = vec![source, "--set", "mode=Type them in", "--time", "2026-11-28T09:00", "--data", data.to_str().unwrap()];
            set.iter().for_each(|s| args.extend(["--set", s]));
            fetch(&options(&args)).unwrap();
            from_json(&std::fs::read_to_string(&data).unwrap()).unwrap()
        };
        let days = made(&["day=Tuesday", "date_a=2026-12-03", "fourth=Glass", "date_fourth=2026-12-08"]);
        assert_eq!(
            to_json(days.get("days").unwrap()),
            r#"[{"bins":["Rubbish","Recycling"],"date":"2026-12-01"},{"bins":["Rubbish","Garden","Glass"],"date":"2026-12-08"},{"bins":["Rubbish","Recycling"],"date":"2026-12-15"},{"bins":["Rubbish","Garden"],"date":"2026-12-22"},{"bins":["Rubbish","Recycling"],"date":"2026-12-29"}]"#
        );
        assert!(days.get("error").is_none());
        let undated = made(&["day=Tuesday"]);
        assert_eq!(undated.get("error").and_then(Value::as_str), Some("set the dates"));
        assert_eq!(undated.get("days").unwrap().items().len(), 5);
        assert_eq!(made(&[]).get("error").and_then(Value::as_str), Some("set the collection day"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bin_days_address_says_what_it_was_taken_for() {
        let dir = std::env::temp_dir().join(format!("ot-address-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/../../layouts/sources/bin-days.lua");
        // The source's own `_` values, with one address after another in the same data set.
        let looked = |address: &str, status: &str, answer: &str| -> Value {
            let (file, data) = (dir.join("answer.json"), dir.join("data.json"));
            std::fs::write(&file, answer).unwrap();
            let url = format!(
                "https://bindays.au/v1/collections?address={}&to=2026-12-25",
                address.replace(' ', "%20").replace('/', "%2F")
            );
            let (http, set) = (format!("{url}={status}{}", file.display()), format!("address={address}"));
            let args = [source, "--set", "mode=Look up my address", "--secret", &set, "--time", "2026-11-28T09:00", "--http", &http, "--data", data.to_str().unwrap()];
            let _ = fetch(&options(&args));
            from_json(&std::fs::read_to_string(&data).unwrap()).unwrap()
        };
        let found = r#"{"address":{"matched":"35 PEEL STREET, SAMPLETON 3999"},"council":{"name":"Sampleton City Council"},"days":[],
            "next":{"date":"2026-12-01","bins":[{"name":"Rubbish"},{"name":"Recycling"}]}}"#;
        let check = |set: &Value| set.get("_check").and_then(Value::as_str).unwrap_or("").to_string();
        let good = "Recognised: 35 PEEL STREET, SAMPLETON 3999 (Sampleton City Council). Next: Tuesday 2026-12-01, Rubbish and Recycling.";
        assert_eq!(check(&looked("201/35 Peel St Sampleton 3999", "", found)), good);
        // A place alone, or another number, is found too: the postcode does not count.
        for other in ["Sampleton 3999", "36 Peel St Sampleton 3999"] {
            assert!(check(&looked(other, "", found)).starts_with("Is this yours? 35 PEEL STREET"), "{other}");
        }
        let missing = r#"{"error":{"code":"ADDRESS_NOT_FOUND","suggestions":["1 Peel Street",5,"2 Peel Street"]}}"#;
        let set = looked("9 Peel St", "404:", missing);
        assert_eq!((set.get("error").and_then(Value::as_str), check(&set)), (Some("address not found"), String::new()));
        assert_eq!(to_json(set.get("_near").unwrap()), r#"["1 Peel Street","2 Peel Street"]"#);
        assert!(looked("35 Peel St", "", found).get("_near").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fire_ban_counts_only_in_the_districts_named() {
        let dir = std::env::temp_dir().join(format!("ot-fire-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let text = std::fs::read_to_string(format!("{root}/tests/fixtures/cfa-fire.xml")).unwrap();
        // The bans of the five days, "?" where the feed is not understood.
        let bans = |district: &str, feed: &str| -> String {
            let (file, data) = (dir.join("feed.xml"), dir.join("data.json"));
            std::fs::write(&file, feed).unwrap();
            let _ = std::fs::remove_file(&data);
            let name = district.to_lowercase().replace(' ', "");
            let http = format!("https://www.cfa.vic.gov.au/cfa/rssfeed/{name}-firedistrict_rss.xml={}", file.display());
            let set = format!("district={district}");
            let source = format!("{root}/layouts/sources/cfa-fire.lua");
            let args = [source.as_str(), "--set", &set, "--http", &http, "--data", data.to_str().unwrap()];
            assert!(fetch(&options(&args)).unwrap());
            let made = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
            let ban = |day: &Value| match day.get("ban") {
                Some(Value::Bool(true)) => 'Y',
                Some(Value::Bool(false)) => 'n',
                _ => '?',
            };
            made.get("days").unwrap().items().iter().map(ban).collect()
        };
        assert_eq!(bans("Central", &text), "nYnnn");
        // Its feed speaks of the ban too, but it is not one of the districts.
        let other = std::fs::read_to_string(format!("{root}/tests/fixtures/cfa-fire-other.xml")).unwrap();
        assert_eq!(bans("East Gippsland", &other), "nnnnn");
        // "North Central" is not "Central"; the picture without a ban agrees.
        let north = text.replace(", Central (includes Melbourne and Geelong)", "").replace("extreme_tfb", "extreme");
        assert_eq!(bans("Central", &north), "nnnnn");
        // The words and the picture differ, or the words are new: not known, never "no ban".
        assert_eq!(bans("Central", &text.replace("extreme_tfb", "extreme")), "n?nnn");
        assert_eq!(bans("Central", &text.replace("has been declared a day of", "will be a day of")), "n?nnn");
        let whole = "in the whole State of Victoria";
        let from = text.find("in the Mallee").unwrap();
        let to = from + text[from..].find("of Victoria").unwrap() + "of Victoria".len();
        assert_eq!(bans("Central", &format!("{}{whole}{}", &text[..from], &text[to..])), "nYnnn");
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
    fn the_feed_source_reads_a_json_feed() {
        let dir = feed_dir("jsonfeed");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let data = dir.join("json.json");
        let (ran, got) = run_feed(&data, &format!("{root}/tests/fixtures/feeds/jsonfeed.json"), &[]).unwrap();
        assert!(ran && got.get("error").is_none());
        assert_eq!(got.get("title").and_then(Value::as_str), Some("The Made-up JSON Courier"));
        assert_eq!(
            titles(&got),
            [
                "Footbridge reopens after repairs",
                "The night market moves to Thursdays & Saturdays.",
                "A short post with no title and no link, only text.",
            ],
            "items with nothing to show, of the wrong type, or with wrong-typed fields are left out"
        );
        assert_eq!(field(&got, 0, "date"), "2026-11-27");
        assert_eq!(field(&got, 0, "link"), "https://json.example.com/2026/11/27/bridge");
        assert_eq!(field(&got, 0, "summary"), "The footbridge by the old mill is open again.");
        assert_eq!(field(&got, 1, "date"), "2026-11-26");
        assert_eq!(field(&got, 2, "date"), "2026-11-25", "date_modified when there is no date_published");
        assert_eq!(field(&got, 2, "link"), "");
        assert!(!to_json(&got).contains("Long body"), "the full content is not kept");
        // The limit, and what is not a feed.
        let (_, got) =
            run_feed(&data, &format!("{root}/tests/fixtures/feeds/jsonfeed.json"), &["--set", "count=1"]).unwrap();
        assert_eq!(titles(&got).len(), 1);
        for (name, text) in [
            ("array", "[1,2]"),
            ("no items", "{\"title\":5}"),
            ("cut", "{\"items\":[{\"title\":\"a\""),
            ("empty", "{}"),
        ] {
            let file = dir.join(format!("{name}.json"));
            std::fs::write(&file, text).unwrap();
            let (_, got) = run_feed(&data, file.to_str().unwrap(), &[]).unwrap();
            let why = got.get("error").and_then(Value::as_str).unwrap_or("");
            assert!(why.starts_with("not a feed: "), "{name}: {why}");
            assert_eq!(titles(&got).len(), 1, "{name}: the earlier items stay");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ntfy_source_keeps_messages_newest_first() {
        let dir = feed_dir("ntfy");
        let data = dir.join("ntfy.json");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let http = format!("https://ntfy.example.com/house/json?poll=1&since=12h={root}/tests/fixtures/ntfy.ndjson");
        let data_text = data.to_str().unwrap().to_string();
        let run = |extra: &[&str]| {
            let mut args = vec!["--set", "url=https://ntfy.example.com/house/", "--http", &http, "--data", &data_text];
            args.extend_from_slice(extra);
            assert!(fetch(&options_for("ntfy.lua", &args)).unwrap());
            from_json(&std::fs::read_to_string(&data).unwrap()).unwrap()
        };
        let got = run(&[]);
        assert_eq!(
            titles(&got),
            ["Front door left open for 10 minutes, please check.", "Washing done", "Older one, first in the file"],
            "newest first; open and keepalive events, a line that is not JSON and a message that is not text are skipped"
        );
        assert_eq!(field(&got, 1, "summary"), "The washing machine has finished.", "a title and its text");
        assert_eq!(field(&got, 0, "summary"), "", "no title: the text is the title only");
        assert_eq!(field(&got, 0, "link"), "");
        assert_eq!(field(&got, 0, "date").len(), 10);
        assert!(got.get("error").is_none());
        assert_eq!(titles(&run(&["--set", "count=1"])).len(), 1);
        // A page that is not ntfy keeps the old items, and says so.
        let page = dir.join("page.html");
        std::fs::write(&page, "<html>Sign in</html>").unwrap();
        let http_page = format!("https://ntfy.example.com/house/json?poll=1&since=12h={}", page.display());
        let args = ["--set", "url=https://ntfy.example.com/house", "--http", &http_page, "--data", &data_text];
        assert!(fetch(&options_for("ntfy.lua", &args)).unwrap());
        let got = from_json(&std::fs::read_to_string(&data).unwrap()).unwrap();
        assert_eq!(got.get("error").and_then(Value::as_str), Some("not an ntfy topic"));
        assert_eq!(titles(&got).len(), 1, "the earlier items stay");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_home_assistant_source_sends_the_token_and_keeps_it_out_of_the_data() {
        let dir = feed_dir("ha");
        let data = dir.join("home.json");
        let data_text = data.to_str().unwrap().to_string();
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let base = "https://ha.example.com/api/states/";
        let fx = |name: &str| format!("{root}/tests/fixtures/homeassistant/{name}.json");
        let temp = format!("{base}sensor.living_room_temperature={}", fx("temperature"));
        let door = format!("{base}binary_sensor.front_door={}", fx("door"));
        let power = format!("{base}sensor.house_power={}", fx("power"));
        let wants_token = |id: &str| format!("{base}{id}=sesame-token-9c1");
        let (b1, b2, b3) = (
            wants_token("sensor.living_room_temperature"),
            wants_token("binary_sensor.front_door"),
            wants_token("sensor.house_power"),
        );
        let ids = [
            "entity1=sensor.living_room_temperature",
            "entity2= binary_sensor.front_door ",
            "entity3=sensor.house_power",
        ];
        let run = |token: &str, extra: &[&str]| {
            let mut args = vec!["--time", "2026-11-28T10:40", "--set", "url=https://ha.example.com/"];
            for id in &ids {
                args.extend_from_slice(&["--set", id]);
            }
            let secret = format!("token={token}");
            if !token.is_empty() {
                args.extend_from_slice(&["--secret", &secret]);
            }
            args.extend_from_slice(&["--bearer", &b1, "--bearer", &b2, "--bearer", &b3]);
            args.extend_from_slice(&["--http", &temp, "--http", &door, "--http", &power, "--data", &data_text]);
            args.extend_from_slice(extra);
            assert!(fetch(&options_for("homeassistant.lua", &args)).unwrap());
            from_json(&std::fs::read_to_string(&data).unwrap()).unwrap()
        };
        let good = run("sesame-token-9c1", &[]);
        assert_eq!(field(&good, 0, "name"), "Living room");
        assert_eq!(field(&good, 0, "value"), "21.5");
        assert_eq!(field(&good, 0, "unit"), "\u{b0}C");
        assert_eq!(field(&good, 1, "name"), "Front door");
        assert_eq!(field(&good, 1, "value"), "off");
        assert_eq!(field(&good, 2, "value"), "n/a", "unavailable");
        assert_eq!(good.get("stale"), Some(&Value::Bool(false)));
        assert!(!to_json(&good).contains("sesame"), "the token is not in the data set");
        // A wrong token is refused by the server: the earlier items stay, marked old, and say why.
        let bad = run("wrong-token", &[]);
        assert_eq!(bad.get("error").and_then(Value::as_str), Some("the token was refused"));
        assert_eq!(bad.get("stale"), Some(&Value::Bool(true)));
        assert_eq!(bad.get("items"), good.get("items"));
        assert!(!to_json(&bad).contains("wrong-token") && !to_json(&bad).contains("sesame"));
        assert!(run("sesame-token-9c1", &[]).get("error").is_none());
        // Nothing set, or not usable: a plain message, no request.
        let empty = dir.join("empty.json");
        let args = ["--time", "2026-11-28T10:40", "--data", empty.to_str().unwrap()];
        for (extra, why) in [
            (vec![], "set the Home Assistant address"),
            (vec!["--set", "url=https://ha.example.com"], "set the access token"),
            (vec!["--set", "url=https://ha.example.com", "--secret", "token=abc"], "no entities set"),
            (
                vec!["--set", "url=https://ha.example.com", "--secret", "token=abc", "--set", "entity1=Not An Id"],
                "not an entity: Not An Id",
            ),
        ] {
            let mut all = args.to_vec();
            all.extend(extra);
            assert!(fetch(&options_for("homeassistant.lua", &all)).unwrap());
            let got = from_json(&std::fs::read_to_string(&empty).unwrap()).unwrap();
            assert_eq!(got.get("error").and_then(Value::as_str), Some(why));
            let _ = std::fs::remove_file(&empty);
        }
        // A token cannot come from a scene or --set, as for an address.
        let err = fetch(&options_for("homeassistant.lua", &["--set", "token=abc"])).unwrap_err();
        assert!(err.contains("secret") && err.contains("access point"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ics_source_keeps_the_calendar_and_its_address_private() {
        let dir = feed_dir("ics");
        let data = dir.join("work.json");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let url = "https://calendar.example.com/secret-token-7f3a/home.ics";
        let data_text = data.to_str().unwrap().to_string();
        let run = |fixture: &str, extra: &[&str]| {
            let http = format!("{url}={fixture}");
            let mut args =
                vec!["--time", "2026-11-28T10:40", "--secret", "url=", "--http", &http, "--data", &data_text];
            let set = format!("url={url}");
            args[3] = &set;
            args.extend_from_slice(extra);
            assert!(fetch(&options_for("ics.lua", &args)).unwrap());
            from_json(&std::fs::read_to_string(&data).unwrap()).unwrap()
        };
        let good = run(&format!("{root}/tests/fixtures/calendar.ics"), &[]);
        assert_eq!(good.get("today").and_then(Value::as_str), Some("2026-11-28"));
        assert_eq!(good.get("events").unwrap().items().len(), 9);
        assert_eq!(good.get("stale"), Some(&Value::Bool(false)));
        assert!(good.get("error").is_none());
        assert!(!to_json(&good).contains("secret-token"), "the address is not in the data set");
        // Fewer days ahead keeps fewer events.
        assert!(
            run(&format!("{root}/tests/fixtures/calendar.ics"), &["--set", "days=2"])
                .get("events")
                .unwrap()
                .items()
                .len()
                < 9
        );
        let good = run(&format!("{root}/tests/fixtures/calendar.ics"), &[]);
        // The service fails, or answers with a page: the earlier events stay, marked old.
        let page = dir.join("page.html");
        std::fs::write(&page, "<html>Sign in</html>").unwrap();
        for (what, fixture, why) in [
            ("500", format!("500:{root}/tests/fixtures/calendar.ics"), "HTTP 500"),
            ("page", page.display().to_string(), "not a calendar: not one whole calendar"),
        ] {
            let got = run(&fixture, &[]);
            assert_eq!(got.get("error").and_then(Value::as_str), Some(why), "{what}");
            assert_eq!(got.get("stale"), Some(&Value::Bool(true)), "{what}");
            assert_eq!(got.get("events"), good.get("events"), "{what}: the events stay");
            assert!(!to_json(&got).contains("secret-token"), "{what}: not in an error either");
        }
        // And a good answer clears both.
        let again = run(&format!("{root}/tests/fixtures/calendar.ics"), &[]);
        assert!(again.get("error").is_none() && again.get("stale") == Some(&Value::Bool(false)));
        // --set refuses a secret, as a scene file does; the device's own copy comes by --secret.
        let args = ["--set", "url=https://calendar.example.com/x.ics"];
        let err = fetch(&options_for("ics.lua", &args)).unwrap_err();
        assert!(err.contains("secret") && err.contains("access point"), "{err}");
        // In a scene: the file may not carry it; --secret ID.KEY=VALUE stands for the device's copy.
        // A scene names its sources as ../sources/NAME.lua: copy the source beside a scene file.
        std::fs::create_dir_all(dir.join("preview")).unwrap();
        std::fs::create_dir_all(dir.join("sources")).unwrap();
        for ext in ["lua", "json"] {
            std::fs::copy(format!("{root}/layouts/sources/ics.{ext}"), dir.join(format!("sources/ics.{ext}"))).unwrap();
        }
        let scene = dir.join("preview/scene.json");
        let make = |settings: &str| {
            std::fs::write(
                &scene,
                format!(r#"{{"sources":[{{"id":"work","script":"../sources/ics.lua"{settings}}}],"widgets":[]}}"#),
            )
            .unwrap();
        };
        let data_dir = dir.join("sets");
        let dd = data_dir.to_str().unwrap();
        make(r#","settings":{"url":"https://calendar.example.com/x.ics"}"#);
        assert!(fetch(&options_for_scene(&scene, &["--data-dir", dd])).is_err(), "a scene file cannot hold it");
        make("");
        let http = format!("{url}={root}/tests/fixtures/calendar.ics");
        let secret = format!("work.url={url}");
        let args = ["--time", "2026-11-28T10:40", "--data-dir", dd, "--secret", &secret, "--http", &http];
        assert!(fetch(&options_for_scene(&scene, &args)).unwrap());
        let got = from_json(&std::fs::read_to_string(data_dir.join("work.json")).unwrap()).unwrap();
        assert_eq!(got.get("events").unwrap().items().len(), 9);
        assert!(
            fetch(&options_for_scene(&scene, &["--data-dir", dd, "--secret", "url=https://a.example.com/x"])).is_err()
        );
        // No address set.
        let empty = dir.join("empty.json");
        let args = ["--time", "2026-11-28T10:40", "--data", empty.to_str().unwrap()];
        assert!(fetch(&options_for("ics.lua", &args)).unwrap());
        let got = from_json(&std::fs::read_to_string(&empty).unwrap()).unwrap();
        assert_eq!(got.get("error").and_then(Value::as_str), Some("set the calendar address"));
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
        assert_eq!(got.get("error").and_then(Value::as_str), Some("set the feed address"));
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

    #[test]
    fn the_feed_source_asks_only_for_what_changed() {
        let dir = feed_dir("etag");
        let data = dir.join("news.json");
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let rss = format!("{root}/tests/fixtures/feeds/rss.xml");
        let tag = |v: &str| format!("{FEED_URL}={v}");
        let kept = |data: &Path| from_json(&std::fs::read_to_string(data).unwrap()).unwrap();

        // The server tags its answer: the tag and the address are kept, privately.
        let (_, first) = run_feed(&data, &rss, &["--etag", &tag("v1")]).unwrap();
        assert_eq!(first.get("_etag").and_then(Value::as_str), Some("\"v1\""));
        assert_eq!(first.get("_url").and_then(Value::as_str), Some(FEED_URL));

        // The next fetch sends the tag and the server says 304. The body it would have sent is
        // garbage here, so the source can only succeed by not reading it: the data set is as it was.
        let garbage = dir.join("garbage.xml");
        std::fs::write(&garbage, "<html>this would not parse").unwrap();
        let (ran, same) = run_feed(&data, garbage.to_str().unwrap(), &["--etag", &tag("v1")]).unwrap();
        assert!(ran);
        assert_eq!(same, first, "nothing changed, nothing to write");

        // A 304 also clears an error from an earlier failed fetch.
        let mut with_error = first.clone();
        with_error.set("error", "HTTP 500");
        std::fs::write(&data, to_json(&with_error)).unwrap();
        let (_, cleared) = run_feed(&data, garbage.to_str().unwrap(), &["--etag", &tag("v1")]).unwrap();
        assert_eq!(cleared, first);

        // The server's tag moved on: the source's is stale, so it gets the whole answer and keeps the new tag.
        let (_, moved) = run_feed(&data, &rss, &["--etag", &tag("v2")]).unwrap();
        assert_eq!(moved.get("_etag").and_then(Value::as_str), Some("\"v2\""));
        assert_eq!(titles(&moved), titles(&first));

        // A server that sends no tag: none is kept, and none is sent.
        let (_, untagged) = run_feed(&data, &rss, &[]).unwrap();
        assert!(untagged.get("_etag").is_none() && untagged.get("_url").is_some());

        // A 304 that was not asked for is an error, not a silent "no change".
        let (_, odd) = run_feed(&data, &format!("304:{rss}"), &[]).unwrap();
        assert_eq!(odd.get("error").and_then(Value::as_str), Some("HTTP 304"));
        assert_eq!(titles(&odd), titles(&first), "the items stay");

        // A new address does not reuse the tag of the old one.
        std::fs::write(&data, to_json(&moved)).unwrap();
        let other = "https://news.example.com/other.xml";
        let args = [
            "--set",
            "url=https://news.example.com/other.xml",
            "--http",
            &format!("{other}={rss}"),
            "--etag",
            &format!("{other}=v2"),
            "--data",
            data.to_str().unwrap(),
        ];
        assert!(fetch(&options_for("feed.lua", &args)).unwrap());
        let switched = kept(&data);
        assert_eq!(switched.get("_url").and_then(Value::as_str), Some(other));
        assert!(switched.get("error").is_none(), "v2 would have matched, so it was not sent: {switched:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
