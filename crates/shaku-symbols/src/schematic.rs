//! Placing symbols, numbering, cross references, parts lists and ladder frames.
use crate::net::{is_wire, nets, tolerance};
use crate::*;
use shaku_core::geom::{dist_to_segment, signed_angle};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;

/// Next free device tag: `MC1`, `MC2`, … A device on another sheet has its name there as well.
pub fn next_tag(doc: &Document, prefix: &str) -> String {
    let max = doc
        .everywhere()
        .filter_map(|(_, _, e)| if let Kind::Insert(i) = &e.kind { i.attr(TAG)?.strip_prefix(prefix)?.parse::<u32>().ok() } else { None })
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

fn takes_symbols(doc: &Document, e: &Entity) -> bool {
    is_wire(doc, e)
        || (on_layer(doc, e, PIPE_LAYER) && matches!(e.kind, Kind::Line { .. } | Kind::Polyline(_)))
}

/// Wire or single-line pipe under `p`: the point on it and the symbol angle.
/// Vertical wires use −90°, which puts contacts the way JIS C 0617 draws them.
pub fn wire_at(doc: &Document, p: Vec2, r: f64) -> Option<(Vec2, f64)> {
    let mut best: Option<(f64, Vec2, f64)> = None;
    for (id, e) in doc.iter() {
        if !takes_symbols(doc, e) || !doc.is_editable(id, e) || !e.kind.bbox().grow(r).contains(p) {
            continue;
        }
        for (a, b) in segments(&e.kind) {
            let d = dist_to_segment(p, a, b);
            if d <= r && best.is_none_or(|x| d < x.0) {
                let u = (b - a).unit();
                let mut ang = signed_angle(u.angle());
                if ang >= PI / 2.0 - 1e-9 {
                    ang -= PI;
                } else if ang < -PI / 2.0 - 1e-9 {
                    ang += PI;
                }
                best = Some((d, a + u * (p - a).dot(u), ang));
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Insert a symbol and open the wires between its pins.
pub fn place(doc: &mut Document, sym: &Symbol, pos: Vec2, rotation: f64, scale: f64, tag: &str, value: &str) -> Id {
    ensure(doc, sym);
    let layer = schematic_layer(doc, SYMBOL_LAYER);
    let mut ins = Insert { sx: scale, sy: scale, rotation, ..Insert::new(sym.id, pos) };
    for (k, v) in [(TAG, tag), (VALUE, value)] {
        if !v.is_empty() {
            ins.set_attr(k, v);
        }
    }
    let pins = doc.pins_of(&ins);
    cut_wires(doc, &pins);
    doc.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Insert(ins) })
}

/// Remove wire between pins that lie on the same straight piece.
fn cut_wires(doc: &mut Document, pins: &[Vec2]) {
    let tol = tolerance(doc);
    let ids: Vec<Id> = doc.iter().filter(|(i, e)| takes_symbols(doc, e) && doc.is_editable(*i, e)).map(|(i, _)| i).collect();
    for id in ids {
        let e = doc.get(id).expect("listed above").clone();
        for (a, b) in segments(&e.kind) {
            let u = (b - a).unit();
            let mut on: Vec<Vec2> = pins.iter().copied().filter(|p| dist_to_segment(*p, a, b) <= tol).collect();
            if on.len() < 2 {
                continue;
            }
            on.sort_by(|p, q| (*p - a).dot(u).total_cmp(&(*q - a).dot(u)));
            if let Some(parts) = edit::break_at(&e.kind, on[0], on[on.len() - 1]) {
                doc.remove(id);
                for kind in parts {
                    doc.insert(Entity { props: e.props.clone(), kind });
                }
            }
            break;
        }
    }
}

/// The numbers at the wires.
pub fn wire_numbers(doc: &Document) -> impl Iterator<Item = (Id, &Entity)> {
    doc.iter().filter(|(_, e)| on_layer(doc, e, WIRENO_LAYER) && matches!(e.kind, Kind::Text(_))).map(|(i, e)| (i, &**e))
}

/// Number every net, top to bottom and left to right. Earlier numbers are replaced.
pub fn number_wires(doc: &mut Document, start: u32) -> usize {
    let layer = schematic_layer(doc, WIRENO_LAYER);
    let old: Vec<Id> = wire_numbers(doc).map(|x| x.0).collect();
    old.into_iter().for_each(|i| doc.remove(i));
    let k = doc.settings().scale;
    let mut labels: Vec<(Vec2, Text)> = vec![];
    for n in nets(doc) {
        let mut segs: Vec<(Vec2, Vec2)> = n.wires.iter().filter_map(|w| doc.get(*w)).flat_map(|e| segments(&e.kind)).collect();
        // Longest piece, horizontal ones first.
        let score = |s: &(Vec2, Vec2)| s.0.dist(s.1) * if (s.0.y - s.1.y).abs() < 1e-6 * k { 2.0 } else { 1.0 };
        segs.sort_by(|a, b| score(b).total_cmp(&score(a)));
        let Some(&(a, b)) = segs.first() else { continue };
        let bb = BBox::of(segs.iter().flat_map(|s| [s.0, s.1]));
        let ang = geom::readable_angle((b - a).angle());
        // Away from dots and branches in the middle of the piece.
        let ends: Vec<Vec2> = segs[1..].iter().flat_map(|s| [s.0, s.1]).collect();
        let clear = |t: &f64| !ends.iter().any(|e| e.near(a.lerp(b, *t), 2.0 * k));
        let mid = a.lerp(b, [0.5, 0.3, 0.7, 0.15, 0.85].into_iter().find(clear).unwrap_or(0.5));
        let mut t = Text::new(mid + Vec2::polar(ang + PI / 2.0, 0.6 * k), 2.0 * k, "");
        (t.rotation, t.halign, t.valign) = (ang, HAlign::Center, VAlign::Bottom);
        labels.push((vec2(bb.min.x, bb.max.y), t));
    }
    let row = 2.0 * k;
    labels.sort_by(|a, b| {
        let y = |p: &Vec2| (-p.y / row).round();
        y(&a.0).total_cmp(&y(&b.0)).then(a.0.x.total_cmp(&b.0.x))
    });
    let n = labels.len();
    for (i, (_, mut t)) in labels.into_iter().enumerate() {
        t.content = (start + i as u32).to_string();
        doc.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Text(t) });
    }
    n
}

/// Rung number next to a position, or a sheet zone such as `B3` without rungs.
fn place_name(doc: &Document, rungs: &[(Vec2, String)], p: Vec2) -> String {
    let mm = doc.settings().scale;
    // The ladder whose numbers are next on the left, and in it the rung that
    // `p` lies on or hangs below: branches are drawn under their rung.
    let column = rungs.iter().map(|r| r.0.x).filter(|x| *x <= p.x).fold(f64::NEG_INFINITY, f64::max);
    let own = rungs.iter().filter(|r| !column.is_finite() || (r.0.x - column).abs() < mm);
    let far = |r: &Vec2| if r.y >= p.y - mm { r.y - p.y } else { (p.y - r.y) * 1e6 };
    if let Some(r) = own.min_by(|a, b| far(&a.0).total_cmp(&far(&b.0))) {
        return r.1.clone();
    }
    let k = mm * 50.0;
    let e = doc.extents();
    let col = ((p.x - e.min.x) / k).floor().max(0.0) as u32 + 1;
    let row = ((e.max.y - p.y) / k).floor().clamp(0.0, 25.0) as u8;
    format!("{}{col}", (b'A' + row) as char)
}

/// Middle of the right edge: the same point whatever the alignment, which some
/// formats do not keep.
fn right_middle(t: &Text) -> Vec2 {
    let c = t.corners();
    c[1].mid(c[2])
}

/// Contacts of this device have no coil by nature: inputs (X) and those worked
/// by hand, by heat or by position.
pub fn needs_coil(s: &Symbol, tag: &str) -> bool {
    let own = |p: &str| tag.strip_prefix(p).is_some_and(|n| n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit() || c == '-'));
    matches!(s.role, Role::ContactA | Role::ContactB) && !tag.is_empty() && s.prefix != "THR" && !own("X") && !own("THR")
}

/// Symbols of the library in the model and on all layouts: a circuit goes on from sheet to sheet.
pub fn symbols(doc: &Document) -> impl Iterator<Item = (Space, Id, &Insert, &'static Symbol)> {
    doc.everywhere().filter_map(|(at, id, e)| if let Kind::Insert(i) = &e.kind { Some((at, id, i, get(&i.block)?)) } else { None })
}

/// Names of the devices that have a coil on any sheet.
fn with_coil(doc: &Document) -> HashSet<String> {
    symbols(doc).filter(|s| s.3.role == Role::Coil).map(|s| s.2.attr(TAG).unwrap_or_default().to_string()).collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Referenced {
    /// Without those on locked layers.
    pub coils: usize,
    /// Devices with contacts and no coil on any sheet.
    pub orphans: Vec<String>,
    /// References that should say something else, but are on locked layers.
    pub locked: usize,
}

/// Write contact positions at each coil and the coil position at each contact.
pub fn cross_reference(doc: &mut Document) -> Referenced {
    let rungs: Vec<(Vec2, String)> = doc
        .iter()
        .filter(|(_, e)| on_layer(doc, e, RUNG_LAYER))
        .filter_map(|(_, e)| if let Kind::Text(t) = &e.kind { Some((right_middle(t), t.content.clone())) } else { None })
        .collect();
    #[derive(Default)]
    struct Device {
        coils: Vec<(Id, String)>,
        a: Vec<(Id, String)>,
        b: Vec<(Id, String)>,
        needs_coil: bool,
    }
    let mut devices: BTreeMap<String, Device> = BTreeMap::new();
    for (id, e) in doc.iter() {
        let Kind::Insert(i) = &e.kind else { continue };
        let (Some(s), Some(tag)) = (get(&i.block), i.attr(TAG)) else { continue };
        if tag.is_empty() || s.role == Role::Other {
            continue;
        }
        let at = (id, place_name(doc, &rungs, i.pos));
        let d = devices.entry(tag.to_string()).or_default();
        d.needs_coil |= needs_coil(s, tag);
        match s.role {
            Role::Coil => d.coils.push(at),
            Role::ContactA => d.a.push(at),
            _ => d.b.push(at),
        }
    }
    let known = with_coil(doc);
    let mut out = Referenced::default();
    let mut locked = 0;
    // Whether it could be written.
    let mut set = |id: Id, v: String| {
        let Some(e) = doc.get(id) else { return false };
        let Kind::Insert(mut i) = e.kind.clone() else { return false };
        if doc.tables().layer(e.props.layer).locked {
            locked += (i.attr(XREF).unwrap_or_default() != v) as usize;
            return false;
        }
        i.set_attr(XREF, v);
        doc.set_kind(id, Kind::Insert(i));
        true
    };
    for (tag, d) in &devices {
        let list = |v: &[(Id, String)]| v.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(",");
        let mut s = vec![];
        if !d.a.is_empty() {
            s.push(format!("a:{}", list(&d.a)));
        }
        if !d.b.is_empty() {
            s.push(format!("b:{}", list(&d.b)));
        }
        for (id, _) in &d.coils {
            out.coils += set(*id, s.join(" ")) as usize;
        }
        let home = if d.coils.is_empty() { String::new() } else { format!("({})", list(&d.coils)) };
        for (id, _) in d.a.iter().chain(&d.b) {
            set(*id, home.clone());
        }
        if d.needs_coil && !known.contains(tag) {
            out.orphans.push(tag.clone());
        }
    }
    out.locked = locked;
    out
}

#[derive(Debug, PartialEq)]
pub struct Part {
    pub symbol: &'static Symbol,
    pub value: String,
    pub tags: Vec<String>,
    pub count: usize,
}

impl PartialEq for Symbol {
    fn eq(&self, o: &Symbol) -> bool {
        self.id == o.id
    }
}

/// Devices in the model and on all layouts. Contacts belong to their coil and are not counted;
/// neither are junctions and other symbols without a tag prefix.
pub fn parts(doc: &Document) -> Vec<Part> {
    let coil_tags = with_coil(doc);
    let text = |i: &Insert, k: &str| i.attr(k).unwrap_or_default().to_string();
    // The value is often written at only one of the symbols of a device.
    let mut values: HashMap<(&str, String), String> = HashMap::new();
    for (_, _, i, s) in symbols(doc).filter(|x| !text(x.2, VALUE).is_empty()) {
        values.entry((s.id, text(i, TAG))).or_insert_with(|| text(i, VALUE));
    }
    let mut m: BTreeMap<(usize, String), Part> = BTreeMap::new();
    for (_, _, i, s) in symbols(doc) {
        let (mut value, tag) = (text(i, VALUE), text(i, TAG));
        if value.is_empty() && !tag.is_empty() {
            value = values.get(&(s.id, tag.clone())).cloned().unwrap_or_default();
        }
        let contact = matches!(s.role, Role::ContactA | Role::ContactB) && coil_tags.contains(&tag);
        if s.id == "JUNCTION" || contact || (s.prefix.is_empty() && !matches!(s.category, Category::Wiring | Category::Service)) {
            continue;
        }
        let order = LIBRARY.iter().position(|x| x.id == s.id).unwrap_or(0);
        let p = m.entry((order, value.clone())).or_insert(Part { symbol: s, value, tags: vec![], count: 0 });
        // Several contacts of one push button are one device.
        if tag.is_empty() || !p.tags.contains(&tag) {
            p.count += 1;
        }
        if !tag.is_empty() && !p.tags.contains(&tag) {
            p.tags.push(tag);
        }
    }
    m.into_values().collect()
}

/// Table drawn with lines and texts; `at` is its top left corner. With a heading, that row is
/// centred and numbers stand at the right.
pub fn table(at: Vec2, k: f64, widths: &[f64], rows: &[Vec<String>], heading: bool) -> Vec<Kind> {
    let h = 6.0 * k;
    let total: f64 = widths.iter().sum::<f64>() * k;
    let bottom = at.y - h * rows.len() as f64;
    let mut out = vec![];
    for i in 0..=rows.len() {
        let y = at.y - h * i as f64;
        out.push(Kind::Line { a: vec2(at.x, y), b: vec2(at.x + total, y) });
    }
    let mut x = at.x;
    for (c, w) in std::iter::once(&0.0).chain(widths).enumerate() {
        x += w * k;
        out.push(Kind::Line { a: vec2(x, at.y), b: vec2(x, bottom) });
        for (r, row) in rows.iter().enumerate() {
            if let Some(s) = row.get(c).filter(|s| !s.is_empty()) {
                let mut t = Text::new(vec2(x + 1.0 * k, at.y - h * (r as f64 + 0.5)), 2.5 * k, s.clone());
                t.valign = VAlign::Middle;
                // Squeeze long texts into the cell.
                let room = (widths[c] - 2.0) * k;
                let w = t.line_width(s);
                if w > room {
                    t.width = (room / w).max(0.3);
                }
                let number = s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || " .,+-%".contains(c));
                if heading && (r == 0 || number) {
                    (t.halign, t.pos.x) = if r == 0 { (HAlign::Center, x + widths[c] / 2.0 * k) } else { (HAlign::Right, x + (widths[c] - 1.0) * k) };
                }
                out.push(Kind::Text(t));
            }
        }
    }
    out
}

pub struct Ladder {
    /// Upper left corner.
    pub at: Vec2,
    /// Paper millimetres.
    pub width: f64,
    pub pitch: f64,
    pub rungs: u32,
    pub first: u32,
}

/// Rails, empty rungs and rung numbers.
pub fn ladder(doc: &mut Document, l: &Ladder) {
    let k = doc.settings().scale;
    let wire = schematic_layer(doc, WIRE_LAYER);
    let numbers = schematic_layer(doc, RUNG_LAYER);
    let (w, p) = (l.width * k, l.pitch * k);
    let height = p * (l.rungs as f64 + 1.0);
    let props = |layer| Props { layer, ..Props::default() };
    for x in [l.at.x, l.at.x + w] {
        doc.insert(Entity { props: props(wire), kind: Kind::Line { a: vec2(x, l.at.y), b: vec2(x, l.at.y - height) } });
    }
    for i in 0..l.rungs {
        let y = l.at.y - p * (i as f64 + 1.0);
        doc.insert(Entity { props: props(wire), kind: Kind::Line { a: vec2(l.at.x, y), b: vec2(l.at.x + w, y) } });
        let mut t = Text::new(vec2(l.at.x - 2.0 * k, y), 2.5 * k, (l.first + i).to_string());
        (t.halign, t.valign) = (HAlign::Right, VAlign::Middle);
        doc.insert(Entity { props: props(numbers), kind: Kind::Text(t) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Self-holding motor circuit: PB1 with MC1 in parallel, PB2 (NC), coil MC1.
    fn circuit() -> Document {
        let mut d = Document::new();
        ladder(&mut d, &Ladder { at: Vec2::ZERO, width: 100.0, pitch: 15.0, rungs: 2, first: 1 });
        let s = |n: &str| get(n).unwrap();
        for (id, x, y, tag) in [
            ("SEQ_PB_A", 20.0, -15.0, "PB1"),
            ("SEQ_PB_B", 50.0, -15.0, "PB2"),
            ("SEQ_COIL", 80.0, -15.0, "MC1"),
            ("SEQ_A", 20.0, -30.0, "MC1"),
            ("SEQ_PL", 80.0, -30.0, "PL1"),
        ] {
            let (p, a) = wire_at(&d, vec2(x, y + 0.5), 1.0).unwrap();
            assert_eq!((p, a), (vec2(x, y), 0.0));
            place(&mut d, s(id), p, a, 1.0, tag, "");
        }
        d
    }

    #[test]
    fn symbols_cut_the_wires() {
        let mut d = circuit();
        // Rung 1 falls into four pieces, rung 2 into three.
        let wires = d.iter().filter(|(_, e)| is_wire(&d, e)).count();
        assert_eq!(wires, 2 + 4 + 3);
        // Left rail, right rail, 2 between symbols on rung 1, 1 on rung 2.
        assert_eq!(nets(&d).len(), 5);
        assert_eq!(number_wires(&mut d, 1), 5);
        assert_eq!(number_wires(&mut d, 1), 5);
        let l = d.tables().layer_by_name(WIRENO_LAYER).unwrap();
        assert_eq!(d.iter().filter(|(_, e)| e.props.layer == l).count(), 5);
    }

    #[test]
    fn crossing_is_not_connected_until_dotted() {
        let mut d = Document::new();
        let layer = schematic_layer(&mut d, WIRE_LAYER);
        let mut wire = |a, b| d.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Line { a, b } });
        wire(vec2(0., 0.), vec2(20., 0.));
        let v = wire(vec2(10., -10.), vec2(10., 10.));
        assert!(net::missing_junctions(&d, v).is_empty());
        assert_eq!(nets(&d).len(), 2);
        place(&mut d, get("JUNCTION").unwrap(), vec2(10., 0.), 0.0, 1.0, "", "");
        assert_eq!(nets(&d).len(), 1);
        // A tee gets its dot suggested.
        let t = d.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Line { a: vec2(5., 0.), b: vec2(5., 9.) } });
        assert_eq!(net::missing_junctions(&d, t), vec![vec2(5., 0.)]);
        assert_eq!(nets(&d).len(), 1);
    }

    #[test]
    fn cross_reference_and_parts() {
        let mut d = circuit();
        assert_eq!(cross_reference(&mut d), Referenced { coils: 1, ..Referenced::default() });
        let x: Vec<String> = d
            .iter()
            .filter_map(|(_, e)| if let Kind::Insert(i) = &e.kind { i.attr(XREF).map(String::from) } else { None })
            .collect();
        assert_eq!(x, ["a:2", "(1)"]);
        let p = parts(&d);
        let names: Vec<_> = p.iter().map(|p| (p.symbol.id, p.count)).collect();
        assert_eq!(names, [("SEQ_PB_A", 1), ("SEQ_PB_B", 1), ("SEQ_COIL", 1), ("SEQ_PL", 1)]);
        assert_eq!(next_tag(&d, "PB"), "PB3");
    }

    #[test]
    fn vertical_wires_turn_the_symbol() {
        let mut d = Document::new();
        let layer = schematic_layer(&mut d, WIRE_LAYER);
        d.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Line { a: vec2(0., 0.), b: vec2(0., 50.) } });
        let (p, a) = wire_at(&d, vec2(0.3, 20.), 1.0).unwrap();
        assert!(p.near(vec2(0., 20.), 1e-9) && (a + PI / 2.0).abs() < 1e-9);
        place(&mut d, get("SEQ_A").unwrap(), p, a, 1.0, "R1", "");
        assert_eq!(nets(&d).len(), 2);
    }
}
