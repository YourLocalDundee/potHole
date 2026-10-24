//! The records the LMDB master store keeps (PLAN-REWRITE.md "Master store on minime") and `pack` flattens into state
//! files. Repeated text is a `StrId` into the `strings` database; money is cents, weights milligrams, positions
//! micro-degrees, times milliseconds since 1970 (UTC), so each field is a fixed width.

use crate::codes::{
    Bits, DealKind, Eligibility, Form, License, PotencyUnit, ProductType, Service, Source, StrainSource, StrainType,
    WeightSource,
};
use crate::states::State;

macro_rules! archived {
    ($($item:item)+) => {
        $(
            #[derive(Clone, Debug, PartialEq)]
            #[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
            #[rkyv(derive(Debug))]
            $item
        )+
    };
}

archived! {
    /// A piece of text stored once in the `strings` database (or a state file's string blob).
    #[derive(Copy, Eq, Hash, PartialOrd, Ord)]
    pub struct StrId(pub u32);

    /// Milliseconds since 1970-01-01 UTC.
    #[derive(Copy, Eq, Hash, PartialOrd, Ord)]
    pub struct Time(pub i64);

    /// One opening window in minutes after local midnight. A close above 1440 runs past midnight.
    #[derive(Copy, Eq)]
    pub struct Span {
        pub open: u16,
        pub close: u16,
    }

    /// A store's week, Sunday first (`WeekHours` in `src/lib/hours.ts`). None: the source didn't say for that day.
    /// An empty list: closed that day.
    #[derive(Default, Eq)]
    pub struct WeekHours {
        pub days: [Option<Vec<Span>>; 7],
    }

    /// The days a deal runs as bits, Sunday = bit 0. Empty: any day.
    #[derive(Copy, Default, Eq, Hash)]
    pub struct Weekdays(pub u8);

    /// THC or CBD as the source gives it.
    #[derive(Copy)]
    pub struct Potency {
        pub value: f32,
        pub unit: PotencyUnit,
    }

    /// `stores`: one real store, matched across sources.
    pub struct Store {
        pub id: u32,
        pub name: StrId,
        pub address: Option<StrId>,
        pub city: Option<StrId>,
        pub state: Option<State>,
        pub zip: Option<StrId>,
        pub phone: Option<StrId>,
        pub lat_e6: i32,
        pub lon_e6: i32,
        pub hours: Option<WeekHours>,
        pub timezone: Option<StrId>,
        pub license: Option<License>,
        pub license_number: Option<StrId>,
        /// `Service` codes.
        pub services: Bits,
        pub website: Option<StrId>,
    }

    /// `store_sources`: how one source lists a store. Keyed by source and the source's own store id; the raw JSON
    /// stays out.
    pub struct StoreSource {
        pub store_id: u32,
        pub source: Source,
        pub menu_url: Option<StrId>,
        pub has_menu: Option<bool>,
        pub taxes_included_flag: Option<bool>,
        pub says_out_the_door: Option<bool>,
        pub paid_placement: Option<StrId>,
        /// Whether the last refresh saved the menu or kept the one before (`menu_status`: fresh, kept).
        pub menu_kept: Option<bool>,
        pub menu_note: Option<StrId>,
        pub fetched_at: Time,
        pub menu_fetched_at: Option<Time>,
        pub last_seen_at: Option<Time>,
        /// When this source last finished the store (`got_at`), for skipping it in the same refresh cycle.
        pub got_at: Option<Time>,
        pub missing_count: u16,
    }

    /// `menu_items`: one product on one store's menu from one source.
    pub struct Item {
        pub store_id: u32,
        pub source: Source,
        pub name: StrId,
        pub brand: Option<StrId>,
        pub product_type: ProductType,
        pub subtype: Option<StrId>,
        pub strain: Option<StrainType>,
        pub strain_source: Option<StrainSource>,
        pub form: Option<Form>,
        pub infused: Option<bool>,
        pub thc: Option<Potency>,
        pub thc_mg: Option<f32>,
        pub thca: Option<f32>,
        pub cbd: Option<Potency>,
        pub license: Option<License>,
        pub product_key: StrId,
        pub catalog_id: Option<StrId>,
        pub item_url: Option<StrId>,
        pub image_url: Option<StrId>,
        pub deal_title: Option<StrId>,
        pub pack_count: Option<u8>,
        pub source_updated_at: Option<Time>,
        pub fetched_at: Time,
        pub removed_at: Option<Time>,
    }

    /// `prices`: one size of an item.
    pub struct Price {
        pub tier: u8,
        pub cents: u32,
        pub original_cents: Option<u32>,
        pub on_sale: Option<bool>,
        pub label: Option<StrId>,
        pub weight_mg: Option<u32>,
        pub weight_source: Option<WeightSource>,
        /// The pack size in a multipack weight source.
        pub pack_count: Option<u8>,
        /// The weight the name states when it disagrees with the price's own by more than 20% (today's only price
        /// flag, "name says 0.5 g but price is for 2.5 g").
        pub name_weight_mg: Option<u32>,
        /// How many the store has of this size, when the source says (Dutchie).
        pub stock: Option<u32>,
    }

    /// `price_history`: a price as it was at one refresh.
    pub struct PricePoint {
        pub observed_at: Time,
        pub cents: u32,
        pub original_cents: Option<u32>,
        pub on_sale: Option<bool>,
        pub weight_mg: Option<u32>,
    }

    /// `store_deals`: one deal a store runs.
    pub struct Deal {
        pub store_id: u32,
        pub source: Source,
        pub title: StrId,
        pub kind: Option<DealKind>,
        pub pct: Option<f32>,
        pub amount_cents: Option<u32>,
        /// `Eligibility` codes.
        pub eligibility: Bits,
        pub weekdays: Weekdays,
        pub ends_at: Option<Time>,
        pub discount_label: Option<StrId>,
        pub detail: Option<StrId>,
    }
}

impl Weekdays {
    pub fn of(days: impl IntoIterator<Item = u8>) -> Weekdays {
        Weekdays(days.into_iter().fold(0, |b, d| b | 1 << d))
    }

    /// 0 = Sunday.
    pub fn has(self, day: u8) -> bool {
        self.0 & 1 << day != 0
    }

    pub fn days(self) -> impl Iterator<Item = u8> {
        (0..7).filter(move |&d| self.has(d))
    }
}

impl Price {
    /// "name says 0.5 g but price is for 2.5 g", as today's `flags` text.
    pub fn flags(&self) -> Vec<String> {
        match (self.name_weight_mg, self.weight_mg) {
            (Some(name), Some(w)) => vec![format!("name says {} g but price is for {} g", grams(name), grams(w))],
            _ => Vec::new(),
        }
    }

    /// Today's `weight_source` text, with the pack numbers put back.
    pub fn weight_source_text(&self) -> String {
        match (self.weight_source, self.pack_count) {
            (Some(WeightSource::Multipack), Some(n)) => {
                let piece = self.weight_mg.map_or(0, |w| w / n as u32);
                format!("multipack in name ({n} × {} g)", grams(piece))
            }
            (Some(WeightSource::OnePieceOfPack), Some(n)) => {
                format!("one piece of a {n}-pack (too cheap for the whole pack)")
            }
            (Some(w), _) => w.text().to_owned(),
            (None, _) => String::new(),
        }
    }
}

/// Milligrams as grams the way JavaScript prints a number: 500 -> "0.5", 28000 -> "28", 2830 -> "2.83".
pub fn grams(mg: u32) -> String {
    let whole = mg / 1000;
    let frac = mg % 1000;
    if frac == 0 {
        return whole.to_string();
    }
    let digits = format!("{frac:03}");
    format!("{whole}.{}", digits.trim_end_matches('0'))
}

/// Grams to milligrams, rounded the way `round(g, 3)` does.
pub fn mg(grams: f64) -> u32 {
    (grams * 1000.0).round() as u32
}

/// Dollars to cents, rounded.
pub fn cents(dollars: f64) -> u32 {
    (dollars * 100.0).round() as u32
}

impl Store {
    pub fn sells(&self, s: Service) -> bool {
        self.services.has(s)
    }
}

impl Deal {
    pub fn is_for(&self, e: Eligibility) -> bool {
        self.eligibility.has(e)
    }
}
