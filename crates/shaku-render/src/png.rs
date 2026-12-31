use crate::*;
use shaku_core::*;
use tiny_skia::{ColorU8, FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, Transform as Identity};

struct Png<'a> {
    map: Pixmap,
    page: &'a Page,
    look: Look,
    /// Pixels per sheet millimetre.
    k: f64,
}

impl Png<'_> {
    fn path(&self, b: &mut PathBuilder, pts: impl Iterator<Item = Vec2>, closed: bool) {
        for (i, p) in pts.enumerate() {
            let p = self.page.at(p) * self.k;
            let (x, y) = (p.x as f32, p.y as f32);
            if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
        }
        if closed {
            b.close();
        }
    }
    fn paint(&self, ink: Ink) -> Paint<'static> {
        let c = self.look.resolve(ink);
        let mut p = Paint { anti_alias: true, ..Paint::default() };
        p.set_color_rgba8(c.0, c.1, c.2, 255);
        p
    }
}

impl Sink for Png<'_> {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        let mut b = PathBuilder::new();
        self.path(&mut b, pts.iter().copied(), closed);
        let Some(path) = b.finish() else { return };
        let s = Stroke {
            width: ((self.page.width(pen.width) * self.k) as f32).max(1.0),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.map.stroke_path(&path, &self.paint(pen.ink), &s, Identity::identity(), None);
    }
    fn fill(&mut self, a: &Fill, ink: Ink) {
        let mut b = PathBuilder::new();
        for l in a.loops {
            self.path(&mut b, l.iter().map(|p| a.m.apply(*p)), true);
        }
        let Some(path) = b.finish() else { return };
        let rule = if a.rule == scene::FillRule::EvenOdd { FillRule::EvenOdd } else { FillRule::Winding };
        self.map.fill_path(&path, &self.paint(ink), rule, Identity::identity(), None);
    }
    fn picture(&mut self, p: &raster::Placed) {
        let at = p.at.map(|q| self.page.at(q) * self.k);
        let mut r = p.raster.clone();
        // Leaving out most of the pixels would give noise.
        while r.width as f64 > at[0].dist(at[1]) * 2.0 && r.width.min(r.height) > 1 {
            r = r.half().into();
        }
        let Some(mut pix) = Pixmap::new(r.width, r.height) else { return };
        for (to, from) in pix.pixels_mut().iter_mut().zip(r.rgba.chunks(4)) {
            *to = ColorU8::from_rgba(from[0], from[1], from[2], from[3]).premultiply();
        }
        let mask = p.clip.and_then(|c| {
            let mut m = Mask::new(self.map.width(), self.map.height())?;
            let mut b = PathBuilder::new();
            self.path(&mut b, c.corners().into_iter(), true);
            m.fill_path(&b.finish()?, FillRule::Winding, true, Identity::identity());
            Some(m)
        });
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        self.map.draw_pixmap(0, 0, pix.as_ref(), &paint, spread(at, r.width, r.height), mask.as_ref());
    }
}

/// Three corners of a picture on the page, as the map of its pixels.
fn spread(at: [Vec2; 3], w: u32, h: u32) -> Identity {
    let (u, v) = ((at[1] - at[0]) * (1.0 / w as f64), (at[2] - at[0]) * (1.0 / h as f64));
    Identity::from_row(u.x as f32, u.y as f32, v.x as f32, v.y as f32, at[0].x as f32, at[0].y as f32)
}

/// `long` is the longer side of the picture in pixels.
pub fn write(doc: &Document, page: &Page, look: Look, long: u32) -> Option<Vec<u8>> {
    picture(doc, page, look, long)?.encode_png().ok()
}

/// Width, height and four bytes per pixel.
pub fn pixels(doc: &Document, page: &Page, look: Look, long: u32) -> Option<(u32, u32, Vec<u8>)> {
    let p = picture(doc, page, look, long)?;
    Some((p.width(), p.height(), p.take()))
}

fn picture(doc: &Document, page: &Page, look: Look, long: u32) -> Option<Pixmap> {
    let k = long.clamp(16, 16_000) as f64 / page.size.0.max(page.size.1);
    let px = |mm: f64| ((mm * k).round() as u32).max(1);
    let mut map = Pixmap::new(px(page.size.0), px(page.size.1))?;
    let b = look.background;
    let back = tiny_skia::Color::from_rgba8(b.0, b.1, b.2, 255);
    map.fill(back);
    let mut p = Png { map, page, look, k };
    draw(doc, &Options { tol: 0.1 / k * page.scale, ..page.options() }, &mut p);
    let mut map = p.map;
    if let Some(c) = page.clip {
        // Whatever sticks out is painted over.
        let (a, z) = (page.at(vec2(c.min.x, c.max.y)) * k, page.at(vec2(c.max.x, c.min.y)) * k);
        let (w, h) = (map.width() as f32, map.height() as f32);
        let (l, t, r, b) = (a.x.max(0.0) as f32, a.y.max(0.0) as f32, (z.x as f32).min(w), (z.y as f32).min(h));
        let paint = Paint { shader: tiny_skia::Shader::SolidColor(back), ..Paint::default() };
        for (x0, y0, x1, y1) in [(0.0, 0.0, w, t), (0.0, b, w, h), (0.0, 0.0, l, h), (r, 0.0, w, h)] {
            if let Some(q) = tiny_skia::Rect::from_ltrb(x0, y0, x1, y1).filter(|q| q.width() > 0.0 && q.height() > 0.0) {
                map.fill_rect(q, &paint, Identity::identity(), None);
            }
        }
    }
    Some(map)
}

/// Pixels as they are, four bytes each.
pub fn encode_rgba(w: u32, h: u32, data: &[u8]) -> Option<Vec<u8>> {
    let size = tiny_skia::IntSize::from_wh(w, h)?;
    Pixmap::from_vec(data.to_vec(), size)?.encode_png().ok()
}
