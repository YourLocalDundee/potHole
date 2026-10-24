//! Reading Postgres's COPY text format, as `pg_restore --data-only -f -` prints a dump's tables: a
//! `COPY public.<table> (<columns>) FROM stdin;` line, one row per line with tab-separated fields, then `\.`.

use std::io::BufRead;

/// One table's rows as they come.
pub struct Table {
    pub name: String,
    pub columns: Vec<String>,
}

impl Table {
    /// The place of a column, by name.
    pub fn col(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }
}

/// Reads a COPY stream: calls `start` at each table's header and `row` with each row's fields (None for NULL).
pub fn read<R: BufRead>(
    mut input: R,
    mut start: impl FnMut(&Table),
    mut row: impl FnMut(&Table, &[Option<String>]) -> Result<(), String>,
) -> Result<(), String> {
    let mut table: Option<Table> = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line).map_err(|e| e.to_string())? == 0 {
            return Ok(());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        let text = String::from_utf8_lossy(&line);
        match &table {
            None => {
                if let Some(rest) = text.strip_prefix("COPY ") {
                    let t = header(rest).ok_or_else(|| format!("can't read COPY header: {text:.200}"))?;
                    start(&t);
                    table = Some(t);
                }
            }
            Some(t) => {
                if text == "\\." {
                    table = None;
                    continue;
                }
                let fields: Vec<Option<String>> = text.split('\t').map(field).collect();
                if fields.len() != t.columns.len() {
                    return Err(format!("{}: a row has {} fields, the header {}", t.name, fields.len(), t.columns.len()));
                }
                row(t, &fields)?;
            }
        }
    }
}

/// `public.stores (id, name, ...) FROM stdin;`
fn header(rest: &str) -> Option<Table> {
    let (name, rest) = rest.split_once(" (")?;
    let (cols, _) = rest.split_once(") FROM stdin")?;
    let name = name.rsplit('.').next()?.trim_matches('"').to_owned();
    let columns = cols.split(", ").map(|c| c.trim_matches('"').to_owned()).collect();
    Some(Table { name, columns })
}

/// One field: `\N` is NULL; backslash escapes are undone.
pub fn field(raw: &str) -> Option<String> {
    if raw == "\\N" {
        return None;
    }
    if !raw.contains('\\') {
        return Some(raw.to_owned());
    }
    let mut out: Vec<u8> = Vec::with_capacity(raw.len());
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 == b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let c = b[i + 1];
        i += 2;
        match c {
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(11),
            b'0'..=b'7' => {
                let mut v = u32::from(c - b'0');
                for _ in 0..2 {
                    if i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                        v = v * 8 + u32::from(b[i] - b'0');
                        i += 1;
                    }
                }
                out.push(v as u8);
            }
            b'x' => {
                let mut v = 0u32;
                let mut n = 0;
                while n < 2 && i < b.len() && b[i].is_ascii_hexdigit() {
                    v = v * 16 + (b[i] as char).to_digit(16).unwrap();
                    i += 1;
                    n += 1;
                }
                out.push(v as u8);
            }
            other => out.push(other),
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// A Postgres array's text, `{a,"b c",NULL}`, as its elements.
pub fn array(text: &str) -> Result<Vec<Option<String>>, String> {
    let inner = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).ok_or_else(|| format!("not an array: {text:.80}"))?;
    let mut out = Vec::new();
    if inner.is_empty() {
        return Ok(out);
    }
    let mut chars = inner.chars().peekable();
    loop {
        if chars.peek() == Some(&'"') {
            chars.next();
            let mut s = String::new();
            loop {
                match chars.next() {
                    Some('\\') => s.extend(chars.next()),
                    Some('"') => break,
                    Some(c) => s.push(c),
                    None => return Err(format!("unclosed quote in {text:.80}")),
                }
            }
            out.push(Some(s));
        } else {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c == ',' {
                    break;
                }
                s.push(c);
                chars.next();
            }
            out.push(if s == "NULL" { None } else { Some(s) });
        }
        match chars.next() {
            Some(',') => continue,
            None => return Ok(out),
            Some(c) => return Err(format!("unexpected {c:?} in {text:.80}")),
        }
    }
}

/// `2026-10-21 13:06:51.370085+00` as milliseconds since 1970 (UTC), the fraction cut to milliseconds as JavaScript
/// reads it.
pub fn timestamp(text: &str) -> Result<i64, String> {
    let bad = || format!("not a timestamp: {text:.60}");
    let (date, rest) = text.split_once(' ').ok_or_else(bad)?;
    let mut d = date.splitn(3, '-');
    let (y, m, day): (i64, i64, i64) = (
        d.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?,
        d.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?,
        d.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?,
    );
    let off_at = rest.rfind(['+', '-']).ok_or_else(bad)?;
    let (clock, offset) = rest.split_at(off_at);
    let mut c = clock.splitn(3, ':');
    let h: i64 = c.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?;
    let min: i64 = c.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?;
    let sec = c.next().ok_or_else(bad)?;
    let (whole, frac) = sec.split_once('.').unwrap_or((sec, ""));
    let s: i64 = whole.parse().map_err(|_| bad())?;
    let ms: i64 = format!("{frac:0<3}")[..3].parse().map_err(|_| bad())?;
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let mut o = offset[1..].split(':');
    let oh: i64 = o.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?;
    let om: i64 = o.next().map_or(Ok(0), |x| x.parse()).map_err(|_| bad())?;
    let days = days_from_civil(y, m, day);
    Ok(((days * 24 + h) * 60 + min - sign * (oh * 60 + om)) * 60_000 + s * 1000 + ms)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + d - 1;
    era * 146_097 + doe - 719_468
}

/// A PostGIS point's hex EWKB as (lon, lat).
pub fn point(hex: &str) -> Result<(f64, f64), String> {
    let bad = || format!("not a point: {hex:.60}");
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    let little = *bytes.first().ok_or_else(bad)? == 1;
    let u32_at = |i: usize| -> Result<u32, String> {
        let b: [u8; 4] = bytes.get(i..i + 4).ok_or_else(bad)?.try_into().unwrap();
        Ok(if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    };
    let f64_at = |i: usize| -> Result<f64, String> {
        let b: [u8; 8] = bytes.get(i..i + 8).ok_or_else(bad)?.try_into().unwrap();
        Ok(if little { f64::from_le_bytes(b) } else { f64::from_be_bytes(b) })
    };
    let kind = u32_at(1)?;
    if kind & 0xFFFF != 1 {
        return Err(bad());
    }
    let at = if kind & 0x2000_0000 != 0 { 9 } else { 5 };
    Ok((f64_at(at)?, f64_at(at + 8)?))
}

/// A PostGIS polygon or multipolygon's hex EWKB as polygons of rings of (lon, lat).
pub fn polygons(hex: &str) -> Result<Vec<Vec<Vec<[f64; 2]>>>, String> {
    let bad = || format!("not a polygon: {hex:.60}");
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16))
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    let mut at = 0;
    let out = read_geometry(&bytes, &mut at).ok_or_else(bad)?;
    Ok(out)
}

fn read_geometry(b: &[u8], at: &mut usize) -> Option<Vec<Vec<Vec<[f64; 2]>>>> {
    let little = *b.get(*at)? == 1;
    *at += 1;
    let u32_at = |at: &mut usize| -> Option<u32> {
        let v: [u8; 4] = b.get(*at..*at + 4)?.try_into().ok()?;
        *at += 4;
        Some(if little { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) })
    };
    let f64_at = |at: &mut usize| -> Option<f64> {
        let v: [u8; 8] = b.get(*at..*at + 8)?.try_into().ok()?;
        *at += 8;
        Some(if little { f64::from_le_bytes(v) } else { f64::from_be_bytes(v) })
    };
    let kind = u32_at(at)?;
    if kind & 0x2000_0000 != 0 {
        u32_at(at)?; // the SRID
    }
    match kind & 0xFFFF {
        3 => {
            let rings = u32_at(at)?;
            let mut poly = Vec::new();
            for _ in 0..rings {
                let n = u32_at(at)?;
                let mut ring = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    ring.push([f64_at(at)?, f64_at(at)?]);
                }
                poly.push(ring);
            }
            Some(vec![poly])
        }
        6 => {
            let n = u32_at(at)?;
            let mut out = Vec::new();
            for _ in 0..n {
                out.extend(read_geometry(b, at)?);
            }
            Some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_and_arrays() {
        assert_eq!(field("\\N"), None);
        assert_eq!(field("a\\tb\\\\c\\nd").as_deref(), Some("a\tb\\c\nd"));
        assert_eq!(field("caf\\303\\251").as_deref(), Some("café"));
        assert_eq!(array("{}").unwrap(), Vec::<Option<String>>::new());
        let a = array(r#"{storefront,pickup,"two words","say \"hi\"",NULL}"#).unwrap();
        assert_eq!(a, [Some("storefront".into()), Some("pickup".into()), Some("two words".into()), Some("say \"hi\"".into()), None]);
        assert_eq!(array("{0,6}").unwrap(), [Some("0".into()), Some("6".into())]);
    }

    #[test]
    fn timestamps() {
        assert_eq!(timestamp("1970-01-01 00:00:00+00").unwrap(), 0);
        assert_eq!(timestamp("2026-10-21 13:06:51.370085+00").unwrap(), 1_792_588_011_370);
        assert_eq!(timestamp("2026-10-21 08:06:51.37-05").unwrap(), 1_792_588_011_370);
        assert_eq!(timestamp("2026-10-21 18:36:51+05:30").unwrap(), 1_792_588_011_000);
    }

    #[test]
    fn points() {
        // SRID 4326, x -94.88, y 36.87 (little-endian EWKB).
        let mut hex = String::from("0101000020E6100000");
        for v in [-94.88f64, 36.87] {
            hex.extend(v.to_le_bytes().iter().map(|b| format!("{b:02X}")));
        }
        assert_eq!(point(&hex).unwrap(), (-94.88, 36.87));
    }

    #[test]
    fn multipolygons() {
        // One polygon with one ring (a triangle), little-endian, SRID 4326, inside a multipolygon.
        let mut hex = String::from("0106000020E610000001000000010300000001000000040000");
        hex.push_str("00");
        for v in [0.0f64, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0] {
            hex.extend(v.to_le_bytes().iter().map(|b| format!("{b:02X}")));
        }
        let p = polygons(&hex).unwrap();
        assert_eq!(p, vec![vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, 0.0]]]]);
    }

    #[test]
    fn a_stream() {
        let text = "SET x = 1;\nCOPY public.t (id, name) FROM stdin;\n1\tA\n2\t\\N\n\\.\n";
        let mut rows = Vec::new();
        read(text.as_bytes(), |t| assert_eq!(t.columns, ["id", "name"]), |_, f| {
            rows.push(f.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(rows, [vec![Some("1".into()), Some("A".into())], vec![Some("2".into()), None]]);
    }
}
