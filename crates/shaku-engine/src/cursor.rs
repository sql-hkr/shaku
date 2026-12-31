//! A cursor without a mouse, for programs that draw: a point and a direction that stay where they
//! were put, whatever is drawn meanwhile. `^` tells points from there: `^100,20` is 100 ahead and
//! 20 to the left, `^F` the next object ahead.
use crate::i18n::Msg;
use crate::{input, m, refs};
use serde::{Deserialize, Serialize};
use shaku_core::*;
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cursor {
    pub at: Vec2,
    /// Direction in radians.
    pub angle: f64,
}

/// Closer than this is the same place.
const NEAR: f64 = 1e-6;

impl Cursor {
    /// What stands behind `^`.
    pub fn point(&self, doc: &Document, s: &str) -> Result<Vec2, Msg> {
        let turn = match s.to_uppercase().as_str() {
            "" => return Ok(self.at),
            "F" => 0.0,
            "L" => FRAC_PI_2,
            "B" => PI,
            "R" => -FRAC_PI_2,
            _ => {
                let p = if input::is_point(s) { input::point(s, None) } else { input::number(s).map(|d| vec2(d, 0.0)) };
                return p.filter(|_| !s.starts_with('@')).map(|p| self.at + p.rotate(self.angle)).ok_or_else(|| m!("Not a point: {}", format!("^{s}")));
            }
        };
        match self.next(doc, turn) {
            Some((d, _)) => Ok(self.at + Vec2::polar(self.angle + turn, d)),
            None => Err(m!("There is nothing in that direction")),
        }
    }

    /// Distance to the next line in a direction, and whose it is.
    pub fn next(&self, doc: &Document, turn: f64) -> Option<(f64, Id)> {
        let all = doc.extents();
        if all.is_empty() {
            return None;
        }
        let far = all.min.dist(all.max) + all.center().dist(self.at) + 1.0;
        let end = self.at + Vec2::polar(self.angle + turn, far);
        let (ray, path) = (Curve::Line { a: self.at, b: end }, BBox::new(self.at, end).grow(NEAR));
        let hits = things(doc).filter(|(_, e)| doc.bbox_of(&e.kind).intersects(&path)).flat_map(|(i, e)| {
            let v: Vec<(f64, Id)> = doc.curves_of(e).iter().flat_map(|c| ray.intersect(c)).map(|h| (h.p.dist(self.at), i)).collect();
            v
        });
        hits.filter(|h| h.0 > NEAR).min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Where it is, what it touches, and what is around it.
    pub fn describe(&self, doc: &Document) -> String {
        let mut out = m!("Cursor {}, heading {}°", input::fmt_point(self.at), input::fmt(geom::norm_angle(self.angle).to_degrees())).to_string();
        let on: Vec<String> = things(doc)
            .filter(|(_, e)| doc.bbox_of(&e.kind).grow(NEAR).contains(self.at) && doc.curves_of(e).iter().any(|c| c.project(self.at).1.near(self.at, NEAR)))
            .take(6)
            .map(|(i, _)| format!("#{i}"))
            .collect();
        if !on.is_empty() {
            out += &format!("; {} {}", m!("on"), on.join(" "));
        }
        for (name, turn) in [(m!("ahead"), 0.0), (m!("to the left"), FRAC_PI_2), (m!("behind"), PI), (m!("to the right"), -FRAC_PI_2)] {
            if let Some((d, i)) = self.next(doc, turn) {
                out += &format!("; {name} {} #{i}", input::fmt(d));
            }
        }
        out
    }

    /// The surroundings worth a look.
    pub fn around(&self, doc: &Document) -> BBox {
        let r = 60.0 * doc.settings().scale;
        BBox::new(self.at - vec2(r, r), self.at + vec2(r, r))
    }

    /// An arrow head with its tip at the place.
    pub fn arrow(&self, size: f64) -> [Vec2; 4] {
        [(0.0, 0.0), (-1.0, 0.42), (-0.72, 0.0), (-1.0, -0.42)].map(|(x, y)| self.at + (vec2(x, y) * size).rotate(self.angle))
    }
}

/// What one can bump into: not texts, dimensions and the lines of hatches.
fn things(doc: &Document) -> impl Iterator<Item = (Id, &Entity)> {
    let solid = |e: &Entity| !matches!(e.kind, Kind::Hatch(_) | Kind::Text(_) | Kind::Dimension(_) | Kind::Image(_) | Kind::Point { .. });
    doc.iter().filter(move |(i, e)| doc.is_visible(*i, e) && solid(e)).map(|(i, e)| (i, &**e))
}

/// Text that begins with `^`, as a point.
pub(crate) fn from(cursor: Option<Cursor>, doc: &Document, names: &refs::Names, s: &str) -> Option<Result<Vec2, Msg>> {
    let s = s.strip_prefix('^')?;
    Some(refs::expand(doc, names, s).and_then(|e| cursor.unwrap_or_default().point(doc, e.as_deref().unwrap_or(s))))
}
