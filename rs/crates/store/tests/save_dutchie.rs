//! The save path on real answers: the Dutchie capture (testdata/parity/dutchie-raw.json.gz, 14 stores) saved into an
//! empty store twice, the way a refresh saves each store.

use model::{Source, Time};
use normalize::products::BrandFinder;
use serde_json::Value;
use std::io::Read;
use store::save::{self, MenuResult, Saved};
use store::{Store, View};

fn read(file: &str) -> Option<Value> {
    let path = format!("{}/../../../testdata/parity/{file}", env!("CARGO_MANIFEST_DIR"));
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).ok()?).read_to_string(&mut text).unwrap();
    Some(serde_json::from_str(&text).unwrap())
}

/// One refresh of the captured stores, as `saveDutchieStore` does it. Returns each store's id and saved item count.
fn refresh(store: &Store, raw: &Value, finder: &BrandFinder, now: Time) -> Vec<(u32, usize)> {
    let mut out = Vec::new();
    for s in raw["stores"].as_array().unwrap() {
        let id = normalize::js::string_of(s.get("id"));
        let specials = raw["specials"][&id].as_array().cloned().unwrap_or_default();
        let deals = sources::dutchie::specials_to_deals(&specials, s, now.0, 2026);
        let src = sources::dutchie::to_source_store(s, deals);
        let mut w = store.write().unwrap();
        let store_id = save::upsert_source_store(&mut w, &src, Source::Dutchie, false, now).unwrap();
        let higher = save::menu_from_higher(&w, store_id, Source::Dutchie, now).unwrap();
        assert_eq!(higher, None);
        let saved = match raw["menus"].get(&id).and_then(Value::as_array) {
            Some(menu) => {
                let items: Vec<_> = menu.iter().flat_map(|p| sources::dutchie::normalize_item(p, s, Some(finder))).collect();
                let n = items.len();
                let got = save::save_menu(&mut w, store_id, Source::Dutchie, &id, &MenuResult::Ok(items), now).unwrap();
                if n > 0 {
                    assert_eq!(got, Saved::Fresh(n));
                }
                n
            }
            None => {
                let got = save::save_menu(&mut w, store_id, Source::Dutchie, &id, &MenuResult::Failed("no menu captured".into()), now).unwrap();
                assert!(matches!(got, Saved::None(_) | Saved::Kept(..)));
                0
            }
        };
        w.commit().unwrap();
        out.push((store_id, saved));
    }
    out
}

#[test]
fn a_refresh_saves_and_a_second_changes_nothing() {
    let Some(raw) = read("dutchie-raw.json.gz") else { return };
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let dir = tempfile::tempdir().unwrap();
    // Windows grows the file to the map size; 2 GB is plenty for 14 stores.
    let store = Store::open(dir.path(), 2 << 30).unwrap();

    let first = refresh(&store, &raw, &finder, Time(1_792_600_000_000));
    let r = store.read().unwrap();
    let c1 = r.counts().unwrap();
    let ids: std::collections::BTreeSet<u32> = first.iter().map(|f| f.0).collect();
    assert_eq!(ids.len(), raw["stores"].as_array().unwrap().len(), "every captured store is its own store");
    for (id, n) in &first {
        let live = r.items_of(*id).unwrap().iter().filter(|(_, i)| i.removed_at.is_none()).count();
        assert_eq!(live, *n, "store {id}");
    }
    let total: usize = first.iter().map(|f| f.1).sum();
    assert_eq!(c1.items as usize, total);
    assert_eq!(c1.price_history, c1.prices, "one history row per price at first");
    drop(r);

    // The same answers an hour later: the same stores, no new history.
    let second = refresh(&store, &raw, &finder, Time(1_792_603_600_000));
    assert_eq!(first, second);
    let c2 = store.read().unwrap().counts().unwrap();
    assert_eq!((c2.stores, c2.items, c2.prices, c2.price_history), (c1.stores, c1.items, c1.prices, c1.price_history));
    eprintln!("{} stores, {} items, {} prices, {} history rows, {} strings", c2.stores, c2.items, c2.prices, c2.price_history, c2.strings);
}
