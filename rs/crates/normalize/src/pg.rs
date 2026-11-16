//! Postgres's number rules, for results that must read as today's SQL gives them: `round(x::numeric, n)` on a
//! float8 and float8's own text.

/// `round(x::numeric, places)` as text: a float8 becomes numeric at 15 significant digits, then rounds half away from
/// zero, and the text keeps exactly `places` decimals.
pub fn pg_round(x: f64, places: usize) -> String {
    // Postgres's numeric has these three as words; formatting them as digits has no exponent to split (it panicked
    // the price flags on a $0 median, 2026-11-12).
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    // The float8-to-numeric step: 15 significant digits.
    let s = format!("{:.*e}", 14, x);
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let negative = mantissa.starts_with('-');
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // The number as integer digits times 10^(exp - 14); keep `places` decimals, rounding half away from zero.
    let shift = exp - 14 + places as i32;
    let mut int: Vec<u8> = digits.clone();
    let mut round_up = false;
    if shift < 0 {
        let cut = (-shift) as usize;
        if cut > int.len() {
            int = vec![0];
        } else {
            round_up = int[int.len() - cut] >= 5;
            int.truncate(int.len() - cut);
            if int.is_empty() {
                int.push(0);
            }
        }
    } else {
        int.extend(std::iter::repeat_n(0, shift as usize));
    }
    if round_up {
        let mut i = int.len();
        loop {
            if i == 0 {
                int.insert(0, 1);
                break;
            }
            i -= 1;
            if int[i] == 9 {
                int[i] = 0;
            } else {
                int[i] += 1;
                break;
            }
        }
    }
    while int.len() <= places {
        int.insert(0, 0);
    }
    let (whole, frac) = int.split_at(int.len() - places);
    let whole: String = whole.iter().map(|d| (d + b'0') as char).collect::<String>().trim_start_matches('0').to_owned();
    let whole = if whole.is_empty() { "0".to_owned() } else { whole };
    let frac: String = frac.iter().map(|d| (d + b'0') as char).collect();
    let zero = whole == "0" && frac.bytes().all(|b| b == b'0');
    let sign = if negative && !zero { "-" } else { "" };
    if places == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{frac}") }
}

/// `x::float8` as text: the shortest digits that read back the same, with an exponent below 1e-4 or from 1e15.
pub fn pg_float8(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    // NaN and the infinities have no exponent to split; float8's text for them is the word.
    if !x.is_finite() {
        return crate::js::num_text(x);
    }
    let s = format!("{:e}", x);
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if !(-4..15).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    crate::js::num_text(x)
}

/// `round(x::numeric, places)::float8`.
pub fn round_f(x: f64, places: usize) -> f64 {
    fast_round(x, places as u32).unwrap_or_else(|| pg_round(x, places).parse().unwrap_or(f64::NAN))
}

const TENS: [f64; 7] = [1.0, 10.0, 100.0, 1e3, 1e4, 1e5, 1e6];

/// Rounding without text when `x` isn't near a half: then the 15 digits Postgres keeps (or the digits a stored
/// numeric had) can't change which way it rounds, and an integer over a power of ten is the nearest f64 to the
/// rounded decimal, as reading its text gives. None near a half, or for numbers too big to scale exactly.
pub fn fast_round(x: f64, places: u32) -> Option<f64> {
    let scale = *TENS.get(places as usize)?;
    let y = x * scale;
    if !y.is_finite() || y.abs() >= 1e9 {
        return None;
    }
    let frac = y.abs().fract();
    if (frac - 0.5).abs() < 1e-6 {
        return None;
    }
    let n = y.round();
    // round(-0.4) is -0; Postgres gives 0.
    Some(if n == 0.0 { 0.0 } else { n / scale })
}

/// A Postgres numeric: `digits / 10^scale`, exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dec {
    pub digits: i128,
    pub scale: u32,
}

impl Dec {
    fn parse(text: &str) -> Dec {
        let (int, frac) = text.split_once('.').unwrap_or((text, ""));
        let digits: i128 = format!("{int}{frac}").parse().unwrap_or(0);
        Dec { digits, scale: frac.len() as u32 }.trimmed()
    }

    fn trimmed(mut self) -> Dec {
        while self.scale > 0 && self.digits % 10 == 0 {
            self.digits /= 10;
            self.scale -= 1;
        }
        self
    }

    /// A numeric column's value, read back from the f64 it was stored as (its shortest digits are the numeric's).
    pub fn stored(x: f64) -> Dec {
        Dec::parse(&format!("{x}"))
    }

    /// `x::numeric` for a float8: 15 significant digits.
    pub fn from_float8(x: f64) -> Dec {
        // A NaN or infinite factor (a deal's percent that came through as NaN) counts as 0, as `parse` treats text it
        // can't read, instead of panicking the search on the missing exponent.
        if !x.is_finite() {
            return Dec { digits: 0, scale: 0 };
        }
        let s = format!("{:.14e}", x);
        let (mantissa, exp) = s.split_once('e').unwrap();
        let exp: i32 = exp.parse().unwrap();
        let negative = mantissa.starts_with('-');
        let digits: i128 = mantissa.bytes().filter(u8::is_ascii_digit).fold(0, |n, b| n * 10 + i128::from(b - b'0'));
        let digits = if negative { -digits } else { digits };
        // mantissa digits × 10^(exp − 14)
        let shift = exp - 14;
        if shift >= 0 {
            Dec { digits: digits * 10i128.pow(shift as u32), scale: 0 }
        } else {
            Dec { digits, scale: (-shift) as u32 }.trimmed()
        }
    }

    pub fn int(n: i64) -> Dec {
        Dec { digits: n.into(), scale: 0 }
    }

    fn at_scale(self, scale: u32) -> i128 {
        self.digits * 10i128.pow(scale - self.scale)
    }

    pub fn add(self, o: Dec) -> Dec {
        let scale = self.scale.max(o.scale);
        Dec { digits: self.at_scale(scale) + o.at_scale(scale), scale }.trimmed()
    }

    pub fn sub(self, o: Dec) -> Dec {
        self.add(Dec { digits: -o.digits, scale: o.scale })
    }

    pub fn mul(self, o: Dec) -> Dec {
        Dec { digits: self.digits * o.digits, scale: self.scale + o.scale }.trimmed()
    }

    /// `round(x, places)`: half away from zero.
    pub fn round(self, places: u32) -> Dec {
        if self.scale <= places {
            return self;
        }
        let div = 10i128.pow(self.scale - places);
        let (q, r) = (self.digits / div, self.digits % div);
        let q = if r.abs() * 2 >= div { q + self.digits.signum() } else { q };
        Dec { digits: q, scale: places }.trimmed()
    }

    pub fn is_positive(self) -> bool {
        self.digits > 0
    }

    pub fn text(self) -> String {
        let neg = self.digits < 0;
        let s = self.digits.unsigned_abs().to_string();
        let s = if self.scale == 0 {
            s
        } else {
            let s = format!("{s:0>width$}", width = self.scale as usize + 1);
            let (a, b) = s.split_at(s.len() - self.scale as usize);
            format!("{a}.{b}")
        };
        if neg { format!("-{s}") } else { s }
    }

    /// `::float8`: the nearest f64.
    pub fn to_f64(self) -> f64 {
        self.text().parse().unwrap_or(f64::NAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimals() {
        assert_eq!(Dec::stored(20.00005).round(2).to_f64(), 20.0);
        assert_eq!(Dec::stored(2.675).round(2).to_f64(), 2.68);
        assert_eq!(Dec::from_float8(0.9).text(), "0.9");
        assert_eq!(Dec::from_float8(1.0 - 15.0 / 100.0).text(), "0.85");
        assert_eq!(Dec::stored(19.99).mul(Dec::from_float8(0.85)).round(2).to_f64(), 16.99);
        assert_eq!(Dec::stored(20.0).add(Dec::stored(3.5).mul(Dec::stored(0.877))).text(), "23.0695");
        assert_eq!(Dec::stored(-2.5).round(0).to_f64(), -3.0);
        assert_eq!(Dec::stored(3.5).mul(Dec::int(10)).text(), "35");
        assert_eq!(Dec::from_float8(1234567.0).text(), "1234567");
        assert_eq!(Dec::from_float8(f64::NAN).text(), "0");
        assert_eq!(Dec::from_float8(f64::INFINITY).text(), "0");
        assert_eq!(pg_float8(f64::NAN), "NaN");
        assert_eq!(pg_float8(f64::NEG_INFINITY), "-Infinity");
        assert_eq!(pg_round(f64::INFINITY, 2), "Infinity");
        assert_eq!(round_f(12.004999999999999, 2), 12.01);
        // The fast path gives what the text path gives.
        let mut x = 0.001f64;
        while x < 5000.0 {
            for p in 0..3 {
                let text: f64 = pg_round(x, p).parse().unwrap();
                assert_eq!(round_f(x, p), text, "{x} to {p}");
                assert_eq!(round_f(-x, p), if text == 0.0 { 0.0 } else { -text }, "-{x} to {p}");
            }
            x = x * 1.000_37 + 0.000_013;
        }
    }
}
