//! Doors and windows: find the wall at a point, open both of its faces and close the sides.
use crate::entity::Kind;
use crate::geom::{Vec2, dist_to_segment};
use crate::{Curve, Document, Entity, Id, Props, edit};
use std::sync::Arc;

/// The two faces of a straight wall around a point.
#[derive(Clone, Debug)]
pub struct Wall {
    /// On the middle line.
    pub at: Vec2,
    /// Along the wall, and to its left.
    pub along: Vec2,
    pub across: Vec2,
    pub thickness: f64,
    pub props: Props,
}

#[derive(Debug, PartialEq)]
pub enum Trouble {
    NoWall,
    /// How much straight wall there is on the two sides of the point.
    Short(f64, f64),
}

/// Walls are at most this thick, in millimetres.
const THICKEST: f64 = 600.0;

struct Face {
    a: Vec2,
    b: Vec2,
    id: Id,
}

fn faces(doc: &Document) -> impl Iterator<Item = Face> {
    let straight = |k: &Kind| matches!(k, Kind::Line { .. } | Kind::Polyline(_));
    doc.iter().filter(move |(i, e)| straight(&e.kind) && doc.is_editable(*i, e)).flat_map(|(id, e)| {
        e.kind.curves().into_iter().filter_map(move |c| if let Curve::Line { a, b } = c { (a.dist(b) > 1e-6).then_some(Face { a, b, id }) } else { None })
    })
}

/// The wall `p` lies on or next to, with room for an opening of this width.
pub fn wall_at(doc: &Document, p: Vec2, width: f64) -> Result<Wall, Trouble> {
    let all: Vec<Face> = faces(doc).collect();
    let mut near: Vec<(f64, &Face)> = all.iter().map(|f| (dist_to_segment(p, f.a, f.b), f)).filter(|x| x.0 <= THICKEST).collect();
    near.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut short = None;
    // Two lines facing each other make a wall; the thinnest such pair with p in it, or p on its edge.
    let mut best: Option<(f64, Wall)> = None;
    for (i, (_, f)) in near.iter().enumerate() {
        let u = (f.b - f.a).unit();
        for (_, g) in &near[i + 1..] {
            if (g.b - g.a).unit().cross(u).abs() > 1e-6 {
                continue;
            }
            let n = u.perp();
            let (df, dg) = ((f.a - p).dot(n), (g.a - p).dot(n));
            let thick = (df - dg).abs();
            let eps = 1e-3;
            if !(1.0..=THICKEST).contains(&thick) || df.min(dg) > eps || df.max(dg) < -eps || best.as_ref().is_some_and(|b| b.0 <= thick + eps) {
                continue;
            }
            let span = |x: &Face| {
                let (s, t) = ((x.a - p).dot(u), (x.b - p).dot(u));
                (s.min(t), s.max(t))
            };
            let ((a, b), (c, d)) = (span(f), span(g));
            let (from, to) = (a.max(c), b.min(d));
            if from > 0.0 || to < 0.0 {
                continue;
            }
            if from > -width / 2.0 + eps || to < width / 2.0 - eps {
                short = Some(Trouble::Short(-from, to));
                continue;
            }
            // East or north rather than west or south, however the lines were drawn.
            let along = if u.x < -1e-9 || (u.x.abs() <= 1e-9 && u.y < 0.0) { -u } else { u };
            let props = doc.get(f.id).map(|e| e.props.clone()).unwrap_or_default();
            best = Some((thick, Wall { at: p + n * ((df + dg) / 2.0), along, across: along.perp(), thickness: thick, props }));
        }
    }
    best.map(|b| b.1).ok_or(short.unwrap_or(Trouble::NoWall))
}

/// Cut the wall open and close its sides.
pub fn open(doc: &mut Document, w: &Wall, width: f64) {
    let (h, t) = (w.along * (width / 2.0), w.across * (w.thickness / 2.0));
    for side in [t, -t] {
        cut(doc, w.at + side - h, w.at + side + h);
    }
    for end in [h, -h] {
        doc.insert(Entity { props: w.props.clone(), kind: Kind::Line { a: w.at + end - t, b: w.at + end + t } });
    }
}

fn cut(doc: &mut Document, p: Vec2, q: Vec2) {
    let on = |f: &Face| dist_to_segment(p, f.a, f.b) < 1e-3 && dist_to_segment(q, f.a, f.b) < 1e-3;
    let Some(id) = faces(doc).find(on).map(|f| f.id) else { return };
    let Some(e) = doc.get(id).map(Arc::clone) else { return };
    let len = |k: &Kind| k.curves().iter().map(Curve::length).sum::<f64>();
    // On a closed line the order of the points says which part goes: the short one here.
    let left = |v: &Vec<Kind>| v.iter().map(len).sum::<f64>();
    let parts = [(p, q), (q, p)].into_iter().filter_map(|(p, q)| edit::break_at(&e.kind, p, q)).max_by(|a, b| left(a).total_cmp(&left(b)));
    if let Some(parts) = parts {
        doc.remove(id);
        for kind in parts {
            doc.insert(Entity { props: e.props.clone(), kind });
        }
    }
}

/// A leaf and the quarter circle it sweeps. `swing` and `hinge` are directions, taken as far as
/// they say something: across the wall and along it.
pub fn door(w: &Wall, width: f64, swing: Vec2, hinge: Vec2) -> [Kind; 2] {
    let out = if w.across.dot(swing) >= 0.0 { w.across } else { -w.across };
    let end = if w.along.dot(hinge) > 0.0 { w.along } else { -w.along };
    let face = w.at + out * (w.thickness / 2.0);
    let (post, jamb) = (face + end * (width / 2.0), face - end * (width / 2.0));
    let (start, to) = ((jamb - post).angle(), out.angle());
    // The curve turns either way, the object only counter-clockwise.
    let arc = Curve::Arc { c: post, r: width, start, sweep: crate::geom::signed_angle(to - start) };
    [Kind::Line { a: post, b: post + out * width }, arc.into()]
}

/// Two sliding panes in their frame.
pub fn window(w: &Wall, width: f64) -> [Kind; 4] {
    let (h, t) = (w.along * (width / 2.0), w.across * (w.thickness / 2.0));
    let lap = w.along * (width / 40.0);
    let line = |a: Vec2, b: Vec2| Kind::Line { a: w.at + a, b: w.at + b };
    [line(t - h, t + h), line(-t - h, h - t), line(t * 0.3 - h, t * 0.3 + lap), line(-t * 0.3 - lap, h - t * 0.3)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Polyline, vec2};

    fn room() -> Document {
        let mut d = Document::new();
        for m in [75.0, -75.0] {
            let b = crate::BBox::new(vec2(m, m), vec2(4000.0 - m, 3000.0 - m));
            d.add(Kind::Polyline(Polyline::new(b.corners(), true)));
        }
        d
    }
    fn length(d: &Document) -> f64 {
        d.iter().flat_map(|(_, e)| e.kind.curves()).map(|c| c.length()).sum()
    }

    #[test]
    fn opens_both_faces() {
        // On the middle, on a face, and on each side of the room.
        for p in [vec2(2000., 0.), vec2(2000., 75.), vec2(2000., -75.), vec2(2000., 3000.), vec2(0., 1500.), vec2(4000., 1500.)] {
            let mut d = room();
            let before = length(&d);
            let w = wall_at(&d, p, 800.0).unwrap();
            assert!((w.thickness - 150.0).abs() < 1e-9, "{p:?}: {w:?}");
            open(&mut d, &w, 800.0);
            assert!((length(&d) - (before - 1600.0 + 300.0)).abs() < 1e-6, "{p:?}");
        }
    }

    #[test]
    fn a_door_swings_where_told() {
        let d = room();
        let w = wall_at(&d, vec2(2000., 0.), 800.0).unwrap();
        for (swing, hinge, tip, x) in [(vec2(0., 1.), vec2(-1., 0.), 875.0f64, 1600.0), (vec2(0., -1.), vec2(1., 0.), -875.0, 2400.0)] {
            let [leaf, arc] = door(&w, 800.0, swing, hinge);
            let Kind::Line { a, b } = leaf else { panic!() };
            assert!(a.near(vec2(x, tip.signum() * 75.0), 1e-9) && b.near(vec2(x, tip), 1e-9), "{a:?} {b:?}");
            let c = &arc.curves()[0];
            assert!(c.end().near(b, 1e-6) && c.start().near(vec2(4000. - x, a.y), 1e-6));
            assert!((c.length() - 800.0 * std::f64::consts::FRAC_PI_2).abs() < 1e-6);
        }
    }

    #[test]
    fn doors_are_sound_in_every_direction() {
        let d = room();
        for (p, along) in [(vec2(2000., 0.), vec2(1., 0.)), (vec2(0., 1500.), vec2(0., 1.))] {
            let w = wall_at(&d, p, 800.0).unwrap();
            for (s, h) in [(1., 1.), (1., -1.), (-1., 1.), (-1., -1.)] {
                let [leaf, arc] = door(&w, 800.0, along.perp() * s, along * h);
                let Kind::Line { b, .. } = leaf else { panic!() };
                let c = &arc.curves()[0];
                assert!(leaf.is_valid() && arc.is_valid(), "{arc:?}");
                assert!(c.start().near(b, 1e-6) || c.end().near(b, 1e-6), "{arc:?}");
            }
        }
    }

    #[test]
    fn says_what_is_wrong() {
        let d = room();
        assert_eq!(wall_at(&d, vec2(2000., 1500.), 800.0).unwrap_err(), Trouble::NoWall);
        assert!(matches!(wall_at(&d, vec2(300., 0.), 800.0), Err(Trouble::Short(a, _)) if (a - 225.0).abs() < 1e-6));
    }
}
