//! Drawings and exports by file name.
use crate::versions::Versions;
use shaku_core::picture::base_name;
use shaku_core::*;
use shaku_engine::cmd::{Clip, attach_block, drawing};
use shaku_engine::i18n::Msg;
use shaku_engine::{Request, Session, m};
use serde::{Deserialize, Serialize};
use shaku_io::{CUT_OFF, Error, Format, Report};
use shaku_render::{Look, Page, pdf, png, raster, svg};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Extensions of drawings that can be read, also written, and those that are output only.
pub const READABLE: [&str; 4] = ["shaku", "jww", "dxf", "dwg"];
pub const DRAWINGS: [&str; 3] = ["shaku", "jww", "dxf"];
pub const EXPORTS: [&str; 3] = ["pdf", "svg", "png"];

/// Longer side of exported pictures in pixels.
pub const PNG_SIZE: u32 = 3200;

pub fn open(path: &Path) -> Result<(Document, Report), Error> {
    open_of(path, path)
}

/// A copy of `of`, which has what belongs to it beside it.
pub fn open_of(path: &Path, of: &Path) -> Result<(Document, Report), Error> {
    let _p = prof::span("open");
    let (mut doc, report) = shaku_io::load(path)?;
    shaku_symbols::restore(&mut doc);
    let dir = of.parent().unwrap_or(Path::new("."));
    // Formats that only name their pictures have them in the same folder.
    let missing: Vec<String> = doc.images().filter(|i| doc.tables().pictures.get(&i.file).is_none()).map(|i| base_name(&i.file).to_string()).collect();
    for n in missing {
        if doc.tables().pictures.get(&n).is_none()
            && let Some(p) = std::fs::read(dir.join(&n)).ok().map(|d| Picture::new(&*n, d)).filter(|p| p.is_known())
        {
            doc.tables_mut().pictures.files.push(p);
        }
    }
    Ok((doc, report))
}

/// What is in a file but not in the drawing read from it, and would go if it was saved over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loss {
    path: PathBuf,
    what: BTreeMap<String, usize>,
}

impl Loss {
    pub fn of(path: &Path, r: &Report) -> Option<Loss> {
        // Pictures that cannot be shown are written again as they were.
        let what: BTreeMap<_, _> = r.skipped.iter().filter(|x| x.0 != "picture data").map(|(k, n)| (k.clone(), *n)).collect();
        (!what.is_empty()).then(|| Loss { path: path.into(), what })
    }
    /// What goes when `to` is written, if it is that file, under whatever name.
    pub fn by(&self, to: &Path) -> Option<String> {
        let same = to.canonicalize().is_ok_and(|a| self.path.canonicalize().is_ok_and(|b| a == b));
        same.then(|| listed(&self.what))
    }
}

/// Write a file. What was in a drawing before is kept; if that fails, the message says so.
pub fn write(path: &Path, data: &[u8], versions: Option<&Versions>) -> Result<Option<Msg>, Error> {
    let kept = versions.map_or(Ok(()), |v| v.keep(path, data));
    shaku_io::write_file(path, data)?;
    Ok(kept.err().map(|e| m!("The previous version of {} could not be kept: {}", path.display(), e)))
}

/// Blocks that follow another drawing get what is in it now. Names those that were not found;
/// they stay as they were. `drawing` is the file they are used in, and nothing outside of `root` is read.
pub fn refresh(doc: &mut Document, drawing: &Path, root: Option<&Path>) -> Vec<String> {
    let all: Vec<(Arc<str>, String)> = doc.tables().blocks.iter().filter_map(|(n, b)| Some((n.clone(), b.source.clone()?))).collect();
    let mut lost = vec![];
    for (name, source) in all {
        // Not `refresh` for these as well: two drawings may have each other attached.
        // What was kept is better than a file that is cut off.
        let file = places(&source, drawing).into_iter().filter(|p| p.is_file()).find(|p| root.is_none_or(|r| p.canonicalize().is_ok_and(|f| f.starts_with(r))));
        let Some((mut other, _)) = file.and_then(|p| shaku_io::load(&p).ok()).filter(|x| !x.1.skipped.contains_key(CUT_OFF)) else {
            lost.push(if elsewhere(&source, drawing) { m!("{} (on another server, not opened)", source).to_string() } else { source });
            continue;
        };
        shaku_symbols::restore(&mut other);
        attach_block(doc, &other, &name, source);
    }
    lost
}

/// When a file was written, to see whether somebody else has done it since.
pub fn stamp(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Where the source of a block may be: as written, or next to the drawing it is used in.
fn places(source: &str, drawing: &Path) -> Vec<PathBuf> {
    let beside = drawing.parent().map(|d| d.join(base_name(source)));
    (!elsewhere(source, drawing)).then(|| source.into()).into_iter().chain(beside).collect()
}

/// Does a path lead to another computer than `here`? Only looking whether such a file exists makes
/// Windows sign in there, so what a drawing says must not decide it.
pub fn elsewhere(path: &str, here: &Path) -> bool {
    let Some(there) = server(path) else { return false };
    let here = server(&here.to_string_lossy()).or_else(|| server(&std::path::absolute(here).ok()?.to_string_lossy()));
    there.is_empty() || here != Some(there)
}

/// The computer in a path of Windows, `\\server\share\…`. Empty if it is a device or anything else that is no drive.
fn server(path: &str) -> Option<String> {
    let p = path.replace('/', "\\").to_lowercase();
    let device = [r"\\?\", r"\\.\", r"\??\"].iter().find_map(|s| p.strip_prefix(s));
    let rest = match device {
        // Steps back could leave the drive, for the name of a server beside it.
        Some(d) if d.as_bytes().get(1) == Some(&b':') && !d.split('\\').any(|x| !x.is_empty() && x.trim_end_matches(['.', ' ']).is_empty()) => return None,
        Some(d) => d.strip_prefix(r"unc\").unwrap_or_default(),
        None => p.strip_prefix(r"\\")?,
    };
    Some(rest.split('\\').next().unwrap_or_default().to_string())
}

/// Do what commands have asked for that takes a file, each as a step of its own. `find` turns
/// what was typed into a path; only `agreed` is written over. Other requests are left.
pub fn fulfil(s: &mut Session, agreed: Option<&Path>, versions: Option<&Versions>, find: impl Fn(&str) -> Result<PathBuf, String>) -> Vec<Result<Msg, String>> {
    let (mine, rest) = std::mem::take(&mut s.requests).into_iter().partition(|r| matches!(r, Request::Write(..) | Request::Attach(..) | Request::Image(..)));
    s.requests = rest;
    let mine: Vec<Request> = mine;
    mine.into_iter().map(|r| match r {
        Request::Write(p, c) => write_part(s, &find(&p)?, &c, agreed, versions),
        Request::Attach(p, at, k) => attach(s, &find(&p)?, at, k),
        Request::Image(p, at, w) => place_picture(s, &find(&p)?, at, w),
        _ => Err(String::new()),
    }).collect()
}

fn write_part(s: &mut Session, p: &Path, c: &Clip, agreed: Option<&Path>, versions: Option<&Versions>) -> Result<Msg, String> {
    if p.exists() && agreed != Some(p) {
        return Err(m!("{} exists already", p.display()).to_string());
    }
    let bytes = encode(&drawing(c, s.doc.tables().settings.clone()), p, false, Look::PAPER).map_err(|e| e.to_string())?;
    if let Some(m) = write(p, &bytes, versions).map_err(|e| m!("Cannot save {}: {}", p.display(), e).to_string())? {
        s.error(m);
    }
    Ok(m!("Wrote {}", p.display()))
}

fn attach(s: &mut Session, p: &Path, at: Vec2, k: f64) -> Result<Msg, String> {
    let (other, r) = open(p).map_err(|e| m!("Cannot open {}: {}", p.display(), e).to_string())?;
    let name: Arc<str> = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default().into();
    let source = p.display().to_string();
    if s.doc.tables().blocks.get(&name).is_some_and(|b| b.source.as_ref() != Some(&source)) {
        return Err(m!("There is another block named {}", name).to_string());
    }
    let n = other.count_in(MODEL);
    s.edit("XATTACH", |d| {
        attach_block(d, &other, &name, source);
        d.add(Kind::Insert(Insert { sx: k, sy: k, ..Insert::new(name.clone(), at) }))
    });
    let more: Vec<String> = warnings(&r).iter().map(|m| m.to_string()).collect();
    if more.is_empty() {
        return Ok(m!("Attached {} ({} objects)", name, n));
    }
    Ok(m!("Attached {} ({} objects). {}", name, n, more.join(" / ")))
}

fn place_picture(s: &mut Session, p: &Path, at: Vec2, w: f64) -> Result<Msg, String> {
    let fail = |e: String| m!("Cannot open {}: {}", p.display(), e).to_string();
    let data = std::fs::read(p).map_err(|e| fail(e.to_string()))?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut new = Picture::new(&*name, data);
    let size = raster::decoded(&new.data).ok_or_else(|| fail(m!("not a PNG, JPEG or BMP picture").to_string()))?;
    let all = &s.doc.tables().pictures;
    let same = all.files.iter().find(|q| q.data == new.data).cloned();
    if same.is_none() {
        // The same name may stand for another picture.
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "png"));
        let mut names = (2..).map(|n| format!("{stem}-{n}.{ext}"));
        while all.get(&new.name).is_some() {
            new.name = names.next().unwrap_or_default();
        }
    }
    let file = same.as_ref().map_or(&new.name, |q| &q.name).clone();
    let h = w * size.height as f64 / size.width as f64;
    s.edit("IMAGEATTACH", |d| {
        if same.is_none() {
            d.tables_mut().pictures.files.push(new);
        }
        let label = 3.0 * d.settings().scale;
        d.add(Kind::Image(picture::Image { pos: at, width: w, height: h, rotation: 0.0, file, extra: String::new(), label, tilt: 0.0 }))
    });
    Ok(m!("Placed {} at {} × {}", name, crate::say::num(w), crate::say::num(h)))
}

/// The bytes of a drawing or export, going by the extension of `path`.
pub fn encode(doc: &Document, path: &Path, r12: bool, look: Look) -> Result<Vec<u8>, Error> {
    if let Some(f) = Format::from_path(path) {
        return shaku_io::save_bytes(doc, if r12 && f == Format::Dxf { Format::DxfR12 } else { f });
    }
    let _p = prof::span("export");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    let page = Page::of(doc);
    match ext.as_str() {
        "pdf" => Ok(pdf::all(doc, look)),
        "svg" => Ok(svg::write(doc, &page, look)),
        "png" => png::write(doc, &page, look, PNG_SIZE).ok_or_else(|| Error::Format("the picture could not be made".into())),
        _ => Err(Error::Format(format!("cannot write \".{ext}\" files; use {}", [DRAWINGS, EXPORTS].concat().join(", ")))),
    }
}

/// At most 20 characters of `s` with spaces between, so that a message stays readable.
fn spaced(s: &str) -> String {
    let mut v: Vec<String> = s.chars().take(20).map(String::from).collect();
    if s.chars().nth(20).is_some() {
        v.push("…".into());
    }
    v.join(" ")
}

/// What to know about a drawing just read, besides its unit.
pub fn warnings(r: &Report) -> Vec<Msg> {
    let version = |v: u32| m!("JWW files of version {} have not been tried. Compare the drawing with Jw_cad", format!("{}.{:02}", v / 100, v % 100));
    let skipped = (!r.is_clean()).then(|| m!("Not carried over: {}", listed(&r.skipped)));
    r.untried.map(version).into_iter().chain(skipped).collect()
}

fn listed(what: &BTreeMap<String, usize>) -> String {
    let one = |(k, n): (&String, &usize)| if k == CUT_OFF { reason(k) } else { format!("{} × {n}", reason(k)) };
    what.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Object types keep the name the file gives them, everything else is translated.
fn reason(key: &str) -> String {
    let m = match key {
        CUT_OFF => m!("the end of the file, which is missing (cut off?)"),
        "invalid" => m!("damaged objects"),
        "picture data" => m!("unreadable picture files (kept as they are)"),
        "font of a dimension" => m!("fonts of dimension texts"),
        "point marker shape" => m!("shapes of point markers"),
        "viewport" => m!("viewports with a view from the side or of an unknown part"),
        "viewport shape" => m!("viewports that are not rectangles (shown whole)"),
        "DWG objects of unexpected length" => m!("DWG objects that were not fully understood, please check them"),
        "invisible" => m!("invisible objects"),
        "mesh" => m!("meshes"),
        "external reference" => m!("external references"),
        "changing line width" => m!("polylines of changing width"),
        "line breaks in a text" => m!("automatic line breaks of texts"),
        k => match k.strip_prefix("hatch pattern: ") {
            Some(n) => m!("hatch pattern {} (drawn as ANSI31)", n),
            None => return k.into(),
        },
    };
    m.to_string()
}

/// What the format of `path` changes or leaves out; `true` marks real losses.
pub fn changes(doc: &Document, path: &Path, r12: bool) -> Vec<(bool, Msg)> {
    let mut out = vec![];
    let any = |f: fn(&Kind) -> bool| doc.everywhere().any(|(_, _, e)| f(&e.kind));
    let plain = any(|k| matches!(k, Kind::Dimension(_) | Kind::Hatch(_)));
    match Format::from_path(path) {
        Some(Format::Jww) => {
            if plain {
                out.push((false, m!("In JWW, dimensions and hatches become plain lines and texts. Keep a .shaku file to edit them later.")));
            }
            let frozen = doc.tables().layers.values().filter(|l| l.frozen).count();
            if frozen > 0 {
                out.push((false, m!("JWW has no frozen layers. {} layers are hidden in the file.", frozen)));
            }
            if !doc.used_pictures().is_empty() {
                out.push((false, m!("Written as JWW Ver. 7.00, since the drawing holds picture files. Older versions of Jw_cad cannot open it.")));
            }
            let c = shaku_io::new_characters(doc, Format::Jww);
            if !c.is_empty() {
                out.push((false, m!("Written the way Jw_cad 10 does, to keep these characters: {}. Older versions may not open it or not show them.", spaced(&c))));
            }
        }
        Some(Format::Dxf) => {
            if r12 && (plain || any(|k| matches!(k, Kind::Insert(i) if !i.attrs.is_empty()))) {
                out.push((false, m!("In DXF R12, dimensions, hatches and the texts of symbols become plain lines and texts. Keep a .shaku file to edit them later.")));
            }
            let n = shaku_io::lost_pictures(doc, Format::Dxf);
            if n > 0 {
                out.push((true, m!("DXF cannot hold the picture files. Only the frames of {} images were written.", n)));
            }
        }
        _ => {}
    }
    let format = Format::from_path(path).map(|f| if r12 && f == Format::Dxf { Format::DxfR12 } else { f });
    let (rays, masks) = format.map_or((0, 0), |f| shaku_io::lost_objects(doc, f));
    if rays > 0 {
        out.push((false, m!("The format has no lines without end. {} were written as long as the drawing.", rays)));
    }
    if masks > 0 {
        out.push((true, m!("The format has no wipeouts. {} were left out, and what they cover shows again.", masks)));
    }
    let n = format.map_or(0, |f| shaku_io::lost_fonts(doc, f));
    if n > 0 {
        out.push((false, m!("The font names of {} texts are not written to DXF.", n)));
    }
    if let (Some(f @ (Format::Dxf | Format::DxfR12)), Some(u)) = (format, unit_name(doc.settings().unit)) {
        out.push((false, if f == Format::Dxf { m!("Written in {}, the unit of this drawing.", u) } else { m!("Written in millimetres, not in {}: DXF R12 cannot say which unit it uses.", u) }));
    }
    if let Some((renamed, (a, b))) = format.map(|f| shaku_io::changed_names(doc, f)).and_then(|v| Some((v.len(), v.into_iter().next()?))) {
        out.push((false, m!("DXF does not allow {} of the names, or has them already. They were changed, such as {} to {}.", renamed, a, b)));
    }
    let n = format.map_or(0, |f| shaku_io::lost_layouts(doc, f));
    if n > 0 {
        out.push((true, m!("The format has no layouts. Only the model was written, not the {} layouts.", n)));
    }
    out
}

fn unit_name(number: u8) -> Option<Msg> {
    Some(match number {
        1 => m!("inches"),
        2 => m!("feet"),
        5 => m!("centimetres"),
        6 => m!("metres"),
        7 => m!("kilometres"),
        10 => m!("yards"),
        14 => m!("decimetres"),
        21 => m!("US survey feet"),
        _ => return None,
    })
}

pub fn parts_csv(doc: &Document) -> String {
    csv(&shaku_engine::cmd::part_rows(doc))
}

/// A table for a spreadsheet: UTF-8 with a mark, so that Excel reads Japanese.
pub fn csv(rows: &[Vec<String>]) -> String {
    let cell = |s: &String| {
        // A leading = + - @ would be run as a formula, unless it is just a number.
        let s = if s.starts_with(['=', '+', '-', '@']) && s.parse::<f64>().is_err() { format!("'{s}") } else { s.clone() };
        if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    let lines: Vec<String> = rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join(",")).collect();
    format!("\u{feff}{}\r\n", lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_does_not_lead_to_other_computers() {
        let local = Path::new("/home/a/plan.shaku");
        // Each way Windows knows to write one.
        for p in [r"\\evil\s\x.dxf", "//evil/s/x.dxf", r"/\evil\s\x.dxf", r"\\evil@80\s\x.dxf", r"\\?\UNC\evil\s\x.dxf", "//?/unc/evil/s/x.dxf", r"\\.\UNC\evil\s\x.dxf", r"\??\UNC\evil\s\x.dxf", r"\\?\GLOBALROOT\Device\Mup\evil\s\x.dxf", r"\\.\pipe\x.dxf", "//?/C:/../UNC/evil/s/x.dxf", r"\\\evil\s\x.dxf"] {
            assert!(elsewhere(p, local), "{p}");
            assert_eq!(places(p, local), [Path::new("/home/a/x.dxf")], "{p}");
            assert!(elsewhere(p, Path::new(r"\\office\plans\plan.shaku")), "{p}");
        }
        for p in ["part.dxf", "/home/b/part.dxf", r"C:\parts\part.dxf", r"..\part.dxf", r"\parts\part.dxf", r"\\?\C:\parts\part.dxf", r"\\.\C:\parts\part.dxf"] {
            assert!(!elsewhere(p, local), "{p}");
            assert_eq!(places(p, local).len(), 2, "{p}");
        }
        // The server the drawing itself was opened from has been asked already.
        for here in [r"\\Office\plans\plan.shaku", r"\\?\UNC\office\plans\plan.shaku"] {
            assert!(!elsewhere(r"\\OFFICE\parts\part.dxf", Path::new(here)));
        }
    }
}
