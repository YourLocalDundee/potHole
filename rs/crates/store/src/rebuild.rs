//! A fresh copy of the store with every table written in key order, so its pages come out full, and the items off
//! their menus for `OFF_AFTER_DAYS` (with their prices, history and the texts only they use) in the `_off` tables.
//! On minime (2026-11-20) half the items were off their menus and the pages about 60% full, so every refresh and state
//! file read about three pages for each one it needed, out of a 21 GB file that doesn't fit in memory.
//!
//! The copy is made with the store's writer stopped (`pothole-cli rebuild`): what the store holds is all copied, row
//! for row, and the counts are checked against the old store before it's taken into use.

use crate::{Db, Dbs, Error, Item, OFF_AFTER_DAYS, Price, Result, Store, View, decode, removed_key};
use heed::types::{Bytes, DecodeIgnore};
use heed::{Database, Env, PutFlags, RwTxn};
use model::{StrId, Time};

/// Rows to a write transaction.
const ROWS_PER_COMMIT: usize = 50_000;

/// The tables `rebuild` sorts itself; every other table is copied as it is.
const SORTED: [&str; 9] =
    ["items", "prices", "price_history", "strings", "items_off", "prices_off", "price_history_off", "strings_off", "items_removed"];

/// Writes into the new store, committing every `ROWS_PER_COMMIT` rows. A table's rows come in key order, so they're
/// appended (LMDB then fills each page before starting the next); a row that sorts before one already in the table
/// (two sources into one table) goes in as an ordinary put.
struct Out<'e> {
    env: &'e Env,
    txn: Option<RwTxn<'e>>,
    rows: usize,
    written: usize,
    /// Each table's last key so far, by the table's name.
    last: Vec<(String, Vec<u8>)>,
}

impl<'e> Out<'e> {
    fn new(env: &'e Env) -> Result<Out<'e>> {
        Ok(Out { env, txn: Some(env.write_txn()?), rows: 0, written: 0, last: Vec::new() })
    }

    fn put(&mut self, table: &str, db: Db, k: &[u8], v: &[u8]) -> Result<()> {
        let txn = self.txn.as_mut().expect("an open write");
        let at = match self.last.iter().position(|(name, _)| name == table) {
            Some(i) => i,
            None => {
                // The table's last key so far (a new store has its format version in `meta`).
                let last = db.remap_data_type::<DecodeIgnore>().last(txn)?.map(|(k, ())| k.to_vec()).unwrap_or_default();
                self.last.push((table.to_owned(), last));
                self.last.len() - 1
            }
        };
        let last = &mut self.last[at].1;
        if last.is_empty() || k > last.as_slice() {
            db.put_with_flags(txn, PutFlags::APPEND, k, v)?;
            last.clear();
            last.extend_from_slice(k);
        } else {
            db.put(txn, k, v)?;
        }
        self.rows += 1;
        self.written += 1;
        if self.rows >= ROWS_PER_COMMIT {
            self.commit()?;
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<()> {
        self.txn.take().expect("an open write").commit()?;
        self.txn = Some(self.env.write_txn()?);
        self.rows = 0;
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.txn.take().expect("an open write").commit()?;
        Ok(())
    }
}

/// One bit per string id.
struct Bits(Vec<u64>);

impl Bits {
    fn new(n: usize) -> Bits {
        Bits(vec![0; n / 64 + 1])
    }
    fn set(&mut self, s: Option<StrId>) {
        if let Some(StrId(i)) = s {
            let i = i as usize;
            if i / 64 >= self.0.len() {
                self.0.resize(i / 64 + 1, 0);
            }
            self.0[i / 64] |= 1 << (i % 64);
        }
    }
    fn has(&self, i: u32) -> bool {
        let i = i as usize;
        i / 64 < self.0.len() && self.0[i / 64] >> (i % 64) & 1 == 1
    }
}

fn item_texts(it: &Item, bits: &mut Bits) {
    for s in [Some(it.name), it.brand, it.subtype, it.product_key, it.catalog_id, it.item_url, it.image_url, it.deal_title] {
        bits.set(s);
    }
    if let Some(np) = &it.name_parts {
        for s in [np.brand, Some(np.product), np.category] {
            bits.set(s);
        }
    }
    for t in it.terpenes.iter().flatten() {
        bits.set(Some(t.name));
    }
}

fn price_texts(p: &Price, bits: &mut Bits) {
    for s in [p.label, p.weight_source].into_iter().chain(p.flags.iter().chain(&p.auto_flags).map(|s| Some(*s))) {
        bits.set(s);
    }
}

/// Each table's rows in one store, by name.
pub fn row_counts(store: &Store) -> Result<Vec<(String, u64)>> {
    Ok(store.table_sizes()?.0.into_iter().map(|(name, s)| (name, s.entries as u64)).collect())
}

/// Copies `from` into the empty store `to` (see the module's notes); `log` hears how it goes. Returns the rows
/// written. Nothing may write to `from` meanwhile.
pub fn rebuild(from: &Store, to: &Store, now: Time, log: &dyn Fn(&str)) -> Result<usize> {
    let r = from.env.read_txn()?;
    let (f, t): (&Dbs, &Dbs) = (&from.dbs, &to.dbs);
    let fresh = to.read()?;
    if fresh.counts()?.items > 0 || fresh.counts()?.strings > 0 {
        return Err(Error::Value("the new store isn't empty".into()));
    }
    drop(fresh);
    let started = std::time::Instant::now();
    let say = |what: &str| log(&format!("{:>5.0} s  {what}", started.elapsed().as_secs_f64()));
    let mut out = Out::new(&to.env)?;

    // ---- every other table, as it is ----
    let main: Database<Bytes, DecodeIgnore> = from.env.open_database(&r, None)?.ok_or_else(|| Error::Value("no main table".into()))?;
    let mut names = Vec::new();
    for row in main.iter(&r)? {
        names.push(String::from_utf8_lossy(row?.0).into_owned());
    }
    for name in names.iter().filter(|n| !SORTED.contains(&n.as_str())) {
        let Some(src) = from.env.open_database::<Bytes, Bytes>(&r, Some(name))? else { continue };
        let dst: Db = to.env.create_database(out.txn.as_mut().expect("an open write"), Some(name))?;
        let mut n = 0u64;
        for kv in src.iter(&r)? {
            let (k, v) = kv?;
            out.put(name, dst, k, v)?;
            n += 1;
        }
        if n > 100_000 {
            say(&format!("{name}: {n} rows"));
        }
    }
    out.commit()?;

    // ---- items: on menus (or off for under OFF_AFTER_DAYS) and off ----
    let off_before = Time(now.0 - OFF_AFTER_DAYS * 86_400_000);
    let next_string = f.meta.get(&r, b"next_string")?.map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap_or([0; 8])) as usize);
    let (mut used_on, mut used_off) = (Bits::new(next_string), Bits::new(next_string));
    // One byte an item, in key order: whether it goes off.
    let mut off: Vec<bool> = Vec::new();
    let (mut on_n, mut off_n) = (0u64, 0u64);
    for kv in f.items.iter(&r)? {
        let (k, v) = kv?;
        let it: Item = decode(v)?;
        let goes_off = it.removed_at.is_some_and(|at| at < off_before);
        off.push(goes_off);
        if goes_off {
            item_texts(&it, &mut used_off);
            out.put("items_off", t.items_off, k, v)?;
            off_n += 1;
        } else {
            item_texts(&it, &mut used_on);
            out.put("items", t.items, k, v)?;
            if let Some(at) = it.removed_at {
                out.put("items_removed", t.items_removed, &removed_key(at, k), &[])?;
            }
            on_n += 1;
        }
    }
    for kv in f.items_off.iter(&r)? {
        let (k, v) = kv?;
        item_texts(&decode::<Item>(v)?, &mut used_off);
        out.put("items_off", t.items_off, k, v)?;
        off_n += 1;
    }
    say(&format!("items: {on_n} on menus, {off_n} off"));

    // The item a price or history key belongs to, walking the old store's item keys beside them.
    struct Walk<'t> {
        keys: heed::RoIter<'t, Bytes, DecodeIgnore>,
        at: Option<&'t [u8]>,
        n: usize,
    }
    impl Walk<'_> {
        fn goes_off(&mut self, item: &[u8], off: &[bool]) -> Result<bool> {
            while self.at.is_some_and(|k| k < item) {
                self.at = self.keys.next().transpose()?.map(|(k, ())| k);
                self.n += 1;
            }
            // A price whose item isn't in `items` (none should be) stays with the items on menus.
            Ok(self.at == Some(item) && off[self.n])
        }
    }
    fn walk<'t>(items: Db, txn: &'t heed::RoTxn<'_>) -> Result<Walk<'t>> {
        let mut keys = items.remap_data_type::<DecodeIgnore>().iter(txn)?;
        let at = keys.next().transpose()?.map(|(k, ())| k);
        Ok(Walk { keys, at, n: 0 })
    }

    // ---- prices ----
    let mut w = walk(f.items, &r)?;
    let (mut on_n, mut off_n) = (0u64, 0u64);
    for kv in f.prices.iter(&r)? {
        let (k, v) = kv?;
        let p: Price = decode(v)?;
        if w.goes_off(&k[..k.len() - 1], &off)? {
            price_texts(&p, &mut used_off);
            out.put("prices_off", t.prices_off, k, v)?;
            off_n += 1;
        } else {
            price_texts(&p, &mut used_on);
            out.put("prices", t.prices, k, v)?;
            on_n += 1;
        }
    }
    for kv in f.prices_off.iter(&r)? {
        let (k, v) = kv?;
        price_texts(&decode::<Price>(v)?, &mut used_off);
        out.put("prices_off", t.prices_off, k, v)?;
        off_n += 1;
    }
    say(&format!("prices: {on_n} on menus, {off_n} off"));

    // ---- price history ----
    let mut w = walk(f.items, &r)?;
    let (mut on_n, mut off_n) = (0u64, 0u64);
    for kv in f.price_history.iter(&r)? {
        let (k, v) = kv?;
        if w.goes_off(&k[..k.len() - 9], &off)? {
            out.put("price_history_off", t.price_history_off, k, v)?;
            off_n += 1;
        } else {
            out.put("price_history", t.price_history, k, v)?;
            on_n += 1;
        }
    }
    for kv in f.price_history_off.iter(&r)? {
        let (k, v) = kv?;
        out.put("price_history_off", t.price_history_off, k, v)?;
        off_n += 1;
    }
    say(&format!("price history: {on_n} on menus, {off_n} off"));

    // ---- strings: the ones only items off their menus use go off too; any other (stores, deals, runs, ...) stays ----
    let (mut on_n, mut off_n) = (0u64, 0u64);
    for (db, was_off) in [(f.strings, false), (f.strings_off, true)] {
        for kv in db.iter(&r)? {
            let (k, v) = kv?;
            let id = u32::from_be_bytes(k.try_into().map_err(|_| Error::Value("a string id".into()))?);
            let goes_off = !used_on.has(id) && (used_off.has(id) || was_off);
            if goes_off {
                out.put("strings_off", t.strings_off, k, v)?;
                off_n += 1;
            } else {
                out.put("strings", t.strings, k, v)?;
                on_n += 1;
            }
        }
    }
    say(&format!("strings: {on_n} kept with the items on menus, {off_n} off"));
    let written = out.written;
    out.finish()?;
    Ok(written)
}

/// Whether the new store holds what the old one did: each table's rows, the sorted ones as their pairs' sums (and
/// `items_removed`, which the rebuild writes afresh, left out). The lines that differ, empty when they all agree.
pub fn compare(from: &Store, to: &Store) -> Result<Vec<String>> {
    let (a, b) = (row_counts(from)?, row_counts(to)?);
    let rows = |list: &[(String, u64)], name: &str| list.iter().find(|(n, _)| n == name).map_or(0, |(_, c)| *c);
    let mut wrong = Vec::new();
    for (name, n) in &a {
        if SORTED.contains(&name.as_str()) {
            continue;
        }
        if rows(&b, name) != *n {
            wrong.push(format!("{name}: {n} rows before, {} after", rows(&b, name)));
        }
    }
    for pair in [["items", "items_off"], ["prices", "prices_off"], ["price_history", "price_history_off"], ["strings", "strings_off"]] {
        let (before, after) = (rows(&a, pair[0]) + rows(&a, pair[1]), rows(&b, pair[0]) + rows(&b, pair[1]));
        if before != after {
            wrong.push(format!("{} and {}: {before} rows before, {after} after", pair[0], pair[1]));
        }
    }
    Ok(wrong)
}
