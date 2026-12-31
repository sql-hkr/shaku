//! What is connected to what.
use crate::*;
use std::collections::HashMap;

/// Wires and symbol pins at the same potential.
#[derive(Debug, Default)]
pub struct Net {
    pub wires: Vec<Id>,
    /// (insert, pin index)
    pub pins: Vec<(Id, usize)>,
}

struct Uf(Vec<usize>);
impl Uf {
    fn find(&mut self, i: usize) -> usize {
        let mut r = i;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut i = i;
        while self.0[i] != r {
            i = std::mem::replace(&mut self.0[i], r);
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

pub fn is_wire(doc: &Document, e: &Entity) -> bool {
    on_layer(doc, e, WIRE_LAYER) && matches!(e.kind, Kind::Line { .. } | Kind::Polyline(_))
}

/// Connection tolerance: a fraction of a paper millimetre.
pub fn tolerance(doc: &Document) -> f64 {
    0.05 * doc.settings().scale
}

fn on_wire(segs: &[(Vec2, Vec2)], p: Vec2, tol: f64) -> bool {
    segs.iter().any(|(a, b)| geom::dist_to_segment(p, *a, *b) <= tol)
}

/// Wires touch when an end of one lies on the other, when a junction dot sits on
/// both, or through a pin. Lines that merely cross are not connected.
pub fn nets(doc: &Document) -> Vec<Net> {
    let tol = tolerance(doc);
    #[allow(clippy::type_complexity)]
    let mut wires: Vec<(Id, Vec<(Vec2, Vec2)>, BBox)> = vec![];
    let mut points: Vec<(Vec2, Option<(Id, usize)>)> = vec![];
    for (id, e) in doc.iter() {
        if is_wire(doc, e) {
            let s = segments(&e.kind);
            if let (Some(a), Some(b)) = (s.first(), s.last()) {
                points.push((a.0, None));
                points.push((b.1, None));
                wires.push((id, s, e.kind.bbox().grow(tol)));
            }
        } else if let Kind::Insert(i) = &e.kind {
            points.extend(doc.pins_of(i).into_iter().enumerate().map(|(n, p)| (p, Some((id, n)))));
        }
    }
    // One element per wire, then one per point.
    let nw = wires.len();
    let mut uf = Uf((0..nw + points.len()).collect());
    let near = near::Near::new(wires.iter().enumerate().map(|(w, x)| (x.2, w)).collect());
    for (k, (p, _)) in points.iter().enumerate() {
        for w in near.at(&BBox { min: *p, max: *p }) {
            if on_wire(&wires[*w].1, *p, tol) {
                uf.union(*w, nw + k);
            }
        }
    }
    // Pins placed directly on each other.
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let cell = tol * 2.0;
    for (k, (p, pin)) in points.iter().enumerate() {
        if pin.is_none() {
            continue;
        }
        let (x, y) = ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &o in grid.get(&(x.saturating_add(dx), y.saturating_add(dy))).into_iter().flatten() {
                    if points[o].0.near(*p, tol) {
                        uf.union(nw + o, nw + k);
                    }
                }
            }
        }
        grid.entry((x, y)).or_default().push(k);
    }
    let mut out: HashMap<usize, Net> = HashMap::new();
    for (w, wire) in wires.iter().enumerate() {
        out.entry(uf.find(w)).or_default().wires.push(wire.0);
    }
    for (k, (_, pin)) in points.iter().enumerate() {
        if let Some(pin) = pin {
            out.entry(uf.find(nw + k)).or_default().pins.push(*pin);
        }
    }
    let mut v: Vec<(usize, Net)> = out.into_iter().filter(|(_, n)| !n.wires.is_empty()).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Dots needed where the ends of `new` meet the middle of a wire, or where a
/// wire end meets the middle of `new`.
pub fn missing_junctions(doc: &Document, new: Id) -> Vec<Vec2> {
    let tol = tolerance(doc);
    let Some(e) = doc.get(new) else { return vec![] };
    let mine = segments(&e.kind);
    let ends = |s: &[(Vec2, Vec2)]| [s[0].0, s[s.len() - 1].1];
    if mine.is_empty() {
        return vec![];
    }
    let mut out: Vec<Vec2> = vec![];
    let mut add = |p: Vec2| {
        let exists = doc.iter().any(|(_, e)| matches!(&e.kind, Kind::Insert(i) if &*i.block == "JUNCTION" && i.pos.near(p, tol)));
        if !exists && !out.iter().any(|q| q.near(p, tol)) {
            out.push(p);
        }
    };
    let mut touching = [0; 2];
    for (id, o) in doc.iter() {
        if id == new || !is_wire(doc, o) {
            continue;
        }
        let theirs = segments(&o.kind);
        if theirs.is_empty() {
            continue;
        }
        let oe = ends(&theirs);
        for (n, p) in ends(&mine).into_iter().enumerate() {
            if on_wire(&theirs, p, tol) {
                if oe.iter().any(|q| q.near(p, tol)) {
                    // Two ends make a corner, three make a branch.
                    touching[n] += 1;
                    if touching[n] >= 2 {
                        add(p);
                    }
                } else {
                    add(p);
                }
            }
        }
        for p in oe {
            if on_wire(&mine, p, tol) && !ends(&mine).iter().any(|q| q.near(p, tol)) {
                add(p);
            }
        }
    }
    out
}
