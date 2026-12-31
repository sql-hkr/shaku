//! Tidying up where walls meet (WALLJOIN). Inside of a box the lines are made
//! anew so that walls coming in from its sides join into one outline.
use crate::entity::*;
use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// No line crosses the box.
    Nothing,
    /// Lines that do not come in parallel pairs.
    NotWalls,
    OneWall,
    /// A corner would lie outside of the box, or two faces do not meet at all.
    NoCorner,
    /// An arc crosses the edge of the box.
    Curved,
}

/// The part of a line that stays, outside of the box.
struct Piece {
    source: usize,
    line: bool,
    v: Vec<PVertex>,
    /// Whether the box cut it at its start and end.
    cut: [bool; 2],
    /// The ends found each other.
    closed: bool,
}

/// An end of a piece at the edge of the box.
#[derive(Clone, Copy)]
struct Stub {
    piece: usize,
    end: usize,
    p: Vec2,
    /// Into the box.
    dir: Vec2,
    /// Way round the box from its lower left corner.
    at: f64,
}

/// Every line gives its remaining pieces: the first takes its place, more are
/// added, none means that it goes.
pub fn join(kinds: &[&Kind], b: BBox) -> Result<Vec<Vec<Kind>>, Trouble> {
    let mut pieces = vec![];
    for (i, k) in kinds.iter().enumerate() {
        cut(i, k, b, &mut pieces)?;
    }
    let mut stubs: Vec<Stub> = vec![];
    for (i, p) in pieces.iter().enumerate() {
        for end in (0..2).filter(|e| p.cut[*e]) {
            let n = p.v.len();
            let (q, before) = if end == 0 { (p.v[0].p, p.v[1].p) } else { (p.v[n - 1].p, p.v[n - 2].p) };
            stubs.push(Stub { piece: i, end, p: q, dir: (q - before).unit(), at: way(b, q) });
        }
    }
    if stubs.is_empty() {
        return Err(Trouble::Nothing);
    }
    stubs.sort_by(|a, b| a.at.total_cmp(&b.at));
    let n = stubs.len();
    let size = b.size().len();
    // Which neighbours are the two faces of a wall? There are two ways to go round.
    let width = |shift: usize| -> Option<f64> {
        let mut sum = 0.0;
        for i in (shift..n + shift).step_by(2) {
            let (x, y) = (stubs[i % n], stubs[(i + 1) % n]);
            if x.dir.cross(y.dir).abs() > 1e-6 || x.dir.dot(y.dir) < 0.0 {
                return None;
            }
            sum += x.dir.cross(y.p - x.p).abs();
        }
        (sum > 1e-9 * size).then_some(sum)
    };
    if !n.is_multiple_of(2) {
        return Err(Trouble::NotWalls);
    }
    let shift = match (width(0), width(1)) {
        (Some(a), Some(b)) => (b < a) as usize,
        (Some(_), None) => 0,
        (None, Some(_)) => 1,
        _ => return Err(Trouble::NotWalls),
    };
    if n == 2 {
        return Err(Trouble::OneWall);
    }
    // The far face of each wall goes on in the near face of the next one.
    let mut joined: Vec<[Stub; 2]> = vec![];
    for i in (shift + 1..n + shift + 1).step_by(2) {
        let (x, y) = (stubs[i % n], stubs[(i + 1) % n]);
        let c = x.dir.cross(y.dir);
        if c.abs() < 1e-6 {
            if x.dir.dot(y.dir) > 0.0 || x.dir.cross(y.p - x.p).abs() > 1e-6 * size {
                return Err(Trouble::NoCorner);
            }
            joined.push([x, y]);
        } else {
            let q = x.p + x.dir * ((y.p - x.p).cross(y.dir) / c);
            if !b.grow(1e-6 * size).contains(q) {
                return Err(Trouble::NoCorner);
            }
            for s in [x, y] {
                let v = &mut pieces[s.piece].v;
                let at = if s.end == 0 { 0 } else { v.len() - 1 };
                v[at].p = q;
            }
            if x.piece == y.piece {
                pieces[x.piece].v.pop();
                pieces[x.piece].closed = true;
            }
        }
    }
    // Straight on: two pieces become one.
    let mut into: Vec<usize> = (0..pieces.len()).collect();
    for [x, y] in joined {
        // Keep the direction of a line that goes through.
        let [x, y] = if x.end < y.end { [y, x] } else { [x, y] };
        let (a, c) = (into[x.piece], into[y.piece]);
        if a == c {
            // All the way round.
            let p = &mut pieces[a];
            p.v.pop();
            p.v.remove(0);
            p.closed = true;
            continue;
        }
        // Ends may have moved to the other side in earlier joins; go by the place.
        let mut head = std::mem::take(&mut pieces[a].v);
        let mut tail = std::mem::take(&mut pieces[c].v);
        if !head[head.len() - 1].p.near(x.p, 0.0) {
            reverse(&mut head);
        }
        if !tail[0].p.near(y.p, 0.0) {
            reverse(&mut tail);
        }
        head.pop();
        head.extend(tail.drain(1..));
        let keep = if pieces[a].source <= pieces[c].source { a } else { c };
        let gone = if keep == a { c } else { a };
        pieces[keep].line &= pieces[gone].line;
        pieces[keep].v = head;
        into.iter_mut().filter(|i| **i == gone).for_each(|i| *i = keep);
    }
    let mut out = vec![vec![]; kinds.len()];
    for p in pieces.into_iter().filter(|p| p.v.len() > 1) {
        out[p.source].push(if p.line && p.v.len() == 2 {
            Kind::Line { a: p.v[0].p, b: p.v[1].p }
        } else {
            Kind::Polyline(Polyline { verts: p.v, closed: p.closed, width: 0.0 })
        });
    }
    Ok(out)
}

fn reverse(v: &mut [PVertex]) {
    let n = v.len();
    v.reverse();
    // A bulge belongs to the vertex it starts from.
    for i in 0..n - 1 {
        v[i].bulge = -v[i + 1].bulge;
    }
    v[n - 1].bulge = 0.0;
}

/// Distance along the edge of the box.
fn way(b: BBox, p: Vec2) -> f64 {
    let s = b.size();
    let sides = [
        ((p.y - b.min.y).abs(), p.x - b.min.x),
        ((p.x - b.max.x).abs(), s.x + p.y - b.min.y),
        ((p.y - b.max.y).abs(), s.x + s.y + b.max.x - p.x),
        ((p.x - b.min.x).abs(), 2.0 * s.x + s.y + b.max.y - p.y),
    ];
    sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |s| s.1)
}

/// What is left of a line outside of the box.
fn cut(source: usize, k: &Kind, b: BBox, out: &mut Vec<Piece>) -> Result<(), Trouble> {
    let (mut v, closed, line) = match k {
        Kind::Line { a, b } => (vec![PVertex { p: *a, bulge: 0.0 }, PVertex { p: *b, bulge: 0.0 }], false, true),
        Kind::Polyline(p) => (p.verts.clone(), p.closed, false),
        _ => return Ok(()),
    };
    if closed {
        v.push(v[0]);
    }
    let first = out.len();
    let mut now: Option<Piece> = None;
    let start = |p: PVertex, cut: bool| Piece { source, line, v: vec![p], cut: [cut, false], closed: false };
    for w in v.windows(2) {
        let (p, q) = (w[0].p, w[1].p);
        let ts = if w[0].bulge == 0.0 { inside(b, p, q) } else { None };
        if w[0].bulge != 0.0 {
            let k = Kind::Polyline(Polyline { verts: w.to_vec(), closed: false, width: 0.0 });
            let bb = BBox::of(k.curves().iter().flat_map(|c| (0..=32).map(|i| c.point(i as f64 / 32.0)).collect::<Vec<_>>()));
            if b.contains_box(&bb) {
                continue;
            }
            if b.intersects(&bb) {
                return Err(Trouble::Curved);
            }
        }
        match ts {
            None => {
                let x = now.get_or_insert_with(|| start(w[0], false));
                if let Some(l) = x.v.last_mut() {
                    l.bulge = w[0].bulge;
                }
                x.v.push(PVertex { p: q, bulge: 0.0 });
            }
            Some((t0, t1)) => {
                if t0 > 0.0 {
                    let mut x = now.take().unwrap_or_else(|| start(w[0], false));
                    x.v.push(PVertex { p: p.lerp(q, t0), bulge: 0.0 });
                    x.cut[1] = true;
                    out.push(x);
                } else if let Some(x) = now.take() {
                    // It ended exactly on the edge.
                    out.push(x);
                }
                if t1 < 1.0 {
                    let mut x = start(PVertex { p: p.lerp(q, t1), bulge: 0.0 }, true);
                    x.v.push(PVertex { p: q, bulge: 0.0 });
                    now = Some(x);
                }
            }
        }
    }
    out.extend(now);
    // The start of a closed polyline lies somewhere on a piece.
    let n = out.len();
    if closed && n > first + 1 && !out[first].cut[0] && !out[n - 1].cut[1] {
        let mut last = out.remove(n - 1);
        last.v.pop();
        last.v.append(&mut out[first].v);
        last.cut[1] = out[first].cut[1];
        out[first] = last;
    }
    Ok(())
}

/// Part of the segment inside the box; touching the edge does not count.
fn inside(b: BBox, p: Vec2, q: Vec2) -> Option<(f64, f64)> {
    let d = q - p;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (d, lo, hi) in [(d.x, b.min.x - p.x, b.max.x - p.x), (d.y, b.min.y - p.y, b.max.y - p.y)] {
        if d == 0.0 {
            if lo >= 0.0 || hi <= 0.0 {
                return None;
            }
            continue;
        }
        let (x, y) = (lo / d, hi / d);
        t0 = t0.max(x.min(y));
        t1 = t1.min(x.max(y));
    }
    (t1 - t0 > 1e-12).then_some((t0, t1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: (f64, f64), b: (f64, f64)) -> Kind {
        Kind::Line { a: vec2(a.0, a.1), b: vec2(b.0, b.1) }
    }
    fn run(k: &[Kind], b: BBox) -> Result<Vec<Vec<Kind>>, Trouble> {
        join(&k.iter().collect::<Vec<_>>(), b)
    }
    /// Lines as sorted pairs of points, whatever their direction.
    fn flat(r: Vec<Vec<Kind>>) -> Vec<[i64; 4]> {
        let mut v: Vec<[i64; 4]> = r
            .iter()
            .flatten()
            .flat_map(|k| k.curves())
            .map(|c| {
                let (p, q) = (c.point(0.0), c.point(1.0));
                let (p, q) = ((p.x.round() as i64, p.y.round() as i64), (q.x.round() as i64, q.y.round() as i64));
                let (p, q) = (p.min(q), p.max(q));
                [p.0, p.1, q.0, q.1]
            })
            .collect();
        v.sort();
        v
    }
    fn around(r: f64) -> BBox {
        BBox::new(vec2(-r, -r), vec2(r, r))
    }

    #[test]
    fn corner() {
        // Two walls that end anywhere near the corner.
        let k = [line((-50., 5.), (3., 5.)), line((-50., -5.), (0., -5.)), line((5., -50.), (5., 2.)), line((-5., -50.), (-5., -1.))];
        let r = flat(run(&k, around(20.)).unwrap());
        assert_eq!(r, [[-50, -5, -5, -5], [-50, 5, 5, 5], [-5, -50, -5, -5], [5, -50, 5, 5]]);
    }

    #[test]
    fn tee_and_cross() {
        let mut k = vec![line((-50., 5.), (50., 5.)), line((-50., -5.), (50., -5.)), line((5., -50.), (5., 0.)), line((-5., -50.), (-5., 0.))];
        let r = run(&k, around(20.)).unwrap();
        assert_eq!(r[0], [k[0].clone()], "the straight face stays one line");
        assert_eq!(r[1].len(), 2);
        assert_eq!(flat(r), [[-50, -5, -5, -5], [-50, 5, 50, 5], [-5, -50, -5, -5], [5, -50, 5, -5], [5, -5, 50, -5]]);
        k[2] = line((5., -50.), (5., 50.));
        k[3] = line((-5., -50.), (-5., 50.));
        assert_eq!(flat(run(&k, around(20.)).unwrap()).len(), 8);
        // A cap inside of the box goes.
        k.push(line((-5., 0.), (5., 0.)));
        let r = run(&k, around(20.)).unwrap();
        assert!(r[4].is_empty());
    }

    #[test]
    fn a_gap_closes() {
        let k = [line((-50., 5.), (-10., 5.)), line((-50., -5.), (-10., -5.)), line((50., 5.), (10., 5.)), line((10., -5.), (50., -5.))];
        let r = run(&k, around(20.)).unwrap();
        assert!(r[2].is_empty() && r[3].is_empty());
        assert_eq!(flat(r), [[-50, -5, 50, -5], [-50, 5, 50, 5]]);
    }

    #[test]
    fn polylines() {
        let pl = |p: &[(f64, f64)], closed| Kind::Polyline(Polyline::new(p.iter().map(|q| vec2(q.0, q.1)), closed));
        // The outline of a room, with a wall ending at its lower side.
        let k = [
            pl(&[(-100., 0.), (100., 0.), (100., 100.), (-100., 100.)], true),
            pl(&[(-110., -10.), (110., -10.), (110., 110.), (-110., 110.)], true),
            line((-5., -80.), (-5., -15.)),
            line((5., -80.), (5., -15.)),
        ];
        let r = run(&k, around(20.)).unwrap();
        assert_eq!((r[0].len(), r[1].len()), (1, 1));
        assert!(r[0][0].curves().iter().map(|c| c.length()).sum::<f64>() > 599.9);
        let Kind::Polyline(p) = &r[1][0] else { panic!() };
        assert_eq!((p.verts.len(), p.closed), (6, false));
        assert!(p.verts[0].p.near(vec2(5., -10.), 1e-9) && p.verts[5].p.near(vec2(-5., -10.), 1e-9));
        assert_eq!(flat(r[2..].to_vec()), [[-5, -80, -5, -10], [5, -80, 5, -10]]);
    }

    #[test]
    fn what_is_not_clear_is_left_alone() {
        let wall = [line((-50., 5.), (0., 5.)), line((-50., -5.), (0., -5.))];
        let b = around(20.);
        assert_eq!(run(&wall, b), Err(Trouble::OneWall));
        assert_eq!(run(&wall, BBox::new(vec2(100., 100.), vec2(110., 110.))), Err(Trouble::Nothing));
        assert_eq!(run(&[wall[0].clone(), line((3., -50.), (0., 0.))], b), Err(Trouble::NotWalls));
        assert_eq!(run(&wall[..1], b), Err(Trouble::NotWalls));
        // Side by side, and a corner that the box misses.
        let step = [wall[0].clone(), wall[1].clone(), line((50., 8.), (0., 8.)), line((50., -8.), (0., -8.))];
        assert_eq!(run(&step, b), Err(Trouble::NoCorner));
        let far = [wall[0].clone(), wall[1].clone(), line((10., -50.), (40., 10.)), line((0., -50.), (30., 10.))];
        assert!(matches!(run(&far, b), Err(Trouble::NoCorner | Trouble::NotWalls)));
        let arc = Kind::Polyline(Polyline { verts: vec![PVertex { p: vec2(-50., 0.), bulge: 0.5 }, PVertex { p: vec2(0., 0.), bulge: 0.0 }], closed: false, width: 0. });
        assert_eq!(run(&[arc], b), Err(Trouble::Curved));
    }
}
