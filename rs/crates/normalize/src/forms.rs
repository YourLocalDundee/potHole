//! Product details for the filters: concentrate and vape forms, and whether flower is infused (`src/lib/normalize.ts`,
//! "product details for the filters"). Keyword lists follow richard-burhans/rung; the first rule that matches wins.

use crate::js::{self, js_re};
use model::Form;
use regex::Regex;
use std::sync::LazyLock;

fn squash(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

// Live rosin, live resin and cured resin win outright. Otherwise the keyword that appears last in the name wins,
// because names usually put the strain first ("Sugar Cookie Badder").
static CONCENTRATE_FORMS: LazyLock<Vec<(Form, Regex)>> = LazyLock::new(|| {
    [
        (Form::LiveRosin, r"\blive\s*rosin\b"),
        (Form::LiveResin, r"\b(live\s*resin|liquid\s*live)\b"),
        (Form::CuredResin, r"\bcured\s*resin\b"),
        (Form::Rosin, r"\b(rosin|fresh\s*press|cold\s*cure|solventless)\b"),
        (Form::Diamonds, r"\b(diamonds?|thca|crystalline)\b"),
        (Form::Sauce, r"\b(sauce|htfse|hcfse|hte)\b"),
        (Form::Sugar, r"\bsugar\b"),
        (Form::BadderBudder, r"\b(badder|budder|batter)\b"),
        (Form::Shatter, r"\b(shatter|pull\s*n\s*snap)\b"),
        (Form::Wax, r"\b(wax|honeycomb)\b"),
        (Form::Crumble, r"\bcrumble\b"),
        (Form::Hash, r"\b(bubble\s*hash|ice\s*water(\s*hash)?|temple\s*ball|dry\s*sift|hash)\b"),
        (Form::Kief, r"\bkief\b"),
        (Form::RsoOil, r"\b(rso|rick\s*simpson|feco|applicator|syringe)\b"),
        (Form::Distillate, r"\b(distillate|distilate)\b"),
        (Form::Isolate, r"\bisolate\b"),
        (Form::Jam, r"\bjam\b"),
    ]
    .into_iter()
    .map(|(f, p)| (f, js::re(p, "i")))
    .collect()
});

static VAPE_FORMS: LazyLock<Vec<(Form, Regex)>> = LazyLock::new(|| {
    [
        (Form::Disposable, r"\b(disposable|all[\s-]*in[\s-]*one|aio)\b"),
        (Form::Pod, r"\bpods?\b"),
        (Form::Cartridge, r"\b(cartridges?|carts?|510)\b"),
        (Form::Battery, r"\b(battery|batteries)\b"),
    ]
    .into_iter()
    .map(|(f, p)| (f, js::re(p, "i")))
    .collect()
});

fn strong(f: Form) -> bool {
    matches!(f, Form::LiveRosin | Form::LiveResin | Form::CuredResin)
}

fn form_in(text: &str, rules: &[(Form, Regex)]) -> Option<Form> {
    let mut best: Option<(Form, usize)> = None;
    for (form, re) in rules {
        let Some(m) = re.find(text) else { continue };
        if strong(*form) {
            return Some(*form);
        }
        if best.is_none_or(|(_, at)| m.start() > at) {
            best = Some((*form, m.start()));
        }
    }
    best.map(|(f, _)| f)
}

/// Concentrate or vape form from the source's subtype, then the product name. None when neither says.
pub fn product_form(product_type: &str, subtype: Option<&str>, name: &str) -> Option<Form> {
    let rules: &[(Form, Regex)] = match product_type {
        "Concentrates" => &CONCENTRATE_FORMS,
        "Vape Pens" => &VAPE_FORMS,
        _ => return None,
    };
    let from_name = form_in(name, rules);
    if let Some(f) = from_name.filter(|f| strong(*f)) {
        return Some(f);
    }
    form_in(subtype.unwrap_or(""), rules).or(from_name)
}

const INFUSED_CONTAINS: &[&str] =
    &["infus", "moonrock", "dusted", "coated", "covered", "distillate", "shatter", "badder", "batter"];

/// True for flower or pre-rolls with concentrate added; None for other types. Never guesses "not infused" from
/// silence: false only means nothing in the name or subtype says infused.
pub fn is_infused(product_type: &str, subtype: Option<&str>, name: &str) -> Option<bool> {
    if product_type == "Infused Pre-rolls" {
        return Some(true);
    }
    if product_type != "Flower" && product_type != "Pre-rolls" {
        return None;
    }
    let text = format!("{} {name}", subtype.unwrap_or(""));
    let s = squash(&text);
    Some(INFUSED_CONTAINS.iter().any(|k| s.contains(k)) || js_re!(r"\b(kief|rosin|wax|dabs?|powder)\b", "i").is_match(&text))
}
