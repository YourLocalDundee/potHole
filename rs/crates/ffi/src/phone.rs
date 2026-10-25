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

    /// A search (`Core.search`). The request:
    /// - the state (empty for the first on the phone);
    /// - the area: 0 then a pin's latitude and longitude, or 1 then shapes (count, then each one's points as count
    ///   and longitude, latitude pairs: the whole shapes `shape` gave);
    /// - the miles around it, the nearest stores to take instead (0 for none), 1 to show each product once, the most rows
    ///   to give, typed text;
    /// - the sort ("" for cheapest per gram);
    /// - the filters, any of the search's by name (`search::Filters`): a count, then each one's name and kind with its
    ///   value: 0 texts (count, then each), 1 a number, 2 yes, 3 numbers (count, then each), 4 whole numbers (count,
    ///   then each as a u32), 5 a text.
    ///
    /// The answer: offers, stores, the search's milliseconds and the area's square miles; the rows (count, then each
    /// one's name, brand, store, city, weight in grams, the size's label, price, the price that counts, its price per
    /// gram, miles, source, the product's offers and stores, then its item id, store id, price before a sale, price
    /// after tax, typical price per gram nearby, trust (0 to 100), who can buy it, THC and its unit, stock (-1 when not
    /// said), the deal's reasons and the trust notes, each joined with "; "); the store pins (count, then each one's id, latitude,
    /// longitude, name, matches, colour as ARGB and label); then the filter choices with their counts (count, then each
    /// list's name and its choices: value, count and label).
    pub fn search(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut r = In::new(request);
        let state = r.text()?;
        let kept = if state.is_empty() {
            self.states.first().ok_or("No state is downloaded yet")?
        } else {
            self.states.iter().find(|k| k.state.usps().eq_ignore_ascii_case(state)).ok_or_else(|| format!("{state} isn't downloaded"))?
        };
        let (area, shapes) = match r.u8()? {
            0 => {
                let (lat, lon) = (r.f64()?, r.f64()?);
                (serde_json::json!({ "type": "Point", "coordinates": [lon, lat] }), None)
            }
            _ => {
                let mut polys: Vec<Vec<[f64; 2]>> = Vec::new();
                for _ in 0..r.u32()? {
                    let n = r.u32()?;
                    polys.push((0..n).map(|_| Ok([r.f64()?, r.f64()?])).collect::<Result<_, String>>()?);
                }
                let coords: Vec<Vec<Vec<[f64; 2]>>> = polys.iter().map(|p| vec![p.clone()]).collect();
                (serde_json::json!({ "type": "MultiPolygon", "coordinates": coords }), Some(polys))
            }
        };
        let (miles, nearest, group, limit, q) = (r.f64()?, r.u32()?, r.u8()?, r.u32()?, r.text()?);
        let sort = r.text()?;
        let mut filters = serde_json::Map::new();
        for _ in 0..r.u32()? {
            let name = r.text()?.to_owned();
            let value = match r.u8()? {
                0 => serde_json::json!((0..r.u32()?).map(|_| r.text().map(str::to_owned)).collect::<Result<Vec<_>, _>>()?),
                1 => serde_json::json!(r.f64()?),
                2 => serde_json::json!(true),
                3 => serde_json::json!((0..r.u32()?).map(|_| r.f64()).collect::<Result<Vec<_>, _>>()?),
                4 => serde_json::json!((0..r.u32()?).map(|_| r.u32()).collect::<Result<Vec<_>, _>>()?),
                _ => serde_json::json!(r.text()?),
            };
            filters.insert(name, value);
        }
        let body = serde_json::json!({
            "area": area,
            "travelMiles": if nearest > 0 { 0.0 } else { miles },
            "nearest": (nearest > 0).then_some(nearest),
            "group": group == 1,
            "limit": limit,
            "q": (!q.is_empty()).then_some(q),
            "sort": if sort.is_empty() { "price_per_g" } else { sort },
            "filters": filters,
        });
        let query: search::Query = serde_json::from_value(body).map_err(|e| e.to_string())?;
        let started = Instant::now();
        let result = search::search(kept.file(), &query, now_ms()).map_err(|e| e.0)?;
        let took = started.elapsed().as_secs_f64() * 1000.0;
        let square_miles = match &shapes {
            Some(polys) => polys.iter().map(|p| search::shape::square_miles(std::slice::from_ref(p))).sum(),
            None if miles > 0.0 && nearest == 0 => std::f64::consts::PI * miles * miles,
            None => f64::NAN,
        };
        let items = result["items"].as_array().map_or(&[][..], Vec::as_slice);
        let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
        let num = |v: &serde_json::Value| v.as_f64().unwrap_or(f64::NAN);
        let mut o = Out::ok();
        o.u32(result["total"]["offers"].as_u64().unwrap_or(0) as u32)
            .u32(result["total"]["stores"].as_u64().unwrap_or(0) as u32)
            .f64(took)
            .f64(square_miles)
            .u32(items.len() as u32);
        for it in items {
            o.text(&text(&it["name"])).text(&text(&it["brand"])).text(&text(&it["storeName"])).text(&text(&it["city"]));
            o.f64(num(&it["weightG"])).text(&text(&it["label"])).f64(num(&it["price"])).f64(num(&it["effPrice"]));
            o.f64(num(&it["effPricePerG"])).f64(num(&it["miles"])).text(&text(&it["source"]));
            o.u32(it["groupOffers"].as_u64().unwrap_or(0) as u32).u32(it["groupStores"].as_u64().unwrap_or(0) as u32);
            let joined = |v: &serde_json::Value| v.as_array().map_or(String::new(), |a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("; "));
            o.i64(it["id"].as_i64().unwrap_or(0)).u32(it["storeId"].as_u64().unwrap_or(0) as u32);
            o.f64(num(&it["originalPrice"])).f64(num(&it["afterTax"])).f64(num(&it["typicalPricePerG"])).f64(num(&it["confidence"]));
            o.text(&text(&it["licenseType"])).f64(num(&it["thc"])).text(&text(&it["thcUnit"])).i64(it["stock"].as_i64().unwrap_or(-1));
            o.text(&joined(&it["dealReasons"])).text(&joined(&it["confidenceNotes"]));
        }
        // Pins coloured by each store's cheapest matching price per gram, green to red (`priceColor`).
        let stores = result["stores"].as_array().map_or(&[][..], Vec::as_slice);
        let best: Vec<f64> = stores.iter().filter_map(|x| x["bestPricePerG"].as_f64()).collect();
        let (lo, hi) = (best.iter().copied().fold(f64::INFINITY, f64::min), best.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        o.u32(stores.len() as u32);
        for x in stores {
            let matches = x["matches"].as_u64().unwrap_or(0) as u32;
            let ppg = x["bestPricePerG"].as_f64();
            let colour = if matches > 0 { price_colour(ppg, lo, hi) } else { GREY };
            let label = ppg.map_or(String::new(), |v| format!("${v:.2}/g"));
            o.u32(x["id"].as_u64().unwrap_or(0) as u32);
            o.f64(num(&x["lat"])).f64(num(&x["lon"])).text(&text(&x["name"])).u32(matches).u32(colour).text(&label);
        }
        let facets = result["facets"].as_object().cloned().unwrap_or_default();
        o.u32(facets.len() as u32);
        for (name, list) in &facets {
            let list = list.as_array().map_or(&[][..], Vec::as_slice);
            o.text(name).u32(list.len() as u32);
            for f in list {
                o.text(&text(&f["value"])).u32(f["count"].as_u64().unwrap_or(0) as u32).text(&text(&f["label"]));
            }
        }
        Ok(o.finish())
    }
}

/// A pin with no price per gram.
const GREY: u32 = 0xFF9C_A3AF;

/// `priceColor`: green at the cheapest, amber in the middle, red at the dearest, as opaque ARGB.
pub fn price_colour(v: Option<f64>, min: f64, max: f64) -> u32 {
    let Some(v) = v.filter(|v| v.is_finite()) else { return GREY };
    let t = if max > min { ((v - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    const STOPS: [[f64; 3]; 3] = [[21.0, 128.0, 61.0], [202.0, 138.0, 4.0], [185.0, 28.0, 28.0]];
    let (a, b, u) = if t < 0.5 { (STOPS[0], STOPS[1], t * 2.0) } else { (STOPS[1], STOPS[2], (t - 0.5) * 2.0) };
    let c = |i: usize| (a[i] + (b[i] - a[i]) * u).round() as u32;
    0xFF00_0000 | (c(0) << 16) | (c(1) << 8) | c(2)
}

/// A ring as an answer: square miles, then the points (count, then longitude, latitude pairs).
fn ring_answer(ring: &[[f64; 2]]) -> Vec<u8> {
    let mut o = Out::ok();
    o.f64(search::shape::square_miles(&[ring.to_vec()])).u32(ring.len() as u32);
    for p in ring {
        o.f64(p[0]).f64(p[1]);
    }
    o.finish()
}

/// `Core.shape`: a drawn outline (count, then longitude, latitude pairs) as one whole shape (`search::shape`).
pub fn shape(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let line: Vec<[f64; 2]> = (0..r.u32()?).map(|_| Ok([r.f64()?, r.f64()?])).collect::<Result<_, String>>()?;
    let ring = search::shape::whole_shape(&line).ok_or("Draw a bigger area")?;
    Ok(ring_answer(&ring))
}

/// `Core.circle`: the circle a pin (latitude, longitude) and miles make, for the map.
pub fn circle(request: &[u8]) -> Result<Vec<u8>, String> {
    let mut r = In::new(request);
    let (lat, lon, miles) = (r.f64()?, r.f64()?, r.f64()?);
    Ok(ring_answer(&search::shape::circle(lat, lon, miles, 96)))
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
        req.text(st.usps()).u8(0).f64(36.154).f64(-95.9928).f64(25.0).u32(0).u8(1).u32(5).text("blue dream");
        req.text("").u32(1).text("productTypes").u8(0).u32(1).text("Flower");
        let answer = phone.search(&req.finish()).unwrap();
        let mut a = In::new(&answer);
        assert_eq!(a.u8().unwrap(), 0);
        let (offers, stores, ms, _sq, rows) = (a.u32().unwrap(), a.u32().unwrap(), a.f64().unwrap(), a.f64().unwrap(), a.u32().unwrap());
        eprintln!("{offers} offers at {stores} stores in {ms:.1} ms, {rows} rows; first: {}", a.text().unwrap());
        assert!(rows > 0 && rows <= 5);
    }

    #[test]
    fn pin_colours() {
        assert_eq!(price_colour(Some(5.0), 5.0, 10.0), 0xFF15_803D);
        assert_eq!(price_colour(Some(10.0), 5.0, 10.0), 0xFFB9_1C1C);
        assert_eq!(price_colour(None, 5.0, 10.0), GREY);
        let mut req = Out::default();
        req.u32(4).f64(0.0).f64(0.0).f64(0.1).f64(0.1).f64(0.1).f64(0.0).f64(0.0).f64(0.1);
        let a = shape(&req.finish()).unwrap();
        let mut a = In::new(&a);
        assert_eq!(a.u8().unwrap(), 0);
        assert!(a.f64().unwrap() > 0.0);
    }
}
