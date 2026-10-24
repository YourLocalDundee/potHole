//! Small geometry helpers (`src/lib/geo.ts`): which area a point is in.

/// A state's outline, or any drawn area: polygons, each an outer ring and its holes, as (lon, lat) points.
#[derive(Clone, Debug, PartialEq, Default)]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
#[rkyv(derive(Debug))]
pub struct Outline {
    pub polygons: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Ray casting, exactly as the TypeScript's `inRing`.
fn in_ring(lon: f64, lat: f64, ring: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let ([xi, yi], [xj, yj]) = (ring[i], ring[j]);
        if (yi > lat) != (yj > lat) && lon < (xj - xi) * (lat - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn in_polygon(lon: f64, lat: f64, rings: &[Vec<[f64; 2]>]) -> bool {
    let Some(outer) = rings.first() else { return false };
    in_ring(lon, lat, outer) && !rings[1..].iter().any(|hole| in_ring(lon, lat, hole))
}

impl Outline {
    /// True when the point is inside any of the polygons (`pointInGeoJSON`).
    pub fn contains(&self, lon: f64, lat: f64) -> bool {
        self.polygons.iter().any(|p| in_polygon(lon, lat, p))
    }

    /// The smallest lat/lon box around it: (min lat, min lon, max lat, max lon).
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut pts = self.polygons.iter().flat_map(|p| p.first()).flatten();
        let first = pts.next()?;
        Some(pts.fold((first[1], first[0], first[1], first[0]), |(a, b, c, d), p| (a.min(p[1]), b.min(p[0]), c.max(p[1]), d.max(p[0]))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rings_and_holes() {
        let square = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0], [0.0, 0.0]];
        let hole = vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0], [4.0, 4.0]];
        let o = Outline { polygons: vec![vec![square, hole]] };
        assert!(o.contains(1.0, 1.0));
        assert!(!o.contains(5.0, 5.0));
        assert!(!o.contains(11.0, 5.0));
        assert_eq!(o.bounds(), Some((0.0, 0.0, 10.0, 10.0)));
    }
}
