//! What the phone keeps of its own (PLAN-REWRITE.md "Android app": "There are no logins, so each device is its own
//! user ... live only on that device, written by Rust"): its settings, the trip cart, saved searches with their alerts,
//! and finished trips. One file, `profile.json` in the app's files folder, written whole (under a temporary name, then
//! renamed) after every change. Kotlin never reads it; it asks through `Core.profile`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Discount {
    /// None for every store.
    pub store_id: Option<u32>,
    /// None for every brand.
    pub brand: Option<String>,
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
    pub lat: f64,
    pub lon: f64,
    pub name: String,
    pub size: String,
    pub weight_g: Option<f64>,
    pub thc_mg: Option<f64>,
    pub product_type: Option<String>,
    pub license: Option<String>,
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
}

/// One store of a finished trip: what was bought there, its subtotal, estimated tax and what was paid.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct TripStop {
    pub store: String,
    pub city: String,
    pub items: Vec<String>,
    pub subtotal: f64,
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
        std::fs::read(Self::path(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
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
}
