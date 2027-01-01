//! What differs between the drawing and another file, in words: for the list in the window, for AI and as a table.
use crate::files;
use shaku_core::compare::{Change, What, by_number, compare};
use shaku_core::near::together;
use shaku_core::*;
use shaku_engine::check::{at, num, quoted};
use shaku_engine::filter::{KINDS, kind_of};
use shaku_engine::i18n::{Msg, tr};
use shaku_engine::{Request, Session, input, m};
use shaku_io::Format;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The file counts as the older one: what only it has was removed.
pub struct Compared {
    /// What the file is called.
    pub name: String,
    /// The file, as it was read.
    other: Document,
    /// One of the two is a DXF file.
    dxf: bool,
    /// The two drawings compared, which the numbers in `changes` belong to.
    pub old: Document,
    pub new: Document,
    pub changes: Vec<Change>,
}

/// Changes that lie close together.
pub struct Spot {
    pub text: String,
    pub space: Space,
    /// Of a layout that only the older file has.
    pub gone: bool,
    pub at: BBox,
    /// Which of the changes.
    pub of: Vec<usize>,
}

/// Groups that AI is told of. The rest it can ask for in a smaller part of the drawing.
const TOLD: usize = 40;

/// What COMPARE has asked for, where no window shows it. `find` turns what was typed into a path.
/// `mine` is the file of the drawing itself.
pub fn asked(s: &mut Session, mine: Option<&Path>, find: impl Fn(&str) -> Result<PathBuf, String>) -> Vec<Result<String, String>> {
    let (now, rest): (Vec<Request>, _) = std::mem::take(&mut s.requests).into_iter().partition(|r| matches!(r, Request::Compare(_)));
    s.requests = rest;
    now.iter().filter_map(|r| if let Request::Compare(p) = r { Some(p) } else { None }).map(|p| Ok(Compared::open(&s.doc, mine, &find(p)?)?.text())).collect()
}

impl Compared {
    pub fn new(doc: &Document, other: Document, name: String, dxf: bool) -> Compared {
        let (old, new) = alike(&other, doc, dxf);
        Compared { changes: compare(&old, &new), other, dxf, old, new, name }
    }

    /// Two states of one drawing.
    pub fn states(old: Document, new: Document) -> Compared {
        Compared { changes: by_number(&old, &new), other: Document::new(), dxf: false, old, new, name: String::new() }
    }

    pub fn open(doc: &Document, mine: Option<&Path>, p: &Path) -> Result<Compared, String> {
        Compared::open_of(doc, mine, p, p)
    }
    /// With a copy of `of`, which has what belongs to it beside it.
    pub fn open_of(doc: &Document, mine: Option<&Path>, p: &Path, of: &Path) -> Result<Compared, String> {
        let (mut other, _) = files::open_of(p, of).map_err(|e| m!("Cannot open {}: {}", p.display(), e).to_string())?;
        files::refresh(&mut other, |s| files::source(s, Some(of)));
        let dxf = |p: &Path| Format::from_path(p) == Some(Format::Dxf);
        Ok(Compared::new(doc, other, of.file_name().unwrap_or_default().to_string_lossy().into_owned(), dxf(p) != mine.is_some_and(dxf)))
    }

    pub fn again(&mut self, doc: &Document) {
        (self.old, self.new) = alike(&self.other, doc, self.dxf);
        self.changes = compare(&self.old, &self.new);
    }

    /// How much of what there is.
    pub fn summary(&self) -> Msg {
        if self.changes.is_empty() {
            return m!("The drawing is the same as {}", self.name);
        }
        let n = |w: What| self.changes.iter().filter(|c| c.what == w).count();
        m!("Compared with {} as the older one: {} added, {} removed, {} moved, {} changed", self.name, n(What::Added), n(What::Removed), n(What::Moved), n(What::Changed))
    }

    fn objects(&self, c: &Change) -> (Option<&Entity>, Option<&Entity>) {
        (c.old.and_then(|i| self.old.lookup(i)).map(|x| &**x.1), c.new.and_then(|i| self.new.lookup(i)).map(|x| &**x.1))
    }

    fn sheet(&self, c: (Space, bool)) -> &str {
        let d = if c.1 { &self.old } else { &self.new };
        d.tables().layout(c.0).map_or("", |l| &l.name)
    }

    /// From the top left of each sheet to the bottom right, as one reads.
    pub fn spots(&self) -> Vec<Spot> {
        let mut by: BTreeMap<(bool, Space), Vec<(BBox, usize)>> = BTreeMap::new();
        for (n, c) in self.changes.iter().enumerate() {
            by.entry((c.gone, c.space)).or_default().push((c.at, n));
        }
        let mut out = vec![];
        for ((gone, space), v) in by {
            // 5 mm on paper.
            let k = if space == MODEL { self.new.settings().scale } else { 1.0 };
            let mut all = together(&v, 5.0 * k);
            all.sort_by(|a, b| b.0.max.y.total_cmp(&a.0.max.y).then(a.0.min.x.total_cmp(&b.0.min.x)));
            for (at, which) in all {
                let of: Vec<&Change> = which.iter().map(|n| &self.changes[*n]).collect();
                let sheet = self.sheet((space, gone));
                let text = self.describe(&of);
                let text = if sheet.is_empty() { text } else { format!("{sheet}: {text}") };
                out.push(Spot { text, space, gone, at, of: which });
            }
        }
        out
    }

    /// `Added: Line 4, Text 1; Changed: Text ("50A" → "65A")`
    fn describe(&self, of: &[&Change]) -> String {
        let mut parts = vec![];
        for w in [What::Changed, What::Moved, What::Added, What::Removed] {
            let mut n: BTreeMap<usize, Vec<&Change>> = BTreeMap::new();
            for c in of.iter().filter(|c| c.what == w) {
                let (old, new) = self.objects(c);
                let Some(e) = new.or(old) else { continue };
                n.entry(kind_of(&e.kind)).or_default().push(c);
            }
            if n.is_empty() {
                continue;
            }
            let list: Vec<String> = n.iter().map(|(k, v)| {
                let name = tr(KINDS[*k].1);
                match v[..] {
                    [c] => match self.detail(c) {
                        d if d.is_empty() => name.into(),
                        d => format!("{name} ({d})"),
                    },
                    _ => format!("{name} {}", v.len()),
                }
            }).collect();
            parts.push(format!("{}: {}", word(w), list.join(", ")));
        }
        parts.join("; ")
    }

    /// What is different, as far as a few words can say it.
    fn detail(&self, c: &Change) -> String {
        let (old, new) = self.objects(c);
        let (Some(a), Some(b)) = (old, new) else {
            // A text says best what was added or removed.
            return new.or(old).and_then(|e| said(&e.kind)).unwrap_or_default();
        };
        if c.what == What::Moved {
            let by = |f: fn(&BBox) -> Vec2| f(&self.new.bbox_of(&b.kind)) - f(&self.old.bbox_of(&a.kind));
            return at(by(|b| b.min));
        }
        let mut out = vec![];
        let mut told = |name: &str, x: String, y: String| {
            if x != y {
                out.push(format!("{name}{}{x} → {y}", if name.is_empty() { "" } else { " " }));
            }
        };
        told("", said(&a.kind).unwrap_or_default(), said(&b.kind).unwrap_or_default());
        told(tr("Layer"), self.old.tables().layer(a.props.layer).name.clone(), self.new.tables().layer(b.props.layer).name.clone());
        told(tr("Color"), input::color_name(a.props.color), input::color_name(b.props.color));
        match (&a.kind, &b.kind) {
            (Kind::Line { a, b }, Kind::Line { a: p, b: q }) => told(tr("Length"), num(a.dist(*b)), num(p.dist(*q))),
            (Kind::Circle { r, .. }, Kind::Circle { r: s, .. }) | (Kind::Arc { r, .. }, Kind::Arc { r: s, .. }) => told(tr("Radius"), num(*r), num(*s)),
            _ => {}
        }
        out.join(", ")
    }

    /// Short, in the order of reading.
    pub fn text(&self) -> String {
        let v = self.spots();
        let mut out = vec![self.summary().to_string()];
        out.extend(v.iter().take(TOLD).map(|s| format!("- {} {}", at(s.at.center()), s.text)));
        if v.len() > TOLD {
            out.push(m!("- … {} more", v.len() - TOLD).to_string());
        }
        out.join("\n")
    }

    /// A line for each object.
    pub fn csv(&self) -> String {
        let mut rows = vec![[m!("No."), m!("Difference"), m!("Type"), m!("Layer"), m!("Layout"), m!("X"), m!("Y"), m!("Details")].map(|m| m.to_string()).to_vec()];
        for c in &self.changes {
            let (old, new) = self.objects(c);
            let Some(e) = new.or(old) else { continue };
            let layer = &if new.is_some() { &self.new } else { &self.old }.tables().layer(e.props.layer).name;
            let p = c.at.center();
            rows.push(vec![rows.len().to_string(), word(c.what), tr(KINDS[kind_of(&e.kind)].1).into(), layer.clone(), self.sheet((c.space, c.gone)).into(), num(p.x), num(p.y), self.detail(c)]);
        }
        files::csv(&rows)
    }
}

/// Formats have their own ways to say many things. If only one of the two comes from a DXF or JWW file, both
/// are taken as they would be in such a file. Jw_cad has its origin in the middle of the sheet as well, so
/// the drawing is put back where it was.
fn alike(old: &Document, new: &Document, dxf: bool) -> (Document, Document) {
    let theirs = |d: &Document| !d.settings().groups.is_empty();
    if theirs(old) != theirs(new)
        && let (Some(mut a), Some(mut b)) = (within(old, Format::Jww), within(new, Format::Jww))
    {
        let by = new.settings().sheet().min - b.settings().sheet().min;
        shift(&mut a, by);
        shift(&mut b, by);
        return (a, b);
    }
    if dxf && let (Some(a), Some(b)) = (within(old, Format::Dxf), within(new, Format::Dxf)) {
        return (a, b);
    }
    (old.snapshot(), new.snapshot())
}

/// As it would be after being saved in this format and opened again.
fn within(d: &Document, f: Format) -> Option<Document> {
    let (mut d, _) = shaku_io::load_bytes(&shaku_io::save_bytes(d, f).ok()?, Some(f)).ok()?;
    shaku_symbols::restore(&mut d);
    Some(d)
}

fn shift(d: &mut Document, by: Vec2) {
    if by == Vec2::ZERO {
        return;
    }
    d.switch(MODEL);
    for i in d.ids().collect::<Vec<_>>() {
        if let Some(e) = d.get(i).cloned() {
            d.set_kind(i, e.kind.transform(&Transform::translate(by)));
        }
    }
}

fn word(w: What) -> String {
    match w {
        What::Added => m!("Added"),
        What::Removed => m!("Removed"),
        What::Moved => m!("Moved"),
        What::Changed => m!("Changed"),
    }
    .to_string()
}

/// What an object says to people who read the drawing.
fn said(k: &Kind) -> Option<String> {
    match k {
        Kind::Text(t) => Some(quoted(&t.content)),
        Kind::Dimension(d) => Some(quoted(&d.label())),
        Kind::Insert(i) => {
            let v: Vec<&str> = std::iter::once(&*i.block).chain(i.attrs.iter().map(|a| a.1.as_str())).filter(|v| !v.is_empty()).collect();
            Some(v.join(" "))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = "\
LAYER M WALL
RECTANG 0,0 9000,6000
LINE 3000,0 3000,6000
LINE 6000,0 6000,6000
LINE 0,3000 9000,3000
LAYER M FURNITURE
CIRCLE 1500,1500 300
CIRCLE 4500,1500 300
CIRCLE 7500,1500 300
CIRCLE 1500,4500 400
TEXT 500,2500 125 0 会議室
TEXT 3500,2500 125 0 倉庫
TEXT 6500,2500 125 0 機械室
DIMLINEAR 0,0 3000,0 1500,-800
";

    /// As it is after going through a JWW file.
    fn jww(s: &Session) -> Document {
        shaku_io::load_bytes(&shaku_io::save_bytes(&s.doc, Format::Jww).unwrap(), Some(Format::Jww)).unwrap().0
    }
    fn plan() -> Session {
        let mut s = Session::default();
        s.script(PLAN).unwrap();
        s
    }

    #[test]
    fn ten_differences_between_two_jww_files() {
        let (a, mut b) = (plan(), plan());
        let id = |s: &Session, f: &dyn Fn(&Kind) -> bool| s.doc.iter().find(|e| f(&e.1.kind)).unwrap().0;
        let circle = |x: f64, y: f64| move |k: &Kind| matches!(k, Kind::Circle { c, .. } if c.near(vec2(x, y), 1e-6));
        let text = |t: &'static str| move |k: &Kind| matches!(k, Kind::Text(x) if x.content == t);
        let line = |x: f64| move |k: &Kind| matches!(k, Kind::Line { a, b } if a.x == x && b.x == x);
        type Edit<'a> = (&'a dyn Fn(&Kind) -> bool, &'a dyn Fn(&mut Entity));
        let edits: [Edit; 7] = [
            (&circle(1500.0, 1500.0), &|e| e.kind = Kind::Circle { c: vec2(1500.0, 1500.0), r: 350.0 }),
            (&circle(4500.0, 1500.0), &|e| e.kind = Kind::Circle { c: vec2(4600.0, 1700.0), r: 300.0 }),
            (&circle(7500.0, 1500.0), &|e| e.props.color = Color::Aci(1)),
            (&text("会議室"), &|e| if let Kind::Text(t) = &mut e.kind { t.content = "応接室".into() }),
            (&text("倉庫"), &|e| if let Kind::Text(t) = &mut e.kind { t.pos = vec2(3500.0, 2000.0) }),
            (&line(3000.0), &|e| e.kind = Kind::Line { a: vec2(3000.0, 0.0), b: vec2(3000.0, 5000.0) }),
            (&line(6000.0), &|e| e.props.layer = LayerId(0)),
        ];
        for (which, how) in edits {
            let i = id(&b, which);
            let mut e = (**b.doc.get(i).unwrap()).clone();
            how(&mut e);
            b.doc.replace(i, e);
        }
        let gone = [id(&b, &circle(1500.0, 4500.0)), id(&b, &text("機械室"))];
        gone.iter().for_each(|i| b.doc.remove(*i));
        b.script("LINE 8000,3200 8000,5800").unwrap();
        let (a, b) = (jww(&a), jww(&b));
        let c = Compared::new(&b, a.snapshot(), "a.jww".into(), false);
        assert_eq!(c.summary().english(), "Compared with a.jww as the older one: 1 added, 2 removed, 2 moved, 5 changed");
        let text = c.text();
        for t in ["Circle (Radius 300 → 350)", "Circle (100,200)", "\"会議室\" → \"応接室\"", "Length 6000 → 5000", "Removed: Circle", "Removed: Text (\"機械室\")"] {
            assert!(text.contains(t), "{t}\n{text}");
        }
        // One line for each, below the names of the columns.
        let csv = c.csv();
        assert_eq!(csv.trim_end().lines().count(), 11);
        assert!(csv.lines().any(|l| l.contains(",Changed,Text,") && l.contains("応接室")), "{csv}");
        for d in [&a, &b] {
            let c = Compared::new(d, d.snapshot(), "x".into(), false);
            assert!(c.changes.is_empty() && c.spots().is_empty());
            assert_eq!(c.text(), "The drawing is the same as x");
        }
    }

    #[test]
    fn a_drawing_and_its_jww_file_are_the_same() {
        let mut s = plan();
        assert!(Compared::new(&s.doc, jww(&s), "a".into(), false).changes.is_empty());
        let file = jww(&s);
        s.script("CIRCLE 1000,5000 100").unwrap();
        // Told where it is in the drawing, not in the file, which counts from the middle of the sheet.
        assert!(Compared::new(&s.doc, file.snapshot(), "a".into(), false).text().ends_with("\n- 1000,5000 Added: Circle"));
        assert!(Compared::new(&file, s.doc.snapshot(), "a".into(), false).summary().english().contains("0 added, 1 removed"));
    }

    #[test]
    fn neighbours_are_told_together() {
        let (mut a, mut b) = (Session::default(), Session::default());
        a.script("LINE 0,0 100,0").unwrap();
        b.script("LINE 0,0 100,0\nCIRCLE 10,50 2\nCIRCLE 16,50 2\nCIRCLE 90,50 2").unwrap();
        let v = Compared::new(&b.doc, a.doc.snapshot(), "a".into(), false).spots();
        // A gap of 2 mm, and one of 70.
        assert_eq!(v.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Added: Circle 2", "Added: Circle"]);
    }
}
