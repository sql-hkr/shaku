//! Pipes drawn to size: JIS G 3452 outside diameters, long-radius elbows of
//! JIS B 2312.
use crate::*;
use shaku_core::edit::polyline_corner;

pub struct PipeSize {
    /// Nominal size, for example "50A".
    pub name: &'static str,
    /// Outside diameter in mm.
    pub od: f64,
    /// Centre-to-face length of a 90° long elbow in mm.
    pub elbow: f64,
}

const fn p(name: &'static str, od: f64, elbow: f64) -> PipeSize {
    PipeSize { name, od, elbow }
}

pub static SIZES: &[PipeSize] = &[
    p("15A", 21.7, 38.1),
    p("20A", 27.2, 38.1),
    p("25A", 34.0, 38.1),
    p("32A", 42.7, 47.6),
    p("40A", 48.6, 57.2),
    p("50A", 60.5, 76.2),
    p("65A", 76.3, 95.3),
    p("80A", 89.1, 114.3),
    p("90A", 101.6, 133.4),
    p("100A", 114.3, 152.4),
    p("125A", 139.8, 190.5),
    p("150A", 165.2, 228.6),
    p("200A", 216.3, 304.8),
    p("250A", 267.4, 381.0),
    p("300A", 318.5, 457.2),
    p("350A", 355.6, 533.4),
    p("400A", 406.4, 609.6),
    p("450A", 457.2, 685.8),
    p("500A", 508.0, 762.0),
];

/// Accepts `50A`, `50a` and `50`.
pub fn size(name: &str) -> Option<&'static PipeSize> {
    let n = name.trim().trim_end_matches(['a', 'A']);
    SIZES.iter().find(|s| s.name.trim_end_matches('A') == n)
}

pub struct Pipe {
    pub walls: Vec<Kind>,
    /// Weld lines where elbows start and end, and the open ends.
    pub joints: Vec<Kind>,
    pub center: Kind,
}

/// Double-line pipe along the points. Corners too tight for an elbow stay mitred.
pub fn double_line(path: &[Vec2], s: &PipeSize) -> Option<Pipe> {
    let mut center = Polyline::new(path.iter().copied(), false);
    if path.len() < 2 {
        return None;
    }
    for w in path.windows(3) {
        let (a, b) = (w[0].lerp(w[1], 0.999), w[1].lerp(w[2], 0.001));
        if let Ok(p) = polyline_corner(&center, a, b, s.elbow, None) {
            center = p;
        }
    }
    let center = Kind::Polyline(center);
    let curves = center.curves();
    let r = s.od / 2.0;
    let first = &curves[0];
    let left = first.start() + first.deriv(0.0).unit().perp() * r;
    let right = first.start() - first.deriv(0.0).unit().perp() * r;
    let walls = vec![edit::offset(&center, r, left)?, edit::offset(&center, r, right)?];
    let across = |p: Vec2, d: Vec2| {
        let n = d.unit().perp() * r;
        Kind::Line { a: p - n, b: p + n }
    };
    let mut joints = vec![across(first.start(), first.deriv(0.0))];
    for c in &curves {
        if matches!(c, Curve::Arc { .. }) {
            joints.push(across(c.start(), c.deriv(0.0)));
            joints.push(across(c.end(), c.deriv(1.0)));
        }
    }
    let last = curves.last()?;
    joints.push(across(last.end(), last.deriv(1.0)));
    Some(Pipe { walls, joints, center })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elbow_has_the_catalogue_radius() {
        let s = size("50").unwrap();
        let p = double_line(&[Vec2::ZERO, vec2(1000.0, 0.0), vec2(1000.0, 800.0)], s).unwrap();
        let r: Vec<f64> = p.center.curves().iter().filter_map(|c| if let Curve::Arc { r, .. } = c { Some(*r) } else { None }).collect();
        assert_eq!(r.len(), 1);
        assert!((r[0] - 76.2).abs() < 1e-9);
        // Two ends, two welds.
        assert_eq!(p.joints.len(), 4);
        let radii: Vec<f64> = p.walls.iter().flat_map(|w| w.curves()).filter_map(|c| if let Curve::Arc { r, .. } = c { Some(r) } else { None }).collect();
        assert!((radii[0] - radii[1]).abs() - 60.5 < 1e-9);
        assert!(size("999A").is_none());
    }
}
