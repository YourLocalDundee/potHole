//! Dutchie sizes a store typed wrong.
use serde_json::json;

fn grams(name: &str, option: &str) -> Option<f64> {
    let p = json!({ "id": "1", "Name": name, "type": "Pre-Rolls", "Options": [option], "Prices": [13.41], "recPrices": [13.41] });
    let store = json!({ "id": "s", "name": "Store", "recDispensary": true });
    let items = sources::dutchie::normalize_item(&p, &store, None);
    items.first().and_then(|i| i.prices.first()).and_then(|p| p.weight_g)
}

#[test]
fn option_that_dropped_the_decimal() {
    // "1875g" for the name's 1.875 g (Denver, 2026-11-17) reads as if typed right, not 1,875 g.
    let name = "Cali Blaze Infused Joints 3pk 1.875g - Tropical Smoothie (H)";
    assert_eq!(grams(name, "1875g"), grams(name, "1.875g"));
    assert!(grams(name, "1875g").is_some_and(|g| g < 10.0));
    assert_eq!(grams("Blue Dream 1g", "1g"), Some(1.0));
    assert_eq!(grams("Blue Dream 1g", "100g"), Some(1.0));
}
