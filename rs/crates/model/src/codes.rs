//! Every closed set of values as a one-byte code. Code 0 is never used, so an optional field packs as 0 for none
//! (`code_of`). The text of each value is what the TypeScript version writes to Postgres today, so the migration
//! (milestone 5) reads it with `from_text` and the screens show `text`.

/// Declares a `#[repr(u8)]` enum with its code, text, `from_code`, `from_text` and `ALL`.
macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
        #[rkyv(derive(Debug, PartialEq, Eq))]
        #[repr(u8)]
        pub enum $name {
            $($variant = $code),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub const fn code(self) -> u8 {
                self as u8
            }

            pub const fn text(self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }

            pub const fn from_code(code: u8) -> Option<$name> {
                match code {
                    $($code => Some($name::$variant),)+
                    _ => None,
                }
            }

            pub fn from_text(text: &str) -> Option<$name> {
                match text {
                    $($text => Some($name::$variant),)+
                    _ => None,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.text())
            }
        }
    };
}

impl Source {
    /// A source as the refresh schedule names it (`IngestSource`): "websites" for the store websites' refresh.
    pub fn from_ingest_name(text: &str) -> Option<Source> {
        if text == "websites" { Some(Source::Website) } else { Source::from_text(text) }
    }
}

/// The code of an optional value: 0 when there is none.
pub fn code_of<T: Into<u8>>(v: Option<T>) -> u8 {
    v.map_or(0, Into::into)
}

macro_rules! into_u8 {
    ($($name:ident),+) => {
        $(impl From<$name> for u8 {
            fn from(v: $name) -> u8 {
                v.code()
            }
        })+
    };
}

codes! {
    /// Where a store or item came from. The order is `MENU_PRIORITY` in `src/ingest/save.ts`, then the license lists
    /// (stores only, no menus).
    Source {
        Dutchie = 1 => "dutchie",
        Weedmaps = 2 => "weedmaps",
        Jane = 3 => "jane",
        Website = 4 => "website",
        Leafly = 5 => "leafly",
        Registry = 6 => "registry",
    }
}

codes! {
    /// `menu_items.product_type`. Seeds and Clones are the rewrite's own types (PLAN-REWRITE.md "Seeds and clones");
    /// today they sit under Other (Dutchie, Jane) or Cultivation (Weedmaps).
    ProductType {
        Flower = 1 => "Flower",
        PreRolls = 2 => "Pre-rolls",
        InfusedPreRolls = 3 => "Infused Pre-rolls",
        Concentrates = 4 => "Concentrates",
        VapePens = 5 => "Vape Pens",
        Edibles = 6 => "Edibles",
        Drinks = 7 => "Drinks",
        Wellness = 8 => "Wellness",
        Gear = 9 => "Gear",
        Cultivation = 10 => "Cultivation",
        Seeds = 11 => "Seeds",
        Clones = 12 => "Clones",
        Solventless = 13 => "Solventless",
        Other = 14 => "Other",
    }
}

impl ProductType {
    /// Types where price per gram means something (`WEIGHT_TYPES` in `src/lib/normalize.ts`).
    pub const fn by_weight(self) -> bool {
        matches!(
            self,
            ProductType::Flower
                | ProductType::PreRolls
                | ProductType::InfusedPreRolls
                | ProductType::Concentrates
                | ProductType::VapePens
        )
    }

    /// Types where price per 100 mg THC means something (`DOSE_TYPES`).
    pub const fn by_dose(self) -> bool {
        matches!(self, ProductType::Edibles | ProductType::Drinks)
    }
}

codes! {
    /// Concentrate and vape forms (`CONCENTRATE_FORMS` and `VAPE_FORMS` in `src/lib/normalize.ts`), in that order.
    Form {
        LiveRosin = 1 => "Live Rosin",
        LiveResin = 2 => "Live Resin",
        CuredResin = 3 => "Cured Resin",
        Rosin = 4 => "Rosin",
        Diamonds = 5 => "Diamonds",
        Sauce = 6 => "Sauce",
        Sugar = 7 => "Sugar",
        BadderBudder = 8 => "Badder/Budder",
        Shatter = 9 => "Shatter",
        Wax = 10 => "Wax",
        Crumble = 11 => "Crumble",
        Hash = 12 => "Hash",
        Kief = 13 => "Kief",
        RsoOil = 14 => "RSO/Oil",
        Distillate = 15 => "Distillate",
        Isolate = 16 => "Isolate",
        Jam = 17 => "Jam",
        Disposable = 18 => "Disposable",
        Pod = 19 => "Pod",
        Cartridge = 20 => "Cartridge",
        Battery = 21 => "Battery",
    }
}

codes! {
    StrainType {
        Indica = 1 => "Indica",
        Sativa = 2 => "Sativa",
        Hybrid = 3 => "Hybrid",
    }
}

codes! {
    /// Where an item's strain type came from (`strain_source`).
    StrainSource {
        Name = 1 => "name",
        GeneticsTag = 2 => "genetics tag",
        Dutchie = 3 => "Dutchie strain",
        Jane = 4 => "Jane strain",
        Leafly = 5 => "Leafly strain",
    }
}

codes! {
    /// A store's license, or the one an item is sold under. Items are only ever medical or recreational.
    License {
        Medical = 1 => "medical",
        Recreational = 2 => "recreational",
        Hybrid = 3 => "hybrid",
    }
}

codes! {
    /// `thc_unit` and `cbd_unit`.
    PotencyUnit {
        Percent = 1 => "%",
        Mg = 2 => "mg",
    }
}

codes! {
    /// `prices.weight_source`: how a price's weight was found. The two pack ones carry their numbers in the price
    /// (`Price::pack_count`, and the piece weight is the price's weight over the count); `text` is the fixed part.
    WeightSource {
        SizeOption = 1 => "size option",
        NetWeight = 2 => "net weight",
        ParsedFromName = 3 => "parsed from name",
        PriceTierGram = 4 => "price tier (gram)",
        PriceTierOunce = 5 => "price tier (ounce)",
        PriceUnitGram = 6 => "price unit (gram)",
        PriceUnitOunce = 7 => "price unit (ounce)",
        ComplianceNetWeight = 8 => "compliance net weight",
        Size = 9 => "size",
        Amount = 10 => "amount",
        VariantG = 11 => "variant (g)",
        VariantOz = 12 => "variant (oz)",
        Multipack = 13 => "multipack in name",
        OnePieceOfPack = 14 => "one piece of a pack",
    }
}

impl WeightSource {
    /// Reads today's text, including the two pack forms: "multipack in name (5 × 0.5 g)" gives the count 5, and
    /// "one piece of a 28-pack (too cheap for the whole pack)" gives 28. An empty text is no source.
    pub fn parse(text: &str) -> Option<(WeightSource, Option<u8>)> {
        if let Some(rest) = text.strip_prefix("multipack in name (") {
            let count = rest.split(" × ").next()?.parse().ok()?;
            return Some((WeightSource::Multipack, Some(count)));
        }
        if let Some(rest) = text.strip_prefix("one piece of a ") {
            let count = rest.split("-pack").next()?.parse().ok()?;
            return Some((WeightSource::OnePieceOfPack, Some(count)));
        }
        WeightSource::from_text(text).map(|w| (w, None))
    }
}

codes! {
    /// How a store sells (`stores.services`), as bits in `Store::services`.
    Service {
        Storefront = 1 => "storefront",
        Pickup = 2 => "pickup",
        Delivery = 3 => "delivery",
        Curbside = 4 => "curbside",
    }
}

codes! {
    /// `DealKind` in `src/lib/deals.ts`.
    DealKind {
        Bogo = 1 => "bogo",
        Bundle = 2 => "bundle",
        PctOff = 3 => "pct_off",
        DollarOff = 4 => "dollar_off",
        Loyalty = 5 => "loyalty",
        Sale = 6 => "sale",
    }
}

codes! {
    /// Who a deal is for (`ELIGIBILITY`), as bits in `Deal::eligibility`.
    Eligibility {
        Veteran = 1 => "veteran",
        Senior = 2 => "senior",
        FirstTime = 3 => "first_time",
        Industry = 4 => "industry",
        Student = 5 => "student",
        Medical = 6 => "medical",
    }
}

into_u8!(Source, ProductType, Form, StrainType, StrainSource, License, PotencyUnit, WeightSource, Service, DealKind,
    Eligibility);

/// A set of codes as bits: code n is bit n - 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
#[rkyv(derive(Debug, PartialEq, Eq))]
pub struct Bits(pub u16);

impl Bits {
    pub fn of<T: Into<u8>>(items: impl IntoIterator<Item = T>) -> Bits {
        Bits(items.into_iter().fold(0, |b, v| b | 1 << (v.into() - 1)))
    }

    pub fn has<T: Into<u8>>(self, v: T) -> bool {
        self.0 & 1 << (v.into() - 1) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}
