//! The records the LMDB master store keeps (PLAN-REWRITE.md "Master store on minime") and `pack` flattens into state
//! files. Repeated text is a `StrId` into the `strings` database; positions are micro-degrees and times milliseconds
//! since 1970 (UTC). Money and weights are f64 dollars and grams, the same numbers today's TypeScript works with:
//! Postgres holds prices finer than a cent (196 on 2026-10-24, such as 20.00005) and weights past what milligrams fit
//! in a u32, so cents and u32 milligrams would lose them. State files pack cents and milligrams.

use crate::codes::{Bits, DealKind, Eligibility, Form, License, PotencyUnit, ProductType, Service, Source, StrainSource, StrainType};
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
        pub value: f64,
        pub unit: Option<PotencyUnit>,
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
        /// `Service` codes; None when no source said.
        pub services: Option<Bits>,
        pub created_at: Time,
        pub updated_at: Time,
    }

    /// `store_sources`: how one source lists a store, keyed by the source and its own store id. The raw JSON stays
    /// out.
    pub struct StoreSource {
        pub store_id: u32,
        pub source: Source,
        pub slug: Option<StrId>,
        pub name: Option<StrId>,
        pub address: Option<StrId>,
        pub city: Option<StrId>,
        /// The source's state text, as given.
        pub state: Option<StrId>,
        pub zip: Option<StrId>,
        pub phone: Option<StrId>,
        pub lat: Option<f64>,
        pub lon: Option<f64>,
        pub hours: Option<WeekHours>,
        pub timezone: Option<StrId>,
        pub license: Option<License>,
        pub license_number: Option<StrId>,
        pub services: Option<Bits>,
        pub website: Option<StrId>,
        pub menu_url: Option<StrId>,
        pub has_menu: Option<bool>,
        pub taxes_included_flag: Option<bool>,
        pub says_out_the_door: Option<bool>,
        pub paid_placement: Option<StrId>,
        /// The last refresh's menu status (fresh, kept) and why it was kept back.
        pub menu_status: Option<StrId>,
        pub menu_note: Option<StrId>,
        pub fetched_at: Time,
        pub menu_fetched_at: Option<Time>,
        pub last_seen_at: Option<Time>,
        /// When this source last finished the store, for skipping it in the same refresh cycle.
        pub got_at: Option<Time>,
        pub missing_count: u32,
    }

    /// What `splitName` read from an item's name, kept for the product page.
    pub struct NameParts {
        pub brand: Option<StrId>,
        pub product: StrId,
        pub category: Option<StrId>,
        pub weight_g: Option<f64>,
        pub pack_count: Option<u32>,
        /// 1 low, 2 medium, 3 high.
        pub confidence: u8,
    }

    pub struct Terpene {
        pub name: StrId,
        pub value: Option<f64>,
        pub unit: Option<StrId>,
    }

    /// `menu_items`: one product on one store's menu from one source.
    pub struct Item {
        /// `menu_items.id`, kept so price reports and history can be traced back.
        pub id: u64,
        pub store_id: u32,
        pub source: Source,
        pub name: StrId,
        pub brand: Option<StrId>,
        pub product_type: Option<ProductType>,
        pub subtype: Option<StrId>,
        pub strain: Option<StrainType>,
        pub strain_source: Option<StrainSource>,
        pub form: Option<Form>,
        pub infused: Option<bool>,
        pub thc: Option<Potency>,
        pub thc_mg: Option<f64>,
        pub thca: Option<f64>,
        pub cbd: Option<Potency>,
        pub license: Option<License>,
        pub product_key: Option<StrId>,
        pub catalog_id: Option<StrId>,
        pub item_url: Option<StrId>,
        pub image_url: Option<StrId>,
        pub name_parts: Option<NameParts>,
        pub terpenes: Option<Vec<Terpene>>,
        pub deal_title: Option<StrId>,
        pub pack_count: Option<u32>,
        pub source_updated_at: Option<Time>,
        pub first_seen_at: Option<Time>,
        pub fetched_at: Time,
        pub removed_at: Option<Time>,
    }

    /// `prices`: one size of an item.
    pub struct Price {
        pub tier: u8,
        pub price: f64,
        pub original_price: Option<f64>,
        pub on_sale: Option<bool>,
        pub label: Option<StrId>,
        pub weight_g: Option<f64>,
        /// How the weight was found ("size option", "multipack in name (5 × 0.5 g)", ...).
        pub weight_source: Option<StrId>,
        pub price_per_g: Option<f64>,
        pub price_per_100mg_thc: Option<f64>,
        /// The source's own flags ("name says 0.5 g but price is for 2.5 g").
        pub flags: Vec<StrId>,
        /// potHole's checks ("THC listed over 100%").
        pub auto_flags: Vec<StrId>,
        /// How many the store has of this size, when the source says (Dutchie).
        pub stock: Option<u32>,
    }

    /// `price_history`: a price as it was at one refresh.
    pub struct PricePoint {
        pub observed_at: Time,
        pub price: f64,
        pub original_price: Option<f64>,
        pub on_sale: Option<bool>,
        pub weight_g: Option<f64>,
    }

    /// `refresh_areas`: an area the schedule keeps fresh from one source.
    pub struct RefreshArea {
        pub id: u32,
        pub source: Source,
        /// The area as `npm run ingest` takes it, as JSON text ({"bbox": "...", "inState": "OK"} or {"state": ...}).
        pub args: StrId,
        pub every_hours: f64,
        pub enabled: bool,
        pub last_run_at: Option<Time>,
        /// Someone asked for it ("Refresh now", "Load stores and menus here").
        pub requested_at: Option<Time>,
        /// A whole-US refresh is waiting on it.
        pub pass_requested_at: Option<Time>,
        pub state: Option<State>,
    }

    /// `ingest_runs`: one refresh, and how it went.
    pub struct Run {
        pub id: u32,
        pub source: Source,
        /// The area's args, as JSON text.
        pub args: StrId,
        pub trigger: StrId,
        pub started_at: Time,
        pub finished_at: Option<Time>,
        /// running, ok, partial or failed.
        pub status: StrId,
        pub stores_total: u32,
        pub stores_ok: u32,
        pub stores_kept: u32,
        pub stores_failed: u32,
        pub items: u32,
        /// [{store, error}] as JSON text.
        pub failures: StrId,
        pub log: StrId,
    }

    /// `price_index`: how the prices of the same items moved over one Central-time day, for a state (or the whole US)
    /// and a category (`src/server/price-index.ts`): the average log change of what's paid and of the regular price.
    pub struct TrendDay {
        /// Prices that existed the whole day.
        pub items: u32,
        pub up: u32,
        pub down: u32,
        pub log_paid: f64,
        pub log_shelf: f64,
    }

    /// `outside_medians`: another site's published median price (WeedBuddy's open dataset), to check potHole's against.
    pub struct OutsideMedian {
        pub as_of: Time,
        pub median: f64,
        pub sample: Option<u32>,
        pub loaded_at: Time,
    }

    /// `accuracy_checks`: a random store's menu (or a town's stores) against a fresh copy from the source.
    pub struct AccuracyCheck {
        pub checked_at: Time,
        /// "store" or "town".
        pub kind: StrId,
        pub source: Source,
        pub store_id: Option<u32>,
        pub label: StrId,
        pub matched: u32,
        pub missing: u32,
        pub extra: u32,
        pub price_diff: u32,
        pub changed: u32,
        pub score: Option<f64>,
        /// The mismatches kept for the Data screen, as JSON text.
        pub samples: StrId,
    }

    /// A street camera mapped in OpenStreetMap (`Camera` in `src/server/cameras.ts`).
    pub struct Camera {
        /// The OSM node id.
        pub id: u64,
        pub lat: f64,
        pub lon: f64,
        /// A license plate reader, else another camera.
        pub alpr: bool,
        pub manufacturer: Option<StrId>,
        pub operator: Option<StrId>,
        /// Degrees each way it faces (0 = north), when OSM records it.
        pub directions: Vec<f64>,
    }

    /// `camera_cells`: one 0.25° square's mapped cameras, kept a week.
    pub struct CameraCell {
        pub fetched_at: Time,
        pub cameras: Vec<Camera>,
    }

    /// `suspected_cameras`: a spot Flock Finder guesses holds a Flock camera, from WiFi sightings in WiGLE.
    pub struct SuspectedCamera {
        /// The network's id (a hardware address).
        pub id: StrId,
        pub lat: f64,
        pub lon: f64,
        /// "ssid_correlated" or "oui_only".
        pub confidence: StrId,
        pub ssid: Option<StrId>,
        pub last_seen: Option<Time>,
    }

    /// `tax_rates`: one layer of a state's (or a city's) tax on cannabis.
    pub struct TaxRate {
        /// "" for the whole state.
        pub city: StrId,
        /// state_sales, cannabis_excise, county_sales or city_sales.
        pub layer: StrId,
        /// all, medical or recreational.
        pub applies_to: StrId,
        pub rate: f64,
        pub note: Option<StrId>,
    }

    /// `source_pauses`: a source resting after its site refused potHole.
    pub struct Pause {
        pub until: Time,
        pub reason: StrId,
    }

    /// `store_websites`: what a store's website runs its menu on, from the last look at it.
    pub struct Website {
        pub url: StrId,
        pub platform: StrId,
        pub dutchie_id: Option<StrId>,
        pub storefront_url: Option<StrId>,
        pub note: Option<StrId>,
        pub checked_at: Time,
    }

    /// `store_events`: something that happened to a store (opened, renamed, closed, license changed, reopened).
    pub struct Event {
        pub source: Option<Source>,
        pub kind: StrId,
        pub detail: StrId,
    }

    /// `store_deals`: one deal a store runs.
    pub struct Deal {
        pub store_id: u32,
        pub title: StrId,
        pub kind: Option<DealKind>,
        pub pct: Option<f64>,
        pub amount: Option<f64>,
        /// `Eligibility` codes.
        pub eligibility: Bits,
        pub weekdays: Weekdays,
        pub ends_at: Option<Time>,
        pub discount_label: Option<StrId>,
        pub detail: Option<StrId>,
        pub fetched_at: Time,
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

impl Store {
    pub fn sells(&self, s: Service) -> bool {
        self.services.is_some_and(|b| b.has(s))
    }
}

impl Deal {
    pub fn is_for(&self, e: Eligibility) -> bool {
        self.eligibility.has(e)
    }
}

/// Micro-degrees, as positions are stored.
pub fn e6(degrees: f64) -> i32 {
    (degrees * 1e6).round() as i32
}
