//! The objects, turned into group codes.
use super::Version::{self, *};
use super::bits::{Bits, V3, flat};
use super::file::Parts;
use crate::dxf::{DIM_VARS, Obj, Pair, Raw, WEIGHTS, mtext};
use shaku_core::Vec2;
use std::collections::HashMap;

/// Kinds with a fixed number. Others have a class, listed in the file.
const KINDS: [(u16, &str); 48] = [
    (1, "TEXT"), (2, "ATTRIB"), (3, "ATTDEF"), (4, "BLOCK"), (5, "ENDBLK"), (6, "SEQEND"), (7, "INSERT"), (8, "MINSERT"),
    (0x0A, "VERTEX"), (0x0B, "VERTEX3D"), (0x0C, "MESH VERTEX"), (0x0D, "MESH VERTEX"), (0x0E, "MESH FACE"),
    (0x0F, "POLYLINE"), (0x10, "POLYLINE3D"), (0x11, "ARC"), (0x12, "CIRCLE"), (0x13, "LINE"),
    (0x14, "DIM_ORDINATE"), (0x15, "DIM_LINEAR"), (0x16, "DIM_ALIGNED"), (0x17, "DIM_ANGLE3"), (0x18, "DIM_ANGLE2"), (0x19, "DIM_RADIUS"), (0x1A, "DIM_DIAMETER"),
    (0x1B, "POINT"), (0x1C, "3DFACE"), (0x1D, "PFACE"), (0x1E, "MESH"), (0x1F, "SOLID"), (0x20, "TRACE"), (0x21, "SHAPE"), (0x22, "VIEWPORT"),
    (0x23, "ELLIPSE"), (0x24, "SPLINE"), (0x25, "REGION"), (0x26, "3DSOLID"), (0x27, "BODY"), (0x28, "RAY"), (0x29, "XLINE"),
    (0x2B, "OLEFRAME"), (0x2C, "MTEXT"), (0x2D, "LEADER"), (0x2E, "TOLERANCE"), (0x2F, "MLINE"), (0x4A, "OLE2FRAME"), (0x4D, "LWPOLYLINE"), (0x4E, "HATCH"),
];
const TABLES: [(u16, &str); 6] = [(0x31, "BLOCK_RECORD"), (0x33, "LAYER"), (0x39, "LTYPE"), (0x45, "DIMSTYLE"), (0x48, "GROUP"), (0x52, "LAYOUT")];

/// Code for the next object of a chain, which DXF does not have.
const NEXT: i32 = -5;

fn num(o: &mut Obj, code: i32, v: impl ToString) {
    o.v.push(Pair { code, value: v.to_string() });
}
fn at(o: &mut Obj, code: i32, p: Vec2) {
    num(o, code, p.x);
    num(o, code + 10, p.y);
}
fn hex(h: u64) -> String {
    format!("{h:X}")
}

struct Class {
    name: String,
    /// It is drawn.
    entity: bool,
}

struct Reader<'a> {
    v: Version,
    page: u16,
    d: &'a [u8],
    /// Number of an object → its place.
    map: HashMap<u64, usize>,
    classes: HashMap<u16, Class>,
    names: HashMap<u64, String>,
    raw: Raw,
}

/// One object. Its texts and the references to others are kept apart from the rest.
struct Item<'a> {
    v: Version,
    page: u16,
    r: Bits<'a>,
    texts: Option<Bits<'a>>,
    refs: Bits<'a>,
    /// Where the numbers end.
    until: usize,
    kind: u16,
    id: u64,
    o: Obj,
}

impl Item<'_> {
    fn text(&mut self) -> String {
        match &mut self.texts {
            _ if self.v < V2010 => {
                let n = self.r.count_short();
                let b: Vec<u8> = (0..n).map(|_| self.r.rc()).collect();
                decode(&b, self.page)
            }
            Some(t) => {
                let n = t.count_short();
                let u: Vec<u16> = (0..n).map(|_| t.rs()).collect();
                String::from_utf16_lossy(&u).trim_end_matches('\0').into()
            }
            None => String::new(),
        }
    }
    fn put_text(&mut self, code: i32) {
        let s = self.text();
        num(&mut self.o, code, s);
    }

    /// Number of the object that is meant; some are given by their distance from this one.
    fn refer(&mut self) -> u64 {
        let (code, n) = self.refs.handle();
        match code {
            6 => self.id.wrapping_add(1),
            8 => self.id.wrapping_sub(1),
            0xA => self.id.wrapping_add(n),
            0xC => self.id.wrapping_sub(n),
            _ => n,
        }
    }

    fn color(&mut self, code: i32) {
        let n = self.r.bs();
        if self.v < V2004 {
            return num(&mut self.o, code, n);
        }
        let c = self.r.bl();
        let named = self.r.rc();
        for bit in [1, 2] {
            if named & bit != 0 {
                self.text();
            }
        }
        self.rgb(code, c, n);
    }
    /// The first byte says what the others are.
    fn rgb(&mut self, code: i32, c: u32, n: i32) {
        match c >> 24 {
            0xC0 => num(&mut self.o, code, 256),
            0xC1 => num(&mut self.o, code, 0),
            0xC2 if code == 62 => num(&mut self.o, 420, c & 0xFF_FFFF),
            0xC3 => num(&mut self.o, code, c & 255),
            _ => num(&mut self.o, code, n),
        }
    }

    /// Data of other programs. That of AutoCAD holds the settings a single dimension has of its own.
    fn extra(&mut self) {
        loop {
            let n = self.r.count_short();
            if n == 0 || self.r.bad {
                return;
            }
            self.r.handle();
            let end = self.r.at + n * 8;
            let mut r = self.r.part(self.r.at, end);
            while r.left() >= 8 && !r.bad {
                let code = r.rc() as i32;
                let value = match code {
                    0 if self.v >= V2010 => {
                        let n = r.rs();
                        let u: Vec<u16> = (0..n).map_while(|_| (r.left() >= 16).then(|| r.rs())).collect();
                        String::from_utf16_lossy(&u)
                    }
                    0 => {
                        let n = r.rc();
                        let page = r.rs().swap_bytes();
                        let b: Vec<u8> = (0..n).map_while(|_| (r.left() >= 8).then(|| r.rc())).collect();
                        decode(&b, page)
                    }
                    2 => if r.rc() == 0 { "{" } else { "}" }.into(),
                    3 | 5 => hex((0..8).fold(0, |v, _| v << 8 | r.rc() as u64)),
                    4 => {
                        let n = r.rc();
                        (0..n).for_each(|_| _ = r.rc());
                        continue;
                    }
                    10..=15 => {
                        (0..3).for_each(|_| _ = r.rd());
                        continue;
                    }
                    40..=42 => r.rd().to_string(),
                    70 => (r.rs() as i16).to_string(),
                    71 => (r.rl() as i32).to_string(),
                    _ => break,
                };
                num(&mut self.o, 1000 + code, value);
            }
            self.r.at = end;
            self.r.bad |= end > self.r.end;
        }
    }

    /// What all drawn objects have. Afterwards the references of the kind itself are next.
    fn entity(&mut self, names: &HashMap<u64, String>) {
        if self.r.b() {
            // A picture of it, for programs that do not know the kind.
            let n = if self.v >= V2010 { self.r.bll() as usize } else { self.r.rl() as usize };
            self.r.bad |= n > self.r.left() / 8;
            self.r.at = (self.r.at + n.min(self.r.left() / 8) * 8).min(self.r.end);
        }
        let mode = self.r.bb();
        let reactors = self.r.count();
        let no_more = self.v >= V2004 && self.r.b();
        if self.v >= V2013 {
            self.r.b();
        }
        let alone = self.v < V2004 && self.r.b();
        let c = self.r.bs();
        let mut book = false;
        if self.v < V2004 {
            num(&mut self.o, 62, c);
        } else {
            let rgb = (c & 0x8000 != 0).then(|| self.r.bl());
            book = c & 0x4000 != 0;
            if c & 0x2000 != 0 {
                self.r.bl();
            }
            match rgb {
                Some(x) => self.rgb(62, x, c & 0x1FF),
                None => num(&mut self.o, 62, c & 0x1FF),
            }
        }
        let k = self.r.bd();
        num(&mut self.o, 48, k);
        let line = self.r.bb();
        let plot = self.r.bb();
        let mut material = 0;
        if self.v >= V2010 {
            material = self.r.bb();
            self.r.rc();
        }
        let styles = if self.v >= V2010 { (0..3).filter(|_| self.r.b()).count() } else { 0 };
        let hidden = self.r.bs() & 1;
        num(&mut self.o, 60, hidden);
        let w = self.r.rc() as usize;
        if let Some(w) = WEIGHTS.get(w) {
            num(&mut self.o, 370, w);
        }

        if mode == 0 {
            self.refer();
        }
        (0..reactors).for_each(|_| _ = self.refer());
        if !no_more {
            self.refer();
        }
        if self.v < V2004 && !alone {
            self.refer();
            let next = self.refer();
            num(&mut self.o, NEXT, hex(next));
        }
        if book {
            self.refer();
        }
        let layer = self.refer();
        num(&mut self.o, 8, names.get(&layer).map_or("0", |s| s));
        match line {
            1 => num(&mut self.o, 6, "BYBLOCK"),
            2 => num(&mut self.o, 6, "CONTINUOUS"),
            3 => {
                let l = self.refer();
                num(&mut self.o, 6, names.get(&l).map_or("", |s| s));
            }
            _ => {}
        }
        let more = (material == 3) as usize + (plot == 3) as usize + styles;
        (0..more).for_each(|_| _ = self.refer());
    }

    /// What the entries of tables and the like have.
    fn other(&mut self) {
        let reactors = self.r.count();
        let no_more = self.v >= V2004 && self.r.b();
        if self.v >= V2013 {
            self.r.b();
        }
        for _ in 0..1 + reactors + !no_more as usize {
            self.refer();
        }
    }
    fn name(&mut self) {
        self.put_text(2);
        if self.v >= V2010 {
            self.r.bs();
        } else {
            self.r.b();
            self.r.bs();
            self.r.b();
        }
    }
}

fn decode(b: &[u8], page: u16) -> String {
    let enc = match page {
        38 | 932 => encoding_rs::SHIFT_JIS,
        39 | 936 => encoding_rs::GBK,
        40 | 949 => encoding_rs::EUC_KR,
        41 | 950 => encoding_rs::BIG5,
        28 => encoding_rs::WINDOWS_1250,
        29 => encoding_rs::WINDOWS_1251,
        _ => encoding_rs::WINDOWS_1252,
    };
    enc.decode_without_bom_handling(b).0.trim_end_matches('\0').into()
}

pub(super) fn read(p: &Parts, v: Version, page: u16) -> Raw {
    let mut r = Reader { v, page, d: &p.objects, map: places(&p.handles), classes: classes(&p.classes, v, page), names: HashMap::new(), raw: Raw::default() };
    r.header(&p.header);
    r.all();
    r.raw
}

/// Differences from the one before, in pieces that begin anew.
fn places(d: &[u8]) -> HashMap<u64, usize> {
    let (mut out, mut at) = (HashMap::new(), 0);
    while let Some(n) = d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).filter(|n| *n > 2) {
        let Some(piece) = d.get(at + 2..at + n) else { break };
        let mut b = Bits::new(piece);
        let (mut id, mut place) = (0u64, 0i64);
        while b.left() >= 16 {
            id = id.wrapping_add(b.modular());
            place = place.wrapping_add(b.modular_signed());
            if b.bad {
                break;
            }
            out.insert(id, place.max(0) as usize);
        }
        at += n + 2;
    }
    out
}

/// Head, length and the three kinds of data of the two parts that are no objects.
fn part(d: &[u8], v: Version, page: u16) -> Item<'_> {
    let mut r = Bits::new(d);
    r.at = 16 * 8;
    let size = r.rl() as usize;
    if v >= V2010 {
        // More of the length, for parts that never get so long. Older files of 2010 leave it out.
        let mut probe = r.clone();
        if probe.rl() == 0 {
            r = probe;
        }
    }
    let from = r.at;
    let end = (from + size * 8).min(d.len() * 8);
    let mut i = Item { v, page, refs: r.part(from, end), texts: None, until: end, r: r.part(from, end), kind: 0, id: 0, o: Obj::default() };
    if v >= V2010 {
        let bits = i.r.rl() as usize;
        i.refs = i.r.part(from + bits, end);
        i.split(from + bits);
    }
    i
}

impl Item<'_> {
    /// The texts lie behind the numbers, with their length after them and one bit that says whether there are any.
    fn split(&mut self, end: usize) {
        self.until = end;
        let Some(flag) = end.checked_sub(1) else { return };
        if !self.r.part(flag, end).b() {
            self.until = flag;
            return;
        }
        let Some(mut at) = flag.checked_sub(16) else { return };
        let mut n = self.r.part(at, flag).rs() as usize;
        if n & 0x8000 != 0 {
            let Some(a) = at.checked_sub(16) else { return };
            n = (n & 0x7FFF) | (self.r.part(a, at).rs() as usize) << 15;
            at = a;
        }
        if let Some(from) = at.checked_sub(n) {
            self.texts = Some(self.r.part(from, at));
            self.until = from;
        }
    }
}

fn classes(d: &[u8], v: Version, page: u16) -> HashMap<u16, Class> {
    let mut out = HashMap::new();
    let mut i = part(d, v, page);
    if v >= V2004 {
        i.r.bs();
        i.r.rc(); i.r.rc(); i.r.b();
    }
    while i.r.at + 8 < i.until && !i.r.bad {
        let n = i.r.bs() as u16;
        i.r.bs();
        i.text();
        i.text();
        let name = i.text();
        i.r.b();
        let entity = i.r.bs() == 0x1F2;
        if v >= V2004 {
            i.r.bl();
            i.r.bs(); i.r.bs();
            i.r.bl(); i.r.bl();
        }
        out.insert(n, Class { name, entity });
    }
    out
}

/// Variables of dimensions, in the order of the file; the style has them too. 0: of no use here.
fn dim_vars(i: &mut Item) {
    let v = i.v;
    i.put_text(3);
    i.text();
    let bd = |i: &mut Item, codes: &[i32]| {
        for c in codes {
            let x = i.r.bd();
            if *c != 0 {
                num(&mut i.o, *c, x);
            }
        }
    };
    let bs = |i: &mut Item, n: usize| (0..n).for_each(|_| _ = i.r.bs());
    let b = |i: &mut Item, n: usize| (0..n).for_each(|_| _ = i.r.b());
    bd(i, &[40, 41, 42, 43, 44, 0, 0, 0, 0]);
    if v >= V2010 {
        bd(i, &[0, 0]);
        bs(i, 1);
        i.color(0);
    }
    b(i, 6);
    bs(i, 3);
    if v >= V2010 {
        bs(i, 1);
    }
    bd(i, &[140, 141, 142, 143, 144, 0, 0, 147, 0]);
    b(i, 1);
    bs(i, 1);
    b(i, 4);
    (0..3).for_each(|_| i.color(0));
    bs(i, 1);
    let n = i.r.bs();
    num(&mut i.o, 271, n);
    bs(i, 9);
    b(i, 2);
    bs(i, 4);
    b(i, 1);
    bs(i, 1);
    if v >= V2010 {
        b(i, 2);
        bd(i, &[0]);
        i.text();
        bd(i, &[0]);
        i.text();
    }
}

impl<'a> Reader<'a> {
    fn header(&mut self, d: &[u8]) {
        let v = self.v;
        let mut i = part(d, v, self.page);
        // Up to 2004 references stand between the numbers.
        let refer = |i: &mut Item, n: usize| (0..n).fold(0, |_, _| if v < V2010 { i.r.handle().1 } else { i.refs.handle().1 });
        let bd = |i: &mut Item, n: usize| (0..n).for_each(|_| _ = i.r.bd());
        let bs = |i: &mut Item, n: usize| (0..n).for_each(|_| _ = i.r.bs());
        let bl = |i: &mut Item, n: usize| (0..n).for_each(|_| _ = i.r.bl());
        let newer = |n: usize| if v >= V2004 { n } else { 0 };
        if v >= V2013 {
            i.r.bll();
        }
        bd(&mut i, 4);
        (0..4).for_each(|_| _ = i.text());
        bl(&mut i, 2);
        refer(&mut i, (v == V2000) as usize);
        (0..9 + newer(1) + 6).for_each(|_| _ = i.r.b());
        let tilemode = i.r.b() as i32;
        (0..4).for_each(|_| _ = i.r.b());
        bs(&mut i, 8);
        bl(&mut i, newer(3));
        bs(&mut i, 5 + 14);
        let (ltscale, textsize) = (i.r.bd(), i.r.bd());
        bd(&mut i, 19);
        if v < V2010 {
            i.text();
        }
        bl(&mut i, 4 + newer(3) + 4);
        i.color(0);
        i.r.handle();
        let layer = refer(&mut i, 1);
        refer(&mut i, if v >= V2010 { 5 } else { 4 });
        i.r.bd();
        let mut limits = vec![];
        for _ in 0..2 {
            bd(&mut i, 9);
            limits.push((i.r.rd2(), i.r.rd2()));
            bd(&mut i, 10);
            refer(&mut i, 2);
            i.r.bs();
            refer(&mut i, 1);
            bd(&mut i, 18);
        }
        i.o = Obj::default();
        dim_vars(&mut i);
        let dims = std::mem::take(&mut i.o);
        refer(&mut i, if v >= V2010 { 8 } else { 5 });
        bs(&mut i, 2);
        refer(&mut i, 9 + (v == V2000) as usize + 3);
        bs(&mut i, 2);
        i.text(); i.text();
        refer(&mut i, 3 + newer(2) + (v >= V2010) as usize + (v >= V2013) as usize);
        i.r.bl();
        let units = i.r.bs();
        if i.r.bad {
            self.raw.report.skip("invalid");
            return;
        }
        let mut set = |n: &str, o: Obj| _ = self.raw.header.insert(n.into(), o);
        set("$TILEMODE", one(70, tilemode));
        set("$LTSCALE", one(40, ltscale));
        set("$TEXTSIZE", one(40, textsize));
        for (name, code, of_style) in DIM_VARS.into_iter().chain([("$DIMPOST", 1, 3)]) {
            if let Some(v) = dims.s(of_style) {
                set(name, one(code, v));
            }
        }
        set("$INSUNITS", one(70, units));
        // Known by its number for now.
        set("$CLAYER", one(8, layer));
        for (n, (a, b)) in ["P", ""].iter().zip(limits) {
            for (m, p) in [("MIN", a), ("MAX", b)] {
                let mut o = Obj::default();
                at(&mut o, 10, p);
                set(&format!("${n}LIM{m}"), o);
            }
        }
    }

    /// The object with this number, up to where its own data begin.
    fn item(&self, id: u64) -> Option<Item<'a>> {
        let place = *self.map.get(&id)?;
        let mut r = Bits::new(self.d.get(place..)?);
        let size = r.modular_short();
        let refs = if self.v >= V2010 { r.modular() as usize } else { 0 };
        let from = r.at;
        let end = from.checked_add(size.checked_mul(8)?)?;
        if end > r.end {
            return None;
        }
        let mut r = r.part(from, end);
        let kind = if self.v < V2010 {
            r.bs() as u16
        } else {
            match r.bb() {
                0 => r.rc() as u16,
                1 => r.rc() as u16 + 0x1F0,
                _ => r.rs(),
            }
        };
        let until = if self.v < V2010 { from + r.rl() as usize } else { end.checked_sub(refs)? };
        let me = r.handle().1;
        if until > end || me != id {
            return None;
        }
        let mut i = Item { v: self.v, page: self.page, refs: r.part(until, end), r, texts: None, until, kind, id, o: Obj::default() };
        if self.v >= V2010 {
            i.split(until);
        }
        num(&mut i.o, 5, hex(id));
        i.extra();
        Some(i)
    }

    fn all(&mut self) {
        let mut ids: Vec<u64> = self.map.keys().copied().collect();
        ids.sort_unstable();
        // The list of blocks ends with that of the model and that of the sheet in front.
        let list = ids.iter().filter_map(|i| self.item(*i)).find(|i| i.kind == 0x30);
        let ends = list.map(|mut i| {
            i.other();
            let n = i.r.bl();
            (0..n).for_each(|_| _ = i.refer());
            (i.refer(), i.refer())
        });
        // Names first: everything else refers to them.
        let mut tables: Vec<Item> = vec![];
        for id in &ids {
            let Some(mut i) = self.item(*id) else {
                self.raw.report.skip("invalid");
                continue;
            };
            let class = self.classes.get(&i.kind).map(|c| c.name.as_str());
            let name = TABLES.iter().find(|t| t.0 == i.kind).map(|t| t.1).or(class.filter(|c| ["LAYOUT", "IMAGEDEF"].contains(c)));
            let Some(name) = name else { continue };
            i.o.name = name.into();
            i.other();
            if !matches!(name, "GROUP" | "LAYOUT" | "IMAGEDEF") {
                i.name();
                let mut s = i.o.s(2).unwrap_or("").to_string();
                if name == "BLOCK_RECORD" && s.starts_with('*') && ends.is_none_or(|e| *id != e.0 && *id != e.1) {
                    // Only their kind is written, and what tells them apart is up to the reader.
                    s = format!("{}{id}", s.trim_end_matches(|c: char| c.is_ascii_digit()));
                    i.o = Obj { name: i.o.name, v: i.o.v.into_iter().map(|p| if p.code == 2 { Pair { value: s.clone(), ..p } } else { p }).collect() };
                }
                self.names.insert(*id, s);
            }
            tables.push(i);
        }
        if let Some(o) = self.raw.header.get_mut("$CLAYER") {
            let name = o.s(8).and_then(|n| self.names.get(&n.parse().ok()?)).cloned().unwrap_or("0".into());
            *o = one(8, name);
        }
        for mut i in tables {
            let part = match i.o.name.as_str() {
                "BLOCK_RECORD" => {
                    self.block(&mut i);
                    "TABLES"
                }
                "GROUP" | "LAYOUT" | "IMAGEDEF" => "OBJECTS",
                _ => "TABLES",
            };
            self.table(&mut i);
            self.done(&i);
            self.raw.sections.entry(part.into()).or_default().push(i.o);
        }
    }

    /// Every bit has a meaning, so an object that was understood ends where its numbers end.
    fn done(&mut self, i: &Item) {
        if i.r.bad || i.r.at != i.until {
            self.raw.report.skip("DWG objects of unexpected length");
        }
    }

    fn table(&mut self, i: &mut Item) {
        let v = self.v;
        match i.o.name.as_str() {
            "LAYER" => {
                let f = i.r.bs();
                num(&mut i.o, 70, (f & 1) | (f & 8) >> 1);
                num(&mut i.o, 290, (f >> 4) & 1);
                if let Some(w) = WEIGHTS.get((f >> 5 & 31) as usize) {
                    num(&mut i.o, 370, w);
                }
                i.color(62);
                if f & 2 != 0 {
                    // Switched off.
                    if let Some(p) = i.o.v.iter_mut().find(|p| p.code == 62) {
                        p.value.insert(0, '-');
                    } else {
                        num(&mut i.o, 62, -7);
                    }
                }
                // The entry of another drawing it came from, the style of plotting, the material.
                (0..2 + (v >= V2010) as usize).for_each(|_| _ = i.refer());
                let l = i.refer();
                num(&mut i.o, 6, self.names.get(&l).map_or("CONTINUOUS", |s| s));
            }
            "LTYPE" => {
                i.put_text(3);
                i.r.bd(); i.r.rc();
                let mut shapes = false;
                for _ in 0..i.r.rc() {
                    let len = i.r.bd();
                    num(&mut i.o, 49, len);
                    i.r.bs(); i.r.rd2(); i.r.bd(); i.r.bd();
                    shapes |= i.r.bs() & 2 != 0;
                }
                if v < V2010 || shapes {
                    i.r.at += if v < V2010 { 256 } else { 512 } * 8;
                }
            }
            "DIMSTYLE" => {
                dim_vars(i);
                i.r.bs(); i.r.bs(); i.r.b();
            }
            "GROUP" => {
                i.text();
                i.r.bs(); i.r.bs();
                for _ in 0..i.r.count() {
                    let h = i.refer();
                    num(&mut i.o, 340, hex(h));
                }
            }
            "IMAGEDEF" => {
                i.r.bl(); i.r.rd2();
                i.put_text(1);
                i.r.b(); i.r.rc(); i.r.rd2();
            }
            "LAYOUT" => {
                i.text(); i.text();
                i.r.bs();
                for c in [40, 41, 42, 43, 44, 45] {
                    let x = i.r.bd();
                    num(&mut i.o, c, x);
                }
                i.text();
                i.r.bd2();
                for c in [72, 73, 74] {
                    let x = i.r.bs();
                    num(&mut i.o, c, x);
                }
                i.r.bd2(); i.r.bd2();
                if v < V2004 {
                    i.text();
                }
                for c in [142, 143] {
                    let x = i.r.bd();
                    num(&mut i.o, c, x);
                }
                i.text();
                let x = i.r.bs();
                num(&mut i.o, 75, x);
                i.r.bd(); i.r.bd2();
                if v >= V2004 {
                    i.r.bs(); i.r.bs(); i.r.bs();
                }
                num(&mut i.o, 100, "AcDbLayout");
                i.put_text(1);
                let x = i.r.bl();
                num(&mut i.o, 71, x);
                i.r.bs(); i.r.bd3();
                for c in [10, 11] {
                    let p = i.r.rd2();
                    at(&mut i.o, c, p);
                }
                (0..3).for_each(|_| _ = i.r.bd3());
                i.r.bd(); i.r.bs(); i.r.bd3(); i.r.bd3();
                if v >= V2004 {
                    i.r.bl();
                }
                // The view to be plotted, and from 2007 on how it is shaded.
                (0..(v >= V2004) as usize + (v >= V2010) as usize).for_each(|_| _ = i.refer());
                let h = i.refer();
                num(&mut i.o, 330, hex(h));
            }
            _ => {}
        }
    }

    /// A block with its objects. Those of the model and of the sheet in front have a section of their own.
    fn block(&mut self, i: &mut Item) {
        let v = self.v;
        i.r.b();
        i.r.b();
        let (xref, over) = (i.r.b(), i.r.b());
        i.r.b();
        let owned = if v >= V2004 && !xref && !over { i.r.count() } else { 0 };
        let mut head = Obj { name: "BLOCK".into(), v: vec![] };
        num(&mut head, 2, i.o.s(2).unwrap_or(""));
        num(&mut head, 70, (xref as i32) << 2 | (over as i32) << 3);
        at(&mut head, 10, flat(i.r.bd3()));
        i.text();
        while i.r.rc() != 0 && !i.r.bad {}
        i.text();
        let n = i.r.count();
        i.r.at += n * 8;
        if v >= V2010 {
            i.r.bs(); i.r.b(); i.r.rc();
        }
        // The entry of the drawing it came from, and its beginning.
        i.refer(); i.refer();
        let mut objs = vec![];
        if v >= V2004 {
            for _ in 0..owned {
                let h = i.refer();
                self.entity(h, &mut objs);
            }
        } else if !xref && !over {
            let (first, last) = (i.refer(), i.refer());
            self.chain(first, last, &mut objs);
        }
        let up = i.o.s(2).unwrap_or("").to_uppercase();
        let part = if up == "*MODEL_SPACE" { "ENTITIES" } else { "BLOCKS" };
        let part = self.raw.sections.entry(part.into()).or_default();
        if up == "*MODEL_SPACE" {
            return part.extend(objs);
        }
        if let Some(o) = objs.iter_mut().find(|o| o.name == "VIEWPORT") {
            // The first one is the sheet itself.
            num(o, 69, 1);
        }
        part.push(head);
        part.extend(objs);
        part.push(Obj { name: "ENDBLK".into(), v: vec![] });
    }

    /// Up to 2000 each object names the next one.
    fn chain(&mut self, first: u64, last: u64, out: &mut Vec<Obj>) {
        let mut at = first;
        for _ in 0..self.map.len() {
            if at == 0 {
                break;
            }
            let next = self.entity(at, out);
            if at == last {
                break;
            }
            at = next.unwrap_or(0);
        }
    }

    /// Adds an object with its parts, and tells the next one of a chain.
    fn entity(&mut self, id: u64, out: &mut Vec<Obj>) -> Option<u64> {
        let Some(mut i) = self.item(id) else {
            self.raw.report.skip("invalid");
            return None;
        };
        let class = self.classes.get(&i.kind);
        let name = KINDS.iter().find(|t| t.0 == i.kind).map(|t| t.1).or(class.filter(|c| c.entity).map(|c| c.name.as_str()));
        i.o.name = name.unwrap_or("damaged objects").into();
        i.entity(&self.names);
        let next = i.o.v.iter().find(|p| p.code == NEXT).map(|p| u64::from_str_radix(&p.value, 16).unwrap_or(0)).unwrap_or(id + 1);
        let known = i.shape(&self.names);
        if known {
            self.done(&i);
        }
        let (parts, name) = (i.parts(), i.o.name.clone());
        out.push(i.o);
        match parts {
            Owned::None => {}
            Owned::List(l) => l.into_iter().for_each(|h| _ = self.entity(h, out)),
            Owned::Chain(a, b) => self.chain(a, b, out),
        }
        if matches!(name.as_str(), "POLYLINE" | "INSERT") {
            out.push(Obj { name: "SEQEND".into(), v: vec![] });
        }
        Some(next)
    }
}

/// Objects that belong to another one.
enum Owned {
    None,
    List(Vec<u64>),
    Chain(u64, u64),
}

fn one(code: i32, v: impl ToString) -> Obj {
    let mut o = Obj::default();
    num(&mut o, code, v);
    o
}

impl Item<'_> {
    fn n(&mut self, code: i32, v: impl ToString) {
        num(&mut self.o, code, v);
    }
    fn p(&mut self, code: i32, p: Vec2) {
        at(&mut self.o, code, p);
    }
    fn bd(&mut self, code: i32) {
        let x = self.r.bd();
        self.n(code, x);
    }
    /// DXF has degrees.
    fn angle(&mut self, code: i32) {
        let x = self.r.bd().to_degrees();
        self.n(code, x);
    }
    fn point(&mut self, code: i32) {
        let p = flat(self.r.bd3());
        self.p(code, p);
    }
    fn seen_from(&mut self, e: V3) {
        self.n(230, e[2]);
    }

    fn parts(&mut self) -> Owned {
        let Some(n) = self.o.v.iter().find(|p| p.code == PARTS).and_then(|p| p.value.parse::<usize>().ok()) else { return Owned::None };
        if self.v >= V2004 {
            return Owned::List((0..n).map(|_| self.refer()).collect());
        }
        if n == 0 { Owned::None } else { Owned::Chain(self.refer(), self.refer()) }
    }

    /// What is special of a kind. False: it is not read, or not to its end.
    fn shape(&mut self, names: &HashMap<u64, String>) -> bool {
        let v = self.v;
        match self.o.name.clone().as_str() {
            "LINE" => {
                let flat = self.r.b();
                let x = self.r.rd();
                let x2 = self.r.dd(x);
                let y = self.r.rd();
                let y2 = self.r.dd(y);
                if !flat {
                    let z = self.r.rd();
                    self.r.dd(z);
                }
                self.p(10, Vec2 { x, y });
                self.p(11, Vec2 { x: x2, y: y2 });
                self.r.thickness(); self.r.extrusion();
            }
            "POINT" => {
                self.point(10);
                self.r.thickness(); self.r.extrusion(); self.r.bd();
            }
            "CIRCLE" | "ARC" => {
                self.point(10);
                self.bd(40);
                self.r.thickness();
                let e = self.r.extrusion();
                self.seen_from(e);
                if self.o.name == "ARC" {
                    self.angle(50);
                    self.angle(51);
                }
            }
            "ELLIPSE" => {
                self.point(10);
                self.point(11);
                let e = self.r.bd3();
                self.seen_from(e);
                [40, 41, 42].iter().for_each(|c| self.bd(*c));
            }
            "XLINE" | "RAY" => {
                self.point(10);
                self.point(11);
            }
            "TEXT" => self.one_line(),
            "ATTRIB" | "ATTDEF" => {
                self.one_line();
                if v >= V2010 {
                    self.r.rc();
                }
                if v >= V2018 && self.r.rc() > 1 {
                    // Several lines: a text of its own, whose numbers are in the way of the rest.
                    return self.long_attribute();
                }
                self.put_text(2);
                self.r.bs();
                let f = self.r.rc();
                self.n(70, f);
                if v >= V2010 {
                    self.r.b();
                }
                if self.o.name == "ATTDEF" {
                    if v >= V2010 {
                        self.r.rc();
                    }
                    self.text();
                }
            }
            "MTEXT" => self.many_lines(),
            "INSERT" | "MINSERT" => {
                self.point(10);
                let (x, y) = match self.r.bb() {
                    0 => {
                        let x = self.r.rd();
                        let y = self.r.dd(x);
                        self.r.dd(x);
                        (x, y)
                    }
                    1 => {
                        let y = self.r.dd(1.0);
                        self.r.dd(1.0);
                        (1.0, y)
                    }
                    2 => {
                        let x = self.r.rd();
                        (x, x)
                    }
                    _ => (1.0, 1.0),
                };
                self.n(41, x);
                self.n(42, y);
                self.angle(50);
                let e = self.r.bd3();
                self.seen_from(e);
                let some = self.r.b();
                let n = if some && v >= V2004 { self.r.count() } else { some as usize };
                if self.o.name == "MINSERT" {
                    for c in [70, 71] {
                        let x = self.r.bs();
                        self.n(c, x);
                    }
                    self.bd(44);
                    self.bd(45);
                    self.o.name = "INSERT".into();
                }
                let b = self.refer();
                self.n(2, names.get(&b).map_or("", |s| s));
                self.n(PARTS, n);
            }
            "POLYLINE" | "POLYLINE3D" => {
                if self.o.name == "POLYLINE" {
                    let f = self.r.bs();
                    self.n(70, f);
                    self.r.bs();
                    self.bd(40);
                    self.bd(41);
                    self.r.thickness(); self.r.bd();
                    let e = self.r.extrusion();
                    self.seen_from(e);
                } else {
                    self.r.rc();
                    let f = self.r.rc() & 1 | 8;
                    self.n(70, f);
                    self.o.name = "POLYLINE".into();
                }
                let n = if v >= V2004 { self.r.count() } else { 1 };
                self.n(PARTS, n);
            }
            "VERTEX" => {
                let f = self.r.rc();
                self.n(70, f);
                self.point(10);
                let w = self.r.bd();
                // A negative one stands for both ends.
                let w2 = if w < 0.0 { -w } else { self.r.bd() };
                self.n(40, w.abs());
                self.n(41, w2);
                self.bd(42);
                if v >= V2010 {
                    self.r.bl();
                }
                self.r.bd();
            }
            "VERTEX3D" => {
                let f = self.r.rc();
                self.n(70, f);
                self.point(10);
                self.o.name = "VERTEX".into();
            }
            "LWPOLYLINE" => self.light_polyline(),
            "SPLINE" => {
                let mut how = self.r.bl();
                if v >= V2013 {
                    let (f, k) = (self.r.bl(), self.r.bl());
                    if f & 1 != 0 {
                        how = 2;
                    }
                    if k == 15 {
                        how = 1;
                    }
                }
                let d = self.r.bl();
                self.n(71, d);
                if how == 2 {
                    self.r.bd(); self.r.bd3(); self.r.bd3();
                    let n = self.r.count();
                    self.n(70, 0);
                    (0..n).for_each(|_| self.point(11));
                } else {
                    let (_, closed, _) = (self.r.b(), self.r.b(), self.r.b());
                    self.n(70, closed as i32);
                    self.r.bd(); self.r.bd();
                    let (k, c, w) = (self.r.count(), self.r.count(), self.r.b());
                    (0..k).for_each(|_| self.bd(40));
                    for _ in 0..c {
                        self.point(10);
                        if w {
                            self.bd(41);
                        }
                    }
                }
            }
            "SOLID" | "TRACE" => {
                self.r.thickness(); self.r.bd();
                for c in 10..14 {
                    let p = self.r.rd2();
                    self.p(c, p);
                }
                let e = self.r.extrusion();
                self.seen_from(e);
            }
            "3DFACE" => {
                let (plain, flat) = (self.r.b(), self.r.b());
                let mut p = self.r.rd2();
                let mut z = if flat { 0.0 } else { self.r.rd() };
                self.p(10, p);
                for c in 11..14 {
                    p = self.r.dd2(p);
                    z = self.r.dd(z);
                    self.p(c, p);
                }
                if !plain {
                    self.r.bs();
                }
            }
            "HATCH" => self.hatch(),
            "LEADER" => {
                self.r.b(); self.r.bs(); self.r.bs();
                let n = self.r.count();
                (0..n).for_each(|_| self.point(10));
                self.refer();
                let s = self.refer();
                self.n(3, names.get(&s).map_or("", |s| s));
                return false;
            }
            "VIEWPORT" => self.viewport(),
            "IMAGE" | "WIPEOUT" => {
                self.r.bl();
                [10, 11, 12].iter().for_each(|c| self.point(*c));
                let p = self.r.rd2();
                self.p(13, p);
                self.r.bs(); self.r.b(); self.r.rc(); self.r.rc(); self.r.rc();
                if v >= V2010 {
                    self.r.b();
                }
                let t = self.r.bs();
                self.n(71, t);
                let n = if t == 1 { 2 } else { self.r.count() };
                for _ in 0..n {
                    let p = self.r.rd2();
                    self.p(14, p);
                }
                let h = self.refer();
                self.n(340, hex(h));
            }
            n if n.starts_with("DIM_") => self.dimension(n, names),
            // Known to be drawn with the block that comes with it, like any dimension.
            "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => {
                self.dimension("", names);
                return false;
            }
            _ => return false,
        }
        true
    }

    fn one_line(&mut self) {
        let f = self.r.rc();
        let has = |bit: u8| f & bit == 0;
        if has(1) {
            self.r.rd();
        }
        let p = self.r.rd2();
        self.p(10, p);
        if has(2) {
            let q = self.r.dd2(p);
            self.p(11, q);
        }
        let e = self.r.extrusion();
        self.seen_from(e);
        self.r.thickness();
        if has(4) {
            self.r.rd();
        }
        if has(8) {
            let a = self.r.rd().to_degrees();
            self.n(50, a);
        }
        let h = self.r.rd();
        self.n(40, h);
        if has(16) {
            let w = self.r.rd();
            self.n(41, w);
        }
        self.put_text(1);
        if has(32) {
            self.r.bs();
        }
        // The vertical code differs between texts and attributes.
        let c = if self.o.name == "TEXT" { 73 } else { 74 };
        for (bit, c) in [(64, 72), (128, c)] {
            if has(bit) {
                let x = self.r.bs();
                self.n(c, x);
            }
        }
    }

    /// Of a text of several lines in the place of one, only the text itself is taken.
    fn long_attribute(&mut self) -> bool {
        // The tag is the last text but one of a definition, and the last of an attribute.
        let mut all = vec![];
        while self.texts.as_ref().is_some_and(|t| t.left() > 2 && !t.bad) {
            all.push(self.text());
        }
        if self.o.name == "ATTDEF" {
            all.pop();
        }
        let tag = all.pop().unwrap_or_default();
        self.n(2, tag);
        // Usually written twice, once with the marks of long texts.
        let line = self.o.s(1).filter(|s| !s.is_empty()).or(all.first().map(|s| s.as_str())).map(mtext).unwrap_or_default();
        self.o.v.retain(|p| p.code != 1);
        self.n(1, line);
        false
    }

    fn many_lines(&mut self) {
        self.point(10);
        self.r.bd3();
        self.point(11);
        self.bd(41);
        if self.v >= V2010 {
            self.r.bd();
        }
        self.bd(40);
        let x = self.r.bs();
        self.n(71, x);
        self.r.bs(); self.r.bd2();
        self.put_text(1);
        self.r.bs(); self.r.bd(); self.r.b();
        if self.v >= V2004 {
            let f = self.r.bl();
            if f & 1 != 0 || (self.v >= V2018 && f & 16 != 0) {
                self.r.bd();
                self.color(0);
                self.r.bl();
            }
        }
        if self.v >= V2018 && !self.r.b() {
            // The same once more, for texts whose size follows the scale of a view.
            self.r.bs(); self.r.b(); self.r.bl();
            self.r.bd3(); self.r.bd3();
            (0..4).for_each(|_| _ = self.r.bd());
            let columns = self.r.bs();
            if columns != 0 {
                let n = self.r.bl();
                self.r.bd(); self.r.bd();
                let auto = self.r.b();
                self.r.b();
                if !auto && columns == 2 {
                    (0..n.min(1000)).for_each(|_| _ = self.r.bd());
                }
            }
        }
    }

    fn light_polyline(&mut self) {
        let f = self.r.bs();
        self.n(70, (f & 512) >> 9);
        for (bit, code) in [(4, 43), (8, 38), (2, 39)] {
            if f & bit != 0 {
                self.bd(code);
            }
        }
        if f & 1 != 0 {
            let e = self.r.bd3();
            self.seen_from(e);
        }
        let n = self.r.count();
        let mut some = |bit: i32, on: bool| if f & bit != 0 && on { self.r.count() } else { 0 };
        let (bulges, marks, widths) = (some(16, true), some(1024, self.v >= V2010), some(32, true));
        let mut p = Vec2::ZERO;
        let mut pts = vec![];
        for i in 0..n {
            p = if i == 0 { self.r.rd2() } else { self.r.dd2(p) };
            pts.push(p);
        }
        let bends: Vec<f64> = (0..bulges).map(|_| self.r.bd()).collect();
        (0..marks).for_each(|_| _ = self.r.bl());
        let wide: Vec<Vec2> = (0..widths).map(|_| self.r.bd2()).collect();
        for (i, p) in pts.into_iter().enumerate() {
            self.p(10, p);
            if let Some(w) = wide.get(i) {
                self.n(40, w.x);
                self.n(41, w.y);
            }
            if let Some(b) = bends.get(i) {
                self.n(42, b);
            }
        }
    }

    fn hatch(&mut self) {
        if self.v >= V2004 {
            let (gradient, _) = (self.r.bl(), self.r.bl());
            (0..2).for_each(|_| _ = self.r.bd());
            self.r.bl(); self.r.bd();
            for _ in 0..self.r.count() {
                self.r.bd();
                self.color(0);
            }
            self.text();
            if gradient != 0 {
                self.n(450, gradient);
            }
        }
        self.r.bd();
        let e = self.r.bd3();
        self.seen_from(e);
        self.put_text(2);
        let (solid, _) = (self.r.b(), self.r.b());
        self.n(70, solid as i32);
        let paths = self.r.count();
        self.n(91, paths);
        let (mut held, mut derived) = (0, false);
        for _ in 0..paths {
            let f = self.r.bl();
            derived |= f & 4 != 0;
            self.n(92, f);
            if f & 2 != 0 {
                let (bends, closed) = (self.r.b(), self.r.b());
                self.n(72, bends as i32);
                self.n(73, closed as i32);
                let n = self.r.count();
                self.n(93, n);
                for _ in 0..n {
                    let p = self.r.rd2();
                    self.p(10, p);
                    if bends {
                        self.bd(42);
                    }
                }
            } else {
                let n = self.r.count();
                self.n(93, n);
                (0..n).for_each(|_| self.edge());
            }
            held += self.r.count();
        }
        self.r.bs(); self.r.bs();
        if !solid {
            self.angle(52);
            self.bd(41);
            self.r.b();
            for _ in 0..self.r.count_short() {
                self.r.bd(); self.r.bd2(); self.r.bd2();
                (0..self.r.count_short()).for_each(|_| _ = self.r.bd());
            }
        }
        if derived {
            self.r.bd();
        }
        (0..self.r.count()).for_each(|_| _ = self.r.rd2());
        _ = held;
    }

    fn edge(&mut self) {
        let t = self.r.rc();
        self.n(72, t);
        match t {
            1 => {
                for c in [10, 11] {
                    let p = self.r.rd2();
                    self.p(c, p);
                }
            }
            2 | 3 => {
                let p = self.r.rd2();
                self.p(10, p);
                if t == 3 {
                    let p = self.r.rd2();
                    self.p(11, p);
                }
                self.bd(40);
                self.angle(50);
                self.angle(51);
                let ccw = self.r.b();
                self.n(73, ccw as i32);
            }
            4 => {
                let (d, rational, periodic) = (self.r.bl(), self.r.b(), self.r.b());
                let (k, c) = (self.r.count(), self.r.count());
                for (code, x) in [(94, d as usize), (73, rational as usize), (74, periodic as usize), (95, k), (96, c)] {
                    self.n(code, x);
                }
                (0..k).for_each(|_| self.bd(40));
                for _ in 0..c {
                    let p = self.r.rd2();
                    self.p(10, p);
                    if rational {
                        self.bd(42);
                    }
                }
                if self.v >= V2010 {
                    let n = self.r.count();
                    if n > 0 {
                        (0..n + 2).for_each(|_| _ = self.r.rd2());
                    }
                }
            }
            _ => self.r.bad = true,
        }
    }

    fn dimension(&mut self, name: &str, names: &HashMap<u64, String>) {
        if self.v >= V2010 {
            self.r.rc();
        }
        self.r.bd3();
        let p = self.r.rd2();
        self.p(11, p);
        self.r.bd(); self.r.rc();
        self.put_text(1);
        self.r.bd(); self.r.bd(); self.r.bd3(); self.r.bd();
        self.r.bs(); self.r.bs(); self.r.bd(); self.r.bd();
        if self.v >= V2010 {
            self.r.b(); self.r.b(); self.r.b();
        }
        self.r.rd2();
        let mut points = |codes: &[i32]| codes.iter().for_each(|c| self.point(*c));
        let kind = match name {
            "DIM_ORDINATE" => {
                points(&[10, 13, 14]);
                6 | (self.r.rc() as i32 & 1) << 6
            }
            "DIM_LINEAR" => {
                points(&[13, 14, 10]);
                self.angle(52);
                self.angle(50);
                0
            }
            "DIM_ALIGNED" => {
                points(&[13, 14, 10]);
                self.angle(52);
                1
            }
            "DIM_ANGLE3" => {
                points(&[10, 13, 14, 15]);
                5
            }
            "DIM_ANGLE2" => {
                let p = self.r.rd2();
                self.p(16, p);
                [13, 14, 15, 10].iter().for_each(|c| self.point(*c));
                2
            }
            "DIM_RADIUS" => {
                points(&[10, 15]);
                self.r.bd();
                4
            }
            "DIM_DIAMETER" => {
                points(&[15, 10]);
                self.r.bd();
                3
            }
            _ => 7,
        };
        self.n(70, kind);
        self.o.name = "DIMENSION".into();
        for c in [3, 2] {
            let h = self.refer();
            self.n(c, names.get(&h).map_or("", |s| s));
        }
    }

    fn viewport(&mut self) {
        self.point(10);
        self.bd(40);
        self.bd(41);
        self.point(17);
        let d = self.r.bd3();
        self.p(16, flat(d));
        self.n(36, d[2]);
        self.angle(51);
        self.bd(45);
        (0..4).for_each(|_| _ = self.r.bd());
        let p = self.r.rd2();
        self.p(12, p);
        (0..3).for_each(|_| _ = self.r.rd2());
        self.r.bs();
        if self.v >= V2010 {
            self.r.bs();
        }
        let frozen = self.r.count();
        let f = self.r.bl();
        self.n(90, f);
        self.text();
        self.r.rc(); self.r.b(); self.r.b();
        (0..3).for_each(|_| _ = self.r.bd3());
        self.r.bd(); self.r.bs();
        if self.v >= V2004 {
            self.r.bs();
        }
        if self.v >= V2010 {
            self.r.b(); self.r.rc(); self.r.bd(); self.r.bd();
            self.color(0);
        }
        for _ in 0..frozen {
            let h = self.refer();
            self.n(331, hex(h));
        }
    }
}

/// How many objects belong to this one, for the time of reading.
const PARTS: i32 = -6;
