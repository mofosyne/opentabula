//! `opentabula-emu simulate SCENE.json`: runs a scene's sources the way the device will,
//! on a fake clock. The real Lua fetch runs (`rust/script`), the real scheduler and
//! store logic (`rust/core/src/schedule.rs`); the network is files (`--http URL=FILE`)
//! and the store is in memory. `--down A-B` takes the network away from hour A to hour B
//! after the start, to watch the retries back off and recover.

use std::path::Path;

use opentabula_core::json::from_json;
use opentabula_core::schedule::{run_wake, Job, MemoryStore, Outcome, Plan};
use opentabula_script::fetch::{FetchEnv, HttpReply};
use opentabula_script::{run_fetch, scene, Context, Limits};

use super::fetch::Fixtures;
use super::{context, manifest_beside, Options};

/// The most sources fetched in one Wi-Fi session.
const MAX_BATCH: usize = 4;

/// What a simulated run came to, per source.
#[derive(Default, Clone, Debug)]
pub struct Tally {
    pub id: String,
    pub runs: u32,
    pub failed: u32,
    pub requests: u32,
}

#[derive(Debug)]
pub struct Summary {
    /// Wi-Fi sessions: wakes in which at least one source ran.
    pub wakes: u32,
    pub tallies: Vec<Tally>,
    pub writes: u32,
    /// Requests answered 304 (nothing to download).
    pub not_modified: u32,
    /// One line per wake.
    pub timeline: Vec<String>,
}

fn clock(seconds: i64, start: i64) -> String {
    let day = (seconds - start + (start.rem_euclid(86_400))) / 86_400;
    let of_day = seconds.rem_euclid(86_400);
    format!("day {day} {:02}:{:02}", of_day / 3600, of_day % 3600 / 60)
}

pub fn run(options: &Options) -> Result<Summary, String> {
    let path = &options.layout;
    if path.extension().is_none_or(|e| e != "json") {
        return Err("simulate needs a scene file ending in .json".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value = from_json(&text).ok_or(format!("{}: not JSON", path.display()))?;
    let base = path.parent().unwrap_or(Path::new("."));
    let manifests = |script: &str| std::fs::read_to_string(base.join(script).with_extension("json")).ok();
    let placed = scene::parse(&value)?;
    let (sources, _) = scene::validate_scene(&scene::parse_sources(&value)?, &placed, &manifests)?;
    // A source with no fetch (a page app) is never scheduled.
    let mut fetching = Vec::new();
    for source in sources {
        if manifest_beside(&base.join(&source.script))?.unwrap_or_default().fetch {
            fetching.push(source);
        }
    }
    let sources = fetching;
    if sources.is_empty() {
        return Err(format!("{} has no source that fetches", path.display()));
    }
    let fixtures = Fixtures::from_options(options)?;

    let mut jobs = Vec::new();
    for source in &sources {
        let manifest = manifest_beside(&base.join(&source.script))?.unwrap_or_default();
        let (every, tolerance) = source.every(manifest.every_minutes, manifest.tolerance_minutes);
        jobs.push(Job::new(&source.id, Plan::from_minutes(every, tolerance)));
    }
    let mut tallies: Vec<Tally> = sources.iter().map(|s| Tally { id: s.id.clone(), ..Default::default() }).collect();
    let find = |library: &str| std::fs::read_to_string(options.lib.join(format!("{library}.lua"))).ok();
    let start = options.time;
    let end = start + i64::from(options.hours) * 3600;
    let down = |now: i64| {
        options.down.iter().any(|(a, b)| now >= start + i64::from(*a) * 3600 && now < start + i64::from(*b) * 3600)
    };

    let mut store = MemoryStore::default();
    let mut timeline = Vec::new();
    let mut wakes = 0;
    let mut now = start;
    for _ in 0..100_000 {
        let (reports, next) = run_wake(&mut jobs, now, &mut store, MAX_BATCH, |id, current, at| {
            let (index, spec) = sources.iter().enumerate().find(|(_, s)| s.id == id).ok_or("unknown source")?;
            let script = base.join(&spec.script);
            let source = std::fs::read_to_string(&script).map_err(|e| format!("{}: {e}", script.display()))?;
            let manifest = manifest_beside(&script)?.unwrap_or_default();
            let (lat, lon, place) = opentabula_script::manifest::Manifest::SAMPLE_LOCATION;
            let settings = manifest.with_location(manifest.resolve(&spec.settings), lat, lon, place);
            let mut hosts = manifest.open_hosts(&settings);
            hosts.extend(manifest.site_hosts(&settings));
            let answer = |url: &str, headers: &[(String, String)]| -> Result<HttpReply, String> {
                if down(at) {
                    return Err("no network (simulated outage)".to_string());
                }
                fixtures.answer(url, headers)
            };
            let env = FetchEnv { hosts: &hosts, http: &answer };
            let ctx = Context { local_time: at, ..context(options, 0, 0) };
            let out = run_fetch(&source, &spec.script, current, &settings, &env, ctx, Limits::fetch(), Some(&find));
            tallies[index].requests += out.requests;
            if out.outcome.ok {
                Ok(out.data)
            } else {
                Err(out.outcome.error)
            }
        });
        if !reports.is_empty() {
            wakes += 1;
            let parts: Vec<String> = reports
                .iter()
                .map(|r| {
                    let t = tallies.iter_mut().find(|t| t.id == r.id).expect("a tally for each source");
                    t.runs += 1;
                    let what = match &r.outcome {
                        Outcome::Fetched { changed: true } => "ok, kept".to_string(),
                        Outcome::Fetched { changed: false } => "ok, unchanged".to_string(),
                        Outcome::ServiceFailed { .. } => "service failed".to_string(),
                        Outcome::Failed(why) => format!("FAILED ({why})"),
                    };
                    if !r.outcome.ok() {
                        t.failed += 1;
                    }
                    format!("{}: {what}", r.id)
                })
                .collect();
            timeline.push(format!("{}  {}", clock(now, start), parts.join("; ")));
        }
        match next {
            Some(at) if at <= end => now = at,
            _ => break,
        }
    }
    Ok(Summary { wakes, tallies, writes: store.writes, not_modified: fixtures.not_modified.get(), timeline })
}

pub fn simulate(options: &Options) -> Result<bool, String> {
    let summary = run(options)?;
    for line in &summary.timeline {
        println!("{line}");
    }
    let runs: u32 = summary.tallies.iter().map(|t| t.runs).sum();
    println!("---");
    for t in &summary.tallies {
        println!("{}: {} runs, {} failed, {} requests", t.id, t.runs, t.failed, t.requests);
    }
    println!(
        "{} hours: {} Wi-Fi sessions for {} runs, {} writes to flash, {} answers of 304 (nothing to download)",
        options.hours, summary.wakes, runs, summary.writes, summary.not_modified
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(extra: &[&str]) -> Options {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut args: Vec<String> = vec![
            format!("{root}/layouts/preview/office.json"),
            "--http".into(),
            format!("https://inventory.example.com/stock.json={root}/tests/fixtures/stock.json"),
            "--http".into(),
            format!("https://news.example.com/feed.xml={root}/tests/fixtures/feeds/rss.xml"),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        super::super::parse_args(&args).unwrap()
    }

    fn tally<'a>(summary: &'a Summary, id: &str) -> &'a Tally {
        summary.tallies.iter().find(|t| t.id == id).unwrap()
    }

    #[test]
    fn a_calm_day_shares_sessions_and_writes_each_data_set_once() {
        let summary = run(&options(&["--hours", "24"])).unwrap();
        let (news, stock) = (tally(&summary, "news"), tally(&summary, "inventory"));
        // The feed wants an hour, the stock list two (their manifests): about 24 and 12 runs.
        assert!((24..=25).contains(&news.runs) && (12..=13).contains(&stock.runs), "{news:?} {stock:?}");
        assert_eq!((news.failed, stock.failed), (0, 0));
        assert_eq!((news.requests, stock.requests), (news.runs, stock.runs), "one request a run");
        // The stock run joins a news run every time, so sessions are the news runs.
        assert_eq!(summary.wakes, news.runs, "{} sessions for {} runs", summary.wakes, news.runs + stock.runs);
        // The fixtures never change, so each data set is written once, however often it is fetched.
        assert_eq!(summary.writes, 2, "writes: {}", summary.writes);
    }

    #[test]
    fn an_outage_backs_off_and_recovers_by_itself() {
        // The network is gone from hour 3 to hour 8 after 09:00 (12:00 to 17:00).
        let summary = run(&options(&["--hours", "12", "--down", "3-8"])).unwrap();
        let (news, stock) = (tally(&summary, "news"), tally(&summary, "inventory"));
        assert!(news.failed >= 3 && stock.failed >= 2, "{news:?} {stock:?}");
        // Fewer tries during the outage than the hourly rate would make (5 in 5 hours).
        assert!(news.failed <= 5 && stock.failed <= 4, "{news:?} {stock:?}");
        let failed_lines = summary.timeline.iter().filter(|l| l.contains("service failed")).count();
        assert!(failed_lines >= 4, "{:?}", summary.timeline);
        // Recovery within two hours of the network coming back (17:00), and normal after.
        let first_good_after = summary
            .timeline
            .iter()
            .filter(|l| l.contains("ok, "))
            .map(|l| l[..l.find("  ").unwrap()].to_string())
            .find(|t| t.as_str() >= "day 0 17:00")
            .expect("a run after the outage");
        assert!(first_good_after.as_str() <= "day 0 19:00", "{first_good_after}");
        let last = summary.timeline.last().unwrap();
        assert!(last.contains("ok, "), "{last}");
        // The data was never lost: what changed is the error flag, and the sources keep their items.
        assert!(summary.writes >= 2);
    }

    #[test]
    fn it_refuses_scenes_it_cannot_run() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let widgets_only = std::env::temp_dir().join(format!("ot-widgets-only-{}.json", std::process::id()));
        std::fs::write(&widgets_only, r#"{"widgets":[{"script":"../widgets/clock.lua","at":[0,0],"size":[1,1]}]}"#).unwrap();
        let no_sources = super::super::parse_args(&[widgets_only.to_string_lossy().into_owned()]).unwrap();
        assert!(run(&no_sources).unwrap_err().contains("no source that fetches"));
        let _ = std::fs::remove_file(&widgets_only);
        // A page app is never scheduled.
        let pages_only = super::super::parse_args(&[format!("{root}/layouts/preview/room.json")]).unwrap();
        assert!(run(&pages_only).unwrap_err().contains("no source that fetches"));
        let not_a_scene = super::super::parse_args(&[format!("{root}/layouts/widgets/clock.lua")]).unwrap();
        assert!(run(&not_a_scene).unwrap_err().contains(".json"));
        // Without the fixtures every fetch fails: the run reports it, and the simulation ends.
        let root_args = vec![format!("{root}/layouts/preview/office.json"), "--hours".to_string(), "6".to_string()];
        let summary = run(&super::super::parse_args(&root_args).unwrap()).unwrap();
        assert!(summary.tallies.iter().all(|t| t.runs > 0 && t.failed == t.runs), "{:?}", summary.tallies);
        for bad in [["--hours", "0"], ["--hours", "500"], ["--down", "5-3"], ["--down", "x"]] {
            assert!(
                super::super::parse_args(&bad.iter().map(|s| s.to_string()).collect::<Vec<_>>()).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_tagged_feed_costs_nothing_to_check() {
        let url = "https://news.example.com/feed.xml";
        let summary = run(&options(&["--hours", "24", "--etag", &format!("{url}=v1")])).unwrap();
        let news = tally(&summary, "news");
        // Every run after the first is answered 304: no download, nothing to parse, nothing written.
        assert_eq!(summary.not_modified, news.runs - 1, "{summary:?}");
        assert_eq!(news.failed, 0);
        assert_eq!(summary.writes, 2, "one write for each data set, as without tags");
    }
}
