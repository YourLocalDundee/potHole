//! The trip's bill (`src/lib/bill.ts`, PLAN-BILLS.md): per store and for the whole trip, the subtotal, the estimated
//! tax, the total at the register, what was paid, and what the trip saved against the sale prices' regular prices
//! and the typical price nearby. Each store's tax comes from `store_tax` (`src/server/tax.ts`).

use normalize::js::round;
use std::collections::HashMap;

/// A store's tax (`StoreTax`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TaxRate {
    pub all: f64,
    pub medical: f64,
    pub recreational: f64,
    /// The store says its prices include tax ("out the door"), or its listing says so.
    pub included: bool,
    /// potHole has any tax rate for the store's state (otherwise the tax is unknown, not zero).
    pub known: bool,
}

/// One tax rate row (`tax_rates`): an empty city applies statewide.
pub struct RateRow<'a> {
    pub city: &'a str,
    pub applies_to: &'a str,
    pub rate: f64,
}

/// `storeTaxes` for one store: the state's rows (the state file holds only its own state's) that apply to its city.
pub fn store_tax<'a>(rows: impl IntoIterator<Item = RateRow<'a>>, city: &str, included: bool) -> TaxRate {
    let city = city.to_lowercase();
    let mut t = TaxRate { included, ..Default::default() };
    for r in rows {
        if !r.city.is_empty() && r.city.to_lowercase() != city {
            continue;
        }
        t.known = true;
        match r.applies_to {
            "all" => {
                t.all += r.rate;
                t.medical += r.rate;
                t.recreational += r.rate;
            }
            "medical" => t.medical += r.rate,
            "recreational" => t.recreational += r.rate,
            _ => {}
        }
    }
    t
}

/// What the bill needs of a cart item (`CartItem`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BillItem {
    pub store_id: u32,
    pub store_name: String,
    pub city: Option<String>,
    pub price: f64,
    /// "medical", "recreational" or none.
    pub license: Option<String>,
    /// The regular price when on sale.
    pub original_price: Option<f64>,
    /// The search's tax rate for the item, for a store with no known rate.
    pub tax_rate: Option<f64>,
    pub tax_included: bool,
    pub typical_price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoreBill {
    pub store_id: u32,
    pub store_name: String,
    pub city: Option<String>,
    pub items: usize,
    pub subtotal: f64,
    /// Estimated tax; 0 when the store's prices include it.
    pub tax: f64,
    pub tax_rate: Option<f64>,
    pub tax_included: bool,
    /// No tax rate known for the store's state: the total leaves tax out.
    pub tax_unknown: bool,
    pub total: f64,
    /// What the receipt said, when entered.
    pub paid: Option<f64>,
    /// Regular prices minus sale prices.
    pub sale_savings: f64,
    /// Typical prices nearby minus these prices (only items with a typical price).
    pub typical_savings: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TripBill {
    pub stores: Vec<StoreBill>,
    pub subtotal: f64,
    pub tax: f64,
    pub total: f64,
    /// The sum of the stores' paid amounts, when every store has one.
    pub paid: Option<f64>,
    /// Paid minus total, when paid is known.
    pub difference: Option<f64>,
    pub sale_savings: f64,
    pub typical_savings: f64,
    pub tax_unknown: bool,
}

/// `Math.round(n * 100) / 100`.
pub fn cents(n: f64) -> f64 {
    round(n * 100.0) / 100.0
}

/// `billFor`: the stores in the order they first appear in the cart.
pub fn bill_for(cart: &[BillItem], rates: &HashMap<u32, TaxRate>, paid: &HashMap<u32, f64>) -> TripBill {
    let mut by_store: Vec<(u32, Vec<&BillItem>)> = Vec::new();
    for it in cart {
        match by_store.iter_mut().find(|(id, _)| *id == it.store_id) {
            Some((_, items)) => items.push(it),
            None => by_store.push((it.store_id, vec![it])),
        }
    }
    let stores: Vec<StoreBill> = by_store
        .into_iter()
        .map(|(store_id, items)| {
            let r = rates.get(&store_id);
            let subtotal = cents(items.iter().fold(0.0, |n, i| n + i.price));
            // Each item's own tax (medical or recreational), at the rate potHole has for the store.
            let known = r.is_some_and(|r| r.known);
            let tax_included = r.is_some_and(|r| r.included) || items.iter().all(|i| i.tax_included);
            let tax_unknown = !tax_included && !known && items.iter().all(|i| i.tax_rate.is_none());
            let mut tax = 0.0;
            for i in &items {
                if tax_included || i.tax_included {
                    continue;
                }
                let rate = match r.filter(|r| r.known) {
                    Some(r) => match i.license.as_deref() {
                        Some("medical") => r.medical,
                        Some("recreational") => r.recreational,
                        _ => r.all,
                    },
                    None => i.tax_rate.unwrap_or(0.0),
                };
                tax += (i.price * rate) / 100.0;
            }
            let tax = cents(tax);
            let rate_shown = match r.filter(|r| r.known) {
                Some(r) => Some(r.all),
                None => items.iter().find_map(|i| i.tax_rate),
            };
            StoreBill {
                store_id,
                store_name: items[0].store_name.clone(),
                city: items[0].city.clone(),
                items: items.len(),
                subtotal,
                tax,
                tax_rate: if tax_included { None } else { rate_shown },
                tax_included,
                tax_unknown,
                total: cents(subtotal + tax),
                paid: paid.get(&store_id).copied(),
                sale_savings: cents(items.iter().fold(0.0, |n, i| {
                    n + i.original_price.filter(|&o| o > i.price).map_or(0.0, |o| o - i.price)
                })),
                typical_savings: cents(items.iter().fold(0.0, |n, i| n + i.typical_price.map_or(0.0, |t| t - i.price))),
            }
        })
        .collect();
    let sum = |f: &dyn Fn(&StoreBill) -> f64| cents(stores.iter().fold(0.0, |n, s| n + f(s)));
    let all_paid = !stores.is_empty() && stores.iter().all(|s| s.paid.is_some());
    let total = sum(&|s| s.total);
    let paid_sum = all_paid.then(|| sum(&|s| s.paid.unwrap_or(0.0)));
    TripBill {
        subtotal: sum(&|s| s.subtotal),
        tax: sum(&|s| s.tax),
        total,
        paid: paid_sum,
        difference: paid_sum.map(|p| cents(p - total)),
        sale_savings: sum(&|s| s.sale_savings),
        typical_savings: sum(&|s| s.typical_savings),
        tax_unknown: stores.iter().any(|s| s.tax_unknown),
        stores,
    }
}
