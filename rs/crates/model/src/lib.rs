//! Shared types: stores, items, prices and deals, with every closed set of values as a one-byte code.

pub mod codes;
pub mod geo;
pub mod states;
pub mod types;

pub use codes::{
    code_of, Bits, DealKind, Eligibility, Form, License, PotencyUnit, ProductType, Service, Source, StrainSource,
    StrainType, WeightSource,
};
pub use geo::Outline;
pub use states::State;
pub use types::{OutsideMedian, TrendDay, 
    e6, Deal, Event, Item, NameParts, Potency, Price, PricePoint, Span, Store, StoreSource, StrId, Terpene, Time, WeekHours,
    AccuracyCheck, Camera, CameraCell, SuspectedCamera, TaxRate, Pause, RefreshArea, Run, Website, Weekdays,
};

#[cfg(test)]
mod tests;
