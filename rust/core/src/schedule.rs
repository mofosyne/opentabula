//! When sources run, and keeping what they fetch: the part of "the device updates
//! itself" that needs no hardware. The firmware supplies the real clock, the real
//! fetch (a Lua `fetch(ctx)` run over HTTPS) and the real store (NVS in flash);
//! here they are arguments, so a day or a week of wakes can be simulated in a test
//! with a fake clock, a fake network and an in-memory store.
//!
//! - **Plans.** A source wants to run about every `every` seconds. A run may come up
//!   to `tolerance` seconds early, to share a Wi-Fi session with another source's
//!   run: Wi-Fi costs far more than the fetching, so fewer sessions is the point.
//! - **Failures.** One quick retry (a quarter of the usual interval, at least ten
//!   minutes: failures are often brief), then the usual interval, then each further
//!   failure doubles the wait, up to the longer of the usual interval and two hours:
//!   a long outage costs fewer tries than normal, and a source is never more than
//!   two hours late once the network is back.
//! - **A failed run** is one that did not run, or one whose data set has an `error`
//!   value (the convention for a source that ran but whose service did not answer).
//! - **Keeping.** A data set is kept after every run, but written only when it
//!   changed. Nothing changes if a run fails outright.
//!
//! Times are whole seconds from any steady clock, as the caller reads it.

use crate::slots::Value;

/// The shortest wait before the first retry of a failed source.
pub const MIN_RETRY: i64 = 10 * 60;
/// The longest a failing source is left alone, unless its usual interval is longer.
pub const LONG_BACKOFF: i64 = 2 * 3600;

/// How often a source wants to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub every: i64,
    /// A run may come this long before it is due, to join another.
    pub tolerance: i64,
}

impl Plan {
    pub fn from_minutes(every_minutes: u32, tolerance_minutes: u32) -> Plan {
        Plan { every: i64::from(every_minutes) * 60, tolerance: i64::from(tolerance_minutes) * 60 }
    }

    /// How old data may get before it counts as out of date: two missed runs.
    pub fn stale_after(&self) -> i64 {
        2 * self.every + self.tolerance
    }
}

/// The wait before the next try of a source that has failed `failures` times in a
/// row (1 or more).
pub fn retry_delay(every: i64, failures: u32) -> i64 {
    let first = (every / 4).clamp(MIN_RETRY, every.max(MIN_RETRY));
    if failures <= 1 {
        return first;
    }
    // Then the usual interval (not shorter than the quick retry was), doubling.
    let base = every.max(first);
    (base << (failures - 2).min(20)).min(every.max(LONG_BACKOFF))
}

/// What is known about a source's runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub last_attempt: Option<i64>,
    pub last_success: Option<i64>,
    /// Failed runs since the last good one.
    pub failures: u32,
}

impl Status {
    /// When the source is next due; `i64::MIN` if it has never run.
    pub fn due_at(&self, plan: &Plan) -> i64 {
        match self.last_attempt {
            None => i64::MIN,
            Some(at) if self.failures == 0 => at + plan.every,
            Some(at) => at + retry_delay(plan.every, self.failures),
        }
    }

    pub fn record(&mut self, now: i64, ok: bool) {
        self.last_attempt = Some(now);
        if ok {
            self.last_success = Some(now);
            self.failures = 0;
        } else {
            self.failures = self.failures.saturating_add(1);
        }
    }

    /// Seconds since the last good run, if there was one.
    pub fn age(&self, now: i64) -> Option<i64> {
        self.last_success.map(|at| (now - at).max(0))
    }

    /// Never fetched, or older than the plan allows.
    pub fn stale(&self, now: i64, plan: &Plan) -> bool {
        self.age(now).is_none_or(|age| age > plan.stale_after())
    }
}

/// A source to schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub plan: Plan,
    pub status: Status,
}

impl Job {
    pub fn new(id: &str, plan: Plan) -> Job {
        Job { id: id.to_string(), plan, status: Status::default() }
    }

    pub fn due_at(&self) -> i64 {
        self.status.due_at(&self.plan)
    }
}

/// The jobs to run now, earliest due first, at most `max_batch`: the ones that are due,
/// and, if there are any, the ones that fall due within their own tolerance, since the
/// radio is on anyway. Empty when nothing is due.
pub fn batch(jobs: &[Job], now: i64, max_batch: usize) -> Vec<usize> {
    batch_with(jobs, now, max_batch, false)
}

/// [`batch`], with `radio_on`: the radio is on for something else, so the jobs within their
/// tolerance run even if none is due.
pub fn batch_with(jobs: &[Job], now: i64, max_batch: usize, radio_on: bool) -> Vec<usize> {
    let due = |j: &Job| j.due_at();
    let mut chosen: Vec<(i64, usize)> =
        jobs.iter().enumerate().filter(|(_, j)| due(j) <= now).map(|(i, j)| (due(j), i)).collect();
    if chosen.is_empty() && !radio_on {
        return Vec::new();
    }
    chosen.extend(
        jobs.iter()
            .enumerate()
            .filter(|(_, j)| due(j) > now && due(j) - now <= j.plan.tolerance)
            .map(|(i, j)| (due(j), i)),
    );
    chosen.sort_unstable();
    chosen.truncate(max_batch.max(1));
    chosen.into_iter().map(|(_, i)| i).collect()
}

/// When to wake next: the earliest due time, or `now` if something is due already
/// (including what a full batch left over). `None` without jobs.
pub fn next_wake(jobs: &[Job], now: i64) -> Option<i64> {
    jobs.iter().map(|j| j.due_at().max(now)).min()
}

/// Where data sets are kept. The firmware's is NVS in flash (`keep.rs`); a key is at
/// most 15 bytes there, see [`store_key`].
pub trait DataStore {
    /// A kept data set and when it was kept.
    fn load(&self, key: &str) -> Option<(Value, i64)>;
    /// Keeps a data set; writes nothing, and says `false`, when it is unchanged.
    /// `at` is when it was fetched.
    fn save(&mut self, key: &str, value: &Value, at: i64) -> Result<bool, String>;
    fn remove(&mut self, key: &str);

    /// Keeps what a run made of the data set it started from (`base`), without undoing
    /// what others (a page app's request, a push) kept while it ran: see [`merge`]. A
    /// store that others write to from another thread holds its lock around this.
    fn commit(&mut self, key: &str, base: &Value, new: &Value, at: i64) -> Result<Commit, String> {
        commit(self, key, base, new, at)
    }
}

/// What [`DataStore::commit`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commit {
    /// Kept; `true` if that wrote anything.
    Kept(bool),
    /// Someone else changed a value the run changed too: nothing was written.
    Conflict,
}

/// The plain [`DataStore::commit`].
pub fn commit<S: DataStore + ?Sized>(
    store: &mut S,
    key: &str,
    base: &Value,
    new: &Value,
    at: i64,
) -> Result<Commit, String> {
    let latest = store.load(key).map_or_else(Value::map, |(value, _)| value);
    match merge(base, new, &latest) {
        Some(merged) => store.save(key, &merged, at).map(Commit::Kept),
        None => Ok(Commit::Conflict),
    }
}

/// A data set with the changes from `base` to `ours` applied to `latest`, name by name.
/// `None` if a name was changed both ways, differently. A set that nobody else changed
/// gives `ours`.
pub fn merge(base: &Value, ours: &Value, latest: &Value) -> Option<Value> {
    if latest == base {
        return Some(ours.clone());
    }
    let (Value::Map(before), Value::Map(after), Value::Map(_)) = (base, ours, latest) else { return None };
    let mut out = latest.clone();
    let names = before.iter().chain(after.iter().filter(|(k, _)| base.get(k).is_none())).map(|(k, _)| k);
    for name in names {
        let (was, is, now) = (base.get(name), ours.get(name), latest.get(name));
        if is == was || is == now {
            continue;
        }
        if now != was {
            return None;
        }
        match is {
            Some(value) => {
                out.set(name, value.clone());
            }
            None => {
                if let Value::Map(entries) = &mut out {
                    entries.retain(|(k, _)| k != name);
                }
            }
        }
    }
    Some(out)
}

/// The key a source's data set is kept under: its id if that fits 15 bytes, else
/// the first nine characters, `~` and five hex digits of a hash of the whole id,
/// so two long ids that start alike do not meet.
pub fn store_key(id: &str) -> String {
    if id.len() <= 15 {
        return id.to_string();
    }
    let mut hash: u32 = 0x811C_9DC5;
    for b in id.bytes() {
        hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    let prefix: String = id.chars().take(9).collect();
    format!("{prefix}~{:05x}", hash & 0xF_FFFF)
}

/// A store in memory, for tests and the emulator. Counts writes, and can be told to
/// fail them, as a full or failing flash would.
#[derive(Default)]
pub struct MemoryStore {
    entries: Vec<(String, Value, i64)>,
    pub writes: u32,
    pub fail_writes: bool,
}

impl DataStore for MemoryStore {
    fn load(&self, key: &str) -> Option<(Value, i64)> {
        self.entries.iter().find(|(k, _, _)| k == key).map(|(_, v, at)| (v.clone(), *at))
    }

    fn save(&mut self, key: &str, value: &Value, at: i64) -> Result<bool, String> {
        let slot = self.entries.iter().position(|(k, _, _)| k == key);
        if slot.is_some_and(|i| self.entries[i].1 == *value) {
            return Ok(false);
        }
        if self.fail_writes {
            return Err("cannot write".into());
        }
        match slot {
            Some(i) => self.entries[i] = (key.to_string(), value.clone(), at),
            None => self.entries.push((key.to_string(), value.clone(), at)),
        }
        self.writes += 1;
        Ok(true)
    }

    fn remove(&mut self, key: &str) {
        self.entries.retain(|(k, _, _)| k != key);
    }
}

/// What one source's run came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It ran and its data set was kept; `changed` if that wrote anything.
    Fetched { changed: bool },
    /// It ran, but its data set says the service did not answer (an `error` value). Kept
    /// all the same, so widgets can say the data is old.
    ServiceFailed { changed: bool },
    /// It did not run, or what it made could not be kept.
    Failed(String),
}

impl Outcome {
    pub fn ok(&self) -> bool {
        matches!(self, Outcome::Fetched { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub id: String,
    pub outcome: Outcome,
}

/// How often a run is done again when its data changed under it, before giving up.
const ATTEMPTS: u32 = 2;

/// One run of a source, kept.
fn run_one<F>(id: &str, now: i64, store: &mut dyn DataStore, fetch: &mut F) -> Outcome
where
    F: FnMut(&str, &Value, i64) -> Result<Value, String>,
{
    let key = store_key(id);
    for _ in 0..ATTEMPTS {
        let current = store.load(&key).map_or_else(Value::map, |(value, _)| value);
        let new = match fetch(id, &current, now) {
            Ok(new) => new,
            Err(e) => return Outcome::Failed(e),
        };
        let service_failed = new.get("error").is_some_and(|e| *e != Value::Nil);
        match store.commit(&key, &current, &new, now) {
            Ok(Commit::Kept(changed)) if service_failed => return Outcome::ServiceFailed { changed },
            Ok(Commit::Kept(changed)) => return Outcome::Fetched { changed },
            Ok(Commit::Conflict) => {}
            Err(e) => return Outcome::Failed(e),
        }
    }
    Outcome::Failed("its data kept changing while it ran".into())
}

/// One wake: runs the batch that is due, keeps each data set, notes how each run
/// went, and says when to wake next. `fetch(id, current data set, now)` does a source's
/// run and returns its new data set (the old one is what it started from); an `Err`
/// is a run that did not happen or did not finish. What it changed is kept with
/// [`DataStore::commit`]; if that meets a conflicting change, the source runs once more.
pub fn run_wake<F>(
    jobs: &mut [Job],
    now: i64,
    store: &mut dyn DataStore,
    max_batch: usize,
    fetch: F,
) -> (Vec<Report>, Option<i64>)
where
    F: FnMut(&str, &Value, i64) -> Result<Value, String>,
{
    run_wake_with(jobs, now, store, max_batch, false, fetch)
}

/// [`run_wake`], with `radio_on` as [`batch_with`] takes it.
pub fn run_wake_with<F>(
    jobs: &mut [Job],
    now: i64,
    store: &mut dyn DataStore,
    max_batch: usize,
    radio_on: bool,
    mut fetch: F,
) -> (Vec<Report>, Option<i64>)
where
    F: FnMut(&str, &Value, i64) -> Result<Value, String>,
{
    let mut reports = Vec::new();
    for i in batch_with(jobs, now, max_batch, radio_on) {
        let id = jobs[i].id.clone();
        let outcome = run_one(&id, now, store, &mut fetch);
        jobs[i].status.record(now, outcome.ok());
        reports.push(Report { id, outcome });
    }
    (reports, next_wake(jobs, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60;
    const HOUR: i64 = 3600;

    fn job(id: &str, every: u32, tolerance: u32) -> Job {
        Job::new(id, Plan::from_minutes(every, tolerance))
    }

    #[test]
    fn with_the_radio_on_those_nearly_due_run_too() {
        let mut jobs = [job("a", 30, 10), job("b", 60, 5)];
        jobs[0].status.record(0, true);
        jobs[1].status.record(0, true);
        assert!(batch(&jobs, 25 * MIN, 4).is_empty());
        assert_eq!(batch_with(&jobs, 25 * MIN, 4, true), [0]);
        assert!(batch_with(&jobs, 10 * MIN, 4, true).is_empty());
    }

    fn counter(n: i64) -> Value {
        let mut v = Value::map();
        v.set("n", n);
        v
    }

    #[test]
    fn retries_come_less_often() {
        // Usual interval 30 minutes: a quick retry, the usual wait, then doubling up to two hours.
        let waits: Vec<i64> = (1..=8).map(|n| retry_delay(30 * MIN, n) / MIN).collect();
        assert_eq!(waits, [10, 30, 60, 120, 120, 120, 120, 120]);
        // An hourly one: 15 minutes, then 1 h, 2 h, and no more than 2 h.
        let waits: Vec<i64> = (1..=5).map(|n| retry_delay(HOUR, n) / MIN).collect();
        assert_eq!(waits, [15, 60, 120, 120, 120]);
        // A long usual interval is never shortened below a quarter, nor lengthened past itself.
        assert_eq!(retry_delay(24 * HOUR, 1), 6 * HOUR);
        assert_eq!(retry_delay(24 * HOUR, 2), 24 * HOUR);
        assert_eq!(retry_delay(24 * HOUR, 40), 24 * HOUR);
        // A very short one waits at least the minimum, and never less than before.
        assert_eq!(retry_delay(5 * MIN, 1), 10 * MIN);
        assert_eq!(retry_delay(5 * MIN, 2), 10 * MIN);
        assert_eq!(retry_delay(5 * MIN, 3), 20 * MIN);
        // Never shorter than the one before, never past the cap, whatever the count.
        for every in [5 * MIN, 30 * MIN, 6 * HOUR, 24 * HOUR] {
            let mut last = 0;
            for n in 1..200 {
                let d = retry_delay(every, n);
                assert!(d >= last && d <= every.max(LONG_BACKOFF) && d > 0, "{every} {n} {d}");
                last = d;
            }
        }
    }

    #[test]
    fn a_status_knows_when_it_is_due_and_how_old() {
        let plan = Plan::from_minutes(30, 10);
        let mut s = Status::default();
        assert_eq!(s.due_at(&plan), i64::MIN, "never run: due at once");
        assert!(s.stale(0, &plan), "no data is out of date");
        s.record(1000, true);
        assert_eq!(s.due_at(&plan), 1000 + 30 * MIN);
        assert_eq!((s.age(1600), s.stale(1600, &plan)), (Some(600), false));
        assert!(!s.stale(1000 + plan.stale_after(), &plan));
        assert!(s.stale(1000 + plan.stale_after() + 1, &plan));
        s.record(5000, false);
        assert_eq!((s.failures, s.last_success), (1, Some(1000)));
        assert_eq!(s.due_at(&plan), 5000 + 10 * MIN, "the first retry is sooner");
        s.record(6000, false);
        assert_eq!(s.due_at(&plan), 6000 + 30 * MIN, "then the usual wait");
        s.record(9000, true);
        assert_eq!((s.failures, s.due_at(&plan)), (0, 9000 + 30 * MIN));
        assert_eq!(s.age(8000), Some(0), "never negative");
    }

    fn set(json: &str) -> Value {
        crate::json::from_json(json).unwrap()
    }

    #[test]
    fn changes_made_meanwhile_are_kept() {
        let base = set(r#"{"remote":1,"bookings":[1],"note":"a"}"#);
        let ours = set(r#"{"remote":2,"bookings":[1],"etag":"x"}"#);
        assert_eq!(merge(&base, &ours, &base), Some(ours.clone()), "nobody else wrote");
        let latest = set(r#"{"remote":1,"bookings":[1,2],"note":"a"}"#);
        let merged = merge(&base, &ours, &latest).unwrap();
        assert_eq!(crate::json::to_json(&merged), r#"{"remote":2,"bookings":[1,2],"etag":"x"}"#);
        assert_eq!(merge(&base, &base, &latest), Some(latest.clone()), "we changed nothing");
        for other in [r#"{"remote":3,"bookings":[1],"note":"a"}"#, r#"{"remote":1,"bookings":[1],"note":"b"}"#] {
            assert_eq!(merge(&base, &ours, &set(other)), None, "both changed one name: {other}");
        }
        let same = set(r#"{"remote":2,"bookings":[1,2],"note":"a"}"#);
        assert!(merge(&base, &ours, &same).is_some(), "both made the same change");
    }

    /// A store someone else writes to just before the first commits.
    struct Busy {
        inner: MemoryStore,
        writes: Vec<Value>,
    }

    impl DataStore for Busy {
        fn load(&self, key: &str) -> Option<(Value, i64)> {
            self.inner.load(key)
        }
        fn save(&mut self, key: &str, value: &Value, at: i64) -> Result<bool, String> {
            self.inner.save(key, value, at)
        }
        fn remove(&mut self, key: &str) {
            self.inner.remove(key)
        }
        fn commit(&mut self, key: &str, base: &Value, new: &Value, at: i64) -> Result<Commit, String> {
            if !self.writes.is_empty() {
                let other = self.writes.remove(0);
                self.inner.save(key, &other, at)?;
            }
            commit(self, key, base, new, at)
        }
    }

    #[test]
    fn a_run_does_not_undo_what_was_kept_during_it() {
        let add_one = |_: &str, current: &Value, _: i64| {
            let mut new = current.clone();
            let n = current.get("n").and_then(Value::as_int).unwrap_or(0);
            new.set("n", n + 1);
            Ok(new)
        };
        let run = |writes: &[&str]| {
            let mut jobs = vec![job("a", 60, 0)];
            let mut store = Busy { inner: MemoryStore::default(), writes: writes.iter().map(|w| set(w)).collect() };
            let (reports, _) = run_wake(&mut jobs, 0, &mut store, 1, add_one);
            (reports[0].outcome.clone(), crate::json::to_json(&store.load("a").unwrap().0))
        };
        assert_eq!(run(&[r#"{"booked":true}"#]).1, r#"{"booked":true,"n":1}"#, "another name: both kept");
        assert_eq!(run(&[r#"{"n":10}"#]).1, r#"{"n":11}"#, "the same name: it runs again on the new data");
        let (outcome, kept) = run(&[r#"{"n":10}"#, r#"{"n":20}"#]);
        assert!(matches!(outcome, Outcome::Failed(_)));
        assert_eq!(kept, r#"{"n":20}"#, "it gives up and leaves the other's data");
    }

    #[test]
    fn a_wake_runs_what_is_due_and_what_will_be_soon() {
        let mut jobs = vec![job("a", 60, 15), job("b", 60, 15), job("c", 60, 0)];
        for (j, at) in jobs.iter_mut().zip([0, 10 * MIN, 5 * MIN]) {
            j.status.record(at, true);
        }
        // a is due at 60 min, b at 70 (within its 15 min tolerance of that), c at 65 (no tolerance).
        assert_eq!(batch(&jobs, 59 * MIN, 8), Vec::<usize>::new(), "nothing due yet");
        assert_eq!(next_wake(&jobs, 59 * MIN), Some(60 * MIN));
        assert_eq!(batch(&jobs, 60 * MIN, 8), [0, 1], "b joins a, c does not");
        assert_eq!(batch(&jobs, 65 * MIN, 8), [0, 2, 1]);
        // Earliest due first; a full batch leaves the rest due, so the next wake is now.
        assert_eq!(batch(&jobs, 70 * MIN, 2), [0, 2]);
        let mut store = MemoryStore::default();
        let (reports, next) = run_wake(&mut jobs, 70 * MIN, &mut store, 2, |_, _, _| Ok(counter(1)));
        assert_eq!(reports.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(next, Some(70 * MIN), "b is still due");
        let (reports, next) = run_wake(&mut jobs, 70 * MIN, &mut store, 2, |_, _, _| Ok(counter(1)));
        assert_eq!(reports.len(), 1);
        assert_eq!(next, Some(130 * MIN));
        assert_eq!(next_wake(&[], 0), None);
        assert_eq!(batch(&[], 0, 4), Vec::<usize>::new());
        assert_eq!(batch(&jobs, 0, 0).len(), 0, "nothing was due");
    }

    /// Runs wakes from `start` to `end` with a fake clock; `fetch` is the whole network and
    /// the sources. Returns (time, source) for every run.
    fn simulate(
        jobs: &mut [Job],
        store: &mut MemoryStore,
        start: i64,
        end: i64,
        mut fetch: impl FnMut(&str, &Value, i64) -> Result<Value, String>,
    ) -> (Vec<(i64, String, Outcome)>, u32) {
        let (mut now, mut wakes, mut runs) = (start, 0, Vec::new());
        loop {
            let (reports, next) = run_wake(jobs, now, store, 4, &mut fetch);
            if !reports.is_empty() {
                wakes += 1;
                runs.extend(reports.into_iter().map(|r| (now, r.id, r.outcome)));
            }
            match next {
                Some(at) if at <= end => now = at.max(now + if reports_empty(&runs, now) { 1 } else { 0 }),
                _ => return (runs, wakes),
            }
        }
    }

    fn reports_empty(runs: &[(i64, String, Outcome)], now: i64) -> bool {
        runs.last().is_none_or(|r| r.0 != now)
    }

    #[test]
    fn a_day_of_wakes_shares_sessions_and_writes_only_changes() {
        let mut jobs = vec![job("news", 30, 10), job("stock", 60, 15), job("calendar", 240, 30)];
        let mut store = MemoryStore::default();
        // The news changes every time, the stock list never, the calendar every second time.
        let mut calls = std::collections::HashMap::<String, i64>::new();
        let (runs, wakes) = simulate(&mut jobs, &mut store, 0, 24 * HOUR, |id, _, _| {
            let n = calls.entry(id.to_string()).or_insert(0);
            *n += 1;
            Ok(match id {
                "news" => counter(*n),
                "stock" => counter(0),
                _ => counter(*n / 2),
            })
        });
        let times = |id: &str| -> Vec<i64> { runs.iter().filter(|r| r.1 == id).map(|r| r.0).collect() };
        for (id, every, tolerance) in [("news", 30, 10), ("stock", 60, 15), ("calendar", 240, 30)] {
            let t = times(id);
            assert!(t.len() as i64 >= 24 * 60 / every - 1, "{id}: {} runs", t.len());
            for pair in t.windows(2) {
                let gap = (pair[1] - pair[0]) / MIN;
                // Never later than the interval, never earlier than the tolerance allows.
                assert!(gap <= every && gap >= every - tolerance, "{id}: gap {gap} min at {} min", pair[0] / MIN);
            }
        }
        assert!((wakes as usize) < runs.len(), "{wakes} wakes for {} runs: sessions were shared", runs.len());
        // Writes: every news run, one for the stock list, about half the calendar's.
        let writes = |id: &str| store.load(id).map(|_| ()).is_some();
        assert!(writes("news") && writes("stock") && writes("calendar"));
        let (n_news, n_cal) = (times("news").len() as u32, times("calendar").len() as u32);
        // The calendar's data takes a new value on every second run, after the first.
        assert_eq!(store.writes, n_news + 1 + (1 + n_cal / 2), "writes: {}", store.writes);
        assert!(jobs.iter().all(|j| j.status.failures == 0));
    }

    #[test]
    fn an_outage_is_retried_less_and_less_then_forgotten() {
        let mut jobs = vec![job("news", 30, 10)];
        let mut store = MemoryStore::default();
        let down = (2 * HOUR, 9 * HOUR);
        let (runs, _) = simulate(&mut jobs, &mut store, 0, 14 * HOUR, |_, _, now| {
            if now >= down.0 && now < down.1 {
                Err("no route to host".to_string())
            } else {
                Ok(counter(now))
            }
        });
        let failed: Vec<i64> = runs.iter().filter(|r| !r.2.ok()).map(|r| r.0 / MIN).collect();
        // The first try after the outage starts: the usual 30 min after the last good run (the
        // run at 2 h, which is already down), then 10, 30, 60, 120 and 120 minutes later.
        assert_eq!(failed, [120, 130, 160, 220, 340, 460]);
        let gaps: Vec<i64> = failed.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.windows(2).all(|w| w[1] >= w[0]), "less and less often: {gaps:?}");
        // Fewer tries than at the usual rate (14 over the 7 hours).
        assert!(failed.len() <= 7, "{failed:?}");
        // When the network is back the next try succeeds, within two hours, and the usual rhythm returns.
        let good_after: Vec<i64> = runs.iter().filter(|r| r.2.ok() && r.0 >= down.1).map(|r| r.0 / MIN).collect();
        assert!(good_after[0] >= 9 * 60 && good_after[0] <= 9 * 60 + 120, "{good_after:?}");
        assert!(good_after.windows(2).all(|w| w[1] - w[0] >= 20 && w[1] - w[0] <= 30), "{good_after:?}");
        assert_eq!(jobs[0].status.failures, 0);
        // What was kept stayed the last good data throughout the outage.
        let (kept, _) = store.load("news").unwrap();
        assert!(kept.get("n").and_then(Value::as_int).unwrap() >= down.1);
    }

    #[test]
    fn a_service_error_in_the_data_counts_as_a_failure_but_is_kept() {
        let mut jobs = vec![job("feed", 60, 0)];
        let mut store = MemoryStore::default();
        let mut good = Value::map();
        good.set("items", 3);
        let mut broken = good.clone();
        broken.set("error", "HTTP 503");
        let (reports, _) = run_wake(&mut jobs, 0, &mut store, 4, |_, _, _| Ok(good.clone()));
        assert_eq!(reports[0].outcome, Outcome::Fetched { changed: true });
        let (reports, next) = run_wake(&mut jobs, 3600, &mut store, 4, |_, _, _| Ok(broken.clone()));
        assert_eq!(reports[0].outcome, Outcome::ServiceFailed { changed: true });
        assert_eq!(store.load("feed").unwrap().0, broken, "kept, so widgets can say it is old");
        assert_eq!((jobs[0].status.failures, next), (1, Some(3600 + 15 * MIN)));
        // `error: nil` is no error; and the same data again writes nothing.
        let (reports, _) = run_wake(&mut jobs, 3600 + 15 * MIN, &mut store, 4, |_, _, _| Ok(good.clone()));
        assert_eq!(reports[0].outcome, Outcome::Fetched { changed: true });
        let writes = store.writes;
        let (reports, _) = run_wake(&mut jobs, 3600 + 15 * MIN + 3600, &mut store, 4, |_, _, _| Ok(good.clone()));
        assert_eq!(reports[0].outcome, Outcome::Fetched { changed: false });
        assert_eq!(store.writes, writes);
        assert_eq!(jobs[0].status.failures, 0);
    }

    #[test]
    fn a_failed_write_or_run_keeps_the_old_data() {
        let mut jobs = vec![job("a", 60, 0)];
        let mut store = MemoryStore::default();
        run_wake(&mut jobs, 0, &mut store, 4, |_, _, _| Ok(counter(1)));
        // The flash fails: the old data set stays, and the run counts as failed.
        store.fail_writes = true;
        let (reports, _) = run_wake(&mut jobs, 3600, &mut store, 4, |_, _, _| Ok(counter(2)));
        assert_eq!(reports[0].outcome, Outcome::Failed("cannot write".into()));
        assert_eq!(store.load("a").unwrap().0, counter(1));
        assert_eq!(jobs[0].status.failures, 1);
        // The run itself fails: nothing is written, the fetch got the kept data set to start from.
        store.fail_writes = false;
        let mut saw = None;
        let (reports, _) = run_wake(&mut jobs, 3600 + 15 * MIN, &mut store, 4, |_, current, _| {
            saw = Some(current.clone());
            Err("timeout".to_string())
        });
        assert_eq!(reports[0].outcome, Outcome::Failed("timeout".into()));
        assert_eq!(saw, Some(counter(1)));
        assert_eq!(store.load("a").unwrap().0, counter(1));
        assert_eq!(jobs[0].status.failures, 2);
        // A source with nothing kept starts from an empty data set.
        let mut fresh = vec![job("b", 60, 0)];
        let mut first = None;
        run_wake(&mut fresh, 0, &mut store, 4, |_, current, _| {
            first = Some(current.clone());
            Ok(counter(9))
        });
        assert_eq!(first, Some(Value::map()));
    }

    #[test]
    fn long_ids_get_distinct_keys_that_fit() {
        assert_eq!(store_key("news"), "news");
        assert_eq!(store_key("exactly15chars_"), "exactly15chars_");
        let a = store_key("warehouse_inventory_a");
        let b = store_key("warehouse_inventory_b");
        assert!(a.len() <= 15 && b.len() <= 15 && a != b, "{a} {b}");
        assert!(a.starts_with("warehouse~") && a.is_ascii(), "{a}");
        assert_eq!(a, store_key("warehouse_inventory_a"), "the same id, the same key");
        // Many ids that start alike do not collide (a hash of 20 bits over a few hundred).
        let keys: std::collections::HashSet<String> =
            (0..300).map(|i| store_key(&format!("long_source_name_{i:03}"))).collect();
        assert_eq!(keys.len(), 300);
    }
}
