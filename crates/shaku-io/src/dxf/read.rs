use super::{OFF, SHAPED};
use crate::{CUT_OFF, Error, Report};
use encoding_rs::Encoding;
use shaku_core::geom::*;
use shaku_core::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::TAU;
use std::sync::Arc;

type R<T> = Result<T, Error>;

pub(crate) struct Pair {
    pub code: i32,
    pub value: String,
}

/// Group codes of one object, in file order.
#[derive(Default)]
pub(crate) struct Obj {
    pub name: String,
    pub v: Vec<Pair>,
}

/// The objects of each section, and the variables of the header.
#[derive(Default)]
pub(crate) struct Raw {
    pub sections: HashMap<String, Vec<Obj>>,
    pub header: HashMap<String, Obj>,
    pub report: Report,
}

impl Obj {
    pub fn s(&self, code: i32) -> Option<&str> {
        self.v.iter().find(|p| p.code == code).map(|p| p.value.as_str())
    }
    fn f(&self, code: i32) -> Option<f64> {
        self.s(code).and_then(num)
    }
    fn fd(&self, code: i32, default: f64) -> f64 {
        self.f(code).unwrap_or(default)
    }
    fn i(&self, code: i32) -> i64 {
        self.f(code).unwrap_or(0.0) as i64
    }
    fn p(&self, code: i32) -> Option<Vec2> {
        Some(vec2(self.f(code)?, self.f(code + 10)?))
    }
    fn pd(&self, code: i32) -> Vec2 {
        self.p(code).unwrap_or_default()
    }
}

fn num(s: &str) -> Option<f64> {
    s.trim().parse().ok()
}

// ---- tokens ---------------------------------------------------------------

fn tokens(data: &[u8]) -> R<Vec<Pair>> {
    const SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";
    let raw = if let Some(body) = data.strip_prefix(SENTINEL) { binary(body)? } else { ascii(data)? };
    let enc = encoding(&raw);
    Ok(raw.into_iter().map(|(code, v)| Pair { code, value: enc.decode(v).0.into_owned() }).collect())
}

fn ascii(data: &[u8]) -> R<Vec<(i32, &[u8])>> {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let mut lines = data.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l));
    let mut out = vec![];
    let mut line = 0;
    while let Some(c) = lines.next() {
        line += 2;
        let c = String::from_utf8_lossy(c);
        if c.trim().is_empty() {
            line -= 1;
            continue;
        }
        let code = c.trim().parse().map_err(|_| Error::Format(format!("DXF: bad group code near line {line}")))?;
        let Some(v) = lines.next() else { break };
        out.push((code, v));
    }
    Ok(out)
}

/// Binary values are turned into their text form, so one parser serves both.
fn binary(b: &[u8]) -> R<Vec<(i32, &[u8])>> {
    let mut out: Vec<(i32, &[u8])> = vec![];
    // R12 used one-byte group codes.
    let short = b.get(1).is_some_and(|c| *c != 0);
    let mut i = 0;
    let end = || Error::Format("DXF: binary file ends early".into());
    while i < b.len() {
        let code = if short && b[i] != 255 {
            i += 1;
            b[i - 1] as i32
        } else {
            i += short as usize;
            let c = b.get(i..i + 2).ok_or_else(end)?;
            i += 2;
            i16::from_le_bytes([c[0], c[1]]) as i32
        };
        let n = match code {
            10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => 8,
            60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => 2,
            90..=99 | 420..=429 | 440..=459 | 1071 => 4,
            160..=169 => 8,
            290..=299 => 1,
            310..=319 | 1004 => {
                let n = *b.get(i).ok_or_else(end)? as usize;
                i += 1 + n;
                continue;
            }
            _ => {
                let n = b[i..].iter().position(|c| *c == 0).ok_or_else(end)?;
                out.push((code, &b[i..i + n]));
                i += n + 1;
                continue;
            }
        };
        let v = b.get(i..i + n).ok_or_else(end)?;
        i += n;
        let text = match (n, code) {
            (8, 160..=169) => i64::from_le_bytes(v.try_into().unwrap()).to_string(),
            (8, _) => f64::from_le_bytes(v.try_into().unwrap()).to_string(),
            (4, _) => i32::from_le_bytes(v.try_into().unwrap()).to_string(),
            (2, _) => i16::from_le_bytes(v.try_into().unwrap()).to_string(),
            _ => v[0].to_string(),
        };
        // Lives as long as the program; a file is read once and is small.
        out.push((code, Box::leak(text.into_boxed_str()).as_bytes()));
    }
    Ok(out)
}

fn encoding(raw: &[(i32, &[u8])]) -> &'static Encoding {
    let var = |name: &[u8]| {
        let i = raw.iter().take(4000).position(|(c, v)| *c == 9 && *v == name)?;
        raw.get(i + 1).map(|(_, v)| String::from_utf8_lossy(v).trim().to_ascii_uppercase())
    };
    if var(b"$ACADVER").is_some_and(|v| v.as_str() >= "AC1021") {
        return encoding_rs::UTF_8;
    }
    let page = var(b"$DWGCODEPAGE").unwrap_or_default();
    let n = page.trim_start_matches("ANSI_").trim_start_matches("DOS");
    match n {
        "932" => encoding_rs::SHIFT_JIS,
        "936" => encoding_rs::GBK,
        "949" => encoding_rs::EUC_KR,
        "950" => encoding_rs::BIG5,
        "1250" => encoding_rs::WINDOWS_1250,
        "1251" => encoding_rs::WINDOWS_1251,
        _ => {
            // Many programs forget to say so: trust the bytes.
            let all: Vec<u8> = raw.iter().filter(|(c, _)| matches!(c, 1..=9)).flat_map(|(_, v)| v.iter().copied().chain(*b"\n")).collect();
            if std::str::from_utf8(&all).is_ok() {
                encoding_rs::UTF_8
            } else if !encoding_rs::SHIFT_JIS.decode(&all).2 {
                encoding_rs::SHIFT_JIS
            } else {
                encoding_rs::WINDOWS_1252
            }
        }
    }
}

// ---- document ---------------------------------------------------------------

struct Ctx {
    layers: HashMap<String, LayerId>,
    dimstyles: HashMap<String, DimStyle>,
    dimscale: f64,
    report: Report,
    tables: Tables,
    /// Viewports name layers by handle.
    handles: HashMap<String, LayerId>,
    /// Block record → name.
    records: HashMap<String, String>,
    /// Objects of layouts that are not the active one, by the name of their block.
    sheets: HashMap<String, Vec<Obj>>,
    /// Length factors that count on layouts only.
    on_paper: HashMap<String, f64>,
    paper: bool,
    /// Handle of an object → number of its group.
    groups: HashMap<String, u32>,
    /// Handle of the definition of a picture → its file.
    files: HashMap<String, String>,
}

pub fn read(data: &[u8]) -> R<(Document, Report)> {
    let t = tokens(data)?;
    let mut sections: HashMap<String, Vec<Obj>> = HashMap::new();
    let mut header: HashMap<String, Obj> = HashMap::new();
    let mut i = 0;
    while i < t.len() {
        if !(t[i].code == 0 && t[i].value.trim() == "SECTION") {
            i += 1;
            continue;
        }
        let name = t.get(i + 1).map(|p| p.value.trim().to_string()).unwrap_or_default();
        i += 2;
        if name == "HEADER" {
            let mut cur = String::new();
            while i < t.len() && t[i].code != 0 {
                if t[i].code == 9 {
                    cur = t[i].value.trim().to_string();
                    header.insert(cur.clone(), Obj::default());
                } else if let Some(o) = header.get_mut(&cur) {
                    o.v.push(Pair { code: t[i].code, value: t[i].value.clone() });
                }
                i += 1;
            }
            continue;
        }
        let objs = sections.entry(name).or_default();
        while i < t.len() && !(t[i].code == 0 && t[i].value.trim() == "ENDSEC") {
            if t[i].code == 0 {
                objs.push(Obj { name: t[i].value.trim().to_string(), v: vec![] });
            } else if let Some(o) = objs.last_mut() {
                o.v.push(Pair { code: t[i].code, value: t[i].value.clone() });
            }
            i += 1;
        }
    }
    if sections.is_empty() && header.is_empty() {
        return Err(Error::Format("DXF: no sections found".into()));
    }
    // The other formats cannot be read at all when they are cut off, this one looks like a smaller drawing.
    let mut report = Report::default();
    if !t.iter().rev().any(|p| p.code == 0 && p.value.trim() == "EOF") {
        report.skip(CUT_OFF);
    }
    Ok(build(Raw { sections, header, report }))
}

/// DWG comes this way too: it holds the same objects in another wrapping.
pub(crate) fn build(raw: Raw) -> (Document, Report) {
    let Raw { mut sections, header, report } = raw;
    let var = |n: &str, c: i32| header.get(n).and_then(|o| o.f(c)).filter(|v| v.is_finite());

    let positive = |v: Option<f64>| v.filter(|x| *x > 0.0).unwrap_or(1.0);
    let scale = positive(var("$DIMSCALE", 40));
    let mut c = Ctx {
        layers: HashMap::new(),
        dimstyles: HashMap::new(),
        dimscale: scale,
        report,
        tables: Tables::default(),
        handles: HashMap::new(),
        records: HashMap::new(),
        sheets: HashMap::new(),
        on_paper: HashMap::new(),
        paper: false,
        groups: HashMap::new(),
        files: HashMap::new(),
    };
    c.tables.settings.scale = scale;
    c.tables.settings.ltscale = positive(var("$LTSCALE", 40)) / scale;
    if let Some(h) = var("$TEXTSIZE", 40).filter(|h| *h > 0.0) {
        c.tables.settings.text_height = h / scale;
    }
    if let (Some(a), Some(b)) = (header.get("$LIMMIN").and_then(|o| o.p(10)), header.get("$LIMMAX").and_then(|o| o.p(10))) {
        let s = (b - a) / scale;
        if s.is_finite() && s.x > 10.0 && s.y > 10.0 && s.x < 1e6 {
            c.tables.settings.paper = (s.x, s.y);
        }
    }
    c.tables(sections.remove("TABLES").unwrap_or_default());
    if let Some(id) = header.get("$CLAYER").and_then(|o| o.s(8)).and_then(|n| c.layers.get(&n.trim().to_uppercase())) {
        c.tables.current_layer = *id;
    }
    // New dimensions have to go with those that are there. What the header says was changed after the style was chosen.
    let current = header.get("$DIMSTYLE").and_then(|o| o.s(2)).unwrap_or("Standard").trim().to_uppercase();
    let mut dim = c.dimstyles.get(&current).cloned().unwrap_or(DimStyle { scale, ..DimStyle::default() });
    for (name, code, of_style) in DIM_VARS {
        if let Some(v) = var(name, code) {
            vary(&mut dim, of_style, v);
        }
    }
    if let Some(post) = header.get("$DIMPOST").and_then(|o| o.s(1)) {
        dim = affixes(dim, post);
    }
    // There is one scale for all of the drawing.
    let k = dim.scale / scale;
    for v in [&mut dim.text_height, &mut dim.arrow_size, &mut dim.ext_offset, &mut dim.ext_beyond, &mut dim.text_gap] {
        *v *= k;
    }
    c.tables.settings.dim = DimStyle { scale: 1.0, ..dim };
    let objects = sections.remove("OBJECTS").unwrap_or_default();
    for (i, o) in objects.iter().filter(|o| o.name == "GROUP").enumerate() {
        let of = o.v.iter().filter(|p| p.code == 340).map(|p| (p.value.trim().to_uppercase(), i as u32 + 1));
        c.groups.extend(of);
    }
    c.files.extend(objects.iter().filter(|o| o.name == "IMAGEDEF").filter_map(|o| Some((o.s(5)?.trim().to_uppercase(), plain(o.s(1)?)))));
    c.blocks(sections.remove("BLOCKS").unwrap_or_default());
    let (mut model, mut active) = (vec![], vec![]);
    let mut on = false;
    for o in sections.remove("ENTITIES").unwrap_or_default() {
        // Parts go where the object they belong to went.
        if !matches!(o.name.as_str(), "VERTEX" | "ATTRIB" | "SEQEND") {
            on = o.i(67) == 1;
        }
        if on { active.push(o) } else { model.push(o) }
    }
    let ents = c.entities(model);
    if !active.is_empty() {
        c.sheets.entry(ACTIVE.into()).or_default().extend(active);
    }

    // Everything else in Shaku is millimetres.
    let number = var("$INSUNITS", 70).unwrap_or(0.0) as u8;
    let unit = style::unit(number).unwrap_or(1.0);
    let mut doc = Document::new();
    let mut ents = ents;
    if unit != 1.0 {
        c.report.unit_scale = Some(unit);
        ents.iter_mut().for_each(|e| in_unit(e, unit));
        for b in c.tables.blocks.values_mut() {
            let b = Arc::make_mut(b);
            b.base = b.base * unit;
            b.entities.iter_mut().for_each(|e| in_unit(e, unit));
            for a in &mut b.attdefs {
                a.text = a.text.transform(&Transform::scale(unit, unit));
            }
        }
        // The paper keeps its size, one paper millimetre now covers more ground.
        let s = &mut c.tables.settings;
        (s.unit, s.scale) = (number, s.scale * unit);
        if s.paper.0 < 100.0 || s.paper.1 < 100.0 {
            // A sheet in inches, most likely.
            s.paper = Settings::default().paper;
        }
        s.dim.factor /= unit;
    }
    let limits = header.get("$PLIMMIN").and_then(|o| o.p(10)).zip(header.get("$PLIMMAX").and_then(|o| o.p(10)));
    let sheets = c.layouts(&objects, limits, unit);
    // Pictures of dimensions and the like. Dimensions are drawn anew, so they would only pile up with every save.
    let inside = c.tables.blocks.values().flat_map(|b| &b.entities);
    let all = ents.iter().chain(sheets.iter().flat_map(|s| &s.entities)).chain(inside);
    let used: HashSet<Arc<str>> = all.filter_map(|e| if let Kind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None }).collect();
    c.tables.blocks.retain(|n, _| !n.starts_with('*') || used.contains(n));
    *doc.tables_mut() = c.tables;
    for e in ents {
        doc.insert(e);
    }
    let mut front = MODEL;
    for s in sheets {
        let name = layout::free_name(&s.name, &doc.tables().layouts);
        let id = doc.add_layout(&name, s.paper);
        if s.active {
            front = id;
        }
        doc.switch(id);
        for e in s.entities {
            doc.insert(e);
        }
        doc.switch(MODEL);
    }
    if header.get("$TILEMODE").and_then(|o| o.f(70)) == Some(0.0) {
        doc.switch(front);
    }
    (doc, c.report)
}

/// Block of the layout whose objects are in the section of the model's.
const ACTIVE: &str = "*PAPER_SPACE";

struct Sheet {
    name: String,
    paper: (f64, f64),
    active: bool,
    entities: Vec<Entity>,
}

/// Text as displayed: `%%c` and `\U+XXXX` escapes resolved.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        let rest: String = it.clone().take(7).collect();
        if c == '%' && rest.starts_with('%') && rest.len() > 1 {
            it.next();
            match it.next().map(|c| c.to_ascii_lowercase()) {
                Some('c') => out.push('φ'),
                Some('d') => out.push('°'),
                Some('p') => out.push('±'),
                Some('%') => out.push('%'),
                Some('u' | 'o' | 'k') | None => {}
                Some(d) if d.is_ascii_digit() => {
                    let mut n = d.to_digit(10).unwrap();
                    for _ in 0..2 {
                        if let Some(x) = it.peek().and_then(|c| c.to_digit(10)) {
                            n = n * 10 + x;
                            it.next();
                        }
                    }
                    out.extend(char::from_u32(n));
                }
                Some(x) => out.extend(['%', '%', x]),
            }
        } else if c == '\\' && rest.to_ascii_uppercase().starts_with("U+") && rest.is_char_boundary(6.min(rest.len())) {
            let unit = |s: &str| s.get(2..6).and_then(|h| u16::from_str_radix(h, 16).ok());
            let second: String = it.clone().skip(7).take(6).collect();
            let pair = [unit(&rest), unit(&second).filter(|_| rest.ends_with('\\') && second.to_ascii_uppercase().starts_with("U+"))];
            let units = pair.into_iter().map_while(|u| u);
            match char::decode_utf16(units).next() {
                Some(Ok(u)) => {
                    out.push(u);
                    it.nth(if u.len_utf16() == 2 { 12 } else { 5 });
                }
                _ => out.push(c),
            }
        } else if c == '^' && rest.starts_with(['I', 'J', 'M']) {
            it.next();
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// MTEXT without its inline formatting.
pub(crate) fn mtext(s: &str) -> String {
    let s = plain(s);
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' | '}' => {}
            '\\' => match it.next() {
                Some('P' | 'X') => out.push('\n'),
                Some('~') => out.push(' '),
                Some(c @ ('\\' | '{' | '}')) => out.push(c),
                Some('S') => {
                    // Stacked fraction.
                    for c in it.by_ref().take_while(|c| *c != ';') {
                        out.push(if matches!(c, '^' | '#') { '/' } else { c });
                    }
                }
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'N') | None => {}
                Some('A' | 'C' | 'c' | 'F' | 'f' | 'H' | 'Q' | 'T' | 'W' | 'p') => {
                    for _ in it.by_ref().take_while(|c| *c != ';') {}
                }
                Some(c) => out.push(c),
            },
            c => out.push(c),
        }
    }
    out.trim_end_matches('\n').to_string()
}

fn color(o: &Obj) -> Option<Color> {
    if let Some(c) = o.f(420) {
        let c = c as u32;
        return Some(Color::True(Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)));
    }
    match o.f(62)?.abs() as i64 {
        0 => Some(Color::ByBlock),
        c @ 1..=255 => Some(Color::Aci(c as u8)),
        _ => Some(Color::ByLayer),
    }
}

impl Ctx {
    fn tables(&mut self, objs: Vec<Obj>) {
        for o in objs {
            let name = plain(o.s(2).unwrap_or("").trim());
            match o.name.as_str() {
                "LAYER" => {
                    if name.is_empty() {
                        continue;
                    }
                    let mut l = Layer::new(name.clone());
                    l.color = color(&o).unwrap_or(Color::Aci(7));
                    let flags = o.i(70);
                    l.visible = o.fd(62, 7.0) >= 0.0;
                    l.frozen = flags & 1 != 0;
                    l.locked = flags & 4 != 0;
                    l.linetype = o.s(6).unwrap_or(style::CONTINUOUS).trim().into();
                    l.weight = o.f(370).filter(|w| *w >= 0.0).map(|w| w as u16);
                    l.plot = o.fd(290, 1.0) != 0.0;
                    let id = if name == "0" {
                        self.tables.layers.insert(LayerId(0), l);
                        LayerId(0)
                    } else {
                        self.tables.add_layer(l)
                    };
                    self.layers.insert(name.to_uppercase(), id);
                    self.handles.insert(o.s(5).unwrap_or("").trim().to_uppercase(), id);
                }
                "BLOCK_RECORD" => drop(self.records.insert(o.s(5).unwrap_or("").trim().to_uppercase(), name.to_uppercase())),
                "LTYPE" => {
                    let builtin = ["BYLAYER", "BYBLOCK", "CONTINUOUS"];
                    if name.is_empty() || builtin.contains(&name.to_uppercase().as_str()) {
                        continue;
                    }
                    let pattern = o.v.iter().filter(|p| p.code == 49).filter_map(|p| num(&p.value)).collect();
                    let lt = Linetype { name: name.as_str().into(), description: plain(o.s(3).unwrap_or("")), pattern };
                    self.tables.linetypes.retain(|l| !l.name.eq_ignore_ascii_case(&name));
                    self.tables.linetypes.push(lt);
                }
                "DIMSTYLE" => {
                    let d = DimStyle::default();
                    let scale = o.f(40).filter(|s| *s > 0.0).unwrap_or(self.dimscale);
                    let st = DimStyle {
                        scale,
                        // AutoCAD leaves out what is as it was in the beginning, which is in inches.
                        text_height: o.fd(140, 0.18),
                        arrow_size: o.fd(41, 0.18),
                        ext_offset: o.fd(42, 0.0625),
                        ext_beyond: o.fd(44, 0.18),
                        text_gap: o.fd(147, 0.09).abs(),
                        decimals: o.fd(271, 4.0).clamp(0.0, 8.0) as u8,
                        arrow: if o.fd(142, 0.0) > 0.0 { Arrow::Tick } else { Arrow::Filled },
                        factor: factor(o.f(144)),
                        ..d
                    };
                    let st = affixes(st, o.s(3).unwrap_or(""));
                    if let Some(f) = o.f(144).filter(|f| *f < 0.0 && f.is_finite()) {
                        self.on_paper.insert(name.to_uppercase(), -f);
                    }
                    self.dimstyles.insert(name.to_uppercase(), st);
                }
                _ => {}
            }
        }
    }

    fn layer(&mut self, name: &str) -> LayerId {
        let name = plain(name.trim());
        let name = if name.is_empty() { "0".into() } else { name };
        if name == "0" {
            return LayerId(0);
        }
        if let Some(id) = self.layers.get(&name.to_uppercase()) {
            return *id;
        }
        let id = self.tables.add_layer(Layer::new(name.clone()));
        self.layers.insert(name.to_uppercase(), id);
        id
    }

    fn props(&mut self, o: &Obj) -> Props {
        Props {
            layer: self.layer(o.s(8).unwrap_or("0")),
            color: color(o).unwrap_or_default(),
            linetype: match o.s(6).map(str::trim) {
                None | Some("") => LinetypeRef::ByLayer,
                Some(n) if n.eq_ignore_ascii_case("BYLAYER") => LinetypeRef::ByLayer,
                Some(n) if n.eq_ignore_ascii_case("BYBLOCK") => LinetypeRef::ByBlock,
                Some(n) => LinetypeRef::Named(n.into()),
            },
            ltscale: o.f(48).filter(|s| *s > 0.0).unwrap_or(1.0),
            weight: o.f(370).filter(|w| *w >= 0.0).map(|w| w as u16),
            group: self.groups.get(&o.s(5).unwrap_or("").trim().to_uppercase()).copied(),
        }
    }

    fn blocks(&mut self, objs: Vec<Obj>) {
        let mut out: BTreeMap<Arc<str>, Arc<Block>> = BTreeMap::new();
        let mut it = objs.into_iter().peekable();
        while let Some(o) = it.next() {
            if o.name != "BLOCK" {
                continue;
            }
            let name = plain(o.s(2).unwrap_or(""));
            let mut body = vec![];
            while let Some(e) = it.next_if(|e| e.name != "ENDBLK" && e.name != "BLOCK") {
                body.push(e);
            }
            let up = name.to_uppercase();
            if up.starts_with(ACTIVE) {
                self.sheets.insert(up, body);
                continue;
            }
            if name.is_empty() || up.starts_with("*MODEL_SPACE") {
                continue;
            }
            if o.i(70) & (4 | 8) != 0 {
                self.report.skip("external reference");
            }
            let attdefs = body
                .iter()
                .filter(|e| e.name == "ATTDEF" && e.i(70) & 1 == 0)
                .map(|e| AttDef { tag: plain(e.s(2).unwrap_or("").trim()), text: text(e) })
                .collect();
            body.retain(|e| e.name != "ATTDEF");
            let entities = self.entities(body);
            out.insert(name.into(), Arc::new(Block { base: o.pd(10), entities, attdefs, ..Block::default() }));
        }
        self.tables.blocks = out;
    }

    /// Sheets with something on them, in the order of their tabs. Programs give every file one or two
    /// empty ones.
    fn layouts(&mut self, objects: &[Obj], limits: Option<(Vec2, Vec2)>, unit: f64) -> Vec<Sheet> {
        self.paper = true;
        let mut out: Vec<(i64, Sheet)> = vec![];
        for o in objects.iter().filter(|o| o.name == "LAYOUT") {
            // Both parts of the object use the same numbers.
            let at = o.v.iter().position(|p| p.code == 100 && p.value.trim() == "AcDbLayout").unwrap_or(0);
            let own = Obj { name: String::new(), v: o.v[at..].iter().map(|p| Pair { code: p.code, value: p.value.clone() }).collect() };
            let block = own.s(330).and_then(|h| self.records.get(&h.trim().to_uppercase())).cloned().unwrap_or_default();
            let Some(objs) = self.sheets.remove(&block) else { continue };
            let inch = if o.i(72) == 0 { 25.4 } else { 1.0 };
            // Paper millimetres per unit, unless the scale was left to fitting.
            let ratio = o.fd(142, 1.0) / o.fd(143, 1.0);
            let k = inch * if o.i(75) != 0 && ratio.is_finite() && ratio > 0.0 { ratio } else { 1.0 };
            let (w, h) = (o.fd(44, 0.0), o.fd(45, 0.0));
            let (w, h) = if o.i(73) % 2 == 1 { (h, w) } else { (w, h) };
            let (a, b) = (own.pd(10) * k, own.pd(11) * k);
            let same = (b.x - a.x - w).abs() < 1.0 && (b.y - a.y - h).abs() < 1.0;
            let usable = w >= 1.0 && h >= 1.0;
            // The origin is where the printer can begin to print.
            let corner = if same || !usable { a } else if o.i(73) == 0 { vec2(-o.fd(40, 0.0), -o.fd(41, 0.0)) } else { Vec2::ZERO };
            let paper = if usable { (w, h) } else { (b.x - a.x, b.y - a.y) };
            let entities = self.sheet(objs, k, unit, corner);
            out.push((own.i(71), Sheet { name: plain(own.s(1).unwrap_or("").trim()), paper, active: block == ACTIVE, entities }));
        }
        // Old files have one sheet and say nothing about it but its limits.
        if let Some(objs) = self.sheets.remove(ACTIVE) {
            let (a, b) = limits.filter(|(a, b)| b.x - a.x >= 1.0 && b.y - a.y >= 1.0).unwrap_or((Vec2::ZERO, vec2(420.0, 297.0)));
            let entities = self.sheet(objs, 1.0, unit, a);
            out.push((i64::MAX, Sheet { name: "Layout1".into(), paper: (b.x - a.x, b.y - a.y), active: true, entities }));
        }
        out.sort_by_key(|s| s.0);
        self.paper = false;
        out.into_iter().map(|s| s.1).filter(|s| !s.entities.is_empty()).collect()
    }

    fn sheet(&mut self, objs: Vec<Obj>, k: f64, unit: f64, corner: Vec2) -> Vec<Entity> {
        let mut all = self.entities(objs);
        let to_corner = Transform::translate(-corner);
        for e in &mut all {
            match &mut e.kind {
                Kind::Viewport(v) => {
                    v.target = v.target * unit;
                    v.scale *= unit / k;
                    (v.center, v.width, v.height) = (v.center * k, v.width * k, v.height * k);
                }
                _ => {
                    in_unit(e, k);
                    if let Kind::Insert(i) = &mut e.kind {
                        // Blocks are in millimetres of the model by now.
                        (i.sx, i.sy) = (i.sx * k / unit, i.sy * k / unit);
                    }
                }
            }
            if corner != Vec2::ZERO {
                e.kind = e.kind.transform(&to_corner);
            }
        }
        all
    }

    fn viewport(&mut self, o: &Obj) -> Option<Kind> {
        // Number 1 is the sheet itself.
        if !self.paper || o.i(69) == 1 {
            return None;
        }
        let up = o.fd(36, 1.0);
        let from_above = up > 0.0 && o.pd(16).len() < 1e-9 * up;
        let (Some(high), true) = (o.f(45), from_above) else {
            // Seen from the side, or a file so old that it does not say what shows.
            self.report.skip("viewport");
            return None;
        };
        let flags = o.i(90);
        if flags & SHAPED != 0 {
            self.report.skip("viewport shape");
        }
        let turn = signed_angle(o.fd(51, 0.0).to_radians());
        let frozen = o.v.iter().filter(|p| p.code == 331).filter_map(|p| self.handles.get(&p.value.trim().to_uppercase()).copied()).collect();
        let height = o.fd(41, 0.0);
        Some(Kind::Viewport(Box::new(Viewport {
            center: o.pd(10),
            width: o.fd(40, 0.0),
            height,
            target: o.pd(12).rotate(-turn) + o.pd(17),
            scale: high / height,
            turn,
            frozen,
            off: flags & OFF != 0,
        })))
    }

    fn entities(&mut self, objs: Vec<Obj>) -> Vec<Entity> {
        let mut out: Vec<Entity> = vec![];
        let mut it = objs.into_iter().peekable();
        while let Some(o) = it.next() {
            let mut subs = vec![];
            if matches!(o.name.as_str(), "POLYLINE" | "INSERT") {
                while let Some(s) = it.next_if(|s| matches!(s.name.as_str(), "VERTEX" | "ATTRIB")) {
                    subs.push(s);
                }
                it.next_if(|s| s.name == "SEQEND");
            }
            if o.i(60) == 1 {
                self.report.skip("invisible");
                continue;
            }
            let props = self.props(&o);
            // Objects seen from below are mirrored.
            let flipped = o.fd(230, 1.0) < -0.5;
            let ocs = !matches!(o.name.as_str(), "LINE" | "POINT" | "ELLIPSE" | "SPLINE" | "MTEXT" | "DIMENSION" | "ARC_DIMENSION" | "LEADER" | "XLINE" | "RAY" | "WIPEOUT" | "IMAGE");
            for (mut p, mut k) in self.shapes(&o, &subs, &props) {
                if flipped && ocs {
                    k = k.transform(&Transform::scale(-1.0, 1.0));
                }
                if matches!(k, Kind::Polyline(_)) && p.linetype == LinetypeRef::ByLayer {
                    p.linetype = props.linetype.clone();
                }
                out.push(Entity { props: p, kind: k });
            }
        }
        out
    }

    fn shapes(&mut self, o: &Obj, subs: &[Obj], props: &Props) -> Vec<(Props, Kind)> {
        let one = |k: Kind| vec![(props.clone(), k)];
        match o.name.as_str() {
            "LINE" => one(Kind::Line { a: o.pd(10), b: o.pd(11) }),
            "XLINE" | "RAY" => one(Kind::Ray { p: o.pd(10), d: o.pd(11).unit(), both: o.name == "XLINE" }),
            "CIRCLE" => one(Kind::Circle { c: o.pd(10), r: o.fd(40, 0.0) }),
            "ARC" => {
                let (s, e) = (o.fd(50, 0.0).to_radians(), o.fd(51, 360.0).to_radians());
                let w = norm_angle(e - s);
                let sweep = if w < 1e-12 { TAU } else { w };
                one(Curve::Arc { c: o.pd(10), r: o.fd(40, 0.0), start: s, sweep }.into())
            }
            "ELLIPSE" => {
                let (s, e) = (o.fd(41, 0.0), o.fd(42, TAU));
                let w = norm_angle(e - s);
                let sweep = if w < 1e-9 || (e - s).abs() >= TAU - 1e-9 { TAU } else { w };
                let major = o.pd(11);
                let n = if o.fd(230, 1.0) < 0.0 { -1.0 } else { 1.0 };
                one(Curve::Ellipse { c: o.pd(10), u: major, v: major.perp() * (o.fd(40, 1.0) * n), start: s, sweep }.into())
            }
            "POINT" => one(Kind::Point { p: o.pd(10) }),
            "LWPOLYLINE" => {
                let mut verts: Vec<PVertex> = vec![];
                for p in &o.v {
                    match (p.code, num(&p.value)) {
                        (10, Some(x)) => verts.push(vec2(x, 0.0).into()),
                        (20, Some(y)) => {
                            if let Some(v) = verts.last_mut() {
                                v.p.y = y;
                            }
                        }
                        (42, Some(b)) => {
                            if let Some(v) = verts.last_mut() {
                                v.bulge = b;
                            }
                        }
                        _ => {}
                    }
                }
                let list = |c: i32| o.v.iter().filter(|p| p.code == c).filter_map(|p| num(&p.value)).collect::<Vec<f64>>();
                let width = o.f(43).unwrap_or_else(|| self.width(list(40).into_iter().chain(list(41)), 0.0));
                one(Kind::Polyline(Polyline { verts, closed: o.i(70) & 1 != 0, width }))
            }
            "POLYLINE" => {
                let flags = o.i(70);
                if flags & (16 | 64) != 0 {
                    self.report.skip("mesh");
                    return vec![];
                }
                let verts = subs
                    .iter()
                    // Control points of a fitted curve are not on it.
                    .filter(|v| v.name == "VERTEX" && v.i(70) & 16 == 0)
                    .map(|v| PVertex { p: v.pd(10), bulge: v.fd(42, 0.0) })
                    .collect();
                // Vertices without a width of their own take the common one.
                let common = o.fd(40, 0.0);
                let own = subs.iter().filter(|v| v.name == "VERTEX").flat_map(|v| [v.fd(40, common), v.fd(41, o.fd(41, common))]);
                let width = self.width(own, common);
                one(Kind::Polyline(Polyline { verts, closed: flags & 1 != 0, width }))
            }
            "SPLINE" => {
                let list = |c: i32| o.v.iter().filter(|p| p.code == c).filter_map(|p| num(&p.value)).collect::<Vec<f64>>();
                let zip = |c: i32| list(c).into_iter().zip(list(c + 10)).map(|(x, y)| vec2(x, y)).collect::<Vec<_>>();
                let mut s = Spline { degree: o.i(71).clamp(0, 25) as usize, knots: list(40), ctrl: zip(10), weights: list(41) };
                if s.weights.iter().all(|w| (*w - 1.0).abs() < 1e-12) {
                    s.weights.clear();
                }
                if s.is_valid() {
                    return one(Kind::Spline(s));
                }
                match Spline::through(&zip(11), o.i(70) & 1 != 0) {
                    Some(s) => one(Kind::Spline(s)),
                    None => {
                        self.report.skip("SPLINE");
                        vec![]
                    }
                }
            }
            "TEXT" | "ATTRIB" => {
                let t = text(o);
                if t.content.trim().is_empty() || (o.name == "ATTRIB" && o.i(70) & 1 != 0) { vec![] } else { one(Kind::Text(t)) }
            }
            "MTEXT" => {
                let raw: String = o.v.iter().filter(|p| p.code == 3).chain(o.v.iter().filter(|p| p.code == 1)).map(|p| p.value.as_str()).collect();
                let mut t = Text::new(o.pd(10), o.fd(40, 2.5), mtext(&raw));
                let at = o.i(71).clamp(1, 9) - 1;
                t.halign = [HAlign::Left, HAlign::Center, HAlign::Right][(at % 3) as usize];
                t.valign = [VAlign::Top, VAlign::Middle, VAlign::Bottom][(at / 3) as usize];
                t.rotation = match o.p(11) {
                    Some(d) if d.len() > 0.0 => d.angle(),
                    _ => o.fd(50, 0.0).to_radians(),
                };
                // Lines are broken where the text says so, not at a given width.
                // Real fonts run narrower than our cells, hence the margin.
                let wide = t.content.lines().map(|l| t.line_width(l)).fold(0.0, f64::max);
                if o.f(41).is_some_and(|w| w > 0.0 && wide > w * 1.25) {
                    self.report.skip("line breaks in a text");
                }
                if t.content.trim().is_empty() { vec![] } else { one(Kind::Text(t)) }
            }
            "INSERT" => self.insert(o, subs, props),
            "SOLID" | "TRACE" | "3DFACE" => {
                // Corners are stored in a Z, except for faces.
                let mut p = vec![o.pd(10), o.pd(11), o.pd(12)];
                if let Some(q) = o.p(13).filter(|q| !q.near(p[2], 1e-9)) {
                    p.push(q);
                }
                if o.name == "3DFACE" {
                    return one(Kind::Polyline(Polyline::new(p, true)));
                }
                if p.len() == 4 {
                    p.swap(2, 3);
                }
                one(Kind::Hatch(Hatch { loops: vec![p.into_iter().map(Into::into).collect()], fill: HatchFill::Solid }))
            }
            "HATCH" => match read_hatch(o) {
                Some(h) => {
                    if let HatchFill::Pattern { name, .. } = &h.fill
                        && !hatch::is_known(name)
                    {
                        self.report.skip(format!("hatch pattern: {name}"));
                    }
                    one(Kind::Hatch(h))
                }
                None => {
                    self.report.skip("HATCH");
                    vec![]
                }
            },
            "LEADER" => {
                let xs: Vec<f64> = o.v.iter().filter(|p| p.code == 10).filter_map(|p| num(&p.value)).collect();
                let ys = o.v.iter().filter(|p| p.code == 20).filter_map(|p| num(&p.value));
                let pts: Vec<Vec2> = xs.into_iter().zip(ys).map(|(x, y)| vec2(x, y)).collect();
                if pts.len() < 2 {
                    return vec![];
                }
                let st = self.dimstyles.get(&o.s(3).unwrap_or("").trim().to_uppercase()).cloned().unwrap_or_default();
                let (tip, u) = (pts[0], (pts[1] - pts[0]).unit());
                let s = st.arrow_size * st.scale;
                let (b, w) = (tip + u * s, u.perp() * (s / 6.0));
                let head = Hatch { loops: vec![vec![tip.into(), (b + w).into(), (b - w).into()]], fill: HatchFill::Solid };
                vec![
                    (props.clone(), Kind::Polyline(Polyline::new(pts, false))),
                    (props.clone(), Kind::Hatch(head)),
                ]
            }
            "WIPEOUT" => {
                let list = |c: i32| o.v.iter().filter(|p| p.code == c).filter_map(|p| num(&p.value)).collect::<Vec<f64>>();
                let mut v: Vec<Vec2> = list(14).into_iter().zip(list(24)).map(|(x, y)| vec2(x, y)).collect();
                if let (1, [a, b]) = (o.i(71), &v[..]) {
                    v = BBox::new(*a, *b).corners().to_vec();
                }
                if v.len() > 3 && v[0].near(v[v.len() - 1], 1e-9) {
                    v.pop();
                }
                let (at, x, y) = (o.pd(10), o.pd(11), o.pd(12));
                let l = v.iter().map(|q| (at + x * (q.x + 0.5) + y * (0.5 - q.y)).into()).collect();
                one(Kind::Hatch(Hatch { loops: vec![l], fill: HatchFill::Mask }))
            }
            "IMAGE" => {
                // The corner and one pixel each way; the size in pixels.
                let (u, v, n) = (o.pd(11), o.pd(12), o.pd(13));
                let file = o.s(340).and_then(|h| self.files.get(&h.trim().to_uppercase())).cloned().unwrap_or_default();
                let (width, height) = (u.len() * n.x, v.len() * n.y);
                if file.is_empty() || !(width > 0.0 && height > 0.0) {
                    self.report.skip("IMAGE");
                    return vec![];
                }
                one(Kind::Image(picture::Image { pos: o.pd(10), width, height, rotation: u.angle(), file, extra: String::new(), label: 3.0 * self.dimscale, tilt: 0.0 }))
            }
            "DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" => match self.dimension(o) {
                Some(d) => one(Kind::Dimension(Box::new(d))),
                None => {
                    // Keep the picture when the kind is unknown.
                    let name: Arc<str> = plain(o.s(2).unwrap_or("")).into();
                    if self.tables.blocks.contains_key(&name) {
                        return one(Kind::Insert(Insert::new(name, Vec2::ZERO)));
                    }
                    self.report.skip("DIMENSION");
                    vec![]
                }
            },
            "VIEWPORT" => self.viewport(o).map(one).unwrap_or_default(),
            // Outside of blocks: the makings of one.
            "ATTDEF" => one(Kind::Text(Text { tag: Some(plain(o.s(2).unwrap_or("").trim()).into()), ..text(o) })),
            "SEQEND" | "VERTEX" => vec![],
            n => {
                self.report.skip(n);
                vec![]
            }
        }
    }

    /// One width for the whole polyline; `v` are the widths at its corners.
    fn width(&mut self, v: impl Iterator<Item = f64>, common: f64) -> f64 {
        let v: Vec<f64> = v.collect();
        let first = v.first().copied().unwrap_or(common);
        if v.iter().any(|w| (w - first).abs() > 1e-9) {
            self.report.skip("changing line width");
            return common;
        }
        first
    }

    fn insert(&mut self, o: &Obj, subs: &[Obj], props: &Props) -> Vec<(Props, Kind)> {
        let mut base = Insert {
            sx: o.fd(41, 1.0),
            sy: o.fd(42, 1.0),
            rotation: o.fd(50, 0.0).to_radians(),
            ..Insert::new(plain(o.s(2).unwrap_or("")), o.pd(10))
        };
        let mut out = vec![];
        let defs = self.tables.blocks.get(&base.block).map(|b| b.attdefs.clone()).unwrap_or_default();
        for a in subs.iter().filter(|s| s.name == "ATTRIB" && s.i(70) & 1 == 0) {
            let tag = plain(a.s(2).unwrap_or("").trim());
            let value = plain(a.s(1).unwrap_or(""));
            if defs.iter().any(|d| d.tag == tag) {
                base.set_attr(&tag, value);
            } else if !value.trim().is_empty() {
                let p = self.props(a);
                out.push((p, Kind::Text(text(a))));
            }
        }
        // MINSERT grids.
        let (cols, rows) = (o.i(70).clamp(1, 1000), o.i(71).clamp(1, 1000));
        for r in 0..rows {
            for c in 0..cols {
                let d = vec2(c as f64 * o.fd(44, 0.0), r as f64 * o.fd(45, 0.0)).rotate(base.rotation);
                out.push((props.clone(), Kind::Insert(Insert { pos: base.pos + d, ..base.clone() })));
            }
        }
        out
    }

    fn dimension(&self, o: &Obj) -> Option<Dimension> {
        let style = self.dimstyles.get(&o.s(3).unwrap_or("").trim().to_uppercase()).cloned();
        let mut style = style.unwrap_or(DimStyle { scale: self.dimscale, ..DimStyle::default() });
        if let Some(f) = self.on_paper.get(&o.s(3).unwrap_or("").trim().to_uppercase()).filter(|_| self.paper) {
            style.factor = *f;
        }
        // Overrides of this one dimension: pairs of (variable, value).
        let mut x = o.v.iter().skip_while(|p| !(p.code == 1000 && p.value.trim() == "DSTYLE"));
        while let Some(k) = x.next() {
            if k.code != 1070 {
                continue;
            }
            let (Some(code), Some(p)) = (num(&k.value), x.next()) else { break };
            if p.code == 1000 {
                if code == 3.0 {
                    style = affixes(style, &p.value);
                }
                continue;
            }
            let Some(v) = num(&p.value) else { continue };
            vary(&mut style, code as i32, if self.paper && code == 144.0 { v.abs() } else { v });
        }
        let text = o.s(1).map(mtext).filter(|t| !t.is_empty() && t != "<>");
        let kind = match o.i(70) & 7 {
            _ if o.name == "ARC_DIMENSION" => DimKind::ArcLength { c: o.p(15)?, a: o.p(13)?, b: o.p(14)?, at: o.p(10)? },
            _ if o.name != "DIMENSION" => return None,
            t @ (0 | 1) => {
                let (a, b) = (o.p(13)?, o.p(14)?);
                let angle = if t == 1 { (b - a).angle() } else { o.fd(50, 0.0).to_radians() };
                DimKind::Linear { a, b, at: o.p(10)?, angle }
            }
            2 => {
                // Two lines: 13–14 and 15–10; the arc passes 16.
                let (p, q, r, s, at) = (o.p(13)?, o.p(14)?, o.p(15)?, o.p(10)?, o.p(16)?);
                DimKind::between_lines((p, q), (r, s), at)?
            }
            3 => {
                let (p, q) = (o.p(10)?, o.p(15)?);
                DimKind::Diameter { c: p.mid(q), on: q, at: o.p(11).unwrap_or(q) }
            }
            4 => {
                let (c, on) = (o.p(10)?, o.p(15)?);
                DimKind::Radius { c, on, at: o.p(11).unwrap_or(on) }
            }
            5 => {
                let (a, b, v, at) = (o.p(13)?, o.p(14)?, o.p(15)?, o.p(10)?);
                let t = |p: Vec2| norm_angle((p - v).angle() - (a - v).angle());
                if t(at) <= t(b) { DimKind::Angular { v, a, b, at } } else { DimKind::Angular { v, a: b, b: a, at } }
            }
            6 => DimKind::Ordinate { base: o.p(10)?, on: o.p(13)?, at: o.p(14)?, y: o.i(70) & 64 == 0 },
            _ => return None,
        };
        // An arc length of our own, written as an angle.
        if let DimKind::Angular { v: c, a, b, at } = kind {
            let d = Dimension { kind: DimKind::ArcLength { c, a, b, at }, text: None, style: style.clone() };
            if text.as_ref().is_some_and(|t| *t == d.label()) {
                return Some(d);
            }
        }
        Some(Dimension { kind, text, style })
    }
}

/// Variables of dimensions in the header: name, its code there and in a style. `$DIMPOST` is a text and goes its own way.
pub(crate) const DIM_VARS: [(&str, i32, i32); 9] = [
    ("$DIMSCALE", 40, 40),
    ("$DIMASZ", 40, 41),
    ("$DIMEXO", 40, 42),
    ("$DIMEXE", 40, 44),
    ("$DIMTXT", 40, 140),
    ("$DIMTSZ", 40, 142),
    ("$DIMLFAC", 40, 144),
    ("$DIMGAP", 40, 147),
    ("$DIMDEC", 70, 271),
];

/// Changes one variable of a style.
fn vary(style: &mut DimStyle, code: i32, v: f64) {
    match code {
        40 if v > 0.0 => style.scale = v,
        41 => style.arrow_size = v,
        42 => style.ext_offset = v,
        44 => style.ext_beyond = v,
        140 if v > 0.0 => style.text_height = v,
        142 => style.arrow = if v > 0.0 { Arrow::Tick } else { Arrow::Filled },
        144 => style.factor = factor(Some(v)),
        147 => style.text_gap = v.abs(),
        271 => style.decimals = v.clamp(0.0, 8.0) as u8,
        _ => {}
    }
}

/// Negative factors are for layouts only; the model shows the plain length.
fn factor(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(1.0)
}

/// `prefix<>suffix`; without the sign it is all suffix. A point alone is how AutoCAD says that there is none.
fn affixes(s: DimStyle, post: &str) -> DimStyle {
    let post = if post.trim() == "." { String::new() } else { mtext(post) };
    let (prefix, suffix) = post.split_once("<>").unwrap_or(("", &post));
    // `[]` stands for the length in a second unit, which is not shown.
    let clean = |s: &str| s.split("[]").next().unwrap_or("").to_string();
    DimStyle { prefix: clean(prefix), suffix: clean(suffix), ..s }
}

fn text(o: &Obj) -> Text {
    let mut t = Text::new(o.pd(10), o.fd(40, 2.5), plain(o.s(1).unwrap_or("")));
    t.rotation = o.fd(50, 0.0).to_radians();
    t.width = o.f(41).filter(|w| *w > 0.0).unwrap_or(1.0);
    // The vertical code differs between TEXT and attributes.
    let v = if o.name == "TEXT" { o.i(73) } else { o.i(74) };
    let h = o.i(72);
    t.valign = match v {
        1 => VAlign::Bottom,
        2 => VAlign::Middle,
        3 => VAlign::Top,
        _ => VAlign::Baseline,
    };
    match h {
        1 | 4 => t.halign = HAlign::Center,
        2 => t.halign = HAlign::Right,
        _ => {}
    }
    if h == 4 {
        t.valign = VAlign::Middle;
    }
    if (h != 0 || v != 0)
        && let Some(p) = o.p(11) {
            if matches!(h, 3 | 5) {
                // Aligned / fit between two points.
                let d = p - t.pos;
                t.rotation = d.angle();
                let natural = t.line_width(&t.content);
                if natural > 0.0 && d.len() > 0.0 {
                    if h == 3 { t.height *= d.len() / natural } else { t.width *= d.len() / natural }
                }
            } else {
                t.pos = p;
            }
        }
    t
}

/// Boundary data depends on order, so walk through the pairs.
fn read_hatch(o: &Obj) -> Option<Hatch> {
    let mut it = o.v.iter().skip_while(|p| p.code != 91).peekable();
    let paths = num(&it.next()?.value)? as usize;
    let mut loops = vec![];
    fn next<'a>(it: &mut impl Iterator<Item = &'a Pair>, code: i32) -> Option<f64> {
        it.find(|p| p.code == code).and_then(|p| num(&p.value))
    }
    for _ in 0..paths.min(100_000) {
        let flags = next(&mut it, 92)? as i64;
        let mut verts: Vec<PVertex> = vec![];
        if flags & 2 != 0 {
            let has_bulge = next(&mut it, 72)? != 0.0;
            next(&mut it, 73)?;
            let n = next(&mut it, 93)? as usize;
            for _ in 0..n {
                let p = vec2(next(&mut it, 10)?, next(&mut it, 20)?);
                let bulge = if has_bulge { it.next_if(|p| p.code == 42).and_then(|p| num(&p.value)).unwrap_or(0.0) } else { 0.0 };
                verts.push(PVertex { p, bulge });
            }
        } else {
            let n = next(&mut it, 93)? as usize;
            let mut curves: Vec<Curve> = vec![];
            for _ in 0..n {
                let c = match next(&mut it, 72)? as i64 {
                    1 => {
                        let a = vec2(next(&mut it, 10)?, next(&mut it, 20)?);
                        Curve::Line { a, b: vec2(next(&mut it, 11)?, next(&mut it, 21)?) }
                    }
                    t @ (2 | 3) => {
                        let c = vec2(next(&mut it, 10)?, next(&mut it, 20)?);
                        let (u, v) = if t == 2 {
                            let r = next(&mut it, 40)?;
                            (vec2(r, 0.0), vec2(0.0, r))
                        } else {
                            let u = vec2(next(&mut it, 11)?, next(&mut it, 21)?);
                            (u, u.perp() * next(&mut it, 40)?)
                        };
                        let (s, e) = (next(&mut it, 50)?.to_radians(), next(&mut it, 51)?.to_radians());
                        let ccw = next(&mut it, 73)? != 0.0;
                        // Clockwise edges store mirrored angles.
                        let (start, sweep) = if ccw { (s, e - s) } else { (-s, s - e) };
                        let sweep = if sweep.abs() < 1e-12 { TAU } else { sweep.clamp(-TAU, TAU) };
                        if t == 2 { Curve::Arc { c, r: u.x, start, sweep } } else { Curve::Ellipse { c, u, v, start, sweep } }
                    }
                    4 => {
                        let degree = next(&mut it, 94)? as usize;
                        let rational = next(&mut it, 73)? != 0.0;
                        next(&mut it, 74)?;
                        let (nk, nc) = (next(&mut it, 95)? as usize, next(&mut it, 96)? as usize);
                        if nk > o.v.len() || nc > o.v.len() {
                            return None;
                        }
                        let knots = (0..nk).map(|_| next(&mut it, 40)).collect::<Option<Vec<_>>>()?;
                        let (mut ctrl, mut weights) = (vec![], vec![]);
                        for _ in 0..nc {
                            ctrl.push(vec2(next(&mut it, 10)?, next(&mut it, 20)?));
                            if rational {
                                weights.push(next(&mut it, 42)?);
                            }
                        }
                        let s = Spline { degree, knots, ctrl, weights };
                        if !s.is_valid() {
                            return None;
                        }
                        Curve::Spline(s)
                    }
                    _ => return None,
                };
                curves.push(c);
            }
            for c in &curves {
                match entity::curve_vertex(c) {
                    // A full circle needs two halves.
                    Some(_) if c.is_closed() => {
                        verts.extend([c.sub(0.0, 0.5), c.sub(0.5, 1.0)].iter().filter_map(entity::curve_vertex));
                    }
                    Some(v) => verts.push(v),
                    None => {
                        let mut p = c.flatten(c.length() * 2e-4);
                        p.pop();
                        verts.extend(p.into_iter().map(PVertex::from));
                    }
                }
            }
        }
        if verts.len() > 1 {
            loops.push(verts);
        }
    }
    let tail: Vec<&Pair> = it.collect();
    let after = |code: i32| tail.iter().find(|p| p.code == code).and_then(|p| num(&p.value));
    let fill = if o.i(70) == 1 {
        HatchFill::Solid
    } else {
        HatchFill::Pattern {
            name: plain(o.s(2).unwrap_or("ANSI31").trim()),
            angle: after(52).unwrap_or(0.0).to_radians(),
            scale: after(41).filter(|s| *s > 0.0).unwrap_or(1.0),
        }
    };
    (!loops.is_empty()).then_some(Hatch { loops, fill })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(plain("%%c50%%p0.1 45%%d 100%"), "φ50±0.1 45° 100%");
        assert_eq!(plain("\\U+5BF8\\U+6CD5x"), "寸法x");
        assert_eq!(plain("a\\U+D83D\\U+DE00b\\U+00E9\\U+0041"), "a😀béA");
        assert_eq!(mtext("{\\fMS Gothic|b0;\\H2.5x;一行目}\\P二\\{行\\S1#2;"), "一行目\n二{行1/2");
    }

    #[test]
    fn half_escapes_do_not_panic() {
        for s in ["%", "%%", "\\U+", "\\U+寸法のテスト", "\\U+D83D", "\\U+D83D\\U+0041", "\\U+D83D\\寸法のテスト", "\\", "^", "%%9"] {
            plain(s);
            mtext(s);
        }
    }
}
