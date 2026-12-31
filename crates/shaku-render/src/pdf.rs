//! PDF with everything as vector paths.
use crate::*;
use flate2::{Compression, write::ZlibEncoder};
use shaku_core::*;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;

const PT: f64 = 72.0 / 25.4;
/// Letters are written once, in this many units to the em, and then only placed.
const EM: f64 = 10_000.0;

struct Pdf<'a> {
    s: String,
    page: &'a Page,
    look: Look,
    /// Last stroke state, to avoid repeating it.
    pen: Option<(Rgb, f64)>,
    brush: Option<Rgb>,
    /// Number of each letter, by the address of its shape, and its path.
    letters: HashMap<*const Vec<Vec2>, usize>,
    forms: Vec<String>,
    images: Vec<Arc<raster::Raster>>,
}

fn path(s: &mut String, pts: impl Iterator<Item = Vec2>, closed: bool) {
    for (i, p) in pts.enumerate() {
        number(s, p.x);
        s.push(' ');
        number(s, p.y);
        s.push_str(if i == 0 { " m " } else { " l " });
    }
    if closed {
        s.push_str("h ");
    }
}

fn deflate(s: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(vec![], Compression::new(4));
    // Writing to memory cannot fail.
    let _ = z.write_all(s);
    z.finish().unwrap_or_default()
}

impl Pdf<'_> {
    /// PDF has its origin at the lower left, like the drawing.
    fn at(&self) -> impl Fn(Vec2) -> Vec2 + use<> {
        let (origin, k) = (self.page.origin, PT / self.page.scale);
        move |p| (p - origin) * k
    }
    fn color(&mut self, c: Rgb, op: &str) {
        let f = |v: u8| v as f64 / 255.0;
        let _ = writeln!(self.s, "{:.3} {:.3} {:.3} {op}", f(c.0), f(c.1), f(c.2));
    }
}

impl Sink for Pdf<'_> {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        let state = (self.look.resolve(pen.ink), self.page.width(pen.width) * PT);
        if self.pen != Some(state) {
            self.color(state.0, "RG");
            let _ = writeln!(self.s, "{:.3} w", state.1);
            self.pen = Some(state);
        }
        let at = self.at();
        path(&mut self.s, pts.iter().copied().map(at), closed);
        self.s.push_str("S\n");
    }
    fn fill(&mut self, a: &Fill, ink: Ink) {
        let c = self.look.resolve(ink);
        if self.brush != Some(c) {
            self.color(c, "rg");
            self.brush = Some(c);
        }
        let at = self.at();
        if a.tris.is_some() {
            let forms = &mut self.forms;
            let n = *self.letters.entry(a.loops.as_ptr()).or_insert_with(|| {
                let mut s = String::new();
                a.loops.iter().for_each(|l| path(&mut s, l.iter().map(|p| *p * EM), true));
                forms.push(s + "f");
                forms.len() - 1
            });
            let o = at(a.m.apply(Vec2::ZERO));
            let (x, y) = (at(a.m.apply(vec2(1.0, 0.0))) - o, at(a.m.apply(vec2(0.0, 1.0))) - o);
            let k = 1.0 / EM;
            let _ = write!(self.s, "q {:.8} {:.8} {:.8} {:.8} ", x.x * k, x.y * k, y.x * k, y.y * k);
            number(&mut self.s, o.x);
            self.s.push(' ');
            number(&mut self.s, o.y);
            let _ = writeln!(self.s, " cm /L{n} Do Q");
            return;
        }
        for l in a.loops {
            path(&mut self.s, l.iter().map(|p| at(a.m.apply(*p))), true);
        }
        self.s.push_str(if a.rule == scene::FillRule::EvenOdd { "f*\n" } else { "f\n" });
    }
    fn picture(&mut self, p: &raster::Placed) {
        let n = self.images.iter().position(|r| Arc::ptr_eq(r, &p.raster)).unwrap_or_else(|| {
            self.images.push(p.raster.clone());
            self.images.len() - 1
        });
        let at = self.at();
        self.s.push_str("q ");
        if let Some(c) = p.clip {
            path(&mut self.s, c.corners().into_iter().map(&at), true);
            self.s.push_str("W n ");
        }
        // The unit square of a picture stands on its lower left corner.
        let [a, b, o] = p.at.map(&at);
        let (u, v) = (b - a, a - o);
        let _ = writeln!(self.s, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm /P{n} Do Q", u.x, u.y, v.x, v.y, o.x, o.y);
    }
}

pub fn write(doc: &Document, page: &Page, look: Look) -> Vec<u8> {
    pages(&[(doc, *page)], look, false)
}

/// The whole drawing: a page for each layout that has something on it, or the model if none has.
pub fn all(doc: &Document, look: Look) -> Vec<u8> {
    let sheets: Vec<Document> = doc.all_spaces().into_iter().filter(|s| *s != MODEL && doc.count_in(*s) > 0).map(|s| doc.view(s)).collect();
    if sheets.is_empty() {
        let d = doc.view(MODEL);
        return write(&d, &Page::of(&d), look);
    }
    pages(&sheets.iter().map(|d| (d, Page::of(d))).collect::<Vec<_>>(), look, false)
}

/// For printers: always upright, a wide sheet lies on its side. Then nobody has to guess how
/// the paper is meant to be fed.
pub fn upright(doc: &Document, page: &Page, look: Look) -> Vec<u8> {
    pages(&[(doc, *page)], look, page.size.0 > page.size.1)
}

fn pages(all: &[(&Document, Page)], look: Look, turn: bool) -> Vec<u8> {
    // Letters are shared by all pages.
    let (mut letters, mut forms, mut images) = (HashMap::new(), vec![], vec![]);
    let mut bodies = vec![];
    for (doc, page) in all {
        let mut p = Pdf { s: "1 J 1 j\n".into(), page, look, pen: None, brush: None, letters, forms, images };
        let (w, h) = (page.size.0 * PT, page.size.1 * PT);
        if turn {
            let _ = writeln!(p.s, "0 1 -1 0 {h:.3} 0 cm");
        }
        if look.background != Rgb(255, 255, 255) {
            p.color(look.background, "rg");
            let _ = writeln!(p.s, "0 0 {w:.3} {h:.3} re f");
        }
        if let Some(c) = page.clip {
            let (a, d) = ((c.min - page.origin) * (PT / page.scale), c.size() * (PT / page.scale));
            let _ = writeln!(p.s, "{:.3} {:.3} {:.3} {:.3} re W n", a.x, a.y, d.x, d.y);
        }
        draw(doc, &page.options(), &mut p);
        bodies.push((if turn { (h, w) } else { (w, h) }, deflate(p.s.as_bytes())));
        (letters, forms, images) = (p.letters, p.forms, p.images);
    }

    let mut out = b"%PDF-1.6\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = vec![];
    let mut obj = |out: &mut Vec<u8>, head: String, stream: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).bytes());
        if let Some(s) = stream {
            out.extend(b"stream\n");
            out.extend(s);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    };
    // Catalog, list of pages, maker, letters, pictures, then two objects for each page.
    let first = 5 + forms.len() + images.len();
    let kids: String = (0..bodies.len()).map(|i| format!("{} 0 R ", first + 2 * i)).collect();
    obj(&mut out, "<< /Type /Catalog /Pages 2 0 R /ViewerPreferences << /PrintScaling /None >> >>".into(), None);
    obj(&mut out, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.trim_end(), bodies.len()), None);
    obj(&mut out, "<< /Producer (Shaku) >>".into(), None);
    let names: String = (0..forms.len()).map(|i| format!("/L{i} {} 0 R ", i + 5)).chain((0..images.len()).map(|i| format!("/P{i} {} 0 R ", i + 5 + forms.len()))).collect();
    obj(&mut out, format!("<< /XObject << {names}>> >>"), None);
    for f in &forms {
        let b = deflate(f.as_bytes());
        // A box wide enough for every letter; nothing is cut off.
        let e = 4.0 * EM;
        obj(&mut out, format!("<< /Type /XObject /Subtype /Form /BBox [-{e} -{e} {e} {e}] /Resources << >> /Length {} /Filter /FlateDecode >>", b.len()), Some(&b));
    }
    for r in &images {
        let b = deflate(&r.on(look.background));
        let head = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} /Filter /FlateDecode >>", r.width, r.height, b.len());
        obj(&mut out, head, Some(&b));
    }
    for (i, ((w, h), body)) in bodies.iter().enumerate() {
        obj(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Contents {} 0 R /Resources 4 0 R >>", first + 2 * i + 1), None);
        obj(&mut out, format!("<< /Length {} /Filter /FlateDecode >>", body.len()), Some(body));
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    at.iter().for_each(|a| out.extend(format!("{a:010} 00000 n \n").bytes()));
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", at.len() + 1).bytes());
    out
}

#[test]
fn a_page_for_each_layout() {
    let mut d = Document::new();
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(90.0, 90.0) });
    let sheets = |d: &Document| {
        let s = String::from_utf8_lossy(&all(d, Look::PAPER)).into_owned();
        let size = |x: &str| x.split(']').next().unwrap().split_whitespace().filter_map(|n| n.parse::<f64>().ok()).map(|n| (n * 25.4 / 72.0).round()).collect::<Vec<_>>();
        s.split("/MediaBox [").skip(1).map(size).map(|v| (v[2], v[3])).collect::<Vec<_>>()
    };
    assert_eq!(sheets(&d), [(420.0, 297.0)]);
    let a = d.add_layout("a", (841.0, 594.0));
    d.add_layout("nothing on it", (100.0, 100.0));
    let b = d.add_layout("b", (210.0, 297.0));
    for s in [b, a] {
        d.switch(s);
        d.add(Kind::Viewport(Viewport::fit(d.settings().sheet(), &d.extents_in(MODEL)).into()));
    }
    // In the order of the tabs, wherever one is.
    assert_eq!(sheets(&d), [(841.0, 594.0), (210.0, 297.0)]);
}
