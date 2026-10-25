//! How much one buyer may buy, per state and license (`src/lib/limits.ts`; PLAN-SCALE.md step 3). Oklahoma, Missouri
//! and Michigan come from the laws and the regulators' own pages (2026-10-17). The other states come from IndicaOnline's
//! state-by-state retail limits table (a dispensary point-of-sale company's compliance summary, updated 2026-07-06).
//! Laws change: each row names its source. Grams: 1 oz = 28.35 g, except where a state's own rule uses 28 g.
//!
//! `packd` puts each state's rows in its state file, so the phone reads them from there and a change here reaches
//! phones with the next refresh.

use model::{License, ProductType};
use std::borrow::Cow;
use std::sync::LazyLock;

pub const OZ: f64 = 28.35;
const INDICA: &str = "IndicaOnline state retail limits table (updated 2026-07-06); check the state's own rules";

/// One state's limit for one kind of buyer (`PurchaseLimit`).
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    pub state: Cow<'static, str>,
    /// Medical or recreational.
    pub license: License,
    /// What the limit counts over: "per visit", "per day", "per 30 days", ...
    pub period: Cow<'static, str>,
    /// Flower and pre-rolls, in grams. With `equiv`, everything counts toward this as flower.
    pub flower_g: Option<f64>,
    /// Concentrates and vape oil on their own, in grams (a separate cap, or a cap inside the flower limit).
    pub concentrate_g: Option<f64>,
    /// Edibles by net weight, in grams.
    pub edible_net_g: Option<f64>,
    /// Edibles by THC, in mg.
    pub edible_mg: Option<f64>,
    /// Other forms counted as flower: how many grams of flower 1 g of concentrate and 100 mg of THC in edibles count as.
    pub equiv: Option<(f64, f64)>,
    /// A second, longer limit on top ("10 oz a month").
    pub also: Option<Cow<'static, str>>,
    /// The limit is also the most a buyer may carry, so it counts over a whole trip, not each store.
    pub carry: bool,
    pub text: Cow<'static, str>,
    pub source: Cow<'static, str>,
}

fn lim(state: &'static str, license: License, period: &'static str, flower_g: Option<f64>, concentrate_g: Option<f64>,
    source: &'static str, text: &'static str) -> Limit {
    Limit {
        state: state.into(), license, period: period.into(), flower_g, concentrate_g, edible_net_g: None, edible_mg: None,
        equiv: None, also: None, carry: false, text: text.into(), source: source.into(),
    }
}

impl Limit {
    fn edible_net_g(mut self, g: f64) -> Self {
        self.edible_net_g = Some(g);
        self
    }

    fn edible_mg(mut self, mg: f64) -> Self {
        self.edible_mg = Some(mg);
        self
    }

    fn equiv(mut self, concentrate_g: f64, edible_100mg: f64) -> Self {
        self.equiv = Some((concentrate_g, edible_100mg));
        self
    }

    fn also(mut self, text: &'static str) -> Self {
        self.also = Some(text.into());
        self
    }

    fn carry(mut self) -> Self {
        self.carry = true;
        self
    }
}

/// Every state's limits (`LIMITS`): Joseph's states first, checked against the laws and regulators, then
/// IndicaOnline's recreational and medical rows.
pub static LIMITS: LazyLock<Vec<Limit>> = LazyLock::new(|| {
    use License::{Medical, Recreational};
    vec![
        lim("OK", Medical, "per visit", Some(84.9), Some(28.3), "63 O.S. §420; OAC 310:681-5-12",
            "3 oz flower, 1 oz concentrate and 72 oz of edibles per visit (also the most a patient may carry)")
            .edible_net_g(72.0 * OZ)
            .carry(),
        lim("MO", Recreational, "per visit", Some(3.0 * OZ), None, "health.mo.gov/safety/cannabis/faqs-patient.php",
            "3 oz of flower or the same in other forms per visit: 1 g of concentrate or 100 mg THC of edibles counts as 3.5 g of flower (about 24 g concentrate or 2,400 mg THC on its own)")
            .equiv(3.5, 3.5),
        lim("MO", Medical, "per 30 days", Some(6.0 * OZ), None, "health.mo.gov/safety/cannabis/faqs-patient.php",
            "6 oz of flower or the same in other forms in any 30 days (48 units: 1 unit is 3.5 g flower, 1 g concentrate or 100 mg THC); a card holder can't also buy as recreational")
            .equiv(3.5, 3.5),
        lim("MI", Recreational, "per visit", Some(70.0), Some(15.0), "MCL 333.27954 (MRTMA); CRA",
            "2.5 oz per visit, of which no more than 15 g concentrate (16 oz of solid infused products counts as 1 oz)"),
        lim("MI", Medical, "per day", Some(70.0), None, "MCL 333.27501 (MMFLA); CRA",
            "2.5 oz a day and 10 oz a month")
            .also("10 oz a month"),
        lim("AK", Recreational, "per day", Some(28.35), Some(7.0), INDICA,
            "1 oz flower, 7 g concentrate, and no more than 5,600 mg THC in all products, a day")
            .edible_mg(5600.0),
        lim("AZ", Recreational, "per visit", Some(28.35), Some(5.0), INDICA,
            "1 oz, of which no more than 5 g concentrate"),
        lim("CA", Recreational, "per day", Some(28.5), Some(8.0), INDICA,
            "28.5 g of flower and 8 g of concentrate a day (edibles count toward the 8 g)"),
        lim("CO", Recreational, "per day", Some(28.35), Some(8.0), INDICA,
            "1 oz flower, 8 g concentrate and 800 mg THC of edibles a day")
            .edible_mg(800.0),
        lim("CT", Recreational, "per visit", Some(0.5 * OZ), None, INDICA,
            "½ oz of flower or the same in other forms per visit"),
        lim("DE", Recreational, "per visit", Some(28.35), Some(5.0), INDICA,
            "1 oz, of which no more than 5 g concentrate"),
        lim("IL", Recreational, "per visit", Some(30.0), Some(5.0), INDICA,
            "30 g flower, 5 g concentrate and 500 mg THC of edibles for Illinois residents; half that for visitors")
            .edible_mg(500.0),
        lim("ME", Recreational, "per day", Some(2.5 * OZ), None, INDICA,
            "2.5 oz of flower and concentrate together a day")
            .equiv(1.0, 0.0),
        lim("MD", Recreational, "per visit", Some(1.5 * OZ), Some(12.0), INDICA,
            "1.5 oz flower, 12 g concentrate and 750 mg THC of edibles")
            .edible_mg(750.0),
        lim("MA", Recreational, "per day", Some(28.35), Some(5.0), INDICA,
            "1 oz flower, 5 g concentrate and 500 mg THC of edibles a day")
            .edible_mg(500.0),
        lim("MN", Recreational, "per visit", Some(2.0 * OZ), Some(8.0), INDICA,
            "2 oz flower, 8 g concentrate and 800 mg THC of edibles")
            .edible_mg(800.0),
        lim("MT", Recreational, "per visit", None, None, INDICA,
            "Montana caps the THC in each product (10 mg a serving, 100 mg a package for edibles), not the amount you buy"),
        lim("NV", Recreational, "per visit", Some(28.35), Some(3.54), INDICA,
            "1 oz flower, ⅛ oz concentrate, or edibles up to 3,543 mg THC")
            .edible_mg(3543.0),
        lim("NJ", Recreational, "per visit", Some(28.35), None, INDICA,
            "1 oz flower, or 4 g concentrate, or 1,000 mg THC of edibles, or a mix of them")
            .equiv(OZ / 4.0, OZ / 10.0),
        lim("NM", Recreational, "per visit", Some(2.0 * OZ), Some(16.0), INDICA,
            "2 oz flower, 16 g concentrate and 800 mg THC of edibles")
            .edible_mg(800.0),
        lim("NY", Recreational, "per day", Some(3.0 * OZ), Some(24.0), INDICA,
            "3 oz flower and 24 g concentrate a day"),
        lim("OH", Recreational, "per day", Some(2.5 * OZ), Some(15.0), INDICA,
            "2.5 oz flower and 15 g extract a day"),
        lim("OR", Recreational, "per day", Some(2.0 * OZ), Some(10.0), INDICA,
            "2 oz flower, 10 g concentrate and 16 oz of solid edibles a day")
            .edible_net_g(16.0 * OZ),
        lim("RI", Recreational, "per visit", Some(28.35), Some(7.7), INDICA,
            "1 oz flower, 7.7 g concentrate or 830 mg THC of edibles, no more than 1 oz's worth together")
            .edible_mg(830.0)
            .equiv(OZ / 7.7, OZ / 8.3),
        lim("VT", Recreational, "per visit", Some(28.35), None, INDICA,
            "1 oz of flower or the same in other forms per visit"),
        lim("WA", Recreational, "per day", Some(28.35), Some(7.0), INDICA,
            "1 oz flower, 7 g concentrate and 16 oz of solid edibles a day")
            .edible_net_g(16.0 * OZ),
        lim("AK", Medical, "per day", Some(28.35), Some(7.0), INDICA,
            "1 oz flower, 7 g concentrate, and no more than 5,600 mg THC in all products, a day")
            .edible_mg(5600.0),
        lim("AL", Medical, "per 70 days", None, None, INDICA,
            "a 70-day supply set by your physician; no smokable flower, vapes or food-form edibles"),
        lim("AZ", Medical, "per 14 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz every 14 days"),
        lim("AR", Medical, "per 14 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz every 14 days"),
        lim("CA", Medical, "per day", Some(8.0 * OZ), None, INDICA,
            "8 oz of flower a day"),
        lim("CO", Medical, "per day", None, Some(8.0), INDICA,
            "8 g of concentrate a day (2 g for ages 18 to 20)"),
        lim("CT", Medical, "per 30 days", Some(5.0 * OZ), None, INDICA,
            "5 oz a month, unless your practitioner sets another amount"),
        lim("DE", Medical, "per 14 days", Some(3.0 * OZ), None, INDICA,
            "3 oz every 14 days"),
        lim("FL", Medical, "per 35 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz of smokable flower every 35 days; other forms by your 70-day supply"),
        lim("HI", Medical, "per 15 days", Some(4.0 * OZ), None, INDICA,
            "4 oz (or the same in other forms) every 15 days"),
        lim("IL", Medical, "per 14 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz every 14 days (5 oz with a medical necessity exemption)"),
        lim("KY", Medical, "per 30 days", None, None, INDICA,
            "a 30-day supply set by your physician"),
        lim("LA", Medical, "per 14 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz of flower every 14 days; other forms as your physician sets"),
        lim("ME", Medical, "per day", Some(2.5 * OZ), None, INDICA,
            "2.5 oz of flower and concentrate together a day")
            .equiv(1.0, 0.0),
        lim("MD", Medical, "per 30 days", Some(120.0), None, INDICA,
            "120 g of flower, or 36 g of THC in other products, every 30 days"),
        lim("MA", Medical, "per 60 days", Some(10.0 * OZ), None, INDICA,
            "10 oz every 60 days"),
        lim("MN", Medical, "per 30 days", None, None, INDICA,
            "a 30-day supply set by the dispensing pharmacist"),
        lim("MS", Medical, "per 7 days", Some(21.0), None, INDICA,
            "6 units a week and 24 a month (1 unit is 3.5 g flower, 1 g concentrate or 100 mg THC)")
            .equiv(3.5, 3.5)
            .also("24 units (84 g of flower) in 30 days"),
        lim("MT", Medical, "per day", Some(28.35), None, INDICA,
            "1 oz of flower or the same a day (1 oz = 8 g concentrate = 800 mg THC), and 5 oz a month")
            .equiv(OZ / 8.0, OZ / 8.0)
            .also("5 oz a month"),
        lim("NV", Medical, "per visit", Some(28.35), None, INDICA,
            "1 oz per visit"),
        lim("NH", Medical, "per 10 days", Some(2.0 * OZ), None, INDICA,
            "2 oz every 10 days"),
        lim("NJ", Medical, "per 30 days", Some(3.0 * OZ), None, INDICA,
            "3 oz every 30 days"),
        lim("NM", Medical, "per 90 days", Some(15.0 * OZ), None, INDICA,
            "15 oz (425 units) in any 90 days"),
        lim("NY", Medical, "per 30 days", None, None, INDICA,
            "a 30-day supply as your practitioner sets"),
        lim("ND", Medical, "per 30 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz of flower (6 oz for cancer) and 6,000 mg THC in other products every 30 days")
            .edible_mg(6000.0),
        lim("OH", Medical, "per 90 days", None, None, INDICA,
            "a 90-day supply as your physician sets"),
        lim("OR", Medical, "per day", Some(24.0 * OZ), Some(5.0), INDICA,
            "24 oz flower, 5 g extract and 16 oz of solid edibles a day")
            .edible_net_g(16.0 * OZ),
        lim("PA", Medical, "per 30 days", None, None, INDICA,
            "a 30-day supply as your physician sets"),
        lim("RI", Medical, "per 15 days", Some(2.5 * OZ), None, INDICA,
            "2.5 oz every 15 days"),
        lim("SD", Medical, "per 14 days", Some(3.0 * OZ), None, INDICA,
            "3 oz in any 14 days"),
        lim("UT", Medical, "per 30 days", Some(113.0), None, INDICA,
            "113 g of flower and 20 g of THC in other forms every 30 days")
            .also("20 g of THC in other forms"),
        lim("VT", Medical, "per visit", Some(2.0 * OZ), None, INDICA,
            "2 oz at a time"),
        lim("VA", Medical, "per 30 days", Some(4.0 * OZ), None, INDICA,
            "4 oz of flower every 30 days; other products by a 90-day supply"),
        lim("WA", Medical, "per visit", Some(3.0 * OZ), Some(21.0), INDICA,
            "3 oz flower, 21 g concentrate and 48 oz of solid edibles")
            .edible_net_g(48.0 * OZ),
        lim("DC", Medical, "per 30 days", Some(4.0 * OZ), None, INDICA,
            "4 oz every 30 days"),
        lim("WV", Medical, "per 30 days", None, None, INDICA,
            "a 30-day supply as your physician sets"),
    ]
});

/// States without adult-use sales, for a recreational buyer (`MEDICAL_ONLY`).
const MEDICAL_ONLY: [(&str, &str); 17] = [
    ("AL", "Alabama has medical sales only."),
    ("AR", "Arkansas has medical sales only."),
    ("DC", "DC has no recreational sales (adults may only give it away); medical sales only."),
    ("FL", "Florida has medical sales only."),
    ("HI", "Hawaii has medical sales only."),
    ("KY", "Kentucky has medical sales only."),
    ("LA", "Louisiana has medical sales only."),
    ("MS", "Mississippi has medical sales only."),
    ("NE", "Nebraska has medical sales only."),
    ("NH", "New Hampshire has medical sales only."),
    ("ND", "North Dakota has medical sales only."),
    ("OK", "Oklahoma has no recreational sales: buying needs an Oklahoma medical card (or a temporary one for visitors)."),
    ("PA", "Pennsylvania has medical sales only."),
    ("SD", "South Dakota has medical sales only."),
    ("UT", "Utah has medical sales only."),
    ("VA", "Virginia has no recreational stores yet (sales are set to start January 1, 2027)."),
    ("WV", "West Virginia has medical sales only."),
];

/// A state file's limits (`pack::Rules`), as `packd` wrote them from `LIMITS`.
pub fn limits_in(f: &pack::ArchivedStateFile) -> Vec<Limit> {
    let st = model::State::from_code(f.state).map_or("", model::State::usps);
    let s = &f.strings;
    let n = |x: f64| Some(x).filter(|v| !v.is_nan());
    let text = |id: u32| Cow::Owned(s.get(id).to_owned());
    f.rules
        .limits
        .iter()
        .map(|l| Limit {
            state: Cow::Owned(st.to_owned()),
            license: License::from_code(l.license).unwrap_or(License::Medical),
            period: text(l.period.to_native()),
            flower_g: n(l.flower_g.to_native()),
            concentrate_g: n(l.concentrate_g.to_native()),
            edible_net_g: n(l.edible_net_g.to_native()),
            edible_mg: n(l.edible_mg.to_native()),
            equiv: n(l.equiv_concentrate_g.to_native()).zip(n(l.equiv_edible_100mg.to_native())),
            also: s.opt(l.also.to_native()).map(|t| Cow::Owned(t.to_owned())),
            carry: l.carry,
            text: text(l.text.to_native()),
            source: text(l.source.to_native()),
        })
        .collect()
}

/// The state's limit for a buyer (`limitFor`).
pub fn limit_for<'a>(limits: &'a [Limit], state: Option<&str>, buyer: License) -> Option<&'a Limit> {
    limits.iter().find(|l| Some(l.state.as_ref()) == state && l.license == buyer)
}

/// Why a recreational buyer can't buy in a state (`medicalOnlyNote`).
pub fn medical_only_note(state: Option<&str>) -> Option<&'static str> {
    MEDICAL_ONLY.iter().find(|(s, _)| Some(*s) == state).map(|(_, t)| *t)
}

fn is_flower(t: Option<ProductType>) -> bool {
    matches!(t, Some(ProductType::Flower | ProductType::PreRolls))
}

fn is_concentrate(t: Option<ProductType>) -> bool {
    matches!(t, Some(ProductType::Concentrates | ProductType::VapePens | ProductType::InfusedPreRolls))
}

fn is_edible(t: Option<ProductType>) -> bool {
    matches!(t, Some(ProductType::Edibles | ProductType::Drinks))
}

/// How many grams of flower an item counts as under the limit, or none when the limit doesn't say
/// (`flowerEquivalent`).
pub fn flower_equivalent(l: &Limit, ty: Option<ProductType>, weight_g: Option<f64>, thc_mg: Option<f64>) -> Option<f64> {
    if is_flower(ty) {
        return weight_g;
    }
    if is_concentrate(ty) {
        return weight_g.zip(l.equiv).map(|(w, e)| w * e.0);
    }
    if is_edible(ty) {
        return thc_mg.zip(l.equiv).map(|(mg, e)| (mg / 100.0) * e.1);
    }
    None
}

fn state_name(code: &str) -> &str {
    match model::State::parse(code) {
        Some(s) => s.name(),
        None => code,
    }
}

/// `Math.round(x * 10) / 10` as JavaScript prints it.
fn tenths(x: f64) -> String {
    normalize::js::num_text(normalize::js::round(x * 10.0) / 10.0)
}

fn oz_text(g: f64) -> String {
    format!("{} oz", tenths(g / OZ))
}

fn g1(n: f64) -> String {
    format!("{} g", tenths(n))
}

/// `Number.prototype.toLocaleString()` in en-US: thousands grouped with commas, at most 3 decimals, rounded half up.
pub fn locale(n: f64) -> String {
    if !n.is_finite() {
        return normalize::js::num_text(n);
    }
    // The exact decimal value, so the rounding sees the number's true digits.
    let exact = format!("{:.80}", n.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes().take(3)).map(|b| b - b'0').collect();
    if frac.as_bytes().get(3).is_some_and(|d| *d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let split = digits.len() - 3;
    let int: String = digits[..split].iter().map(|d| char::from(b'0' + d)).collect();
    let frac: String = digits[split..].iter().map(|d| char::from(b'0' + d)).collect();
    let frac = frac.trim_end_matches('0');
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if n.is_sign_negative() { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{frac}") }
}

/// Why one item on its own is over the limit, or none (`overLimit`).
pub fn over_limit(l: &Limit, ty: Option<ProductType>, weight_g: Option<f64>, thc_mg: Option<f64>) -> Option<String> {
    let name = state_name(&l.state);
    let who = l.license.text();
    let period = &l.period;
    if is_concentrate(ty)
        && let (Some(c), Some(w)) = (l.concentrate_g, weight_g)
        && w > c
    {
        return Some(format!("over {name}'s {who} limit of {} g concentrate {period}", tenths(c)));
    }
    if is_edible(ty)
        && let (Some(e), Some(w)) = (l.edible_net_g.filter(|x| *x != 0.0), weight_g)
        && w > e
    {
        return Some(format!("over {name}'s {who} edible limit {period}"));
    }
    if is_edible(ty)
        && let (Some(e), Some(mg)) = (l.edible_mg.filter(|x| *x != 0.0), thc_mg)
        && mg > e
    {
        return Some(format!("over {name}'s {who} limit of {} mg THC {period}", locale(e)));
    }
    if let (Some(eq), Some(f)) = (flower_equivalent(l, ty, weight_g, thc_mg), l.flower_g)
        && eq > f
    {
        let equivalent = if l.equiv.is_some() && !is_flower(ty) { "flower equivalent " } else { "" };
        return Some(format!("over {name}'s {who} limit of {} {equivalent}{period}", oz_text(f)));
    }
    None
}

/// One cart line, for the limits (`LimitItem`).
#[derive(Debug, Clone, Default)]
pub struct LimitItem {
    pub store_id: u32,
    pub store_name: String,
    pub state: Option<String>,
    pub product_type: Option<ProductType>,
    pub weight_g: Option<f64>,
    pub thc_mg: Option<f64>,
    pub license: Option<License>,
}

/// Where a trip's cart goes over a state's limit (`cartWarnings`). Limits per visit count per store; limits over a
/// day or longer, and Oklahoma's (the most a patient may carry), count the whole trip. The buyer is recreational where
/// the state sells to recreational buyers, unless the cart holds medical items.
pub fn cart_warnings(limits: &[Limit], items: &[LimitItem]) -> Vec<String> {
    let mut out = Vec::new();
    let mut states: Vec<&str> = Vec::new();
    for s in items.iter().filter_map(|i| i.state.as_deref()).filter(|s| !s.is_empty()) {
        if !states.contains(&s) {
            states.push(s);
        }
    }
    for state in states {
        let here: Vec<&LimitItem> = items.iter().filter(|i| i.state.as_deref() == Some(state) && i.product_type.is_some()).collect();
        let medical_items = here.iter().any(|i| i.license == Some(License::Medical));
        let buyer = if limit_for(limits, Some(state), License::Recreational).is_some() && !medical_items {
            License::Recreational
        } else {
            License::Medical
        };
        let Some(l) = limit_for(limits, Some(state), buyer) else { continue };
        let per_store = l.period == "per visit" && !l.carry;
        let groups: Vec<Vec<&LimitItem>> = if per_store {
            let mut ids: Vec<u32> = Vec::new();
            for i in &here {
                if !ids.contains(&i.store_id) {
                    ids.push(i.store_id);
                }
            }
            ids.into_iter().map(|id| here.iter().copied().filter(|i| i.store_id == id).collect()).collect()
        } else {
            vec![here.clone()]
        };
        let name = state_name(state);
        let period = &l.period;
        for g in groups {
            let at = if per_store { format!("At {}: ", g[0].store_name) } else { String::new() };
            let sum = |f: &dyn Fn(&LimitItem) -> Option<f64>| g.iter().fold(0.0, |n, i| n + f(i).unwrap_or(0.0));
            let flower = sum(&|i| if is_flower(i.product_type) { i.weight_g } else { None });
            let conc = sum(&|i| if is_concentrate(i.product_type) { i.weight_g } else { None });
            let edible = sum(&|i| if is_edible(i.product_type) { i.weight_g } else { None });
            let edible_mg = sum(&|i| if is_edible(i.product_type) { i.thc_mg } else { None });
            let lim = format!("{name}'s {} limit", buyer.text());
            if let Some(c) = l.concentrate_g
                && conc > c
            {
                out.push(format!("{at}{} of concentrate is over {lim} of {} g {period}.", g1(conc), tenths(c)));
            }
            if let Some(e) = l.edible_net_g.filter(|x| *x != 0.0)
                && edible > e
            {
                out.push(format!("{at}{} of edibles is over {lim} {period}.", g1(edible)));
            }
            if let Some(e) = l.edible_mg.filter(|x| *x != 0.0)
                && edible_mg > e
            {
                out.push(format!("{at}{} mg THC of edibles is over {lim} of {} mg {period}.", locale(edible_mg), locale(e)));
            }
            let Some(f) = l.flower_g else { continue };
            if l.equiv.is_some() {
                let eq = sum(&|i| flower_equivalent(l, i.product_type, i.weight_g, i.thc_mg));
                if eq > f {
                    out.push(format!("{at}{} of flower or the same in other forms is over {lim} of {} {period}.", g1(eq), g1(f)));
                }
            } else if flower > f {
                out.push(format!("{at}{} of flower is over {lim} of {} {period}.", g1(flower), g1(f)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(locale(5600.0), "5,600");
        assert_eq!(locale(1234.5), "1,234.5");
        assert_eq!(locale(0.0625), "0.063");
        assert_eq!(locale(999.9996), "1,000");
        assert_eq!(oz_text(2.5 * OZ), "2.5 oz");
        assert_eq!(g1(84.9), "84.9 g");
    }
}
