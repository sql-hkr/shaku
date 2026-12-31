//! Finds the closed region around a point, like picking inside an area for HATCH.
use crate::curve::Curve;
use crate::entity::{PVertex, curve_vertex};
use crate::geom::*;
use std::collections::HashMap;

struct Edge {
    c: Curve,
    from: usize,
    to: usize,
}

struct Graph {
    edges: Vec<Edge>,
    /// Outgoing half-edges per node, sorted by angle: (angle, edge, forward).
    out: Vec<Vec<(f64, usize, bool)>>,
}

/// Loops of the region containing `p`: the outer one first, then islands.
/// End points closer than `gap` count as connected.
pub fn find_boundary(curves: &[Curve], p: Vec2, gap: f64) -> Option<Vec<Vec<PVertex>>> {
    let g = build(curves, gap);
    let faces = g.faces();
    // The smallest counter-clockwise face around the point.
    let outer = faces
        .iter()
        .filter(|f| f.area > 0.0 && point_in_loops(p, std::slice::from_ref(&f.pts)))
        .min_by(|a, b| a.area.total_cmp(&b.area))?;
    let mut loops = vec![g.vertices(outer)];
    // Clockwise faces are outer contours of connected groups; those inside are islands.
    let inside = std::slice::from_ref(&outer.pts);
    for f in &faces {
        if f.area < 0.0 && !f.half.iter().any(|h| outer.half.contains(&(h.0, !h.1))) {
            let q = g.point_on(f);
            if point_in_loops(q, inside) {
                loops.push(g.vertices(f));
            }
        }
    }
    Some(loops)
}

struct Face {
    half: Vec<(usize, bool)>,
    pts: Vec<Vec2>,
    area: f64,
}

fn build(curves: &[Curve], gap: f64) -> Graph {
    let n = curves.len();
    let boxes: Vec<BBox> = curves.iter().map(|c| c.bbox().grow(gap)).collect();
    let mut cuts: Vec<Vec<f64>> = vec![vec![]; n];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| boxes[*a].min.x.total_cmp(&boxes[*b].min.x));
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if boxes[j].min.x > boxes[i].max.x {
                break;
            }
            if boxes[i].intersects(&boxes[j]) {
                for h in curves[i].intersect(&curves[j]) {
                    cuts[i].push(h.t);
                    cuts[j].push(h.u);
                }
                // T-junctions that stop just short.
                for (a, b) in [(i, j), (j, i)] {
                    for e in [curves[a].start(), curves[a].end()] {
                        let (t, q) = curves[b].project(e);
                        if q.near(e, gap) {
                            cuts[b].push(t);
                        }
                    }
                }
            }
        }
    }

    let mut nodes: Vec<Vec2> = vec![];
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = gap * 2.0;
    let mut node = |p: Vec2| -> usize {
        let (x, y) = ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &i in grid.get(&(x.saturating_add(dx), y.saturating_add(dy))).into_iter().flatten() {
                    if nodes[i].near(p, gap) {
                        return i;
                    }
                }
            }
        }
        nodes.push(p);
        grid.entry((x, y)).or_default().push(nodes.len() - 1);
        nodes.len() - 1
    };

    let mut edges: Vec<Edge> = vec![];
    for (c, mut ts) in curves.iter().zip(cuts) {
        ts.extend([0.0, 1.0]);
        ts.sort_by(f64::total_cmp);
        // No bulge can describe an arc that is nearly a full circle.
        if c.is_closed() || matches!(c, Curve::Arc { .. }) {
            let halves: Vec<f64> = ts.windows(2).filter(|w| w[1] - w[0] > 0.5).map(|w| (w[0] + w[1]) / 2.0).collect();
            ts.extend(halves);
            ts.sort_by(f64::total_cmp);
        }
        let tol = gap / c.length().max(gap);
        ts.dedup_by(|a, b| (*a - *b).abs() < tol);
        for w in ts.windows(2) {
            let e = c.sub(w[0], w[1]);
            let (from, to) = (node(e.start()), node(e.end()));
            // Identical edges drawn twice would create empty faces.
            let m = e.point(0.5);
            let dup = |x: &Edge| {
                ((x.from, x.to) == (from, to) || (x.from, x.to) == (to, from)) && x.c.point(0.5).near(m, gap)
            };
            if e.length() > gap && !edges.iter().rev().take(5000).any(dup) {
                edges.push(Edge { c: e, from, to });
            }
        }
    }
    // Remove dead ends.
    loop {
        let mut deg = vec![0u32; nodes.len()];
        for e in &edges {
            deg[e.from] += 1;
            deg[e.to] += 1;
        }
        let before = edges.len();
        edges.retain(|e| deg[e.from] > 1 && deg[e.to] > 1);
        if edges.len() == before {
            break;
        }
    }
    let mut out: Vec<Vec<(f64, usize, bool)>> = vec![vec![]; nodes.len()];
    for (i, e) in edges.iter().enumerate() {
        // A short step instead of the tangent separates touching curves.
        out[e.from].push(((e.c.point(0.02) - e.c.start()).angle(), i, true));
        out[e.to].push(((e.c.point(0.98) - e.c.end()).angle(), i, false));
    }
    for o in &mut out {
        o.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    Graph { edges, out }
}

impl Graph {
    fn faces(&self) -> Vec<Face> {
        let mut seen = vec![[false; 2]; self.edges.len()];
        let mut faces = vec![];
        for i in 0..self.edges.len() {
            for fwd in [true, false] {
                if seen[i][fwd as usize] {
                    continue;
                }
                let (mut e, mut f) = (i, fwd);
                let mut half = vec![];
                while !seen[e][f as usize] {
                    seen[e][f as usize] = true;
                    half.push((e, f));
                    // Continue with the next half-edge clockwise from where we came.
                    let o = &self.out[if f { self.edges[e].to } else { self.edges[e].from }];
                    let k = o.iter().position(|x| x.1 == e && x.2 != f).expect("twin is listed");
                    let next = o[(k + o.len() - 1) % o.len()];
                    (e, f) = (next.1, next.2);
                }
                let mut pts = vec![];
                for &(e, f) in &half {
                    let c = &self.edges[e].c;
                    let mut q = c.flatten(c.length() * 1e-3);
                    if !f {
                        q.reverse();
                    }
                    q.pop();
                    pts.extend(q);
                }
                let area = signed_area(&pts);
                faces.push(Face { half, pts, area });
            }
        }
        faces
    }

    fn point_on(&self, f: &Face) -> Vec2 {
        self.edges[f.half[0].0].c.point(0.37)
    }

    fn vertices(&self, f: &Face) -> Vec<PVertex> {
        let mut v = vec![];
        for &(e, fwd) in &f.half {
            let c = if fwd { self.edges[e].c.clone() } else { self.edges[e].c.reversed() };
            match curve_vertex(&c) {
                Some(x) => v.push(x),
                None => {
                    let mut p = c.flatten(c.length() * 2e-4);
                    p.pop();
                    v.extend(p.into_iter().map(PVertex::from));
                }
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::loop_points;
    use std::f64::consts::{PI, TAU};

    fn l(x0: f64, y0: f64, x1: f64, y1: f64) -> Curve {
        Curve::Line { a: vec2(x0, y0), b: vec2(x1, y1) }
    }
    fn area(v: &[PVertex]) -> f64 {
        signed_area(&loop_points(v, 1e-4)).abs()
    }

    #[test]
    fn crossing_lines_with_overhang() {
        let c = [l(-5., 0., 25., 0.), l(-5., 10., 25., 10.), l(0., -5., 0., 15.), l(20., -5., 20., 15.), l(10., -5., 10., 15.)];
        let b = find_boundary(&c, vec2(3., 3.), 1e-6).unwrap();
        assert_eq!(b.len(), 1);
        assert!((area(&b[0]) - 100.0).abs() < 1e-6);
        assert!(find_boundary(&c, vec2(30., 3.), 1e-6).is_none());
    }

    #[test]
    fn island_and_circle() {
        let mut c = vec![l(0., 0., 20., 0.), l(20., 0., 20., 20.), l(20., 20., 0., 20.), l(0., 20., 0., 0.)];
        c.push(Curve::Arc { c: vec2(10., 10.), r: 5.0, start: 0.0, sweep: TAU });
        let b = find_boundary(&c, vec2(1., 1.), 1e-6).unwrap();
        assert_eq!(b.len(), 2);
        assert!((area(&b[0]) - 400.0).abs() < 1e-6 && (area(&b[1]) - 25.0 * PI).abs() < 0.01);
        let b = find_boundary(&c, vec2(10., 10.), 1e-6).unwrap();
        assert_eq!(b.len(), 1);
        assert!((area(&b[0]) - 25.0 * PI).abs() < 0.01);
    }

    #[test]
    fn a_circle_touched_near_its_start() {
        // The dot at the end of a leader, crossed by the leader itself.
        let mut c = vec![l(0., 0., 20., 0.), l(20., 0., 20., 20.), l(20., 20., 0., 20.), l(0., 20., 0., 0.)];
        c.push(Curve::Arc { c: vec2(10., 10.), r: 0.4, start: 0.0, sweep: TAU });
        c.push(l(10., 10., 30., 10.5));
        let b = find_boundary(&c, vec2(1., 1.), 1e-3).unwrap();
        assert!(b.iter().flatten().all(|v| v.bulge.abs() < 1.01), "{b:?}");
        let total = area(&b[0]) - b[1..].iter().map(|v| area(v)).sum::<f64>();
        assert!((total - 400.0 + 0.16 * PI).abs() < 0.01, "{total}");
    }

    #[test]
    fn line_through_circle() {
        let c = [Curve::Arc { c: Vec2::ZERO, r: 5.0, start: 0.0, sweep: TAU }, l(-10., 0., 10., 0.)];
        let b = find_boundary(&c, vec2(0., 2.), 1e-6).unwrap();
        assert!((area(&b[0]) - 12.5 * PI).abs() < 0.01);
    }
}
