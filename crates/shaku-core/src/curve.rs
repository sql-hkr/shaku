//! One representation for every curve, so that intersection, splitting and
//! projection are written once. The parameter always runs over `[0, 1]`.
use crate::entity::Spline;
use crate::geom::*;
use std::f64::consts::TAU;

#[derive(Clone, Debug)]
pub enum Curve {
    Line { a: Vec2, b: Vec2 },
    /// `sweep` is signed: positive is counter-clockwise.
    Arc { c: Vec2, r: f64, start: f64, sweep: f64 },
    /// `u`, `v`: the semi-axis vectors; point = c + u·cos t + v·sin t.
    Ellipse { c: Vec2, u: Vec2, v: Vec2, start: f64, sweep: f64 },
    Spline(Spline),
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f64,
    pub u: f64,
    pub p: Vec2,
}

impl Curve {
    pub fn point(&self, t: f64) -> Vec2 {
        match self {
            Curve::Line { a, b } => a.lerp(*b, t),
            Curve::Arc { c, r, start, sweep } => *c + Vec2::polar(start + sweep * t, *r),
            Curve::Ellipse { c, u, v, start, sweep } => {
                let (s, k) = (start + sweep * t).sin_cos();
                *c + *u * k + *v * s
            }
            Curve::Spline(s) => s.point(t),
        }
    }

    pub fn deriv(&self, t: f64) -> Vec2 {
        match self {
            Curve::Line { a, b } => *b - *a,
            Curve::Arc { r, start, sweep, .. } => Vec2::polar(start + sweep * t, *r).perp() * *sweep,
            Curve::Ellipse { u, v, start, sweep, .. } => {
                let (s, k) = (start + sweep * t).sin_cos();
                (*v * k - *u * s) * *sweep
            }
            Curve::Spline(_) => {
                let h = 1e-6;
                let (a, b) = ((t - h).max(0.0), (t + h).min(1.0));
                (self.point(b) - self.point(a)) / (b - a)
            }
        }
    }

    pub fn start(&self) -> Vec2 {
        self.point(0.0)
    }
    pub fn end(&self) -> Vec2 {
        self.point(1.0)
    }

    pub fn is_closed(&self) -> bool {
        match self {
            Curve::Line { .. } => false,
            Curve::Arc { sweep, .. } | Curve::Ellipse { sweep, .. } => sweep.abs() >= TAU - 1e-9,
            Curve::Spline(_) => self.start().near(self.end(), 1e-9),
        }
    }

    /// Points with a chord error of at most `tol`, both ends included.
    pub fn flatten(&self, tol: f64) -> Vec<Vec2> {
        let n = match self {
            Curve::Line { .. } => 1,
            Curve::Arc { r, sweep, .. } => arc_segments(*r, *sweep, tol),
            Curve::Ellipse { u, v, sweep, .. } => arc_segments(u.len().max(v.len()), *sweep, tol),
            Curve::Spline(s) => return s.flatten(tol),
        };
        (0..=n).map(|i| self.point(i as f64 / n as f64)).collect()
    }

    pub fn reversed(&self) -> Curve {
        match self {
            Curve::Line { a, b } => Curve::Line { a: *b, b: *a },
            Curve::Arc { c, r, start, sweep } => {
                Curve::Arc { c: *c, r: *r, start: start + sweep, sweep: -sweep }
            }
            Curve::Ellipse { c, u, v, start, sweep } => {
                Curve::Ellipse { c: *c, u: *u, v: *v, start: start + sweep, sweep: -sweep }
            }
            Curve::Spline(s) => Curve::Spline(s.reversed()),
        }
    }

    /// The part between two parameters (`t0 < t1`).
    pub fn sub(&self, t0: f64, t1: f64) -> Curve {
        match self {
            Curve::Line { .. } => Curve::Line { a: self.point(t0), b: self.point(t1) },
            Curve::Arc { c, r, start, sweep } => {
                Curve::Arc { c: *c, r: *r, start: start + sweep * t0, sweep: sweep * (t1 - t0) }
            }
            Curve::Ellipse { c, u, v, start, sweep } => Curve::Ellipse {
                c: *c,
                u: *u,
                v: *v,
                start: start + sweep * t0,
                sweep: sweep * (t1 - t0),
            },
            Curve::Spline(s) => Curve::Spline(s.sub(t0, t1)),
        }
    }

    pub fn bbox(&self) -> BBox {
        match self {
            Curve::Line { a, b } => BBox::new(*a, *b),
            Curve::Arc { c, r, start, sweep } => {
                let mut b = BBox::of([self.start(), self.end()]);
                let (lo, hi) = if *sweep >= 0.0 { (*start, start + sweep) } else { (start + sweep, *start) };
                let q = std::f64::consts::FRAC_PI_2;
                let mut k = (lo / q).ceil();
                while k * q <= hi {
                    b.add(*c + Vec2::polar(k * q, *r));
                    k += 1.0;
                }
                b
            }
            Curve::Ellipse { c, u, v, start, sweep } => {
                let mut b = BBox::of([self.start(), self.end()]);
                for e in [v.x.atan2(u.x), v.y.atan2(u.y)] {
                    for a in [e, e + std::f64::consts::PI] {
                        if on_sweep(a, *start, *sweep, 0.0).is_some() {
                            let (s, k) = a.sin_cos();
                            b.add(*c + *u * k + *v * s);
                        }
                    }
                }
                b
            }
            Curve::Spline(s) => BBox::of(s.flatten(s.size() * 1e-4)),
        }
    }

    /// Closest parameter and point.
    pub fn project(&self, p: Vec2) -> (f64, Vec2) {
        match self {
            Curve::Line { a, b } => {
                let d = *b - *a;
                let t = if d.len2() < 1e-300 { 0.0 } else { ((p - *a).dot(d) / d.len2()).clamp(0.0, 1.0) };
                (t, self.point(t))
            }
            Curve::Arc { c, start, sweep, .. } => match on_sweep((p - *c).angle(), *start, *sweep, 0.0) {
                Some(t) => (t, self.point(t)),
                None if p.dist(self.start()) <= p.dist(self.end()) => (0.0, self.start()),
                None => (1.0, self.end()),
            },
            _ => {
                let n = self.samples();
                let f = |t: f64| self.point(t).dist(p);
                let best = (0..=n).map(|i| i as f64 / n as f64).min_by(|a, b| f(*a).total_cmp(&f(*b))).unwrap_or(0.0);
                // Golden-section search around the best sample.
                let h = 1.0 / n as f64;
                let (mut lo, mut hi) = ((best - h).max(0.0), (best + h).min(1.0));
                let g = 0.618_033_988_749_894_9;
                for _ in 0..60 {
                    let (m1, m2) = (hi - (hi - lo) * g, lo + (hi - lo) * g);
                    if f(m1) < f(m2) { hi = m2 } else { lo = m1 }
                }
                let t = (lo + hi) / 2.0;
                (t, self.point(t))
            }
        }
    }

    fn samples(&self) -> usize {
        match self {
            Curve::Spline(s) => (s.ctrl.len() * 12).clamp(32, 4000),
            Curve::Ellipse { .. } => 96,
            _ => 32,
        }
    }

    pub fn length(&self) -> f64 {
        match self {
            Curve::Line { a, b } => a.dist(*b),
            Curve::Arc { r, sweep, .. } => r * sweep.abs(),
            _ => {
                // Simpson's rule on |C'(t)|.
                let n = self.samples() * 4;
                let h = 1.0 / n as f64;
                let s: f64 = (0..=n)
                    .map(|i| {
                        let w = if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 };
                        w * self.deriv(i as f64 * h).len()
                    })
                    .sum();
                s * h / 3.0
            }
        }
    }

    /// Parameter of the point at this distance along the curve from its start.
    pub fn at_length(&self, d: f64) -> f64 {
        let all = self.length();
        if let Curve::Line { .. } | Curve::Arc { .. } = self {
            return if all > 0.0 { (d / all).clamp(0.0, 1.0) } else { 0.0 };
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            let t = (lo + hi) / 2.0;
            if self.sub(0.0, t).length() < d { lo = t } else { hi = t }
        }
        hi
    }

    /// Unbounded version used by EXTEND and FILLET: lines grow far past both
    /// ends, arcs become full circles.
    pub fn extended(&self, reach: f64) -> Curve {
        match self {
            Curve::Line { a, b } => {
                let d = (*b - *a).unit() * reach;
                Curve::Line { a: *a - d, b: *b + d }
            }
            Curve::Arc { c, r, start, sweep } => {
                Curve::Arc { c: *c, r: *r, start: *start, sweep: TAU.copysign(*sweep) }
            }
            Curve::Ellipse { c, u, v, start, sweep } => {
                Curve::Ellipse { c: *c, u: *u, v: *v, start: *start, sweep: TAU.copysign(*sweep) }
            }
            Curve::Spline(s) => Curve::Spline(s.clone()),
        }
    }

    /// Where the two curves meet when extended past their ends. Lines are solved
    /// from their own end points, so long extensions cost no precision.
    pub fn meet(&self, o: &Curve, reach: f64) -> Vec<Vec2> {
        if let (Curve::Line { a, b }, Curve::Line { a: c, b: d }) = (self, o) {
            let (u, v) = (*b - *a, *d - *c);
            let den = u.cross(v);
            if den.abs() <= 1e-12 * u.len() * v.len() {
                return vec![];
            }
            return vec![*a + u * ((*c - *a).cross(v) / den)];
        }
        self.extended(reach).intersect(&o.extended(reach)).iter().map(|h| h.p).collect()
    }

    pub fn intersect(&self, o: &Curve) -> Vec<Hit> {
        use Curve::*;
        let mut out: Vec<Hit> = match (self, o) {
            (Line { a, b }, Line { a: c, b: d }) => {
                let (u, v) = (*b - *a, *d - *c);
                let den = u.cross(v);
                if den.abs() <= 1e-12 * u.len() * v.len() {
                    return vec![];
                }
                let w = *c - *a;
                let (t, s) = (w.cross(v) / den, w.cross(u) / den);
                let (tt, ts) = (tol_t(u.len()), tol_t(v.len()));
                if t < -tt || t > 1.0 + tt || s < -ts || s > 1.0 + ts {
                    return vec![];
                }
                vec![Hit { t: t.clamp(0.0, 1.0), u: s.clamp(0.0, 1.0), p: a.lerp(*b, t) }]
            }
            (Line { a, b }, Arc { c, r, start, sweep }) => {
                let d = *b - *a;
                let l = d.len();
                if l < 1e-300 {
                    return vec![];
                }
                let e = d / l;
                let m = (*c - *a).dot(e);
                let h = (*c - *a).cross(e).abs();
                let tol = 1e-9 * (1.0 + r.abs());
                if h > r + tol {
                    return vec![];
                }
                let k = (r * r - h * h).max(0.0).sqrt();
                let ts: &[f64] = if k <= tol.sqrt() * 1e-3 { &[m] } else { &[m - k, m + k] };
                ts.iter()
                    .filter_map(|&s| {
                        if s < -1e-7 || s > l + 1e-7 {
                            return None;
                        }
                        let p = *a + e * s;
                        let u = on_sweep((p - *c).angle(), *start, *sweep, 1e-7 / r.max(1e-9))?;
                        Some(Hit { t: (s / l).clamp(0.0, 1.0), u, p })
                    })
                    .collect()
            }
            (Arc { .. }, Line { .. }) => {
                o.intersect(self).into_iter().map(|h| Hit { t: h.u, u: h.t, p: h.p }).collect()
            }
            (Arc { c, r, start, sweep }, Arc { c: c2, r: r2, start: s2, sweep: w2 }) => {
                let d = c.dist(*c2);
                let tol = 1e-9 * (1.0 + r + r2);
                if d < 1e-12 || d > r + r2 + tol || d < (r - r2).abs() - tol {
                    return vec![];
                }
                let x = (d * d + r * r - r2 * r2) / (2.0 * d);
                let h = (r * r - x * x).max(0.0).sqrt();
                let e = (*c2 - *c) / d;
                let m = *c + e * x;
                let ps = if h <= 1e-7 { vec![m] } else { vec![m + e.perp() * h, m - e.perp() * h] };
                ps.into_iter()
                    .filter_map(|p| {
                        let t = on_sweep((p - *c).angle(), *start, *sweep, 1e-7 / r.max(1e-9))?;
                        let u = on_sweep((p - *c2).angle(), *s2, *w2, 1e-7 / r2.max(1e-9))?;
                        Some(Hit { t, u, p })
                    })
                    .collect()
            }
            _ => self.intersect_numeric(o),
        };
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    }

    fn intersect_numeric(&self, o: &Curve) -> Vec<Hit> {
        if !self.bbox().grow(1e-9).intersects(&o.bbox()) {
            return vec![];
        }
        let sample = |c: &Curve| -> Vec<(f64, Vec2)> {
            let n = if matches!(c, Curve::Line { .. }) { 1 } else { c.samples() };
            (0..=n).map(|i| i as f64 / n as f64).map(|t| (t, c.point(t))).collect()
        };
        let (sa, sb) = (sample(self), sample(o));
        let mut out: Vec<Hit> = vec![];
        for w in sa.windows(2) {
            let bw = BBox::new(w[0].1, w[1].1).grow((w[1].1 - w[0].1).len() * 0.1 + 1e-9);
            for z in sb.windows(2) {
                if !bw.intersects(&BBox::new(z[0].1, z[1].1)) {
                    continue;
                }
                let (mut t, mut u) = ((w[0].0 + w[1].0) / 2.0, (z[0].0 + z[1].0) / 2.0);
                for _ in 0..30 {
                    let f = self.point(t) - o.point(u);
                    let (da, db) = (self.deriv(t), o.deriv(u));
                    let det = db.cross(da);
                    if det.abs() < 1e-14 {
                        break;
                    }
                    let (dt, du) = (f.cross(db) / det, f.cross(da) / det);
                    t = (t + dt).clamp(0.0, 1.0);
                    u = (u + du).clamp(0.0, 1.0);
                    if dt.abs() + du.abs() < 1e-14 {
                        break;
                    }
                }
                let p = self.point(t);
                if p.dist(o.point(u)) < 1e-6 && !out.iter().any(|h| h.p.near(p, 1e-6)) {
                    out.push(Hit { t, u, p });
                }
            }
        }
        out
    }

    pub fn transform(&self, m: &Transform) -> Curve {
        match self {
            Curve::Line { a, b } => Curve::Line { a: m.apply(*a), b: m.apply(*b) },
            Curve::Arc { c, r, start, sweep } if m.is_similarity() => {
                let d = m.dir(Vec2::polar(*start, 1.0));
                let s = if m.det() < 0.0 { -sweep } else { *sweep };
                Curve::Arc { c: m.apply(*c), r: r * m.scale_factor(), start: d.angle(), sweep: s }
            }
            Curve::Arc { c, r, start, sweep } => Curve::Ellipse {
                c: m.apply(*c),
                u: m.dir(vec2(*r, 0.0)),
                v: m.dir(vec2(0.0, *r)),
                start: *start,
                sweep: *sweep,
            },
            Curve::Ellipse { c, u, v, start, sweep } => {
                Curve::Ellipse { c: m.apply(*c), u: m.dir(*u), v: m.dir(*v), start: *start, sweep: *sweep }
            }
            Curve::Spline(s) => {
                Curve::Spline(Spline { ctrl: s.ctrl.iter().map(|p| m.apply(*p)).collect(), ..s.clone() })
            }
        }
    }
}

fn tol_t(len: f64) -> f64 {
    (1e-7 / len.max(1e-9)).min(0.01)
}

pub fn arc_segments(r: f64, sweep: f64, tol: f64) -> usize {
    let k = (1.0 - (tol / r.abs().max(1e-12)).min(0.5)).clamp(-1.0, 1.0);
    let step = (2.0 * k.acos()).max(1e-3);
    ((sweep.abs() / step).ceil() as usize).clamp(((sweep.abs() / 0.8).ceil() as usize).max(1), 2048)
}

/// Parameter of angle `a` on a sweep, or `None` when it is not on it.
pub fn on_sweep(a: f64, start: f64, sweep: f64, tol: f64) -> Option<f64> {
    if sweep == 0.0 {
        return None;
    }
    let d = if sweep > 0.0 { norm_angle(a - start) } else { norm_angle(start - a) };
    let w = sweep.abs();
    if d <= w {
        Some(d / w)
    } else if d <= w + tol {
        Some(1.0)
    } else if d >= TAU - tol {
        Some(0.0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> Curve {
        Curve::Line { a: vec2(x0, y0), b: vec2(x1, y1) }
    }
    fn circle(x: f64, y: f64, r: f64) -> Curve {
        Curve::Arc { c: vec2(x, y), r, start: 0.0, sweep: TAU }
    }

    #[test]
    fn analytic_hits() {
        assert_eq!(line(0., 0., 10., 0.).intersect(&line(5., -5., 5., 5.)).len(), 1);
        assert_eq!(line(0., 0., 10., 0.).intersect(&line(11., -5., 11., 5.)).len(), 0);
        assert_eq!(line(-10., 0., 10., 0.).intersect(&circle(0., 0., 5.)).len(), 2);
        assert_eq!(circle(0., 0., 5.).intersect(&circle(6., 0., 5.)).len(), 2);
        assert_eq!(line(-10., 5., 10., 5.).intersect(&circle(0., 0., 5.)).len(), 1);
    }

    #[test]
    fn numeric_hits_are_refined() {
        let e = Curve::Ellipse { c: Vec2::ZERO, u: vec2(10., 0.), v: vec2(0., 5.), start: 0.0, sweep: TAU };
        let h = e.intersect(&line(-20., 0., 20., 0.));
        assert_eq!(h.len(), 2);
        assert!(h.iter().all(|h| (h.p.x.abs() - 10.0).abs() < 1e-9));
        assert_eq!(e.intersect(&circle(0., 0., 7.)).len(), 4);
    }

    #[test]
    fn arc_bbox_and_split() {
        let a = Curve::Arc { c: Vec2::ZERO, r: 1.0, start: 0.0, sweep: PI };
        let b = a.bbox();
        assert!((b.max.y - 1.0).abs() < 1e-12 && b.min.y.abs() < 1e-12);
        assert!(a.sub(0.5, 1.0).start().near(vec2(0.0, 1.0), 1e-12));
        assert!((a.length() - PI).abs() < 1e-12);
    }
}
