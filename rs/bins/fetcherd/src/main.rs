//! minime service: the refresh schedule (`src/server/scheduler.ts`), with the price flags after each refresh, the daily
//! backups, the daily accuracy checks, the camera loads, and the daily price trend with WeedBuddy's weekly medians
//! (PLAN-REWRITE.md milestone 6).
//!
//! Settings from the environment:
//! - `POTHOLE_LMDB`: the store's folder (default /data/lmdb).
//! - `POTHOLE_REFRESH_PARALLEL`: how many sources may refresh at once (default 3).
//! - `POTHOLE_SCHEDULE`: "off" runs only areas someone asked for.
//! - `POTHOLE_STATUS`: where the status page listens (default 127.0.0.1:8390).
//! - `POTHOLE_AREAS`: refresh only these area ids (comma-separated), for trying it on a few small areas.
//! - `POTHOLE_STATES`: refresh only areas in these states (comma-separated, such as OK), with the accuracy checks and
//!   camera loads kept to them too.
//! - `POTHOLE_SPREAD_MINUTES`: a scheduled Dutchie or Weedmaps refresh spreads its stores over this many minutes
//!   (default 0 since 2026-11-19: stores one after another, as fast as the source's pace; it was 30, which made a
//!   20-store area take half an hour).
//! - `POTHOLE_CHECKIN`: where phones' check-ins are taken (refresh by demand, `checkin.rs`); none when unset. Caddy
//!   sends `pothole.minijoe.dev/checkin` there.
//! - `POTHOLE_DEMAND`: "on" leaves menus outside every home area and searched pin for longer (`POTHOLE_OUTSIDE_HOURS`,
//!   such as `dutchie=24,weedmaps=168`; Dutchie two days and the others two weeks unless set), and keeps states
//!   someone checked in from on the 12-hour cycle (HANDOFF.md, stage 4, refresh by demand).
//! - `POTHOLE_BUSY_LOAD`: refreshes of states no phone uses start only while minime's one-minute load is under this
//!   (default 0.7 a core: 2.8 on its four), and one a source at a time, so they never crowd the box or the refreshes
//!   someone is waiting for.
//! - `POTHOLE_BACKUP_DIR`: where the daily compacted copies go (none when unset); the newest 14 are kept. Each is
//!   zstd-compressed (`pothole-<stamp>.mdb.zst`; restore with `zstd -d FILE -o <dir>/data.mdb`): about a seventh of
//!   the store's size. Older uncompressed `.mdb` copies count among the 14 and go first.

mod checkin;

use model::{Source, Time};
use net::Net;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::{schedule, Store, View};

const TICK: Duration = Duration::from_secs(15);
/// A refresh that failed waits this long before its area is tried again, doubling with each failure in a row up to
/// six hours.
const RETRY_MS: i64 = 5 * 60_000;
const MAX_RETRY_MS: i64 = 6 * 3_600_000;
/// Housekeeping (snapshot pruning, backups) runs this often.
const HOUSEKEEPING: Duration = Duration::from_secs(5 * 60);
/// The daily menu copies kept (Joseph, 2026-10-17: "keep things 7 Days").
const SNAPSHOT_DAYS: i32 = 7;
const BACKUP_EVERY: Duration = Duration::from_secs(24 * 3600);
const BACKUPS_KEPT: usize = 14;
/// The first accuracy checks wait this long after a start, then run a day after the last ones (`src/server/accuracy.ts`).
const ACCURACY_FIRST: Duration = Duration::from_secs(3600);
const ACCURACY_EVERY_MS: i64 = 24 * 3_600_000;
/// The camera loads start this long after a start (as the suspected cameras' load today), then look daily.
const CAMERAS_FIRST: Duration = Duration::from_secs(10 * 60);
const CAMERAS_EVERY: Duration = Duration::from_secs(24 * 3600);
/// The price trend looks for finished days this long after a start, then hourly (`startPriceIndex`).
const TREND_FIRST: Duration = Duration::from_secs(5 * 60);
const TREND_EVERY: Duration = Duration::from_secs(3600);

fn now() -> Time {
    Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64)
}

#[derive(Default)]
struct State {
    /// Area -> its source and state, for each refresh running, and whether nobody is waiting for it
    /// (`schedule::Due::background`).
    running: HashMap<u32, (Source, Option<model::State>, bool)>,
    /// Area -> the earliest time it's tried again.
    not_before: HashMap<u32, i64>,
    failed_in_a_row: HashMap<u32, u32>,
    last_error: Option<String>,
}

struct App {
    store: Store,
    net: Net,
    state: Mutex<State>,
    parallel: usize,
    /// Areas of one source refreshed at once (`POTHOLE_PER_SOURCE`, 3). They share the source's pace (`Net` keeps one
    /// queue a site), so the source isn't asked any faster; the gaps while one area saves or waits on an answer go to
    /// another, and a small state doesn't wait hours behind California.
    per_source: usize,
    schedule_on: bool,
    only: Option<Vec<u32>>,
    states: Option<Vec<model::State>>,
    spread_minutes: f64,
    /// Background refreshes start only under this one-minute load (`POTHOLE_BUSY_LOAD`).
    busy_load: f64,
}

/// minime's one-minute load average (the whole box's, from inside the container too); none off Linux.
fn load_now() -> Option<f64> {
    std::fs::read_to_string("/proc/loadavg").ok()?.split_whitespace().next()?.parse().ok()
}

#[tokio::main]
async fn main() {
    let dir = std::env::var("POTHOLE_LMDB").unwrap_or_else(|_| "/data/lmdb".into());
    let store = Store::open(std::path::Path::new(&dir), 256 << 30).unwrap_or_else(|e| {
        eprintln!("fetcherd: can't open the store in {dir}: {e}");
        std::process::exit(1);
    });
    let app = Arc::new(App {
        store,
        net: Net::new().expect("clients"),
        state: Mutex::default(),
        parallel: std::env::var("POTHOLE_REFRESH_PARALLEL").ok().and_then(|v| v.parse().ok()).unwrap_or(12).max(1),
        per_source: std::env::var("POTHOLE_PER_SOURCE").ok().and_then(|v| v.parse().ok()).unwrap_or(3).max(1),
        schedule_on: std::env::var("POTHOLE_SCHEDULE").map_or(true, |v| v != "off"),
        spread_minutes: std::env::var("POTHOLE_SPREAD_MINUTES").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0),
        busy_load: std::env::var("POTHOLE_BUSY_LOAD").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            0.7 * std::thread::available_parallelism().map_or(4.0, |n| n.get() as f64)
        }),
        only: std::env::var("POTHOLE_AREAS").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()),
        states: std::env::var("POTHOLE_STATES").ok().map(|v| v.split(',').filter_map(|x| model::State::parse(x.trim())).collect()),
    });
    match mark_cut_off(&app.store) {
        Ok(0) => {}
        Ok(n) => eprintln!("fetcherd: {n} refresh(es) cut off by the restart marked failed"),
        Err(err) => eprintln!("fetcherd: marking refreshes cut off by the restart: {err}"),
    }
    let status_addr = std::env::var("POTHOLE_STATUS").unwrap_or_else(|_| "127.0.0.1:8390".into());
    // The status page gets a thread of its own, so it answers while the store's work keeps the runtime's threads busy.
    {
        let app = app.clone();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime").block_on(status_page(app, status_addr))
        });
    }
    tokio::spawn(housekeeping(app.clone()));
    if let Ok(addr) = std::env::var("POTHOLE_CHECKIN") {
        // Its own thread, like the status page: on the shared runtime a worker busy with a save can hold the accept
        // loop (tokio's LIFO slot isn't stolen), and phones' check-ins queued unanswered.
        let app = app.clone();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime").block_on(checkin::serve(app, addr))
        });
    }
    // Trying it on a few areas (POTHOLE_AREAS) or with the schedule off: no checks against live menus elsewhere.
    if app.schedule_on && app.only.is_none() {
        tokio::spawn(accuracy(app.clone()));
        tokio::spawn(cameras(app.clone()));
        tokio::spawn(trend(app.clone()));
    }
    eprintln!(
        "fetcherd: store {dir}, {} at once, schedule {}{}",
        app.parallel,
        if app.schedule_on { "on" } else { "off" },
        app.states.as_ref().map_or(String::new(), |l| format!(", states {}", l.iter().map(|s| s.usps()).collect::<Vec<_>>().join(","))),
    );
    loop {
        if let Err(e) = tick(&app) {
            eprintln!("fetcherd: {e}");
            app.state.lock().unwrap().last_error = Some(e);
        }
        tokio::time::sleep(TICK).await;
    }
}

fn tick(app: &Arc<App>) -> Result<(), String> {
    let e = |e: store::Error| e.to_string();
    let t = now();
    // Each area's state, for its refresh tier.
    {
        let mut w = app.store.write().map_err(e)?;
        for mut a in w.areas().map_err(e)? {
            if a.state.is_none() {
                let args: Value = serde_json::from_str(&w.text(a.args).map_err(e)?.unwrap_or_default()).unwrap_or(Value::Null);
                if let Some(st) = schedule::state_of(&w, &args).map_err(e)? {
                    a.state = Some(st);
                    w.put_area(&a).map_err(e)?;
                }
            }
        }
        w.commit().map_err(e)?;
    }
    let due = schedule::due(&app.store.read().map_err(e)?, t, app.schedule_on).map_err(e)?;
    let busy = load_now().is_some_and(|l| l >= app.busy_load);
    let mut st = app.state.lock().unwrap();
    for d in due {
        if st.running.len() >= app.parallel {
            break;
        }
        // A state nobody uses: only while minime has room, and one a source at a time.
        if d.background && (busy || st.running.values().any(|(s, _, bg)| *bg && *s == d.area.source)) {
            continue;
        }
        if app.only.as_ref().is_some_and(|ids| !ids.contains(&d.area.id)) {
            continue;
        }
        if app.states.as_ref().is_some_and(|list| !d.area.state.is_some_and(|st| list.contains(&st))) {
            continue;
        }
        // Not the same area twice, not two areas of a source in one state (they'd read the same stores), and at most
        // `per_source` areas of a source.
        let same_source = st.running.values().filter(|(s, _, _)| *s == d.area.source).count();
        let same_state = st.running.values().any(|(s, a, _)| *s == d.area.source && a.is_some() && *a == d.area.state);
        if st.running.contains_key(&d.area.id) || same_source >= app.per_source || same_state || t.0 < st.not_before.get(&d.area.id).copied().unwrap_or(0) {
            continue;
        }
        st.running.insert(d.area.id, (d.area.source, d.area.state, d.background));
        let app = app.clone();
        let args_text = d.args.to_string();
        tokio::spawn(async move {
            let (source, id) = (d.area.source, d.area.id);
            // Its own task, so a panic inside comes back as an error here: the source is freed and the run marked
            // failed, instead of the source staying "running" and every later refresh of it waiting (2026-11-12 to 15:
            // a price-flag panic held Weedmaps, Leafly and Dutchie for three days).
            let task = { let app = app.clone(); tokio::spawn(async move { refresh_area(&app, d).await }) };
            let result = match task.await {
                Ok(r) => r,
                Err(join) => {
                    let why = join.try_into_panic().ok().and_then(|p| {
                        p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    });
                    let err = format!("the refresh panicked: {}", why.unwrap_or_else(|| "no message".into()));
                    if let Err(e) = mark_failed(&app.store, source, &args_text, &err) {
                        eprintln!("fetcherd: area {id}: couldn't mark its run failed: {e}");
                    }
                    Err(err)
                }
            };
            let mut st = app.state.lock().unwrap();
            st.running.remove(&id);
            match result {
                Ok(()) => {
                    st.not_before.remove(&id);
                    st.failed_in_a_row.remove(&id);
                    st.last_error = None;
                }
                Err(err) => {
                    let n = st.failed_in_a_row.entry(id).or_default();
                    *n += 1;
                    let wait = (RETRY_MS * 2i64.pow(*n - 1)).min(MAX_RETRY_MS);
                    st.not_before.insert(id, now().0 + wait);
                    eprintln!("fetcherd: area {id} ({}) failed: {err}", source.text());
                    st.last_error = Some(err);
                }
            }
        });
    }
    Ok(())
}

/// Runs still marked running were cut off by a stop (`markCutOff` in deploy/bun/start.ts). Their areas keep their old
/// last run, so they come due again.
fn mark_cut_off(store: &Store) -> Result<usize, store::Error> {
    let mut w = store.write()?;
    let mut n = 0;
    for mut run in w.recent_runs(usize::MAX)? {
        if w.text(run.status)?.as_deref() != Some("running") {
            continue;
        }
        let mut failures: Vec<Value> = serde_json::from_str(&w.text(run.failures)?.unwrap_or_default()).unwrap_or_default();
        failures.push(json!({ "store": "(whole run)", "error": "fetcherd restarted during the refresh" }));
        run.status = w.string("failed")?;
        run.finished_at = Some(now());
        run.failures = w.string(&Value::Array(failures).to_string())?;
        w.put_run(&run)?;
        n += 1;
    }
    w.commit()?;
    Ok(n)
}

/// The area's run still marked running, after its refresh task panicked (its source and args: a source runs several
/// areas at once).
fn mark_failed(store: &Store, source: Source, args: &str, err: &str) -> Result<(), store::Error> {
    let mut w = store.write()?;
    for mut run in w.recent_runs(50)? {
        if run.source != source || w.text(run.status)?.as_deref() != Some("running") || w.text(run.args)?.as_deref() != Some(args) {
            continue;
        }
        run.status = w.string("failed")?;
        run.finished_at = Some(now());
        run.failures = w.string(&json!([{ "store": "(whole run)", "error": err }]).to_string())?;
        w.put_run(&run)?;
    }
    w.commit()
}

/// The area's args as the refresh functions take them.
fn bbox_of(args: &Value) -> Option<sources::Bbox> {
    let n: Vec<f64> = args.get("bbox")?.as_str()?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (n.len() == 4).then(|| sources::Bbox { min_lat: n[0], min_lon: n[1], max_lat: n[2], max_lon: n[3] })
}

/// One area's refresh: its run report, the refresh, the flags after it, and the area's schedule.
async fn refresh_area(app: &App, d: schedule::Due) -> Result<(), String> {
    let e = |e: store::Error| e.to_string();
    let started = now();
    let args_text = d.args.to_string();
    let source = d.area.source;
    let in_state = d.args.get("inState").and_then(Value::as_str).and_then(model::State::parse);
    // A known area: this source has refreshed it before, so a new listing is a newly opened store.
    let (run_id, known_area) = {
        let mut w = app.store.write().map_err(e)?;
        let key = schedule::canonical(&args_text);
        let known = w.recent_runs(usize::MAX).map_err(e)?.iter().any(|r| {
            r.source == source
                && w.text(r.args).ok().flatten().is_some_and(|t| schedule::canonical(&t) == key)
                && w.text(r.status).ok().flatten().is_some_and(|s| s == "ok" || s == "partial")
        });
        let id = w.new_run_id().map_err(e)?;
        let run = model::Run {
            id, source, args: w.string(&args_text).map_err(e)?,
            trigger: w.string(if d.requested { "manual" } else { "schedule" }).map_err(e)?,
            started_at: started, finished_at: None, status: w.string("running").map_err(e)?,
            stores_total: 0, stores_ok: 0, stores_kept: 0, stores_failed: 0, items: 0,
            failures: w.string("[]").map_err(e)?, log: w.string("").map_err(e)?,
        };
        w.put_run(&run).map_err(e)?;
        w.commit().map_err(e)?;
        (id, known)
    };
    let skip = Some(d.skip_got_within_hours());
    let no_menus = d.args.get("noMenus").and_then(Value::as_bool).unwrap_or(false);
    let result = match source {
        Source::Leafly => {
            let args = store::run::LeaflyArgs {
                state: d.args.get("state").and_then(Value::as_str).map(str::to_owned),
                towns: d.args.get("towns").and_then(Value::as_str).map_or(vec![], |t| t.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect()),
                bbox: bbox_of(&d.args),
                in_state, no_menus, skip_got_within_hours: skip, stable_skip: !d.requested, known_area, inside_box: false,
            };
            store::run::leafly(&app.net, &app.store, &args).await
        }
        Source::Registry => match in_state {
            Some(st) => store::run::registry(&app.net, &app.store, st, known_area).await,
            None => Err("a license list needs inState".into()),
        },
        _ => match bbox_of(&d.args) {
            Some(bbox) => {
                let spread_minutes = d.spread_minutes(app.spread_minutes);
                let args = store::run::Args { bbox, in_state, no_menus, skip_got_within_hours: skip, stable_skip: !d.requested, known_area, spread_minutes };
                match source {
                    Source::Dutchie => store::run::dutchie(&app.net, &app.store, &args).await,
                    Source::Weedmaps => store::run::weedmaps(&app.net, &app.store, &args).await,
                    Source::Jane => store::run::jane(&app.net, &app.store, &args).await,
                    _ => store::run::websites(&app.net, &app.store, &args).await,
                }
            }
            None => Err("--bbox minLat,minLon,maxLat,maxLon is required".into()),
        },
    };
    let finished = now();
    let mut w = app.store.write().map_err(e)?;
    let (status, sum) = match &result {
        Ok(sum) => (sum.status(), Some(sum)),
        Err(_) => ("failed", None),
    };
    // The flags after a refresh: pins outside their state, and the price flags of the area's state.
    if result.is_ok() {
        store::flags::flag_pins_outside_state(&mut w).map_err(e)?;
        if let Some(st) = d.area.state {
            store::flags::flag_prices(&mut w, &[st], finished).map_err(e)?;
        }
    }
    let mut failures: Vec<Value> = sum.map_or(vec![], |s| s.failures.iter().map(|(store, error)| json!({ "store": store, "error": error })).collect());
    if let Err(err) = &result {
        failures.push(json!({ "store": "(whole run)", "error": err }));
    }
    let log = sum.map_or_else(
        || format!("FAILED: {}", result.as_ref().err().unwrap()),
        |s| format!("{}\n{} of {} menus the same as last time (not written again)", s.log.join("\n"), s.stores_same, s.stores_total),
    );
    let log: String = log.lines().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    if let Some(mut run) = w.run(run_id).map_err(e)? {
        run.finished_at = Some(finished);
        run.status = w.string(status).map_err(e)?;
        if let Some(s) = sum {
            (run.stores_total, run.stores_ok, run.stores_kept, run.stores_failed, run.items) =
                (s.stores_total as u32, s.stores_ok as u32, s.stores_kept as u32, s.stores_failed as u32, s.items as u32);
        }
        run.failures = w.string(&Value::Array(failures).to_string()).map_err(e)?;
        run.log = w.string(&log).map_err(e)?;
        w.put_run(&run).map_err(e)?;
    }
    if let Some(mut a) = w.area(d.area.id).map_err(e)? {
        if result.is_ok() {
            a.last_run_at = Some(finished);
            a.pass_requested_at = None;
        }
        a.requested_at = None;
        w.put_area(&a).map_err(e)?;
    }
    w.commit().map_err(e)?;
    result.map(|_| ())
}

/// Snapshot pruning, moving items long off their menus out of the way (`move_off`), and the daily backup: a compacted copy of the store (`mdb_copy -c`). Refreshes keep running during
/// the copy, since LMDB readers don't block the writer.
async fn housekeeping(app: Arc<App>) {
    let backups = std::env::var("POTHOLE_BACKUP_DIR").ok().map(std::path::PathBuf::from);
    loop {
        // The copy takes minutes, so it runs off the runtime's threads.
        let (app, backups) = (app.clone(), backups.clone());
        let _ = tokio::task::spawn_blocking(move || {
            let day = (now().0.div_euclid(86_400_000)) as i32;
            let pruned = app.store.write().and_then(|mut w| {
                let n = w.prune_snapshots(day - SNAPSHOT_DAYS)?;
                w.commit()?;
                Ok(n)
            });
            if let Err(err) = pruned {
                eprintln!("fetcherd: snapshot pruning failed: {err}");
            }
            move_off(&app.store);
            // LMDB's map doesn't grow by itself: a warning well before it fills, so it can be raised by hand.
            if let Ok((used, map)) = app.store.space()
                && used > map / 2
            {
                eprintln!("fetcherd: the store takes {} of its {} GB map: raise the map size", used >> 30, map >> 30);
            }
            if let Some(dir) = &backups
                && let Err(err) = backup(&app.store, dir)
            {
                eprintln!("fetcherd: backup failed: {err}");
            }
        })
        .await;
        tokio::time::sleep(HOUSEKEEPING).await;
    }
}

/// The price trend for each finished day, then WeedBuddy's medians once they're a week old.
async fn trend(app: Arc<App>) {
    tokio::time::sleep(TREND_FIRST).await;
    loop {
        let a = app.clone();
        let done = tokio::task::spawn_blocking(move || store::trend::run_due(&a.store, now(), &|line| eprintln!("fetcherd: {line}"))).await;
        match done {
            Ok(Ok(())) => {}
            Ok(Err(err)) => eprintln!("fetcherd: price trend: {err}"),
            Err(err) => eprintln!("fetcherd: price trend: {err}"),
        }
        if app.store.read().and_then(|r| store::trend::weedbuddy_due(&r, now())).unwrap_or(false) {
            match store::trend::load_weedbuddy(&app.net, &app.store, now()).await {
                Ok(line) => eprintln!("fetcherd: {line}"),
                Err(err) => eprintln!("fetcherd: price trend: {err}"),
            }
        }
        tokio::time::sleep(TREND_EVERY).await;
    }
}

/// The daily accuracy checks: 10 random stores and a town against fresh copies from their sources.
async fn accuracy(app: Arc<App>) {
    tokio::time::sleep(ACCURACY_FIRST).await;
    loop {
        let last = app.store.read().and_then(|r| r.accuracy_checks(1)).map(|c| c.first().map(|c| c.checked_at.0));
        match last {
            Ok(last) if last.is_none_or(|t| now().0 - t >= ACCURACY_EVERY_MS) => {
                let log = |line: &str| eprintln!("fetcherd: {line}");
                if let Err(err) = store::accuracy::run_checks(&app.net, &app.store, now(), app.states.as_deref(), &log).await {
                    eprintln!("fetcherd: accuracy checks failed: {err}");
                }
            }
            Ok(_) => {}
            Err(err) => eprintln!("fetcherd: accuracy checks: {err}"),
        }
        tokio::time::sleep(HOUSEKEEPING).await;
    }
}

/// The camera loads, once a day: a new Flock Finder snapshot when the last look is a week old, then each state with
/// stores (Joseph's first) gets its week-old OpenStreetMap squares fetched again.
async fn cameras(app: Arc<App>) {
    tokio::time::sleep(CAMERAS_FIRST).await;
    loop {
        if app.store.read().and_then(|r| store::cameras::suspected_due(&r, now())).unwrap_or(false) {
            match store::cameras::load_suspected(&app.net, &app.store, now()).await {
                Ok(line) => eprintln!("fetcherd: {line}"),
                Err(err) => eprintln!("fetcherd: suspected cameras: {err}"),
            }
        }
        let states: Vec<model::State> = match app.store.read() {
            Ok(r) => {
                let mut v: Vec<model::State> = model::State::all()
                    .filter(|st| app.states.as_ref().is_none_or(|l| l.contains(st)))
                    .filter(|st| r.stores_in(*st).is_ok_and(|s| !s.is_empty()))
                    .collect();
                v.sort_by_key(|st| !schedule::CORE_STATES.contains(&st.usps()));
                v
            }
            Err(err) => {
                eprintln!("fetcherd: cameras: {err}");
                vec![]
            }
        };
        for st in states {
            match store::cameras::load_state(&app.net, &app.store, st, now()).await {
                Ok(l) if l.fetched > 0 || l.failed > 0 => eprintln!(
                    "fetcherd: cameras {st}: {} of {} squares fetched ({} cameras), {} failed",
                    l.fetched, l.squares, l.cameras, l.failed
                ),
                Ok(_) => {}
                Err(err) => eprintln!("fetcherd: cameras {st}: {err}"),
            }
        }
        tokio::time::sleep(CAMERAS_EVERY).await;
    }
}

/// Items off their menus for `store::OFF_AFTER_DAYS` move out of the tables refreshes read, a batch to a write so
/// refreshes wait at most a moment for the writer.
fn move_off(store: &Store) {
    const BATCH: usize = 2_000;
    let before = model::Time(now().0 - store::OFF_AFTER_DAYS * 86_400_000);
    let (t, mut moved) = (std::time::Instant::now(), 0);
    loop {
        let done = store.write().and_then(|mut w| {
            let n = w.move_off(before, BATCH)?;
            w.commit()?;
            Ok(n)
        });
        match done {
            Ok((n, looked)) => {
                moved += n;
                if looked < BATCH {
                    break;
                }
            }
            Err(err) => {
                eprintln!("fetcherd: moving items off their menus out failed: {err}");
                break;
            }
        }
    }
    if moved > 0 {
        eprintln!("fetcherd: {moved} items off their menus for {} days moved out in {:.1} s", store::OFF_AFTER_DAYS, t.elapsed().as_secs_f64());
    }
}

/// A compacted copy when the newest is a day old: written under a temporary name, then renamed, then old ones pruned.
fn backup(store: &Store, dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut copies: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.ends_with(".mdb") || n.ends_with(".mdb.zst")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    copies.sort();
    if copies.last().is_some_and(|(t, _)| t.elapsed().unwrap_or_default() < BACKUP_EVERY) {
        return Ok(());
    }
    let stamp: String = normalize::deals::iso(now().0)[..16].replace(['-', ':', 'T'], "");
    let path = dir.join(format!("pothole-{stamp}.mdb.zst"));
    let zst_part = dir.join(format!("pothole-{stamp}.mdb.zst.part"));
    let t = std::time::Instant::now();
    // zstd at level 3 on two threads: a 2 GB slice of a backup came to 296 MB (2026-11-07). The compacted copy goes
    // straight into it, not to a file first.
    let compressed = (|| -> Result<(), String> {
        let file = std::fs::File::create(&zst_part).map_err(|e| e.to_string())?;
        let mut enc = zstd::stream::Encoder::new(std::io::BufWriter::new(file), 3).map_err(|e| e.to_string())?;
        enc.multithread(2).map_err(|e| e.to_string())?;
        store.copy_compacted_to(&mut enc).map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut enc.finish().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    })();
    if let Err(err) = compressed {
        let _ = std::fs::remove_file(&zst_part);
        return Err(format!("the backup: {err}"));
    }
    std::fs::rename(&zst_part, &path).map_err(|e| e.to_string())?;
    let mb = std::fs::metadata(&path).map_or(0, |m| m.len()) / 1_000_000;
    eprintln!("fetcherd: backup {} ({mb} MB) in {:.0} s", path.display(), t.elapsed().as_secs_f64());
    copies.push((std::time::SystemTime::now(), path));
    while copies.len() > BACKUPS_KEPT {
        let (_, old) = copies.remove(0);
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// A small status page on minime's own network: what's running, the last error, and the latest runs.
async fn status_page(app: Arc<App>, addr: String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(err) => {
            eprintln!("fetcherd: no status page on {addr}: {err}");
            return;
        }
    };
    loop {
        let Ok((mut sock, _)) = listener.accept().await else { continue };
        let mut buf = [0u8; 1024];
        let n = sock.read(&mut buf).await.unwrap_or(0);
        // "GET /run/5144" gives that run's failures and log; anything else, the status.
        let path = std::str::from_utf8(&buf[..n]).ok().and_then(|t| t.split_whitespace().nth(1)).unwrap_or("/");
        let body = match path.strip_prefix("/run/").and_then(|id| id.parse::<u32>().ok()) {
            Some(id) => run_json(&app, id),
            None => status_json(&app),
        };
        let body = body.unwrap_or_else(|err| json!({ "error": err })).to_string();
        let reply = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        let _ = sock.write_all(reply.as_bytes()).await;
    }
}

/// One run in full: its counts, failures (as stored, [{store, error}]) and its log's last 400 lines.
fn run_json(app: &App, id: u32) -> Result<Value, String> {
    let e = |e: store::Error| e.to_string();
    let r = app.store.read().map_err(e)?;
    let run = r.run(id).map_err(e)?.ok_or_else(|| format!("no run {id}"))?;
    let text = |s| r.text(s).ok().flatten().unwrap_or_default();
    let failures: Value = serde_json::from_str(&text(run.failures)).unwrap_or(Value::Null);
    Ok(json!({
        "id": run.id, "source": run.source.text(), "args": text(run.args), "trigger": text(run.trigger), "status": text(run.status),
        "started": normalize::deals::iso(run.started_at.0), "finished": run.finished_at.map(|t| normalize::deals::iso(t.0)),
        "stores": run.stores_total, "storesOk": run.stores_ok, "storesKept": run.stores_kept, "storesFailed": run.stores_failed,
        "items": run.items, "failures": failures, "log": text(run.log),
    }))
}

fn status_json(app: &App) -> Result<Value, String> {
    let e = |e: store::Error| e.to_string();
    let r = app.store.read().map_err(e)?;
    let (running, last_error) = {
        let st = app.state.lock().unwrap();
        (st.running.iter().map(|(a, (s, _, bg))| json!({ "source": s.text(), "area": a, "background": bg })).collect::<Vec<_>>(), st.last_error.clone())
    };
    let runs: Vec<Value> = r
        .recent_runs(20)
        .map_err(e)?
        .iter()
        .map(|run| json!({
            "id": run.id, "source": run.source.text(), "args": r.text(run.args).ok().flatten(),
            "status": r.text(run.status).ok().flatten(), "started": normalize::deals::iso(run.started_at.0),
            "finished": run.finished_at.map(|t| normalize::deals::iso(t.0)), "stores": run.stores_total, "items": run.items,
            "storesOk": run.stores_ok, "storesKept": run.stores_kept, "storesFailed": run.stores_failed,
        }))
        .collect();
    let counts = r.counts().map_err(e)?;
    let (used, map) = app.store.space().map_err(e)?;
    Ok(json!({
        "running": running, "lastError": last_error, "runs": runs,
        "store": { "stores": counts.stores, "items": counts.items, "prices": counts.prices, "bytes": used, "mapBytes": map },
    }))
}
