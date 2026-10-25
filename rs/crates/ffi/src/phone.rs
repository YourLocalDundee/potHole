//! What the phone keeps: its state files, in `states/` under the app's private files folder, each memory-mapped and
//! read in place. A file is checked once, when it's imported; after that it's opened without the check, so the app
//! starts in milliseconds whatever the file's size.

use crate::wire::{In, Out};
use model::State;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A state file this build reads: `<ST>-v<format>.pack`. A file of another format is left for its own build.
fn file_name(st: State) -> String {
    format!("{}-v{}.pack", st.usps(), pack::FORMAT_VERSION)
}

struct Kept {
    state: State,
    map: memmap2::Mmap,
}

impl Kept {
    fn file(&self) -> &pack::ArchivedStateFile {
        // Safety: only files `import` checked with `pack::open` are kept under this build's name, and nothing else
        // writes them.
        unsafe { pack::open_unchecked(&self.map) }
    }
}

pub struct Phone {
    dir: PathBuf,
    states: Vec<Kept>,
}

fn map(path: &Path) -> Result<memmap2::Mmap, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Safety: the file is the app's own and is replaced by renaming a new one over it, never written in place.
    unsafe { memmap2::Mmap::map(&f) }.map_err(|e| format!("{}: {e}", path.display()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Phone {
    /// The state files in `files_dir`'s `states/` folder.
    pub fn open(files_dir: &Path) -> Result<Phone, String> {
        let dir = files_dir.join("states");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut states = Vec::new();
        for st in State::all() {
            let path = dir.join(file_name(st));
            if path.exists() {
                states.push(Kept { state: st, map: map(&path)? });
            }
        }
        Ok(Phone { dir, states })
    }

    /// Takes in a downloaded state file (zstd-compressed or not): checks it, then keeps it under its state's name,
    /// replacing an older one. Gives its state.
    pub fn import(&mut self, path: &Path) -> Result<State, String> {
        let raw = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let raw = if raw.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) { zstd::decode_all(&raw[..]).map_err(|e| e.to_string())? } else { raw };
        let bytes = pack::aligned(&raw);
        let st = {
            let f = pack::open(&bytes).map_err(|e| e.to_string())?;
            State::from_code(f.state).ok_or("the file has no state")?
        };
        let path = self.dir.join(file_name(st));
        let tmp = path.with_extension("pack.tmp");
        std::fs::write(&tmp, &raw).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
        self.states.retain(|k| k.state != st);
        self.states.push(Kept { state: st, map: map(&path)? });
        Ok(st)
    }

    /// The states on the phone: count, then each one's code, refresh sequence, build time and size in bytes.
    pub fn states(&self) -> Vec<u8> {
        let mut o = Out::ok();
        o.u32(self.states.len() as u32);
        for k in &self.states {
            let f = k.file();
            o.text(k.state.usps()).i64(f.seq.to_native() as i64).i64(f.built_at.to_native()).i64(k.map.len() as i64);
        }
        o.finish()
    }

    /// A search (`Core.search`). The request: the state (empty for the first on the phone), the pin's latitude and
    /// longitude, the miles around it, 1 to show each product once, the most rows to give, and typed text. The answer:
    /// offers, stores, the search's milliseconds, then the rows: name, brand, store, city, weight in grams, the size's
    /// label, price, the price that counts, its price per gram, miles, source, and the product's offers and stores.
    pub fn search(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut r = In::new(request);
        let (state, lat, lon, miles, group, limit, q) = (r.text()?, r.f64()?, r.f64()?, r.f64()?, r.u8()?, r.u32()?, r.text()?);
        let kept = if state.is_empty() {
            self.states.first().ok_or("No state is downloaded yet")?
        } else {
            self.states.iter().find(|k| k.state.usps().eq_ignore_ascii_case(state)).ok_or_else(|| format!("{state} isn't downloaded"))?
        };
        let body = serde_json::json!({
            "area": { "type": "Point", "coordinates": [lon, lat] },
            "travelMiles": miles,
            "group": group == 1,
            "limit": limit,
            "q": (!q.is_empty()).then_some(q),
        });
        let query: search::Query = serde_json::from_value(body).map_err(|e| e.to_string())?;
        let started = Instant::now();
        let result = search::search(kept.file(), &query, now_ms()).map_err(|e| e.0)?;
        let took = started.elapsed().as_secs_f64() * 1000.0;
        let items = result["items"].as_array().map_or(&[][..], Vec::as_slice);
        let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
        let num = |v: &serde_json::Value| v.as_f64().unwrap_or(f64::NAN);
        let mut o = Out::ok();
        o.u32(result["total"]["offers"].as_u64().unwrap_or(0) as u32)
            .u32(result["total"]["stores"].as_u64().unwrap_or(0) as u32)
            .f64(took)
            .u32(items.len() as u32);
        for it in items {
            o.text(&text(&it["name"])).text(&text(&it["brand"])).text(&text(&it["storeName"])).text(&text(&it["city"]));
            o.f64(num(&it["weightG"])).text(&text(&it["label"])).f64(num(&it["price"])).f64(num(&it["effPrice"]));
            o.f64(num(&it["effPricePerG"])).f64(num(&it["miles"])).text(&text(&it["source"]));
            o.u32(it["groupOffers"].as_u64().unwrap_or(0) as u32).u32(it["groupStores"].as_u64().unwrap_or(0) as u32);
        }
        Ok(o.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real state file when `POTHOLE_TEST_PACK` names one (such as Oklahoma's from `pothole-cli pack`): imported,
    /// opened again, and searched around Tulsa.
    #[test]
    fn import_and_search() {
        let Some(file) = std::env::var_os("POTHOLE_TEST_PACK") else { return };
        let dir = tempfile::tempdir().unwrap();
        let mut phone = Phone::open(dir.path()).unwrap();
        let st = phone.import(Path::new(&file)).unwrap();
        let phone = Phone::open(dir.path()).unwrap();
        assert_eq!(phone.states.len(), 1);
        let mut req = Out::default();
        req.text(st.usps()).f64(36.154).f64(-95.9928).f64(25.0).u8(1).u32(5).text("blue dream");
        let answer = phone.search(&req.finish()).unwrap();
        let mut a = In::new(&answer);
        assert_eq!(a.u8().unwrap(), 0);
        let (offers, stores, ms, rows) = (a.u32().unwrap(), a.u32().unwrap(), a.f64().unwrap(), a.u32().unwrap());
        eprintln!("{offers} offers at {stores} stores in {ms:.1} ms, {rows} rows; first: {}", a.text().unwrap());
        assert!(rows > 0 && rows <= 5);
    }
}
