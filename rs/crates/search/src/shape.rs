//! Drawn areas (PLAN-REWRITE.md "Drawing areas"): an outline becomes one whole shape as it's drawn. Where the line
//! crosses itself, the shape is the outer boundary of all its loops with every gap inside filled, so the area is one
//! solid piece, not a tangle of crossing lines. Also the circle a pin and a radius make, and areas in square miles
//! (on the WGS 84 ellipsoid, as the search measures).
//!
//! Points are (longitude, latitude).

use geographiclib_rs::{DirectGeodesic, Geodesic, PolygonArea, Winding};
use std::collections::HashMap;

const SQ_METRES_PER_SQ_MILE: f64 = crate::MILES * crate::MILES;
/// The WGS 84 ellipsoid's whole area.
const EARTH_SQ_METRES: f64 = 5.100_656_217_240_886e14;

/// Where segments `p1-p2` and `p3-p4` cross, as the share along each, when they do (not when they only touch at an
/// end they share, or run along each other).
fn crossing(p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], p4: [f64; 2]) -> Option<(f64, f64)> {
    let (d1, d2) = ([p2[0] - p1[0], p2[1] - p1[1]], [p4[0] - p3[0], p4[1] - p3[1]]);
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den == 0.0 {
        return None;
    }
    let w = [p3[0] - p1[0], p3[1] - p1[1]];
    let t = (w[0] * d2[1] - w[1] * d2[0]) / den;
    let u = (w[0] * d1[1] - w[1] * d1[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// The outline as one whole shape: its outer boundary, every crossing resolved and every gap inside filled. The ring
/// is closed (first point repeated last), counterclockwise. Fewer than three distinct points give none.
pub fn whole_shape(line: &[[f64; 2]]) -> Option<Vec<[f64; 2]>> {
    // The points, without repeats; the outline closes back to its first point.
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for p in line {
        if p.iter().all(|x| x.is_finite()) && pts.last() != Some(p) {
            pts.push(*p);
        }
    }
    while pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 {
        return None;
    }
    let n = pts.len();
    let seg = |i: usize| (pts[i], pts[(i + 1) % n]);
    // Each segment's crossings with the others, as (share along it, vertex).
    let mut verts: Vec<[f64; 2]> = pts.clone();
    let mut cuts: Vec<Vec<(f64, usize)>> = (0..n).map(|i| vec![(0.0, i), (1.0, (i + 1) % n)]).collect();
    for i in 0..n {
        for j in i + 1..n {
            // Neighbouring segments share an end, which isn't a crossing.
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let ((a, b), (c, d)) = (seg(i), seg(j));
            if let Some((t, u)) = crossing(a, b, c, d) {
                let v = verts.len();
                verts.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
                cuts[i].push((t, v));
                cuts[j].push((u, v));
            }
        }
    }
    // The pieces between crossings, as an undirected graph.
    let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
    for mut c in cuts {
        c.sort_by(|x, y| x.0.total_cmp(&y.0));
        for w in c.windows(2) {
            let (a, b) = (w[0].1, w[1].1);
            if a != b && verts[a] != verts[b] {
                next.entry(a).or_default().push(b);
                next.entry(b).or_default().push(a);
            }
        }
    }
    // Walk the outside: from the leftmost point, always take the sharpest right turn, which keeps the outside on the
    // right and so goes round counterclockwise.
    let start = *next.keys().min_by(|&&a, &&b| verts[a][0].total_cmp(&verts[b][0]).then(verts[a][1].total_cmp(&verts[b][1])))?;
    let turn = |from: [f64; 2], at: usize, to: usize| {
        let (b, o) = (from, [verts[to][0] - verts[at][0], verts[to][1] - verts[at][1]]);
        // The angle counterclockwise from the way back to the edge out, in (0, 2π].
        let a = (b[0] * o[1] - b[1] * o[0]).atan2(b[0] * o[0] + b[1] * o[1]);
        if a <= 0.0 { a + std::f64::consts::TAU } else { a }
    };
    let pick = |back: [f64; 2], at: usize| next[&at].iter().copied().min_by(|&x, &y| turn(back, at, x).total_cmp(&turn(back, at, y)));
    let mut ring = vec![verts[start]];
    // Coming down onto the leftmost point from above.
    let first = pick([0.0, 1.0], start)?;
    let (mut prev, mut at) = (start, first);
    for _ in 0..4 * verts.len() + 8 {
        ring.push(verts[at]);
        let back = [verts[prev][0] - verts[at][0], verts[prev][1] - verts[at][1]];
        let to = pick(back, at)?;
        if at == start && to == first {
            break;
        }
        (prev, at) = (at, to);
    }
    if ring.first() != ring.last() {
        ring.push(ring[0]);
    }
    (ring.len() >= 4).then_some(ring)
}

/// Square miles inside a ring (or a shape's rings, holes taken out), on the ellipsoid.
pub fn square_miles(rings: &[Vec<[f64; 2]>]) -> f64 {
    let g = Geodesic::wgs84();
    let mut total = 0.0;
    for (k, ring) in rings.iter().enumerate() {
        let mut pa = PolygonArea::new(&g, Winding::CounterClockwise);
        let pts = if ring.len() > 1 && ring.first() == ring.last() { &ring[..ring.len() - 1] } else { &ring[..] };
        for p in pts {
            pa.add_point(p[1], p[0]);
        }
        // A ring drawn the other way round is measured as the rest of the globe, so the smaller side is the shape.
        let (_, area, _) = pa.compute(false);
        let area = area.abs().min(EARTH_SQ_METRES - area.abs());
        total += if k == 0 { area } else { -area };
    }
    total / SQ_METRES_PER_SQ_MILE
}

/// The circle `miles` around a pin, as a closed ring of `points` points, for the map.
pub fn circle(lat: f64, lon: f64, miles: f64, points: usize) -> Vec<[f64; 2]> {
    let g = Geodesic::wgs84();
    let mut ring: Vec<[f64; 2]> = (0..points)
        .map(|i| {
            let (lat2, lon2): (f64, f64) = g.direct(lat, lon, 360.0 * i as f64 / points as f64, miles * crate::MILES);
            [lon2, lat2]
        })
        .collect();
    ring.push(ring[0]);
    ring
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(r: &[[f64; 2]]) -> f64 {
        r.windows(2).map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1]).sum::<f64>() / 2.0
    }

    #[test]
    fn a_square_stays_a_square() {
        let r = whole_shape(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]).unwrap();
        assert_eq!(r.len(), 5);
        assert!((area(&r) - 1.0).abs() < 1e-12, "counterclockwise, area 1");
        // Drawn the other way round, the same shape.
        let r = whole_shape(&[[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]).unwrap();
        assert!((area(&r) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_figure_eight_is_both_loops() {
        // Two unit squares' worth, crossing at (1, 0.5).
        let r = whole_shape(&[[0.0, 0.0], [2.0, 1.0], [2.0, 0.0], [0.0, 1.0]]).unwrap();
        assert!((area(&r) - 1.0).abs() < 1e-12, "{r:?}: the two triangles, 0.5 each");
    }

    #[test]
    fn a_loop_inside_is_filled() {
        // A big square with a smaller loop drawn inside it on the way round, crossing the outline: the whole square.
        let line = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [1.0, 4.0], [1.0, 2.0], [3.0, 2.0], [3.0, 5.0], [0.0, 5.0]];
        let r = whole_shape(&line).unwrap();
        // The line crosses itself at (3, 4); its outer boundary is (0,0) (4,0) (4,4) (3,4) (3,5) (0,5): the square
        // 0..4 × 0..4 and the strip 0..3 × 4..5, with the small loop inside filled: 16 + 3.
        assert!((area(&r) - 19.0).abs() < 1e-9, "{r:?}");
    }

    #[test]
    fn a_scribble_has_no_gaps() {
        // A star drawn in one stroke (a pentagram): its whole outline, centre included.
        let pts: Vec<[f64; 2]> = (0..5)
            .map(|k| {
                let a = std::f64::consts::FRAC_PI_2 + (k * 2) as f64 * std::f64::consts::TAU / 5.0;
                [a.cos(), a.sin()]
            })
            .collect();
        let r = whole_shape(&pts).unwrap();
        // The star's ten points; its area is the pentagram's outer outline, about 1.1226 for a unit circle.
        assert_eq!(r.len(), 11);
        assert!((area(&r) - 1.1226).abs() < 1e-3, "{}", area(&r));
    }

    #[test]
    fn miles() {
        let c = circle(36.154, -95.9928, 25.0, 180);
        let sq = square_miles(&[c]);
        assert!((sq - std::f64::consts::PI * 625.0).abs() < 1.0, "{sq}");
        assert!(whole_shape(&[[0.0, 0.0], [1.0, 1.0]]).is_none());
    }
}
