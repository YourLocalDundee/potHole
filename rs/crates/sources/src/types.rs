//! What every source hands on: its listing of a store and its normalized menu items (`src/ingest/types.ts`). The
//! fields and their JSON names are the TypeScript ones, so a parity test compares the two directly.

use model::WeekHours;
use normalize::deals::{iso, DealInfo};
use normalize::products::NameParts;
use serde::ser::{SerializeMap, Serializer};
use serde::Serialize;
use serde_json::Value;

/// A store's hours as the TypeScript writes them: `{ "sun": [[open, close]], ... }`, days the source didn't give
/// left out.
pub fn serialize_hours<S: Serializer>(h: &Option<WeekHours>, s: S) -> Result<S::Ok, S::Error> {
    let Some(h) = h else { return s.serialize_none() };
    let mut m = s.serialize_map(None)?;
    for (d, list) in normalize::hours::DAYS.iter().zip(&h.days) {
        if let Some(l) = list {
            m.serialize_entry(d, &l.iter().map(|w| [w.open, w.close]).collect::<Vec<_>>())?;
        }
    }
    m.end()
}

/// One deal as a source gives it: the classified line plus the source's id and label.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDeal {
    pub title: String,
    pub kind: Option<&'static str>,
    pub pct: Option<f64>,
    pub amount: Option<f64>,
    pub eligibility: Vec<&'static str>,
    pub weekdays: Vec<u8>,
    pub ends_at: Option<String>,
    pub source_deal_id: String,
    pub discount_label: Option<String>,
    /// The deal's whole text; the key is left out when the source has none to give, null when it was empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Option<String>>,
}

impl SourceDeal {
    pub fn from_info(info: DealInfo, source_deal_id: String, discount_label: Option<String>) -> SourceDeal {
        SourceDeal {
            title: info.title,
            kind: info.kind.map(|k| k.text()),
            pct: info.pct,
            amount: info.amount,
            eligibility: info.eligibility.iter().map(|e| e.text()).collect(),
            weekdays: info.weekdays,
            ends_at: info.ends_at.map(iso),
            source_deal_id,
            discount_label,
            detail: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStore {
    pub source: &'static str,
    pub source_store_id: String,
    pub slug: Value,
    pub name: Value,
    pub address: Value,
    pub city: Value,
    /// USPS code.
    pub state: Option<String>,
    pub zip: Value,
    pub phone: Value,
    pub lat: Value,
    pub lon: Value,
    pub menu_url: Value,
    pub has_menu: Option<bool>,
    pub taxes_included_flag: Value,
    pub says_out_the_door: Option<bool>,
    #[serde(serialize_with = "serialize_hours")]
    pub hours: Option<WeekHours>,
    pub timezone: Value,
    /// medical, recreational or hybrid, as the source says.
    pub license_type: Value,
    pub license_number: Value,
    pub services: Value,
    pub paid_placement: Option<String>,
    pub website: Value,
    pub deals: Vec<SourceDeal>,
    /// Saved deals whose id starts with this are kept even when not in `deals` (their feed failed). Weedmaps only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_deals_prefix: Option<Option<String>>,
    #[serde(skip)]
    pub raw: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedPrice {
    pub tier: u32,
    pub price: f64,
    pub original_price: Option<f64>,
    pub on_sale: Option<bool>,
    pub label: Value,
    pub weight_g: Option<f64>,
    pub weight_source: String,
    pub price_per_g: Option<f64>,
    pub price_per100mg_thc: Option<f64>,
    pub flags: Vec<String>,
    /// How many the store has of this size, when the source says (Dutchie).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock: Option<Option<i64>>,
}

/// `NameParts` with the TypeScript's JSON names.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NamePartsJson {
    pub brand: Option<String>,
    pub product: String,
    pub category: Option<String>,
    pub weight_g: Option<f64>,
    pub pack_count: Option<u32>,
    pub confidence: &'static str,
}

impl From<NameParts> for NamePartsJson {
    fn from(p: NameParts) -> NamePartsJson {
        NamePartsJson {
            brand: p.brand,
            product: p.product,
            category: p.category,
            weight_g: p.weight_g,
            pack_count: p.pack_count,
            confidence: p.confidence.text(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Terpene {
    pub name: String,
    pub value: Value,
    pub unit: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedItem {
    pub source_item_id: String,
    pub name: String,
    pub brand: Option<String>,
    pub product_type: String,
    pub subtype: Option<String>,
    pub strain_type: Option<&'static str>,
    pub form: Option<&'static str>,
    pub infused: Option<bool>,
    pub thc: Option<f64>,
    pub thc_unit: Option<String>,
    pub thc_mg: Option<f64>,
    pub cbd: Option<f64>,
    pub cbd_unit: Option<String>,
    pub item_url: Option<String>,
    pub source_updated_at: Value,
    /// medical or recreational, as the source says.
    pub license_type: Option<String>,
    pub product_key: String,
    /// The source's own catalog product id.
    pub catalog_id: Option<String>,
    pub image_url: Option<String>,
    pub name_parts: NamePartsJson,
    /// Where `strain_type` came from.
    pub strain_source: Option<&'static str>,
    pub thca: Option<f64>,
    pub terpenes: Option<Vec<Terpene>>,
    pub deal_title: Option<String>,
    pub pack_count: Option<u32>,
    pub prices: Vec<NormalizedPrice>,
}

/// A JSON value with undefined and null both as null (`x ?? null`).
pub fn or_null(v: Option<&Value>) -> Value {
    v.cloned().unwrap_or(Value::Null)
}
