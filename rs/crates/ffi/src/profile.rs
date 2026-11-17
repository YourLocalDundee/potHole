//! What the phone keeps of its own (PLAN-REWRITE.md "Android app": "There are no logins, so each device is its own
//! user ... live only on that device, written by Rust"): its settings, the trip cart, saved searches with their alerts,
//! and finished trips. One file, `profile.json` in the app's files folder, written whole (under a temporary name, then
//! renamed) after every change. Kotlin never reads it; it asks through `Core.profile`.

use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

/// A number JSON wrote as null (NaN and infinities are written so) reads back as NaN.
fn nan_or<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// Reads one of the phone's own files. One that's there but doesn't read is kept beside it as `<name>.unread`, so
/// the next save doesn't lose it.
fn load_file<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = std::fs::read(path) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = std::fs::copy(path, path.with_extension("unread"));
        T::default()
    })
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Discount {
    /// None for every store.
    pub store_id: Option<u32>,
    /// None for every brand.
    pub brand: Option<String>,
    #[serde(deserialize_with = "nan_or")]
    pub pct: f64,
}

/// Settings (today's Settings screen): which price counts, deals you qualify for and your discounts.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "best", "sale" or "regular".
    pub price_basis: String,
    /// `Eligibility` texts: veteran, senior, first_time, industry, student, medical.
    pub eligibility: Vec<String>,
    pub discounts: Vec<Discount>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { price_basis: "best".into(), eligibility: vec![], discounts: vec![] }
    }
}

/// One item at one store in the trip cart, as the result showed it when added.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct CartLine {
    pub item_id: i64,
    pub tier: u32,
    pub store_id: u32,
    pub store: String,
    pub city: String,
    pub state: String,
    #[serde(deserialize_with = "nan_or")]
    pub lat: f64,
    #[serde(deserialize_with = "nan_or")]
    pub lon: f64,
    pub name: String,
    pub size: String,
    pub weight_g: Option<f64>,
    pub thc_mg: Option<f64>,
    pub product_type: Option<String>,
    pub license: Option<String>,
    #[serde(deserialize_with = "nan_or")]
    pub price: f64,
    pub after_tax: Option<f64>,
    /// Ticked off on the way.
    pub done: bool,
    /// For the bill (`CartItem`): the regular price when on sale, the search's tax rate and whether the store's prices
    /// include tax, and the typical price nearby for this size.
    pub original_price: Option<f64>,
    pub tax_rate: Option<f64>,
    pub tax_included: bool,
    pub typical_price: Option<f64>,
}

/// A saved search: its request (the bytes `Core.search` takes) and its alert.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Saved {
    pub id: u32,
    pub name: String,
    pub request: Vec<u8>,
    /// "", new_low, drop, new_match or follow_cheapest (`ALERT_KINDS`).
    pub alert: String,
    #[serde(deserialize_with = "nan_or")]
    pub drop_pct: f64,
    pub last_best: Option<f64>,
    pub last_best_label: Option<String>,
    pub seen_keys: Vec<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Alert {
    pub saved_id: u32,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub at: i64,
    /// Marked read on the Saved screen (the old web app's "Mark read").
    pub read: bool,
}

/// One store of a finished trip: what was bought there, its subtotal, estimated tax and what was paid.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct TripStop {
    pub store: String,
    pub city: String,
    pub items: Vec<String>,
    #[serde(deserialize_with = "nan_or")]
    pub subtotal: f64,
    #[serde(deserialize_with = "nan_or")]
    pub tax: f64,
    pub paid: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Trip {
    pub at: i64,
    pub stops: Vec<TripStop>,
    /// Receipt photos kept in the app's folder.
    pub photos: Vec<String>,
    /// What the trip saved against the typical prices nearby (or the regular price when on sale), when it was
    /// finished: the old web app's "Saved" by month.
    pub saved: f64,
}

/// State updates from minime (`updates`).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Updates {
    /// Where the state files are (empty for minime's, `updates::STATES_URL`).
    pub url: String,
    /// When the phone last asked (ms), and last reached the server.
    pub last_check: i64,
    pub last_ok: i64,
    /// Why the last update didn't reach the server or failed ("" when it went well).
    pub note: String,
    /// The miles around the phone its own refresh covers when minime can't be reached (`backup`); None for 25, 0 for
    /// the whole state.
    pub backup_miles: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub settings: Settings,
    pub cart: Vec<CartLine>,
    /// What the receipt said at each store on the trip, by store id (the bill's Paid boxes).
    pub cart_paid: std::collections::BTreeMap<u32, f64>,
    /// The planned visiting order of the cart's stores (`Core.trip`); stores not in it come after, in the order added.
    pub cart_order: Vec<u32>,
    pub saved: Vec<Saved>,
    pub alerts: Vec<Alert>,
    pub trips: Vec<Trip>,
    pub next_id: u32,
    pub updates: Updates,
}

impl Profile {
    fn path(dir: &Path) -> PathBuf {
        dir.join("profile.json")
    }

    /// The phone's profile, or a new one.
    pub fn load(dir: &Path) -> Profile {
        load_file(&Self::path(dir))
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let path = Self::path(dir);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}

/// One category's numbers in a price tracker for a day: the whole tracker's (store 0) or one store's.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct TrackLine {
    pub store_id: u32,
    pub category: String,
    /// Typical (median) and cheapest unit price: per gram, per 100 mg THC for edibles and drinks, else per item; NaN
    /// when none.
    #[serde(deserialize_with = "nan_or")]
    pub typical: f64,
    #[serde(deserialize_with = "nan_or")]
    pub cheapest: f64,
    pub listed: u32,
    pub in_stock: u32,
    pub on_sale: u32,
    /// Sales whose "was" price is above the regular price of the last 45 days (the fake-sale flag).
    pub fake_sales: u32,
}

/// A day of a tracker's numbers (days since 1970), by category for the whole tracker.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct TrackDay {
    pub day: i32,
    pub lines: Vec<TrackLine>,
}

/// A price tracker (PLAN-REWRITE.md "Price trackers"): an area, a list of stores, a product or a brand, as the search
/// requests that cover it (one per state), and its numbers.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Tracker {
    pub id: u32,
    pub name: String,
    /// "area", "stores", "product" or "brand".
    pub kind: String,
    pub requests: Vec<Vec<u8>>,
    /// A store list's stores.
    pub store_ids: Vec<u32>,
    /// Only these categories (product types); every one when empty.
    pub categories: Vec<String>,
    pub created_at: i64,
    /// The baseline's day: the tracker's first day until Reset baseline.
    pub baseline_day: i32,
    /// Oldest first; the days before it was made come from the state file's price history.
    pub days: Vec<TrackDay>,
    /// Each store's lines at the baseline and now, for ranking stores by how much they moved.
    pub baseline_stores: Vec<TrackLine>,
    pub latest_stores: Vec<TrackLine>,
    /// The fake sales found at the last update, described.
    pub fakes: Vec<String>,
}

/// The phone's price trackers: `trackers.json`, written whole as the profile is.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Trackers {
    pub list: Vec<Tracker>,
    pub next_id: u32,
}

impl Trackers {
    fn path(dir: &Path) -> PathBuf {
        dir.join("trackers.json")
    }

    pub fn load(dir: &Path) -> Trackers {
        load_file(&Self::path(dir))
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let path = Self::path(dir);
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_read_again() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Profile::load(dir.path()), Profile::default());
        let mut p = Profile::default();
        p.settings.eligibility.push("veteran".into());
        p.cart.push(CartLine { item_id: 7, name: "Blue Dream".into(), price: 30.0, ..Default::default() });
        p.save(dir.path()).unwrap();
        assert_eq!(Profile::load(dir.path()), p);
    }

    /// NaN (a cart store with no map position) is written as null and reads back as NaN, not as an unreadable file
    /// that loses the whole profile; a file that still doesn't read is kept aside.
    #[test]
    fn nan_and_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Profile::default();
        p.cart.push(CartLine { item_id: 7, lat: f64::NAN, lon: f64::NAN, price: 30.0, ..Default::default() });
        p.save(dir.path()).unwrap();
        let back = Profile::load(dir.path());
        assert_eq!(back.cart.len(), 1);
        assert!(back.cart[0].lat.is_nan());
        let mut t = Trackers::default();
        t.list.push(Tracker { id: 1, days: vec![TrackDay { day: 1, lines: vec![TrackLine { typical: f64::NAN, cheapest: f64::NAN, ..Default::default() }] }], ..Default::default() });
        t.save(dir.path()).unwrap();
        assert_eq!(Trackers::load(dir.path()).list.len(), 1);
        std::fs::write(dir.path().join("profile.json"), b"{ not json").unwrap();
        assert_eq!(Profile::load(dir.path()), Profile::default());
        assert_eq!(std::fs::read(dir.path().join("profile.unread")).unwrap(), b"{ not json");
    }
}
