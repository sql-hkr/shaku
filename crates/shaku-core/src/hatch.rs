//! Hatch pattern lines clipped to their boundary.
use crate::entity::{Hatch, HatchFill, loop_points};
use crate::geom::*;
use std::f64::consts::PI;

struct Family {
    angle: f64,
    origin: Vec2,
    /// Distance between neighbouring lines, and shift along the line per row.
    pitch: f64,
    shift: f64,
    /// Same meaning as linetype patterns; empty = continuous.
    dashes: &'static [f64],
}

const fn fam(angle: f64, x: f64, y: f64, pitch: f64, shift: f64, dashes: &'static [f64]) -> Family {
    Family { angle, origin: vec2(x, y), pitch, shift, dashes }
}

pub const PATTERNS: &[&str] = &["ANSI31", "ANSI32", "ANSI37", "LINE", "NET", "BRICK", "DOTS", "CONCRETE"];

/// Drawn as it should be, rather than with a stand-in?
pub fn is_known(name: &str) -> bool {
    PATTERNS.iter().any(|p| p.eq_ignore_ascii_case(name))
}

/// Pattern sizes are paper millimetres at scale 1.
fn families(name: &str) -> &'static [Family] {
    const D: f64 = PI / 4.0;
    static A31: [Family; 1] = [fam(D, 0.0, 0.0, 3.0, 0.0, &[])];
    static A32: [Family; 2] = [fam(D, 0.0, 0.0, 9.0, 0.0, &[]), fam(D, 4.2, 0.0, 9.0, 0.0, &[])];
    static A37: [Family; 2] = [fam(D, 0.0, 0.0, 3.0, 0.0, &[]), fam(3.0 * D, 0.0, 0.0, 3.0, 0.0, &[])];
    static LINE: [Family; 1] = [fam(0.0, 0.0, 0.0, 3.0, 0.0, &[])];
    static NET: [Family; 2] = [fam(0.0, 0.0, 0.0, 3.0, 0.0, &[]), fam(PI / 2.0, 0.0, 0.0, 3.0, 0.0, &[])];
    static BRICK: [Family; 2] =
        [fam(0.0, 0.0, 0.0, 3.0, 0.0, &[]), fam(PI / 2.0, 0.0, 0.0, 3.0, 3.0, &[3.0, -3.0])];
    static DOTS: [Family; 1] = [fam(0.0, 0.0, 0.0, 2.0, 1.0, &[0.25, -1.75])];
    static CONC: [Family; 3] = [
        fam(D, 0.0, 0.0, 12.0, 0.0, &[]),
        fam(D, 1.3, 0.0, 12.0, 0.0, &[]),
        fam(D, 2.6, 0.0, 12.0, 0.0, &[]),
    ];
    match name.to_ascii_uppercase().as_str() {
        "ANSI32" => &A32,
        "ANSI37" => &A37,
        "LINE" => &LINE,
        "NET" => &NET,
        "BRICK" => &BRICK,
        "DOTS" => &DOTS,
        "CONCRETE" => &CONC,
        _ => &A31,
    }
}

/// One line family as other formats describe it: angle, base point, offset to
/// the next line and dash lengths.
pub type LineFamily = (f64, Vec2, Vec2, Vec<f64>);

pub fn definition(name: &str, angle: f64, scale: f64) -> Vec<LineFamily> {
    families(name)
        .iter()
        .map(|f| {
            let a = f.angle + angle;
            (
                a,
                f.origin.rotate(angle) * scale,
                vec2(f.shift, f.pitch).rotate(a) * scale,
                f.dashes.iter().map(|d| d * scale).collect(),
            )
        })
        .collect()
}

/// Segments of a pattern hatch. A pattern too dense to be useful yields `None`.
pub fn pattern_lines(h: &Hatch, tol: f64) -> Option<Vec<(Vec2, Vec2)>> {
    let HatchFill::Pattern { name, angle, scale } = &h.fill else { return Some(vec![]) };
    let loops: Vec<Vec<Vec2>> = h.loops.iter().map(|l| loop_points(l, tol)).collect();
    let mut out = vec![];
    for f in families(name) {
        // Work in a frame where the pattern lines are horizontal.
        let a = angle + f.angle;
        let org = f.origin.rotate(*angle) * *scale;
        let local: Vec<Vec<Vec2>> = loops.iter().map(|l| l.iter().map(|p| (*p - org).rotate(-a)).collect()).collect();
        let b = BBox::of(local.iter().flatten().copied());
        let pitch = f.pitch * scale;
        if b.is_empty() {
            continue;
        }
        let (r0, r1) = ((b.min.y / pitch).ceil(), (b.max.y / pitch).floor());
        if !(r1 - r0).is_finite() || r1 - r0 > 5000.0 {
            return None;
        }
        let mut row = r0;
        while row <= r1 {
            // A hair above the row avoids hitting vertices exactly.
            let y = row * pitch;
            let ys = y + pitch * 1e-7;
            let mut xs = vec![];
            for l in &local {
                for i in 0..l.len() {
                    let (p, q) = (l[i], l[(i + 1) % l.len()]);
                    if (p.y > ys) != (q.y > ys) {
                        xs.push(p.x + (ys - p.y) / (q.y - p.y) * (q.x - p.x));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for w in xs.as_chunks::<2>().0 {
                let mut put = |x0: f64, x1: f64| {
                    if x1 > x0 {
                        out.push((vec2(x0, y).rotate(a) + org, vec2(x1, y).rotate(a) + org));
                    }
                };
                if f.dashes.is_empty() {
                    put(w[0], w[1]);
                    continue;
                }
                let period: f64 = f.dashes.iter().map(|d| d.abs()).sum::<f64>() * scale;
                if (w[1] - w[0]) / period > 5000.0 {
                    return None;
                }
                let base = row * f.shift * scale;
                let mut x = ((w[0] - base) / period).floor() * period + base;
                while x < w[1] {
                    let mut s = x;
                    for d in f.dashes {
                        let e = s + d.abs() * scale;
                        if *d > 0.0 {
                            put(s.max(w[0]), e.min(w[1]));
                        }
                        s = e;
                    }
                    x += period;
                }
            }
            if out.len() > 200_000 {
                return None;
            }
            row += 1.0;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::PVertex;

    fn square(x: f64, y: f64, s: f64) -> Vec<PVertex> {
        [vec2(x, y), vec2(x + s, y), vec2(x + s, y + s), vec2(x, y + s)].map(PVertex::from).to_vec()
    }

    #[test]
    fn respects_holes() {
        let h = Hatch {
            loops: vec![square(0.0, 0.0, 30.0), square(10.0, 10.0, 10.0)],
            fill: HatchFill::Pattern { name: "LINE".into(), angle: 0.0, scale: 1.0 },
        };
        let l = pattern_lines(&h, 0.01).unwrap();
        assert!(l.iter().all(|(a, b)| {
            let m = a.mid(*b);
            !(m.x > 10.0 && m.x < 20.0 && m.y > 10.0 && m.y < 19.9)
        }));
        let total: f64 = l.iter().map(|(a, b)| a.dist(*b)).sum();
        // 10 rows of 30 mm, 3 or 4 of which cross the 10 mm hole.
        assert!((250.0..=280.0).contains(&total), "{total}");
    }

    #[test]
    fn dense_pattern_is_refused() {
        let h = Hatch {
            loops: vec![square(0.0, 0.0, 1e9)],
            fill: HatchFill::Pattern { name: "NET".into(), angle: 0.0, scale: 0.01 },
        };
        assert!(pattern_lines(&h, 1.0).is_none());
    }
}
