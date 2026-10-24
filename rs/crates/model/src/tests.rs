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
fn pack_weight_sources_read_their_numbers() {
    let text = "multipack in name (5 × 0.5 g)";
    assert_eq!(WeightSource::parse(text), Some((WeightSource::Multipack, Some(5))));
    let one = "one piece of a 28-pack (too cheap for the whole pack)";
    assert_eq!(WeightSource::parse(one), Some((WeightSource::OnePieceOfPack, Some(28))));
    assert_eq!(WeightSource::parse(""), None);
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
    assert_eq!(e6(-94.880001), -94_880_001);
}

#[test]
fn records_survive_rkyv() {
    let item = Item {
        id: 42, store_id: 7, source: Source::Dutchie, name: StrId(1), brand: Some(StrId(2)),
        product_type: Some(ProductType::Concentrates), subtype: None, strain: Some(StrainType::Hybrid),
        strain_source: Some(StrainSource::Name), form: Some(Form::LiveRosin), infused: None,
        thc: Some(Potency { value: 78.5, unit: Some(PotencyUnit::Percent) }), thc_mg: None, thca: None, cbd: None,
        license: Some(License::Medical), product_key: Some(StrId(3)), catalog_id: None, item_url: None,
        image_url: None,
        name_parts: Some(NameParts {
            brand: Some(StrId(2)), product: StrId(4), category: None, weight_g: Some(1.0), pack_count: None, confidence: 2,
        }),
        terpenes: Some(vec![Terpene { name: StrId(5), value: Some(0.8), unit: None }]),
        deal_title: None, pack_count: None, source_updated_at: Some(Time(1_761_000_000_000)), first_seen_at: None,
        fetched_at: Time(1_761_000_000_000), removed_at: None,
    };
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&item).unwrap();
    assert_eq!(rkyv::from_bytes::<Item, rkyv::rancor::Error>(&bytes).unwrap(), item);

    // Today's odd values come back exactly: a price finer than a cent and a weight past u32 milligrams.
    let price = Price {
        tier: 1, price: 20.00005, original_price: None, on_sale: Some(false), label: None,
        weight_g: Some(810_271_035_683.0), weight_source: Some(StrId(9)), price_per_g: None, price_per_100mg_thc: None,
        flags: vec![], auto_flags: vec![StrId(3)], stock: Some(4),
    };
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&price).unwrap();
    assert_eq!(rkyv::from_bytes::<Price, rkyv::rancor::Error>(&bytes).unwrap(), price);

    let mut hours = WeekHours::default();
    hours.days[1] = Some(vec![Span { open: 540, close: 1260 }]);
    hours.days[0] = Some(vec![]);
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&hours).unwrap();
    assert_eq!(rkyv::from_bytes::<WeekHours, rkyv::rancor::Error>(&bytes).unwrap(), hours);
}
