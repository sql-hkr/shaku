//! Vectors, bounding boxes and affine transforms.
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

/// Length tolerance in drawing units (mm).
pub const EPS: f64 = 1e-9;
/// How far XLINE and RAY go. Far enough for a drawing, near enough for exact intersections.
pub const REACH: f64 = 1e7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

pub const fn vec2(x: f64, y: f64) -> Vec2 {
    Vec2 { x, y }
}

impl Vec2 {
    pub const ZERO: Vec2 = vec2(0.0, 0.0);
    /// Exactly level or upright for multiples of 90°.
    pub fn polar(angle: f64, len: f64) -> Vec2 {
        let (s, c) = angle.sin_cos();
        let clean = |v: f64| if v.abs() < 1e-15 { 0.0 } else { v };
        vec2(clean(c) * len, clean(s) * len)
    }
    pub fn dot(self, o: Vec2) -> f64 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: Vec2) -> f64 {
        self.x * o.y - self.y * o.x
    }
    pub fn len2(self) -> f64 {
        self.dot(self)
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn dist(self, o: Vec2) -> f64 {
        (self - o).len()
    }
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }
    /// Counter-clockwise perpendicular.
    pub fn perp(self) -> Vec2 {
        vec2(-self.y, self.x)
    }
    /// Unit vector; the zero vector stays zero.
    pub fn unit(self) -> Vec2 {
        let l = self.len();
        if l < 1e-300 { Vec2::ZERO } else { self / l }
    }
    pub fn lerp(self, o: Vec2, t: f64) -> Vec2 {
        self + (o - self) * t
    }
    pub fn mid(self, o: Vec2) -> Vec2 {
        self.lerp(o, 0.5)
    }
    pub fn rotate(self, a: f64) -> Vec2 {
        let (s, c) = a.sin_cos();
        vec2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    pub fn near(self, o: Vec2, tol: f64) -> bool {
        self.dist(o) <= tol
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        vec2(self.x + o.x, self.y + o.y)
    }
}
impl AddAssign for Vec2 {
    fn add_assign(&mut self, o: Vec2) {
        *self = *self + o;
    }
}
impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        vec2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f64> for Vec2 {
    type Output = Vec2;
    fn mul(self, k: f64) -> Vec2 {
        vec2(self.x * k, self.y * k)
    }
}
impl Div<f64> for Vec2 {
    type Output = Vec2;
    fn div(self, k: f64) -> Vec2 {
        vec2(self.x / k, self.y / k)
    }
}
impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        vec2(-self.x, -self.y)
    }
}

/// Normalise to `[0, 2π)`.
pub fn norm_angle(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// Normalise to `(-π, π]`.
pub fn signed_angle(a: f64) -> f64 {
    let r = norm_angle(a);
    if r > PI { r - TAU } else { r }
}

/// Angle that keeps text upright (never upside down).
pub fn readable_angle(a: f64) -> f64 {
    let r = signed_angle(a);
    if r > PI / 2.0 + 1e-6 {
        r - PI
    } else if r <= -PI / 2.0 + 1e-6 {
        r + PI
    } else {
        r
    }
}

pub fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let l2 = d.len2();
    let t = if l2 < 1e-300 { 0.0 } else { ((p - a).dot(d) / l2).clamp(0.0, 1.0) };
    p.dist(a + d * t)
}

/// Even-odd point in polygon test over several loops.
pub fn point_in_loops(p: Vec2, loops: &[Vec<Vec2>]) -> bool {
    let mut inside = false;
    for l in loops {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                inside = !inside;
            }
        }
    }
    inside
}

pub fn signed_area(pts: &[Vec2]) -> f64 {
    let mut s = 0.0;
    let Some(&o) = pts.first() else { return 0.0 };
    for i in 0..pts.len() {
        s += (pts[i] - o).cross(pts[(i + 1) % pts.len()] - o);
    }
    s / 2.0
}

/// Circle through three points, `None` when they are collinear.
pub fn circle_3p(a: Vec2, b: Vec2, c: Vec2) -> Option<(Vec2, f64)> {
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.cross(v);
    if d.abs() < 1e-12 * (u.len() * v.len()).max(1e-300) {
        return None;
    }
    let (u2, v2) = (u.len2(), v.len2());
    let o = vec2(v.y * u2 - u.y * v2, u.x * v2 - v.x * u2) / d;
    Some((a + o, o.len()))
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BBox {
    pub min: Vec2,
    pub max: Vec2,
}

impl BBox {
    pub const EMPTY: BBox = BBox {
        min: vec2(f64::INFINITY, f64::INFINITY),
        max: vec2(f64::NEG_INFINITY, f64::NEG_INFINITY),
    };
    pub fn new(a: Vec2, b: Vec2) -> BBox {
        BBox { min: vec2(a.x.min(b.x), a.y.min(b.y)), max: vec2(a.x.max(b.x), a.y.max(b.y)) }
    }
    pub fn of(pts: impl IntoIterator<Item = Vec2>) -> BBox {
        let mut b = BBox::EMPTY;
        for p in pts {
            b.add(p);
        }
        b
    }
    pub fn is_empty(&self) -> bool {
        !(self.min.x <= self.max.x && self.min.y <= self.max.y)
    }
    pub fn add(&mut self, p: Vec2) {
        self.min = vec2(self.min.x.min(p.x), self.min.y.min(p.y));
        self.max = vec2(self.max.x.max(p.x), self.max.y.max(p.y));
    }
    pub fn union(&self, o: &BBox) -> BBox {
        BBox {
            min: vec2(self.min.x.min(o.min.x), self.min.y.min(o.min.y)),
            max: vec2(self.max.x.max(o.max.x), self.max.y.max(o.max.y)),
        }
    }
    pub fn grow(&self, d: f64) -> BBox {
        BBox { min: self.min - vec2(d, d), max: self.max + vec2(d, d) }
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }
    pub fn contains_box(&self, o: &BBox) -> bool {
        self.contains(o.min) && self.contains(o.max)
    }
    pub fn intersects(&self, o: &BBox) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
    /// What both have; empty if they do not touch.
    pub fn common(&self, o: &BBox) -> BBox {
        let b = BBox { min: vec2(self.min.x.max(o.min.x), self.min.y.max(o.min.y)), max: vec2(self.max.x.min(o.max.x), self.max.y.min(o.max.y)) };
        if b.min.x > b.max.x || b.min.y > b.max.y { BBox::EMPTY } else { b }
    }
    pub fn center(&self) -> Vec2 {
        self.min.mid(self.max)
    }
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }
    pub fn corners(&self) -> [Vec2; 4] {
        [self.min, vec2(self.max.x, self.min.y), self.max, vec2(self.min.x, self.max.y)]
    }
    /// The part of a line inside the box. An end inside comes back unchanged.
    pub fn clip(&self, a: Vec2, b: Vec2) -> Option<(Vec2, Vec2)> {
        let d = b - a;
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for (p, q) in [(-d.x, a.x - self.min.x), (d.x, self.max.x - a.x), (-d.y, a.y - self.min.y), (d.y, self.max.y - a.y)] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else if p < 0.0 {
                from = from.max(q / p);
            } else {
                to = to.min(q / p);
            }
        }
        let at = |t: f64| if t <= 0.0 { a } else if t >= 1.0 { b } else { a + d * t };
        (from < to).then(|| (at(from), at(to)))
    }
    /// The box of something without end, which says nothing about how large a drawing is.
    pub fn is_endless(&self) -> bool {
        let s = self.size();
        s.x.max(s.y) > REACH / 2.0
    }
    /// Does the segment touch the box?
    pub fn hits_segment(&self, a: Vec2, b: Vec2) -> bool {
        // Liang–Barsky clipping.
        let d = b - a;
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [
            (-d.x, a.x - self.min.x),
            (d.x, self.max.x - a.x),
            (-d.y, a.y - self.min.y),
            (d.y, self.max.y - a.y),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else if p < 0.0 {
                t0 = t0.max(q / p);
            } else {
                t1 = t1.min(q / p);
            }
        }
        t0 <= t1
    }
}

/// Affine map `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Transform {
    pub const IDENTITY: Transform = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    pub fn translate(v: Vec2) -> Self {
        Transform { e: v.x, f: v.y, ..Self::IDENTITY }
    }
    pub fn scale(x: f64, y: f64) -> Self {
        Transform { a: x, d: y, ..Self::IDENTITY }
    }
    pub fn rotate(a: f64) -> Self {
        let (s, c) = a.sin_cos();
        Transform { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    /// Apply `self` first, then `next`.
    pub fn then(self, n: Transform) -> Self {
        Transform {
            a: n.a * self.a + n.c * self.b,
            b: n.b * self.a + n.d * self.b,
            c: n.a * self.c + n.c * self.d,
            d: n.b * self.c + n.d * self.d,
            e: n.a * self.e + n.c * self.f + n.e,
            f: n.b * self.e + n.d * self.f + n.f,
        }
    }
    pub fn about(self, p: Vec2) -> Self {
        Self::translate(-p).then(self).then(Self::translate(p))
    }
    pub fn mirror(p: Vec2, q: Vec2) -> Self {
        let a = (q - p).angle();
        Self::rotate(-a).then(Self::scale(1.0, -1.0)).then(Self::rotate(a)).about(p)
    }
    pub fn apply(&self, p: Vec2) -> Vec2 {
        vec2(self.a * p.x + self.c * p.y + self.e, self.b * p.x + self.d * p.y + self.f)
    }
    /// Apply to a direction (no translation).
    pub fn dir(&self, p: Vec2) -> Vec2 {
        vec2(self.a * p.x + self.c * p.y, self.b * p.x + self.d * p.y)
    }
    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }
    /// Uniform scale factor (geometric mean for non-uniform maps).
    pub fn scale_factor(&self) -> f64 {
        self.det().abs().sqrt()
    }
    /// Rotation, reflection and uniform scale only?
    pub fn is_similarity(&self) -> bool {
        let (u, v) = (vec2(self.a, self.b), vec2(self.c, self.d));
        let s = u.len().max(v.len());
        (u.len() - v.len()).abs() <= 1e-9 * s && u.dot(v).abs() <= 1e-9 * s * s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_compose() {
        let t = Transform::rotate(PI / 2.0).about(vec2(1.0, 1.0));
        assert!(t.apply(vec2(2.0, 1.0)).near(vec2(1.0, 2.0), 1e-12));
        let m = Transform::mirror(vec2(0.0, 0.0), vec2(0.0, 5.0));
        assert!(m.apply(vec2(3.0, 4.0)).near(vec2(-3.0, 4.0), 1e-12));
        assert!(m.det() < 0.0 && m.is_similarity());
    }

    #[test]
    fn three_point_circle() {
        let (c, r) = circle_3p(vec2(5.0, 0.0), vec2(0.0, 5.0), vec2(-5.0, 0.0)).unwrap();
        assert!(c.near(Vec2::ZERO, 1e-9) && (r - 5.0).abs() < 1e-9);
        assert!(circle_3p(Vec2::ZERO, vec2(1.0, 1.0), vec2(2.0, 2.0)).is_none());
    }

    #[test]
    fn readable_angles() {
        assert!((readable_angle(PI) - 0.0).abs() < 1e-9);
        assert!((readable_angle(-PI / 2.0) - PI / 2.0).abs() < 1e-9);
        assert!((readable_angle(PI / 2.0) - PI / 2.0).abs() < 1e-9);
    }

    #[test]
    fn segment_box() {
        let b = BBox::new(vec2(0.0, 0.0), vec2(1.0, 1.0));
        assert!(b.hits_segment(vec2(-1.0, 0.5), vec2(2.0, 0.5)));
        assert!(!b.hits_segment(vec2(-1.0, 0.5), vec2(0.5, 2.5)));
    }
}
