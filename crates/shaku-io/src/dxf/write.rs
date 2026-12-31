//! DXF for AutoCAD 2007 and later (AC1021, UTF-8).
use super::*;
use shaku_core::entity::EM_PER_CAP;
use shaku_core::style::{CONTINUOUS, nearest_aci};
use shaku_core::*;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::fmt::{Display, Write};
use std::sync::Arc;

struct Out {
    s: String,
    handle: u64,
}

impl Out {
    fn g(&mut self, code: i32, v: impl Display) {
        let _ = writeln!(self.s, "{code:>3}\n{v}");
    }
    fn f(&mut self, code: i32, v: f64) {
        // Shortest text that reads back to the same number.
        let _ = writeln!(self.s, "{code:>3}\n{v:?}");
    }
    fn p(&mut self, code: i32, p: Vec2) {
        self.f(code, p.x);
        self.f(code + 10, p.y);
        self.f(code + 20, 0.0);
    }
    fn p2(&mut self, code: i32, p: Vec2) {
        self.f(code, p.x);
        self.f(code + 10, p.y);
    }
    fn new_handle(&mut self) -> u64 {
        self.handle += 1;
        self.handle
    }
    fn h(&mut self, code: i32, h: u64) {
        self.g(code, format_args!("{h:X}"));
    }
}

// Fixed handles of the structures that refer to each other.
const MODEL: u64 = 0x20;
const PAPER: u64 = 0x21;
const ROOT_DICT: u64 = 0xC;
const LAYOUT_DICT: u64 = 0x1A;
const MODEL_LAYOUT: u64 = 0x22;
const PAPER_LAYOUT: u64 = 0x23;
const FIRST_FREE: u64 = 0x100;

/// A layout: name, sheet, block record, object and the names of block and tab.
struct Sheet {
    space: Space,
    name: String,
    paper: (f64, f64),
    rec: u64,
    object: u64,
    block: String,
    tab: usize,
}

/// AutoCAD keeps wipeouts in an extension that has to be named. It does no harm without one.
const WIPEOUT_CLASS: &str = "  0\nCLASS\n  1\nWIPEOUT\n  2\nAcDbWipeout\n  3\nWipeOut\n 90\n127\n 91\n0\n280\n0\n281\n1\n";

struct Ctx<'a> {
    doc: &'a Document,
    out: Out,
    /// Anonymous blocks holding the picture of each dimension.
    dims: Vec<(String, u64, Entity)>,
    layer_names: BTreeMap<LayerId, String>,
    /// Known early only if there are layouts, whose viewports refer to layers.
    layer_handles: BTreeMap<LayerId, u64>,
    /// Entities of a layout say so.
    paper: bool,
    /// Handles of the objects of each group, one list for each space.
    groups: BTreeMap<(u64, u32), Vec<u64>>,
}

pub fn write(doc: &Document) -> Vec<u8> {
    let at = doc.space();
    let doc = &doc.view(shaku_core::MODEL);
    let mut layer_names: BTreeMap<LayerId, String> = BTreeMap::new();
    for (id, l) in &doc.tables().layers {
        let mut n = clean_name(&l.name);
        while layer_names.values().any(|x| x.eq_ignore_ascii_case(&n)) {
            n.push('_');
        }
        layer_names.insert(*id, n);
    }
    let mut c = Ctx { doc, out: Out { s: String::new(), handle: FIRST_FREE }, dims: vec![], layer_names, layer_handles: BTreeMap::new(), paper: false, groups: BTreeMap::new() };
    // Entities first: they decide which anonymous blocks exist.
    for (_, e) in doc.iter() {
        c.entity(e, MODEL);
    }
    let mut entities = std::mem::take(&mut c.out.s);

    let t = doc.tables();
    // The layout one is on, or the first, is the "active" one: its objects go with those of the
    // model, those of the others into their blocks.
    let front = t.layout(at).or(t.layouts.first()).map(|l| l.id);
    let mut sheets: Vec<Sheet> = vec![];
    let mut rest = 0;
    for (i, l) in t.layouts.iter().enumerate() {
        let (rec, object, block) = if Some(l.id) == front {
            (PAPER, PAPER_LAYOUT, "*Paper_Space".into())
        } else {
            rest += 1;
            (c.out.new_handle(), c.out.new_handle(), format!("*Paper_Space{}", rest - 1))
        };
        let mut name = clean_name(&l.name);
        while name.eq_ignore_ascii_case("Model") || sheets.iter().any(|s| s.name.to_lowercase() == name.to_lowercase()) {
            name.push('_');
        }
        sheets.push(Sheet { space: l.id, name, paper: l.paper, rec, object, block, tab: i + 1 });
    }
    sheets.sort_by_key(|s| s.rec != PAPER);
    let mut bodies = vec![];
    if !sheets.is_empty() {
        c.layer_handles = t.layers.keys().map(|l| (*l, c.out.new_handle())).collect();
        c.paper = true;
        for s in &sheets {
            // Every layout has a viewport of its own that stands for the sheet.
            let p = vec2(s.paper.0, s.paper.1);
            let own = Viewport { target: p * 0.5, scale: 1.0, ..Viewport::fit(BBox::new(Vec2::ZERO, p), &BBox::EMPTY) };
            c.viewport(&own, &Props::default(), s.rec, 1);
            let mut n = 1;
            for (_, e) in doc.iter_in(s.space) {
                match &e.kind {
                    Kind::Viewport(v) => {
                        n += 1;
                        c.viewport(v, &e.props, s.rec, n);
                    }
                    _ => c.entity(e, s.rec),
                }
            }
            bodies.push(std::mem::take(&mut c.out.s));
        }
        c.paper = false;
        entities += &std::mem::take(&mut bodies[0]);
    } else {
        sheets.push(Sheet { space: 0, name: "Layout1".into(), paper: t.settings.paper, rec: PAPER, object: PAPER_LAYOUT, block: "*Paper_Space".into(), tab: 1 });
        bodies.push(String::new());
    }
    let mut records: Vec<(String, u64)> = vec![("*Model_Space".into(), MODEL)];
    records.extend(sheets.iter().map(|s| (s.block.clone(), s.rec)));
    let user: Vec<(Arc<str>, Arc<Block>, u64)> =
        t.blocks.iter().map(|(n, b)| (n.clone(), b.clone(), c.out.new_handle())).collect();
    c.out.s.clear();
    for (n, b, rec) in &user {
        records.push((clean_name(n), *rec));
        c.block(&clean_name(n), b.base, *rec, 0, |c| {
            for e in &b.entities {
                c.entity(e, *rec);
            }
            for a in &b.attdefs {
                c.attribute("ATTDEF", &a.tag, &a.text, &Props::default(), *rec);
            }
        });
    }
    let mut i = 0;
    while i < c.dims.len() {
        let (name, rec, e) = c.dims[i].clone();
        records.push((name.clone(), rec));
        c.block(&name, Vec2::ZERO, rec, 1, |c| {
            if let Kind::Dimension(d) = &e.kind {
                for kind in d.parts() {
                    c.entity(&Entity { props: e.props.clone(), kind }, rec);
                }
            }
        });
        i += 1;
    }
    let blocks = std::mem::take(&mut c.out.s);
    c.tables(&records, &sheets);
    let tables = std::mem::take(&mut c.out.s);
    // Only what stands in a space: parts of blocks cannot be in a group.
    c.groups.retain(|(rec, _), v| v.len() > 1 && (*rec == MODEL || sheets.iter().any(|s| s.rec == *rec)));
    c.objects(&sheets);
    let objects = std::mem::take(&mut c.out.s);

    let mut o = Out { s: String::with_capacity(entities.len() + blocks.len() + 20_000), handle: c.out.handle };
    header(&mut o, doc, &c.layer_names, at != shaku_core::MODEL);
    for (name, body) in [("CLASSES", WIPEOUT_CLASS), ("TABLES", &tables), ("BLOCKS", ""), ("ENTITIES", &entities), ("OBJECTS", &objects)] {
        o.g(0, "SECTION");
        o.g(2, name);
        if name == "BLOCKS" {
            begin_block(&mut o, "*Model_Space", Vec2::ZERO, MODEL, 0);
            end_block(&mut o, MODEL);
            for (s, body) in sheets.iter().zip(&bodies) {
                begin_block(&mut o, &s.block, Vec2::ZERO, s.rec, 0);
                o.s.push_str(body);
                end_block(&mut o, s.rec);
            }
            o.s.push_str(&blocks);
        }
        o.s.push_str(body);
        o.g(0, "ENDSEC");
    }
    o.g(0, "EOF");
    // The seed has to be above every handle, known only now.
    let seed = format!("{:X}", o.handle + 1);
    o.s.replacen("@HANDSEED@", &seed, 1).into_bytes()
}

fn header(o: &mut Out, doc: &Document, layers: &BTreeMap<LayerId, String>, on_paper: bool) {
    let s = doc.settings();
    let e = doc.extents();
    let e = if e.is_empty() { BBox::new(Vec2::ZERO, vec2(1.0, 1.0)) } else { e };
    o.g(0, "SECTION");
    o.g(2, "HEADER");
    let mut v = |name: &str, f: &mut dyn FnMut(&mut Out)| {
        o.g(9, name);
        f(o);
    };
    v("$ACADVER", &mut |o| o.g(1, "AC1021"));
    v("$DWGCODEPAGE", &mut |o| o.g(3, "ANSI_932"));
    v("$INSBASE", &mut |o| o.p(10, Vec2::ZERO));
    v("$EXTMIN", &mut |o| o.p(10, e.min));
    v("$EXTMAX", &mut |o| o.p(10, e.max));
    v("$LIMMIN", &mut |o| o.p2(10, Vec2::ZERO));
    v("$LIMMAX", &mut |o| o.p2(10, vec2(s.paper.0, s.paper.1) * s.scale));
    v("$LTSCALE", &mut |o| o.f(40, s.ltscale * s.scale));
    v("$TEXTSIZE", &mut |o| o.f(40, s.text_height * s.scale));
    v("$DIMSCALE", &mut |o| o.f(40, s.scale));
    v("$CLAYER", &mut |o| o.g(8, layers.get(&doc.tables().current_layer).map_or("0", |n| n)));
    v("$INSUNITS", &mut |o| o.g(70, 4));
    v("$MEASUREMENT", &mut |o| o.g(70, 1));
    if on_paper {
        v("$TILEMODE", &mut |o| o.g(70, 0));
    }
    v("$HANDSEED", &mut |o| o.g(5, "@HANDSEED@"));
    o.g(0, "ENDSEC");
}

fn begin_block(o: &mut Out, name: &str, base: Vec2, rec: u64, flags: i32) {
    let h = o.new_handle();
    o.g(0, "BLOCK");
    o.h(5, h);
    o.h(330, rec);
    o.g(100, "AcDbEntity");
    o.g(8, "0");
    o.g(100, "AcDbBlockBegin");
    o.g(2, name);
    o.g(70, flags);
    o.p(10, base);
    o.g(3, name);
    o.g(1, "");
}

fn end_block(o: &mut Out, rec: u64) {
    let h = o.new_handle();
    o.g(0, "ENDBLK");
    o.h(5, h);
    o.h(330, rec);
    o.g(100, "AcDbEntity");
    o.g(8, "0");
    o.g(100, "AcDbBlockEnd");
}

impl Ctx<'_> {
    fn block(&mut self, name: &str, base: Vec2, rec: u64, flags: i32, body: impl FnOnce(&mut Self)) {
        begin_block(&mut self.out, name, base, rec, flags);
        body(self);
        end_block(&mut self.out, rec);
    }

    fn table(&mut self, name: &str, handle: u64, n: usize, body: impl FnOnce(&mut Self, u64)) {
        let o = &mut self.out;
        o.g(0, "TABLE");
        o.g(2, name);
        o.h(5, handle);
        o.h(330, 0);
        o.g(100, "AcDbSymbolTable");
        o.g(70, n);
        if name == "DIMSTYLE" {
            o.g(100, "AcDbDimStyleTable");
        }
        body(self, handle);
        self.out.g(0, "ENDTAB");
    }

    fn record(&mut self, kind: &str, class: &str, handle: Option<u64>, owner: u64) {
        let o = &mut self.out;
        let h = handle.unwrap_or_else(|| o.new_handle());
        o.g(0, kind);
        o.h(if kind == "DIMSTYLE" { 105 } else { 5 }, h);
        o.h(330, owner);
        o.g(100, "AcDbSymbolTableRecord");
        o.g(100, class);
    }

    fn tables(&mut self, records: &[(String, u64)], sheets: &[Sheet]) {
        let doc = self.doc;
        let t = doc.tables();
        self.table("VPORT", 0x8, 1, |c, own| {
            c.record("VPORT", "AcDbViewportTableRecord", None, own);
            let e = doc.extents();
            let (mid, h) = if e.is_empty() { (Vec2::ZERO, 297.0) } else { (e.center(), e.size().y.max(e.size().x / 1.5).max(1.0)) };
            let o = &mut c.out;
            o.g(2, "*Active");
            o.g(70, 0);
            o.p2(10, Vec2::ZERO);
            o.p2(11, vec2(1.0, 1.0));
            o.p2(12, mid);
            o.p2(13, Vec2::ZERO);
            o.p2(14, vec2(10.0, 10.0));
            o.p2(15, vec2(10.0, 10.0));
            // View direction straight down.
            o.p2(16, Vec2::ZERO);
            o.f(36, 1.0);
            o.p(17, Vec2::ZERO);
            o.f(40, h * 1.1);
            o.f(41, 1.5);
            o.f(42, 50.0);
        });
        let lts: Vec<&Linetype> = t.linetypes.iter().filter(|l| !l.pattern.is_empty()).collect();
        self.table("LTYPE", 0x5, lts.len() + 3, |c, own| {
            for (n, h) in [("ByBlock", 0x14), ("ByLayer", 0x15), (CONTINUOUS, 0x16)] {
                c.record("LTYPE", "AcDbLinetypeTableRecord", Some(h), own);
                c.out.g(2, n);
                c.out.g(70, 0);
                c.out.g(3, "");
                c.out.g(72, 65);
                c.out.g(73, 0);
                c.out.f(40, 0.0);
            }
            for l in lts {
                c.record("LTYPE", "AcDbLinetypeTableRecord", None, own);
                let o = &mut c.out;
                o.g(2, clean_name(&l.name));
                o.g(70, 0);
                o.g(3, &l.description);
                o.g(72, 65);
                o.g(73, l.pattern.len());
                o.f(40, l.pattern.iter().map(|x| x.abs()).sum());
                for x in &l.pattern {
                    o.f(49, *x);
                    o.g(74, 0);
                }
            }
        });
        self.table("LAYER", 0x2, t.layers.len(), |c, own| {
            for (id, l) in &t.layers {
                c.record("LAYER", "AcDbLayerTableRecord", c.layer_handles.get(id).copied(), own);
                let name = c.layer_names[id].clone();
                let o = &mut c.out;
                o.g(2, name);
                o.g(70, if l.locked { 4 } else { 0 });
                let aci = match l.color {
                    Color::Aci(i) => i,
                    Color::True(rgb) => nearest_aci(rgb),
                    _ => 7,
                } as i32;
                o.g(62, if l.visible { aci } else { -aci });
                if let Color::True(r) = l.color {
                    o.g(420, (r.0 as u32) << 16 | (r.1 as u32) << 8 | r.2 as u32);
                }
                o.g(6, clean_name(&l.linetype));
                o.g(290, l.plot as i32);
                o.g(370, l.weight.map_or(-3, dxf_weight));
                o.h(390, 0xF);
            }
        });
        self.table("STYLE", 0x3, 1, |c, own| {
            c.record("STYLE", "AcDbTextStyleTableRecord", Some(0x11), own);
            let o = &mut c.out;
            o.g(2, "Standard");
            o.g(70, 0);
            o.f(40, 0.0);
            o.f(41, 1.0);
            o.f(50, 0.0);
            o.g(71, 0);
            o.f(42, 2.5);
            o.g(3, "msgothic.ttc");
            o.g(4, "");
        });
        self.table("VIEW", 0x6, 0, |_, _| {});
        self.table("UCS", 0x7, 0, |_, _| {});
        self.table("APPID", 0x9, 1, |c, own| {
            c.record("APPID", "AcDbRegAppTableRecord", Some(0x12), own);
            c.out.g(2, "ACAD");
            c.out.g(70, 0);
        });
        self.table("DIMSTYLE", 0xA, 1, |c, own| {
            c.record("DIMSTYLE", "AcDbDimStyleTableRecord", Some(0x27), own);
            c.out.g(2, "Standard");
            c.out.g(70, 0);
            let st = c.doc.settings().dim_style();
            c.dimstyle(&st, false);
        });
        self.table("BLOCK_RECORD", 0x1, records.len(), |c, own| {
            for (n, h) in records {
                c.record("BLOCK_RECORD", "AcDbBlockTableRecord", Some(*h), own);
                c.out.g(2, n);
                let layout = sheets.iter().find(|s| s.rec == *h).map_or(0, |s| s.object);
                c.out.h(340, if *h == MODEL { MODEL_LAYOUT } else { layout });
            }
        });
    }

    /// Style variables, plain or as overrides attached to one dimension.
    fn dimstyle(&mut self, s: &DimStyle, xdata: bool) {
        let o = &mut self.out;
        let mut f = |code: i32, v: f64| {
            if xdata {
                o.g(1070, code);
                o.f(1040, v);
            } else {
                o.f(code, v);
            }
        };
        f(40, s.scale);
        f(41, s.arrow_size);
        f(42, s.ext_offset);
        f(44, s.ext_beyond);
        f(140, s.text_height);
        f(142, if s.arrow == Arrow::Tick { s.arrow_size * 0.6 } else { 0.0 });
        f(147, s.text_gap);
        f(144, s.factor);
        // An override has to be able to take the affixes away again.
        let bare = s.prefix.is_empty() && s.suffix.is_empty();
        if !bare || (xdata && !self.doc.settings().dim.is_plain()) {
            let post = if bare { String::new() } else { format!("{}<>{}", s.prefix, s.suffix) };
            if xdata {
                o.g(1070, 3);
                o.g(1000, post);
            } else {
                o.g(3, post);
            }
        }
        for (code, v) in [(77, 1), (73, 0), (74, 0), (78, 8), (271, s.decimals as i32)] {
            if xdata {
                o.g(1070, code);
                o.g(1070, v);
            } else {
                o.g(code, v);
            }
        }
    }

    fn objects(&mut self, sheets: &[Sheet]) {
        let doc = self.doc;
        let o = &mut self.out;
        let dict = |o: &mut Out, h: u64, owner: u64, items: &[(&str, u64)]| {
            o.g(0, "DICTIONARY");
            o.h(5, h);
            o.h(330, owner);
            o.g(100, "AcDbDictionary");
            o.g(281, 1);
            for (n, h) in items {
                o.g(3, n);
                o.h(350, *h);
            }
        };
        dict(o, ROOT_DICT, 0, &[("ACAD_GROUP", 0xD), ("ACAD_LAYOUT", LAYOUT_DICT), ("ACAD_PLOTSTYLENAME", 0xE)]);
        let groups: Vec<(String, u64, &Vec<u64>)> = self.groups.values().enumerate().map(|(i, v)| (format!("*A{}", i + 1), o.new_handle(), v)).collect();
        dict(o, 0xD, ROOT_DICT, &groups.iter().map(|g| (g.0.as_str(), g.1)).collect::<Vec<_>>());
        for (_, h, all) in &groups {
            o.g(0, "GROUP");
            o.h(5, *h);
            o.h(330, 0xD);
            o.g(100, "AcDbGroup");
            o.g(300, "");
            o.g(70, 1);
            o.g(71, 1);
            all.iter().for_each(|h| o.h(340, *h));
        }
        o.g(0, "ACDBDICTIONARYWDFLT");
        o.h(5, 0xE);
        o.h(330, ROOT_DICT);
        o.g(100, "AcDbDictionary");
        o.g(281, 1);
        o.g(3, "Normal");
        o.h(350, 0xF);
        o.g(100, "AcDbDictionaryWithDefault");
        o.h(340, 0xF);
        o.g(0, "ACDBPLACEHOLDER");
        o.h(5, 0xF);
        o.h(330, 0xE);
        let mut names: Vec<(&str, u64)> = sheets.iter().map(|s| (s.name.as_str(), s.object)).collect();
        names.push(("Model", MODEL_LAYOUT));
        dict(o, LAYOUT_DICT, ROOT_DICT, &names);
        let s = doc.settings();
        let model = ("Model", MODEL_LAYOUT, MODEL, 0, 1024, s.paper, s.scale);
        // Without layouts the empty one has the sheet of the model.
        let all = sheets.iter().map(|x| (x.name.as_str(), x.object, x.rec, x.tab, 0, x.paper, if x.space == 0 { s.scale } else { 1.0 }));
        for (name, h, rec, tab, flags, paper, scale) in std::iter::once(model).chain(all) {
            o.g(0, "LAYOUT");
            o.h(5, h);
            o.h(330, LAYOUT_DICT);
            o.g(100, "AcDbPlotSettings");
            o.g(1, "");
            o.g(2, "none_device");
            o.g(4, "");
            o.g(6, "");
            for c in [40, 41, 42, 43] {
                o.f(c, 0.0);
            }
            o.f(44, paper.0);
            o.f(45, paper.1);
            for c in [46, 47, 48, 49, 140, 141] {
                o.f(c, 0.0);
            }
            o.f(142, 1.0);
            o.f(143, scale);
            o.g(70, flags);
            o.g(72, 1);
            o.g(73, 0);
            o.g(74, 1);
            o.g(7, "");
            o.g(75, 16);
            o.f(147, 1.0);
            o.f(148, 0.0);
            o.f(149, 0.0);
            o.g(100, "AcDbLayout");
            o.g(1, name);
            o.g(70, 1);
            o.g(71, tab);
            o.p2(10, Vec2::ZERO);
            o.p2(11, vec2(paper.0, paper.1));
            o.p(12, Vec2::ZERO);
            o.p(14, Vec2::ZERO);
            o.p(15, vec2(paper.0, paper.1));
            o.f(146, 0.0);
            o.p(13, Vec2::ZERO);
            o.p(16, vec2(1.0, 0.0));
            o.p(17, vec2(0.0, 1.0));
            o.g(76, 0);
            o.h(330, rec);
        }
    }

    fn head(&mut self, kind: &str, p: &Props, owner: u64) -> u64 {
        let layer = self.layer_names.get(&p.layer).cloned().unwrap_or_else(|| "0".into());
        let o = &mut self.out;
        let h = o.new_handle();
        if let Some(g) = p.group.filter(|_| !matches!(kind, "ATTRIB" | "ATTDEF" | "SEQEND")) {
            self.groups.entry((owner, g)).or_default().push(h);
        }
        o.g(0, kind);
        o.h(5, h);
        o.h(330, owner);
        o.g(100, "AcDbEntity");
        if self.paper {
            o.g(67, 1);
        }
        o.g(8, layer);
        match &p.linetype {
            LinetypeRef::ByLayer => {}
            LinetypeRef::ByBlock => o.g(6, "ByBlock"),
            LinetypeRef::Named(n) => o.g(6, clean_name(n)),
        }
        match p.color {
            Color::ByLayer => {}
            Color::ByBlock => o.g(62, 0),
            Color::Aci(i) => o.g(62, i),
            Color::True(r) => {
                o.g(62, nearest_aci(r));
                o.g(420, (r.0 as u32) << 16 | (r.1 as u32) << 8 | r.2 as u32);
            }
        }
        if p.ltscale != 1.0 {
            o.f(48, p.ltscale);
        }
        if let Some(w) = p.weight {
            o.g(370, dxf_weight(w));
        }
        h
    }

    fn entity(&mut self, e: &Entity, owner: u64) {
        let p = &e.props;
        match &e.kind {
            Kind::Line { a, b } => {
                self.head("LINE", p, owner);
                self.out.g(100, "AcDbLine");
                self.out.p(10, *a);
                self.out.p(11, *b);
            }
            Kind::Ray { p: q, d, both } => {
                self.head(if *both { "XLINE" } else { "RAY" }, p, owner);
                self.out.g(100, if *both { "AcDbXline" } else { "AcDbRay" });
                self.out.p(10, *q);
                self.out.p(11, *d);
            }
            Kind::Circle { c, r } => {
                self.head("CIRCLE", p, owner);
                self.out.g(100, "AcDbCircle");
                self.out.p(10, *c);
                self.out.f(40, *r);
            }
            Kind::Arc { c, r, start, sweep } => {
                self.head("ARC", p, owner);
                self.out.g(100, "AcDbCircle");
                self.out.p(10, *c);
                self.out.f(40, *r);
                self.out.g(100, "AcDbArc");
                self.out.f(50, start.to_degrees());
                self.out.f(51, geom::norm_angle(start + sweep).to_degrees());
            }
            Kind::Ellipse { c, major, ratio, start, sweep } => {
                // DXF wants the longer axis first.
                let (major, ratio, start) = if *ratio > 1.0 {
                    (major.perp() * *ratio, 1.0 / ratio, start - TAU / 4.0)
                } else {
                    (*major, *ratio, *start)
                };
                let start = geom::norm_angle(start);
                self.head("ELLIPSE", p, owner);
                self.out.g(100, "AcDbEllipse");
                self.out.p(10, *c);
                self.out.p(11, major);
                self.out.f(40, ratio.max(1e-6));
                let full = *sweep >= TAU - 1e-9;
                self.out.f(41, if full { 0.0 } else { start });
                self.out.f(42, if full { TAU } else { start + sweep });
            }
            Kind::Polyline(l) => {
                self.head("LWPOLYLINE", p, owner);
                let o = &mut self.out;
                o.g(100, "AcDbPolyline");
                o.g(90, l.verts.len());
                o.g(70, l.closed as i32);
                o.f(43, l.width);
                for v in &l.verts {
                    o.p2(10, v.p);
                    if v.bulge != 0.0 {
                        o.f(42, v.bulge);
                    }
                }
            }
            Kind::Spline(s) => {
                self.head("SPLINE", p, owner);
                let o = &mut self.out;
                o.g(100, "AcDbSpline");
                o.g(70, 8 | if s.weights.is_empty() { 0 } else { 4 });
                o.g(71, s.degree);
                o.g(72, s.knots.len());
                o.g(73, s.ctrl.len());
                o.g(74, 0);
                s.knots.iter().for_each(|k| o.f(40, *k));
                for (i, c) in s.ctrl.iter().enumerate() {
                    if let Some(w) = s.weights.get(i) {
                        o.f(41, *w);
                    }
                    o.p(10, *c);
                }
            }
            Kind::Point { p: q } => {
                self.head("POINT", p, owner);
                self.out.g(100, "AcDbPoint");
                self.out.p(10, *q);
            }
            Kind::Text(t) if t.tag.is_some() => self.attribute("ATTDEF", t.tag.as_deref().unwrap_or(""), t, p, owner),
            Kind::Text(t) if t.content.lines().count() > 1 => self.mtext(t, p, owner),
            Kind::Text(t) => {
                let one;
                let t = if t.cell {
                    let Some(x) = t.split_lines(false).into_iter().next() else { return };
                    one = x;
                    &one
                } else {
                    t
                };
                self.head("TEXT", p, owner);
                self.out.g(100, "AcDbText");
                self.text_body(t, &t.content);
                self.out.g(100, "AcDbText");
                if t.valign != VAlign::Baseline {
                    self.out.g(73, valign(t));
                }
            }
            Kind::Hatch(h) if h.fill == HatchFill::Mask => self.wipeout(h, p, owner),
            Kind::Hatch(h) => self.hatch(h, p, owner),
            Kind::Insert(i) => {
                let blocks = &self.doc.tables().blocks;
                let Some(b) = blocks.get(&i.block).cloned() else { return };
                let texts: Vec<(String, Text)> = b
                    .attdefs
                    .iter()
                    .filter_map(|a| {
                        let one = Block { base: b.base, attdefs: vec![a.clone()], ..Block::default() };
                        Some((a.tag.clone(), document::attr_texts(&one, i).pop()?))
                    })
                    .collect();
                let h = self.head("INSERT", p, owner);
                let o = &mut self.out;
                o.g(100, "AcDbBlockReference");
                if !texts.is_empty() {
                    o.g(66, 1);
                }
                o.g(2, clean_name(&i.block));
                o.p(10, i.pos);
                o.f(41, i.sx);
                o.f(42, i.sy);
                o.f(43, 1.0);
                o.f(50, i.rotation.to_degrees());
                if !texts.is_empty() {
                    for (tag, t) in &texts {
                        self.attribute("ATTRIB", tag, t, p, h);
                    }
                    self.head("SEQEND", p, h);
                }
            }
            Kind::Dimension(d) => self.dimension(e, d, owner),
            // The picture files stay behind; `lost_pictures` says so.
            Kind::Image(i) => i.parts().into_iter().for_each(|kind| self.entity(&Entity { props: p.clone(), kind }, owner)),
            // Written with their numbers by `write`; there are none elsewhere.
            Kind::Viewport(_) => {}
        }
    }

    fn viewport(&mut self, v: &Viewport, p: &Props, owner: u64, number: usize) {
        self.head("VIEWPORT", p, owner);
        let frozen: Vec<u64> = v.frozen.iter().filter_map(|l| self.layer_handles.get(l).copied()).collect();
        let o = &mut self.out;
        o.g(100, "AcDbViewport");
        o.p(10, v.center);
        o.f(40, v.width);
        o.f(41, v.height);
        o.g(68, if v.off { 0 } else { number });
        o.g(69, number);
        // The middle is given after turning.
        o.p2(12, v.target.rotate(v.turn));
        o.p2(13, Vec2::ZERO);
        o.p2(14, vec2(10.0, 10.0));
        o.p2(15, vec2(10.0, 10.0));
        o.p2(16, Vec2::ZERO);
        o.f(36, 1.0);
        o.p(17, Vec2::ZERO);
        o.f(42, 50.0);
        o.f(43, 0.0);
        o.f(44, 0.0);
        o.f(45, v.height * v.scale);
        o.f(50, 0.0);
        o.f(51, v.turn.to_degrees());
        o.g(72, 1000);
        frozen.into_iter().for_each(|h| o.h(331, h));
        o.g(90, 32768 | if v.off { OFF } else { 0 });
        o.g(1, "");
        o.g(281, 0);
        o.g(71, 1);
        o.g(74, 0);
    }

    fn text_body(&mut self, t: &Text, content: &str) {
        let o = &mut self.out;
        o.p(10, t.pos);
        o.f(40, t.em() / EM_PER_CAP);
        o.g(1, content.replace('\n', " "));
        o.f(50, t.rotation.to_degrees());
        o.f(41, t.width);
        o.g(7, "Standard");
        let h = match t.halign {
            HAlign::Left => 0,
            HAlign::Center => 1,
            HAlign::Right => 2,
        };
        o.g(72, h);
        if h != 0 || t.valign != VAlign::Baseline {
            o.p(11, t.pos);
        }
    }

    fn attribute(&mut self, kind: &str, tag: &str, t: &Text, p: &Props, owner: u64) {
        self.head(kind, p, owner);
        self.out.g(100, "AcDbText");
        self.text_body(t, &t.content);
        self.out.g(100, if kind == "ATTDEF" { "AcDbAttributeDefinition" } else { "AcDbAttribute" });
        if kind == "ATTDEF" {
            self.out.g(3, tag);
        }
        self.out.g(2, tag);
        self.out.g(70, 0);
        if t.valign != VAlign::Baseline {
            self.out.g(74, valign(t));
        }
    }

    fn mtext(&mut self, t: &Text, p: &Props, owner: u64) {
        self.head("MTEXT", p, owner);
        let o = &mut self.out;
        o.g(100, "AcDbMText");
        // MTEXT has no baseline: hang it from the top instead.
        let (pos, v) = match t.valign {
            VAlign::Baseline => {
                let top = t.em() / EM_PER_CAP + if t.cell { entity::CELL_DESCENT * t.em() } else { 0.0 };
                (t.pos + Vec2::polar(t.rotation + TAU / 4.0, top), 0)
            }
            VAlign::Top => (t.pos, 0),
            VAlign::Middle => (t.pos, 1),
            VAlign::Bottom => (t.pos, 2),
        };
        let h = match t.halign {
            HAlign::Left => 1,
            HAlign::Center => 2,
            HAlign::Right => 3,
        };
        o.p(10, pos);
        o.f(40, t.em() / EM_PER_CAP);
        o.f(41, 0.0);
        o.g(71, v * 3 + h);
        o.g(72, 1);
        let s = t.content.replace('\\', "\\\\").replace('{', "\\{").replace('}', "\\}").replace('\n', "\\P");
        let mut chars: Vec<char> = s.chars().collect();
        while chars.len() > 250 {
            let rest = chars.split_off(250);
            o.g(3, chars.into_iter().collect::<String>());
            chars = rest;
        }
        o.g(1, chars.into_iter().collect::<String>());
        o.g(7, "Standard");
        o.f(50, t.rotation.to_degrees());
    }

    /// A picture without a file, cut to the outline.
    fn wipeout(&mut self, h: &Hatch, p: &Props, owner: u64) {
        for l in &h.loops {
            let mut v = entity::loop_points(l, Kind::Hatch(h.clone()).bbox().size().len() * 1e-4);
            let b = BBox::of(v.iter().copied());
            let size = b.size();
            if v.len() < 3 || size.x <= 0.0 || size.y <= 0.0 {
                continue;
            }
            v.push(v[0]);
            self.head("WIPEOUT", p, owner);
            let o = &mut self.out;
            o.g(100, "AcDbWipeout");
            o.g(90, 0);
            o.p(10, b.min);
            o.p(11, vec2(size.x, 0.0));
            o.p(12, vec2(0.0, size.y));
            o.p2(13, vec2(1.0, 1.0));
            o.g(340, 0);
            o.g(70, 7);
            o.g(280, 1);
            o.g(281, 50);
            o.g(282, 50);
            o.g(283, 0);
            o.g(360, 0);
            o.g(71, 2);
            o.g(91, v.len());
            // Counted from the middle, downwards as in a picture.
            v.iter().for_each(|q| o.p2(14, vec2((q.x - b.min.x) / size.x - 0.5, 0.5 - (q.y - b.min.y) / size.y)));
        }
    }

    fn hatch(&mut self, h: &Hatch, p: &Props, owner: u64) {
        self.head("HATCH", p, owner);
        let o = &mut self.out;
        o.g(100, "AcDbHatch");
        o.p(10, Vec2::ZERO);
        o.f(210, 0.0);
        o.f(220, 0.0);
        o.f(230, 1.0);
        let (name, solid) = match &h.fill {
            HatchFill::Solid | HatchFill::Mask => ("SOLID", 1),
            HatchFill::Pattern { name, .. } => (name.as_str(), 0),
        };
        o.g(2, clean_name(name));
        o.g(70, solid);
        o.g(71, 0);
        o.g(91, h.loops.len());
        for (i, l) in h.loops.iter().enumerate() {
            o.g(92, if i == 0 { 3 } else { 2 });
            o.g(72, 1);
            o.g(73, 1);
            o.g(93, l.len());
            for v in l {
                o.p2(10, v.p);
                o.f(42, v.bulge);
            }
            o.g(97, 0);
        }
        o.g(75, 0);
        o.g(76, 1);
        if let HatchFill::Pattern { name, angle, scale } = &h.fill {
            o.f(52, angle.to_degrees());
            o.f(41, *scale);
            o.g(77, 0);
            let def = hatch::definition(name, *angle, *scale);
            o.g(78, def.len());
            for (a, org, off, dashes) in def {
                o.f(53, a.to_degrees());
                o.f(43, org.x);
                o.f(44, org.y);
                o.f(45, off.x);
                o.f(46, off.y);
                o.g(79, dashes.len());
                dashes.iter().for_each(|d| o.f(49, *d));
            }
        }
        o.g(98, 0);
    }

    fn dimension(&mut self, e: &Entity, d: &Dimension, owner: u64) {
        let name = format!("*D{}", self.dims.len() + 1);
        let rec = self.out.new_handle();
        self.dims.push((name.clone(), rec, e.clone()));
        self.head("DIMENSION", &e.props, owner);
        let mid = d.parts().iter().rev().find_map(|k| if let Kind::Text(t) = k { Some(t.pos) } else { None }).unwrap_or_default();
        let (kind, ten) = match d.kind {
            DimKind::Linear { .. } => (0, d.line_ends().map_or(Vec2::ZERO, |e| e.1)),
            DimKind::Diameter { c, on, .. } => (3, c + (c - on)),
            DimKind::Radius { c, .. } => (4, c),
            // Arc lengths are written as angles with the length as their text.
            DimKind::Angular { at, .. } | DimKind::ArcLength { at, .. } => (5, at),
            DimKind::Ordinate { base, y, .. } => (6 | if y { 0 } else { 64 }, base),
        };
        // The label sits where our own rule puts it, except for the leaders.
        let mid = match d.kind {
            DimKind::Radius { at, .. } | DimKind::Diameter { at, .. } => at,
            _ => mid,
        };
        let o = &mut self.out;
        o.g(100, "AcDbDimension");
        o.g(2, name);
        o.p(10, ten);
        o.p(11, mid);
        o.g(70, kind | 32);
        let own = matches!(d.kind, DimKind::ArcLength { .. }).then(|| d.label());
        o.g(1, own.as_deref().or(d.text.as_deref()).unwrap_or("").replace('\n', "\\P"));
        o.g(71, 5);
        o.f(42, if kind == 5 { d.measurement().to_radians() } else { d.measurement() });
        o.g(3, "Standard");
        match d.kind {
            DimKind::Linear { a, b, angle, .. } => {
                o.g(100, "AcDbAlignedDimension");
                o.p(13, a);
                o.p(14, b);
                o.f(50, angle.to_degrees());
                o.g(100, "AcDbRotatedDimension");
            }
            DimKind::Diameter { on, .. } => {
                o.g(100, "AcDbDiametricDimension");
                o.p(15, on);
                o.f(40, 0.0);
            }
            DimKind::Radius { on, .. } => {
                o.g(100, "AcDbRadialDimension");
                o.p(15, on);
                o.f(40, 0.0);
            }
            DimKind::Ordinate { on, at, .. } => {
                o.g(100, "AcDbOrdinateDimension");
                o.p(13, on);
                o.p(14, at);
            }
            DimKind::Angular { v, a, b, .. } | DimKind::ArcLength { c: v, a, b, .. } => {
                o.g(100, "AcDb3PointAngularDimension");
                o.p(13, a);
                o.p(14, b);
                o.p(15, v);
            }
        }
        if d.style != self.doc.settings().dim_style() {
            self.out.g(1001, "ACAD");
            self.out.g(1000, "DSTYLE");
            self.out.g(1002, "{");
            self.dimstyle(&d.style, true);
            self.out.g(1002, "}");
        }
    }
}

fn valign(t: &Text) -> i32 {
    match t.valign {
        VAlign::Baseline => 0,
        VAlign::Bottom => 1,
        VAlign::Middle => 2,
        VAlign::Top => 3,
    }
}
