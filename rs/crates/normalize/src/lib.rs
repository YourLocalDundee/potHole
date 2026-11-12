//! Names, weights, product keys, deals and hours, ported from `src/lib/normalize.ts`, `products.ts`, `deals.ts` and
//! `hours.ts`. Each function gives what its TypeScript one gives on the same input (the parity test in
//! `tests/parity.rs`, against fixtures `scripts/parity-normalize.ts` writes).

pub mod dose;
pub mod js;
pub mod pg;

pub mod deals;
pub mod forms;
pub mod hours;
pub mod products;
pub mod stores;
pub mod weights;

pub use deals::{classify_deal, deals_from_text, end_date, ending_soon, DealInfo};
pub use forms::{is_infused, product_form};
pub use hours::{from_dutchie, from_jane, from_leafly, from_weedmaps, is_open_at, status_text, week_text};
pub use products::{pack_size, pack_tier, product_key, split_name, strain_from_name, BrandFinder, NameParts, Pack};
pub use stores::{core_name, normalize_address, phone_digits, similarity, street_number};
pub use weights::{parse_quantity, price_per_100mg, price_per_gram, weight_from_name, weights_conflict};
