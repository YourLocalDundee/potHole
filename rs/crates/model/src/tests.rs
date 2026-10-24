use super::*;

/// Every value minime's Postgres held on 2026-10-24 (live items, all prices and stores) reads as a code.
#[test]
fn todays_values_all_have_codes() {
    for t in ["Vape Pens", "Flower", "Edibles", "Infused Pre-rolls", "Gear", "Pre-rolls", "Concentrates", "Wellness",
        "Drinks", "Other", "Cultivation", "Solventless"] {
        assert!(ProductType::from_text(t).is_some(), "{t}");
    }
    for f in ["Disposable", "Cartridge", "Live Rosin", "Live Resin", "Badder/Budder", "Pod", "Rosin", "Sugar",
        "Battery", "RSO/Oil", "Hash", "Wax", "Cured Resin", "Shatter", "Diamonds", "Crumble", "Sauce", "Kief",
        "Distillate", "Jam", "Isolate"] {
        assert!(Form::from_text(f).is_some(), "{f}");
    }
    for s in ["genetics tag", "Dutchie strain", "name", "Jane strain", "Leafly strain"] {
        assert!(StrainSource::from_text(s).is_some(), "{s}");
    }
    for w in ["size option", "price tier (gram)", "parsed from name", "price tier (ounce)", "compliance net weight",
        "size", "variant (g)", "amount", "net weight", "variant (oz)", "price unit (gram)", "price unit (ounce)"] {
        assert_eq!(WeightSource::parse(w).map(|(w, _)| w.text()), Some(w));
    }
    for s in ["storefront", "pickup", "delivery", "curbside"] {
        assert!(Service::from_text(s).is_some(), "{s}");
    }
    for l in ["medical", "recreational", "hybrid"] {
        assert!(License::from_text(l).is_some(), "{l}");
    }
}

#[test]
fn codes_round_trip_and_skip_zero() {
    fn check<T: Copy + PartialEq + std::fmt::Debug + Into<u8>>(all: &[T], from: fn(u8) -> Option<T>) {
        let mut seen = std::collections::HashSet::new();
        for &v in all {
            let c: u8 = v.into();
            assert_ne!(c, 0);
            assert!(seen.insert(c), "duplicate code {c}");
            assert_eq!(from(c), Some(v));
        }
        assert_eq!(from(0), None);
    }
    check(Source::ALL, Source::from_code);
    check(ProductType::ALL, ProductType::from_code);
    check(Form::ALL, Form::from_code);
    check(StrainType::ALL, StrainType::from_code);
    check(StrainSource::ALL, StrainSource::from_code);
    check(License::ALL, License::from_code);
    check(PotencyUnit::ALL, PotencyUnit::from_code);
    check(WeightSource::ALL, WeightSource::from_code);
    check(Service::ALL, Service::from_code);
    check(DealKind::ALL, DealKind::from_code);
    check(Eligibility::ALL, Eligibility::from_code);
    assert!(WeightSource::ALL.len() <= 16 && Service::ALL.len() <= 16 && Eligibility::ALL.len() <= 16);
}

#[test]
fn pack_weight_sources_keep_their_numbers() {
    for text in ["multipack in name (5 × 0.5 g)", "multipack in name (2 × 1 g)", "multipack in name (5 × 0.7 g)"] {
        let (ws, n) = WeightSource::parse(text).unwrap();
        let piece: f64 = text.split(" × ").nth(1).unwrap().trim_end_matches(" g)").parse().unwrap();
        let p = Price {
            tier: 1, cents: 2500, original_cents: None, on_sale: None, label: None,
            weight_mg: Some(mg(piece * n.unwrap() as f64)), weight_source: Some(ws), pack_count: n,
            name_weight_mg: None, stock: None,
        };
        assert_eq!(p.weight_source_text(), text);
    }
    let one = "one piece of a 28-pack (too cheap for the whole pack)";
    assert_eq!(WeightSource::parse(one), Some((WeightSource::OnePieceOfPack, Some(28))));
    assert_eq!(WeightSource::parse(""), None);
}

#[test]
fn grams_print_like_javascript() {
    assert_eq!(grams(500), "0.5");
    assert_eq!(grams(28000), "28");
    assert_eq!(grams(2830), "2.83");
    assert_eq!(grams(1), "0.001");
    assert_eq!(grams(875), "0.875");
    assert_eq!(mg(0.7), 700);
    assert_eq!(cents(29.99), 2999);
}

#[test]
fn flag_text_matches_today() {
    let p = Price {
        tier: 1, cents: 1000, original_cents: None, on_sale: None, label: None, weight_mg: Some(2500),
        weight_source: Some(WeightSource::SizeOption), pack_count: None, name_weight_mg: Some(500), stock: None,
    };
    assert_eq!(p.flags(), ["name says 0.5 g but price is for 2.5 g"]);
}

#[test]
fn states() {
    assert_eq!(State::all().count(), 51);
    let ok = State::parse("ok").unwrap();
    assert_eq!((ok.usps(), ok.name()), ("OK", "Oklahoma"));
    assert_eq!(State::parse("Oklahoma"), Some(ok));
    assert_eq!(State::from_code(ok.code()), Some(ok));
    assert_eq!(State::parse("Ontario"), None);
    assert_eq!(State::from_code(0), None);
}

#[test]
fn bits_and_weekdays() {
    let b = Bits::of([Service::Pickup, Service::Curbside]);
    assert!(b.has(Service::Pickup) && b.has(Service::Curbside) && !b.has(Service::Delivery));
    let w = Weekdays::of([0, 6]);
    assert_eq!(w.days().collect::<Vec<_>>(), [0, 6]);
}

#[test]
fn records_survive_rkyv() {
    let item = Item {
        store_id: 7, source: Source::Dutchie, name: StrId(1), brand: Some(StrId(2)),
        product_type: ProductType::Concentrates, subtype: None, strain: Some(StrainType::Hybrid),
        strain_source: Some(StrainSource::Name), form: Some(Form::LiveRosin), infused: None,
        thc: Some(Potency { value: 78.5, unit: PotencyUnit::Percent }), thc_mg: None, thca: None, cbd: None,
        license: Some(License::Medical), product_key: StrId(3), catalog_id: None, item_url: None, image_url: None,
        deal_title: None, pack_count: None, source_updated_at: Some(Time(1_761_000_000_000)),
        fetched_at: Time(1_761_000_000_000), removed_at: None,
    };
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&item).unwrap();
    let back = rkyv::from_bytes::<Item, rkyv::rancor::Error>(&bytes).unwrap();
    assert_eq!(back, item);

    let mut hours = WeekHours::default();
    hours.days[1] = Some(vec![Span { open: 540, close: 1260 }]);
    hours.days[0] = Some(vec![]);
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&hours).unwrap();
    assert_eq!(rkyv::from_bytes::<WeekHours, rkyv::rancor::Error>(&bytes).unwrap(), hours);
}
