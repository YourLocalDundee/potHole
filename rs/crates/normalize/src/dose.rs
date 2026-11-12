//! The THC in an edible's or drink's package, read from its name (Joseph, 2026-11-12: names like "100mg | 10ct" say
//! what the package holds, while sources' THC numbers for edibles are often one piece's, a percent, or wrong).

/// The most THC one piece is taken to hold; a larger "each" is read as the package's.
const MAX_PIECE_MG: f64 = 100.0;

/// One "N mg" in a name: the number, and whether it's one piece's ("10mg each", "10mg/ea", "per piece").
fn mg_mentions(name: &str) -> Vec<(f64, bool)> {
    let lower = name.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'.')) {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || b[i] == b',') {
                i += 1;
            }
            let num: String = lower[start..i].chars().filter(|c| *c != ',').collect();
            let mut j = i;
            while j < b.len() && b[j] == b' ' {
                j += 1;
            }
            if lower[j..].starts_with("mg") && !lower[j + 2..].starts_with(|c: char| c.is_ascii_alphabetic() && c != 's') {
                if let Ok(n) = num.parse::<f64>() {
                    let rest = lower[j + 2..].trim_start_matches(['s', ' ', '/']);
                    let each = ["each", "ea", "per ", "a piece", "piece", "pc", "serving", "dose"].iter().any(|w| rest.starts_with(w));
                    // No piece holds over 100 mg: "2000mg/ea" on a 20-pack is the package's (menus mislabel it).
                    if n > 0.0 && n <= 10_000.0 {
                        out.push((n, each && n <= MAX_PIECE_MG));
                    }
                }
            }
            i = j.max(i);
        } else {
            i += 1;
        }
    }
    out
}

/// "10ct", "10 pack", "20pk", "10-count", "5 pieces": how many pieces the package has (above 1).
pub fn pack_count(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let mut j = i;
            while j < b.len() && (b[j] == b' ' || b[j] == b'-') {
                j += 1;
            }
            let rest = &lower[j..];
            let word_end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
            let word = &rest[..word_end];
            if ["ct", "count", "pk", "pack", "pc", "pcs", "piece", "pieces"].contains(&word) {
                if let Ok(n) = lower[start..i].parse::<u32>() {
                    if (2..=500).contains(&n) {
                        return Some(n);
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

/// The package's THC in mg from its name: the largest total named ("100mg | 10ct | 10mg/ea" is 100), or one piece's
/// times the pieces when only that is named ("10mg each, 10 pack" is 100). None when the name gives no mg.
pub fn package_mg(name: &str) -> Option<f64> {
    let m = mg_mentions(name);
    let total = m.iter().filter(|(_, each)| !each).map(|(n, _)| *n).fold(None, |a: Option<f64>, n| Some(a.map_or(n, |a| a.max(n))));
    if total.is_some() {
        return total;
    }
    let each = m.iter().find(|(_, each)| *each).map(|(n, _)| *n)?;
    Some(each * f64::from(pack_count(name).unwrap_or(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_totals_from_names() {
        assert_eq!(package_mg("Eighth Brother | Sour Citrus | Gummies | 100mg | 10ct"), Some(100.0));
        assert_eq!(package_mg("NANO ... 100mg | 10ct | 10mg/ea"), Some(100.0));
        assert_eq!(package_mg("Midnight Berries 15mg each 4pk"), Some(60.0));
        assert_eq!(package_mg("Kanha 1:1:1 50mg THC"), Some(50.0));
        assert_eq!(package_mg("pure craft- Bad Boy Xotix - 1000MG Gummies - Cherry"), Some(1000.0));
        assert_eq!(package_mg("Peach - 100mg THC Single Gummies"), Some(100.0));
        assert_eq!(package_mg("Boost-Tropical Punch-Edible-100mg-VYB by VYB"), Some(100.0));
        assert_eq!(package_mg("Gr\u{fc}n THC Lemonade Mega Pearl - 100MG - 1pk"), Some(100.0));
        assert_eq!(package_mg("628 MEDIBLES 90MG 3PK HARD CANDY - ASSORTED"), Some(90.0));
        assert_eq!(package_mg("Doritos - Cool Ranch"), None);
        assert_eq!(package_mg("Blue Dream 3.5g"), None);
        assert_eq!(package_mg("2mg"), Some(2.0));
        assert_eq!(package_mg("CBD 1000mg Tincture"), Some(1000.0));
        assert_eq!(package_mg("Green Apple Gummies | 20pk | 2000mg/ea"), Some(2000.0));
        assert_eq!(package_mg("Smokiez | Sour Watermelon 20mg THC - 2pk"), Some(20.0));
    }

    #[test]
    fn pieces() {
        assert_eq!(pack_count("Gummies | 100mg | 10ct"), Some(10));
        assert_eq!(pack_count("628 MEDIBLES 90MG 3PK"), Some(3));
        assert_eq!(pack_count("Mega Pearl - 100MG - 1pk"), None);
        assert_eq!(pack_count("20 pack"), Some(20));
        assert_eq!(pack_count("Single Gummy"), None);
    }
}
