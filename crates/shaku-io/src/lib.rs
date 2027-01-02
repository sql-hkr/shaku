//! Reading and writing drawings.
pub mod dwg;
pub mod dxf;
pub mod jww;
pub mod native;

use shaku_core::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Shaku,
    Jww,
    /// AutoCAD 2007 DXF, UTF-8.
    Dxf,
    /// R12 DXF, Shift_JIS. Understood by nearly everything, Jw_cad included.
    DxfR12,
}

impl Format {
    pub fn from_path(p: &Path) -> Option<Format> {
        match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "shaku" => Some(Format::Shaku),
            "jww" => Some(Format::Jww),
            "dxf" => Some(Format::Dxf),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// Not a supported file, or a damaged one.
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => e.fmt(f),
            Error::Format(s) => f.write_str(s),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// What could not be carried over. Never silent: callers show it to the user.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Object type → number skipped or simplified.
    pub skipped: BTreeMap<String, usize>,
    /// Factor applied to convert the file's unit to millimetres, if not 1.
    pub unit_scale: Option<f64>,
    /// Version of a JWW file, such as 420 for 4.20, if no real file of it was ever read here.
    pub untried: Option<u32>,
}

/// Skipped where the mark for the end of a file is missing. Most likely it was cut off, and an unknown part is gone.
pub const CUT_OFF: &str = "end of the file";

impl Report {
    pub fn skip(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }
    pub fn is_clean(&self) -> bool {
        self.skipped.is_empty()
    }
}

pub fn load(path: &Path) -> Result<(Document, Report), Error> {
    let data = std::fs::read(path)?;
    load_bytes(&data, Format::from_path(path))
}

/// The content decides; the hint only matters when it is ambiguous.
pub fn load_bytes(data: &[u8], hint: Option<Format>) -> Result<(Document, Report), Error> {
    let _p = prof::span("read");
    let head = &data[..data.len().min(256)];
    let text = String::from_utf8_lossy(head);
    let (mut doc, mut report) = if data.starts_with(b"JwwData.") {
        jww::read(data)?
    } else if data.starts_with(b"AutoCAD Binary DXF") {
        dxf::read(data)?
    } else if data.starts_with(b"AC10") {
        dwg::read(data)?
    } else if text.trim_start_matches('\u{feff}').trim_start().starts_with('{') {
        native::read(data)?
    } else if hint == Some(Format::Dxf) || text.contains("SECTION") {
        dxf::read(data)?
    } else {
        return Err(Error::Format("unknown file format".into()));
    };
    sanitize(&mut doc, &mut report);
    Ok((doc, report))
}

pub fn save_bytes(doc: &Document, format: Format) -> Result<Vec<u8>, Error> {
    let _p = prof::span("write");
    match format {
        Format::Shaku => native::write(doc),
        Format::Jww => Ok(jww::write(plainer(doc).as_ref().unwrap_or(doc)).0),
        Format::Dxf => Ok(dxf::write(doc)),
        Format::DxfR12 => Ok(dxf::write_r12(plainer(doc).as_ref().unwrap_or(doc))),
    }
}

fn is_mask(k: &Kind) -> bool {
    matches!(k, Kind::Hatch(h) if h.fill == HatchFill::Mask)
}

/// Without what the older formats do not know: lines without end stop a little outside the drawing.
/// `None`: there is nothing of that kind.
fn plainer(doc: &Document) -> Option<Document> {
    let odd = |e: &Entity| is_mask(&e.kind) || matches!(e.kind, Kind::Ray { .. });
    if !doc.everywhere().any(|x| odd(x.2)) && !doc.tables().blocks.values().any(|b| b.entities.iter().any(odd)) {
        return None;
    }
    let mut d = doc.snapshot();
    let b = d.extents_in(MODEL);
    let area = if b.is_empty() { BBox::new(vec2(-1e3, -1e3), vec2(1e3, 1e3)) } else { b.grow(b.size().len() * 0.1 + 1.0) };
    for space in d.all_spaces() {
        d.switch(space);
        let list: Vec<(Id, Kind)> = d.iter().filter(|x| odd(x.1)).map(|(i, e)| (i, e.kind.clone())).collect();
        for (i, k) in list {
            let line = k.curves().first().and_then(|c| area.clip(c.start(), c.end())).filter(|_| !is_mask(&k));
            match line {
                Some((a, b)) => d.set_kind(i, Kind::Line { a, b }),
                None => d.remove(i),
            }
        }
    }
    d.switch(doc.space());
    for b in d.tables_mut().blocks.values_mut().filter(|b| b.entities.iter().any(odd)) {
        Arc::make_mut(b).entities.retain(|e| !odd(e));
    }
    Some(d)
}

/// Lines without end that get ends, and masks that are left out.
pub fn lost_objects(doc: &Document, format: Format) -> (usize, usize) {
    if matches!(format, Format::Shaku | Format::Dxf) {
        return (0, 0);
    }
    let all = || doc.everywhere().map(|x| &x.2.kind).chain(doc.tables().blocks.values().flat_map(|b| b.entities.iter().map(|e| &e.kind)));
    (all().filter(|k| matches!(k, Kind::Ray { .. })).count(), all().filter(|k| is_mask(k)).count())
}

/// Write next to the target and rename, so that neither a crash nor a power cut leaves half a file.
pub fn write_file(path: &Path, data: &[u8]) -> Result<(), Error> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        // Before anything is in it: the old file may be for one person only.
        #[cfg(unix)]
        if let Ok(old) = std::fs::metadata(path) {
            f.set_permissions(old.permissions())?;
        }
        f.write_all(data)?;
        match f.sync_all() {
            // Some network drives cannot do this.
            Err(e) if matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => {}
            r => r?,
        }
        drop(f);
        std::fs::rename(&tmp, path)
    };
    let done = write();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(done?)
}

/// Characters in texts and names, each once, that older programs reading the format do not know:
/// for them JWW is written in the Unicode of Jw_cad 10.
pub fn new_characters(doc: &Document, format: Format) -> String {
    match format {
        Format::Jww => jww::write(doc).1,
        _ => String::new(),
    }
}

/// Pictures whose files the format cannot carry.
pub fn lost_pictures(doc: &Document, format: Format) -> usize {
    match format {
        Format::Dxf | Format::DxfR12 => doc.images().count(),
        _ => 0,
    }
}

/// Names the format does not allow, or has already for something else, and what is written for them.
pub fn changed_names(doc: &Document, format: Format) -> Vec<(String, String)> {
    match format {
        Format::Dxf | Format::DxfR12 => dxf::Names::of(doc, format == Format::DxfR12).changed,
        _ => vec![],
    }
}

/// Texts whose fonts are not written.
pub fn lost_fonts(doc: &Document, format: Format) -> usize {
    match format {
        Format::Dxf | Format::DxfR12 => doc.everywhere().filter(|x| matches!(&x.2.kind, Kind::Text(t) if t.font.is_some())).count(),
        _ => 0,
    }
}

/// Layouts the format has no place for.
pub fn lost_layouts(doc: &Document, format: Format) -> usize {
    match format {
        Format::Jww | Format::DxfR12 => doc.tables().layouts.len(),
        _ => 0,
    }
}

pub fn save(doc: &Document, path: &Path, format: Format) -> Result<(), Error> {
    write_file(path, &save_bytes(doc, format)?)
}

/// Repair whatever would break an invariant of the model.
fn sanitize(doc: &mut Document, report: &mut Report) {
    let at = doc.space();
    let mut taken: Vec<Layout> = vec![];
    if !doc.tables().layouts.is_empty() {
        for l in &mut doc.tables_mut().layouts {
            if l.name.trim().is_empty() {
                l.name = "Layout1".into();
            }
            l.name = layout::free_name(&l.name, &taken);
            for v in [&mut l.paper.0, &mut l.paper.1] {
                if !(v.is_finite() && *v >= 1.0) {
                    *v = 210.0;
                }
            }
            taken.push(l.clone());
        }
    }
    for space in doc.all_spaces() {
        doc.switch(space);
        repair(doc, report);
    }
    doc.switch(at);
}

fn repair(doc: &mut Document, report: &mut Report) {
    let on_sheet = doc.space() != MODEL;
    let t = doc.tables_mut();
    if t.layers.is_empty() {
        t.layers.insert(LayerId(0), Layer::new("0"));
    }
    let first = *t.layers.keys().next().expect("just added");
    if !t.layers.contains_key(&t.current_layer) {
        t.current_layer = first;
    }
    for lt in style::default_linetypes() {
        if t.linetype(&lt.name).is_none() {
            t.linetypes.push(lt);
        }
    }
    t.linetypes.retain(|l| l.pattern.iter().all(|x| x.is_finite()));
    let s = &mut t.settings;
    for v in [&mut s.scale, &mut s.ltscale, &mut s.text_height, &mut s.paper.0, &mut s.paper.1] {
        if !(v.is_finite() && *v > 0.0) {
            *v = 1.0;
        }
    }
    s.pens.retain(|_, w| (0.01..=20.0).contains(w));
    let known: HashSet<LayerId> = t.layers.keys().copied().collect();

    // Blocks that contain themselves would expand forever.
    let blocks: HashMap<Arc<str>, Vec<Arc<str>>> = t
        .blocks
        .iter()
        .map(|(n, b)| {
            let kids = b.entities.iter().filter_map(|e| if let Kind::Insert(i) = &e.kind { Some(i.block.clone()) } else { None });
            (n.clone(), kids.collect())
        })
        .collect();
    let cyclic: HashSet<Arc<str>> = blocks.keys().filter(|n| reaches(n, n, &blocks)).cloned().collect();
    let ok = |e: &Entity| e.kind.is_valid() && !matches!(&e.kind, Kind::Insert(i) if !blocks.contains_key(&i.block));
    for (name, b) in &mut t.blocks {
        let bad = |e: &Entity| !ok(e) || matches!(e.kind, Kind::Viewport(_)) || (cyclic.contains(name) && matches!(&e.kind, Kind::Insert(i) if cyclic.contains(&i.block)));
        if b.entities.iter().any(|e| bad(e) || !known.contains(&e.props.layer)) {
            let b = Arc::make_mut(b);
            b.entities.retain(|e| !bad(e));
            b.entities.iter_mut().filter(|e| !known.contains(&e.props.layer)).for_each(|e| e.props.layer = first);
        }
    }
    // Doors were once saved with arcs that turn clockwise.
    let turned: Vec<(Id, Entity)> = doc
        .iter()
        .filter_map(|(id, e)| match e.kind {
            Kind::Arc { c, r, start, sweep } if sweep < 0.0 => {
                let kind: Kind = Curve::Arc { c, r, start, sweep }.into();
                kind.is_valid().then(|| (id, Entity { kind, ..e.as_ref().clone() }))
            }
            _ => None,
        })
        .collect();
    turned.into_iter().for_each(|(id, e)| doc.replace(id, e));
    let fix: Vec<(Id, Option<Entity>)> = doc
        .iter()
        .filter_map(|(id, e)| {
            if !ok(e) || (!on_sheet && matches!(e.kind, Kind::Viewport(_))) {
                Some((id, None))
            } else if !known.contains(&e.props.layer) {
                let mut e = e.as_ref().clone();
                e.props.layer = first;
                Some((id, Some(e)))
            } else {
                None
            }
        })
        .collect();
    for (id, e) in fix {
        match e {
            Some(e) => doc.replace(id, e),
            None => {
                report.skip("invalid");
                doc.remove(id);
            }
        }
    }
}

fn reaches(from: &Arc<str>, to: &Arc<str>, g: &HashMap<Arc<str>, Vec<Arc<str>>>) -> bool {
    let mut seen = HashSet::new();
    let mut stack: Vec<&Arc<str>> = g.get(from).into_iter().flatten().collect();
    while let Some(n) = stack.pop() {
        if n == to {
            return true;
        }
        if seen.insert(n) {
            stack.extend(g.get(n).into_iter().flatten());
        }
    }
    false
}
