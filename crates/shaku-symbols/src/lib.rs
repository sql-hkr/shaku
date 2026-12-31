//! Schematic symbols and the tools built on them: wiring, wire numbers, coil /
//! contact cross references, parts lists, ladder frames and piping.
pub mod circuit;
pub mod library;
pub mod net;
pub mod piping;
mod restore;
pub mod schematic;

pub use library::{Category, LIBRARY, Role, Symbol, get};
pub use restore::restore;

use shaku_core::entity::{PVertex, seg_curve};
use shaku_core::*;
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// Attribute tags carried by every symbol.
pub const TAG: &str = "TAG";
pub const VALUE: &str = "VALUE";
pub const XREF: &str = "XREF";

/// Layers written by the schematic commands. English names, so that files stay
/// portable between language settings.
pub const WIRE_LAYER: &str = "WIRE";
pub const WIRENO_LAYER: &str = "WIRENO";
pub const RUNG_LAYER: &str = "RUNGNO";
pub const SYMBOL_LAYER: &str = "SYMBOL";
pub const PIPE_LAYER: &str = "PIPE";
pub const PIPE_CL_LAYER: &str = "PIPE-CL";

/// Layer name without the slot that JWW files put in front: `0-1 WIRE`.
pub fn plain_name(layer: &str) -> &str {
    match layer.as_bytes() {
        [g, b'-', l, b' ', ..] if g.is_ascii_hexdigit() && l.is_ascii_hexdigit() => &layer[4..],
        _ => layer,
    }
}

/// Is the object on this schematic layer?
pub fn on_layer(doc: &Document, e: &Entity, name: &str) -> bool {
    plain_name(&doc.tables().layer(e.props.layer).name).eq_ignore_ascii_case(name)
}

pub fn schematic_layer(doc: &mut Document, name: &str) -> LayerId {
    let t = doc.tables();
    let same = |l: &Layer| plain_name(&l.name).eq_ignore_ascii_case(name);
    if let Some(id) = t.layer_by_name(name).or_else(|| t.layers.iter().find(|(_, l)| same(l)).map(|(i, _)| *i)) {
        return id;
    }
    let (color, lt) = match name {
        WIRE_LAYER => (3, style::CONTINUOUS),
        WIRENO_LAYER => (2, style::CONTINUOUS),
        RUNG_LAYER => (8, style::CONTINUOUS),
        PIPE_LAYER => (4, style::CONTINUOUS),
        PIPE_CL_LAYER => (1, "CENTER2"),
        _ => (7, style::CONTINUOUS),
    };
    doc.tables_mut().add_layer(Layer { color: Color::Aci(color), linetype: lt.into(), ..Layer::new(name) })
}

impl Symbol {
    pub fn name(&self, japanese: bool) -> &'static str {
        if japanese { self.ja } else { self.en }
    }

    /// Shapes of the symbol and its connections.
    pub fn parse(&self) -> (Vec<Entity>, Vec<Vec2>) {
        let (mut out, mut pins) = (vec![], vec![]);
        let mut put = |kind: Kind, dashed: bool| {
            let linetype = if dashed { LinetypeRef::Named("DASHED2".into()) } else { LinetypeRef::ByBlock };
            out.push(Entity {
                props: Props { color: Color::ByBlock, linetype, ltscale: if dashed { 0.5 } else { 1.0 }, ..Props::default() },
                kind,
            });
        };
        let solid = |v: Vec<PVertex>| Kind::Hatch(Hatch { loops: vec![v], fill: HatchFill::Solid });
        for st in self.body.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (op, rest) = st.split_at(1);
            let mut words = rest.split_whitespace();
            let count = if op == "T" { 3 } else { usize::MAX };
            let n: Vec<f64> = words.by_ref().take(count).map(|w| w.parse().unwrap_or(f64::NAN)).collect();
            let pts = || n.as_chunks::<2>().0.iter().map(|c| vec2(c[0], c[1])).collect::<Vec<_>>();
            match op {
                "L" | "H" | "Z" => {
                    let p = pts();
                    if p.len() == 2 {
                        put(Kind::Line { a: p[0], b: p[1] }, op == "H");
                    } else {
                        put(Kind::Polyline(Polyline::new(p, op == "Z")), op == "H");
                    }
                }
                "R" => {
                    let b = BBox::new(vec2(n[0], n[1]), vec2(n[2], n[3]));
                    put(Kind::Polyline(Polyline::new(b.corners(), true)), false);
                }
                "S" => {
                    let (b, r) = (BBox::new(vec2(n[0], n[1]), vec2(n[2], n[3])), n[4]);
                    // A quarter turn at each corner.
                    let (q, x, y) = ((PI / 8.0).tan(), vec2(r, 0.0), vec2(0.0, r));
                    let [a, b, c, d] = b.corners();
                    let v = [(a + y, q), (a + x, 0.0), (b - x, q), (b + y, 0.0), (c - y, q), (c - x, 0.0), (d + x, q), (d - y, 0.0)];
                    put(Kind::Polyline(Polyline { verts: v.map(|(p, bulge)| PVertex { p, bulge }).to_vec(), ..Polyline::new([], true) }), false);
                }
                "E" => {
                    // The major axis first.
                    let (major, ratio) = if n[2] >= n[3] { (vec2(n[2], 0.0), n[3] / n[2]) } else { (vec2(0.0, n[3]), n[2] / n[3]) };
                    put(Kind::Ellipse { c: vec2(n[0], n[1]), major, ratio, start: 0.0, sweep: TAU }, false);
                }
                "N" | "V" => {} // see `place_of`
                "F" => put(solid(pts().into_iter().map(Into::into).collect()), false),
                "C" => put(Kind::Circle { c: vec2(n[0], n[1]), r: n[2] }, false),
                "D" => {
                    let (c, r) = (vec2(n[0], n[1]), vec2(n[2], 0.0));
                    put(solid(vec![PVertex { p: c - r, bulge: 1.0 }, PVertex { p: c + r, bulge: 1.0 }]), false);
                }
                "A" => {
                    let start = n[3].to_radians();
                    let sweep = geom::norm_angle((n[4] - n[3]).to_radians());
                    put(Kind::Arc { c: vec2(n[0], n[1]), r: n[2], start, sweep }, false);
                }
                "T" => {
                    let mut t = Text::new(vec2(n[0], n[1]), n[2], words.collect::<Vec<_>>().join(" "));
                    (t.halign, t.valign) = (HAlign::Center, VAlign::Middle);
                    if !t.content.is_empty() {
                        put(Kind::Text(t), false);
                    }
                }
                "P" => pins.push(vec2(n[0], n[1])),
                _ => debug_assert!(false, "{}: unknown code {op}", self.id),
            }
        }
        (out, pins)
    }

    /// Place and height of the tag (`N`) or the value (`V`), when the symbol has its own.
    fn place_of(&self, op: &str) -> Option<(Vec2, f64)> {
        let rest = self.body.split(';').find_map(|s| s.trim().strip_prefix(op))?;
        let n: Vec<f64> = rest.split_whitespace().filter_map(|w| w.parse().ok()).collect();
        Some((vec2(n[0], n[1]), n[2]))
    }

    pub fn block(&self) -> Block {
        let (entities, pins) = self.parse();
        let b = entities.iter().fold(BBox::EMPTY, |b, e| b.union(&e.kind.bbox()));
        let text = |y: f64, h: f64, v: VAlign| {
            let mut t = Text::new(vec2(0.0, y), h, "");
            (t.halign, t.valign) = (HAlign::Center, v);
            t
        };
        // Above several wires that come from the top, texts would stand on one of them: beside the symbol.
        let beside = pins.iter().filter(|p| p.y > 0.0 && p.y >= b.max.y - 1e-6).count() > 1;
        let aside = |y: f64, t: Text| {
            if beside { Text { pos: vec2(b.max.x + 1.5, y), halign: HAlign::Left, valign: VAlign::Middle, ..t } } else { t }
        };
        let place = |op: &str, y: f64, else_: Text| match self.place_of(op) {
            Some((p, h)) => Text { pos: p, height: h, valign: VAlign::Middle, ..else_ },
            None => aside(y, else_),
        };
        let mut attdefs = vec![
            AttDef { tag: TAG.into(), text: place("N", 1.75, text(b.max.y + 1.0, 2.5, VAlign::Bottom)) },
            AttDef { tag: VALUE.into(), text: place("V", -1.5, text(b.min.y - 1.0, 2.0, VAlign::Top)) },
        ];
        if self.role != Role::Other {
            attdefs.push(AttDef { tag: XREF.into(), text: aside(-4.25, text(b.min.y - 4.5, 1.8, VAlign::Top)) });
        }
        Block { base: Vec2::ZERO, entities, attdefs, pins, sxf: None, source: None }
    }
}

/// Make sure the drawing has the symbol's block.
pub fn ensure(doc: &mut Document, sym: &Symbol) {
    if !doc.tables().blocks.contains_key(sym.id) {
        doc.tables_mut().blocks.insert(sym.id.into(), Arc::new(sym.block()));
    }
}

/// End points of the pieces a polyline vertex list describes (used by `net`).
pub(crate) fn segments(k: &Kind) -> Vec<(Vec2, Vec2)> {
    match k {
        Kind::Line { a, b } => vec![(*a, *b)],
        Kind::Polyline(p) => {
            let n = p.verts.len();
            let m = if p.closed { n } else { n.saturating_sub(1) };
            (0..m)
                .map(|i| seg_curve(p.verts[i], p.verts[(i + 1) % n].p))
                .map(|c| (c.start(), c.end()))
                .collect()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_symbol_is_well_formed() {
        let mut ids = HashSet::new();
        let mut bad = vec![];
        for s in LIBRARY {
            assert!(ids.insert(s.id), "duplicate {}", s.id);
            assert!(!s.en.is_empty() && !s.ja.is_empty());
            let (ents, pins) = s.parse();
            assert!(!ents.is_empty(), "{} is empty", s.id);
            assert!(ents.iter().all(|e| e.kind.is_valid()), "{} has a bad shape", s.id);
            for p in &pins {
                // On the 1.25 mm half grid.
                if (p.x / 1.25).fract() != 0.0 || (p.y / 1.25).fract() != 0.0 {
                    bad.push(format!("{} pin {p:?} off grid", s.id));
                }
                // Every connection touches the drawing.
                let near = ents.iter().any(|e| {
                    e.kind.curves().iter().any(|c| c.project(*p).1.near(*p, 0.05))
                        || matches!(e.kind, Kind::Hatch(_))
                        || e.kind.bbox().center().near(*p, 1e-9)
                });
                if !near && !p.near(Vec2::ZERO, 1e-9) {
                    bad.push(format!("{} pin {p:?} floats", s.id));
                }
            }
            assert!(s.id == "JUNCTION" || s.id.starts_with(s.category.start()), "{}", s.id);
            assert!(s.category.on_lines() || pins.is_empty(), "{}", s.id);
            for w in s.body.split(';').map(str::trim).filter(|w| !w.is_empty()) {
                // The last word of `T` is what is written there.
                let n = if w.starts_with('T') { 3 } else { usize::MAX };
                assert!(w[1..].split_whitespace().take(n).all(|x| x.parse::<f64>().is_ok()), "{}: {w}", s.id);
            }
            if s.role != Role::Other {
                assert!(pins.len() >= 2, "{}", s.id);
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
        // One table for each field, in order.
        let mut fields: Vec<Category> = LIBRARY.iter().map(|s| s.category).collect();
        fields.dedup();
        assert_eq!(fields, Category::ALL);
    }

    #[test]
    fn tags_and_values_can_have_their_own_place() {
        let b = get("AR_LEVEL").unwrap().block();
        assert_eq!((b.attdefs[0].text.pos, b.attdefs[1].text.pos), (vec2(8.5, 4.2), vec2(8.5, 0.9)));
        // Otherwise above and below.
        let b = get("SEQ_COIL").unwrap().block();
        assert!(b.attdefs[0].text.pos.y > 3.5 && b.attdefs[1].text.pos.y < -3.5);
    }

    #[test]
    fn texts_keep_off_the_wires_from_the_top() {
        let texts = |id: &str| get(id).unwrap().block().attdefs.into_iter().map(|a| (a.text.pos.x, a.text.halign)).collect::<Vec<_>>();
        // Three poles, 5 apart: beside the right one. Two pins on a level line: in the middle, as before.
        assert_eq!(texts("SEQ_MC3"), [(6.5, HAlign::Left); 3]);
        assert_eq!(texts("SEQ_COIL"), [(0.0, HAlign::Center); 3]);
        assert_eq!(texts("SEQ_A"), [(0.0, HAlign::Center); 3]);
    }

    #[test]
    fn furniture_has_its_real_size() {
        let size = |id: &str, sheet: f64| {
            let s = get(id).unwrap();
            s.block().entities.iter().fold(BBox::EMPTY, |b, e| b.union(&e.kind.bbox())).size() * s.size(sheet)
        };
        for sheet in [1.0, 50.0, 100.0] {
            assert!(size("FU_BED_S", sheet).near(vec2(1000.0, 2000.0), 1e-6));
            assert!(size("FU_KITCHEN", sheet).near(vec2(2550.0, 650.0), 1e-6));
        }
        assert!(size("AR_GRID", 50.0).near(vec2(400.0, 400.0), 1e-6));
    }
}
