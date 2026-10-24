//! The bits of JavaScript behavior the TypeScript version leans on, so the port gives the same answers: its regex
//! classes, `trim`, `Number(text)`, number printing, `Math.round` and string lengths in UTF-16 units.

pub use regex::Regex;

/// JavaScript's `\s` (and what `trim` removes), which differs a little from Unicode's White_Space.
const SPACE: &str = r"\t\n\x0B\x0C\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

pub fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\x0B' | '\x0C' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// `String.prototype.trim`.
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// A regex written the way the TypeScript source writes it, with JavaScript's meaning: `\b`, `\d` and `\w` are ASCII,
/// `\s` is JavaScript's space set and `.` stops at any line break. `flags` is "" or "i".
pub fn re(pattern: &str, flags: &str) -> Regex {
    let mut out = String::with_capacity(pattern.len() * 2);
    if flags.contains('i') {
        out.push_str("(?i)");
    }
    let mut in_class = false;
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(e) = chars.next() else { break };
                let (set, negated) = match e {
                    'd' => ("0-9", false),
                    'D' => ("0-9", true),
                    'w' => ("A-Za-z0-9_", false),
                    'W' => ("A-Za-z0-9_", true),
                    's' => (SPACE, false),
                    'S' => (SPACE, true),
                    'b' if !in_class => {
                        out.push_str(r"(?-u:\b)");
                        continue;
                    }
                    'B' if !in_class => {
                        out.push_str(r"(?-u:\B)");
                        continue;
                    }
                    '/' => {
                        out.push('/');
                        continue;
                    }
                    _ => {
                        out.push('\\');
                        out.push(e);
                        continue;
                    }
                };
                match (in_class, negated) {
                    (true, false) => out.push_str(set),
                    // Inside a class ([\s\S]) a negated set is a nested class, which Rust's regex takes.
                    (true, true) => {
                        out.push_str("[^");
                        out.push_str(set);
                        out.push(']');
                    }
                    (false, false) => {
                        out.push('[');
                        out.push_str(set);
                        out.push(']');
                    }
                    (false, true) => {
                        out.push_str("[^");
                        out.push_str(set);
                        out.push(']');
                    }
                }
            }
            '[' if !in_class => {
                in_class = true;
                out.push('[');
                if chars.peek() == Some(&'^') {
                    out.push(chars.next().unwrap());
                }
                // A leading ] is literal in Rust but closes an empty class in JavaScript; not used here.
            }
            ']' if in_class => {
                in_class = false;
                out.push(']');
            }
            '[' if in_class => out.push_str(r"\["),
            '&' | '~' | '-' if in_class && chars.peek() == Some(&c) => {
                // Rust reads && ~~ -- in a class as set operations.
                out.push('\\');
                out.push(c);
            }
            '.' if !in_class => out.push_str(r"[^\n\r\u{2028}\u{2029}]"),
            _ => out.push(c),
        }
    }
    Regex::new(&out).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

/// Compiles a JavaScript regex once, on first use.
#[macro_export]
macro_rules! js_re {
    ($pattern:expr) => {
        $crate::js_re!($pattern, "")
    };
    ($pattern:expr, $flags:expr) => {{
        static RE: std::sync::LazyLock<$crate::js::Regex> =
            std::sync::LazyLock::new(|| $crate::js::re($pattern, $flags));
        &*RE
    }};
}
pub use js_re;

/// `Math.round`: halves go up, toward positive infinity.
pub fn round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `Number(text)`: NaN when the whole text (trimmed) isn't a number; "" is 0.
pub fn number(text: &str) -> f64 {
    let s = trim(text);
    if s.is_empty() {
        return 0.0;
    }
    match s {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = s.strip_prefix(prefix) {
            return if !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)) {
                digits.chars().fold(0.0, |n, c| n * radix as f64 + c.to_digit(radix).unwrap() as f64)
            } else {
                f64::NAN
            };
        }
    }
    if js_re!(r"^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$").is_match(s) {
        s.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `String(n)` for a number, the way JavaScript prints it: shortest digits that read back the same, exponents only
/// at 1e21 and up or under 1e-6.
pub fn num_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if n == 0.0 {
        return "0".into();
    }
    let sign = if n < 0.0 { "-" } else { "" };
    // Rust's {:e} gives the same shortest digits: "1.2345e3".
    let sci = format!("{:e}", n.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let e: i32 = exp.parse().unwrap();
    let point = e + 1; // where the decimal point goes after the first digit
    let body = if (k..=21).contains(&point) {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat(-point as usize))
    } else {
        let exp = point - 1;
        let exp = if exp < 0 { exp.to_string() } else { format!("+{exp}") };
        if k == 1 { format!("{digits}e{exp}") } else { format!("{}.{}e{exp}", &digits[..1], &digits[1..]) }
    };
    format!("{sign}{body}")
}

/// Every match of `re` the way a JavaScript global regex with a look-behind at its start finds them: a match whose
/// text before it fails `allowed` is skipped, and the search goes on one character later.
pub fn captures_not_after<'h>(re: &Regex, text: &'h str, allowed: impl Fn(&str) -> bool) -> Vec<regex::Captures<'h>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at <= text.len() {
        let Some(m) = re.captures_at(text, at) else { break };
        let whole = m.get(0).unwrap();
        if allowed(&text[..whole.start()]) {
            at = if whole.end() > whole.start() { whole.end() } else { whole.end() + 1 };
            out.push(m);
        } else {
            at = whole.start() + text[whole.start()..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// JavaScript truthiness of a JSON value.
pub fn truthy(v: &serde_json::Value) -> bool {
    use serde_json::Value;
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Truthiness of a property that may be missing (undefined is falsy).
pub fn truthy_at(v: Option<&serde_json::Value>) -> bool {
    v.is_some_and(truthy)
}

/// `String(v)` for a JSON value; None is undefined.
pub fn string_of(v: Option<&serde_json::Value>) -> String {
    use serde_json::Value;
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => num_text(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { string_of(Some(x)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// `v ?? ""` then `String()`: missing and null are the empty string.
pub fn string_or_empty(v: Option<&serde_json::Value>) -> String {
    match v {
        None | Some(serde_json::Value::Null) => String::new(),
        x => string_of(x),
    }
}

/// `Number(v)` for a JSON value; None is undefined (NaN).
pub fn number_of(v: Option<&serde_json::Value>) -> f64 {
    use serde_json::Value;
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => number(s),
        Some(a @ Value::Array(_)) => number(&string_of(Some(a))),
        Some(Value::Object(_)) => f64::NAN,
    }
}

/// `s.length`: UTF-16 code units.
pub fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JavaScript's `toUpperCase` of a string's first unit and `toLowerCase` of the rest, as `titleCase` does.
pub fn capitalize(w: &str) -> String {
    let mut chars = w.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars.as_str().to_lowercase().chars()).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_and_print_like_javascript() {
        assert_eq!(number(" 3 "), 3.0);
        assert_eq!(number(""), 0.0);
        assert_eq!(number(".5"), 0.5);
        assert_eq!(number("1e3"), 1000.0);
        assert_eq!(number("0x10"), 16.0);
        assert!(number("7g").is_nan() && number("inf").is_nan() && number("1/2").is_nan());
        for (n, t) in [(0.5, "0.5"), (15.0, "15"), (1e21, "1e+21"), (1e-7, "1e-7"), (0.000001, "0.000001"),
            (123.456, "123.456"), (-2.83, "-2.83"), (1.5e-10, "1.5e-10"), (2.5e25, "2.5e+25"), (100.0, "100")] {
            assert_eq!(num_text(n), t);
        }
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -2.0);
        assert_eq!(round(0.49999999999999994), 0.0);
    }

    #[test]
    fn regex_classes_are_javascripts() {
        assert!(re(r"\bcart\b", "i").is_match("CART!"));
        // é isn't an ASCII word character, so JavaScript sees a word start before the c (Unicode \b wouldn't).
        assert!(re(r"\bcart\b", "i").is_match("écart"));
        assert!(re(r"^\d+$", "").is_match("123") && !re(r"^\d+$", "").is_match("١٢٣"));
        assert!(re(r"[\s\-|]x", "").is_match("\u{FEFF}x"));
        assert_eq!(trim("\u{FEFF} a \u{A0}"), "a");
        assert!(re(r"^[\s\S]*$", "").is_match("a\nb"));
        assert!(re(r"^[^\D]+$", "").is_match("42") && !re(r"^[^\D]+$", "").is_match("4a"));
    }
}
