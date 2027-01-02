//! Drawing entities.
use crate::curve::Curve;
use crate::dimension::Dimension;
use crate::document::LayerId;
use crate::geom::*;
use crate::layout::Viewport;
use crate::picture::Image;
use crate::style::{Color, LinetypeRef};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Props {
    pub layer: LayerId,
    #[serde(default)]
    pub color: Color,
    #[serde(default)]
    pub linetype: LinetypeRef,
    /// Multiplier on the linetype pattern.
    #[serde(default = "one")]
    pub ltscale: f64,
    /// Line width on paper in 1/100 mm. `None` = by layer.
    #[serde(default)]
    pub weight: Option<u16>,
    /// Objects with one number are selected together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
}

fn one() -> f64 {
    1.0
}

impl Default for Props {
    fn default() -> Self {
        Props { layer: LayerId(0), color: Color::ByLayer, linetype: LinetypeRef::ByLayer, ltscale: 1.0, weight: None, group: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub props: Props,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PVertex {
    pub p: Vec2,
    /// tan(sweep / 4) of the segment that leaves this vertex.
    #[serde(default)]
    pub bulge: f64,
}

impl From<Vec2> for PVertex {
    fn from(p: Vec2) -> Self {
        PVertex { p, bulge: 0.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Polyline {
    pub verts: Vec<PVertex>,
    pub closed: bool,
    /// Constant width in drawing units (0 = hairline / line weight).
    #[serde(default)]
    pub width: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    #[default]
    Baseline,
    Bottom,
    Middle,
    Top,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub pos: Vec2,
    pub height: f64,
    #[serde(default)]
    pub rotation: f64,
    #[serde(default = "one")]
    pub width: f64,
    /// Extra advance per character, as a fraction of the height.
    #[serde(default)]
    pub spacing: f64,
    /// Jw_cad metrics: a full-width character is a `height`-sized cell and a
    /// half-width one takes half of it. Otherwise `height` is the capital height.
    #[serde(default)]
    pub cell: bool,
    #[serde(default)]
    pub halign: HAlign,
    #[serde(default)]
    pub valign: VAlign,
    pub content: String,
    /// Name of the attribute it becomes when a block is made of it; `content` is the default value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<Arc<str>>,
    /// What the file it came from says about its shape, for the program that made it. Shaku draws
    /// every text with the fonts it finds, in cells that do not depend on them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<Arc<TextFont>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextFont {
    pub name: Arc<str>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub bold: bool,
}

/// Size of the em square relative to the capital height.
pub const EM_PER_CAP: f64 = 4.0 / 3.0;
/// Distance between baselines relative to the em size.
pub const LINE_PITCH: f64 = 1.25;

/// Height of the baseline above the bottom of a Jw_cad character cell.
pub const CELL_DESCENT: f64 = 0.12;

pub fn is_wide(c: char) -> bool {
    let u = c as u32;
    u >= 0x1100 && !(0xFF61..=0xFF9F).contains(&u) && !(0x2000..=0x206F).contains(&u)
}

impl Text {
    pub fn new(pos: Vec2, height: f64, content: impl Into<String>) -> Text {
        Text {
            pos,
            height,
            rotation: 0.0,
            width: 1.0,
            spacing: 0.0,
            cell: false,
            halign: HAlign::Left,
            valign: VAlign::Baseline,
            content: content.into(),
            tag: None,
            font: None,
        }
    }
    pub fn em(&self) -> f64 {
        if self.cell { self.height } else { self.height * EM_PER_CAP }
    }
    /// Width of a character in em. Characters sit in full or half cells, so
    /// widths do not depend on the font; Shift_JIS programs give two bytes, and
    /// with them a full cell, to every character outside ASCII and kana.
    pub fn cell_width(&self, c: char) -> f64 {
        let wide = if self.cell { c as u32 >= 0x80 && !(0xFF61..=0xFF9F).contains(&(c as u32)) } else { is_wide(c) };
        if wide { 1.0 } else { 0.5 }
    }
    /// Width of a line.
    pub fn line_width(&self, line: &str) -> f64 {
        let em = self.em() * self.width;
        let n = line.chars().count() as f64;
        let w: f64 = line.chars().map(|c| self.cell_width(c)).sum();
        w * em + (n - 1.0).max(0.0) * self.spacing * self.height
    }
    /// The content with its lines broken so that they fit a width; 0 leaves them alone.
    pub fn wrapped(&self, width: f64) -> String {
        if width <= 0.0 {
            return self.content.clone();
        }
        let mut out: Vec<String> = vec![];
        for line in self.content.lines() {
            // Words stay whole; wide characters may part anywhere, except before a closing mark.
            let mut words: Vec<String> = vec![];
            let mut last = ' ';
            for c in line.chars() {
                let closing = "、。，．・）」』】〕ー！？,.)]!?%°".contains(c);
                let joined = closing || c == ' ' || (last != ' ' && !is_wide(c) && !is_wide(last)) || "（「『【〔".contains(last);
                match words.last_mut() {
                    Some(w) if joined => w.push(c),
                    _ => words.push(c.into()),
                }
                last = c;
            }
            let mut now = String::new();
            for w in words {
                if !now.is_empty() && self.line_width(format!("{now}{w}").trim_end()) > width * (1.0 + 1e-9) {
                    out.push(std::mem::take(&mut now).trim_end().into());
                }
                now.push_str(&w);
            }
            out.push(now);
        }
        out.join("\n")
    }
    /// Local box (before rotation) relative to `pos` for a given text width.
    pub fn local_box(&self, width: f64) -> BBox {
        let em = self.em();
        let lines = self.content.lines().count().max(1) as f64;
        let x0 = match self.halign {
            HAlign::Left => 0.0,
            HAlign::Center => -width / 2.0,
            HAlign::Right => -width,
        };
        let below = (lines - 1.0) * em * LINE_PITCH;
        let (y0, y1) = if self.cell { (0.0, em) } else { (0.0, self.height) };
        let dy = self.first_baseline();
        BBox { min: vec2(x0, dy + y0 - below), max: vec2(x0 + width, dy + y1) }
    }
    /// Baseline of the first line relative to `pos` (local y).
    pub fn first_baseline(&self) -> f64 {
        let em = self.em();
        let lines = self.content.lines().count().max(1) as f64;
        let below = (lines - 1.0) * em * LINE_PITCH;
        let top = if self.cell { em } else { self.height };
        match self.valign {
            VAlign::Baseline => 0.0,
            VAlign::Bottom => below,
            VAlign::Middle => (below - top) / 2.0,
            VAlign::Top => -top,
        }
    }
    /// One left-aligned single-line text per line, in the requested metrics.
    /// Used by formats that lack alignment or multi-line text.
    pub fn split_lines(&self, cell: bool) -> Vec<Text> {
        let em = self.em();
        let up = |d: f64| Vec2::polar(self.rotation + PI / 2.0, d);
        let shift = match (self.cell, cell) {
            (false, true) => -CELL_DESCENT * em,
            (true, false) => CELL_DESCENT * em,
            _ => 0.0,
        };
        let mut out = vec![];
        for (i, l) in self.content.lines().enumerate() {
            if l.trim().is_empty() {
                continue;
            }
            let x = match self.halign {
                HAlign::Left => 0.0,
                HAlign::Center => -self.line_width(l) / 2.0,
                HAlign::Right => -self.line_width(l),
            };
            let y = self.first_baseline() - i as f64 * em * LINE_PITCH + shift;
            let height = if cell { em } else { em / EM_PER_CAP };
            out.push(Text {
                pos: self.pos + Vec2::polar(self.rotation, x) + up(y),
                height,
                spacing: self.spacing * self.height / height,
                cell,
                halign: HAlign::Left,
                valign: VAlign::Baseline,
                content: l.into(),
                ..self.clone()
            });
        }
        out
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let w = self.content.lines().map(|l| self.line_width(l)).fold(0.0, f64::max);
        self.local_box(w).corners().map(|p| self.pos + p.rotate(self.rotation))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spline {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub ctrl: Vec<Vec2>,
    /// Empty for a non-rational spline.
    #[serde(default)]
    pub weights: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HatchFill {
    Solid,
    /// Covers what is below, as WIPEOUT does.
    Mask,
    Pattern { name: String, angle: f64, scale: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hatch {
    /// Closed loops, filled with the even-odd rule.
    pub loops: Vec<Vec<PVertex>>,
    pub fill: HatchFill,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Insert {
    pub block: Arc<str>,
    pub pos: Vec2,
    pub sx: f64,
    pub sy: f64,
    pub rotation: f64,
    /// Attribute values by tag.
    #[serde(default)]
    pub attrs: Vec<(String, String)>,
}

impl Insert {
    pub fn new(block: impl Into<Arc<str>>, pos: Vec2) -> Insert {
        Insert { block: block.into(), pos, sx: 1.0, sy: 1.0, rotation: 0.0, attrs: vec![] }
    }
    pub fn attr(&self, tag: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == tag).map(|a| a.1.as_str())
    }
    pub fn set_attr(&mut self, tag: &str, value: impl Into<String>) {
        match self.attrs.iter_mut().find(|a| a.0 == tag) {
            Some(a) => a.1 = value.into(),
            None => self.attrs.push((tag.into(), value.into())),
        }
    }
    pub fn transform(&self, base: Vec2) -> Transform {
        Transform::translate(-base)
            .then(Transform::scale(self.sx, self.sy))
            .then(Transform::rotate(self.rotation))
            .then(Transform::translate(self.pos))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Line { a: Vec2, b: Vec2 },
    /// XLINE and RAY: from `p` without end along the unit vector `d`, or both ways.
    Ray { p: Vec2, d: Vec2, both: bool },
    Circle { c: Vec2, r: f64 },
    /// Counter-clockwise arc, `0 < sweep < 2π`.
    Arc { c: Vec2, r: f64, start: f64, sweep: f64 },
    /// `major` is the semi-major axis vector, `ratio` = minor / major.
    /// `start`/`sweep` are parametric angles, counter-clockwise.
    Ellipse { c: Vec2, major: Vec2, ratio: f64, start: f64, sweep: f64 },
    Polyline(Polyline),
    Spline(Spline),
    Point { p: Vec2 },
    Text(Text),
    Dimension(Box<Dimension>),
    Hatch(Hatch),
    Insert(Insert),
    Image(Image),
    /// Only on layouts.
    Viewport(Box<Viewport>),
}

impl From<Curve> for Kind {
    fn from(c: Curve) -> Kind {
        match c {
            Curve::Line { a, b } => Kind::Line { a, b },
            Curve::Arc { c, r, start, sweep } => {
                let (start, sweep) = if sweep < 0.0 { (start + sweep, -sweep) } else { (start, sweep) };
                if sweep >= TAU - 1e-9 {
                    Kind::Circle { c, r }
                } else {
                    Kind::Arc { c, r, start: norm_angle(start), sweep }
                }
            }
            Curve::Ellipse { c, u, v, start, sweep } => {
                // Principal axes from two conjugate radii.
                let t0 = 0.5 * (2.0 * u.dot(v)).atan2(u.len2() - v.len2());
                let (s, k) = t0.sin_cos();
                let (major, minor) = (u * k + v * s, v * k - u * s);
                let (mut start, mut sweep) = (start - t0, sweep);
                if major.cross(minor) < 0.0 {
                    start = -start;
                    sweep = -sweep;
                }
                if sweep < 0.0 {
                    start += sweep;
                    sweep = -sweep;
                }
                let ratio = minor.len() / major.len().max(1e-300);
                if (ratio - 1.0).abs() < 1e-9 {
                    let a0 = major.angle();
                    return Curve::Arc { c, r: major.len(), start: a0 + start, sweep }.into();
                }
                Kind::Ellipse { c, major, ratio, start: norm_angle(start), sweep: sweep.min(TAU) }
            }
            Curve::Spline(s) => Kind::Spline(s),
        }
    }
}

/// Curve of a polyline segment.
pub fn seg_curve(a: PVertex, b: Vec2) -> Curve {
    if a.bulge.abs() < 1e-10 || a.p.near(b, 1e-12) {
        return Curve::Line { a: a.p, b };
    }
    let sweep = 4.0 * a.bulge.atan();
    let chord = b - a.p;
    let r = chord.len() / (2.0 * (sweep / 2.0).sin().abs());
    let h = r * (sweep / 2.0).cos() * sweep.signum();
    let c = a.p.mid(b) + chord.unit().perp() * h;
    Curve::Arc { c, r, start: (a.p - c).angle(), sweep }
}

/// Vertices (without the final point) for a line or arc curve.
pub fn curve_vertex(c: &Curve) -> Option<PVertex> {
    match c {
        Curve::Line { a, .. } => Some(PVertex { p: *a, bulge: 0.0 }),
        Curve::Arc { sweep, .. } => Some(PVertex { p: c.start(), bulge: (sweep / 4.0).tan() }),
        _ => None,
    }
}

impl Polyline {
    pub fn new(pts: impl IntoIterator<Item = Vec2>, closed: bool) -> Polyline {
        Polyline { verts: pts.into_iter().map(Into::into).collect(), closed, width: 0.0 }
    }
    pub fn segments(&self) -> Vec<Curve> {
        loop_curves(&self.verts, self.closed)
    }
}

pub fn loop_curves(v: &[PVertex], closed: bool) -> Vec<Curve> {
    let n = v.len();
    if n < 2 {
        return vec![];
    }
    let m = if closed { n } else { n - 1 };
    (0..m).map(|i| seg_curve(v[i], v[(i + 1) % n].p)).collect()
}

pub fn loop_points(v: &[PVertex], tol: f64) -> Vec<Vec2> {
    let mut out = vec![];
    for c in loop_curves(v, true) {
        let mut p = c.flatten(tol);
        p.pop();
        out.extend(p);
    }
    out
}

fn transform_loop(v: &[PVertex], m: &Transform) -> Vec<PVertex> {
    if m.is_similarity() {
        let s = if m.det() < 0.0 { -1.0 } else { 1.0 };
        return v.iter().map(|q| PVertex { p: m.apply(q.p), bulge: q.bulge * s }).collect();
    }
    // Arcs become short chords under a non-uniform map.
    let n = v.len();
    let mut out = vec![];
    for i in 0..n {
        let c = seg_curve(v[i], v[(i + 1) % n].p);
        let mut pts = match &c {
            Curve::Arc { r, .. } => c.flatten(r * 1e-3),
            _ => vec![v[i].p, v[(i + 1) % n].p],
        };
        pts.pop();
        out.extend(pts.into_iter().map(|p| PVertex::from(m.apply(p))));
    }
    out
}

impl Kind {
    pub fn curves(&self) -> Vec<Curve> {
        match self {
            Kind::Line { a, b } => vec![Curve::Line { a: *a, b: *b }],
            Kind::Ray { p, d, both } => vec![Curve::Line { a: if *both { *p - *d * REACH } else { *p }, b: *p + *d * REACH }],
            Kind::Circle { c, r } => vec![Curve::Arc { c: *c, r: *r, start: 0.0, sweep: TAU }],
            Kind::Arc { c, r, start, sweep } => {
                vec![Curve::Arc { c: *c, r: *r, start: *start, sweep: *sweep }]
            }
            Kind::Ellipse { c, major, ratio, start, sweep } => vec![Curve::Ellipse {
                c: *c,
                u: *major,
                v: major.perp() * *ratio,
                start: *start,
                sweep: *sweep,
            }],
            Kind::Polyline(p) => p.segments(),
            Kind::Spline(s) => vec![Curve::Spline(s.clone())],
            Kind::Hatch(h) => h.loops.iter().flat_map(|l| loop_curves(l, true)).collect(),
            Kind::Viewport(v) => loop_curves(&v.frame().corners().map(PVertex::from), true),
            _ => vec![],
        }
    }

    /// Bounding box. Inserts need the document: see `Document::bbox_of`.
    pub fn bbox(&self) -> BBox {
        match self {
            Kind::Point { p } => BBox::new(*p, *p),
            Kind::Text(t) => BBox::of(t.corners()),
            Kind::Dimension(d) => d.parts().iter().fold(BBox::EMPTY, |b, k| b.union(&k.bbox())),
            Kind::Image(i) => BBox::of(i.corners()),
            Kind::Insert(i) => BBox::new(i.pos, i.pos),
            _ => {
                let w = if let Kind::Polyline(p) = self { p.width / 2.0 } else { 0.0 };
                let b = self.curves().iter().fold(BBox::EMPTY, |b, c| b.union(&c.bbox()));
                if w > 0.0 { b.grow(w) } else { b }
            }
        }
    }

    pub fn transform(&self, m: &Transform) -> Kind {
        match self {
            Kind::Line { a, b } => Kind::Line { a: m.apply(*a), b: m.apply(*b) },
            Kind::Ray { p, d, both } => Kind::Ray { p: m.apply(*p), d: m.dir(*d).unit(), both: *both },
            Kind::Polyline(p) => {
                let mut verts = transform_loop(&p.verts, m);
                if !p.closed && !m.is_similarity() {
                    // The closing chord added above is not part of an open polyline.
                    let last = m.apply(p.verts.last().map(|v| v.p).unwrap_or_default());
                    while verts.last().is_some_and(|v| !v.p.near(last, 1e-9)) {
                        verts.pop();
                    }
                }
                Kind::Polyline(Polyline { verts, closed: p.closed, width: p.width * m.scale_factor() })
            }
            Kind::Point { p } => Kind::Point { p: m.apply(*p) },
            Kind::Text(t) => Kind::Text(t.transform(m)),
            Kind::Dimension(d) => Kind::Dimension(Box::new(d.transform(m))),
            Kind::Image(i) => Kind::Image(i.transform(m)),
            Kind::Viewport(v) => Kind::Viewport(v.transform(m).into()),
            Kind::Hatch(h) => {
                let fill = match &h.fill {
                    HatchFill::Pattern { name, angle, scale } => {
                        let d = m.dir(Vec2::polar(*angle, 1.0));
                        HatchFill::Pattern { name: name.clone(), angle: d.angle(), scale: scale * m.scale_factor() }
                    }
                    f => f.clone(),
                };
                Kind::Hatch(Hatch { loops: h.loops.iter().map(|l| transform_loop(l, m)).collect(), fill })
            }
            Kind::Insert(i) => {
                let (u, v) = (m.dir(Vec2::polar(i.rotation, 1.0)), m.dir(Vec2::polar(i.rotation + PI / 2.0, 1.0)));
                let flip = if u.cross(v) < 0.0 { -1.0 } else { 1.0 };
                Kind::Insert(Insert {
                    block: i.block.clone(),
                    pos: m.apply(i.pos),
                    sx: i.sx * u.len(),
                    sy: i.sy * v.len() * flip,
                    rotation: u.angle(),
                    attrs: i.attrs.clone(),
                })
            }
            _ => self.curves().remove(0).transform(m).into(),
        }
    }

    /// Points the user can drag.
    pub fn grips(&self) -> Vec<Vec2> {
        match self {
            Kind::Line { a, b } => vec![*a, a.mid(*b), *b],
            Kind::Ray { p, .. } => vec![*p],
            Kind::Circle { c, r } => {
                let q = |x: f64, y: f64| *c + vec2(x * r, y * r);
                vec![*c, q(1.0, 0.0), q(0.0, 1.0), q(-1.0, 0.0), q(0.0, -1.0)]
            }
            Kind::Arc { c, .. } => {
                let k = &self.curves()[0];
                vec![*c, k.start(), k.point(0.5), k.end()]
            }
            Kind::Ellipse { c, major, ratio, .. } => {
                let v = major.perp() * *ratio;
                vec![*c, *c + *major, *c + v, *c - *major, *c - v]
            }
            Kind::Polyline(p) => p.verts.iter().map(|v| v.p).collect(),
            Kind::Spline(s) => s.ctrl.clone(),
            Kind::Point { p } => vec![*p],
            Kind::Text(t) => vec![t.pos],
            Kind::Dimension(d) => d.grips(),
            Kind::Hatch(h) => h.loops.iter().flatten().map(|v| v.p).collect(),
            Kind::Insert(i) => vec![i.pos],
            Kind::Image(i) => i.corners().to_vec(),
            Kind::Viewport(v) => v.frame().corners().into_iter().chain([v.center]).collect(),
        }
    }

    pub fn move_grip(&self, i: usize, to: Vec2) -> Kind {
        let mut k = self.clone();
        let moved = |k: &Kind, from: Vec2| k.transform(&Transform::translate(to - from));
        match &mut k {
            Kind::Line { a, b } => match i {
                0 => *a = to,
                2 => *b = to,
                _ => return moved(self, a.mid(*b)),
            },
            Kind::Ray { p, .. } => *p = to,
            Kind::Circle { c, r } => {
                if i == 0 { *c = to } else { *r = c.dist(to).max(1e-9) }
            }
            Kind::Arc { c, .. } => {
                if i == 0 {
                    return moved(self, *c);
                }
                let mut g = self.grips();
                g[i] = to;
                if let Some(a) = arc_3p(g[1], g[2], g[3]) {
                    return a.into();
                }
            }
            Kind::Ellipse { c, major, ratio, .. } => match i {
                0 => *c = to,
                1 | 3 => {
                    let v = major.len() * *ratio;
                    let m = if i == 1 { to - *c } else { *c - to };
                    if m.len() > 1e-9 {
                        *major = m;
                        *ratio = v / m.len();
                    }
                }
                _ => *ratio = (c.dist(to) / major.len()).max(1e-6),
            },
            Kind::Polyline(p) => p.verts[i].p = to,
            Kind::Spline(s) => s.ctrl[i] = to,
            Kind::Point { p } => *p = to,
            Kind::Text(t) => t.pos = to,
            Kind::Dimension(d) => d.move_grip(i, to),
            Kind::Hatch(h) => {
                if let Some(v) = h.loops.iter_mut().flatten().nth(i) {
                    v.p = to;
                }
            }
            Kind::Insert(n) => n.pos = to,
            Kind::Image(n) => {
                // The opposite corner stays, and so do the proportions.
                let c = n.corners();
                let (fixed, from) = (c[(i + 2) % 4], c[i % 4]);
                let s = ((to - fixed).dot(from - fixed) / (from - fixed).len2().max(1e-300)).max(1e-3);
                *n = n.transform(&Transform::scale(s, s).about(fixed));
            }
            Kind::Viewport(v) if i == 4 => v.center = to,
            Kind::Viewport(v) => **v = v.reframed(BBox::new(v.frame().corners()[(i + 2) % 4], to)),
        }
        k
    }

    /// Stable identifier used for translation and statistics.
    pub fn type_name(&self) -> &'static str {
        match self {
            Kind::Line { .. } => "line",
            Kind::Ray { both, .. } => if *both { "xline" } else { "ray" },
            Kind::Circle { .. } => "circle",
            Kind::Arc { .. } => "arc",
            Kind::Ellipse { .. } => "ellipse",
            Kind::Polyline(_) => "polyline",
            Kind::Spline(_) => "spline",
            Kind::Point { .. } => "point",
            Kind::Text(_) => "text",
            Kind::Dimension(_) => "dimension",
            Kind::Hatch(_) => "hatch",
            Kind::Insert(_) => "insert",
            Kind::Image(_) => "image",
            Kind::Viewport(_) => "viewport",
        }
    }

    pub fn is_closed(&self) -> bool {
        match self {
            Kind::Circle { .. } => true,
            Kind::Polyline(p) => p.closed && p.verts.len() > 1,
            Kind::Ellipse { sweep, .. } => *sweep >= TAU - 1e-9,
            Kind::Spline(s) => Curve::Spline(s.clone()).is_closed(),
            _ => false,
        }
    }

    /// Finite and non-degenerate? Importers drop anything else.
    pub fn is_valid(&self) -> bool {
        let fin = |v: &[f64]| v.iter().all(|x| x.is_finite() && x.abs() < 1e15);
        let ok = match self {
            Kind::Circle { r, .. } => *r > 0.0,
            Kind::Ray { d, .. } => (d.len() - 1.0).abs() < 1e-6,
            Kind::Arc { r, start, sweep, .. } => *r > 0.0 && *sweep > 0.0 && fin(&[*start, *sweep]),
            Kind::Ellipse { major, ratio, start, sweep, .. } => {
                major.len() > 0.0 && *ratio > 0.0 && *sweep > 0.0 && fin(&[*ratio, *start, *sweep])
            }
            Kind::Polyline(p) => p.verts.len() > 1 && p.width.is_finite() && p.verts.iter().all(|v| v.bulge.is_finite()),
            Kind::Spline(s) => s.is_valid(),
            Kind::Text(t) => t.height > 0.0 && fin(&[t.height, t.rotation, t.width, t.spacing]),
            Kind::Hatch(h) => {
                h.loops.iter().any(|l| l.len() > 1)
                    && h.loops.iter().flatten().all(|v| v.bulge.is_finite())
                    && !matches!(&h.fill, HatchFill::Pattern { angle, scale, .. } if !(fin(&[*angle, *scale]) && *scale > 0.0))
            }
            Kind::Image(i) => {
                i.width > 0.0 && i.height > 0.0 && i.label > 0.0 && fin(&[i.width, i.height, i.rotation, i.label, i.tilt])
            }
            Kind::Viewport(v) => v.is_valid(),
            Kind::Insert(i) => i.sx != 0.0 && i.sy != 0.0 && fin(&[i.sx, i.sy, i.rotation]),
            _ => true,
        };
        ok && self.grips().iter().all(|p| fin(&[p.x, p.y]))
    }
}

/// Arc from `a` through `b` to `c`.
pub fn arc_3p(a: Vec2, b: Vec2, c: Vec2) -> Option<Curve> {
    let (o, r) = circle_3p(a, b, c)?;
    let s = (a - o).angle();
    let ccw = (b - a).cross(c - b) > 0.0;
    let e = (c - o).angle();
    let sweep = if ccw { norm_angle(e - s) } else { -norm_angle(s - e) };
    Some(Curve::Arc { c: o, r, start: s, sweep })
}

impl Text {
    /// Text stays readable: a mirror moves it but never flips its glyphs.
    pub fn transform(&self, m: &Transform) -> Text {
        let mut t = self.clone();
        t.pos = m.apply(self.pos);
        let u = m.dir(Vec2::polar(self.rotation, 1.0));
        let v = m.dir(Vec2::polar(self.rotation + PI / 2.0, 1.0));
        t.height = self.height * v.len();
        t.width = self.width * u.len() / v.len().max(1e-300);
        t.rotation = u.angle();
        if m.det() < 0.0 {
            if readable_angle(u.angle()) == signed_angle(u.angle()) {
                t.valign = match self.valign {
                    VAlign::Baseline | VAlign::Bottom => VAlign::Top,
                    VAlign::Middle => VAlign::Middle,
                    VAlign::Top => VAlign::Bottom,
                };
            } else {
                t.rotation = signed_angle(u.angle() + PI);
                t.halign = match self.halign {
                    HAlign::Left => HAlign::Right,
                    HAlign::Center => HAlign::Center,
                    HAlign::Right => HAlign::Left,
                };
            }
        }
        t
    }
}

impl Spline {
    pub fn is_valid(&self) -> bool {
        let n = self.ctrl.len();
        self.degree >= 1
            && self.degree <= 25
            && n > self.degree
            && self.knots.len() == n + self.degree + 1
            && self.knots.windows(2).all(|w| w[0] <= w[1])
            && self.knots.iter().all(|k| k.is_finite())
            && self.knots[n] > self.knots[self.degree]
            && (self.weights.is_empty() || (self.weights.len() == n && self.weights.iter().all(|w| *w > 0.0 && w.is_finite())))
    }

    fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.ctrl.len()])
    }

    fn weight(&self, i: usize) -> f64 {
        self.weights.get(i).copied().unwrap_or(1.0)
    }

    fn span(&self, x: f64) -> usize {
        let (p, n) = (self.degree, self.ctrl.len());
        self.knots[p + 1..n].partition_point(|k| *k <= x) + p
    }

    pub fn point(&self, t: f64) -> Vec2 {
        let (lo, hi) = self.domain();
        let x = lo + (hi - lo) * t.clamp(0.0, 1.0);
        let (p, k) = (self.degree, self.span(x));
        let mut d: Vec<(Vec2, f64)> = (k - p..=k).map(|i| (self.ctrl[i] * self.weight(i), self.weight(i))).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = j + k - p;
                let den = self.knots[i + p + 1 - r] - self.knots[i];
                let a = if den == 0.0 { 0.0 } else { (x - self.knots[i]) / den };
                d[j] = (d[j - 1].0.lerp(d[j].0, a), d[j - 1].1 * (1.0 - a) + d[j].1 * a);
            }
        }
        d[p].0 / d[p].1
    }

    pub fn size(&self) -> f64 {
        BBox::of(self.ctrl.iter().copied()).size().len().max(1e-9)
    }

    pub fn flatten(&self, tol: f64) -> Vec<Vec2> {
        fn rec(s: &Spline, a: (f64, Vec2), b: (f64, Vec2), tol: f64, depth: u32, out: &mut Vec<Vec2>) {
            let tm = (a.0 + b.0) / 2.0;
            let m = s.point(tm);
            let q = s.point(a.0 * 0.75 + b.0 * 0.25);
            if depth == 0 || (dist_to_segment(m, a.1, b.1) <= tol && dist_to_segment(q, a.1, b.1) <= tol) {
                out.push(b.1);
            } else {
                rec(s, a, (tm, m), tol, depth - 1, out);
                rec(s, (tm, m), b, tol, depth - 1, out);
            }
        }
        let (lo, hi) = self.domain();
        let mut ts: Vec<f64> = self.knots[self.degree..=self.ctrl.len()].iter().map(|k| (k - lo) / (hi - lo)).collect();
        ts.dedup();
        let mut out = vec![self.point(0.0)];
        for w in ts.windows(2) {
            rec(self, (w[0], self.point(w[0])), (w[1], self.point(w[1])), tol, 9, &mut out);
        }
        out
    }

    pub fn reversed(&self) -> Spline {
        let (a, b) = (self.knots[0], *self.knots.last().unwrap());
        Spline {
            degree: self.degree,
            knots: self.knots.iter().rev().map(|k| a + b - k).collect(),
            ctrl: self.ctrl.iter().rev().copied().collect(),
            weights: self.weights.iter().rev().copied().collect(),
        }
    }

    fn insert_knot(&mut self, x: f64) {
        let (p, k) = (self.degree, self.span(x));
        let old: Vec<(Vec2, f64)> = (0..self.ctrl.len()).map(|i| (self.ctrl[i] * self.weight(i), self.weight(i))).collect();
        let mut new = Vec::with_capacity(old.len() + 1);
        for i in 0..=old.len() {
            new.push(if i + p <= k {
                old[i]
            } else if i > k {
                old[i - 1]
            } else {
                let den = self.knots[i + p] - self.knots[i];
                let a = if den == 0.0 { 0.0 } else { (x - self.knots[i]) / den };
                (old[i - 1].0.lerp(old[i].0, a), old[i - 1].1 * (1.0 - a) + old[i].1 * a)
            });
        }
        self.knots.insert(k + 1, x);
        self.ctrl = new.iter().map(|(q, w)| *q / *w).collect();
        if !self.weights.is_empty() {
            self.weights = new.iter().map(|(_, w)| *w).collect();
        }
    }

    pub fn sub(&self, t0: f64, t1: f64) -> Spline {
        let (lo, hi) = self.domain();
        let mut s = self.clone();
        let p = s.degree;
        // Both ends at one knot leave nothing between them: a point, but still a valid curve.
        if t1 - t0 < 1e-11 {
            return Spline { degree: p, knots: [vec![0.0; p + 1], vec![1.0; p + 1]].concat(), ctrl: vec![self.point(t0); p + 1], weights: vec![] };
        }
        let at = |t: f64| lo + (hi - lo) * t;
        for x in [at(t0), at(t1)] {
            // Snap to an existing knot to avoid slivers.
            while s.knots.iter().filter(|k| (**k - x).abs() < 1e-12 * (hi - lo)).count() < p {
                s.insert_knot(x);
            }
        }
        let eq = |k: f64, x: f64| (k - x).abs() < 1e-12 * (hi - lo);
        let i0 = s.knots.iter().rposition(|k| eq(*k, at(t0))).unwrap_or(p);
        let i1 = s.knots.iter().position(|k| eq(*k, at(t1))).unwrap_or(s.ctrl.len());
        let (first, last) = (i0 - p, i1 - 1);
        let (a, b) = (at(t0), at(t1));
        let mut knots = vec![a; p + 1];
        knots.extend(s.knots[i0 + 1..i1].iter().copied());
        knots.extend(vec![b; p + 1]);
        Spline {
            degree: p,
            knots,
            ctrl: s.ctrl[first..=last].to_vec(),
            weights: if s.weights.is_empty() { vec![] } else { s.weights[first..=last].to_vec() },
        }
    }

    /// Pulled towards the points in between, through the first and the last. A closed one passes by all of them.
    pub fn controlled(pts: &[Vec2], closed: bool) -> Option<Spline> {
        let n = pts.len();
        if closed && n > 2 {
            let ctrl: Vec<Vec2> = pts.iter().chain(&pts[..3]).copied().collect();
            let round = Spline { degree: 3, knots: (0..n + 7).map(|i| i as f64).collect(), ctrl, weights: vec![] };
            // Cut at its start, as other programs expect the ends of a spline to lie on it.
            return Some(round.sub(0.0, 1.0)).filter(|s| s.is_valid());
        }
        if n < 2 {
            return None;
        }
        let degree = 3.min(n - 1);
        let inner = n - degree;
        let knots = (0..n + degree + 1).map(|i| i.saturating_sub(degree).min(inner) as f64).collect();
        Some(Spline { degree, knots, ctrl: pts.to_vec(), weights: vec![] }).filter(|s| s.is_valid())
    }

    /// Smooth cubic through the given points.
    pub fn through(pts: &[Vec2], closed: bool) -> Option<Spline> {
        let mut q: Vec<Vec2> = vec![];
        for p in pts {
            if q.last().is_none_or(|l: &Vec2| !l.near(*p, 1e-9)) {
                q.push(*p);
            }
        }
        if closed && q.len() > 2 && !q[0].near(*q.last()?, 1e-9) {
            q.push(q[0]);
        }
        let n = q.len();
        if n < 2 {
            return None;
        }
        let closed = closed && n > 3;
        let h: Vec<f64> = q.windows(2).map(|w| w[0].dist(w[1]).sqrt()).collect();
        // Tangent of the parabola through three neighbouring points.
        let tan = |a: Vec2, b: Vec2, c: Vec2, h0: f64, h1: f64| ((b - a) / h0 * h1 + (c - b) / h1 * h0) / (h0 + h1);
        let mut m: Vec<Vec2> = (0..n)
            .map(|i| if i > 0 && i + 1 < n { tan(q[i - 1], q[i], q[i + 1], h[i - 1], h[i]) } else { Vec2::ZERO })
            .collect();
        if closed {
            m[0] = tan(q[n - 2], q[0], q[1], h[n - 2], h[0]);
            m[n - 1] = m[0];
        } else if n > 2 {
            m[0] = (q[1] - q[0]) / h[0] * 1.5 - m[1] * 0.5;
            m[n - 1] = (q[n - 1] - q[n - 2]) / h[n - 2] * 1.5 - m[n - 2] * 0.5;
        } else {
            m = vec![(q[1] - q[0]) / h[0]; 2];
        }
        let mut ctrl = vec![q[0]];
        let mut knots = vec![0.0; 4];
        let mut x = 0.0;
        for i in 0..n - 1 {
            ctrl.extend([q[i] + m[i] * (h[i] / 3.0), q[i + 1] - m[i + 1] * (h[i] / 3.0), q[i + 1]]);
            x += h[i];
            knots.extend([x; 3]);
        }
        knots.push(x);
        Some(Spline { degree: 3, knots, ctrl, weights: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulge_roundtrip() {
        let c = seg_curve(PVertex { p: vec2(0.0, 0.0), bulge: 1.0 }, vec2(2.0, 0.0));
        assert!(c.point(0.5).near(vec2(1.0, -1.0), 1e-9));
        assert!((curve_vertex(&c).unwrap().bulge - 1.0).abs() < 1e-9);
        let c = seg_curve(PVertex { p: vec2(0.0, 0.0), bulge: -0.3 }, vec2(2.0, 5.0));
        assert!(c.end().near(vec2(2.0, 5.0), 1e-9));
        // More than a half circle.
        let c = seg_curve(PVertex { p: vec2(0.0, 0.0), bulge: 2.0 }, vec2(2.0, 0.0));
        assert!(c.start().near(Vec2::ZERO, 1e-9) && c.end().near(vec2(2.0, 0.0), 1e-9));
    }

    #[test]
    fn spline_interpolates_and_splits() {
        let pts = [vec2(0., 0.), vec2(10., 5.), vec2(20., -5.), vec2(30., 0.)];
        let s = Spline::through(&pts, false).unwrap();
        assert!(s.is_valid());
        for p in pts {
            assert!(Curve::Spline(s.clone()).project(p).1.near(p, 1e-6));
        }
        let q = s.sub(0.2, 0.7);
        assert!(q.is_valid());
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!(q.point(t).near(s.point(0.2 + 0.5 * t), 1e-9), "{t}");
        }
        // Nothing of it, at the ends and between: still a curve, of no length.
        for t in [0.0, 0.4, 1.0] {
            let q = s.sub(t, t);
            assert!(q.is_valid() && q.point(0.5).near(s.point(t), 1e-9) && Curve::Spline(q).length() < 1e-9, "{t}");
        }
        assert!(Curve::Spline(s.clone()).at_length(0.0) < 1e-9);
        assert!(s.reversed().point(0.3).near(s.point(0.7), 1e-9));
    }

    #[test]
    fn circle_under_nonuniform_scale_is_an_ellipse() {
        let k = Kind::Circle { c: vec2(1.0, 1.0), r: 2.0 }.transform(&Transform::scale(1.0, 3.0));
        let Kind::Ellipse { major, ratio, .. } = k else { panic!("{k:?}") };
        assert!((major.len() - 6.0).abs() < 1e-9 && (ratio - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn mirrored_arc_keeps_its_points() {
        let k = Kind::Arc { c: vec2(1.0, 0.0), r: 2.0, start: 0.2, sweep: 1.0 };
        let m = Transform::mirror(Vec2::ZERO, vec2(0.0, 1.0));
        let (a, b) = (k.curves()[0].point(0.25), k.transform(&m).curves()[0].point(0.75));
        assert!(m.apply(a).near(b, 1e-9));
    }

    #[test]
    fn ellipse_arc_transform_keeps_points() {
        let k = Kind::Ellipse { c: vec2(3.0, 1.0), major: vec2(4.0, 2.0), ratio: 0.4, start: 0.3, sweep: 1.7 };
        for m in [Transform::mirror(Vec2::ZERO, vec2(1.0, 2.0)), Transform::scale(2.0, 0.7).then(Transform::rotate(0.4))] {
            let t = k.transform(&m).curves().remove(0);
            for i in 0..=8 {
                let p = m.apply(k.curves()[0].point(i as f64 / 8.0));
                assert!(t.project(p).1.near(p, 1e-6));
            }
        }
    }

    #[test]
    fn mirrored_text_occupies_the_mirrored_box() {
        let t = Text::new(vec2(5.0, 2.0), 3.0, "寸法");
        for m in [Transform::mirror(Vec2::ZERO, vec2(0.0, 1.0)), Transform::mirror(Vec2::ZERO, vec2(1.0, 0.0))] {
            let want = BBox::of(t.corners().map(|p| m.apply(p)));
            let got = BBox::of(t.transform(&m).corners());
            assert!(want.min.near(got.min, 1e-9) && want.max.near(got.max, 1e-9));
        }
    }
}
