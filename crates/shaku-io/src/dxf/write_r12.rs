//! R12 DXF in Shift_JIS, the common denominator of Japanese CAD programs.
use super::*;
use shaku_core::entity::loop_points;
use shaku_core::style::{CONTINUOUS, nearest_aci};
use shaku_core::*;
use std::f64::consts::TAU;
use std::fmt::{Display, Write};

struct Out<'a> {
    s: String,
    doc: &'a Document,
    names: Names,
}

pub fn write_r12(doc: &Document) -> Vec<u8> {
    let doc = &doc.view(MODEL);
    let t = doc.tables();
    let s = &t.settings;
    let mut o = Out { s: String::new(), doc, names: Names::of(doc, true) };
    let e = doc.extents();
    let e = if e.is_empty() { BBox::new(Vec2::ZERO, vec2(1.0, 1.0)) } else { e };
    o.g(0, "SECTION");
    o.g(2, "HEADER");
    o.g(9, "$ACADVER");
    o.g(1, "AC1009");
    o.g(9, "$DWGCODEPAGE");
    o.g(3, "ANSI_932");
    o.g(9, "$EXTMIN");
    o.p(10, e.min);
    o.g(9, "$EXTMAX");
    o.p(10, e.max);
    o.g(9, "$LIMMIN");
    o.p2(10, Vec2::ZERO);
    o.g(9, "$LIMMAX");
    o.p2(10, vec2(s.paper.0, s.paper.1) * s.scale);
    o.g(9, "$LTSCALE");
    o.f(40, s.ltscale * s.scale);
    o.g(9, "$TEXTSIZE");
    o.f(40, s.text_height * s.scale);
    let d = s.dim_style();
    let tick = if d.arrow == Arrow::Tick { d.arrow_size * 0.6 } else { 0.0 };
    for (name, v) in [
        ("$DIMSCALE", d.scale),
        ("$DIMASZ", d.arrow_size),
        ("$DIMEXO", d.ext_offset),
        ("$DIMEXE", d.ext_beyond),
        ("$DIMTXT", d.text_height),
        ("$DIMTSZ", tick),
        ("$DIMLFAC", d.factor),
        ("$DIMGAP", d.text_gap),
    ] {
        o.g(9, name);
        o.f(40, v);
    }
    o.g(9, "$DIMPOST");
    o.g(1, if d.prefix.is_empty() && d.suffix.is_empty() { String::new() } else { format!("{}<>{}", d.prefix, d.suffix) });
    o.g(0, "ENDSEC");

    o.g(0, "SECTION");
    o.g(2, "TABLES");
    let patterns: Vec<&Linetype> = t.linetypes.iter().filter(|l| !l.pattern.is_empty() || &*l.name == CONTINUOUS).collect();
    o.table("LTYPE", patterns.len());
    for l in patterns {
        o.g(0, "LTYPE");
        o.g(2, o.names.linetype(&l.name).to_string());
        o.g(70, 0);
        o.g(3, &l.description);
        o.g(72, 65);
        o.g(73, l.pattern.len());
        o.f(40, l.pattern.iter().map(|x| x.abs()).sum());
        l.pattern.iter().for_each(|x| o.f(49, *x));
    }
    o.g(0, "ENDTAB");
    o.table("LAYER", t.layers.len());
    for (id, l) in &t.layers {
        o.g(0, "LAYER");
        o.g(2, o.names.layer(*id).to_string());
        o.g(70, i32::from(l.frozen) | i32::from(l.locked) << 2);
        let c = aci(l.color).unwrap_or(7) as i32;
        o.g(62, if l.visible { c } else { -c });
        o.g(6, o.names.linetype(&l.linetype).to_string());
    }
    o.g(0, "ENDTAB");
    o.table("STYLE", 1);
    o.g(0, "STYLE");
    o.g(2, "STANDARD");
    o.g(70, 0);
    o.f(40, 0.0);
    o.f(41, 1.0);
    o.f(50, 0.0);
    o.g(71, 0);
    o.f(42, 2.5);
    o.g(3, "txt");
    o.g(4, "bigfont");
    o.g(0, "ENDTAB");
    o.g(0, "ENDSEC");

    o.g(0, "SECTION");
    o.g(2, "BLOCKS");
    for (n, b) in &t.blocks {
        let name = o.names.block(n).to_string();
        o.g(0, "BLOCK");
        o.g(8, "0");
        o.g(2, &name);
        o.g(70, 0);
        o.p(10, b.base);
        o.g(3, &name);
        b.entities.iter().for_each(|e| o.entity(e));
        o.g(0, "ENDBLK");
        o.g(8, "0");
    }
    o.g(0, "ENDSEC");
    o.g(0, "SECTION");
    o.g(2, "ENTITIES");
    doc.iter().for_each(|(_, e)| o.entity(e));
    o.g(0, "ENDSEC");
    o.g(0, "EOF");

    let mut out = vec![];
    for c in o.s.chars() {
        let mut buf = [0; 4];
        let (e, _, bad) = encoding_rs::SHIFT_JIS.encode(c.encode_utf8(&mut buf));
        if bad {
            // Four digits each; what does not fit is a UTF-16 pair.
            for u in c.encode_utf16(&mut [0; 2]) {
                out.extend(format!("\\U+{u:04X}").bytes());
            }
        } else {
            out.extend(e.iter());
        }
    }
    out
}

fn aci(c: Color) -> Option<u8> {
    match c {
        Color::Aci(i) => Some(i),
        Color::True(c) => Some(nearest_aci(c)),
        Color::ByBlock => Some(0),
        Color::ByLayer => None,
    }
}

impl Out<'_> {
    fn g(&mut self, code: i32, v: impl Display) {
        let _ = write!(self.s, "{code:>3}\r\n{v}\r\n");
    }
    fn f(&mut self, code: i32, v: f64) {
        let _ = write!(self.s, "{code:>3}\r\n{v:?}\r\n");
    }
    fn p(&mut self, code: i32, p: Vec2) {
        self.p2(code, p);
        self.f(code + 20, 0.0);
    }
    fn p2(&mut self, code: i32, p: Vec2) {
        self.f(code, p.x);
        self.f(code + 10, p.y);
    }
    fn table(&mut self, n: &str, len: usize) {
        self.g(0, "TABLE");
        self.g(2, n);
        self.g(70, len);
    }

    fn head(&mut self, kind: &str, p: &Props) {
        let layer = self.names.layer(p.layer).to_string();
        self.g(0, kind);
        self.g(8, layer);
        match &p.linetype {
            LinetypeRef::ByLayer => {}
            LinetypeRef::ByBlock => self.g(6, "BYBLOCK"),
            LinetypeRef::Named(n) => self.g(6, self.names.linetype(n).to_string()),
        }
        if let Some(c) = aci(p.color) {
            self.g(62, c);
        }
    }

    fn polyline(&mut self, p: &Props, verts: &[PVertex], closed: bool, width: f64) {
        self.head("POLYLINE", p);
        self.g(66, 1);
        self.p(10, Vec2::ZERO);
        self.g(70, closed as i32);
        self.f(40, width);
        self.f(41, width);
        for v in verts {
            self.head("VERTEX", &Props { layer: p.layer, ..Props::default() });
            self.p(10, v.p);
            if v.bulge != 0.0 {
                self.f(42, v.bulge);
            }
        }
        self.head("SEQEND", &Props { layer: p.layer, ..Props::default() });
    }

    fn entity(&mut self, e: &Entity) {
        let p = &e.props;
        let flat = |c: &Curve| c.flatten(c.length() * 2e-4).into_iter().map(PVertex::from).collect::<Vec<_>>();
        match &e.kind {
            Kind::Line { a, b } => {
                self.head("LINE", p);
                self.p(10, *a);
                self.p(11, *b);
            }
            Kind::Circle { c, r } => {
                self.head("CIRCLE", p);
                self.p(10, *c);
                self.f(40, *r);
            }
            Kind::Arc { c, r, start, sweep } => {
                self.head("ARC", p);
                self.p(10, *c);
                self.f(40, *r);
                self.f(50, start.to_degrees());
                self.f(51, (start + sweep).rem_euclid(TAU).to_degrees());
            }
            Kind::Point { p: q } => {
                self.head("POINT", p);
                self.p(10, *q);
            }
            Kind::Polyline(l) => self.polyline(p, &l.verts, l.closed, l.width),
            Kind::Ellipse { .. } | Kind::Spline(_) => {
                let c = &e.kind.curves()[0];
                self.polyline(p, &flat(c), false, 0.0);
            }
            Kind::Text(t) => {
                for l in t.split_lines(false) {
                    self.head("TEXT", p);
                    self.p(10, l.pos);
                    self.f(40, l.height);
                    self.g(1, &l.content);
                    self.f(50, l.rotation.to_degrees());
                    self.f(41, l.width);
                    self.g(7, "STANDARD");
                }
            }
            Kind::Hatch(h) if h.fill == HatchFill::Mask => {}
            Kind::Hatch(h) if h.fill == HatchFill::Solid => {
                let tol = e.kind.bbox().size().len() * 1e-3;
                let loops: Vec<_> = h.loops.iter().map(|l| loop_points(l, tol)).collect();
                for q in crate::jww::quads(&loops) {
                    self.head("SOLID", p);
                    // Corners go in a Z.
                    self.p(10, q[0]);
                    self.p(11, q[1]);
                    self.p(12, q[3]);
                    self.p(13, q[2]);
                }
            }
            Kind::Hatch(h) => {
                let tol = e.kind.bbox().size().len() * 1e-4;
                for (a, b) in hatch::pattern_lines(h, tol).unwrap_or_default() {
                    self.entity(&Entity { props: p.clone(), kind: Kind::Line { a, b } });
                }
            }
            Kind::Insert(i) => {
                self.head("INSERT", p);
                self.g(2, self.names.block(&i.block).to_string());
                self.p(10, i.pos);
                self.f(41, i.sx);
                self.f(42, i.sy);
                self.f(50, i.rotation.to_degrees());
                // Attribute values as plain texts.
                if let Some(b) = self.doc.tables().blocks.get(&i.block) {
                    for t in document::attr_texts(b, i) {
                        self.entity(&Entity { props: p.clone(), kind: Kind::Text(t) });
                    }
                }
            }
            Kind::Dimension(d) => d.parts().into_iter().for_each(|kind| self.entity(&Entity { props: p.clone(), kind })),
            // Taken out or cut before, see `plainer`.
            Kind::Viewport(_) | Kind::Ray { .. } => {}
            Kind::Image(i) => i.parts().into_iter().for_each(|kind| self.entity(&Entity { props: p.clone(), kind })),
        }
    }
}
