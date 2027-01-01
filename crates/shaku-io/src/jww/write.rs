use super::archive::Writer;
use super::*;
use shaku_core::document::JwLook;
use shaku_core::entity::loop_points;
use shaku_core::style::aci_rgb;
use shaku_core::*;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

/// Version 6.00: read by every Jw_cad since 2007.
const VERSION: u32 = 600;
/// The first one that carries picture files. Jw_cad 10 writes Unicode in it.
const NEW: u32 = 700;

struct Ctx<'a> {
    version: u32,
    doc: &'a Document,
    slots: BTreeMap<LayerId, (usize, usize)>,
    scales: [f64; 16],
    blocks: BTreeMap<Arc<str>, u32>,
}

/// One JWW record. Lengths are already in paper millimetres.
enum Rec {
    Line(Vec2, Vec2),
    /// centre, radius, start, sweep, tilt, flatness, full
    Arc(Vec2, f64, f64, f64, f64, f64, bool),
    /// place, temporary
    Point(Vec2, bool),
    Text(Text),
    /// A picture: caption position, size and angle, and the string.
    Image(Text),
    Solid([Vec2; 4]),
    Block(Vec2, f64, f64, f64, u32),
}

struct Item {
    style: u8,
    color: u16,
    rgb: Option<Rgb>,
    width: u16,
    slot: (usize, usize),
    rec: Rec,
}

/// A number without the noise of the last digits.
fn short(v: f64) -> String {
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn colorref(c: Rgb) -> u32 {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}

/// The file, and the characters for which it had to be in Unicode.
pub fn write(doc: &Document) -> (Vec<u8>, String) {
    let w = file(doc, false);
    let w = if w.beyond.is_empty() { w } else { file(doc, true) };
    (w.out, w.beyond)
}

fn file(doc: &Document, wide: bool) -> Writer {
    let doc = &doc.view(MODEL);
    let t = doc.tables();
    let mut slots = BTreeMap::new();
    let mut names: Vec<String> = vec![String::new(); 256];
    let mut used = [false; 256];
    for (id, l) in &t.layers {
        if let Some((g, n, name)) = slot_of(&l.name) {
            slots.insert(*id, (g, n));
            used[g * 16 + n] = true;
            names[g * 16 + n] = name.to_string();
        }
    }
    for (id, l) in &t.layers {
        if !slots.contains_key(id) {
            // Everything beyond 256 layers shares the last one.
            let i = used.iter().position(|u| !u).unwrap_or(255);
            slots.insert(*id, (i / 16, i % 16));
            used[i] = true;
            names[i] = l.name.clone();
        }
    }
    let mut scales = [t.settings.scale; 16];
    for (s, g) in scales.iter_mut().zip(&t.settings.groups) {
        *s = g.scale;
    }
    let blocks = t.blocks.keys().enumerate().map(|(i, n)| (n.clone(), i as u32 + 1)).collect();
    let pictures = doc.used_pictures();
    let version = if pictures.is_empty() && !wide { VERSION } else { NEW };
    let ctx = Ctx { version, doc, slots, scales, blocks };

    let mut w = Writer::new(wide);
    ctx.header(&mut w, &names);
    // Jw_cad has its origin in the middle of the sheet.
    let middle = t.settings.sheet().center();
    let to_middle = Transform::translate(-middle);
    let items: Vec<Item> = if middle == Vec2::ZERO {
        doc.iter().flat_map(|(_, e)| ctx.items(e, None)).collect()
    } else {
        doc.iter().flat_map(|(_, e)| ctx.items(&Entity { props: e.props.clone(), kind: e.kind.transform(&to_middle) }, None)).collect()
    };
    ctx.list(&mut w, &items);
    w.count(t.blocks.len());
    for (name, b) in &t.blocks {
        w.object("CDataList", version as u16);
        base(&mut w, 1, 1, 0, (0, 0));
        w.u32s(&[ctx.blocks[name], 1, 0]);
        match b.sxf {
            Some(k) => w.string(&format!("{name}{SXF_MARK}{k}")),
            None => w.string(name),
        }
        let to_base = Transform::translate(-b.base);
        let items: Vec<Item> = b
            .entities
            .iter()
            .flat_map(|e| ctx.items(&Entity { props: e.props.clone(), kind: e.kind.transform(&to_base) }, Some(1.0)))
            .collect();
        ctx.list(&mut w, &items);
    }
    if version == NEW {
        match &pictures.rest {
            Some(b) => w.out.extend(&b.0),
            None => {
                w.u32(pictures.files.len() as u32);
                for p in &pictures.files {
                    w.string(&p.name);
                    w.u32(p.data.0.len() as u32);
                    if pictures.wide {
                        w.u32(0);
                    }
                    w.out.extend(&p.data.0);
                }
            }
        }
    }
    w
}

fn base(w: &mut Writer, style: u8, color: u16, width: u16, slot: (usize, usize)) {
    w.u32(0);
    w.u8(style);
    w.u16(color);
    w.u16(width);
    w.u16(slot.1 as u16);
    w.u16(slot.0 as u16);
    w.u16(0);
}

impl Ctx<'_> {
    fn header(&self, w: &mut Writer, names: &[String]) {
        let t = self.doc.tables();
        let s = &t.settings;
        let look: &JwLook = s.jw.as_deref().unwrap_or(&LOOK);
        w.out.extend(b"JwwData.");
        w.u32(self.version);
        w.string("");
        let size = |p: &(u32, f64, f64)| (p.1 - s.paper.0).abs() + (p.2 - s.paper.1).abs();
        w.u32(PAPERS.iter().min_by(|a, b| size(a).total_cmp(&size(b))).map_or(3, |p| p.0));
        let current = self.slots.get(&t.current_layer).copied().unwrap_or((0, 0));
        w.u32(current.0 as u32);
        let mut states = [[2u32; 16]; 16];
        for (id, l) in &t.layers {
            let (g, n) = self.slots[id];
            states[g][n] = if !l.is_shown() { 0 } else if l.locked { 1 } else { 2 };
        }
        for g in 0..16 {
            // Every group needs a write layer, which is always visible: take one
            // that is not meant to be hidden or locked.
            let own = if g == current.0 { current.1 } else { states[g].iter().position(|s| *s == 2).unwrap_or(0) };
            w.u32(if g == current.0 { 3 } else { 2 });
            w.u32(own as u32);
            w.f64(self.scales[g]);
            w.u32(0);
            #[allow(clippy::needless_range_loop)]
            for n in 0..16 {
                w.u32(if n == own { 3 } else { states[g][n] });
                w.u32(0);
            }
        }
        w.u32s(&[0; 14 + 5 + 1]);
        w.u32(-(1 + 200i32) as u32); // widths in 1/100 mm
        w.f64s(&[0.0, 0.0, 1.0]);
        w.u32s(&[0, 0]);
        w.f64s(&[5.0, 0.0, 0.0, 0.0, 0.0]);
        names.iter().for_each(|n| w.string(n));
        for g in 0..16 {
            w.string(s.groups.get(g).map_or("", |g| &g.name));
        }
        w.f64s(&[0.0, 0.0]);
        w.u32(0);
        w.f64s(&[0.0, 0.0, 200.0]);
        w.u32(1);
        w.f64s(&[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        for _ in 0..8 {
            w.f64s(&[0.0; 3]);
            w.u32(0);
        }
        w.f64s(&[0.0; 3]);
        w.u32(0);
        w.f64s(&[0.0; 3]);
        w.u32(1);
        w.f64s(&[0.0; 11]);
        // Jw_cad's own default pens.
        const PENS: [Rgb; 10] = [
            Rgb(255, 255, 255),
            Rgb(0, 192, 192),
            Rgb(0, 0, 0),
            Rgb(0, 192, 0),
            Rgb(192, 192, 0),
            Rgb(192, 0, 192),
            Rgb(0, 0, 255),
            Rgb(0, 128, 128),
            Rgb(255, 0, 128),
            Rgb(192, 192, 192),
        ];
        for p in PENS {
            w.u32s(&[colorref(p), 1]);
        }
        for (n, p) in PENS.into_iter().enumerate() {
            let mm = s.pens.get(&PEN_ACI[n]).filter(|_| n > 0).copied().unwrap_or(0.25);
            w.u32s(&[colorref(if n == 0 { p } else { Rgb(0, 0, 0) }), ((mm * 100.0).round() as u32).clamp(1, 500)]);
            w.f64(look.radii[n]);
        }
        look.lines.iter().for_each(|l| w.u32s(l));
        look.rough.iter().for_each(|l| w.u32s(l));
        look.long.iter().for_each(|l| w.u32s(l));
        w.u32s(&look.discs);
        w.u32s(&[1, 0, 0, 1, 0, 0, 0, 0, 20]);
        w.u32s(&[0; 5]);
        w.f64s(&[0.0; 5]);
        w.f64s(&[0.0; 4]);
        w.u32s(&[0, 0xC0C0C0]);
        for i in 0..257u32 {
            w.u32s(&[colorref(PENS[(i % 10) as usize]), 1]);
        }
        for i in 0..257u32 {
            w.string("");
            w.u32s(&[colorref(PENS[(i % 10) as usize]), 25]);
            w.f64(0.5);
        }
        for _ in 0..33 {
            w.u32s(&[0xFFFF_FFFF, 32, 1, 10]);
        }
        for _ in 0..33 {
            w.string("");
            w.u32(0);
            w.f64s(&[0.0; 10]);
        }
        // Text types 1–10, as in a fresh Jw_cad.
        for (h, gap, pen) in [
            (2.0, 0.0, 1),
            (2.5, 0.0, 1),
            (3.0, 0.5, 2),
            (4.0, 0.5, 2),
            (5.0, 0.5, 3),
            (6.0, 1.0, 3),
            (7.0, 1.0, 4),
            (8.0, 1.0, 4),
            (9.0, 1.0, 5),
            (10.0, 1.0, 5),
        ] {
            w.f64s(&[h, h, gap]);
            w.u32(pen);
        }
        w.f64s(&[3.0, 3.0, 0.5]);
        w.u32s(&[2, 3]);
        w.f64s(&[0.0, 0.0]);
        w.u32(0);
        w.f64s(&[0.0; 6]);
    }

    fn pen(&self, e: &Entity) -> (u16, Rgb) {
        let l = self.doc.tables().layer(e.props.layer);
        let c = if matches!(e.props.color, Color::ByLayer | Color::ByBlock) { l.color } else { e.props.color };
        let rgb = match c {
            Color::Aci(7) | Color::ByLayer | Color::ByBlock => return (2, Rgb(0, 0, 0)),
            Color::Aci(i) => {
                if let Some(p) = PEN_ACI.iter().skip(1).position(|a| *a == i) {
                    return (p as u16 + 1, aci_rgb(i));
                }
                aci_rgb(i)
            }
            Color::True(c) => c,
        };
        let d = |a: Rgb| {
            let f = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
            f(a.0, rgb.0) + f(a.1, rgb.1) + f(a.2, rgb.2)
        };
        ((1..10).min_by_key(|&i| d(aci_rgb(PEN_ACI[i as usize]))).unwrap_or(2), rgb)
    }

    fn style(&self, e: &Entity) -> u8 {
        let t = self.doc.tables();
        let name: &str = match &e.props.linetype {
            LinetypeRef::Named(n) => n,
            _ => &t.layer(e.props.layer).linetype,
        };
        if let Some(s) = STYLES.iter().find(|s| s.1.eq_ignore_ascii_case(name)) {
            return s.0;
        }
        match t.linetype(name).map_or(0, |l| l.pattern.len()) {
            0 => 1,
            1 | 2 => 2,
            3 | 4 => 5,
            _ => 7,
        }
    }

    /// `unit`: inside a block, where lengths keep the block's own units.
    fn items(&self, e: &Entity, unit: Option<f64>) -> Vec<Item> {
        let slot = self.slots.get(&e.props.layer).copied().unwrap_or((0, 0));
        let k = 1.0 / unit.unwrap_or(self.scales[slot.0]);
        let (color, rgb) = self.pen(e);
        let weight = e.props.weight.or(self.doc.tables().layer(e.props.layer).weight).unwrap_or(0);
        let mut out = vec![];
        let mut put = |rec: Rec| {
            let is_solid = matches!(rec, Rec::Solid(_));
            out.push(Item {
                style: if matches!(rec, Rec::Line(..) | Rec::Arc(..)) { self.style(e) } else { 1 },
                color: if is_solid { 10 } else { color },
                rgb: is_solid.then_some(rgb),
                width: weight,
                slot,
                rec,
            });
        };
        let curve = |c: &Curve, put: &mut dyn FnMut(Rec)| match c {
            Curve::Line { a, b } => put(Rec::Line(*a * k, *b * k)),
            Curve::Arc { .. } | Curve::Ellipse { .. } => match Kind::from(c.clone()) {
                Kind::Circle { c, r } => put(Rec::Arc(c * k, r * k, 0.0, TAU, 0.0, 1.0, true)),
                Kind::Arc { c, r, start, sweep } => put(Rec::Arc(c * k, r * k, start, sweep, 0.0, 1.0, false)),
                Kind::Ellipse { c, major, ratio, start, sweep } => put(Rec::Arc(
                    c * k,
                    major.len() * k,
                    start,
                    sweep,
                    major.angle(),
                    ratio,
                    sweep >= TAU - 1e-9,
                )),
                _ => {}
            },
            Curve::Spline(s) => {
                for w in s.flatten(s.size() * 1e-4).windows(2) {
                    put(Rec::Line(w[0] * k, w[1] * k));
                }
            }
        };
        match &e.kind {
            Kind::Point { p } => put(Rec::Point(*p * k, self.style(e) == AUXILIARY)),
            Kind::Text(t) => {
                for mut l in t.split_lines(true) {
                    l.pos = l.pos * k;
                    l.height *= k;
                    put(Rec::Text(l));
                }
            }
            // Taken out or cut before, see `plainer`.
            Kind::Ray { .. } => {}
            Kind::Hatch(h) if h.fill == HatchFill::Mask => {}
            Kind::Hatch(h) if h.fill == HatchFill::Solid => {
                let tol = e.kind.bbox().size().len() * 5e-4;
                let loops: Vec<Vec<Vec2>> = h.loops.iter().map(|l| loop_points(l, tol)).collect();
                for q in quads(&loops) {
                    put(Rec::Solid(q.map(|p| p * k)));
                }
            }
            Kind::Hatch(h) => {
                let tol = e.kind.bbox().size().len() * 1e-4;
                for (a, b) in hatch::pattern_lines(h, tol).unwrap_or_default() {
                    put(Rec::Line(a * k, b * k));
                }
            }
            Kind::Insert(i) => {
                if let Some(n) = self.blocks.get(&i.block) {
                    put(Rec::Block(i.pos * k, i.sx * k, i.sy * k, i.rotation, *n));
                    if let Some(b) = self.doc.tables().blocks.get(&i.block) {
                        for t in document::attr_texts(b, i) {
                            for mut l in t.split_lines(true) {
                                l.pos = l.pos * k;
                                l.height *= k;
                                put(Rec::Text(l));
                            }
                        }
                    }
                }
            }
            Kind::Image(i) => {
                let mut extra: Vec<String> = i.extra.split(',').map(String::from).collect();
                // The angle is only touched when it has changed.
                if let Some(a) = extra.get_mut(3)
                    && let Ok(old) = a.trim().parse::<f64>()
                    && geom::signed_angle(old.to_radians() - i.rotation).abs() > 1e-9
                {
                    *a = short(i.rotation.to_degrees());
                }
                let tail = if i.extra.is_empty() { String::new() } else { format!(",{}", extra.join(",")) };
                let s = format!("^@BM{},{},{}{tail}", i.file, short(i.width * k), short(i.height * k));
                put(Rec::Image(Text { rotation: i.rotation + i.tilt, cell: true, ..Text::new(i.pos * k, i.label * k, s) }));
            }
            Kind::Dimension(d) => {
                // Lines, arrow heads and text. Jw_cad's own dimension record is
                // not written because its SXF fields could not be verified.
                for mut kind in d.parts() {
                    // Jw_cad marks the ends with points, and a dot would become a pile of strips.
                    if let (Kind::Hatch(_), Arrow::Dot) = (&kind, d.style.arrow) {
                        kind = Kind::Point { p: kind.bbox().center() };
                    }
                    out.extend(self.items(&Entity { props: e.props.clone(), kind }, unit));
                }
            }
            kind => {
                for c in kind.curves() {
                    curve(&c, &mut put);
                }
            }
        }
        out
    }

    fn list(&self, w: &mut Writer, items: &[Item]) {
        let schema = self.version as u16;
        w.count(items.len());
        for i in items {
            let class = match i.rec {
                Rec::Line(..) => "CDataSen",
                Rec::Arc(..) => "CDataEnko",
                Rec::Point(..) => "CDataTen",
                Rec::Text(_) | Rec::Image(_) => "CDataMoji",
                Rec::Solid(_) => "CDataSolid",
                Rec::Block(..) => "CDataBlock",
            };
            w.object(class, schema);
            let width = if matches!(i.rec, Rec::Text(_) | Rec::Image(_)) { 0 } else { i.width };
            base(w, i.style, i.color, width, i.slot);
            match &i.rec {
                Rec::Line(a, b) => w.f64s(&[a.x, a.y, b.x, b.y]),
                Rec::Arc(c, r, s, sweep, tilt, flat, full) => {
                    w.f64s(&[c.x, c.y, *r, *s, *sweep, *tilt, *flat]);
                    w.u32(*full as u32);
                }
                Rec::Point(p, temporary) => {
                    w.f64s(&[p.x, p.y]);
                    w.u32(*temporary as u32);
                }
                Rec::Text(t) | Rec::Image(t) => {
                    let end = t.pos + Vec2::polar(t.rotation, t.line_width(&t.content));
                    w.f64s(&[t.pos.x, t.pos.y, end.x, end.y]);
                    let (font, kind) = super::font_out(t.font.as_deref());
                    w.u32(kind); // free size
                    w.f64s(&[t.height * t.width, t.height, t.spacing * t.height, t.rotation.to_degrees()]);
                    w.string(font);
                    w.string(&t.content);
                }
                Rec::Solid(p) => {
                    p.iter().for_each(|p| w.f64s(&[p.x, p.y]));
                    w.u32(colorref(i.rgb.unwrap_or(Rgb(0, 0, 0))));
                }
                Rec::Block(p, sx, sy, a, n) => {
                    w.f64s(&[p.x, p.y, *sx, *sy, *a]);
                    w.u32(*n);
                }
            }
        }
    }
}

/// Cover an even-odd region with trapezoids, since JWW solids have four corners.
pub(crate) fn quads(loops: &[Vec<Vec2>]) -> Vec<[Vec2; 4]> {
    if let [l] = loops {
        // One convex piece of up to four corners needs no cutting.
        if l.len() == 3 || (l.len() == 4 && convex(l)) {
            return vec![[l[0], l[1], l[2], l[l.len() - 1]]];
        }
    }
    let mut ys: Vec<f64> = loops.iter().flatten().map(|p| p.y).collect();
    let edges: Vec<(Vec2, Vec2)> = loops
        .iter()
        .flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
        .map(|(a, b)| if a.y <= b.y { (a, b) } else { (b, a) })
        .collect();
    // Self-intersections split the bands too. Quadratic, so only for modest outlines.
    if edges.len() <= 400 {
        for i in 0..edges.len() {
            for j in i + 1..edges.len() {
                let (p, q) = (edges[i], edges[j]);
                ys.extend(Curve::Line { a: p.0, b: p.1 }.intersect(&Curve::Line { a: q.0, b: q.1 }).iter().map(|h| h.p.y));
            }
        }
    }
    ys.sort_by(f64::total_cmp);
    let span = ys.last().unwrap_or(&0.0) - ys.first().unwrap_or(&0.0);
    ys.dedup_by(|a, b| (*a - *b).abs() < span * 1e-7);
    let mut out = vec![];
    for w in ys.windows(2) {
        let m = (w[0] + w[1]) / 2.0;
        let x = |e: &(Vec2, Vec2), y: f64| e.0.x + (e.1.x - e.0.x) * ((y - e.0.y) / (e.1.y - e.0.y)).clamp(0.0, 1.0);
        let mut cut: Vec<&(Vec2, Vec2)> = edges.iter().filter(|e| e.0.y <= m && e.1.y > m).collect();
        cut.sort_by(|a, b| x(a, m).total_cmp(&x(b, m)));
        for p in cut.as_chunks::<2>().0 {
            out.push([
                vec2(x(p[0], w[0]), w[0]),
                vec2(x(p[1], w[0]), w[0]),
                vec2(x(p[1], w[1]), w[1]),
                vec2(x(p[0], w[1]), w[1]),
            ]);
        }
    }
    out
}

fn convex(l: &[Vec2]) -> bool {
    let n = l.len();
    let s: Vec<f64> = (0..n).map(|i| (l[(i + 1) % n] - l[i]).cross(l[(i + 2) % n] - l[(i + 1) % n])).collect();
    s.iter().all(|x| *x >= 0.0) || s.iter().all(|x| *x <= 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_cover_the_area() {
        let sq = |a: f64, b: f64| vec![vec2(a, a), vec2(b, a), vec2(b, b), vec2(a, b)];
        let area = |q: &[[Vec2; 4]]| q.iter().map(|q| geom::signed_area(q).abs()).sum::<f64>();
        assert!((area(&quads(&[sq(0.0, 10.0), sq(3.0, 6.0)])) - 91.0).abs() < 1e-6);
        assert_eq!(quads(&[sq(0.0, 1.0)]).len(), 1);
        let l = vec![vec2(0., 0.), vec2(4., 0.), vec2(4., 1.), vec2(1., 1.), vec2(1., 4.), vec2(0., 4.)];
        assert!((area(&quads(&[l])) - 7.0).abs() < 1e-6);
    }
}
