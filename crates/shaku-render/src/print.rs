//! Fitting a part of the drawing on a sheet of the printer.
use crate::*;
use serde::{Deserialize, Serialize};
use shaku_core::*;

/// Paper of printers, upright, in millimetres. The B sizes are the Japanese ones.
pub const SHEETS: [(&str, f64, f64); 10] = [
    ("A0", 841.0, 1189.0),
    ("A1", 594.0, 841.0),
    ("A2", 420.0, 594.0),
    ("A3", 297.0, 420.0),
    ("A4", 210.0, 297.0),
    ("A5", 148.0, 210.0),
    ("B2", 515.0, 728.0),
    ("B3", 364.0, 515.0),
    ("B4", 257.0, 364.0),
    ("B5", 182.0, 257.0),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Area {
    /// The sheet of the drawing with its frame.
    #[default]
    Sheet,
    /// Everything there is.
    Extents,
    Window(BBox),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Zoom {
    #[default]
    Fit,
    /// 1:n.
    Ratio(f64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Turn {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub area: Area,
    /// Name in `SHEETS`; empty for the size of the drawing.
    pub paper: String,
    pub turn: Turn,
    pub zoom: Zoom,
    /// Kept free on every side when fitting, in mm. The sheet of a drawing has its own.
    pub margin: f64,
    pub mono: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { area: Area::Sheet, paper: String::new(), turn: Turn::Auto, zoom: Zoom::Fit, margin: 5.0, mono: false }
    }
}

/// A sheet ready to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub page: Page,
    /// Part of the area lies beyond the edge.
    pub cut: bool,
}

pub fn sheet(name: &str) -> Option<(f64, f64)> {
    SHEETS.iter().find(|s| s.0.eq_ignore_ascii_case(name)).map(|s| (s.1, s.2))
}

impl Setup {
    pub fn look(&self) -> Look {
        Look { mono: self.mono, ..Look::PAPER }
    }

    pub fn layout(&self, doc: &Document) -> Layout {
        let own = Page::of(doc);
        let frame = BBox { min: own.origin, max: own.origin + vec2(own.size.0, own.size.1) * own.scale };
        let all = doc.extents();
        let area = match self.area {
            Area::Window(b) if !b.is_empty() && b.size().x > 0.0 && b.size().y > 0.0 => b,
            Area::Extents if !all.is_empty() => all,
            _ => frame,
        };
        let d = area.size();
        let d = vec2(d.x.max(1e-9), d.y.max(1e-9));

        let (a, b) = sheet(&self.paper).unwrap_or(own.size);
        let (short, long) = (a.min(b), a.max(b));
        let wide = match self.turn {
            Turn::Auto => d.x > d.y,
            t => t == Turn::Landscape,
        };
        let size = if wide { (long, short) } else { (short, long) };

        let margin = if area == frame { 0.0 } else { self.margin.clamp(0.0, short * 0.4) };
        let fit = (d.x / (size.0 - 2.0 * margin)).max(d.y / (size.1 - 2.0 * margin));
        let scale = match self.zoom {
            Zoom::Ratio(n) if n > 0.0 && n.is_finite() => n,
            _ => fit,
        };
        let cut = d.x > (size.0 + 0.5) * scale || d.y > (size.1 + 0.5) * scale;
        let origin = area.center() - vec2(size.0, size.1) * (scale / 2.0);
        // Only a chosen window hides its surroundings.
        let clip = matches!(self.area, Area::Window(_)).then_some(area);
        Layout { page: Page { size, scale, origin, reduced: false, clip }, cut }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing() -> Document {
        let mut d = Document::new();
        d.tables_mut().settings.scale = 100.0;
        // A3 at 1:100 is 42 m by 29.7 m.
        d.add(Kind::Line { a: vec2(1000., 1000.), b: vec2(41000., 21000.) });
        d
    }

    #[test]
    fn the_same_paper_is_true_to_scale() {
        let l = Setup::default().layout(&drawing());
        assert_eq!((l.page.size, l.cut), ((420.0, 297.0), false));
        assert!((l.page.scale - 100.0).abs() < 1e-9 && l.page.origin.near(Vec2::ZERO, 1e-6), "{l:?}");
        let l = Setup { paper: "a4".into(), ..Setup::default() }.layout(&drawing());
        assert_eq!(l.page.size, (297.0, 210.0));
        assert!((l.page.scale - 29700.0 / 210.0).abs() < 1e-9 && !l.cut);
    }

    #[test]
    fn a_fixed_scale_tells_when_it_does_not_fit() {
        let s = Setup { area: Area::Extents, paper: "A4".into(), zoom: Zoom::Ratio(100.0), ..Setup::default() };
        let l = s.layout(&drawing());
        assert!(l.cut && l.page.scale == 100.0);
        // Centred all the same.
        let c = l.page.origin + vec2(297.0, 210.0) * 50.0;
        assert!(c.near(vec2(21000., 11000.), 1e-6));
        let l = Setup { zoom: Zoom::Ratio(200.0), ..s.clone() }.layout(&drawing());
        assert!(!l.cut);
        // Fitting keeps the margin.
        let l = Setup { zoom: Zoom::Fit, margin: 10.0, ..s }.layout(&drawing());
        assert!((40000.0 / l.page.scale - 277.0).abs() < 1e-6);
    }

    #[test]
    fn windows_turn_and_clip() {
        let b = BBox { min: vec2(0., 0.), max: vec2(1000., 3000.) };
        let l = Setup { area: Area::Window(b), ..Setup::default() }.layout(&drawing());
        assert_eq!((l.page.size, l.page.clip), ((297.0, 420.0), Some(b)));
        let l = Setup { area: Area::Window(b), turn: Turn::Landscape, ..Setup::default() }.layout(&drawing());
        assert_eq!(l.page.size, (420.0, 297.0));
        // Nothing to divide by.
        for a in [Area::Window(BBox { min: b.min, max: b.min }), Area::Extents] {
            let l = Setup { area: a, ..Setup::default() }.layout(&Document::new());
            assert!(l.page.scale.is_finite() && l.page.scale > 0.0);
        }
    }

    /// Who gets a part of a drawing must not find the rest in the file.
    #[test]
    fn a_window_leaves_the_rest_out() {
        let circle = |x: i32, y: i32| Kind::Circle { c: vec2(x as f64, y as f64) * 10.0, r: 3.0 };
        let (mut one, mut all) = (Document::new(), Document::new());
        one.add(circle(20, 12));
        for i in 0..1000 {
            all.add(circle(i % 40, i / 40));
        }
        all.add(Kind::Text(Text::new(vec2(300., 200.), 5.0, "ABC")));
        let window = |x0: f64, y0: f64, x1: f64, y1: f64| Setup { area: Area::Window(BBox::new(vec2(x0, y0), vec2(x1, y1))), ..Setup::default() };
        let file = |d: &Document, s: &Setup| (pdf::write(d, &s.layout(d).page, Look::PAPER), String::from_utf8(svg::write(d, &s.layout(d).page, Look::PAPER)).unwrap());
        let around = window(195., 115., 205., 125.);
        assert_eq!(file(&one, &around), file(&all, &around));

        // 30 by 20 on A3 with 5 mm to spare is enlarged 13.667 times, and its left lower corner is at 5,11.833 mm.
        let mut d = Document::new();
        d.add(Kind::Line { a: vec2(-500., 10.), b: vec2(500., 10.) });
        let sq = [vec2(-500., -500.), vec2(15., -500.), vec2(15., 10.), vec2(-500., 10.)].map(PVertex::from).to_vec();
        d.add(Kind::Hatch(Hatch { loops: vec![sq], fill: HatchFill::Solid }));
        let s = file(&d, &window(0., 0., 30., 20.)).1;
        let cut: Vec<&str> = s.split("<path d=\"").skip(2).map(|l| l.split('"').next().unwrap()).collect();
        // The line ends half its width of 0.25 mm and 0.1 mm outside, the area 0.1 mm.
        assert_eq!(cut, ["M4.775 148.5L415.225 148.5", "M4.9 285.267L210 285.267L210 148.5L4.9 148.5Z"]);
        assert!(s.contains("<clipPath id=\"c1\"><path d=\"M5 285.167L415 285.167L415 11.833L5 11.833Z\"/></clipPath><g clip-path=\"url(#c1)\">"), "{s}");
        assert_eq!(s.matches("<g").count(), s.matches("</g>").count());
    }
}
