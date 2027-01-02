use crate::*;
use shaku_core::*;
use std::fmt::Write;

struct Svg<'a> {
    s: String,
    page: &'a Page,
    look: Look,
    clips: usize,
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

impl Svg<'_> {
    fn path(&mut self, pts: impl Iterator<Item = Vec2>, closed: bool) {
        for (i, p) in pts.enumerate() {
            let p = self.page.at(p);
            self.s.push(if i == 0 { 'M' } else { 'L' });
            number(&mut self.s, p.x);
            self.s.push(' ');
            number(&mut self.s, p.y);
        }
        if closed {
            self.s.push('Z');
        }
    }
    /// Begins a group of which nothing shows outside of a box.
    fn clip(&mut self, c: &BBox) {
        self.clips += 1;
        let _ = write!(self.s, "<clipPath id=\"c{}\"><path d=\"", self.clips);
        self.path(c.corners().into_iter(), true);
        let _ = write!(self.s, "\"/></clipPath><g clip-path=\"url(#c{})\">", self.clips);
    }
}

impl Sink for Svg<'_> {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        self.s.push_str("<path d=\"");
        self.path(pts.iter().copied(), closed);
        let (c, w) = (hex(self.look.resolve(pen.ink)), self.page.width(pen.width));
        let _ = writeln!(self.s, "\" stroke=\"{c}\" stroke-width=\"{w:.3}\"/>");
    }
    fn fill(&mut self, a: &Fill, ink: Ink) {
        self.s.push_str("<path d=\"");
        for l in a.loops {
            self.path(l.iter().map(|p| a.m.apply(*p)), true);
        }
        let rule = if a.rule == scene::FillRule::EvenOdd { " fill-rule=\"evenodd\"" } else { "" };
        let _ = writeln!(self.s, "\" fill=\"{}\" stroke=\"none\"{rule}/>", hex(self.look.resolve(ink)));
    }
    fn picture(&mut self, p: &raster::Placed) {
        let Some(data) = png::encode_rgba(p.raster.width, p.raster.height, &p.raster.rgba) else { return };
        let at = p.at.map(|q| self.page.at(q));
        let (u, v) = (at[1] - at[0], at[2] - at[0]);
        if let Some(c) = p.clip {
            self.clip(&c);
        }
        let _ = writeln!(
            self.s,
            "<image width=\"1\" height=\"1\" preserveAspectRatio=\"none\" transform=\"matrix({:.6} {:.6} {:.6} {:.6} {:.3} {:.3})\" href=\"data:image/png;base64,{}\"/>{}",
            u.x, u.y, v.x, v.y, at[0].x, at[0].y, Blob(data).base64(), if p.clip.is_some() { "</g>" } else { "" }
        );
    }
}

pub fn write(doc: &Document, page: &Page, look: Look) -> Vec<u8> {
    let (w, h) = page.size;
    let mut s = Svg { s: String::new(), page, look, clips: 0 };
    let _ = writeln!(
        s.s,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.3}mm\" height=\"{h:.3}mm\" viewBox=\"0 0 {w:.3} {h:.3}\">\n<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>\n<g fill=\"none\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
        hex(look.background)
    );
    if let Some(c) = &page.clip {
        s.clip(c);
    }
    draw_page(doc, page, &mut s);
    s.s.push_str(if page.clip.is_some() { "</g></g>\n</svg>\n" } else { "</g>\n</svg>\n" });
    s.s.into_bytes()
}
