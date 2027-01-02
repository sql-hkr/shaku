//! Editing operations on shapes. Pure functions: shapes in, shapes out.
use crate::curve::{Curve, on_sweep};
use crate::document::Document;
use crate::entity::*;
use crate::geom::*;
use std::f64::consts::{PI, TAU};

/// Shapes that consist of curves joined end to end.
fn path(k: &Kind) -> Option<(Vec<Curve>, bool)> {
    match k {
        Kind::Line { .. }
        | Kind::Ray { .. }
        | Kind::Circle { .. }
        | Kind::Arc { .. }
        | Kind::Ellipse { .. }
        | Kind::Polyline(_)
        | Kind::Spline(_) => {
            let c = k.curves();
            (!c.is_empty()).then(|| (c, k.is_closed()))
        }
        _ => None,
    }
}

/// Rebuild a shape from consecutive curves.
fn from_path(curves: Vec<Curve>, closed: bool, like: &Kind) -> Option<Kind> {
    let curves: Vec<Curve> = curves.into_iter().filter(|c| c.length() > 1e-7).collect();
    if curves.is_empty() {
        return None;
    }
    if curves.len() == 1 && !matches!(like, Kind::Polyline(_)) {
        return Some(match (curves.into_iter().next()?, like) {
            // The rest of a line without end has one end, or two.
            (Curve::Line { a, b }, Kind::Ray { d, both, p }) if a.dist(b) > REACH / 2.0 => {
                let far = |q: Vec2| q.dist(*p) > REACH / 2.0;
                match (far(a), far(b)) {
                    (true, true) if *both => Kind::Ray { p: a.mid(b), d: *d, both: true },
                    (true, _) => Kind::Ray { p: b, d: -*d, both: false },
                    _ => Kind::Ray { p: a, d: *d, both: false },
                }
            }
            (c, _) => c.into(),
        });
    }
    let width = if let Kind::Polyline(p) = like { p.width } else { 0.0 };
    let mut verts: Vec<PVertex> = curves.iter().map(curve_vertex).collect::<Option<_>>()?;
    if !closed {
        verts.push(curves.last()?.end().into());
    }
    Some(Kind::Polyline(Polyline { verts, closed, width }))
}

/// Path position: segment index + parameter.
fn locate(curves: &[Curve], p: Vec2) -> f64 {
    let mut best = (f64::MAX, 0.0);
    for (i, c) in curves.iter().enumerate() {
        let (t, q) = c.project(p);
        if q.dist(p) < best.0 {
            best = (q.dist(p), i as f64 + t);
        }
    }
    best.1
}

/// Part of a path between two positions; wraps around when `closed` and `b <= a`.
fn slice(curves: &[Curve], a: f64, b: f64, closed: bool) -> Vec<Curve> {
    let n = curves.len();
    let b = if closed && b <= a + 1e-12 { b + n as f64 } else { b };
    let mut out = vec![];
    let mut i = a.floor() as usize;
    while (i as f64) < b {
        let (t0, t1) = ((a - i as f64).max(0.0), (b - i as f64).min(1.0));
        if t1 > t0 + 1e-12 {
            let c = &curves[i % n];
            out.push(if t0 == 0.0 && t1 == 1.0 { c.clone() } else { c.sub(t0, t1) });
        }
        i += 1;
    }
    out
}

fn crossings(curves: &[Curve], with: &[Curve]) -> Vec<f64> {
    let mut v = vec![];
    for (i, c) in curves.iter().enumerate() {
        let b = c.bbox().grow(1e-6);
        for w in with.iter().filter(|w| w.bbox().intersects(&b)) {
            v.extend(c.intersect(w).iter().map(|h| i as f64 + h.t));
        }
    }
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    v
}

/// Remove the piece at `pick`, up to the nearest cutters. `None`: nothing cuts it.
pub fn trim(k: &Kind, pick: Vec2, cutters: &[Curve]) -> Option<Vec<Kind>> {
    let (curves, closed) = path(k)?;
    let n = curves.len() as f64;
    let mut xs = crossings(&curves, cutters);
    let u = locate(&curves, pick);
    if closed {
        if xs.len() > 1 && xs[xs.len() - 1] > n - 1e-9 && xs[0] < 1e-9 {
            xs.pop();
        }
        if xs.len() < 2 {
            return None;
        }
        let hi = xs.iter().copied().find(|x| *x > u).unwrap_or(xs[0]);
        let lo = xs.iter().copied().rev().find(|x| *x <= u).unwrap_or(xs[xs.len() - 1]);
        return Some(from_path(slice(&curves, hi % n, lo, true), false, k).into_iter().collect());
    }
    xs.retain(|x| *x > 1e-9 && *x < n - 1e-9);
    if xs.is_empty() {
        return None;
    }
    let lo = xs.iter().copied().rev().find(|x| *x <= u);
    let hi = xs.iter().copied().find(|x| *x > u);
    let mut out = vec![];
    if let Some(lo) = lo {
        out.extend(from_path(slice(&curves, 0.0, lo, false), false, k));
    }
    if let Some(hi) = hi {
        out.extend(from_path(slice(&curves, hi, n, false), false, k));
    }
    Some(out)
}

/// The parts whose middle passes. `None`: nothing goes, or it cannot be cut.
pub fn keep_parts(k: &Kind, cutters: &[Curve], keep: impl Fn(Vec2) -> bool) -> Option<Vec<Kind>> {
    let (curves, closed) = path(k)?;
    let n = curves.len() as f64;
    let at = |x: f64| {
        let i = (x as usize).min(curves.len() - 1);
        curves[i].point(x - i as f64)
    };
    let mut xs = crossings(&curves, cutters);
    xs.retain(|x| *x > 1e-9 && *x < n - 1e-9);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    xs.insert(0, 0.0);
    xs.push(n);
    // Neighbours that both stay are one part.
    let mut runs: Vec<(f64, f64)> = vec![];
    for w in xs.windows(2).filter(|w| keep(at((w[0] + w[1]) / 2.0))) {
        match runs.last_mut() {
            Some(r) if r.1 == w[0] => r.1 = w[1],
            _ => runs.push((w[0], w[1])),
        }
    }
    if runs == [(0.0, n)] {
        return None;
    }
    if closed && runs.len() > 1 && runs[0].0 == 0.0 && runs[runs.len() - 1].1 == n {
        let (_, end) = runs.remove(0);
        let last = runs.pop()?;
        let mut c = slice(&curves, last.0, n, false);
        c.extend(slice(&curves, 0.0, end, false));
        // One round that starts in the middle of the part is one again.
        let c = match (&c[..], &curves[..]) {
            ([_, _], [Curve::Arc { .. } | Curve::Ellipse { .. }]) => slice(&curves, last.0, end, true),
            _ => c,
        };
        return Some(from_path(c, false, k).into_iter().chain(runs.into_iter().filter_map(|r| from_path(slice(&curves, r.0, r.1, false), false, k))).collect());
    }
    Some(runs.into_iter().filter_map(|r| from_path(slice(&curves, r.0, r.1, false), false, k)).collect())
}

/// Lengthen the end nearest to `pick` to the first boundary.
pub fn extend(k: &Kind, pick: Vec2, bounds: &[Curve]) -> Option<Kind> {
    let (mut curves, closed) = path(k)?;
    if closed {
        return None;
    }
    let u = locate(&curves, pick);
    let at_start = u < curves.len() as f64 / 2.0;
    let i = if at_start { 0 } else { curves.len() - 1 };
    // Work on the segment oriented so that its end is the one that moves.
    let seg = if at_start { curves[i].reversed() } else { curves[i].clone() };
    let new = match &seg {
        Curve::Line { a, b } => {
            let reach = bounds.iter().fold(BBox::new(*a, *b), |x, c| x.union(&c.bbox())).size().len() * 2.0 + 1.0;
            let ray = Curve::Line { a: *b, b: *b + (*b - *a).unit() * reach };
            let hit = bounds
                .iter()
                .flat_map(|c| ray.intersect(c))
                .filter(|h| h.p.dist(*b) > 1e-7)
                .min_by(|x, y| x.t.total_cmp(&y.t))?;
            Curve::Line { a: *a, b: hit.p }
        }
        Curve::Arc { c, r, start, sweep } => {
            let rest = Curve::Arc {
                c: *c,
                r: *r,
                start: start + sweep,
                sweep: (2.0 * PI - sweep.abs()).copysign(*sweep),
            };
            let hit = bounds
                .iter()
                .flat_map(|b| rest.intersect(b))
                .filter(|h| h.t * rest.length() > 1e-7)
                .min_by(|x, y| x.t.total_cmp(&y.t))?;
            let more = hit.t * (2.0 * PI - sweep.abs());
            Curve::Arc { c: *c, r: *r, start: *start, sweep: sweep + more.copysign(*sweep) }
        }
        _ => return None,
    };
    curves[i] = if at_start { new.reversed() } else { new };
    from_path(curves, false, k)
}

/// Remove everything between two points, or split when they coincide.
pub fn break_at(k: &Kind, p: Vec2, q: Vec2) -> Option<Vec<Kind>> {
    let (curves, closed) = path(k)?;
    let (mut a, mut b) = (locate(&curves, p), locate(&curves, q));
    let n = curves.len() as f64;
    if closed {
        // Counter-clockwise from the first to the second point is removed.
        return ((a - b).abs() > 1e-9)
            .then(|| from_path(slice(&curves, b % n, a, true), false, k).into_iter().collect());
    }
    if a > b {
        (a, b) = (b, a);
    }
    let parts = [slice(&curves, 0.0, a, false), slice(&curves, b, n, false)];
    Some(parts.into_iter().filter_map(|c| from_path(c, false, k)).collect())
}

// ---- offset -------------------------------------------------------------

/// Signed offset (positive = left of the direction of travel).
fn offset_curve(c: &Curve, d: f64) -> Option<Curve> {
    match c {
        Curve::Line { a, b } => {
            let n = (*b - *a).unit().perp() * d;
            Some(Curve::Line { a: *a + n, b: *b + n })
        }
        Curve::Arc { c, r, start, sweep } => {
            let r = r - d * sweep.signum();
            (r > 1e-9).then_some(Curve::Arc { c: *c, r, start: *start, sweep: *sweep })
        }
        _ => None,
    }
}

/// Is `p` left of the path?
fn is_left(curves: &[Curve], p: Vec2) -> bool {
    // At corners two segments are equally near: trust the one whose line is farther.
    let mut best = (f64::MAX, 0.0f64);
    for c in curves {
        let (t, q) = c.project(p);
        let d = q.dist(p);
        let s = c.deriv(t).unit().cross(p - q);
        if d < best.0 - 1e-9 || (d < best.0 + 1e-9 && s.abs() > best.1.abs()) {
            best = (d.min(best.0), s);
        }
    }
    best.1 > 0.0
}

/// Parallel copy at distance `d` on the side of `side`.
pub fn offset(k: &Kind, d: f64, side: Vec2) -> Option<Kind> {
    let (curves, closed) = path(k)?;
    let s = if is_left(&curves, side) { d } else { -d };
    match k {
        Kind::Ray { p, d: dir, both } => Some(Kind::Ray { p: *p + dir.perp() * s, d: *dir, both: *both }),
        Kind::Line { .. } | Kind::Circle { .. } | Kind::Arc { .. } => Some(offset_curve(&curves[0], s)?.into()),
        Kind::Polyline(pl) => {
            let v = offset_path(&curves, s, closed)?;
            let mut out = from_path(v, closed, k)?;
            if let Kind::Polyline(o) = &mut out {
                o.width = pl.width;
            }
            Some(out)
        }
        Kind::Ellipse { .. } | Kind::Spline(_) => {
            // Not an ellipse / spline any more: fit one through offset points.
            let c = &curves[0];
            let n = 64;
            let m = if closed { n } else { n + 1 };
            let pts: Vec<Vec2> = (0..m)
                .map(|i| {
                    let t = i as f64 / n as f64;
                    c.point(t) + c.deriv(t).unit().perp() * s
                })
                .collect();
            Spline::through(&pts, closed).map(Kind::Spline)
        }
        _ => None,
    }
}

fn offset_path(src: &[Curve], d: f64, closed: bool) -> Option<Vec<Curve>> {
    let mut segs: Vec<Curve> = src.iter().filter(|c| c.length() > 1e-9).filter_map(|c| offset_curve(c, d)).collect();
    // Segments that flip direction have vanished: drop the worst one and retry.
    for _ in 0..=src.len() {
        let n = segs.len();
        if n == 0 || (closed && n < 2) {
            return None;
        }
        let joint = |a: &Curve, b: &Curve| -> (Vec2, Vec2) {
            let (e, s) = (a.end(), b.start());
            if e.near(s, 1e-7) {
                return (e, e);
            }
            let m = e.mid(s);
            let reach = (e.dist(s) + a.length() + b.length() + d.abs()) * 100.0;
            a.meet(b, reach)
                .into_iter()
                .min_by(|x, y| x.dist(m).total_cmp(&y.dist(m)))
                .map_or((e, s), |p| (p, p))
        };
        let mut starts: Vec<Vec2> = segs.iter().map(|c| c.start()).collect();
        let mut ends: Vec<Vec2> = segs.iter().map(|c| c.end()).collect();
        for i in 0..if closed { n } else { n - 1 } {
            let j = (i + 1) % n;
            let (e, s) = joint(&segs[i], &segs[j]);
            ends[i] = e;
            starts[j] = s;
        }
        let mut out = vec![];
        let mut worst: Option<(f64, usize)> = None;
        for i in 0..n {
            match &segs[i] {
                Curve::Line { a, b } => {
                    let along = (ends[i] - starts[i]).dot((*b - *a).unit());
                    if along < -1e-9 && worst.is_none_or(|w| along < w.0) {
                        worst = Some((along, i));
                    }
                    out.push(Curve::Line { a: starts[i], b: ends[i] });
                }
                Curve::Arc { c, r, sweep, .. } => {
                    let (s, e) = ((starts[i] - *c).angle(), (ends[i] - *c).angle());
                    let w = if *sweep > 0.0 { norm_angle(e - s) } else { -norm_angle(s - e) };
                    if w.abs() > sweep.abs() + PI {
                        let bad = -r * (2.0 * PI - w.abs());
                        if worst.is_none_or(|w| bad < w.0) {
                            worst = Some((bad, i));
                        }
                    }
                    out.push(Curve::Arc { c: *c, r: *r, start: s, sweep: w });
                }
                _ => return None,
            }
            // Unjoinable corners are bridged with a straight piece.
            let j = (i + 1) % n;
            if (closed || i + 1 < n) && !ends[i].near(starts[j], 1e-7) {
                out.push(Curve::Line { a: ends[i], b: starts[j] });
            }
        }
        match worst {
            Some((_, i)) => {
                segs.remove(i);
            }
            None => return Some(out),
        }
    }
    None
}

// ---- fillet and chamfer ---------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerError {
    /// Only lines, arcs and circles, or two neighbouring polyline segments.
    Unsupported,
    Parallel,
    TooLarge,
}

/// Cut or lengthen `c` so that it ends at `t`, keeping the side with `pick`.
fn cut_to(k: &Kind, t: Vec2, pick: Vec2) -> Option<Kind> {
    match k {
        Kind::Line { a, b } => {
            let d = *b - *a;
            let s = |p: Vec2| (p - *a).dot(d);
            Some(if s(pick) < s(t) { Kind::Line { a: *a, b: t } } else { Kind::Line { a: t, b: *b } })
        }
        Kind::Arc { c, r, start, sweep } => {
            let ang = |p: Vec2| norm_angle((p - *c).angle() - start);
            let (x, pk) = (ang(t), ang(pick));
            let (s, w) = if x <= *sweep {
                if pk < x { (*start, x) } else { (start + x, sweep - x) }
            } else if x - sweep < 2.0 * PI - x {
                (*start, x)
            } else {
                (start + x - 2.0 * PI, sweep + 2.0 * PI - x)
            };
            (w > 1e-9).then(|| Curve::Arc { c: *c, r: *r, start: s, sweep: w }.into())
        }
        Kind::Circle { .. } => Some(k.clone()),
        _ => None,
    }
}

/// Shapes replacing the two inputs, plus the new corner piece.
pub struct Corner {
    pub first: Kind,
    pub second: Kind,
    pub joint: Option<Kind>,
}

fn simple(k: &Kind) -> Result<Curve, CornerError> {
    match k {
        Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. } => Ok(k.curves().remove(0)),
        _ => Err(CornerError::Unsupported),
    }
}

/// Closest point on the line or circle carrying the curve.
fn foot(c: &Curve, p: Vec2) -> Vec2 {
    match c {
        Curve::Line { a, b } => *a + (*b - *a) * ((p - *a).dot(*b - *a) / (*b - *a).len2()),
        Curve::Arc { c, r, .. } => *c + (p - *c).unit() * *r,
        c => c.project(p).1,
    }
}

pub fn fillet(k1: &Kind, p1: Vec2, k2: &Kind, p2: Vec2, r: f64) -> Result<Corner, CornerError> {
    let (c1, c2) = (simple(k1)?, simple(k2)?);
    let reach = (c1.bbox().union(&c2.bbox()).size().len() + r) * 1000.0;
    if let (Curve::Line { a, b }, Curve::Line { a: c, b: d }) = (&c1, &c2)
        && (*b - *a).unit().cross((*d - *c).unit()).abs() < 1e-9 {
            return Err(CornerError::Parallel);
        }
    let nearest = |ps: Vec<(Vec2, Vec2, Vec2)>| {
        ps.into_iter().min_by(|x, y| (x.1.dist(p1) + x.2.dist(p2)).total_cmp(&(y.1.dist(p1) + y.2.dist(p2))))
    };
    let (center, t1, t2) = if r <= 1e-9 {
        nearest(c1.meet(&c2, reach).into_iter().map(|p| (p, p, p)).collect()).ok_or(CornerError::TooLarge)?
    } else {
        let mut cand = vec![];
        for s1 in [r, -r] {
            for s2 in [r, -r] {
                if let (Some(o1), Some(o2)) = (offset_curve(&c1, s1), offset_curve(&c2, s2)) {
                    for p in o1.meet(&o2, reach) {
                        cand.push((p, foot(&c1, p), foot(&c2, p)));
                    }
                }
            }
        }
        nearest(cand).ok_or(CornerError::TooLarge)?
    };
    let first = cut_to(k1, t1, p1).ok_or(CornerError::TooLarge)?;
    let second = cut_to(k2, t2, p2).ok_or(CornerError::TooLarge)?;
    // Between two lines the tangent points must lie between the corner and the
    // far ends on the picked side.
    if let (Curve::Line { .. }, Curve::Line { .. }) = (&c1, &c2) {
        let x = c1.meet(&c2, reach)[0];
        for (c, t, pick) in [(&c1, t1, p1), (&c2, t2, p2)] {
            let u = foot(c, pick) - x;
            let u = if u.len() > 1e-9 { u.unit() } else { (c.point(0.5) - x).unit() };
            let far = (c.start() - x).dot(u).max((c.end() - x).dot(u));
            let along = (t - x).dot(u);
            if along < -1e-7 || along >= far - 1e-9 {
                return Err(CornerError::TooLarge);
            }
        }
    }
    let joint = (r > 1e-9).then(|| {
        let (s, e) = ((t1 - center).angle(), (t2 - center).angle());
        Curve::Arc { c: center, r, start: s, sweep: signed_angle(e - s) }.into()
    });
    Ok(Corner { first, second, joint })
}

pub fn chamfer(k1: &Kind, p1: Vec2, k2: &Kind, p2: Vec2, d1: f64, d2: f64) -> Result<Corner, CornerError> {
    let base = fillet(k1, p1, k2, p2, 0.0)?;
    let (Kind::Line { a, b }, Kind::Line { a: c, b: d }) = (&base.first, &base.second) else {
        return Err(CornerError::Unsupported);
    };
    // Shared corner of the two lines after joining them.
    let x = [*a, *b].into_iter().min_by(|p, q| (p.dist(*c).min(p.dist(*d))).total_cmp(&q.dist(*c).min(q.dist(*d)))).unwrap();
    let far = |p: Vec2, q: Vec2| if p.dist(x) > q.dist(x) { p } else { q };
    let (f1, f2) = (far(*a, *b), far(*c, *d));
    if f1.dist(x) < d1 || f2.dist(x) < d2 {
        return Err(CornerError::TooLarge);
    }
    let (t1, t2) = (x + (f1 - x).unit() * d1, x + (f2 - x).unit() * d2);
    Ok(Corner {
        first: Kind::Line { a: f1, b: t1 },
        second: Kind::Line { a: t2, b: f2 },
        joint: (!t1.near(t2, 1e-9)).then_some(Kind::Line { a: t1, b: t2 }),
    })
}

/// Round (`d2 == None`) or bevel the polyline corner between two picked segments.
pub fn polyline_corner(p: &Polyline, p1: Vec2, p2: Vec2, d1: f64, d2: Option<f64>) -> Result<Polyline, CornerError> {
    let segs = p.segments();
    let (i, j) = (locate(&segs, p1).floor() as usize, locate(&segs, p2).floor() as usize);
    let (i, j) = (i.min(segs.len() - 1), j.min(segs.len() - 1));
    let n = segs.len();
    let (i, j, swapped) = if j == i + 1 || (p.closed && i == n - 1 && j == 0) {
        (i, j, false)
    } else if i == j + 1 || (p.closed && j == n - 1 && i == 0) {
        (j, i, true)
    } else {
        return Err(CornerError::Unsupported);
    };
    let v = j;
    let (Curve::Line { a, b: x }, Curve::Line { b, .. }) = (&segs[i], &segs[j]) else {
        return Err(CornerError::Unsupported);
    };
    let (u, w) = ((*a - *x).unit(), (*b - *x).unit());
    let (la, lb, bulge) = match d2 {
        Some(d2) => (if swapped { d2 } else { d1 }, if swapped { d1 } else { d2 }, 0.0),
        None => {
            let half = u.dot(w).clamp(-1.0, 1.0).acos() / 2.0;
            if half.tan().abs() < 1e-9 || (half - PI / 2.0).abs() < 1e-9 {
                return Err(CornerError::Parallel);
            }
            let l = d1 / half.tan();
            let turn = PI - 2.0 * half;
            (l, l, (turn / 4.0).tan() * if u.cross(w) > 0.0 { -1.0 } else { 1.0 })
        }
    };
    if la > a.dist(*x) + 1e-9 || lb > b.dist(*x) + 1e-9 {
        return Err(CornerError::TooLarge);
    }
    let mut out = p.clone();
    out.verts[v] = PVertex { p: *x + w * lb, bulge: 0.0 };
    out.verts.insert(v, PVertex { p: *x + u * la, bulge });
    Ok(out)
}

// ---- other ----------------------------------------------------------------

/// Simpler shapes, or `None` when there is nothing to take apart.
pub fn explode(doc: &Document, e: &Entity) -> Option<Vec<Entity>> {
    let with = |kinds: Vec<Kind>| Some(kinds.into_iter().map(|kind| Entity { props: e.props.clone(), kind }).collect());
    match &e.kind {
        Kind::Polyline(p) => with(p.segments().into_iter().map(Kind::from).collect()),
        Kind::Dimension(d) => with(d.parts()),
        Kind::Insert(i) => {
            // One level only, so nested blocks survive.
            let b = doc.tables().blocks.get(&i.block)?;
            let m = i.transform(b.base);
            let texts = crate::document::attr_texts(b, i);
            Some(
                b.entities
                    .iter()
                    .map(|c| {
                        let mut props = c.props.clone();
                        crate::document::inherit(&mut props, &e.props);
                        Entity { props, kind: c.kind.transform(&m) }
                    })
                    .chain(texts.into_iter().map(|t| Entity { props: e.props.clone(), kind: Kind::Text(t) }))
                    .collect(),
            )
        }
        Kind::Hatch(h) if h.fill != HatchFill::Solid => {
            let tol = e.kind.bbox().size().len() * 1e-4;
            with(crate::hatch::pattern_lines(h, tol)?.into_iter().map(|(a, b)| Kind::Line { a, b }).collect())
        }
        Kind::Text(t) if t.content.lines().count() > 1 => {
            let down = Vec2::polar(t.rotation - PI / 2.0, t.em() * LINE_PITCH);
            let first = t.pos + Vec2::polar(t.rotation + PI / 2.0, t.first_baseline());
            with(
                t.content
                    .lines()
                    .enumerate()
                    .map(|(i, l)| {
                        let mut s = t.clone();
                        s.content = l.into();
                        s.valign = VAlign::Baseline;
                        s.pos = first + down * i as f64;
                        Kind::Text(s)
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Lines on one straight line become one line and arcs of one circle one arc or the circle, also over gaps.
/// Other lines, arcs and open polylines whose ends touch become polylines.
/// Returns the used input indices with each result.
pub fn join(kinds: &[Kind], tol: f64) -> Vec<(Vec<usize>, Kind)> {
    let mut out = vec![];
    // What touches comes first: a gap is bridged only where no corner hangs on the line.
    let mut plain: Vec<(Vec<usize>, Kind)> = vec![];
    for (used, chain) in chains(kinds, tol) {
        let first = Some(kinds[used[0]].clone()).filter(|k| matches!(k, Kind::Line { .. } | Kind::Arc { .. }));
        match first.and_then(|k| used[1..].iter().try_fold(k, |k, i| as_one(&k, &kinds[*i], tol, false))) {
            Some(k) => plain.push((used, k)),
            None if used.len() > 1 => {
                let closed = chain[0].start().near(chain[chain.len() - 1].end(), tol);
                out.extend(from_path(chain, closed, &Kind::Polyline(Polyline::default())).map(|k| (used, k)));
            }
            None => {}
        }
    }
    // Arcs over one another before those apart, which are reached counter-clockwise from the first.
    for gaps in [false, true] {
        let mut i = 0;
        while i < plain.len() {
            while let Some((j, k)) = (i + 1..plain.len()).find_map(|j| Some((j, as_one(&plain[i].1, &plain[j].1, tol, gaps)?))) {
                let more = plain.remove(j).0;
                plain[i].0.extend(more);
                plain[i].1 = k;
            }
            i += 1;
        }
    }
    out.extend(plain.into_iter().filter(|p| p.0.len() > 1));
    out
}

/// One line for two on a straight line, one arc or a circle for two arcs of a circle. Arcs apart only with `gaps`.
fn as_one(a: &Kind, b: &Kind, tol: f64, gaps: bool) -> Option<Kind> {
    // `tol` is for ends and grows with the view. Parallel lines next to each other must stay two.
    const SAME: f64 = 1e-6;
    match (a, b) {
        (Kind::Line { a: p, b: q }, Kind::Line { a: r, b: s }) => {
            let ((o, e), (m, n)) = if p.dist(*q) >= r.dist(*s) { ((*p, *q), (*r, *s)) } else { ((*r, *s), (*p, *q)) };
            let w = (e - o).unit();
            if o.near(e, SAME) || w.cross(m - o).abs() > SAME || w.cross(n - o).abs() > SAME {
                return None;
            }
            let w = if (*q - *p).dot(w) < 0.0 { -w } else { w };
            let ends = [*p, *q, *r, *s];
            let along = |x: &&Vec2, y: &&Vec2| (**x - o).dot(w).total_cmp(&(**y - o).dot(w));
            Some(Kind::Line { a: *ends.iter().min_by(along)?, b: *ends.iter().max_by(along)? })
        }
        (Kind::Arc { c, r, start, sweep }, Kind::Arc { c: c2, r: r2, start: s2, sweep: w2 }) => {
            if !c.near(*c2, SAME) || (r - r2).abs() > SAME {
                return None;
            }
            let tol = tol / r;
            // From the start of one arc to that of the other, on either side.
            let ahead = norm_angle(s2 - start + tol) - tol;
            let behind = norm_angle(start - s2 + tol) - tol;
            let (start, sweep) = if ahead <= sweep + tol {
                // Lying over both ends of the first, it closes the circle.
                (*start, sweep.max(ahead + w2))
            } else if behind <= w2 + tol {
                (*s2, w2.max(behind + sweep))
            } else if gaps {
                (*start, ahead + w2)
            } else {
                return None;
            };
            Some(if sweep >= TAU - tol { Kind::Circle { c: *c, r: *r } } else { Kind::Arc { c: *c, r: *r, start: norm_angle(start), sweep } })
        }
        _ => None,
    }
}

/// Curves of lines, arcs and open polylines in a row, each where the one before ends.
fn chains(kinds: &[Kind], tol: f64) -> Vec<(Vec<usize>, Vec<Curve>)> {
    let mut parts: Vec<(usize, Vec<Curve>)> = kinds
        .iter()
        .enumerate()
        .filter(|(_, k)| matches!(k, Kind::Line { .. } | Kind::Arc { .. } | Kind::Polyline(_)) && !k.is_closed())
        .map(|(i, k)| (i, k.curves()))
        .filter(|(_, c)| !c.is_empty())
        .collect();
    let rev = |c: &[Curve]| c.iter().rev().map(|x| x.reversed()).collect::<Vec<_>>();
    let mut out = vec![];
    while !parts.is_empty() {
        let (i, mut chain) = parts.remove(0);
        let mut used = vec![i];
        loop {
            let (s, e) = (chain[0].start(), chain[chain.len() - 1].end());
            if s.near(e, tol) && chain.len() > 1 {
                break;
            }
            let found = parts.iter().position(|(_, c)| {
                let (a, b) = (c[0].start(), c[c.len() - 1].end());
                [a, b].iter().any(|p| p.near(s, tol) || p.near(e, tol))
            });
            let Some(k) = found else { break };
            let (i, c) = parts.remove(k);
            used.push(i);
            let (a, b) = (c[0].start(), c[c.len() - 1].end());
            if a.near(e, tol) {
                chain.extend(c);
            } else if b.near(e, tol) {
                chain.extend(rev(&c));
            } else if b.near(s, tol) {
                chain.splice(0..0, c);
            } else {
                chain.splice(0..0, rev(&c));
            }
        }
        out.push((used, chain));
    }
    out
}

/// Move the definition points inside `window` by `d`.
pub fn stretch(k: &Kind, window: &BBox, d: Vec2) -> Kind {
    let g = k.grips();
    let inside: Vec<bool> = g.iter().map(|p| window.contains(*p)).collect();
    if inside.iter().all(|x| *x) {
        return k.transform(&Transform::translate(d));
    }
    let mv = |p: Vec2| if window.contains(p) { p + d } else { p };
    match k {
        Kind::Line { a, b } => Kind::Line { a: mv(*a), b: mv(*b) },
        Kind::Arc { .. } => {
            let c = &k.curves()[0];
            let (s, m, e) = (c.start(), c.point(0.5), c.end());
            let (ns, ne) = (mv(s), mv(e));
            // The bulge height is kept, as the middle follows the chord.
            arc_3p(ns, m + ((ns - s) + (ne - e)) * 0.5, ne).map_or_else(|| k.clone(), Into::into)
        }
        // Moved as a whole or not at all, decided by the centre.
        Kind::Circle { .. } | Kind::Ellipse { .. } | Kind::Image(_) if !inside[0] => k.clone(),
        Kind::Circle { .. } | Kind::Ellipse { .. } | Kind::Image(_) => k.transform(&Transform::translate(d)),
        Kind::Viewport(v) => {
            // Sides stay parallel to the sheet: one moves when only its corners are inside.
            let mut b = v.frame();
            let c = b.corners().map(|p| window.contains(p));
            match (c[0] || c[3], c[1] || c[2]) {
                (true, false) => b.min.x += d.x,
                (false, true) => b.max.x += d.x,
                _ => {}
            }
            match (c[0] || c[1], c[2] || c[3]) {
                (true, false) => b.min.y += d.y,
                (false, true) => b.max.y += d.y,
                _ => {}
            }
            Kind::Viewport(v.reframed(BBox::new(b.min, b.max)).into())
        }
        _ => {
            let mut out = k.clone();
            for (i, p) in g.iter().enumerate() {
                if inside[i] {
                    out = out.move_grip(i, *p + d);
                }
            }
            out
        }
    }
}

/// Area and perimeter of a closed shape (open ones are closed with a chord).
pub fn area(k: &Kind) -> Option<(f64, f64)> {
    let (c, _) = path(k)?;
    let len: f64 = c.iter().map(|x| x.length()).sum();
    let mut pts = vec![];
    let mut caps = 0.0;
    for x in &c {
        match x {
            // Exact: polygon plus circular segments.
            Curve::Arc { r, sweep, .. } => {
                pts.push(x.start());
                caps += r * r * (sweep - sweep.sin()) / 2.0;
            }
            Curve::Line { a, .. } => pts.push(*a),
            _ => pts.extend(x.flatten(x.length() * 1e-6)),
        }
    }
    pts.push(c.last()?.end());
    Some(((signed_area(&pts) + caps).abs(), len))
}

/// Does an arc's sweep contain the direction towards `p`?
pub fn faces(c: &Curve, p: Vec2) -> bool {
    matches!(c, Curve::Arc { c, start, sweep, .. } if on_sweep((p - *c).angle(), *start, *sweep, 0.0).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ln(x0: f64, y0: f64, x1: f64, y1: f64) -> Kind {
        Kind::Line { a: vec2(x0, y0), b: vec2(x1, y1) }
    }
    fn len(k: &Kind) -> f64 {
        k.curves().iter().map(|c| c.length()).sum()
    }
    fn rect(w: f64, h: f64) -> Kind {
        Kind::Polyline(Polyline::new([vec2(0., 0.), vec2(w, 0.), vec2(w, h), vec2(0., h)], true))
    }

    #[test]
    fn trim_line_circle_polyline() {
        let cut: Vec<Curve> = [ln(3., -5., 3., 5.), ln(7., -5., 7., 5.)].iter().flat_map(|k| k.curves()).collect();
        let r = trim(&ln(0., 0., 10., 0.), vec2(5., 0.), &cut).unwrap();
        assert_eq!(r, vec![ln(0., 0., 3., 0.), ln(7., 0., 10., 0.)]);
        let r = trim(&ln(0., 0., 10., 0.), vec2(9., 0.), &cut).unwrap();
        assert_eq!(r.len(), 1);
        assert!(trim(&ln(0., 9., 10., 9.), vec2(5., 9.), &cut).is_none());

        let c = Kind::Circle { c: Vec2::ZERO, r: 5.0 };
        let r = trim(&c, vec2(0., 5.), &ln(-9., 0., 9., 0.).curves()).unwrap();
        let Kind::Arc { sweep, .. } = r[0] else { panic!() };
        assert!((sweep - PI).abs() < 1e-9);
        assert!(r[0].curves()[0].point(0.5).near(vec2(0., -5.), 1e-9));

        let r = trim(&rect(10., 10.), vec2(5., 0.), &cut).unwrap();
        assert!((len(&r[0]) - 36.0).abs() < 1e-9 && !r[0].is_closed(), "{r:?}");
    }

    #[test]
    fn extend_line_and_arc() {
        let wall = ln(10., -5., 10., 5.).curves();
        assert_eq!(extend(&ln(0., 0., 4., 0.), vec2(3., 0.), &wall), Some(ln(0., 0., 10., 0.)));
        assert!(extend(&ln(0., 0., 4., 0.), vec2(1., 0.), &wall).is_none());
        let a = Kind::Arc { c: Vec2::ZERO, r: 5.0, start: 0.0, sweep: PI / 4.0 };
        let e = extend(&a, vec2(3., 4.), &ln(-9., 0., 0., 0.).curves()).unwrap();
        assert!((len(&e) - 5.0 * PI).abs() < 1e-6);
    }

    #[test]
    fn offsets() {
        let o = offset(&rect(10., 6.), 1.0, vec2(5., 3.)).unwrap();
        assert!((area(&o).unwrap().0 - 8.0 * 4.0).abs() < 1e-9);
        let o = offset(&rect(10., 6.), 1.0, vec2(-5., -3.)).unwrap();
        assert!((area(&o).unwrap().0 - 12.0 * 8.0).abs() < 1e-9);
        assert!(offset(&Kind::Circle { c: Vec2::ZERO, r: 5.0 }, 6.0, Vec2::ZERO).is_none());
        // A narrow notch disappears instead of turning inside out.
        let p = Polyline::new([vec2(0., 0.), vec2(20., 0.), vec2(20., 10.), vec2(10.5, 10.), vec2(10.5, 11.), vec2(0., 11.)], true);
        let o = offset(&Kind::Polyline(p), 2.0, vec2(5., 5.)).unwrap();
        let b = o.bbox();
        assert!(b.min.near(vec2(2., 2.), 1e-9) && (b.max.x - 18.0).abs() < 1e-9 && b.max.y < 9.0 + 1e-9, "{o:?}");
    }

    #[test]
    fn fillet_lines() {
        let c = fillet(&ln(0., 0., 10., 0.), vec2(2., 0.), &ln(10., 1., 10., 10.), vec2(10., 8.), 2.0).unwrap();
        assert_eq!(c.first, ln(0., 0., 8., 0.));
        let Some(Kind::Arc { c: o, sweep, .. }) = c.joint else { panic!() };
        assert!(o.near(vec2(8., 2.), 1e-9) && (sweep - PI / 2.0).abs() < 1e-9);
        let c = fillet(&ln(0., 0., 8., 0.), vec2(2., 0.), &ln(10., 1., 10., 10.), vec2(10., 8.), 0.0).unwrap();
        assert!(c.joint.is_none());
        assert_eq!((c.first, c.second), (ln(0., 0., 10., 0.), ln(10., 0., 10., 10.)));
        assert!(matches!(fillet(&ln(0., 0., 1., 0.), Vec2::ZERO, &ln(0., 1., 1., 1.), Vec2::ZERO, 1.0), Err(CornerError::Parallel)));
        assert!(matches!(
            fillet(&ln(0., 0., 10., 0.), vec2(2., 0.), &ln(10., 0., 10., 10.), vec2(10., 8.), 50.0),
            Err(CornerError::TooLarge)
        ));
    }

    #[test]
    fn chamfer_and_polyline_corner() {
        let c = chamfer(&ln(0., 0., 10., 0.), vec2(2., 0.), &ln(10., 0., 10., 10.), vec2(10., 8.), 1.0, 2.0).unwrap();
        assert_eq!(c.joint, Some(ln(9., 0., 10., 2.)));
        let Kind::Polyline(p) = rect(10., 10.) else { panic!() };
        for (a, b) in [(vec2(5., 0.), vec2(10., 5.)), (vec2(0., 5.), vec2(5., 0.)), (vec2(10., 5.), vec2(5., 0.))] {
            let r = Kind::Polyline(polyline_corner(&p, a, b, 2.0, None).unwrap());
            assert!((area(&r).unwrap().0 - (100.0 - 4.0 + PI)).abs() < 1e-9);
        }
    }

    #[test]
    fn join_and_break() {
        let k = [ln(0., 0., 5., 0.), ln(5., 5., 5., 0.), ln(0., 0., 5., 5.), ln(50., 0., 60., 0.)];
        let j = join(&k, 1e-6);
        assert_eq!(j.len(), 1);
        assert!(j[0].1.is_closed() && j[0].0.len() == 3);
        let b = break_at(&ln(0., 0., 10., 0.), vec2(6., 0.), vec2(4., 0.)).unwrap();
        assert_eq!(b, vec![ln(0., 0., 4., 0.), ln(6., 0., 10., 0.)]);
        let c = Kind::Circle { c: Vec2::ZERO, r: 1.0 };
        let b = break_at(&c, vec2(1., 0.), vec2(0., 1.)).unwrap();
        assert!((len(&b[0]) - TAU * 0.75).abs() < 1e-9);
    }

    #[test]
    fn join_to_the_plainest_object() {
        // In the direction of the first, whatever the order.
        assert_eq!(join(&[ln(9., 0., 7., 0.), ln(0., 0., 5., 0.)], 1e-6), vec![(vec![0, 1], ln(9., 0., 0., 0.))]);
        assert_eq!(join(&[ln(0., 0., 5., 0.), ln(5., 0., 9., 0.), ln(4., 0., 6., 0.)], 1e-6)[0].1, ln(0., 0., 9., 0.));
        // Side by side, even when the view is so far out that their ends seem to touch.
        assert!(join(&[ln(0., 0., 5., 0.), ln(7., 0.5, 9., 0.5)], 1.0).is_empty());
        // A corner keeps what it holds, and no gap is bridged to it.
        let j = join(&[ln(0., 0., 5., 0.), ln(7., 0., 9., 0.), ln(9., 0., 9., 5.)], 1e-6);
        assert!(j.len() == 1 && j[0].0 == [1, 2] && matches!(j[0].1, Kind::Polyline(_)), "{j:?}");

        let arc = |from: f64, to: f64| Kind::Arc { c: Vec2::ZERO, r: 10.0, start: from.to_radians(), sweep: (to - from).to_radians() };
        let one = |k: &[Kind]| {
            let j = join(k, 1e-6);
            assert_eq!(j.len(), 1, "{j:?}");
            match j[0].1 {
                Kind::Arc { start, sweep, .. } => (start.to_degrees().round(), sweep.to_degrees().round()),
                Kind::Circle { .. } => (0.0, 360.0),
                _ => panic!("{j:?}"),
            }
        };
        assert_eq!(one(&[arc(0., 90.), arc(90., 180.)]), (0., 180.));
        // Counter-clockwise from the first over the gap.
        assert_eq!(one(&[arc(0., 90.), arc(180., 270.)]), (0., 270.));
        assert_eq!(one(&[arc(180., 270.), arc(0., 90.)]), (180., 270.));
        // Those that touch or lie over each other have no gap to go round.
        assert_eq!(one(&[arc(90., 180.), arc(0., 90.)]), (0., 180.));
        assert_eq!(one(&[arc(90., 180.), arc(45., 135.)]), (45., 135.));
        assert_eq!(one(&[arc(0., 90.), arc(270., 360.), arc(90., 180.), arc(180., 270.)]), (0., 360.));
    }

    #[test]
    fn stretch_moves_only_inside() {
        let w = BBox::new(vec2(8., -1.), vec2(12., 12.));
        let Kind::Polyline(p) = stretch(&rect(10., 10.), &w, vec2(5., 0.)) else { panic!() };
        assert_eq!(p.verts[1].p, vec2(15., 0.));
        assert_eq!(p.verts[0].p, vec2(0., 0.));
    }

    #[test]
    fn areas() {
        assert!((area(&Kind::Circle { c: Vec2::ZERO, r: 2.0 }).unwrap().0 - 4.0 * PI).abs() < 1e-9);
        let e = Kind::Ellipse { c: Vec2::ZERO, major: vec2(4., 0.), ratio: 0.5, start: 0.0, sweep: TAU };
        assert!((area(&e).unwrap().0 - 8.0 * PI).abs() < 1e-2);
    }
}
