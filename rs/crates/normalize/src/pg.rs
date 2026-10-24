//! Postgres's number rules, for results that must read as today's SQL gives them: `round(x::numeric, n)` on a
//! float8 and float8's own text.

/// `round(x::numeric, places)` as text: a float8 becomes numeric at 15 significant digits, then rounds half away from
/// zero, and the text keeps exactly `places` decimals.
pub fn pg_round(x: f64, places: usize) -> String {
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
    pg_round(x, places).parse().unwrap_or(f64::NAN)
}
