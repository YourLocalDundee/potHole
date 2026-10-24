//! The LMDB master store on minime (PLAN-REWRITE.md "Master store on minime"): one named database per table, keys laid
//! out so the reads `packd` needs are range scans, values as rkyv bytes of the `model` types.
//!
//! Keys (numbers big-endian, so they sort):
//! - `stores`: store id (u32). `stores_by_state`: state code (u8) + store id, empty value.
//! - `store_sources`: source (u8) + the source's store id.
//! - `items`: the item key, store id (u32) + source (u8) + the source's item id (u16 length, then the bytes).
//!   `items_by_source`: source (u8) + the source's item id, giving the item key.
//! - `prices`: item key + tier (u8). `price_history`: item key + tier + observed time (i64, sign bit flipped).
//! - `deals`: store id + source + the source's deal id.
//! - `strings`: string id (u32) to the text; `string_ids`: the text's xxh3-128 hash to its id.
//! - `meta`: the format version and counters.
//!
//! One writer owns all writes (`Writer`); readers open their own read transactions.

pub mod copy;
pub mod migrate;

use heed::types::Bytes;
use heed::{Database, Env, EnvOpenOptions, RoTxn, RwTxn, WithTls};
use model::{Deal, Item, Price, PricePoint, Source, State, Store as StoreRow, StoreSource, StrId, Time};
use rkyv::rancor::Error as RkyvError;
use std::path::Path;

pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug)]
pub enum Error {
    Lmdb(heed::Error),
    Value(String),
    /// A key part too long for LMDB's 511-byte keys.
    KeyTooLong(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Lmdb(e) => write!(f, "lmdb: {e}"),
            Error::Value(e) => write!(f, "stored value: {e}"),
            Error::KeyTooLong(k) => write!(f, "key part too long: {k:.80}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<heed::Error> for Error {
    fn from(e: heed::Error) -> Error {
        Error::Lmdb(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

type Db = Database<Bytes, Bytes>;

#[derive(Clone, Copy)]
struct Dbs {
    stores: Db,
    stores_by_state: Db,
    store_sources: Db,
    items: Db,
    items_by_source: Db,
    prices: Db,
    price_history: Db,
    deals: Db,
    strings: Db,
    string_ids: Db,
    meta: Db,
}

const DB_COUNT: u32 = 11;

pub struct Store {
    env: Env,
    dbs: Dbs,
}

// ---- keys ----

/// The longest source id a key takes: an item key holds a store id, a source and this, and prices add 9 bytes.
const MAX_ID: usize = 400;

fn too_long(id: &str) -> Result<()> {
    if id.len() > MAX_ID { Err(Error::KeyTooLong(id.to_owned())) } else { Ok(()) }
}

/// store id + source + the source's item id.
pub fn item_key(store_id: u32, source: Source, source_item_id: &str) -> Result<Vec<u8>> {
    too_long(source_item_id)?;
    let mut k = store_id.to_be_bytes().to_vec();
    k.push(source.code());
    k.extend_from_slice(&(source_item_id.len() as u16).to_be_bytes());
    k.extend_from_slice(source_item_id.as_bytes());
    Ok(k)
}

fn source_key(source: Source, id: &str) -> Result<Vec<u8>> {
    too_long(id)?;
    let mut k = vec![source.code()];
    k.extend_from_slice(id.as_bytes());
    Ok(k)
}

fn time_bytes(t: Time) -> [u8; 8] {
    ((t.0 as u64) ^ (1 << 63)).to_be_bytes()
}

fn price_key(item: &[u8], tier: u8) -> Vec<u8> {
    let mut k = item.to_vec();
    k.push(tier);
    k
}

fn history_key(item: &[u8], tier: u8, at: Time) -> Vec<u8> {
    let mut k = price_key(item, tier);
    k.extend_from_slice(&time_bytes(at));
    k
}

// ---- values ----

type Serializer<'a> = rkyv::api::high::HighSerializer<rkyv::util::AlignedVec, rkyv::ser::allocator::ArenaHandle<'a>, RkyvError>;

fn encode<T: for<'a> rkyv::Serialize<Serializer<'a>>>(v: &T) -> Result<rkyv::util::AlignedVec> {
    rkyv::to_bytes::<RkyvError>(v).map_err(|e| Error::Value(e.to_string()))
}

/// LMDB values aren't aligned, so they're copied into an aligned buffer before rkyv checks and reads them.
fn decode<T>(bytes: &[u8]) -> Result<T>
where
    T: rkyv::Archive,
    T::Archived: for<'a> rkyv::bytecheck::CheckBytes<rkyv::api::high::HighValidator<'a, RkyvError>>
        + rkyv::Deserialize<T, rkyv::api::high::HighDeserializer<RkyvError>>,
{
    let mut aligned = rkyv::util::AlignedVec::<16>::with_capacity(bytes.len());
    aligned.extend_from_slice(bytes);
    rkyv::from_bytes::<T, RkyvError>(&aligned).map_err(|e| Error::Value(e.to_string()))
}

/// How many rows each table holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    pub stores: u64,
    pub store_sources: u64,
    pub items: u64,
    pub prices: u64,
    pub price_history: u64,
    pub deals: u64,
    pub strings: u64,
}

impl Store {
    /// Opens (or creates) the store in `dir`. `map_bytes` is LMDB's reserved size: on Linux it costs no disk until used,
    /// but on Windows the file grows to it.
    pub fn open(dir: &Path, map_bytes: usize) -> Result<Store> {
        std::fs::create_dir_all(dir).map_err(|e| Error::Value(e.to_string()))?;
        // Safety: LMDB mustn't be opened twice in one process; potHole opens each store once.
        let env = unsafe { EnvOpenOptions::new().map_size(map_bytes).max_dbs(DB_COUNT).open(dir)? };
        let mut wtxn = env.write_txn()?;
        let dbs = Dbs {
            stores: env.create_database(&mut wtxn, Some("stores"))?,
            stores_by_state: env.create_database(&mut wtxn, Some("stores_by_state"))?,
            store_sources: env.create_database(&mut wtxn, Some("store_sources"))?,
            items: env.create_database(&mut wtxn, Some("items"))?,
            items_by_source: env.create_database(&mut wtxn, Some("items_by_source"))?,
            prices: env.create_database(&mut wtxn, Some("prices"))?,
            price_history: env.create_database(&mut wtxn, Some("price_history"))?,
            deals: env.create_database(&mut wtxn, Some("deals"))?,
            strings: env.create_database(&mut wtxn, Some("strings"))?,
            string_ids: env.create_database(&mut wtxn, Some("string_ids"))?,
            meta: env.create_database(&mut wtxn, Some("meta"))?,
        };
        if dbs.meta.get(&wtxn, b"format_version")?.is_none() {
            dbs.meta.put(&mut wtxn, b"format_version", &FORMAT_VERSION.to_be_bytes())?;
        }
        wtxn.commit()?;
        Ok(Store { env, dbs })
    }

    pub fn read(&self) -> Result<Reader<'_>> {
        Ok(Reader { txn: self.env.read_txn()?, dbs: self.dbs })
    }

    /// A write transaction. Commit it to keep what was written; dropping it throws it away.
    pub fn write(&self) -> Result<Writer<'_>> {
        let txn = self.env.write_txn()?;
        let next_string = match self.dbs.meta.get(&txn, b"next_string")? {
            Some(b) => u32::from_be_bytes(b.try_into().map_err(|_| Error::Value("next_string".into()))?),
            None => 1,
        };
        Ok(Writer { txn, dbs: self.dbs, next_string })
    }

    /// Writes a compacted copy of the store (`mdb_copy -c`) to `path`, for backups.
    pub fn copy_compacted(&self, path: &Path) -> Result<()> {
        self.env.copy_to_path(path, heed::CompactionOption::Enabled)?;
        Ok(())
    }
}

pub struct Writer<'e> {
    txn: RwTxn<'e>,
    dbs: Dbs,
    next_string: u32,
}

impl Writer<'_> {
    pub fn commit(mut self) -> Result<()> {
        self.dbs.meta.put(&mut self.txn, b"next_string", &self.next_string.to_be_bytes())?;
        self.txn.commit()?;
        Ok(())
    }

    /// The id of a piece of text, adding it the first time it's seen.
    pub fn string(&mut self, text: &str) -> Result<StrId> {
        let hash = xxhash_rust::xxh3::xxh3_128(text.as_bytes()).to_be_bytes();
        if let Some(id) = self.dbs.string_ids.get(&self.txn, &hash)? {
            return Ok(StrId(u32::from_be_bytes(id.try_into().map_err(|_| Error::Value("string id".into()))?)));
        }
        let id = self.next_string;
        self.next_string += 1;
        self.dbs.string_ids.put(&mut self.txn, &hash, &id.to_be_bytes())?;
        self.dbs.strings.put(&mut self.txn, &id.to_be_bytes(), text.as_bytes())?;
        Ok(StrId(id))
    }

    pub fn opt_string(&mut self, text: Option<&str>) -> Result<Option<StrId>> {
        text.map(|t| self.string(t)).transpose()
    }

    pub fn put_store(&mut self, s: &StoreRow) -> Result<()> {
        let id = s.id.to_be_bytes();
        if let Some(old) = self.dbs.stores.get(&self.txn, &id)? {
            let old: StoreRow = decode(old)?;
            if let Some(st) = old.state {
                self.dbs.stores_by_state.delete(&mut self.txn, &[&[st.code()][..], &id].concat())?;
            }
        }
        self.dbs.stores.put(&mut self.txn, &id, &encode(s)?)?;
        if let Some(st) = s.state {
            self.dbs.stores_by_state.put(&mut self.txn, &[&[st.code()][..], &id].concat(), &[])?;
        }
        Ok(())
    }

    pub fn put_store_source(&mut self, source_store_id: &str, s: &StoreSource) -> Result<()> {
        self.dbs.store_sources.put(&mut self.txn, &source_key(s.source, source_store_id)?, &encode(s)?)?;
        Ok(())
    }

    /// Writes an item and returns its key, for its prices and history.
    pub fn put_item(&mut self, source_item_id: &str, it: &Item) -> Result<Vec<u8>> {
        let key = item_key(it.store_id, it.source, source_item_id)?;
        self.dbs.items.put(&mut self.txn, &key, &encode(it)?)?;
        self.dbs.items_by_source.put(&mut self.txn, &source_key(it.source, source_item_id)?, &key)?;
        Ok(key)
    }

    /// The key of the item a source lists under this id.
    pub fn item_key_of(&self, source: Source, source_item_id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.dbs.items_by_source.get(&self.txn, &source_key(source, source_item_id)?)?.map(<[u8]>::to_vec))
    }

    pub fn put_price(&mut self, item: &[u8], p: &Price) -> Result<()> {
        self.dbs.prices.put(&mut self.txn, &price_key(item, p.tier), &encode(p)?)?;
        Ok(())
    }

    pub fn put_history(&mut self, item: &[u8], tier: u8, p: &PricePoint) -> Result<()> {
        self.dbs.price_history.put(&mut self.txn, &history_key(item, tier, p.observed_at), &encode(p)?)?;
        Ok(())
    }

    pub fn put_deal(&mut self, source: Source, source_deal_id: &str, d: &Deal) -> Result<()> {
        let mut k = d.store_id.to_be_bytes().to_vec();
        k.extend(source_key(source, source_deal_id)?);
        self.dbs.deals.put(&mut self.txn, &k, &encode(d)?)?;
        Ok(())
    }
}

pub struct Reader<'e> {
    txn: RoTxn<'e, WithTls>,
    dbs: Dbs,
}

impl Reader<'_> {
    pub fn counts(&self) -> Result<Counts> {
        Ok(Counts {
            stores: self.dbs.stores.len(&self.txn)?,
            store_sources: self.dbs.store_sources.len(&self.txn)?,
            items: self.dbs.items.len(&self.txn)?,
            prices: self.dbs.prices.len(&self.txn)?,
            price_history: self.dbs.price_history.len(&self.txn)?,
            deals: self.dbs.deals.len(&self.txn)?,
            strings: self.dbs.strings.len(&self.txn)?,
        })
    }

    pub fn string(&self, id: StrId) -> Result<Option<String>> {
        Ok(self.dbs.strings.get(&self.txn, &id.0.to_be_bytes())?.map(|b| String::from_utf8_lossy(b).into_owned()))
    }

    pub fn store(&self, id: u32) -> Result<Option<StoreRow>> {
        self.dbs.stores.get(&self.txn, &id.to_be_bytes())?.map(decode).transpose()
    }

    /// The store ids in a state, in order.
    pub fn stores_in(&self, state: State) -> Result<Vec<u32>> {
        let mut out = Vec::new();
        for kv in self.dbs.stores_by_state.prefix_iter(&self.txn, &[state.code()])? {
            let (k, _) = kv?;
            out.push(u32::from_be_bytes(k[1..5].try_into().unwrap()));
        }
        Ok(out)
    }

    /// A store's items from every source, with their keys.
    pub fn items_of(&self, store_id: u32) -> Result<Vec<(Vec<u8>, Item)>> {
        let mut out = Vec::new();
        for kv in self.dbs.items.prefix_iter(&self.txn, &store_id.to_be_bytes())? {
            let (k, v) = kv?;
            out.push((k.to_vec(), decode(v)?));
        }
        Ok(out)
    }

    /// An item's prices, by tier.
    pub fn prices_of(&self, item: &[u8]) -> Result<Vec<Price>> {
        let mut out = Vec::new();
        for kv in self.dbs.prices.prefix_iter(&self.txn, item)? {
            let (k, v) = kv?;
            // The prefix would also match another item's longer key; a price key is exactly one byte longer.
            if k.len() == item.len() + 1 {
                out.push(decode(v)?);
            }
        }
        Ok(out)
    }

    /// One tier's price history, oldest first.
    pub fn history_of(&self, item: &[u8], tier: u8) -> Result<Vec<PricePoint>> {
        let prefix = price_key(item, tier);
        let mut out = Vec::new();
        for kv in self.dbs.price_history.prefix_iter(&self.txn, &prefix)? {
            let (k, v) = kv?;
            if k.len() == prefix.len() + 8 {
                out.push(decode(v)?);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{ProductType, Time};

    fn item(store_id: u32, id: u64) -> Item {
        Item {
            id, store_id, source: Source::Dutchie, name: StrId(1), brand: None, product_type: Some(ProductType::Flower),
            subtype: None, strain: None, strain_source: None, form: None, infused: None, thc: None, thc_mg: None,
            thca: None, cbd: None, license: None, product_key: None, catalog_id: None, item_url: None, image_url: None,
            name_parts: None, terpenes: None, deal_title: None, pack_count: None, source_updated_at: None,
            first_seen_at: None, fetched_at: Time(0), removed_at: None,
        }
    }

    fn price(tier: u8, p: f64) -> Price {
        Price {
            tier, price: p, original_price: None, on_sale: None, label: None, weight_g: Some(3.5), weight_source: None,
            price_per_g: None, price_per_100mg_thc: None, flags: vec![], auto_flags: vec![], stock: None,
        }
    }

    #[test]
    fn write_read_and_keys_dont_bleed() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        let a = w.string("Blue Dream").unwrap();
        assert_eq!(w.string("Blue Dream").unwrap(), a);
        // Item ids "1" and "12": their prices mustn't mix.
        let k1 = w.put_item("1", &item(7, 1)).unwrap();
        let k12 = w.put_item("12", &item(7, 2)).unwrap();
        w.put_price(&k1, &price(1, 20.00005)).unwrap();
        w.put_price(&k12, &price(1, 30.0)).unwrap();
        w.put_price(&k12, &price(2, 55.0)).unwrap();
        for (t, p) in [(Time(-5), 1.0), (Time(1_761_000_000_000), 2.0), (Time(3), 3.0)] {
            let point = PricePoint { observed_at: t, price: p, original_price: None, on_sale: None, weight_g: None };
            w.put_history(&k1, 1, &point).unwrap();
        }
        assert_eq!(w.item_key_of(Source::Dutchie, "12").unwrap(), Some(k12.clone()));
        w.commit().unwrap();

        let r = store.read().unwrap();
        assert_eq!(r.string(a).unwrap().as_deref(), Some("Blue Dream"));
        assert_eq!(r.items_of(7).unwrap().len(), 2);
        assert_eq!(r.prices_of(&k1).unwrap().iter().map(|p| p.price).collect::<Vec<_>>(), [20.00005]);
        assert_eq!(r.prices_of(&k12).unwrap().len(), 2);
        let times: Vec<i64> = r.history_of(&k1, 1).unwrap().iter().map(|p| p.observed_at.0).collect();
        assert_eq!(times, [-5, 3, 1_761_000_000_000]);
        let c = r.counts().unwrap();
        assert_eq!((c.items, c.prices, c.price_history, c.strings), (2, 3, 3, 1));
    }

    #[test]
    fn reopening_keeps_string_ids() {
        let dir = tempfile::tempdir().unwrap();
        let first = {
            let store = Store::open(dir.path(), 16 << 20).unwrap();
            let mut w = store.write().unwrap();
            let id = w.string("a").unwrap();
            w.commit().unwrap();
            id
        };
        let store = Store::open(dir.path(), 16 << 20).unwrap();
        let mut w = store.write().unwrap();
        assert_eq!(w.string("a").unwrap(), first);
        assert_ne!(w.string("b").unwrap(), first);
    }
}
