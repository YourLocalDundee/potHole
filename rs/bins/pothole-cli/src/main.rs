//! Hand runs: one area, one store, explain-search, migrate.
//!
//!   pothole-cli registry [ST ...]               states' license lists, to testdata/parity/registry-rs-<ST>.json.gz
//!   pothole-cli refresh SOURCE AREA DIR [ST]    one area's refresh into the store in DIR: dutchie, weedmaps, jane or
//!                                              websites with a BBOX, leafly with STATE[/TOWN,...], registry with ST into the LMDB store in DIR (the Rust fetcher)
//!   pothole-cli request AREA_ID DIR            asks fetcherd for one area's refresh now, as "Refresh now" does
//!   pothole-cli pack-diff OLD NEW               how big a zstd --patch-from delta is for each column of two state files
//!   pothole-cli tables DIR                     each table's rows and pages in the store, biggest first
//!   pothole-cli census DIR                     how much of the item tables is items on menus and how much off them
//!   pothole-cli rebuild FROM TO                a fresh, full-paged copy of the store (fetcherd and packd stopped)
//!   pothole-cli repack-all DIR                 packd builds every state's file again (after a change in how they're built)
//!   pothole-cli check-states DIR               checks packd's folder as a phone would: every hash, every delta applied
//!   pothole-cli repack FILE DIR OUT            a state file into a new store in DIR (`store::unpack`) and packed again
//!   pothole-cli trend DAY DIR                  one Central-time day's price trend (YYYY-MM-DD), worked out, as JSON lines
//!   pothole-cli weedbuddy DIR                  loads WeedBuddy's medians now, as fetcherd does weekly, and lists them
//!   pothole-cli weekdays DIR                   works out the day-of-week price patterns now, as fetcherd does daily
//!   pothole-cli reports FILE                   a state file's Reports numbers as JSON, in /api/stats's shapes
//!   pothole-cli probe                          which of net's clients each source answers (one request each, 5 s apart)
//!   pothole-cli capture SOURCE BBOX OUT.gz     a source's raw answers for an area, for the parity tests
//!                                              (dutchie, weedmaps, jane, leafly:STATE/TOWN, shopify:URL)
//!                                              (BBOX is minLat,minLon,maxLat,maxLon, as `npm run ingest` takes it)

use net::{Body, Net};
use store::View;
use serde_json::json;
use std::io::Write;
use std::time::Duration;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["probe"] => probe().await,
        ["get", url] => get_each(url).await,
        ["capture", source, bbox, out] => capture(source, bbox, out).await,
        ["migrate", dir] => migrate(dir),
        ["registry", rest @ ..] => registry(rest).await,
        ["dump", source, dir] => dump(source, dir),
        ["check-flags", st, at, dir] => check_flags(st, at, dir),
        ["flag", st, dir] => flag(st, dir),
        ["accuracy", dir] => accuracy(dir).await,
        ["jane-raw", store_id, name, dir] => jane_raw(store_id, name, dir).await,
        ["county-check", dir, rest @ ..] => {
            county_check(dir, rest.first().and_then(|n| n.parse().ok()).unwrap_or(5), rest.contains(&"all")).await
        }
        ["request", id, dir] => request(id, dir),
        ["clear-flags", prefix, dir] => clear_flags(prefix, dir),
        ["run", id, dir] => show_run(id, dir),
        ["merge", from, to, dir] => merge(Some((from, to)), None, dir),
        ["unmerge", from, dir] => merge(None, Some(from), dir),
        ["merges", dir] => merge(None, None, dir),
        ["trend", day, dir] => trend(day, dir),
        ["weedbuddy", dir] => weedbuddy(dir).await,
        ["weekdays", dir] => weekdays(dir),
        ["reports", file] => reports(file),
        ["sizes", file] => sizes(file),
        ["prices-tsv", file] => prices_tsv(file),
        ["delta-bench", from, to, levels @ ..] => delta_bench(from, to, levels),
        ["cameras", what, dir] => cameras(what, dir).await,
        ["pack", st, dir, out, rest @ ..] => pack_state(st, dir, out, rest.first().copied(), rest.get(1).copied()),
        ["pack-diff", old, new] => pack_diff(old, new),
        ["check-states", dir] => check_states(dir),
        ["repack", file, dir, out] => repack(file, dir, out),
        ["search", file, query, at, out] => search_file(file, query, at, out),
        ["searches", st, dir, rest @ ..] => searches(st, dir, rest.first().copied()),
        ["kept", st, dir] => kept(st, dir),
        ["tables", dir] => tables(dir),
        ["rebuild", from, to] => rebuild(from, to),
        ["repack-all", dir] => {
            let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            let mut w = store.write().expect("write");
            w.put_meta_text(store::REPACK_ALL_AT, &now.to_string()).expect("write");
            w.commit().expect("commit");
            println!("every state's file is built again by packd (one at a time; a state that comes out the same gets no new file)");
        }
        ["census", dir] => {
            let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            print!("{}", store.census(model::Time(now)).expect("census"));
        }
        ["areas", dir] => list_areas(dir),
        ["due", dir] => due(dir),
        ["pass", dir] => pass(dir),
        ["peek", url, pointers @ ..] => peek(url, pointers).await,
        ["ages", dir] => ages(dir),
        ["post", url, body] => post_each(url, body).await,
        ["stale-items", st, dir] => stale_items(st, dir),
        ["watch-snap", source, dir, out, count] => watch(source, Some(dir), out, Some(count)).await,
        ["watch-check", source, out] => watch(source, None, out, None).await,
        ["dutchie-try", bbox, skip, count] => dutchie_try(bbox, skip, count).await,
        ["dutchie-pace", bbox, per, paces @ ..] => dutchie_pace(bbox, per, paces).await,
        ["pace", source, dir, per, paces @ ..] => pace(source, dir, per, paces).await,
        ["drop-menus", source, dir] => drop_menus(source, dir),
        ["enable", source, on @ ("on" | "off"), dir] => enable(source, *on == "on", dir),
        ["coverage", source, dir] => coverage(source, dir),
        ["sponsor-stats", id, dir, rest @ ..] => sponsor_stats(id, dir, rest.first().copied()),
        ["set-area", id, hours, args, dir] => set_area(id, hours, args, dir),
        ["bench", file, queries, at, out_dir] => bench(file, queries, at, out_dir),
        ["keycheck", file] => keycheck(file),
        ["refresh", source @ ("dutchie" | "weedmaps" | "jane" | "websites" | "leafly" | "registry"), area, dir, rest @ ..] => {
            refresh(source, area, dir, rest).await
        }
        _ => {
            eprintln!("usage: pothole-cli probe | get URL | capture SOURCE BBOX OUT.gz | migrate LMDB_DIR < pg_restore output | registry [ST ...] | clear-flags PREFIX LMDB_DIR | refresh SOURCE AREA LMDB_DIR [IN_STATE]");
            std::process::exit(2);
        }
    }
}

/// One refresh's report: its counts, failures and log, as fetcherd kept them.
fn show_run(id: &str, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let r = store.read().expect("read");
    let run = r.run(id.parse().expect("a run id")).expect("read").unwrap_or_else(|| panic!("no run {id}"));
    let t = |s| r.text(s).ok().flatten().unwrap_or_default();
    println!(
        "run {} {} {} ({}): stores {} total, {} ok, {} kept, {} failed; {} items\nargs {}\nfailures {}\n{}",
        run.id, run.source.text(), t(run.status), t(run.trigger), run.stores_total, run.stores_ok, run.stores_kept, run.stores_failed,
        run.items, t(run.args), t(run.failures), t(run.log)
    );
}

/// Takes every store flag starting with PREFIX off every store (such as "OMMA ", the license check's flags, which
/// Joseph doesn't want: 2026-11-06). Writes beside a running fetcherd.
fn clear_flags(prefix: &str, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let mut w = store.write().expect("write");
    let mut n = 0;
    for (id, f) in w.all_flags().expect("flags") {
        if f.starts_with(prefix) {
            w.remove_flag(id, &f).expect("write");
            n += 1;
        }
    }
    w.commit().expect("commit");
    println!("{n} flags starting with {prefix:?} removed");
}

/// Marks an area asked for, so fetcherd's next tick runs it ahead of the schedule. LMDB lets this process write beside
/// a running fetcherd.
fn request(id: &str, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let id: u32 = id.parse().expect("an area id");
    let mut w = store.write().expect("write");
    let mut a = w.area(id).expect("read").unwrap_or_else(|| panic!("no area {id}"));
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    a.requested_at = Some(model::Time(at));
    w.put_area(&a).expect("write");
    w.commit().expect("commit");
    println!("area {id} ({}) asked for", a.source.text());
}

/// The Products screen's merges by hand: `merge FROM TO` makes product key FROM the same product as TO, `unmerge FROM`
/// undoes it, and `merges` lists them. packd builds every state's file again after a change.
fn trend(day: &str, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let day: jiff::civil::Date = day.parse().expect("a day as YYYY-MM-DD");
    let t = std::time::Instant::now();
    let rows = store.read().and_then(|r| store::trend::day_rows(&r, store::trend::day_number(day))).expect("the trend");
    for (st, cat, d) in rows {
        let row = json!({
            "state": st.map_or("US", model::State::usps), "category": store::trend::CATEGORIES[cat as usize],
            "items": d.items, "up": d.up, "down": d.down, "log_paid": d.log_paid, "log_shelf": d.log_shelf,
        });
        println!("{row}");
    }
    eprintln!("{day} in {:.1} s", t.elapsed().as_secs_f64());
}

fn weekdays(dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let now = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let w = store.read().and_then(|r| store::trend::weekdays(&r, now)).expect("the patterns");
    let mut wr = store.write().expect("write");
    wr.put_meta_text("weekdays", &w.to_string()).expect("write");
    wr.commit().expect("commit");
    println!("{w}");
}

/// A state file's Reports section, in the shapes `/api/stats` and `/api/price-index` give.
/// Where a state file's bytes go: each column's bytes as stored, and zstd-compressed on its own (level 19, as the
/// downloads are), largest first, for the size work (PLAN-REWRITE.md "State file format").
/// Every price of a state file as a tab-separated line, for looking over sizes across the whole country: store,
/// city, source, type, subtype, form, infused, name, brand, tier, label, grams, the size's source, price, price per
/// gram, THC, its unit, THC mg, price per 100 mg, the source's flags and potHole's (each joined with " ; "), the
/// item's page and the source's id for it.
/// Each zstd level's delta from one state file to the next: bytes and seconds (how packd's levels were chosen).
fn delta_bench(from: &str, to: &str, levels: &[&str]) {
    let read = |f: &str| {
        let raw = std::fs::read(f).expect("can't read the state file");
        if f.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw }
    };
    let (a, b) = (read(from), read(to));
    let workers: u32 = std::env::var("WORKERS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    for l in levels {
        let level: i32 = l.parse().expect("a level");
        let t = std::time::Instant::now();
        let d = pack::delta(&a, &b, level, workers).expect("delta");
        let made = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        assert_eq!(pack::apply_delta(&a, &d).expect("apply"), b);
        println!("level {level:>2}: {:>9} bytes, made in {made:6.1} s, applied in {:.2} s", d.len(), t.elapsed().as_secs_f64());
    }
}

fn prices_tsv(file: &str) {
    use std::io::Write;
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("a state file");
    let s = &f.strings;
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let num = |x: f64| if x.is_nan() { String::new() } else { format!("{x}") };
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    for pr in 0..f.prices.item.len() {
        let it = f.prices.item[pr].to_native() as usize;
        let st = f.items.store[it].to_native() as usize;
        let flags = |run: &pack::ArchivedRun| {
            let (a, n) = (run.start.to_native() as usize, run.len.to_native() as usize);
            (a..a + n).map(|i| clean(s.get(f.flags[i].to_native()))).collect::<Vec<_>>().join(" ; ")
        };
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            clean(s.get(f.stores.name[st].to_native())),
            clean(s.get(f.stores.city[st].to_native())),
            model::Source::from_code(f.items.source[it]).map_or("", |x| x.text()),
            model::ProductType::from_code(f.items.product_type[it]).map_or("", |x| x.text()),
            clean(s.get(f.items.subtype[it].to_native())),
            model::Form::from_code(f.items.form[it]).map_or("", |x| x.text()),
            f.items.infused[it],
            clean(s.get(f.items.name[it].to_native())),
            clean(s.get(f.items.brand[it].to_native())),
            f.prices.tier[pr],
            clean(s.get(f.prices.label[pr].to_native())),
            num(f.prices.weight_g(pr)),
            clean(s.get(f.prices.weight_source[pr].to_native())),
            num(f.prices.price(pr)),
            num(f.prices.price_per_g(pr)),
            num(f.items.thc[it].to_native()),
            model::PotencyUnit::from_code(f.items.thc_unit[it]).map_or("", |x| x.text()),
            num(f.items.thc_mg[it].to_native()),
            num(f.prices.price_per_100mg(pr)),
            flags(&f.prices.flags[pr]),
            flags(&f.prices.auto_flags[pr]),
            f.item_url(it).map(|u| clean(&u)).unwrap_or_default(),
            clean(s.get(f.items.source_item_id[it].to_native())),
        );
    }
}

fn sizes(file: &str) {
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("a state file");
    fn b<T>(v: &[T]) -> &[u8] {
        // The archived columns are plain little-endian numbers laid out in the mapped file.
        unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
    }
    let mut cols: Vec<(String, &[u8])> = Vec::new();
    macro_rules! col {
        ($group:literal, $owner:expr, $($field:ident),+) => {
            $( cols.push((format!("{}.{}", $group, stringify!($field)), b($owner.$field.as_slice()))); )+
        };
    }
    col!("stores", f.stores, id, name, address, city, zip, phone, lat_e6, lon_e6, lat, lon, hours, closed_days, timezone,
        license, license_number, services, website, flags, listings, events, deals, menu_items, items);
    col!("items", f.items, id, store, source, source_item_id, name, brand, brand_lower, product_type, kind, subtype, strain,
        strain_source, form, infused, license, thc, thc_unit, thca, thc_mg, cbd, cbd_unit, item_url_head, item_url,
        image_url_head, image_url, fetched_at,
        deal_title, deal_kind, product_key, flower_kind, shelf, terpenes, prices);
    col!("prices", f.prices, item, tier, price, original, on_sale, label, weight_g, weight_source, price_per_g,
        price_per_100mg, flags, auto_flags, stock, tracked_since, min30, max30, sale_since, history, group);
    col!("file", f, spans, listings, deals, events, flags, terpenes, order, grid, history_at, history_price, history_sale,
        tax, cameras, suspected);
    cols.push(("strings.blob".into(), b(f.strings.blob.as_slice())));
    cols.push(("strings.ends".into(), b(f.strings.ends.as_slice())));
    cols.push(("text.words".into(), b(f.text.words.blob.as_slice())));
    cols.push(("text.starts".into(), b(f.text.starts.as_slice())));
    cols.push(("text.texts".into(), b(f.text.texts.as_slice())));
    let mut rows: Vec<(String, usize, usize)> =
        cols.iter().map(|(n, d)| (n.clone(), d.len(), zstd::encode_all(*d, 19).map_or(0, |z| z.len()))).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.2));
    let whole = zstd::encode_all(&raw[..], 19).map_or(0, |z| z.len());
    let (all, allz) = rows.iter().fold((0, 0), |(a, z), r| (a + r.1, z + r.2));
    println!("{file}: {:.1} MB, {:.1} MB zstd 19 as one; the columns below {:.1} MB, {:.1} MB compressed each on its own",
        raw.len() as f64 / 1e6, whole as f64 / 1e6, all as f64 / 1e6, allz as f64 / 1e6);
    println!("{:<24} {:>10} {:>10} {:>6}", "column", "MB", "MB zstd", "share");
    for (n, a, z) in rows.iter().filter(|r| r.1 > 0) {
        println!("{n:<24} {:>10.2} {:>10.2} {:>5.1}%", *a as f64 / 1e6, *z as f64 / 1e6, 100.0 * *z as f64 / allz.max(1) as f64);
    }
    // What the string table holds, by the column that points at it (a string used by several counts for the first).
    let mut seen = vec![false; f.strings.ends.len()];
    let mut by: Vec<(&str, usize, usize)> = Vec::new();
    let len = |id: u32| -> usize {
        let i = id as usize;
        let end = f.strings.ends[i].to_native() as usize;
        let start = if i == 0 { 0 } else { f.strings.ends[i - 1].to_native() as usize };
        end - start
    };
    macro_rules! strs {
        ($label:literal, $col:expr) => {{
            let (mut n, mut total) = (0, 0);
            for id in $col.iter() {
                let id = id.to_native();
                if id != pack::NONE && (id as usize) < seen.len() && !seen[id as usize] {
                    seen[id as usize] = true;
                    n += 1;
                    total += len(id);
                }
            }
            by.push(($label, n, total));
        }};
    }
    strs!("items.item_url_head", f.items.item_url_head);
    strs!("items.item_url", f.items.item_url);
    strs!("items.image_url_head", f.items.image_url_head);
    strs!("items.image_url", f.items.image_url);
    strs!("items.name", f.items.name);
    strs!("items.product_key", f.items.product_key);
    strs!("items.source_item_id", f.items.source_item_id);
    strs!("items.deal_title", f.items.deal_title);
    strs!("items.brand", f.items.brand);
    strs!("items.brand_lower", f.items.brand_lower);
    strs!("items.subtype", f.items.subtype);
    strs!("prices.label", f.prices.label);
    strs!("prices.weight_source", f.prices.weight_source);
    strs!("stores.name", f.stores.name);
    strs!("stores.address", f.stores.address);
    strs!("stores.website", f.stores.website);
    let rest: usize = (0..seen.len()).filter(|i| !seen[*i]).map(|i| len(i as u32)).sum();
    by.sort_by_key(|r| std::cmp::Reverse(r.2));
    println!("\nstrings.blob by what uses it:");
    for (n, c, t) in by {
        println!("{n:<24} {c:>9} strings {:>8.2} MB", t as f64 / 1e6);
    }
    println!("{:<24} {:>9} strings {:>8.2} MB", "other", seen.iter().filter(|x| !**x).count(), rest as f64 / 1e6);
    // A few item links from each source, to see how they're made.
    let mut shown = [0u8; 8];
    for i in 0..f.items.id.len() {
        let src = f.items.source[i] as usize;
        let url = f.item_url(i).unwrap_or_default();
        if src < shown.len() && shown[src] < 3 && !url.is_empty() {
            shown[src] += 1;
            let sid = f.strings.opt(f.items.source_item_id[i].to_native()).unwrap_or("");
            let store_url = f.listings.iter().find(|l| l.source == f.items.source[i]).map_or("", |l| f.strings.opt(l.menu_url.to_native()).unwrap_or(""));
            println!("source {src}: {url}  (source item id {sid}; a menu url {store_url})");
        }
    }
}

fn reports(file: &str) {
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("a state file");
    let s = &f.strings;
    let r = &f.reports;
    let st = model::State::from_code(f.state).map_or("", model::State::usps);
    let iso = |ms: i64| if ms == pack::NO_TIME { serde_json::Value::Null } else { json!(normalize::deals::iso(ms)) };
    let num = |x: f64| if x.is_nan() { serde_json::Value::Null } else { json!(x) };
    let medians: Vec<_> = r.medians.iter().map(|m| {
        let city = m.city.to_native();
        json!({
            "state": st, "city": s.opt(city).unwrap_or(""),
            "product_type": model::ProductType::from_code(m.product_type).map(model::ProductType::text),
            "weight_g": m.weight_g.to_native(), "median_ppg": m.median_ppg.to_native(), "prices": m.prices.to_native(),
            "stores": m.stores.to_native(), "state_total": u8::from(city == pack::NONE),
        })
    }).collect();
    let compare: Vec<_> = r.compare.iter().map(|c| {
        let sample = c.sample.to_native();
        let as_of = jiff::Timestamp::from_millisecond(c.as_of.to_native()).map(|t| t.to_string()[..10].to_owned()).unwrap_or_default();
        json!({
            "state": st, "city": s.opt(c.city.to_native()).unwrap_or(""), "theirs": c.theirs.to_native(),
            "sample": if sample < 0 { serde_json::Value::Null } else { json!(sample) }, "as_of": as_of,
            "ours": c.ours.to_native(), "prices": c.prices.to_native(), "stores": c.stores.to_native(),
        })
    }).collect();
    let weekdays: Vec<_> = r.weekdays.iter().map(|d| json!({
        "dow": d.dow, "drops": d.drops.to_native(), "rises": d.rises.to_native(), "sales_started": d.sales_started.to_native(),
        "avg_change_pct": num(d.avg_change_pct.to_native()),
    })).collect();
    let events: Vec<_> = r.events.iter().map(|e| json!({
        "kind": s.get(e.kind.to_native()), "detail": s.opt(e.detail.to_native()), "at": iso(e.at.to_native()),
        "store_id": e.store_id.to_native(), "store_name": s.opt(e.store_name.to_native()), "city": s.opt(e.city.to_native()),
    })).collect();
    let counts: serde_json::Map<String, serde_json::Value> = r.store_counts.iter()
        .filter_map(|x| model::State::from_code(x.0).map(|st| (st.usps().to_owned(), json!(x.1.to_native()))))
        .collect();
    let trend: Vec<_> = r.trend.iter().map(|t| json!({
        "day": store::trend::date_of(t.day.to_native()).to_string(), "state": if t.us { "US" } else { st },
        "category": store::trend::CATEGORIES[t.category as usize], "items": t.items.to_native(), "up": t.up.to_native(),
        "down": t.down.to_native(), "log_paid": t.log_paid.to_native(), "log_shelf": t.log_shelf.to_native(),
    })).collect();
    let out = json!({
        "state": st, "medians": medians, "weedbuddy": compare, "weekdays": weekdays,
        "tracking": { "since": iso(r.tracked_since.to_native()), "changes": r.changes.to_native() },
        "events": events, "storeCounts": counts, "trend": trend,
    });
    println!("{out}");
}

async fn weedbuddy(dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let net = Net::new().expect("client");
    let now = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    eprintln!("{}", store::trend::load_weedbuddy(&net, &store, now).await.unwrap_or_else(|e| e));
    for (source, st, city, size, m) in store.read().and_then(|r| r.outside_medians()).expect("medians") {
        let as_of = jiff::Timestamp::from_millisecond(m.as_of.0).map(|t| t.to_string()[..10].to_owned()).unwrap_or_default();
        println!("{}", json!({ "source": source, "state": st.usps(), "city": city, "size": size, "median": m.median, "sample": m.sample, "as_of": as_of }));
    }
}

fn merge(merge: Option<(&str, &str)>, unmerge: Option<&str>, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let at = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let mut w = store.write().expect("write");
    if let Some((from, to)) = merge {
        let target = w.merge_products(from, to, at).unwrap_or_else(|e| panic!("{e}"));
        println!("{from} is now part of {target}");
    } else if let Some(from) = unmerge {
        println!("{}", if w.unmerge_product(from, at).expect("write") { "merge undone" } else { "no merge from that key" });
    } else {
        for (from, to, when) in w.merges().expect("read") {
            println!("{from} -> {to} ({})", jiff::Timestamp::from_millisecond(when.0).map_or(String::new(), |t| t.to_string()));
        }
    }
    w.commit().expect("commit");
}

/// One round of the daily accuracy checks, written to the store as fetcherd would.
async fn accuracy(dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let net = Net::new().expect("clients");
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let log = |l: &str| println!("{l}");
    store::accuracy::run_checks(&net, &store, model::Time(at), None, &log).await.expect("checks");
}

/// Jane's raw products whose name has NAME, at one store (potHole's id): to see what a price came from.
async fn jane_raw(store_id: &str, name: &str, dir: &str) {
    use store::View;
    let net = Net::new().expect("clients");
    let id: u32 = store_id.parse().expect("potHole's store id");
    let db = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let sid = db.read().unwrap().listings_of(model::Source::Jane).unwrap().into_iter().find(|(_, l)| l.store_id == id).expect("no Jane listing").0;
    let store_id = sid.as_str();
    let search = sources::jane::settings(&net).await.expect("settings");
    let raw = serde_json::json!({ "objectID": store_id });
    let products = sources::jane::fetch_menu(&net, &search, &raw).await.expect("menu");
    let want = name.to_lowercase();
    for p in products.iter().filter(|p| p["name"].as_str().is_some_and(|n| n.to_lowercase().contains(&want))) {
        let keep: serde_json::Map<String, serde_json::Value> = p.as_object().unwrap().iter()
            .filter(|(k, v)| (k.contains("price") || k.contains("special") || k == &"name" || k.contains("weight") || k == &"kind") && !v.is_null())
            .map(|(k, v)| (k.clone(), v.clone())).collect();
        println!("{}", serde_json::Value::Object(keep));
        for it in [sources::jane::normalize_item(p, &raw, None)] {
            for t in &it.prices {
                println!("  -> tier {} ${} was {:?} {:?} g", t.tier, t.price, t.original_price, t.weight_g);
            }
        }
    }
}

/// One random store in each of N (5) random counties of every lower-48 state, each checked against a fresh copy of its
/// menu (`store::accuracy::county_check`); a line a store as it goes.
async fn county_check(dir: &str, counties: usize, all_states: bool) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let net = Net::new().expect("clients");
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let log = |l: &str| println!("{l}");
    store::accuracy::county_check(&net, &store, counties, all_states, at, model::Time(at), &log).await.expect("checks");
}

/// A state's camera squares (`cameras OK DIR`), or the Flock Finder snapshot (`cameras suspected DIR`).
async fn cameras(what: &str, dir: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let net = Net::new().expect("clients");
    let at = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let t = std::time::Instant::now();
    if what == "suspected" {
        println!("{}", store::cameras::load_suspected(&net, &store, at).await.expect("load"));
    } else {
        let st = model::State::parse(what).expect("a state code or suspected");
        let l = store::cameras::load_state(&net, &store, st, at).await.expect("load");
        println!("{st}: {} of {} squares fetched ({} cameras), {} failed", l.fetched, l.squares, l.cameras, l.failed);
    }
    println!("in {:.0} s", t.elapsed().as_secs_f64());
}

/// A state file loaded into an empty store and packed again at the same time and sequence, on itself as the base: the
/// check that the phone's backup refresh starts from what the file had.
fn repack(file: &str, dir: &str, out: &str) {
    let raw = std::fs::read(file).expect("can't read the file");
    let raw = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("a state file");
    let st = model::State::from_code(f.state).expect("a state");
    let store = store::Store::open(std::path::Path::new(dir), 64 << 30).expect("the store");
    let t = std::time::Instant::now();
    let mut w = store.write().expect("write");
    let loaded = store::unpack::load(&mut w, f).expect("load");
    w.commit().expect("commit");
    println!("loaded {loaded:?} in {:.1} s", t.elapsed().as_secs_f64());
    let t = std::time::Instant::now();
    let at = model::Time(f.built_at.to_native());
    let mut new = store::packing::build(&store.read().expect("read"), st, f.seq.to_native(), at, Some(f)).expect("build");
    store::unpack::keep_us_reports(&mut new, f);
    let written = pack::write(&new).expect("write");
    std::fs::write(out, &written).expect("out");
    println!("packed {:.1} MB in {:.1} s (the file was {:.1} MB)", written.len() as f64 / 1e6, t.elapsed().as_secs_f64(), raw.len() as f64 / 1e6);
}

/// A state file from the store (`pack OK DIR OUT [AT]`), as of AT (an ISO time) or now; prints its sizes.
/// packd's folder as a phone sees it: each download matches its hash in index.json, the full file opens, and each
/// delta applied to the file it starts from gives the newest file exactly.
fn check_states(dir: &str) {
    use sha2::Digest;
    let root = std::path::Path::new(dir);
    let hash = |b: &[u8]| format!("{:x}", sha2::Sha256::digest(b));
    let index: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("index.json")).expect("no index.json")).expect("index.json");
    let mut ok = true;
    for (st, e) in index["states"].as_object().expect("states") {
        let want = e["packSha256"].as_str().unwrap_or_default();
        let read = |file: &str, sha: &str| -> Result<Vec<u8>, String> {
            let b = std::fs::read(root.join(file)).map_err(|err| format!("{file}: {err}"))?;
            if hash(&b) != sha {
                return Err(format!("{file}: the hash isn't the one index.json lists"));
            }
            Ok(b)
        };
        let full = read(e["full"]["file"].as_str().unwrap_or_default(), e["full"]["sha256"].as_str().unwrap_or_default())
            .and_then(|z| zstd::decode_all(&z[..]).map_err(|err| err.to_string()));
        match &full {
            Ok(raw) if hash(raw) == want && pack::open(&pack::aligned(raw)).is_ok() => {
                println!("{st} {}: full file ok ({:.1} MB)", e["seq"], e["full"]["bytes"].as_f64().unwrap_or(0.0) / 1e6)
            }
            Ok(_) => {
                ok = false;
                println!("{st}: the full file doesn't open or isn't the listed file");
            }
            Err(err) => {
                ok = false;
                println!("{st}: {err}");
            }
        }
        for d in e["deltas"].as_array().into_iter().flatten() {
            let from = d["from"].as_u64().unwrap_or_default();
            let older = std::fs::read(root.join(st).join(format!("full-{from}.pack.zst"))).map_err(|err| err.to_string())
                .and_then(|z| zstd::decode_all(&z[..]).map_err(|err| err.to_string()));
            let result = older.and_then(|older| {
                let delta = read(d["file"].as_str().unwrap_or_default(), d["sha256"].as_str().unwrap_or_default())?;
                let t = std::time::Instant::now();
                let new = pack::apply_delta(&older, &delta).map_err(|err| err.to_string())?;
                Ok((new, t.elapsed().as_secs_f64()))
            });
            match result {
                Ok((new, secs)) if hash(&new) == want => {
                    println!("  delta from {from}: ok ({:.2} MB, applied in {secs:.1} s)", d["bytes"].as_f64().unwrap_or(0.0) / 1e6)
                }
                Ok(_) => {
                    ok = false;
                    println!("  delta from {from}: gives a different file");
                }
                Err(err) => {
                    ok = false;
                    println!("  delta from {from}: {err}");
                }
            }
        }
    }
    std::process::exit(if ok { 0 } else { 1 });
}

/// Where a delta's bytes come from: each column of NEW compressed against the same column of OLD (zstd level 3, the
/// old column as the reference prefix, as `zstd --patch-from` does), beside the column compressed on its own.
fn pack_diff(old: &str, new: &str) {
    let read = |p: &str| {
        let bytes = pack::aligned(&std::fs::read(p).expect("can't read the file"));
        rkyv::deserialize::<pack::StateFile, rkyv::rancor::Error>(pack::open(&bytes).expect("a state file")).expect("read")
    };
    let (a, b) = (read(old), read(new));
    let patch = |reference: &[u8], data: &[u8]| -> usize {
        let mut enc = zstd::stream::Encoder::with_ref_prefix(Vec::new(), 3, reference).expect("zstd");
        let log = (usize::BITS - reference.len().max(data.len()).max(1024).leading_zeros()).clamp(10, 30);
        enc.long_distance_matching(true).expect("zstd");
        enc.window_log(log).expect("zstd");
        enc.write_all(data).expect("zstd");
        enc.finish().expect("zstd").len()
    };
    let mut rows: Vec<(String, usize, usize, usize)> = Vec::new();
    macro_rules! cols {
        ($($($p:ident).+),* $(,)?) => {$(
            let one = |f: &pack::StateFile| {
                let mut o = pack::StateFile::default();
                o.$($p).+ = f.$($p).+.clone();
                pack::write(&o).expect("write")
            };
            let (x, y) = (one(&a), one(&b));
            rows.push((stringify!($($p).+).replace(' ', ""), y.len(), zstd::bulk::compress(&y, 3).expect("zstd").len(), patch(&x, &y)));
        )*};
    }
    cols!(
        strings.blob, strings.ends,
        stores.id, stores.name, stores.address, stores.city, stores.zip, stores.phone, stores.lat_e6, stores.lon_e6,
        stores.lat, stores.lon, stores.hours, stores.closed_days, stores.timezone, stores.license, stores.license_number,
        stores.services, stores.website, stores.flags, stores.listings, stores.events, stores.deals, stores.menu_items,
        stores.items,
        items.id, items.store, items.source, items.source_item_id, items.name, items.brand, items.brand_lower,
        items.product_type, items.kind, items.subtype, items.strain, items.strain_source, items.form, items.infused,
        items.license, items.thc, items.thc_unit, items.thca, items.thc_mg, items.cbd, items.cbd_unit, items.item_url_head,
        items.item_url, items.image_url_head, items.image_url, items.fetched_at, items.deal_title, items.deal_kind, items.product_key, items.flower_kind,
        items.shelf, items.terpenes, items.prices,
        prices.item, prices.tier, prices.price, prices.original, prices.on_sale, prices.label, prices.weight_g,
        prices.weight_source, prices.price_per_g, prices.price_per_100mg, prices.flags, prices.auto_flags, prices.stock,
        prices.tracked_since, prices.min30, prices.max30, prices.sale_since, prices.group,
        spans, listings, deals, events, flags, terpenes, order, grid, tax, outline, cameras, suspected,
    );
    rows.sort_by_key(|r| std::cmp::Reverse(r.3));
    let total: usize = rows.iter().map(|r| r.3).sum();
    println!("{:<26} {:>10} {:>10} {:>10}", "column", "bytes", "zstd -3", "delta");
    for (name, len, alone, delta) in &rows {
        println!("{name:<26} {len:>10} {alone:>10} {delta:>10}");
    }
    println!("deltas added up: {total} bytes; {} -> {} items, {} -> {} prices", a.items.id.len(), b.items.id.len(), a.prices.item.len(), b.prices.item.len());
}

fn pack_state(st: &str, dir: &str, out: &str, at: Option<&str>, base: Option<&str>) {
    let st = model::State::parse(st).expect("a state code");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let at = at.map_or(model::Time(now), |a| store::save::parse_time(a).expect("an ISO time"));
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let t = std::time::Instant::now();
    let r = store.read().expect("read");
    let base = base.map(|p| pack::aligned(&std::fs::read(p).expect("can't read the base file")));
    let base = base.as_deref().map(|b| pack::open(b).expect("a state file"));
    let file = store::packing::build(&r, st, base.map_or(1, |b| b.seq.to_native() + 1), at, base).expect("build");
    let built = t.elapsed().as_secs_f64();
    let bytes = pack::write(&file).expect("write");
    std::fs::write(out, &bytes).expect("can't write the file");
    // Where the bytes go: each part on its own.
    let part = |name: &str, f: &dyn Fn(&mut pack::StateFile)| {
        let mut one = pack::StateFile::default();
        f(&mut one);
        println!("  {name}: {:.1} MB", pack::write(&one).map_or(0, |b| b.len()) as f64 / 1e6);
    };
    part("strings", &|o| o.strings = file.strings.clone());
    part("stores", &|o| o.stores = file.stores.clone());
    part("items", &|o| o.items = file.items.clone());
    part("prices", &|o| o.prices = file.prices.clone());
    part("order", &|o| o.order = file.order.clone());
    part("flags, terpenes, deals, listings, events", &|o| {
        o.flags = file.flags.clone();
        o.terpenes = file.terpenes.clone();
        o.deals = file.deals.clone();
        o.listings = file.listings.clone();
        o.events = file.events.clone();
    });
    part("outline, cameras", &|o| {
        o.outline = file.outline.clone();
        o.cameras = file.cameras.clone();
        o.suspected = file.suspected.clone();
    });
    let t = std::time::Instant::now();
    let zst = zstd::encode_all(&bytes[..], 19).expect("zstd");
    std::fs::write(format!("{out}.zst"), &zst).expect("can't write the .zst");
    println!(
        "{st}: {} stores, {} items, {} prices, {} deals, {} cameras; {:.1} MB, {:.1} MB zstd -19; built in {built:.1} s, compressed in {:.1} s",
        file.stores.id.len(), file.items.id.len(), file.prices.item.len(), file.deals.len(), file.cameras.len() + file.suspected.len(),
        bytes.len() as f64 / 1e6, zst.len() as f64 / 1e6, t.elapsed().as_secs_f64()
    );
}

/// A search on a state file (`search FILE QUERY.json AT OUT.json`): the search API's body, at an ISO time.
/// A sponsored store's numbers for the last `days` (30): each day's times shown and tapped, then the totals.
fn sponsor_stats(id: &str, dir: &str, days: Option<&str>) {
    use store::View;
    let id: u32 = id.parse().expect("a store id");
    let days: u32 = days.and_then(|d| d.parse().ok()).unwrap_or(30);
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let r = store.read().expect("read");
    let today = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() / 86_400_000) as u32;
    let name = r.store(id).ok().flatten().and_then(|s| r.text(s.name).ok().flatten()).unwrap_or_default();
    let rows = r.sponsor_stats(id, today.saturating_sub(days)).expect("stats");
    println!("{name} (store {id}), sponsored spot, last {days} days");
    let (mut s, mut t) = (0u64, 0u64);
    for (d, shown, tapped) in &rows {
        println!("{}	shown {shown}	tapped {tapped}", normalize::deals::iso(*d as i64 * 86_400_000).get(..10).unwrap_or(""));
        s += *shown as u64;
        t += *tapped as u64;
    }
    println!("total	shown {s}	tapped {t}");
}

/// One source by state: stores it lists, menus potHole shows from it, and of those the stores no other source lists.
fn coverage(source: &str, dir: &str) {
    use store::View;
    let src = model::Source::from_ingest_name(source).expect("a source");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let r = store.read().expect("read");
    let mut by: std::collections::BTreeMap<String, (u32, u32, u32, u64)> = Default::default();
    for (_, l) in r.listings_of(src).expect("listings") {
        let Some(st) = r.store(l.store_id).ok().flatten() else { continue };
        let state = st.state.map_or("-".to_string(), |s| s.usps().to_string());
        let e = by.entry(state).or_default();
        e.0 += 1;
        let live = r.items_of_source(l.store_id, src).map(|v| v.iter().filter(|(_, i)| i.removed_at.is_none()).count()).unwrap_or(0);
        if live > 0 {
            e.1 += 1;
            e.3 += live as u64;
            let others = r.sources_of(l.store_id).map(|v| v.iter().filter(|(_, x)| x.source != src).count()).unwrap_or(0);
            if others == 0 {
                e.2 += 1;
            }
        }
    }
    println!("state	listed	menus shown	only this source	items");
    for (st, (n, m, only, items)) in by {
        println!("{st}	{n}	{m}	{only}	{items}");
    }
}

/// Turns every refresh area of a source on or off (store websites off, 2026-11-18: 64 menus, no store only they list).
fn enable(source: &str, on: bool, dir: &str) {
    let src = model::Source::from_ingest_name(source).expect("a source");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let mut w = store.write().expect("write");
    let mut n = 0;
    for mut a in w.areas().expect("areas") {
        if a.source == src && a.enabled != on {
            a.enabled = on;
            w.put_area(&a).expect("put");
            n += 1;
        }
    }
    w.commit().expect("commit");
    println!("{n} {source} areas turned {}", if on { "on" } else { "off" });
}

/// Takes down every menu a source gave (Jane removed, 2026-11-18: its refreshes are off too), so its prices don't stay
/// on aging; the store's other sources that stepped aside for it are read again on their next refresh, and packd builds
/// every state again.
fn drop_menus(source: &str, dir: &str) {
    use store::View;
    let src = model::Source::from_ingest_name(source).expect("a source");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let now = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let ids: Vec<u32> = {
        let r = store.read().expect("read");
        let mut v: Vec<u32> = r.listings_of(src).expect("listings").into_iter().map(|(_, l)| l.store_id).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let (mut dropped, mut again) = (0, 0);
    for chunk in ids.chunks(50) {
        let mut w = store.write().expect("write");
        for &id in chunk {
            if w.items_of_source(id, src).expect("items").iter().any(|(_, i)| i.removed_at.is_none()) {
                dropped += 1;
            }
            store::save::drop_menu(&mut w, id, src, "off", &format!("{} turned off", store::save::source_name(src)), now).expect("drop");
            for (sid, mut l) in w.sources_of(id).expect("sources") {
                if l.source != src && l.got_at.is_some() {
                    l.got_at = None;
                    w.put_store_source(&sid, &l).expect("put");
                    again += 1;
                }
            }
        }
        w.commit().expect("commit");
    }
    let mut w = store.write().expect("write");
    w.rebuild_all(now).expect("rebuild");
    w.commit().expect("commit");
    println!("{source}: {dropped} menus taken down at {} stores; {again} other listings read again next refresh; every state rebuilds", ids.len());
}

/// Dutchie at shorter pauses, nothing saved: for each pace (ms), PER random stores in BBOX (min lat,min lon,max
/// lat,max lon) have their menus read; prints seconds a store, requests' errors, and bot checks or refusals.
async fn dutchie_pace(bbox: &str, per: &str, paces: &[&str]) {
    let n: Vec<f64> = bbox.split(',').map(|x| x.trim().parse().expect("bbox")).collect();
    let b = sources::Bbox { min_lat: n[0], min_lon: n[1], max_lat: n[2], max_lon: n[3] };
    let per: usize = per.parse().expect("stores a pace");
    let net = Net::new().expect("clients");
    let mut stores = sources::dutchie::list_stores(&net, &b).await.expect("stores");
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
    for i in (1..stores.len()).rev() {
        seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
        stores.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    println!("{} stores in the box", stores.len());
    let mut next = stores.into_iter();
    for pace in paces {
        let ms: u64 = pace.parse().expect("a pace in ms");
        sources::dutchie::set_pace_ms(ms);
        let t = std::time::Instant::now();
        let (mut ok, mut failed, mut items) = (0, Vec::new(), 0);
        for s in next.by_ref().take(per) {
            match sources::dutchie::fetch_menu(&net, &s, None).await {
                Ok(p) => { ok += 1; items += p.len(); }
                Err(e) => failed.push(e.to_string()),
            }
        }
        let done = ok + failed.len();
        println!("{ms} ms: {done} stores, {ok} ok, {} failed, {items} items, {:.1} s a store", failed.len(), t.elapsed().as_secs_f64() / done.max(1) as f64);
        for f in failed.iter().take(5) {
            println!("   {}", f.chars().take(160).collect::<String>());
        }
    }
}

/// Reads COUNT Dutchie stores of a box (after SKIP) a page a request and five pages a request, and says whether the
/// two menus are the same items and how long each took.
async fn dutchie_try(bbox: &str, skip: &str, count: &str) {
    let net = Net::new().expect("clients");
    let n: Vec<f64> = bbox.split(',').map(|x| x.trim().parse().expect("bbox")).collect();
    let b = sources::Bbox { min_lat: n[0], min_lon: n[1], max_lat: n[2], max_lon: n[3] };
    let all = sources::dutchie::list_stores(&net, &b).await.expect("stores");
    let (mut t1, mut t5, mut same, mut differ) = (0.0, 0.0, 0, 0);
    for s in all.into_iter().skip(skip.parse().expect("skip")).take(count.parse().expect("count")) {
        let mut got = Vec::new();
        for pages in ["1", "5"] {
            // SAFETY: one thread reads the variable, between requests.
            unsafe { std::env::set_var("POTHOLE_DUTCHIE_PAGES", pages) };
            let t = std::time::Instant::now();
            let r = sources::dutchie::fetch_menu(&net, &s, None).await;
            let secs = t.elapsed().as_secs_f64();
            if pages == "1" { t1 += secs } else { t5 += secs }
            got.push((r.map(|items| items.iter().map(|i| format!("{} {}", i["id"], i["recPrices"])).collect::<std::collections::BTreeSet<_>>()), secs));
        }
        let text = match (&got[0].0, &got[1].0) {
            (Ok(a), Ok(b)) if a == b => { same += 1; format!("{} items, the same", a.len()) }
            (Ok(a), Ok(b)) => { differ += 1; format!("{} and {} items, {} differ", a.len(), b.len(), a.symmetric_difference(b).count()) }
            (a, b) => { differ += 1; format!("{:?} / {:?}", a.as_ref().err(), b.as_ref().err()) }
        };
        println!("{}: {text}; {:.1} s and {:.1} s", s["cName"].as_str().unwrap_or("?"), got[0].1, got[1].1);
    }
    println!("{same} the same, {differ} not; {t1:.0} s a page a request, {t5:.0} s five pages a request");
}

/// One GET of URL as a refresh makes it: the status, seconds, bytes, and the JSON values at POINTERS ("/meta/total").
async fn peek(url: &str, pointers: &[&str]) {
    let net = Net::new().expect("clients");
    let t = std::time::Instant::now();
    match net.get(url, Duration::from_millis(500)).await {
        Ok(r) => {
            println!("{} in {:.2} s, {} bytes", r.status, t.elapsed().as_secs_f64(), r.body.len());
            // A page's own data (`__NEXT_DATA__`) when the answer is a page, not JSON.
            let page = r.text();
            let inner = page.split_once("<script id=\"__NEXT_DATA__\" type=\"application/json\">").and_then(|(_, rest)| rest.split_once("</script>")).and_then(|(j, _)| serde_json::from_str::<serde_json::Value>(j).ok());
            match r.json().or_else(|e| inner.ok_or(e)) {
                Ok(v) => {
                    if pointers.is_empty() {
                        println!("{}", v.to_string().chars().take(600).collect::<String>());
                    }
                    for p in pointers {
                        let x = v.pointer(p);
                        let text = match x {
                            Some(serde_json::Value::Array(a)) => format!("array of {}", a.len()),
                            Some(serde_json::Value::Object(o)) => format!("keys {}", o.keys().cloned().collect::<Vec<_>>().join(",")),
                            Some(x) => x.to_string(),
                            None => "-".into(),
                        };
                        println!("  {p}: {}", text.chars().take(400).collect::<String>());
                    }
                }
                Err(_) => println!("{}", r.text().chars().filter(|c| !c.is_control()).take(300).collect::<String>()),
            }
        }
        Err(e) => println!("error: {e}"),
    }
}

/// Whether a source's "menu changed" signal can be trusted. `watch-snap` reads COUNT random stores' whole menus with
/// the signal (Weedmaps: the menu's `meta.updated_at`; Leafly: the store's `lastMenuUpdate`) and keeps them in OUT;
/// `watch-check` reads them again and says, store by store, whether what a shopper sees changed and whether the
/// signal moved. A change with the signal standing still is a miss: the signal can't stand for a read.
async fn watch(source: &str, dir: Option<&str>, out: &str, count: Option<&str>) {
    use store::View;
    let source = model::Source::from_ingest_name(source).expect("weedmaps or leafly");
    let net = Net::new().expect("clients");
    let out = std::path::Path::new(out);
    std::fs::create_dir_all(out).expect("out");
    // A store's menu as a shopper sees it (times dropped) and its signal.
    async fn read(net: &Net, source: model::Source, slug: &str) -> Result<(std::collections::BTreeMap<String, String>, String), String> {
        let shown = |mut it: sources::NormalizedItem| {
            it.source_updated_at = serde_json::Value::Null;
            (it.source_item_id.clone(), serde_json::to_string(&it).unwrap_or_default())
        };
        match source {
            model::Source::Weedmaps => {
                let (items, meta) = sources::weedmaps::fetch_menu(net, slug).await.map_err(|e| e.to_string())?;
                Ok((items.iter().map(|i| shown(sources::weedmaps::normalize_item(i, slug, None))).collect(), meta["updated_at"].to_string()))
            }
            _ => {
                let (d, _) = sources::leafly::fetch_menu_page(net, slug).await.map_err(|e| e.to_string())?;
                let items = sources::leafly::fetch_menu_items(net, slug, 0.0).await.map_err(|e| e.to_string())?;
                Ok((items.iter().map(|i| shown(sources::leafly::normalize_item(i, slug, None))).collect(), d["lastMenuUpdate"].to_string()))
            }
        }
    }
    let list_file = out.join("stores.txt");
    let slugs: Vec<String> = match (dir, count) {
        (Some(dir), Some(count)) => {
            let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
            let r = store.read().expect("read");
            let mut list = Vec::new();
            for (_, l) in r.listings_of(source).expect("listings") {
                if r.opt_text(l.menu_status).expect("read").as_deref() == Some("fresh") {
                    list.push(r.opt_text(l.slug).expect("read").unwrap_or_default());
                }
            }
            let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as u64 | 1;
            for i in (1..list.len()).rev() {
                seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
                list.swap(i, (seed % (i as u64 + 1)) as usize);
            }
            list.truncate(count.parse().expect("count"));
            list
        }
        _ => std::fs::read_to_string(&list_file).expect("stores.txt").lines().map(str::to_owned).collect(),
    };
    let (mut kept, mut misses, mut caught, mut alarms, mut quiet) = (Vec::new(), 0, 0, 0, 0);
    for slug in &slugs {
        let file = out.join(format!("{}.json", slug.replace('/', "_")));
        let got = read(&net, source, slug).await;
        let Ok((items, signal)) = got else {
            println!("{slug}: {}", got.err().unwrap_or_default());
            continue;
        };
        if dir.is_some() {
            std::fs::write(&file, serde_json::to_vec(&json!({ "signal": signal, "items": items })).unwrap()).expect("write");
            println!("{slug}: {} items, signal {signal}", items.len());
            kept.push(slug.clone());
            continue;
        }
        let Ok(old) = std::fs::read(&file).map(|b| serde_json::from_slice::<serde_json::Value>(&b).unwrap()) else { continue };
        let old_items: std::collections::BTreeMap<String, String> = serde_json::from_value(old["items"].clone()).unwrap();
        let old_signal = old["signal"].as_str().map(str::to_owned).unwrap_or_else(|| old["signal"].to_string());
        let changed = items.iter().filter(|(k, v)| old_items.get(*k) != Some(*v)).count() + old_items.keys().filter(|k| !items.contains_key(*k)).count();
        let moved = old_signal != signal;
        let verdict = match (changed > 0, moved) {
            (true, false) => { misses += 1; "MISS: changed, signal stood still" }
            (true, true) => { caught += 1; "changed, signal moved" }
            (false, true) => { alarms += 1; "same, signal moved anyway" }
            (false, false) => { quiet += 1; "same, signal stood still" }
        };
        println!("{slug}: {} items, {changed} changed; signal {old_signal} -> {signal}: {verdict}", items.len());
    }
    if dir.is_some() {
        std::fs::write(&list_file, kept.join("\n")).expect("write");
    } else {
        println!("{misses} missed, {caught} caught, {alarms} moved with nothing changed, {quiet} the same and still");
    }
}

/// How old the menus shoppers see are: each source's fresh menus by hours since they were last read whole
/// (`menu_fetched_at`), inside the cells phones checked in for and outside them.
fn ages(dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let r = store.read().expect("read");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let cells = r.demand_cells().unwrap_or_default();
    let edges = [6.0, 12.0, 24.0, 48.0, 168.0, f64::MAX];
    println!("source\twhere\tmenus\t<6h\t6-12h\t12-24h\t1-2d\t2-7d\t>7d");
    for src in [model::Source::Dutchie, model::Source::Weedmaps, model::Source::Leafly] {
        let mut rows = [[0usize; 6]; 2];
        for (_, l) in r.listings_of(src).expect("listings") {
            if r.opt_text(l.menu_status).expect("read").as_deref() != Some("fresh") {
                continue;
            }
            let Some(t) = l.menu_fetched_at else { continue };
            let h = (now - t.0) as f64 / 3_600_000.0;
            let inside = matches!((l.lat, l.lon), (Some(a), Some(b)) if cells.contains(&store::demand_cell(a, b)));
            let b = edges.iter().position(|e| h < *e).unwrap_or(5);
            rows[usize::from(!inside)][b] += 1;
            if inside && h > 48.0 {
                println!("  old near a phone: {} {} {:.0} h, note {:?}", src.text(), r.opt_text(l.slug).ok().flatten().unwrap_or_default(), h, r.opt_text(l.menu_note).ok().flatten());
            }
        }
        for (i, where_) in ["phones", "elsewhere"].iter().enumerate() {
            let n: usize = rows[i].iter().sum();
            println!("{}\t{where_}\t{n}\t{}", src.text(), rows[i].iter().map(|x| x.to_string()).collect::<Vec<_>>().join("\t"));
        }
    }
}

/// The items of a state the 24-hour rule leaves out (`packing::max_menu_hours`), by store and source: how many, and
/// how old the store's listings of that source say its menu is, and how many listings it has from it.
fn stale_items(st: &str, dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let r = store.read().expect("read");
    let st = model::State::parse(st).expect("state");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let h = |t: i64| (now - t) as f64 / 3_600_000.0;
    let mut rows = Vec::new();
    for id in r.stores_in(st).expect("stores") {
        let listings = r.sources_of(id).expect("sources");
        let mut by: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
        for (_, it) in r.items_of(id).expect("items") {
            if it.removed_at.is_some() { continue }
            let mine: Vec<&model::StoreSource> = listings.iter().map(|(_, l)| l).filter(|l| l.source == it.source).collect();
            let listing = if mine.len() == 1 { mine[0].menu_fetched_at.map_or(i64::MIN, |t| t.0) } else { i64::MIN };
            let e = by.entry(it.source.text()).or_default();
            e.1 += 1;
            if it.fetched_at.0.max(listing) < now - 24 * 3_600_000 { e.0 += 1 }
        }
        let name = r.store(id).ok().flatten().and_then(|s| r.text(s.name).ok().flatten()).unwrap_or_default();
        for (src, (old, all)) in by {
            if old == 0 { continue }
            let ls: Vec<String> = listings.iter().filter(|(_, l)| l.source.text() == src)
                .map(|(_, l)| format!("{} read {:.0} h ago", r.opt_text(l.menu_status).ok().flatten().unwrap_or_default(), l.menu_fetched_at.map_or(f64::NAN, |t| h(t.0)))).collect();
            rows.push((old, format!("{old} of {all}\t{src}\t{name}\t{}", ls.join("; "))));
        }
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    println!("{} items left out", rows.iter().map(|r| r.0).sum::<usize>());
    for (_, line) in rows.iter().take(40) { println!("{line}"); }
}

/// Pace test for a source: PER random stores of it with a fresh menu read at each pace (ms between requests).
async fn pace(source: &str, dir: &str, per: &str, paces: &[&str]) {
    let source = model::Source::from_ingest_name(source).expect("dutchie, weedmaps or leafly");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let net = Net::new().expect("clients");
    let paces: Vec<u64> = paces.iter().map(|p| p.parse().expect("a pace in ms")).collect();
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let log = |l: &str| println!("{l}");
    store::accuracy::pace_test(&net, &store, source, per.parse().expect("stores a pace"), &paces, seed, &log).await.expect("pace test");
}

/// Each source's last full pass: per area, its latest ok run with menus read (not every store skipped), summed: stores,
/// stores whose menu was read, hours.
fn pass(dir: &str) {
    use store::View;
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let r = store.read().expect("read");
    let runs = r.recent_runs(usize::MAX).expect("runs");
    let mut sum: std::collections::BTreeMap<&str, (usize, u64, u64, f64)> = Default::default();
    for a in r.areas().expect("areas") {
        if !a.enabled {
            continue;
        }
        let key = store::schedule::canonical(&r.text(a.args).ok().flatten().unwrap_or_default());
        let best = runs.iter().filter(|x| {
            x.source == a.source
                && x.finished_at.is_some()
                && x.items > 0
                && r.text(x.status).ok().flatten().is_some_and(|s| s == "ok" || s == "partial")
                && r.text(x.args).ok().flatten().is_some_and(|t| store::schedule::canonical(&t) == key)
        }).max_by_key(|x| x.started_at.0);
        if let Some(x) = best {
            let e = sum.entry(a.source.text()).or_default();
            e.0 += 1;
            e.1 += u64::from(x.stores_total);
            e.2 += u64::from(x.items);
            e.3 += (x.finished_at.unwrap().0 - x.started_at.0) as f64 / 3_600_000.0;
        }
    }
    for (src, (areas, stores, items, hours)) in sum {
        println!("{src}	{areas} areas	{stores} stores	{items} items	{hours:.1} h");
    }
}

/// The areas the scheduler would start now, in its order (`schedule::due`).
fn due(dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("store");
    let now = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    {
        use store::View;
        let r = store.read().expect("read");
        for src in [model::Source::Dutchie, model::Source::Weedmaps, model::Source::Jane, model::Source::Leafly] {
            if let Some(p) = r.pause(src).expect("pause") {
                println!("{} paused until {} ({} min from now)", src.text(), p.until.0, (p.until.0 - now.0) / 60_000);
            }
        }
    }
    for d in store::schedule::due(&store.read().expect("read"), now, true).expect("due") {
        println!("{}	{}	{:?}	requested {}	every {} h", d.area.id, d.area.source.text(), d.area.state.map(|s| s.usps()), d.requested, d.hours);
    }
}

/// Every refresh area: id, source, state, enabled, hours between runs, last run and last request, and its args.
fn list_areas(dir: &str) {
    use store::View;
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let r = store.read().expect("read");
    let iso = |t: Option<model::Time>| t.map_or("-".to_string(), |t| normalize::deals::iso(t.0));
    for a in r.areas().expect("areas") {
        let args = r.text(a.args).ok().flatten().unwrap_or_default();
        println!("{}	{}	{}	{}	{}	{}	{}	{args}", a.id, a.source.text(), a.state.map_or("-", model::State::usps),
            if a.enabled { "on" } else { "off" }, a.every_hours, iso(a.last_run_at), iso(a.requested_at));
    }
}

/// Changes a refresh area's hours between runs and its args (JSON, as `areas` prints them).
fn set_area(id: &str, hours: &str, args: &str, dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let id: u32 = id.parse().expect("an area id");
    let _: serde_json::Value = serde_json::from_str(args).expect("args as JSON");
    let mut w = store.write().expect("write");
    let mut a = w.area(id).expect("read").unwrap_or_else(|| panic!("no area {id}"));
    a.every_hours = hours.parse().expect("hours");
    a.args = w.string(args).expect("string");
    w.put_area(&a).expect("write");
    w.commit().expect("commit");
    println!("area {id} ({}): every {} h, {args}", a.source.text(), a.every_hours);
}

/// Menus kept back in a state: each listing whose last refresh was kept (failed, empty or shrunk), with its source,
/// the menu's age and why, oldest first; then the reasons counted.
/// A fresh copy of the store in FROM at TO (`store::rebuild`), with nothing writing to FROM, checked row for row.
fn rebuild(from: &str, to: &str) {
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let old = store::Store::open(std::path::Path::new(from), map).expect("can't open the store");
    let new = store::Store::open(std::path::Path::new(to), map).expect("can't open the new store");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let rows = store::rebuild::rebuild(&old, &new, model::Time(now), &|line| eprintln!("rebuild: {line}")).expect("rebuild");
    let wrong = store::rebuild::compare(&old, &new).expect("compare");
    if !wrong.is_empty() {
        eprintln!("rebuild: the copy differs:
{}", wrong.join("
"));
        std::process::exit(1);
    }
    eprintln!("rebuild: {rows} rows, every table's count the same");
}

/// Each table's rows and room in the store, biggest first (read only).
fn tables(dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let (tables, last_page, in_use) = store.table_sizes().expect("table sizes");
    let mut rows: Vec<(u64, String)> = tables
        .iter()
        .map(|(name, s)| {
            let pages = (s.branch_pages + s.leaf_pages + s.overflow_pages) as u64;
            let bytes = pages * s.page_size as u64;
            (bytes, format!("{name:24} {:>12} rows {:>9.2} GB  (leaf {}, branch {}, overflow {}, depth {})", s.entries, bytes as f64 / 1e9, s.leaf_pages, s.branch_pages, s.overflow_pages, s.depth))
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, line) in &rows {
        println!("{line}");
    }
    let file = (last_page as u64 + 1) * 4096;
    println!("file in use to page {last_page}: {:.2} GB; pages holding data {:.2} GB; free pages {:.2} GB", file as f64 / 1e9, in_use as f64 / 1e9, file.saturating_sub(in_use) as f64 / 1e9);
}

fn kept(st: &str, dir: &str) {
    use store::View;
    let state = model::State::parse(st).expect("a state code");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let r = store.read().expect("read");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let t = |id: Option<model::StrId>| id.and_then(|i| r.text(i).ok().flatten()).unwrap_or_default();
    let mut rows: Vec<(f64, String)> = Vec::new();
    let mut reasons: std::collections::BTreeMap<String, usize> = Default::default();
    for id in r.stores_in(state).expect("stores") {
        for (sid, l) in r.sources_of(id).expect("sources") {
            if t(l.menu_status) != "kept" {
                continue;
            }
            let age = l.menu_fetched_at.map_or(f64::NAN, |m| (now - m.0) as f64 / 86_400_000.0);
            let note = t(l.menu_note);
            // The reason without its address or numbers: "refresh failed: 406", "came back empty".
            let short: String = note.split(" from ").next().unwrap_or("").chars().filter(|c| !c.is_ascii_digit() || note.contains(" 40")).take(60).collect();
            *reasons.entry(format!("{} {short}", l.source.text())).or_default() += 1;
            let name = r.store(id).ok().flatten().map(|s| t(Some(s.name))).unwrap_or_default();
            rows.push((age, format!("{age:.1} d	{}	{id}	{name}	{sid}	{note}", l.source.text())));
        }
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} menus kept back in {}", rows.len(), state.usps());
    for (_, line) in rows.iter().take(40) {
        println!("{line}");
    }
    for (k, n) in reasons {
        println!("{n}	{k}");
    }
}

/// The sponsored-spot numbers: for each store in a state, the searches and the phones that searched within 25 miles of
/// it in the last `days` (30 by default), most first. A search is a phone's searched spot, sent at most hourly per
/// area (CheckIn.kt).
fn searches(st: &str, dir: &str, days: Option<&str>) {
    use store::View;
    let days: u32 = days.and_then(|d| d.parse().ok()).unwrap_or(30);
    let state = model::State::parse(st).expect("a state code");
    let store = store::Store::open(std::path::Path::new(dir), if cfg!(windows) { 2 << 30 } else { 256 << 30 }).expect("can't open the store");
    let r = store.read().expect("read");
    let today = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() / 86_400_000) as u32;
    let rows = r.searches_since(today.saturating_sub(days)).expect("searches");
    let mid = |c: (i16, i16)| ((c.0 as f64 + 0.5) * store::DEMAND_CELL, (c.1 as f64 + 0.5) * store::DEMAND_CELL);
    let mut out: Vec<(u32, usize, String)> = Vec::new();
    for id in r.stores_in(state).expect("stores") {
        let Some(s) = r.store(id).expect("store") else { continue };
        let (lat, lon) = (s.lat_e6 as f64 / 1e6, s.lon_e6 as f64 / 1e6);
        let (mut n, mut phones) = (0u32, std::collections::HashSet::new());
        for (_, cell, profile, count) in &rows {
            let (a, b) = mid(*cell);
            if store::miles_between(lat, lon, a, b) <= 25.0 {
                n += count;
                phones.insert(profile.as_str());
            }
        }
        if n > 0 {
            let name = r.text(s.name).ok().flatten().unwrap_or_default();
            let city = s.city.and_then(|c| r.text(c).ok().flatten()).unwrap_or_default();
            out.push((n, phones.len(), format!("{id}	{name}, {city}")));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    println!("searches within 25 mi, last {days} days, {}: {} stores", state.usps(), out.len());
    for (n, p, who) in out {
        println!("{n}	{p} phones	{who}");
    }
}

fn search_file(file: &str, query: &str, at: &str, out: &str) {
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let t = std::time::Instant::now();
    let f = pack::open(&bytes).expect("not a state file");
    let opened = t.elapsed().as_secs_f64() * 1000.0;
    let q: search::Query = serde_json::from_str(&std::fs::read_to_string(query).expect("can't read the query")).expect("a search body");
    let at = store::save::parse_time(at).expect("an ISO time").0;
    let t = std::time::Instant::now();
    let r = search::search(f, &q, at).expect("search");
    let took = t.elapsed().as_secs_f64() * 1000.0;
    std::fs::write(out, r.to_string()).expect("can't write the result");
    println!(
        "{} offers at {} stores, {} rows; checked in {opened:.0} ms, searched in {took:.0} ms",
        r["total"]["offers"], r["total"]["stores"], r["items"].as_array().map_or(0, Vec::len)
    );
}

/// How many items' product keys `normalize::products::product_key` gives back from the file's own columns.
fn keycheck(file: &str) {
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("not a state file");
    let (it, st) = (&f.items, &f.strings);
    let (mut same, mut differ, mut none, mut shown) = (0usize, 0usize, 0usize, 0);
    let mut differ_bytes = 0usize;
    for i in 0..it.id.len() {
        let k = it.product_key[i].to_native();
        if k == pack::NONE {
            none += 1;
            continue;
        }
        let stored = st.get(k);
        let ty = model::ProductType::from_code(it.product_type[i]).map_or("", model::ProductType::text);
        let mg = it.thc_mg[i].to_native();
        let got = normalize::products::product_key(st.get(it.name[i].to_native()), st.opt(it.brand[i].to_native()), ty, (!mg.is_nan()).then_some(mg));
        if got == stored {
            same += 1;
        } else {
            differ += 1;
            differ_bytes += stored.len();
            if shown < 8 {
                shown += 1;
                println!("differs: stored {stored:?} rebuilt {got:?} (name {:?})", st.get(it.name[i].to_native()));
            }
        }
    }
    println!("{same} rebuilt the same, {differ} differ ({:.2} MB of key text), {none} without a key", differ_bytes as f64 / 1e6);
}

/// Times searches on a state file (`bench FILE QUERIES.json AT OUT_DIR`): QUERIES is an object of name to search body
/// (or to `{"body": ...}`, as testdata/parity/search-ts.json is). Each runs once to warm the file's pages, then five
/// times; prints the median and fastest, and writes each result to OUT_DIR/NAME.json for comparing two builds.
fn bench(file: &str, queries: &str, at: &str, out_dir: &str) {
    let raw = std::fs::read(file).expect("can't read the state file");
    let raw = if file.ends_with(".zst") { zstd::decode_all(&raw[..]).expect("zstd") } else { raw };
    let bytes = pack::aligned(&raw);
    let f = pack::open(&bytes).expect("not a state file");
    let text = std::fs::read(queries).expect("can't read the queries");
    let text = if queries.ends_with(".gz") {
        let mut s = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&text[..]), &mut s).expect("gzip");
        s
    } else {
        text
    };
    let all: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&text).expect("an object of searches");
    let at = store::save::parse_time(at).expect("an ISO time").0;
    std::fs::create_dir_all(out_dir).expect("can't make the folder");
    for (name, v) in &all {
        let body = v.get("body").unwrap_or(v);
        let q: search::Query = serde_json::from_value(body.clone()).expect("a search body");
        let mut times = Vec::new();
        let mut last = serde_json::Value::Null;
        for _ in 0..6 {
            let t = std::time::Instant::now();
            last = search::search(f, &q, at).expect("search");
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let mut warm = times[1..].to_vec();
        warm.sort_by(f64::total_cmp);
        std::fs::write(format!("{out_dir}/{name}.json"), last.to_string()).expect("can't write the result");
        println!(
            "{name:28} {:>8} offers {:>6} rows  median {:7.1} ms  fastest {:7.1} ms  first {:7.1} ms",
            last["total"]["offers"], last["items"].as_array().map_or(0, Vec::len), warm[2], warm[0], times[0]
        );
    }
}

/// Each state's license list as the Rust reader gives it, for the live check against scripts/parity-registry.ts.
async fn registry(states: &[&str]) {
    let net = Net::new().expect("clients");
    let states: Vec<&str> = if states.is_empty() { sources::registry::STATES.to_vec() } else { states.to_vec() };
    for st in states {
        let t = std::time::Instant::now();
        let log = |l: &str| println!("  {l}");
        match sources::registry::list_registry(&net, st, &log).await {
            Ok(stores) => {
                let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
                let out = json!({ "fetchedAt": normalize::deals::iso(at), "stores": stores });
                let file = std::fs::File::create(format!("testdata/parity/registry-rs-{st}.json.gz")).expect("can't write");
                let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
                gz.write_all(out.to_string().as_bytes()).unwrap();
                gz.finish().unwrap();
                println!("{st}: {} stores in {:.0} s", stores.len(), t.elapsed().as_secs_f64());
            }
            Err(e) => println!("{st}: failed: {e}"),
        }
    }
}

/// Works out a state's price flags as of a time (ISO) and compares them with the stored ones, writing nothing: on an
/// imported dump, today's TypeScript flags from its last finished refresh.
/// Works out potHole's own flags again for a state, or every state ("all"), as a refresh does at its end: a change
/// to the checks then reaches every state now instead of with each one's next refresh. A state at a time, each in
/// its own write, so fetcherd's saves wait no longer than one state takes.
fn flag(st: &str, dir: &str) {
    let states: Vec<model::State> = if st == "all" { model::State::all().collect() } else { vec![model::State::parse(st).expect("a state code or all")] };
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let now = model::Time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64);
    let mut total = 0;
    for st in states {
        let t = std::time::Instant::now();
        let mut w = store.write().expect("write");
        let n = store::flags::flag_prices(&mut w, &[st], now).expect("flags");
        w.commit().expect("commit");
        if n > 0 {
            println!("{st}: {n} prices' flags changed, in {:.0} s", t.elapsed().as_secs_f64());
        }
        total += n;
    }
    println!("{total} prices' flags changed in all");
}

fn check_flags(st: &str, at: &str, dir: &str) {
    let st = model::State::parse(st).expect("a state code");
    let at = store::save::parse_time(at).expect("an ISO time");
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let mut w = store.write().expect("write");
    let t = std::time::Instant::now();
    let c = store::flags::check_flags(&mut w, st, at).expect("check");
    println!("{st}: {} prices, {} with different flags, in {:.0} s", c.prices, c.differ, t.elapsed().as_secs_f64());
    for (at, stored, got) in &c.examples {
        println!("  {at}
    stored: {stored:?}
    rust:   {got:?}");
    }
}

/// A source's listings in a store, each with its live items and their prices, as JSON lines (for comparing with
/// Postgres): {"store": sid, "items": {item sid: [[tier, price, original, weight], ...]}}.
fn dump(source: &str, dir: &str) {
    let source = model::Source::from_text(source).expect("a source name");
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let r = store.read().expect("read");
    for (sid, l) in r.listings_of(source).expect("listings") {
        let mut items = serde_json::Map::new();
        for (key, it) in r.items_of_source(l.store_id, source).expect("items") {
            if it.removed_at.is_some() {
                continue;
            }
            let prices: Vec<serde_json::Value> = r.prices_of(&key).expect("prices").iter()
                .map(|p| json!([p.tier, p.price, p.original_price, p.weight_g])).collect();
            let item_sid = store::item_key_parts(&key).map(|p| p.2).unwrap_or_default();
            items.insert(item_sid, serde_json::Value::Array(prices));
        }
        println!("{}", json!({ "store": sid, "items": items }));
    }
}

/// One area's refresh with the Rust fetcher and save path, into the store in `dir`.
async fn refresh(source: &str, area: &str, dir: &str, rest: &[&str]) {
    let net = Net::new().expect("clients");
    // Windows grows the store's file to its map size, so a scratch store there gets a small one.
    let map = if cfg!(windows) { 2 << 30 } else { 256 << 30 };
    let store = store::Store::open(std::path::Path::new(dir), map).expect("can't open the store");
    let in_state = rest.first().and_then(|s| model::State::parse(s));
    let t = std::time::Instant::now();
    // AREA is a box, except for Leafly (a state's slug, or slug/town,town) and the license lists (a state).
    let result = match source {
        "leafly" => {
            let (state, towns) = area.split_once('/').map_or((area, ""), |(s, t)| (s, t));
            let args = store::run::LeaflyArgs {
                state: Some(state.to_owned()),
                towns: towns.split(',').filter(|t| !t.is_empty()).map(str::to_owned).collect(),
                bbox: None,
                in_state,
                no_menus: false,
                skip_got_within_hours: None,
                stable_skip: false,
                known_area: false,
                inside_box: false,
            };
            store::run::leafly(&net, &store, &args).await
        }
        "registry" => store::run::registry(&net, &store, model::State::parse(area).expect("a state code"), false).await,
        _ => {
            let args = store::run::Args { bbox: parse_bbox(area), in_state, no_menus: false, skip_got_within_hours: None, stable_skip: false, known_area: false, spread_minutes: 0.0 };
            match source {
                "dutchie" => store::run::dutchie(&net, &store, &args).await,
                "weedmaps" => store::run::weedmaps(&net, &store, &args).await,
                "jane" => store::run::jane(&net, &store, &args).await,
                _ => store::run::websites(&net, &store, &args).await,
            }
        }
    };
    match result {
        Ok(sum) => {
            for l in &sum.log {
                println!("{l}");
            }
            println!(
                "{}: {} stores, {} ok, {} kept, {} failed, {} items, {} closed, in {:.0} s",
                sum.status(), sum.stores_total, sum.stores_ok, sum.stores_kept, sum.stores_failed, sum.items, sum.closed, t.elapsed().as_secs_f64()
            );
        }
        Err(e) => {
            eprintln!("refresh failed: {e}");
            std::process::exit(1);
        }
    }
}

/// The one-time import (PLAN-REWRITE.md milestone 5): `pg_restore --data-only -f -` of `store::migrate::TABLES`, in
/// that order, on stdin. The check: each table's count in LMDB is the number of rows the dump had.
fn migrate(dir: &str) {
    let store = store::Store::open(std::path::Path::new(dir), 256 << 30).expect("can't open the store");
    let input = std::io::BufReader::with_capacity(1 << 20, std::io::stdin().lock());
    let report = store::migrate::import(&store, input).unwrap_or_else(|e| {
        eprintln!("import failed: {e}");
        std::process::exit(1);
    });
    let counts = store.read().and_then(|r| r.counts()).expect("counts");
    let stored = [
        ("states", counts.outlines), ("stores", counts.stores), ("store_sources", counts.store_sources), ("menu_items", counts.items),
        ("prices", counts.prices), ("price_history", counts.price_history), ("store_deals", counts.deals),
    ];
    println!("{:<14} {:>12} {:>12} {:>12}", "table", "in dump", "written", "in LMDB");
    let mut all_match = true;
    for (table, n) in stored {
        let (read, wrote) = report.rows.get(table).copied().unwrap_or_default();
        all_match &= read == n;
        println!("{table:<14} {read:>12} {wrote:>12} {n:>12}{}", if read == n { "" } else { "  <- differs" });
    }
    println!("strings: {}", counts.strings);
    for (kind, (n, examples)) in &report.problems {
        println!("problem: {kind}: {n} (e.g. {})", examples.join(" | "));
    }
    println!("{}", if all_match { "every count matches the dump" } else { "COUNTS DIFFER" });
}

fn parse_bbox(s: &str) -> sources::Bbox {
    let n: Vec<f64> = s.split(',').map(|x| x.trim().parse().expect("BBOX is minLat,minLon,maxLat,maxLon")).collect();
    assert_eq!(n.len(), 4, "BBOX is minLat,minLon,maxLat,maxLon");
    sources::Bbox { min_lat: n[0], min_lon: n[1], max_lat: n[2], max_lon: n[3] }
}

async fn capture(source: &str, bbox: &str, out: &str) {
    let net = Net::new().expect("clients");
    let t = std::time::Instant::now();
    if let Some(url) = source.strip_prefix("shopify:") {
        // A store website on Shopify: its whole product list (BBOX is ignored).
        let products = sources::websites::read_shopify(&net, url).await.unwrap_or_else(|e| {
            eprintln!("capture failed: {e}");
            std::process::exit(1);
        });
        let n = products.len();
        let file = std::fs::File::create(out).expect("can't write OUT");
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        gz.write_all(json!({ "url": url, "products": products }).to_string().as_bytes()).unwrap();
        gz.finish().unwrap();
        println!("shopify: {n} products from {url}, saved to {out}");
        return;
    }
    let bbox = parse_bbox(bbox);
    let raw = match source {
        "dutchie" => sources::dutchie::capture(&net, &bbox).await,
        "weedmaps" => sources::weedmaps::capture(&net, &bbox).await,
        "jane" => sources::jane::capture(&net, &bbox).await,
        // leafly:STATE/TOWN, as Leafly's city pages name them (leafly:oklahoma/miami).
        s if s.starts_with("leafly:") => {
            let (state, town) = s["leafly:".len()..].split_once('/').unwrap_or((&s["leafly:".len()..], ""));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            sources::leafly::capture(&net, state, town, &bbox, now).await
        }
        _ => {
            eprintln!("capture takes dutchie, weedmaps, jane or leafly:STATE/TOWN");
            std::process::exit(2);
        }
    };
    let raw = raw.unwrap_or_else(|e| {
        eprintln!("capture failed: {e}");
        std::process::exit(1);
    });
    let stores = raw["stores"].as_array().or(raw["listings"].as_array()).map_or(0, Vec::len);
    let items: usize = raw["menus"].as_object().map_or(0, |m| {
        m.values().filter_map(|v| v.as_array().or(v["items"].as_array())).map(Vec::len).sum()
    });
    let file = std::fs::File::create(out).expect("can't write OUT");
    let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::default());
    gz.write_all(serde_json::to_string(&raw).unwrap().as_bytes()).unwrap();
    gz.finish().unwrap();
    let failed = raw["failures"].as_object().map_or(0, |f| f.len());
    println!("{source}: {stores} stores ({failed} failed), {items} products in {:.0} s, saved to {out}", t.elapsed().as_secs_f64());
    for (id, e) in raw["failures"].as_object().into_iter().flatten() {
        println!("  {id}: {}", e.as_str().unwrap_or(""));
    }
}

/// The search settings a Jane store page carries; the key is read each run and never saved or printed.
fn jane_settings(html: &str) -> Option<(String, String)> {
    let block = |id: &str| -> Option<serde_json::Value> {
        let start = html.find(&format!("id=\"{id}\""))?;
        let open = start + html[start..].find('>')? + 1;
        let close = open + html[open..].find("</script>")?;
        serde_json::from_str(&html[open..close]).ok()
    };
    let st = block("jane-app-settings")?;
    let sec = block("jane-app-secrets")?;
    Some((st["algoliaAppId"].as_str()?.to_owned(), sec["algoliaApiKey"].as_str()?.to_owned()))
}

/// One GET through each client, its status and the start of the answer: what a source says to fetcherd's own
/// clients from this address (Weedmaps' 406s on 2026-11-15 came only to fetcherd, never to curl).
async fn get_each(url: &str) {
    let net = Net::new().expect("clients");
    for client in Net::client_names() {
        match net.probe(client, url, Body::None, &[]).await {
            Ok(r) => {
                let head: String = r.text().chars().filter(|c| !c.is_control()).take(120).collect();
                println!("{client:<8} {:>4}  {} bytes  {head}", r.status, r.body.len());
            }
            Err(e) => println!("{client:<8}    -  error: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// POSTs a JSON body to URL with each client and prints the status, some headers and the start of the answer.
async fn post_each(url: &str, body: &str) {
    let net = Net::new().expect("clients");
    let v: serde_json::Value = serde_json::from_str(body).expect("a JSON body");
    for client in Net::client_names() {
        match net.probe(client, url, Body::Json(&v), &[]).await {
            Ok(r) => {
                let head: String = r.text().chars().filter(|c| !c.is_control()).take(400).collect();
                println!("{client:<8} {:>4}  {} bytes  server {:?} cf-mitigated {:?} retry-after {:?}
   {head}", r.status, r.body.len(), r.header("server"), r.header("cf-mitigated"), r.header("retry-after"));
            }
            Err(e) => println!("{client:<8}    -  error: {e}"),
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// One request per source per client, so a refresh can know which clients get through from here. This is the
/// check PLAN-REWRITE.md milestone 4 asks for: Dutchie and Jane answering with no curl or Perl.
async fn probe() {
    let net = Net::new().expect("clients");
    let gap = Duration::from_secs(5);
    let dutchie_query = json!({
        "query": "query FilteredDispensaries($f: dispensariesFilterInput!) { filteredDispensaries(filter: $f) { id cName name } }",
        "variables": { "f": { "nearLat": 36.87, "nearLng": -94.88, "distance": 15, "activeOnly": true, "sortBy": "distance", "type": "Dispensary" } },
    });
    let jane_page = "https://www.iheartjane.com/stores/6908/terrabis-springfield-mo-rec-med/menu";
    let weedmaps = "https://api-g.weedmaps.com/discovery/v1/listings?filter%5Bplural_types%5D%5B%5D=dispensaries&filter%5Bbounding_box%5D=36.7,-95.1,37.0,-94.7&page_size=5&page=1";
    let leafly = "https://consumer-api.leafly.com/api/dispensaries/v1/nfuze-dispensary";

    println!("{:<8} {:<16} {:>6}  answer", "client", "request", "status");
    for client in Net::client_names() {
        let row = |what: &str, r: &net::Result<net::Response>, note: String| match r {
            Ok(r) => {
                let answer = if r.is_challenge() { "bot check" } else if r.ok() { "ok" } else { "refused" };
                println!("{client:<8} {what:<16} {:>6}  {answer}{note}", r.status);
            }
            Err(e) => println!("{client:<8} {what:<16} {:>6}  error: {e}", "-"),
        };

        let r = net.probe(client, "https://dutchie.com/graphql", Body::Json(&dutchie_query), &[]).await;
        let n = r.as_ref().ok().and_then(|r| r.json().ok()).and_then(|v| v["data"]["filteredDispensaries"].as_array().map(Vec::len));
        row("dutchie graphql", &r, n.map_or(String::new(), |n| format!(", {n} stores near Miami, OK")));
        tokio::time::sleep(gap).await;

        let r = net.probe(client, "https://dutchie.com/cities", Body::None, &[]).await;
        row("dutchie page", &r, String::new());
        tokio::time::sleep(gap).await;

        let page = net.probe(client, jane_page, Body::None, &[]).await;
        let settings = page.as_ref().ok().filter(|r| r.ok()).and_then(|r| jane_settings(&r.text()));
        row("jane store page", &page, if settings.is_some() { ", search settings found".into() } else { String::new() });
        tokio::time::sleep(gap).await;
        if let Some((app, key)) = &settings {
            let body = json!({ "params": "aroundLatLng=37.21,-93.29&aroundRadius=80000&hitsPerPage=5" });
            let headers = [("x-algolia-api-key", key.as_str()), ("x-algolia-application-id", app.as_str())];
            let url = "https://search.iheartjane.com/1/indexes/stores-production/query";
            let r = net.probe(client, url, Body::Json(&body), &headers).await;
            let n = r.as_ref().ok().and_then(|r| r.json().ok()).and_then(|v| v["hits"].as_array().map(Vec::len));
            row("jane search", &r, n.map_or(String::new(), |n| format!(", {n} stores near Springfield, MO")));
            tokio::time::sleep(gap).await;
        }

        let r = net.probe(client, weedmaps, Body::None, &[]).await;
        row("weedmaps api", &r, String::new());
        tokio::time::sleep(gap).await;

        let r = net.probe(client, leafly, Body::None, &[]).await;
        row("leafly api", &r, String::new());
        tokio::time::sleep(gap).await;
    }
}
