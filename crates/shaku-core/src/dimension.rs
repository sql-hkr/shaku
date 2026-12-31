//! Dimensions. The visible parts are derived from the definition points.
use crate::curve::Curve;
use crate::entity::*;
use crate::geom::*;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrow {
    #[default]
    Filled,
    Dot,
    Tick,
    None,
}

/// Sizes are paper millimetres; `scale` turns them into drawing units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DimStyle {
    pub scale: f64,
    pub text_height: f64,
    pub arrow_size: f64,
    pub arrow: Arrow,
    pub ext_offset: f64,
    pub ext_beyond: f64,
    pub text_gap: f64,
    pub decimals: u8,
    /// Thousands separator, usual on Japanese drawings.
    pub comma: bool,
    /// Lengths are multiplied by this before they are written.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub factor: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
}

fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}

impl Default for DimStyle {
    fn default() -> Self {
        DimStyle {
            scale: 1.0,
            text_height: 2.5,
            arrow_size: 2.5,
            arrow: Arrow::Filled,
            ext_offset: 1.0,
            ext_beyond: 1.5,
            text_gap: 0.8,
            decimals: 2,
            comma: false,
            factor: 1.0,
            prefix: String::new(),
            suffix: String::new(),
        }
    }
}

impl DimStyle {
    /// Without factor, prefix and suffix.
    pub fn is_plain(&self) -> bool {
        self.factor == 1.0 && self.prefix.is_empty() && self.suffix.is_empty()
    }
    pub fn format(&self, v: f64) -> String {
        let mut s = format!("{:.*}", self.decimals.min(8) as usize, v);
        if s.contains('.') {
            s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
        }
        if s == "-0" {
            s = "0".into();
        }
        if self.comma {
            let dot = s.find('.').unwrap_or(s.len());
            let start = usize::from(s.starts_with('-'));
            let mut i = dot;
            while i > start + 3 {
                i -= 3;
                s.insert(i, ',');
            }
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum DimKind {
    /// Distance between `a` and `b` measured along `angle`; the line passes `at`.
    Linear { a: Vec2, b: Vec2, at: Vec2, angle: f64 },
    Radius { c: Vec2, on: Vec2, at: Vec2 },
    Diameter { c: Vec2, on: Vec2, at: Vec2 },
    /// Angle at `v` from `a` to `b` (counter-clockwise); the arc passes `at`.
    Angular { v: Vec2, a: Vec2, b: Vec2, at: Vec2 },
    /// Length of the arc around `c` from `a` to `b` (counter-clockwise); the line passes `at`.
    ArcLength { c: Vec2, a: Vec2, b: Vec2, at: Vec2 },
    /// How far `on` is from `base` along x, or along y; the leader ends at `at`.
    Ordinate { base: Vec2, on: Vec2, at: Vec2, y: bool },
}

impl DimKind {
    /// Angle between two lines, in the sector that holds `at`.
    pub fn between_lines(l: (Vec2, Vec2), m: (Vec2, Vec2), at: Vec2) -> Option<DimKind> {
        let v = Curve::Line { a: l.0, b: l.1 }.meet(&Curve::Line { a: m.0, b: m.1 }, 1.0).pop()?;
        let far = |(a, b): (Vec2, Vec2)| if a.dist(v) > b.dist(v) { a } else { b };
        let (a, b) = (far(l), far(m));
        let back = |x: Vec2| v + (v - x);
        let turn = |p: Vec2, q: Vec2| norm_angle((q - v).angle() - (p - v).angle());
        [(a, b), (b, back(a)), (back(a), back(b)), (back(b), a), (b, a), (back(a), b), (back(b), back(a)), (a, back(b))]
            .into_iter()
            .filter(|(p, q)| turn(*p, at) <= turn(*p, *q) && turn(*p, *q) < std::f64::consts::PI)
            .min_by(|x, y| turn(x.0, x.1).total_cmp(&turn(y.0, y.1)))
            .map(|(a, b)| DimKind::Angular { v, a, b, at })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    pub kind: DimKind,
    /// Replaces the measured value; `<>` stands for it.
    #[serde(default)]
    pub text: Option<String>,
    pub style: DimStyle,
}

impl Dimension {
    pub fn new(kind: DimKind, style: DimStyle) -> Dimension {
        Dimension { kind, text: None, style }
    }

    pub fn aligned(a: Vec2, b: Vec2, at: Vec2, style: DimStyle) -> Dimension {
        Dimension::new(DimKind::Linear { a, b, at, angle: (b - a).angle() }, style)
    }

    pub fn measurement(&self) -> f64 {
        match self.kind {
            DimKind::Linear { a, b, angle, .. } => (b - a).dot(Vec2::polar(angle, 1.0)).abs(),
            DimKind::Radius { c, on, .. } => c.dist(on),
            DimKind::Diameter { c, on, .. } => 2.0 * c.dist(on),
            DimKind::Angular { v, a, b, .. } => norm_angle((b - v).angle() - (a - v).angle()).to_degrees(),
            DimKind::ArcLength { c, a, b, .. } => norm_angle((b - c).angle() - (a - c).angle()) * c.dist(a),
            DimKind::Ordinate { base, on, y, .. } => if y { on.y - base.y } else { on.x - base.x }.abs(),
        }
    }

    /// The measured value in the unit it is written in.
    pub fn value(&self) -> f64 {
        self.measurement() * if matches!(self.kind, DimKind::Angular { .. }) { 1.0 } else { self.style.factor }
    }

    /// The number people read, and its decimals. None if the text says more than a number, such as `3-1200`.
    pub fn number(&self) -> Option<(f64, u8)> {
        let Some(t) = self.text.as_deref().filter(|t| !t.is_empty() && *t != "<>") else {
            let d = self.style.decimals.min(8);
            let k = 10f64.powi(d.into());
            return Some(((self.value() * k).round() / k, d));
        };
        // Japanese texts may have wide digits.
        let t: String = t.chars().map(|c| if ('！'..='～').contains(&c) { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c }).collect();
        let t = t.trim();
        let t = t.strip_prefix(self.style.prefix.trim()).unwrap_or(t);
        let t = t.strip_suffix(self.style.suffix.trim()).unwrap_or(t).trim();
        // A radius that says φ gives another size than the one measured.
        let t = match self.kind {
            DimKind::Radius { .. } => t.strip_prefix('R'),
            DimKind::ArcLength { .. } => t.strip_prefix('⌒'),
            DimKind::Angular { .. } => t.strip_suffix('°'),
            _ => t.strip_prefix(['φ', 'Φ', 'ø', 'Ø', '⌀']),
        }
        .unwrap_or(t);
        let t = t.strip_suffix("mm").unwrap_or(t).trim();
        let (whole, part) = t.split_once('.').unwrap_or((t, ""));
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        // `12,5` is no thousand.
        let mut groups = whole.split(',');
        let first = groups.next().unwrap_or("");
        let whole_ok = !first.is_empty() && digits(first) && (first.len() <= 3 || !whole.contains(',')) && groups.all(|g| g.len() == 3 && digits(g));
        (whole_ok && digits(part) && part.len() <= 8).then(|| t.replace(',', "").parse().ok()).flatten().map(|v| (v, part.len() as u8))
    }

    pub fn label(&self) -> String {
        let m = self.style.format(self.value());
        let v = match self.kind {
            DimKind::Linear { .. } | DimKind::Ordinate { .. } => m,
            DimKind::ArcLength { .. } => format!("⌒{m}"),
            // A prefix takes the place of the usual sign.
            DimKind::Radius { .. } | DimKind::Diameter { .. } if !self.style.prefix.is_empty() => m,
            DimKind::Radius { .. } => format!("R{m}"),
            DimKind::Diameter { .. } => format!("φ{m}"),
            DimKind::Angular { .. } => format!("{m}°"),
        };
        let v = format!("{}{v}{}", self.style.prefix, self.style.suffix);
        match &self.text {
            Some(t) if !t.is_empty() => t.replace("<>", &v),
            _ => v,
        }
    }

    /// End points of the dimension line of a linear dimension.
    pub fn line_ends(&self) -> Option<(Vec2, Vec2)> {
        let DimKind::Linear { a, b, at, angle } = self.kind else { return None };
        let u = Vec2::polar(angle, 1.0);
        Some((at + u * (a - at).dot(u), at + u * (b - at).dot(u)))
    }

    fn arrow_at(&self, tip: Vec2, dir: Vec2, out: &mut Vec<Kind>) {
        // `dir` points from the tip into the dimension line.
        let s = self.style.arrow_size * self.style.scale;
        match self.style.arrow {
            Arrow::Filled => {
                let (b, w) = (tip + dir * s, dir.perp() * (s / 6.0));
                out.push(solid(vec![tip.into(), (b + w).into(), (b - w).into()]));
            }
            Arrow::Dot => {
                let r = dir * (s * 0.16);
                out.push(solid(vec![PVertex { p: tip - r, bulge: 1.0 }, PVertex { p: tip + r, bulge: 1.0 }]));
            }
            Arrow::Tick => {
                let d = dir.rotate(PI / 4.0) * (s * 0.6);
                out.push(Kind::Line { a: tip - d, b: tip + d });
            }
            Arrow::None => {}
        }
    }

    fn text_on(&self, at: Vec2, angle: f64) -> Text {
        let (st, a) = (&self.style, readable_angle(angle));
        let mut t = Text::new(at + Vec2::polar(a + PI / 2.0, st.text_gap * st.scale), st.text_height * st.scale, self.label());
        t.rotation = a;
        t.halign = HAlign::Center;
        t.valign = VAlign::Bottom;
        t
    }

    /// Lines, arrow heads and text.
    pub fn parts(&self) -> Vec<Kind> {
        let st = &self.style;
        let k = st.scale;
        let mut out = vec![];
        match self.kind {
            DimKind::Linear { a, b, angle, .. } => {
                let (p, q) = self.line_ends().unwrap();
                for (from, to) in [(a, p), (b, q)] {
                    let d = to - from;
                    if d.len() > st.ext_offset * k {
                        let u = d.unit();
                        out.push(Kind::Line { a: from + u * (st.ext_offset * k), b: to + u * (st.ext_beyond * k) });
                    }
                }
                let len = p.dist(q);
                let u = if len > 1e-12 { (q - p) / len } else { Vec2::polar(angle, 1.0) };
                let s = st.arrow_size * k;
                if st.arrow == Arrow::Filled && len < 2.5 * s {
                    // No room: arrows outside, pointing inwards.
                    out.push(Kind::Line { a: p - u * (2.0 * s), b: q + u * (2.0 * s) });
                    self.arrow_at(p, -u, &mut out);
                    self.arrow_at(q, u, &mut out);
                } else {
                    out.push(Kind::Line { a: p, b: q });
                    self.arrow_at(p, u, &mut out);
                    self.arrow_at(q, -u, &mut out);
                }
                out.push(Kind::Text(self.text_on(p.mid(q), angle)));
            }
            DimKind::Radius { c, on, at } | DimKind::Diameter { c, on, at } => {
                let r = c.dist(on);
                let u = if at.near(c, 1e-9) { (on - c).unit() } else { (at - c).unit() };
                let tip = c + u * r;
                let inside = at.dist(c) <= r;
                let far = matches!(self.kind, DimKind::Diameter { .. });
                let start = if far { c - u * r } else { c };
                let end = if inside { tip } else { at };
                out.push(Kind::Line { a: start, b: end });
                self.arrow_at(tip, if inside { -u } else { u }, &mut out);
                if far {
                    self.arrow_at(start, u, &mut out);
                }
                let mid = if inside { start.mid(tip) } else { tip.lerp(at, 0.5) };
                out.push(Kind::Text(self.text_on(mid, u.angle())));
            }
            DimKind::Ordinate { on, at, y, .. } => {
                let axis = |p: Vec2| if y { p.x } else { p.y };
                let u = if y { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) } * if axis(at) < axis(on) { -1.0 } else { 1.0 };
                let s = st.arrow_size * k;
                // Straight on, aside if the end is not opposite, and straight again.
                let aside = u.perp() * (at - on).dot(u.perp());
                let bend = at - u * s;
                let mut p = vec![on + u * (st.ext_offset * k)];
                if aside.len() > 1e-9 {
                    p.extend([bend - u * s - aside, bend]);
                }
                p.push(at);
                out.push(Kind::Polyline(Polyline::new(p, false)));
                let mut t = self.text_on(at, u.angle());
                t.pos = at + u * (st.text_gap * k + t.line_width(&t.content) / 2.0);
                t.valign = VAlign::Middle;
                out.push(Kind::Text(t));
            }
            DimKind::Angular { v, a, b, at } | DimKind::ArcLength { c: v, a, b, at } => {
                let r = v.dist(at).max(1e-9);
                let (s, e) = ((a - v).angle(), (b - v).angle());
                let sweep = norm_angle(e - s);
                for p in [a, b] {
                    let (d, u) = (v.dist(p), (p - v).unit());
                    if d + st.ext_offset * k < r {
                        out.push(Kind::Line { a: v + u * (d + st.ext_offset * k), b: v + u * (r + st.ext_beyond * k) });
                    }
                }
                if sweep > 1e-9 {
                    out.push(Kind::Arc { c: v, r, start: norm_angle(s), sweep });
                }
                self.arrow_at(v + Vec2::polar(s, r), Vec2::polar(s + PI / 2.0, 1.0), &mut out);
                self.arrow_at(v + Vec2::polar(e, r), Vec2::polar(e - PI / 2.0, 1.0), &mut out);
                let m = s + sweep / 2.0;
                out.push(Kind::Text(self.text_on(v + Vec2::polar(m, r), m - PI / 2.0)));
            }
        }
        out
    }

    pub fn transform(&self, m: &Transform) -> Dimension {
        let f = |p: Vec2| m.apply(p);
        let mut d = self.clone();
        d.kind = match self.kind {
            DimKind::Linear { a, b, at, angle } => {
                DimKind::Linear { a: f(a), b: f(b), at: f(at), angle: m.dir(Vec2::polar(angle, 1.0)).angle() }
            }
            DimKind::Radius { c, on, at } => DimKind::Radius { c: f(c), on: f(on), at: f(at) },
            DimKind::Diameter { c, on, at } => DimKind::Diameter { c: f(c), on: f(on), at: f(at) },
            DimKind::ArcLength { c, a, b, at } => {
                let (a, b) = if m.det() < 0.0 { (b, a) } else { (a, b) };
                DimKind::ArcLength { c: f(c), a: f(a), b: f(b), at: f(at) }
            }
            // It measures along the axes, whichever way the drawing is turned.
            DimKind::Ordinate { base, on, at, y } => {
                let u = m.dir(if y { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) });
                DimKind::Ordinate { base: f(base), on: f(on), at: f(at), y: u.y.abs() > u.x.abs() }
            }
            DimKind::Angular { v, a, b, at } if m.det() < 0.0 => {
                DimKind::Angular { v: f(v), a: f(b), b: f(a), at: f(at) }
            }
            DimKind::Angular { v, a, b, at } => DimKind::Angular { v: f(v), a: f(a), b: f(b), at: f(at) },
        };
        d
    }

    pub fn grips(&self) -> Vec<Vec2> {
        match self.kind {
            DimKind::Linear { a, b, at, .. } => vec![a, b, at],
            DimKind::Radius { c, on, at } | DimKind::Diameter { c, on, at } => vec![c, on, at],
            DimKind::Angular { v, a, b, at } | DimKind::ArcLength { c: v, a, b, at } => vec![v, a, b, at],
            DimKind::Ordinate { base, on, at, .. } => vec![base, on, at],
        }
    }

    pub fn move_grip(&mut self, i: usize, to: Vec2) {
        let slots: Vec<&mut Vec2> = match &mut self.kind {
            DimKind::Linear { a, b, at, .. } => vec![a, b, at],
            DimKind::Radius { c, on, at } | DimKind::Diameter { c, on, at } => vec![c, on, at],
            DimKind::Angular { v, a, b, at } | DimKind::ArcLength { c: v, a, b, at } => vec![v, a, b, at],
            DimKind::Ordinate { base, on, at, .. } => vec![base, on, at],
        };
        if let Some(p) = slots.into_iter().nth(i) {
            *p = to;
        }
    }
}

fn solid(v: Vec<PVertex>) -> Kind {
    Kind::Hatch(Hatch { loops: vec![v], fill: HatchFill::Solid })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        let mut s = DimStyle::default();
        assert_eq!(s.format(1234.5), "1234.5");
        s.comma = true;
        assert_eq!(s.format(1234567.0), "1,234,567");
        assert_eq!(s.format(999.999), "1,000");
        assert_eq!(s.format(-1234.0), "-1,234");
    }

    #[test]
    fn measures() {
        let st = DimStyle::default();
        let d = Dimension::new(DimKind::Linear { a: vec2(0., 0.), b: vec2(30., 40.), at: vec2(0., 60.), angle: 0.0 }, st.clone());
        assert_eq!(d.label(), "30");
        assert_eq!(Dimension::aligned(vec2(0., 0.), vec2(30., 40.), vec2(0., 60.), st.clone()).label(), "50");
        let a = Dimension::new(DimKind::Angular { v: Vec2::ZERO, a: vec2(5., 0.), b: vec2(0., 5.), at: vec2(3., 3.) }, st);
        assert_eq!(a.label(), "90°");
        let m = a.transform(&Transform::mirror(Vec2::ZERO, vec2(0., 1.)));
        assert_eq!(m.label(), "90°");
    }

    #[test]
    fn factor_and_affixes() {
        let st = DimStyle { factor: 0.5, prefix: "約".into(), suffix: " mm".into(), ..DimStyle::default() };
        let mut d = Dimension::aligned(vec2(0., 0.), vec2(100., 0.), vec2(0., 9.), st.clone());
        assert_eq!(d.label(), "約50 mm");
        d.text = Some("(<>)".into());
        assert_eq!(d.label(), "(約50 mm)");
        let a = Dimension::new(DimKind::Angular { v: Vec2::ZERO, a: vec2(5., 0.), b: vec2(0., 5.), at: vec2(3., 3.) }, st);
        assert_eq!(a.label(), "約90° mm");
    }

    #[test]
    fn numbers_in_texts() {
        let st = DimStyle { factor: 0.5, prefix: "約".into(), suffix: " mm".into(), ..DimStyle::default() };
        let line = Dimension::aligned(vec2(0., 0.), vec2(100., 0.), vec2(0., 9.), st);
        let of = |d: &Dimension, t: &str| Dimension { text: Some(t.into()), ..d.clone() }.number();
        assert_eq!(line.number(), Some((50.0, 2)));
        assert_eq!(of(&line, "<>"), Some((50.0, 2)));
        for (t, n) in [("2500", (2500.0, 0)), ("12,500.50", (12500.5, 2)), ("約 40 mm", (40.0, 0)), ("３，０００", (3000.0, 0)), ("φ50", (50.0, 0)), ("7.", (7.0, 0))] {
            assert_eq!(of(&line, t), Some(n), "{t}");
        }
        for t in ["3-1200", "<> or less", "(<>)", "12,5", "1234,567", "1,2345", "-5", ".5", "1.2.3", "R50", "100±0.1", "W", " ", ","] {
            assert_eq!(of(&line, t), None, "{t}");
        }
        let r = Dimension::new(DimKind::Radius { c: Vec2::ZERO, on: vec2(5., 0.), at: vec2(9., 0.) }, DimStyle::default());
        assert_eq!((of(&r, "R5"), of(&r, "φ10")), (Some((5.0, 0)), None));
        let a = Dimension::new(DimKind::Angular { v: Vec2::ZERO, a: vec2(5., 0.), b: vec2(0., 5.), at: vec2(3., 3.) }, DimStyle { factor: 2.0, ..DimStyle::default() });
        assert_eq!((a.number(), of(&a, "90°"), of(&a, "45°30'")), (Some((90.0, 2)), Some((90.0, 0)), None));
    }
}
