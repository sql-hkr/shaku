//! Objects drawn twice, and lines and arcs that lie on one another.
use crate::document::Id;
use crate::entity::*;
use crate::geom::*;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;

type Line = (Id, Vec2, Vec2);
/// Centre, radius, start and sweep.
type Arc = (Id, Vec2, f64, f64, f64);

pub struct Rules {
    pub tol: f64,
    /// Lines and arcs that share a part become one.
    pub partial: bool,
    /// So do those that only touch at their ends.
    pub ends: bool,
}

/// What to change so that nothing is there twice.
#[derive(Default)]
pub struct Cleaned {
    pub twice: Vec<Id>,
    pub joined: Vec<Id>,
    /// Those that grew over others.
    pub longer: Vec<(Id, Kind)>,
}

/// Looks only at objects with the same properties; the first drawn stays.
pub fn clean(list: &[(Id, &Entity)], rules: &Rules) -> Cleaned {
    let tol = rules.tol;
    let mut out = Cleaned::default();
    // Numbers in place of properties, as those have no order.
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut look = |e: &Entity| {
        let n = names.len();
        *names.entry(format!("{:?}", e.props)).or_insert(n)
    };
    let cell = tol.max(1e-9) * 1e3;
    let mut seen: HashMap<(usize, i64, i64), Vec<&Kind>> = HashMap::new();
    let mut lines: BTreeMap<(usize, i64, i64), Vec<Line>> = BTreeMap::new();
    let mut arcs: BTreeMap<(usize, i64, i64, i64), Vec<Arc>> = BTreeMap::new();
    let origin = list.iter().fold(BBox::EMPTY, |b, x| b.union(&x.1.kind.bbox())).center();
    for (id, e) in list {
        let look = look(e);
        let at = e.kind.bbox().min;
        let sq = |v: f64| (v / cell).floor() as i64;
        // Next to the edge of a square the same object may lie in the other one.
        let (xs, ys) = ([sq(at.x - tol), sq(at.x + tol)], [sq(at.y - tol), sq(at.y + tol)]);
        if xs.iter().any(|x| ys.iter().any(|y| seen.get(&(look, *x, *y)).is_some_and(|v| v.iter().any(|k| same(k, &e.kind, tol))))) {
            out.twice.push(*id);
            continue;
        }
        seen.entry((look, sq(at.x), sq(at.y))).or_default().push(&e.kind);
        // Rough groups; the odd steps keep round numbers away from the edges between them.
        match e.kind {
            Kind::Line { a, b } if a.dist(b) > tol => {
                let u = forward(a, b);
                lines.entry((look, (u.angle() / 1.37e-4).round() as i64, (u.cross(a - origin) / 0.7319).round() as i64)).or_default().push((*id, a, b));
            }
            Kind::Arc { c, r, start, sweep } => {
                let q = |v: f64| (v / 0.07319).round() as i64;
                arcs.entry((look, q(c.x - origin.x), q(c.y - origin.y), q(r))).or_default().push((*id, c, r, start, sweep));
            }
            _ => {}
        }
    }
    if rules.partial || rules.ends {
        lines.into_values().filter(|v| v.len() > 1).for_each(|v| join_lines(v, rules, &mut out));
        arcs.into_values().filter(|v| v.len() > 1).for_each(|v| join_arcs(v, rules, &mut out));
    }
    out
}

/// Direction of a line, the same for both ways of drawing it.
fn forward(a: Vec2, b: Vec2) -> Vec2 {
    let u = (b - a).unit();
    if u.x < -1e-9 || (u.x.abs() <= 1e-9 && u.y < 0.0) { -u } else { u }
}

/// `gap` is the distance between two pieces, negative where they share a part.
fn meets(gap: f64, tol: f64, rules: &Rules) -> bool {
    if gap < -tol { rules.partial } else { gap <= tol && rules.ends }
}

fn join_lines(mut v: Vec<Line>, rules: &Rules, out: &mut Cleaned) {
    let order: HashMap<Id, usize> = v.iter().enumerate().map(|(i, x)| (x.0, i)).collect();
    let u = forward(v[0].1, v[0].2);
    for x in &mut v {
        if (x.2 - x.1).dot(u) < 0.0 {
            (x.1, x.2) = (x.2, x.1);
        }
    }
    v.sort_by(|p, q| p.1.dot(u).total_cmp(&q.1.dot(u)));
    // Lines being built, with the pieces in them. Parallels close to each other grow side by side.
    let mut open: Vec<(Vec2, Vec2, Vec<Id>)> = vec![];
    let mut done = vec![];
    for (id, a, b) in v {
        let mut i = 0;
        while i < open.len() {
            if open[i].1.dot(u) < a.dot(u) - rules.tol { done.push(open.swap_remove(i)) } else { i += 1 }
        }
        let fits = |o: &&mut (Vec2, Vec2, Vec<Id>)| {
            // Measured from the longer one: a short line says little about direction.
            let ((p, q), (r, s)) = if o.0.dist(o.1) >= a.dist(b) { ((o.0, o.1), (a, b)) } else { ((a, b), (o.0, o.1)) };
            let w = (q - p).unit();
            w.cross(r - p).abs() <= rules.tol && w.cross(s - p).abs() <= rules.tol && meets((a - o.1).dot(u), rules.tol, rules)
        };
        match open.iter_mut().find(fits) {
            Some(o) => {
                if b.dot(u) > o.1.dot(u) {
                    o.1 = b;
                }
                o.2.push(id);
            }
            None => open.push((a, b, vec![id])),
        }
    }
    done.extend(open);
    for (a, b, mut ids) in done.into_iter().filter(|d| d.2.len() > 1) {
        ids.sort_by_key(|i| order[i]);
        out.longer.push((ids[0], Kind::Line { a, b }));
        out.joined.extend(&ids[1..]);
    }
}

fn join_arcs(mut v: Vec<Arc>, rules: &Rules, out: &mut Cleaned) {
    let mut i = 0;
    while i < v.len() {
        let (id, c, r, mut start, mut sweep) = v[i];
        let tol = rules.tol / r;
        let mut grown = false;
        let mut j = i + 1;
        while j < v.len() {
            let (other, c2, r2, s2, w2) = v[j];
            // From the start of one arc to that of the other, on either side.
            let ahead = norm_angle(s2 - start + tol) - tol;
            let behind = norm_angle(start - s2 + tol) - tol;
            let near = c.near(c2, rules.tol) && (r - r2).abs() <= rules.tol;
            if near && meets(ahead - sweep, tol, rules) {
                sweep = sweep.max(ahead + w2);
            } else if near && meets(behind - w2, tol, rules) {
                (start, sweep) = (s2, w2.max(behind + sweep));
            } else {
                j += 1;
                continue;
            }
            // Now it may reach those passed over before.
            out.joined.push(other);
            v.remove(j);
            (grown, j) = (true, i + 1);
        }
        if grown {
            let k = if sweep >= TAU - tol { Kind::Circle { c, r } } else { Kind::Arc { c, r, start: norm_angle(start), sweep } };
            out.longer.push((id, k));
        }
        i += 1;
    }
}

fn same(a: &Kind, b: &Kind, tol: f64) -> bool {
    let n = |p: Vec2, q: Vec2| p.near(q, tol);
    match (a, b) {
        (Kind::Line { a, b }, Kind::Line { a: c, b: d }) => (n(*a, *c) && n(*b, *d)) || (n(*a, *d) && n(*b, *c)),
        (Kind::Circle { c, r }, Kind::Circle { c: d, r: s }) => n(*c, *d) && (r - s).abs() <= tol,
        (Kind::Arc { c, r, start, sweep }, Kind::Arc { c: d, r: s, start: t, sweep: w }) => {
            let at = |c: &Vec2, r: &f64, a: f64| *c + Vec2::polar(a, *r);
            n(*c, *d) && (r - s).abs() <= tol && n(at(c, r, *start), at(d, s, *t)) && (sweep - w).abs() * r <= 2.0 * tol
        }
        (Kind::Point { p }, Kind::Point { p: q }) => n(*p, *q),
        (Kind::Polyline(p), Kind::Polyline(q)) => {
            let alike = |x: &PVertex, y: &PVertex| n(x.p, y.p) && (x.bulge - y.bulge).abs() <= 1e-6;
            p.closed == q.closed && p.width == q.width && p.verts.len() == q.verts.len() && p.verts.iter().zip(&q.verts).all(|(x, y)| alike(x, y))
        }
        _ => a == b,
    }
}
