use super::archive::Reader;
use super::*;
use crate::{Error, Report};
use shaku_core::document::{JwLook, LayerGroup};
use shaku_core::*;
use std::collections::{BTreeMap, HashSet};
use std::f64::consts::TAU;
use std::sync::Arc;

type R<T> = Result<T, Error>;

struct Group {
    state: u32,
    scale: f64,
    protect: u32,
    /// (state, protect)
    layers: [(u32, u32); 16],
}

struct Base {
    style: u8,
    color: u16,
    width: u16,
    layer: usize,
    group: usize,
}

struct Ctx {
    version: u32,
    /// Pen widths are 1/100 mm instead of screen dots.
    fine_widths: bool,
    /// Screen colours of pens 100–356.
    sxf: Vec<u32>,
    groups: Vec<Group>,
    ids: Vec<Option<LayerId>>,
    report: Report,
    doc: Document,
    names: Vec<String>,
}

/// Windows COLORREF is 0x00BBGGRR.
fn colorref(c: u32) -> Rgb {
    Rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8)
}

/// Versions of which real files were read. The layout depends on the version, and the others come from the description alone.
const TRIED: [u32; 2] = [600, 700];

pub fn read(data: &[u8]) -> R<(Document, Report)> {
    let mut r = Reader::new(data);
    r.skip(8)?;
    let version = r.u32()?;
    if !(200..=2000).contains(&version) {
        return Err(Error::Format(format!("JWW: unsupported version {version}")));
    }
    let untried = Some(version).filter(|v| !TRIED.contains(v));
    match (read_as(version, r), untried) {
        (Ok((doc, report)), _) => Ok((doc, Report { untried, ..report })),
        (Err(e), Some(v)) => Err(Error::Format(format!("{e} (version {}.{:02}, which has not been tried)", v / 100, v % 100))),
        (e, None) => e,
    }
}

fn read_as(version: u32, mut r: Reader) -> R<(Document, Report)> {
    let _memo = r.string()?;
    let paper = r.u32()?;
    let write_group = r.u32()? as usize & 15;
    let mut groups = vec![];
    let mut write_layers = vec![];
    for _ in 0..16 {
        let state = r.u32()?;
        write_layers.push(r.u32()? as usize & 15);
        let scale = r.f64()?;
        let protect = r.u32()?;
        let mut layers = [(0, 0); 16];
        for l in &mut layers {
            *l = (r.u32()?, r.u32()?);
        }
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        groups.push(Group { state, scale, protect, layers });
    }
    r.skip(4 * (14 + 5 + 1))?;
    let max_width = r.u32()? as i32;
    r.skip(8 * 3 + 4 + 4 + 8 * 5)?;
    let mut names = vec![];
    for _ in 0..256 {
        names.push(r.string()?);
    }
    let mut group_names = vec![];
    for _ in 0..16 {
        group_names.push(r.string()?);
    }
    r.skip(8 * 2 + 4 + 8)?; // sun shadow
    if version >= 300 {
        r.skip(8 * 2)?; // sky factor
    }
    r.skip(4 + 8 * 6)?;
    if version >= 300 {
        r.skip(28 * 8 + 28 * 2)?;
    } else {
        r.skip(24 * 4)?;
    }
    r.skip(8 * 11)?; // parallel line distances
    r.skip(8 * 10)?; // pens on the screen
    let mut pens = [0; 10];
    let mut look = LOOK;
    for (p, radius) in pens.iter_mut().zip(&mut look.radii) {
        r.skip(4)?;
        *p = r.u32()?;
        *radius = Some(r.f64()?).filter(|v| v.is_finite()).unwrap_or(*radius);
    }
    let JwLook { lines, rough, long, discs, .. } = &mut look;
    for v in lines.as_flattened_mut().iter_mut().chain(rough.as_flattened_mut()).chain(long.as_flattened_mut()).chain(discs) {
        *v = r.u32()?;
    }
    r.skip(4 * 8)?; // drawing and printing switches
    let dpi = if version >= 600 && r.u32()? / 10 % 10 == 2 { 600.0 } else { 300.0 };
    if version < 600 {
        r.skip(4)?;
    }
    if version >= 223 {
        r.skip(4 * 5 + 8 * 5)?;
    }
    if version >= 225 {
        r.skip(8 * 4)?;
    }
    if version >= 230 {
        r.skip(4 * 2)?;
    }
    let mut sxf = vec![];
    if version >= 420 {
        for _ in 0..257 {
            sxf.push(r.u32()?);
            r.skip(4)?;
        }
        for _ in 0..257 {
            r.string()?;
            r.skip(4 * 2 + 8)?;
        }
        r.skip(16 * 33)?;
        for _ in 0..33 {
            r.string()?;
            r.skip(4 + 8 * 10)?;
        }
    }
    r.skip(28 * 10)?; // text types
    r.skip(8 * 3 + 4 * 2 + 8 * 2 + 4 + 8 * 6)?;

    let mut c = Ctx {
        version,
        fine_widths: max_width <= -101,
        sxf,
        ids: vec![None; 256],
        groups,
        report: Report::default(),
        doc: Document::new(),
        names,
    };
    let base_scale = c.groups[write_group].scale;
    {
        let t = c.doc.tables_mut();
        t.layers.clear();
        t.settings.scale = base_scale;
        if let Some(p) = PAPERS.iter().find(|p| p.0 == paper) {
            t.settings.paper = (p.1, p.2);
        }
        let unit = if c.fine_widths { 0.01 } else { 25.4 / dpi };
        for n in 1..=9 {
            let mm = (pens[n].clamp(1, 500) as f64 * unit * 1000.0).round() / 1000.0;
            if mm != 0.25 {
                t.settings.pens.insert(PEN_ACI[n], mm.min(5.0));
            }
        }
        t.settings.jw = Some(Arc::new(look));
        t.settings.dim.arrow = Arrow::Dot;
        t.settings.dim.comma = true;
        t.settings.dim.decimals = 0;
        t.settings.groups = (0..16)
            .map(|g| LayerGroup { name: group_names[g].trim().to_string(), scale: c.groups[g].scale })
            .collect();
    }
    // Named layers exist even when they are empty.
    for i in 0..256 {
        if !c.names[i].trim().is_empty() {
            c.layer(i / 16, i % 16);
        }
    }
    let list = c.list(&mut r, true, 0)?;
    let mut defs = c.blocks(&mut r)?;
    // Inserts give numbers, the names come after them.
    let names: BTreeMap<Arc<str>, Arc<str>> = defs.iter().map(|(n, (name, _))| (n.clone(), name.clone())).collect();
    let rename = |e: &mut Entity| {
        if let Kind::Insert(i) = &mut e.kind
            && let Some(n) = names.get(&i.block)
        {
            i.block = n.clone();
        }
    };
    defs.values_mut().for_each(|(_, b)| b.entities.iter_mut().for_each(rename));
    for mut e in list {
        rename(&mut e);
        c.doc.insert(e);
    }
    let current = c.layer(write_group, write_layers[write_group]);
    let t = c.doc.tables_mut();
    t.current_layer = current;
    t.blocks = defs.into_values().map(|(n, b)| (n, Arc::new(b))).collect();
    if version >= 700 && c.doc.images().next().is_some() {
        let rest = r.rest();
        let p = pictures(rest).unwrap_or_else(|| {
            c.report.skip("picture data");
            Pictures { rest: Some(Arc::new(Blob(rest.to_vec()))), ..Pictures::default() }
        });
        c.doc.tables_mut().pictures = p;
    }
    Ok((c.doc, c.report))
}

/// Picture files at the end. The format does not say how wide their sizes are,
/// so the reading that uses up the file exactly is the right one.
fn pictures(rest: &[u8]) -> Option<Pictures> {
    [false, true].into_iter().find_map(|wide| {
        let mut r = Reader::new(rest);
        let mut files = vec![];
        for _ in 0..r.u32().ok()? {
            let name = r.string().ok()?;
            let n = r.u32().ok()?;
            if wide && r.u32().ok()? != 0 {
                return None;
            }
            files.push(Picture::new(name, r.take(n as usize).ok()?.to_vec()));
        }
        r.rest().is_empty().then_some(Pictures { files, wide, rest: None })
    })
}

/// Jw_cad 10 keeps settings of its own, such as `Printer_PaperSize = 0`, as texts far below the sheet.
/// It puts them in again whenever it saves, so they are not part of the drawing.
fn setting(b: &Base, pos: Vec2, s: &str) -> bool {
    let word = |n: &str| n.contains('_') && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
    (b.style, b.color) == (AUXILIARY, 9)
        && pos.near(vec2(0.0, -1000.0), 1e-6)
        && s.split_once(" = ").is_some_and(|(n, v)| word(n) && v.trim().parse::<f64>().is_ok())
}

/// `^@BM<file>,width,height,…` of a text record.
fn image(t: &Text, k: f64) -> Option<Image> {
    let s = t.content.strip_prefix("^@BM").or(t.content.strip_prefix("\0BM"))?;
    let commas: Vec<usize> = s.match_indices(',').map(|c| c.0).collect();
    // A file name may hold commas too: the numbers are what comes last.
    let at = commas.into_iter().find(|i| {
        let f: Vec<&str> = s[i + 1..].trim_end_matches(',').split(',').collect();
        f.len() >= 2 && f.iter().all(|x| x.trim().parse::<f64>().is_ok())
    })?;
    let mut f = s[at + 1..].splitn(3, ',');
    let mut size = || Some(f.next()?.trim().parse::<f64>().ok()? * k).filter(|v| v.is_finite() && *v > 0.0);
    let (width, height) = (size()?, size()?);
    let extra = f.next().unwrap_or("").to_string();
    let turn = extra.split(',').nth(3).and_then(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
    let rotation = turn.map_or(t.rotation, f64::to_radians);
    let label = if t.height > 0.0 { t.height } else { 2.5 * k };
    Some(Image { pos: t.pos, width, height, rotation, file: s[..at].into(), extra, label, tilt: t.rotation - rotation })
}

fn block_name(n: u32) -> Arc<str> {
    format!("JWW{n}").into()
}

impl Ctx {
    fn layer(&mut self, g: usize, l: usize) -> LayerId {
        let i = g * 16 + l;
        if let Some(id) = self.ids[i] {
            return id;
        }
        let grp = &self.groups[g];
        let (state, protect) = grp.layers[l];
        let name = self.names[i].trim();
        let slot = format!("{}-{}", HEX[g] as char, HEX[l] as char);
        let mut layer = Layer::new(if name.is_empty() { slot } else { format!("{slot} {name}") });
        layer.visible = state != 0 && grp.state != 0;
        layer.locked = state == 1 || grp.state == 1 || protect != 0 || grp.protect != 0;
        // Slot number + 1 keeps the ids in Jw_cad order; 0 means "inherit" in blocks.
        let id = LayerId(i as u32 + 1);
        self.doc.tables_mut().layers.insert(id, layer);
        self.ids[i] = Some(id);
        id
    }

    fn base(&self, r: &mut Reader) -> R<Base> {
        r.skip(4)?;
        let style = r.u8()?;
        let color = r.u16()?;
        let width = if self.version >= 351 { r.u16()? } else { 0 };
        let layer = r.u16()? as usize & 15;
        let group = r.u16()? as usize & 15;
        r.skip(2)?;
        Ok(Base { style, color, width, layer, group })
    }

    fn color(&self, n: u16) -> Color {
        match n {
            0 => Color::Aci(7),
            1..=9 => Color::Aci(PEN_ACI[n as usize]),
            100..=356 => match self.sxf.get(n as usize - 100).map(|c| colorref(*c)) {
                Some(Rgb(0, 0, 0)) | None => Color::Aci(7),
                Some(c) => Color::True(c),
            },
            _ => Color::Aci(7),
        }
    }

    fn props(&mut self, b: &Base) -> Props {
        let name = STYLES.iter().find(|s| s.0 == b.style).map_or("Continuous", |s| s.1);
        let rel = self.groups[b.group].scale / self.doc.settings().scale;
        Props {
            group: None,
            layer: self.layer(b.group, b.layer),
            color: self.color(b.color),
            linetype: LinetypeRef::Named(name.into()),
            ltscale: rel * if b.style >= 16 { 2.0 } else { 1.0 },
            weight: (self.fine_widths && b.width > 0).then_some(b.width.min(500)),
        }
    }

    fn point(r: &mut Reader, k: f64) -> R<Vec2> {
        Ok(vec2(r.f64()? * k, r.f64()? * k))
    }

    fn line(&self, r: &mut Reader, k: impl Fn(&Base) -> f64) -> R<(Base, Vec2, Vec2)> {
        let b = self.base(r)?;
        let k = k(&b);
        Ok((b, Self::point(r, k)?, Self::point(r, k)?))
    }

    /// Point entity: position, temporary flag and marker code.
    fn dot(&self, r: &mut Reader, k: impl Fn(&Base) -> f64) -> R<(Base, Vec2, bool, u32)> {
        let b = self.base(r)?;
        let k = k(&b);
        let p = Self::point(r, k)?;
        let temporary = r.u32()? != 0;
        let mut code = 0;
        if b.style == 100 {
            code = r.u32()?;
            r.skip(16)?;
        }
        Ok((b, p, temporary, code))
    }

    fn text(&self, r: &mut Reader, k: impl Fn(&Base) -> f64) -> R<(Base, Text)> {
        let b = self.base(r)?;
        let k = k(&b);
        let pos = Self::point(r, k)?;
        r.skip(16)?;
        let kind = r.u32()?;
        let (w, h, gap) = (r.f64()?, r.f64()?, r.f64()?);
        let angle = r.f64()?;
        let font = r.string()?;
        // Ver. 10 gives mirrored texts negative sizes. They are shown unmirrored.
        let (w, h) = (w.abs(), h.abs());
        let mut t = Text::new(pos, h * k, r.string()?);
        t.cell = true;
        // Widths of 0.01 and less mean "let the font decide".
        t.width = if w > 0.01 { w / h } else { 1.0 };
        t.spacing = gap / h;
        t.rotation = angle.to_radians();
        t.font = super::font(&font, kind);
        Ok((b, t))
    }

    /// `real`: multiply by the scale of the layer group. Block contents stay in
    /// paper units, their inserts carry the scale.
    fn list(&mut self, r: &mut Reader, real: bool, depth: u32) -> R<Vec<Entity>> {
        let scales: Vec<f64> = self.groups.iter().map(|g| if real { g.scale } else { 1.0 }).collect();
        let k = |b: &Base| scales[b.group];
        let mut out = vec![];
        for _ in 0..r.count()? {
            let class = r.object()?;
            let mut push = |s: &mut Self, b: &Base, kind: Kind| {
                let mut props = s.props(b);
                if !real {
                    // Seen through an insert scaled by the group.
                    props.ltscale = 1.0;
                }
                out.push(Entity { props, kind });
            };
            match class.as_str() {
                "CDataSen" => {
                    let (b, p, q) = self.line(r, k)?;
                    push(self, &b, Kind::Line { a: p, b: q });
                }
                "CDataEnko" => {
                    let b = self.base(r)?;
                    let c = Self::point(r, k(&b))?;
                    let radius = r.f64()? * k(&b);
                    let (start, sweep, tilt, flat) = (r.f64()?, r.f64()?, r.f64()?, r.f64()?);
                    let full = r.u32()? != 0;
                    let sweep = if full { TAU } else { sweep };
                    let curve = if (flat - 1.0).abs() < 1e-9 {
                        Curve::Arc { c, r: radius, start: start + tilt, sweep }
                    } else {
                        let u = Vec2::polar(tilt, radius);
                        Curve::Ellipse { c, u, v: u.perp() * flat, start, sweep }
                    };
                    push(self, &b, curve.into());
                }
                "CDataTen" => {
                    let (b, p, temporary, code) = self.dot(r, k)?;
                    if code != 0 {
                        self.report.skip("point marker shape");
                    }
                    push(self, &Base { style: if temporary { AUXILIARY } else { 1 }, ..b }, Kind::Point { p });
                }
                "CDataMoji" => {
                    let (b, t) = self.text(r, k)?;
                    // Pictures are texts that start with "^@BM".
                    if let Some(i) = image(&t, k(&b)) {
                        push(self, &Base { style: 1, width: 0, ..b }, Kind::Image(i));
                    } else if !t.content.trim().is_empty() && !(real && setting(&b, t.pos / k(&b), &t.content)) {
                        push(self, &Base { style: 1, width: 0, ..b }, Kind::Text(t));
                    }
                }
                "CDataSunpou" => {
                    let (b, d) = self.dimension(r, k)?;
                    push(self, &Base { style: 1, ..b }, d);
                }
                "CDataSolid" => {
                    let b = self.base(r)?;
                    let mut v = [0.0; 8];
                    for x in &mut v {
                        *x = r.f64()?;
                    }
                    let rgb = if b.color == 10 { Some(colorref(r.u32()?)) } else { None };
                    match solid(b.style, &v, k(&b)) {
                        Some(kind) => {
                            push(self, &Base { style: 1, ..b }, kind);
                            if let (Some(c), Some(e)) = (rgb, out.last_mut()) {
                                e.props.color = Color::True(c);
                            }
                        }
                        None => self.report.skip("solid"),
                    }
                }
                "CDataBlock" => {
                    let b = self.base(r)?;
                    let k = k(&b);
                    let pos = Self::point(r, k)?;
                    let (sx, sy, rotation) = (r.f64()? * k, r.f64()? * k, r.f64()?);
                    let n = r.u32()?;
                    push(self, &Base { style: 1, ..b }, Kind::Insert(Insert { sx, sy, rotation, ..Insert::new(block_name(n), pos) }));
                }
                c => return Err(Error::Format(format!("JWW: unknown object {c} at depth {depth}"))),
            }
        }
        Ok(out)
    }

    fn dimension(&mut self, r: &mut Reader, k: impl Fn(&Base) -> f64 + Copy) -> R<(Base, Kind)> {
        let b = self.base(r)?;
        let (lb, p, q) = self.line(r, k)?;
        let (_, t) = self.text(r, k)?;
        if t.font.is_some() {
            self.report.skip("font of a dimension");
        }
        let (mut from, mut to, mut arrow) = (p, q, Arrow::Dot);
        if self.version >= 420 {
            let mode = r.u16()?;
            self.line(r, k)?;
            self.line(r, k)?;
            let (_, _, _, code) = self.dot(r, k)?;
            self.dot(r, k)?;
            let (_, a, ..) = self.dot(r, k)?;
            let (_, c, ..) = self.dot(r, k)?;
            // Reference points are only filled in by the SXF mode.
            if mode != 0 && a.dist(c) > 1e-6 {
                (from, to) = (a, c);
            }
            if code != 0 {
                arrow = Arrow::Filled;
            }
        }
        let scale = k(&b);
        let style = DimStyle {
            scale,
            text_height: t.height / entity::EM_PER_CAP / scale,
            arrow,
            decimals: 3,
            comma: t.content.contains(','),
            ..DimStyle::default()
        };
        let mut d = Dimension::new(DimKind::Linear { a: from, b: to, at: p, angle: (q - p).angle() }, style);
        // Keep the text as written when it is not simply the measured length.
        if d.label() != t.content.trim() {
            d.text = Some(t.content);
        }
        Ok((Base { color: lb.color, ..b }, Kind::Dimension(Box::new(d))))
    }

    /// By number: the name, unique in the drawing, and the contents.
    #[allow(clippy::type_complexity)]
    fn blocks(&mut self, r: &mut Reader) -> R<BTreeMap<Arc<str>, (Arc<str>, Block)>> {
        let mut out = BTreeMap::new();
        let mut taken = HashSet::new();
        for _ in 0..r.count()? {
            let class = r.object()?;
            if class != "CDataList" {
                return Err(Error::Format(format!("JWW: expected a block definition, found {class}")));
            }
            self.base(r)?;
            let n = r.u32()?;
            r.skip(4 + 4)?; // referenced flag, creation time
            let name = r.string()?;
            // Ver. 4.10 and later mark SXF groups behind the name.
            let (name, mark) = name.split_once(SXF_MARK).unwrap_or((&name, ""));
            let name = if name.trim().is_empty() { block_name(n) } else { name.trim().into() };
            let mut unique = name.clone();
            for i in 2.. {
                if taken.insert(unique.to_uppercase()) {
                    break;
                }
                unique = format!("{name}_{i}").into();
            }
            let entities = self.list(r, false, 1)?;
            out.insert(block_name(n), (unique, Block { entities, sxf: mark.chars().next(), ..Block::default() }));
        }
        Ok(out)
    }
}

/// Filled shapes. The corner points are stored in drawing order.
fn solid(style: u8, v: &[f64; 8], k: f64) -> Option<Kind> {
    let p = |i: usize| vec2(v[i], v[i + 1]) * k;
    let fill = |loops| Some(Kind::Hatch(Hatch { loops, fill: HatchFill::Solid }));
    if style < 101 {
        let mut pts: Vec<PVertex> = vec![];
        for q in [p(0), p(2), p(4), p(6)] {
            if pts.last().is_none_or(|l| !l.p.near(q, 1e-9)) {
                pts.push(q.into());
            }
        }
        return if pts.len() > 2 { fill(vec![pts]) } else { None };
    }
    let (c, radius, flat, tilt, start, sweep, form) = (p(0), v[2] * k, v[3], v[4], v[5], v[6], v[7]);
    let u = Vec2::polar(tilt, radius);
    let arc = |scale: f64, start: f64, sweep: f64| Curve::Ellipse {
        c,
        u: u * scale,
        v: u.perp() * (flat * scale),
        start,
        sweep,
    };
    let outline = |c: Curve| -> Vec<PVertex> { c.flatten(radius.abs() * 1e-3).into_iter().map(PVertex::from).collect() };
    let full = |scale: f64| {
        let mut o = outline(arc(scale, 0.0, TAU));
        o.pop();
        o
    };
    match style {
        101 => match form as i32 {
            100 => fill(vec![full(1.0)]),
            5 => fill(vec![outline(arc(1.0, start, sweep))]),
            0 => {
                let mut o = outline(arc(1.0, start, sweep));
                o.push(c.into());
                fill(vec![o])
            }
            -1 => {
                // Between the arc and the tangents at its ends.
                let a = arc(1.0, start, sweep);
                let (p, q, t) = (a.start(), a.end(), a.deriv(0.0));
                let e = a.deriv(1.0);
                let den = t.cross(e);
                if den.abs() < 1e-12 {
                    return None;
                }
                let mut o = outline(a);
                o.push((p + t * ((q - p).cross(e) / den)).into());
                fill(vec![o])
            }
            _ => None,
        },
        105 | 106 => {
            let inner = form * k / radius;
            if !(0.0..1.0).contains(&inner) {
                return None;
            }
            if sweep.abs() >= TAU - 1e-9 {
                return fill(vec![full(1.0), full(inner)]);
            }
            let mut o = outline(arc(1.0, start, sweep));
            o.extend(outline(arc(inner, start, sweep).reversed()));
            fill(vec![o])
        }
        // Painted circumference: the same as a line.
        111 => Some(arc(1.0, start, if form == 100.0 { TAU } else { sweep }).into()),
        _ => None,
    }
}
