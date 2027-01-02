//! Object snaps.
use crate::curve::{Curve, on_sweep};
use crate::document::Document;
use crate::entity::Kind;
use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapKind {
    End,
    Mid,
    Center,
    Node,
    Quadrant,
    Intersection,
    Insertion,
    Perpendicular,
    Tangent,
    Nearest,
}

impl SnapKind {
    pub const ALL: [SnapKind; 10] = [
        SnapKind::End,
        SnapKind::Mid,
        SnapKind::Center,
        SnapKind::Node,
        SnapKind::Quadrant,
        SnapKind::Intersection,
        SnapKind::Insertion,
        SnapKind::Perpendicular,
        SnapKind::Tangent,
        SnapKind::Nearest,
    ];
    /// Translation key.
    pub fn key(self) -> &'static str {
        match self {
            SnapKind::End => "Endpoint",
            SnapKind::Mid => "Midpoint",
            SnapKind::Center => "Center",
            SnapKind::Node => "Node",
            SnapKind::Quadrant => "Quadrant",
            SnapKind::Intersection => "Intersection",
            SnapKind::Insertion => "Insertion",
            SnapKind::Perpendicular => "Perpendicular",
            SnapKind::Tangent => "Tangent",
            SnapKind::Nearest => "Nearest",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapModes(pub u16);

impl Default for SnapModes {
    fn default() -> Self {
        let mut m = SnapModes(0);
        for k in &SnapKind::ALL[..6] {
            m.set(*k, true);
        }
        m
    }
}

impl SnapModes {
    pub fn has(self, k: SnapKind) -> bool {
        self.0 & (1 << k as u16) != 0
    }
    pub fn set(&mut self, k: SnapKind, on: bool) {
        if on { self.0 |= 1 << k as u16 } else { self.0 &= !(1 << k as u16) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Snap {
    pub kind: SnapKind,
    pub p: Vec2,
}

/// Best snap within `r` of the cursor. `base` is the previous point, needed by
/// the perpendicular and tangent snaps; `extra` holds points of the running command.
pub fn find(doc: &Document, cur: Vec2, r: f64, modes: SnapModes, base: Option<Vec2>, extra: &[Vec2]) -> Option<Snap> {
    search(doc, cur, r, modes, base, extra, false)
}

/// The snap somebody has asked for by name. If there is none near, it is that of the object pointed at,
/// however far away: the centre of a circle touched on its edge, the foot on a line touched anywhere.
pub fn asked(doc: &Document, cur: Vec2, r: f64, kind: SnapKind, base: Option<Vec2>) -> Option<Snap> {
    let mut m = SnapModes(0);
    m.set(kind, true);
    search(doc, cur, r * 3.0, m, base, &[], false).or_else(|| search(doc, cur, r, m, base, &[], true))
}

fn search(doc: &Document, cur: Vec2, r: f64, modes: SnapModes, base: Option<Vec2>, extra: &[Vec2], far: bool) -> Option<Snap> {
    let (around, r) = doc.around(cur, r);
    let reach = if far { f64::INFINITY } else { r };
    let mut best: Option<(f64, Snap)> = None;
    let mut offer = |kind: SnapKind, p: Vec2| {
        if !modes.has(kind) {
            return;
        }
        let d = p.dist(cur);
        if d > reach {
            return;
        }
        // Weaker snaps only win when nothing better is in reach.
        let score = d + match kind {
            SnapKind::Nearest => 10.0 * r,
            SnapKind::Perpendicular | SnapKind::Tangent => 2.0 * r,
            SnapKind::Center => 0.3 * r,
            _ => 0.0,
        };
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, Snap { kind, p }));
        }
    };
    for p in extra {
        offer(SnapKind::End, *p);
    }
    let mut near: Vec<Curve> = vec![];
    for id in around {
        let Some(e) = doc.get(id) else { continue };
        if !doc.is_visible(id, e) {
            continue;
        }
        let bb = doc.bbox_of(&e.kind);
        if !bb.grow(r).contains(cur) {
            // The centre of a flat arc lies outside of its box.
            if let Kind::Arc { c, .. } | Kind::Ellipse { c, .. } = &e.kind
                && cur.near(*c, r)
            {
                offer(SnapKind::Center, *c);
            }
            continue;
        }
        let parts = match &e.kind {
            Kind::Insert(_) | Kind::Dimension(_) | Kind::Image(_) => doc.expand(e),
            _ => vec![e.as_ref().clone()],
        };
        for part in &parts {
            match &part.kind {
                Kind::Point { p } => offer(SnapKind::Node, *p),
                Kind::Text(t) => offer(SnapKind::Insertion, t.pos),
                k => {
                    for c in k.curves() {
                        if far && c.project(cur).1.dist(cur) > r {
                            continue;
                        }
                        candidates(&c, cur, reach, base, &mut offer);
                        if near.len() < 400 && c.bbox().grow(r).contains(cur) && c.project(cur).1.dist(cur) <= r * 1.5 {
                            near.push(c);
                        }
                    }
                }
            }
        }
        if let Kind::Insert(i) = &e.kind {
            offer(SnapKind::Insertion, i.pos);
            for p in doc.pins_of(i) {
                offer(SnapKind::Node, p);
            }
        }
    }
    if modes.has(SnapKind::Intersection) && !far {
        for i in 0..near.len() {
            for j in i + 1..near.len() {
                for h in near[i].intersect(&near[j]) {
                    offer(SnapKind::Intersection, h.p);
                }
            }
        }
    }
    best.map(|b| b.1)
}

fn candidates(c: &Curve, cur: Vec2, r: f64, base: Option<Vec2>, offer: &mut impl FnMut(SnapKind, Vec2)) {
    if !c.is_closed() {
        offer(SnapKind::End, c.start());
        offer(SnapKind::End, c.end());
        offer(SnapKind::Mid, c.point(0.5));
    }
    if let Curve::Arc { c: o, start, sweep, .. } | Curve::Ellipse { c: o, start, sweep, .. } = c {
        if cur.near(*o, r) {
            offer(SnapKind::Center, *o);
        }
        for i in 0..4 {
            if let Some(t) = on_sweep(i as f64 * FRAC_PI_2, *start, *sweep, 1e-9) {
                offer(SnapKind::Quadrant, c.point(t));
            }
        }
    }
    if let Some(b) = base {
        let foot = match c {
            Curve::Line { a, b: e } => {
                let d = *e - *a;
                (d.len2() > 1e-18).then(|| *a + d * ((b - *a).dot(d) / d.len2()))
            }
            Curve::Arc { c: o, r, .. } if !b.near(*o, 1e-9) => {
                let u = (b - *o).unit() * *r;
                Some(if cur.dist(*o + u) < cur.dist(*o - u) { *o + u } else { *o - u })
            }
            _ => Some(c.project(b).1),
        };
        if let Some(f) = foot {
            offer(SnapKind::Perpendicular, f);
        }
        if let Curve::Arc { c: o, r, start, sweep } = c {
            for t in tangent_points(b, *o, *r) {
                if on_sweep((t - *o).angle(), *start, *sweep, 1e-9).is_some() {
                    offer(SnapKind::Tangent, t);
                }
            }
        }
    }
    offer(SnapKind::Nearest, c.project(cur).1);
}

/// Where lines from `p` touch the circle.
pub fn tangent_points(p: Vec2, c: Vec2, r: f64) -> Vec<Vec2> {
    let d = p.dist(c);
    if d <= r {
        return vec![];
    }
    let (a, h) = ((p - c).angle(), (r / d).acos());
    [a + h, a - h].iter().map(|a| c + Vec2::polar(a.rem_euclid(TAU), r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centre_of_a_flat_arc() {
        let mut d = Document::new();
        d.add(Kind::Arc { c: vec2(0., 0.), r: 100., start: 1.4, sweep: 0.3 });
        let s = find(&d, vec2(0.5, 0.5), 1.0, SnapModes::default(), None, &[]).unwrap();
        assert_eq!((s.kind, s.p), (SnapKind::Center, Vec2::ZERO));
    }

    #[test]
    fn prefers_intersection_and_finds_perpendicular() {
        let mut d = Document::new();
        d.add(Kind::Line { a: vec2(0., 0.), b: vec2(10., 10.) });
        d.add(Kind::Line { a: vec2(0., 7.), b: vec2(10., 7.) });
        let s = find(&d, vec2(7.1, 7.2), 0.5, SnapModes::default(), None, &[]).unwrap();
        assert_eq!(s.kind, SnapKind::Intersection);
        assert!(s.p.near(vec2(7., 7.), 1e-9));
        let mut m = SnapModes(0);
        m.set(SnapKind::Perpendicular, true);
        let s = find(&d, vec2(3.1, 7.2), 0.5, m, Some(vec2(3., 1.)), &[]).unwrap();
        assert!(s.p.near(vec2(3., 7.), 1e-9));
    }

    #[test]
    fn hidden_layers_do_not_snap() {
        let mut d = Document::new();
        d.add(Kind::Point { p: vec2(0., 0.) });
        let cur = d.tables().current_layer;
        d.tables_mut().layers.get_mut(&cur).unwrap().visible = false;
        assert!(find(&d, Vec2::ZERO, 1.0, SnapModes(u16::MAX), None, &[]).is_none());
    }
}
