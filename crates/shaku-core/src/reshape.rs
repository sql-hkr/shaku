//! Operations that give a shape another length, direction or outline.
use crate::curve::Curve;
use crate::entity::*;
use crate::geom::*;
use std::f64::consts::TAU;

/// The curves of something with two ends.
fn open(k: &Kind) -> Option<Vec<Curve>> {
    let ok = matches!(k, Kind::Line { .. } | Kind::Arc { .. } | Kind::Ellipse { .. } | Kind::Polyline(_) | Kind::Spline(_));
    (ok && !k.is_closed()).then(|| k.curves()).filter(|c| !c.is_empty())
}

pub fn length(k: &Kind) -> f64 {
    k.curves().iter().map(|c| c.length()).sum()
}

fn turned(v: Vec<Curve>) -> Vec<Curve> {
    v.iter().rev().map(|c| c.reversed()).collect()
}

/// LENGTHEN: another length, taken off or added at the end nearer to `at`. Lines and arcs grow
/// as they are; ellipses and splines can only be shortened.
pub fn with_length(k: &Kind, at: Vec2, len: f64) -> Option<Kind> {
    let mut v = open(k)?;
    let total = length(k);
    if !(len > 1e-9 && len.is_finite()) {
        return None;
    }
    let flip = at.dist(v[0].start()) < at.dist(v[v.len() - 1].end());
    if flip {
        v = turned(v);
    }
    if len < total {
        let mut left = len;
        let i = v.iter().position(|c| {
            let l = c.length();
            left -= l;
            left <= 1e-12
        })?;
        left += v[i].length();
        v.truncate(i + 1);
        v[i] = v[i].sub(0.0, v[i].at_length(left));
    } else {
        let more = len - total;
        let last = v.pop()?;
        v.push(match last {
            Curve::Line { a, b } => Curve::Line { a, b: b + (b - a).unit() * more },
            Curve::Arc { c, r, start, sweep } if sweep.abs() + more / r < TAU - 1e-9 => {
                Curve::Arc { c, r, start, sweep: sweep + (more / r).copysign(sweep) }
            }
            _ => return None,
        });
    }
    if flip {
        v = turned(v);
    }
    rebuild(k, v)
}

/// The same kind of shape from other curves.
fn rebuild(like: &Kind, v: Vec<Curve>) -> Option<Kind> {
    let Kind::Polyline(p) = like else { return v.into_iter().next().map(Kind::from) };
    let mut verts: Vec<PVertex> = v.iter().map(curve_vertex).collect::<Option<_>>()?;
    verts.push(v.last()?.end().into());
    Some(Kind::Polyline(Polyline { verts, closed: false, width: p.width }))
}

/// REVERSE. Arcs and circles always run counter-clockwise, so there is nothing to turn.
pub fn reversed(k: &Kind) -> Option<Kind> {
    Some(match k {
        Kind::Line { a, b } => Kind::Line { a: *b, b: *a },
        Kind::Spline(s) => Kind::Spline(s.reversed()),
        Kind::Polyline(p) => {
            let n = p.verts.len();
            // The bulge belongs to the segment after a corner, which now is the one before it.
            let bulge = |i: usize| -p.verts[(2 * n - 2 - i) % n].bulge;
            let verts = (0..n).map(|i| PVertex { p: p.verts[n - 1 - i].p, bulge: bulge(i) }).collect();
            Kind::Polyline(Polyline { verts, ..p.clone() })
        }
        _ => return None,
    })
}

/// BLEND: a spline from the end of one shape nearer to `p` to that of another nearer to `q`,
/// which leaves both without a corner.
pub fn blend(a: &Kind, p: Vec2, b: &Kind, q: Vec2) -> Option<Kind> {
    // End and direction in which it would go on.
    let end = |k: &Kind, at: Vec2| {
        let v = open(k)?;
        let (s, e) = (&v[0], &v[v.len() - 1]);
        Some(if at.dist(s.start()) < at.dist(e.end()) { (s.start(), -s.deriv(0.0).unit()) } else { (e.end(), e.deriv(1.0).unit()) })
    };
    let ((p, u), (q, w)) = (end(a, p)?, end(b, q)?);
    let d = p.dist(q) / 3.0;
    if d < 1e-9 {
        return None;
    }
    Some(Kind::Spline(Spline { degree: 3, ctrl: vec![p, p + u * d, q + w * d, q], knots: vec![0., 0., 0., 0., 1., 1., 1., 1.], weights: vec![] }))
}

/// REVCLOUD: arcs of about the length `arc` along an outline, bulging outwards.
pub fn cloud(outline: &Kind, arc: f64) -> Option<Kind> {
    let mut v = outline.curves();
    let closed = outline.is_closed();
    let pts: Vec<Vec2> = v.iter().flat_map(|c| c.flatten(arc * 0.05)).collect();
    if closed && signed_area(&pts) < 0.0 {
        v = turned(v);
    }
    let mut verts: Vec<PVertex> = vec![];
    for c in &v {
        let len = c.length();
        if len < 1e-9 {
            continue;
        }
        let n = (len / arc).round().max(1.0);
        if n > 10_000.0 {
            return None;
        }
        verts.extend((0..n as usize).map(|i| PVertex { p: c.point(c.at_length(len * i as f64 / n)), bulge: 0.5 }));
    }
    if !closed {
        verts.push(v.last()?.end().into());
    }
    (verts.len() > 1).then_some(Kind::Polyline(Polyline { verts, closed, width: 0.0 }))
}

/// BREAKLINE: a line with a zigzag of the height `size` in its middle.
pub fn break_line(a: Vec2, b: Vec2, size: f64, beyond: f64) -> Kind {
    let (u, m) = ((b - a).unit(), a.mid(b));
    let n = u.perp() * (size / 2.0);
    let s = size / 4.0;
    Kind::Polyline(Polyline::new([a - u * beyond, m - u * s, m - u * (s / 2.0) + n, m + u * (s / 2.0) - n, m + u * s, b + u * beyond], false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poly(p: &[(f64, f64)], closed: bool) -> Kind {
        Kind::Polyline(Polyline::new(p.iter().map(|p| vec2(p.0, p.1)), closed))
    }

    #[test]
    fn lengths() {
        let l = Kind::Line { a: vec2(0., 0.), b: vec2(10., 0.) };
        assert_eq!(with_length(&l, vec2(9., 0.), 25.), Some(Kind::Line { a: vec2(0., 0.), b: vec2(25., 0.) }));
        assert_eq!(with_length(&l, vec2(1., 0.), 4.), Some(Kind::Line { a: vec2(6., 0.), b: vec2(10., 0.) }));
        // 10 up and 10 to the right: 12 leave 2 of the second leg.
        let p = poly(&[(0., 0.), (0., 10.), (10., 10.)], false);
        assert_eq!(with_length(&p, vec2(9., 10.), 12.), Some(poly(&[(0., 0.), (0., 10.), (2., 10.)], false)));
        assert_eq!(with_length(&p, vec2(9., 10.), 10.), Some(poly(&[(0., 0.), (0., 10.)], false)));
        assert_eq!(with_length(&p, vec2(0., 1.), 23.), Some(poly(&[(0., -3.), (0., 10.), (10., 10.)], false)));
        // A quarter of a circle becomes a half, whichever end is meant.
        let a = Kind::Arc { c: Vec2::ZERO, r: 2., start: 0., sweep: TAU / 4. };
        let Some(Kind::Arc { start, sweep, .. }) = with_length(&a, vec2(2., 0.), TAU) else { panic!() };
        assert!((start - TAU * 0.75).abs() < 1e-9 && (sweep - TAU / 2.).abs() < 1e-9);
        assert_eq!(with_length(&a, vec2(2., 0.), 13.), None);
        assert_eq!(with_length(&poly(&[(0., 0.), (1., 0.), (1., 1.)], true), Vec2::ZERO, 2.), None);
    }

    #[test]
    fn turning_round_keeps_the_shape() {
        let mut p = Polyline::new([vec2(0., 0.), vec2(4., 0.), vec2(4., 3.)], true);
        p.verts[1].bulge = 1.0;
        for closed in [true, false] {
            p.closed = closed;
            let k = Kind::Polyline(p.clone());
            let r = reversed(&k).unwrap();
            assert!((length(&k) - length(&r)).abs() < 1e-9 && k.bbox() == r.bbox());
            let Kind::Polyline(q) = &r else { panic!() };
            // The arc now goes from (4,3) to (4,0), the other way round.
            assert_eq!(q.verts[0], PVertex { p: vec2(4., 3.), bulge: -1.0 });
            assert_eq!(reversed(&r), Some(k));
        }
    }

    #[test]
    fn clouds_and_blends() {
        // 40 by 20 with arcs of 10: 4 + 2 + 4 + 2, all outside the rectangle, whichever way it runs.
        for p in [[(0., 0.), (40., 0.), (40., 20.), (0., 20.)], [(0., 0.), (0., 20.), (40., 20.), (40., 0.)]] {
            let Some(c @ Kind::Polyline(_)) = cloud(&poly(&p, true), 10.) else { panic!() };
            let Kind::Polyline(l) = &c else { panic!() };
            assert_eq!(l.verts.len(), 12);
            // An arc over a chord of 10 with a bulge of 1/2 is 2.5 high.
            assert!((c.bbox().min.x + 2.5).abs() < 1e-9 && (c.bbox().max.y - 22.5).abs() < 1e-9, "{:?}", c.bbox());
        }
        let l = |a: (f64, f64), b: (f64, f64)| Kind::Line { a: vec2(a.0, a.1), b: vec2(b.0, b.1) };
        let Some(Kind::Spline(s)) = blend(&l((0., 0.), (10., 0.)), vec2(9., 0.), &l((40., 30.), (40., 0.)), vec2(40., 1.)) else { panic!() };
        assert_eq!((s.ctrl[0], s.ctrl[1], s.ctrl[3]), (vec2(10., 0.), vec2(20., 0.), vec2(40., 0.)));
        assert_eq!(s.ctrl[2], vec2(40., -10.));
    }
}
