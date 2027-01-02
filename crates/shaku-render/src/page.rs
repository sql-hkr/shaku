//! Which part of the drawing goes where on the sheet.
use shaku_core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// Sheet in millimetres.
    pub size: (f64, f64),
    /// Drawing units per paper millimetre.
    pub scale: f64,
    /// Drawing point at the lower left corner of the sheet.
    pub origin: Vec2,
    /// The drawing did not fit at its own scale and was reduced.
    pub reduced: bool,
    /// Nothing is drawn outside of this.
    pub clip: Option<BBox>,
}

impl Page {
    /// The sheet of a drawing. Uses the drawing's own frame when it lies in
    /// it (corner or centre at the origin, as Jw_cad has it) and centres the
    /// drawing otherwise.
    pub fn of(doc: &Document) -> Page {
        let s = doc.settings();
        let e = doc.extents();
        let mut size = s.paper;
        // A layout is its sheet.
        if e.is_empty() || doc.space() != MODEL {
            return Page { size, scale: s.scale, origin: Vec2::ZERO, reduced: false, clip: None };
        }
        let span = |scale: f64| vec2(size.0, size.1) * scale;
        for min in [Vec2::ZERO, span(s.scale) * -0.5] {
            let frame = BBox { min, max: min + span(s.scale) }.grow(s.scale * 0.5);
            if frame.contains_box(&e) {
                return Page { size, scale: s.scale, origin: min, reduced: false, clip: None };
            }
        }
        let d = e.size();
        let fits = |p: (f64, f64)| d.x <= p.0 * s.scale && d.y <= p.1 * s.scale;
        if !fits(size) && fits((size.1, size.0)) {
            size = (size.1, size.0);
        }
        let mut scale = s.scale;
        let reduced = !fits(size);
        if reduced {
            // Leave a margin of 5 mm.
            scale = (d.x / (size.0 - 10.0).max(1.0)).max(d.y / (size.1 - 10.0).max(1.0));
        }
        Page { size, scale, origin: e.center() - vec2(size.0, size.1) * (scale / 2.0), reduced, clip: None }
    }

    /// A picture of just this area; `long` is its longer side in mm.
    pub fn window(b: BBox, long: f64) -> Page {
        let d = b.size();
        let scale = (d.x.max(d.y) / long).max(1e-9);
        Page { size: ((d.x / scale).max(1.0), (d.y / scale).max(1.0)), scale, origin: b.min, reduced: false, clip: None }
    }

    /// Drawing point to sheet millimetres, y down from the top.
    pub fn at(&self, p: Vec2) -> Vec2 {
        let q = (p - self.origin) * (1.0 / self.scale);
        vec2(q.x, self.size.1 - q.y)
    }

    /// The part of the drawing on the sheet.
    pub fn area(&self) -> BBox {
        let all = BBox { min: self.origin, max: self.origin + vec2(self.size.0, self.size.1) * self.scale };
        self.clip.map_or(all, |c| c.common(&all))
    }

    pub fn options(&self) -> crate::Options {
        crate::Options { tol: 0.01 * self.scale, detail: 0.0, plot: true, area: Some(self.area()) }
    }

    /// Pen width on the sheet.
    pub fn width(&self, w: crate::Width) -> f64 {
        match w {
            crate::Width::Paper(w) => w.max(0.05),
            crate::Width::World(w) => w / self.scale,
        }
    }
}
