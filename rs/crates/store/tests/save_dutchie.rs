//! The save path on real answers: the Dutchie capture (testdata/parity/dutchie-raw.json.gz, 14 stores) saved into an
//! empty store twice, the way a refresh saves each store, then once more with one price changed.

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

/// What a store's menu should come back as.
#[derive(Clone, Copy, PartialEq)]
enum Expect {
    Fresh,
    Same,
}

/// One refresh of the captured stores, as `saveDutchieStore` does it; `bump` raises the first price of the first store
/// with a menu by a dollar. Returns each store's id and saved item count, and the Dutchie store id of the store bumped.
fn refresh(store: &Store, raw: &Value, finder: &BrandFinder, now: Time, expect: Expect, bump: bool) -> (Vec<(u32, usize)>, Option<String>) {
    let mut out = Vec::new();
    let mut bumped = None;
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
                let mut items: Vec<_> = menu.iter().flat_map(|p| sources::dutchie::normalize_item(p, s, Some(finder))).collect();
                let n = items.len();
                let this_bumped = bump && bumped.is_none() && n > 0 && !items[0].prices.is_empty();
                if this_bumped {
                    items[0].prices[0].price += 1.0;
                    bumped = Some(id.clone());
                }
                let got = save::save_menu(&mut w, store_id, Source::Dutchie, &id, &MenuResult::Ok(items), now).unwrap();
                if n > 0 {
                    let want = if expect == Expect::Same && !this_bumped { Saved::Same(n) } else { Saved::Fresh(n) };
                    assert_eq!(got, want, "store {id}");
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
    (out, bumped)
}

#[test]
fn a_refresh_saves_and_a_second_changes_nothing() {
    let Some(raw) = read("dutchie-raw.json.gz") else { return };
    let brands = read("inputs.json.gz").unwrap();
    let finder = BrandFinder::new(brands["brands"].as_array().unwrap().iter().filter_map(Value::as_str));
    let dir = tempfile::tempdir().unwrap();
    // Windows grows the file to the map size; 2 GB is plenty for 14 stores.
    let store = Store::open(dir.path(), 2 << 30).unwrap();

    let (t1, t2, t3) = (Time(1_792_600_000_000), Time(1_792_603_600_000), Time(1_792_607_200_000));
    let (first, _) = refresh(&store, &raw, &finder, t1, Expect::Fresh, false);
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

    // The same answers an hour later: the same stores, no new history, every menu found the same and not written
    // again: the items keep the first time, the listings move to the second.
    let (second, _) = refresh(&store, &raw, &finder, t2, Expect::Same, false);
    assert_eq!(first, second);
    let r = store.read().unwrap();
    let c2 = r.counts().unwrap();
    assert_eq!((c2.stores, c2.items, c2.prices, c2.price_history), (c1.stores, c1.items, c1.prices, c1.price_history));
    for (id, n) in &first {
        if *n == 0 {
            continue;
        }
        assert!(r.items_of(*id).unwrap().iter().all(|(_, i)| i.fetched_at == t1), "store {id}'s items weren't written again");
        let listing = r.sources_of(*id).unwrap().into_iter().find(|(_, l)| l.source == Source::Dutchie).unwrap().1;
        assert_eq!(listing.menu_fetched_at, Some(t2), "store {id}'s listing has the second refresh's time");
    }
    // The state file takes an item's time from its listing.
    let with_menu = first.iter().find(|f| f.1 > 0).unwrap().0;
    let st = r.store(with_menu).unwrap().unwrap().state.unwrap();
    let file = store::packing::build(&r, st, 1, t2, None).unwrap();
    let row = file.stores.id.iter().position(|x| *x == with_menu).unwrap();
    let times: Vec<i64> = (0..file.items.id.len()).filter(|&i| file.items.store[i] as usize == row).map(|i| pack::unsecs(file.items.fetched_at[i])).collect();
    assert!(!times.is_empty() && times.iter().all(|t| *t == t2.0), "packed items carry the listing's time");
    drop(r);

    // A price changed at one store: that store's menu is written again, the others are found the same.
    let (third, bumped) = refresh(&store, &raw, &finder, t3, Expect::Same, true);
    assert_eq!(first, third);
    let bumped = bumped.unwrap();
    let c3 = store.read().unwrap().counts().unwrap();
    assert_eq!(c3.price_history, c1.price_history + 1, "one new history row, for the changed price ({bumped})");
    eprintln!("{} stores, {} items, {} prices, {} history rows, {} strings", c3.stores, c3.items, c3.prices, c3.price_history, c3.strings);
}
