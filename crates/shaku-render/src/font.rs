//! Glyph outlines from the fonts installed on the system.
use lyon_tessellation::FillRule;
use shaku_core::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use ttf_parser::{Face, OutlineBuilder};

/// Outline in em units, baseline at y = 0.
#[derive(Default)]
pub struct Glyph {
    pub advance: f64,
    pub contours: Vec<Vec<Vec2>>,
    /// Filled as triangles, three points each.
    pub tris: Vec<Vec2>,
}

pub struct Font {
    /// Read when a character is in none of those before: the later ones are large and seldom needed.
    files: Vec<(PathBuf, OnceLock<Option<Loaded>>)>,
    cache: Mutex<HashMap<(char, bool), Arc<Glyph>>>,
}

struct Loaded {
    face: Face<'static>,
    data: &'static [u8],
    index: u32,
    japanese: bool,
}

/// Fonts to try, best first.
fn candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::env::var_os("SHAKU_FONT").map(PathBuf::from).into_iter().collect();
    let mut add = |dir: &str, names: &[&str]| out.extend(names.iter().map(|n| PathBuf::from(dir).join(n)));
    if cfg!(target_os = "macos") {
        add("/System/Library/Fonts", &["Menlo.ttc"]);
        // The Japanese file names are stored decomposed, so match them loosely.
        let mut hira: Vec<PathBuf> = std::fs::read_dir("/System/Library/Fonts")
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ヒラ") && n.contains('角') && n.ends_with("W3.ttc")))
            .collect();
        hira.sort();
        out.extend(hira);
        out.extend(["/System/Library/Fonts/Hiragino Sans GB.ttc", "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"].map(PathBuf::from));
    } else if cfg!(windows) {
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        add(&format!("{root}\\Fonts"), &["msgothic.ttc", "meiryo.ttc", "YuGothR.ttc", "consola.ttf", "segoeui.ttf"]);
    } else {
        add("/usr/share/fonts/truetype/dejavu", &["DejaVuSansMono.ttf"]);
        add("/usr/share/fonts/TTF", &["DejaVuSansMono.ttf"]);
        add("/usr/share/fonts/opentype/noto", &["NotoSansCJK-Regular.ttc"]);
        add("/usr/share/fonts/noto-cjk", &["NotoSansCJK-Regular.ttc"]);
        add("/usr/share/fonts/google-noto-cjk", &["NotoSansCJK-Regular.ttc"]);
        add("/usr/share/fonts/opentype/ipafont-gothic", &["ipag.ttf"]);
        add("/usr/share/fonts/truetype/dejavu", &["DejaVuSans.ttf"]);
    }
    out
}

pub fn font() -> &'static Font {
    static FONT: OnceLock<Font> = OnceLock::new();
    FONT.get_or_init(|| Font { files: candidates().into_iter().map(|p| (p, OnceLock::new())).collect(), cache: Mutex::default() })
}

fn load(p: &Path) -> Option<Loaded> {
    // Kept for the life of the program.
    let data: &'static [u8] = Box::leak(std::fs::read(p).ok()?.into_boxed_slice());
    let face = Face::parse(data, 0).ok()?;
    let japanese = face.glyph_index('図').is_some() && face.glyph_index('あ').is_some();
    Some(Loaded { face, data, index: 0, japanese })
}

impl Font {
    fn face(&self, n: usize) -> Option<&Loaded> {
        let (p, f) = &self.files[n];
        f.get_or_init(|| load(p)).as_ref()
    }
    fn main_japanese(&self) -> Option<usize> {
        (0..self.files.len()).find(|n| self.face(*n).is_some_and(|f| f.japanese))
    }
    /// The Japanese font file, for the user interface.
    pub fn japanese(&self) -> Option<(&'static [u8], u32)> {
        self.face(self.main_japanese()?).map(|f| (f.data, f.index))
    }

    /// `wide` prefers the Japanese shape of characters like φ that both fonts have.
    pub fn glyph(&self, c: char, wide: bool) -> Arc<Glyph> {
        if let Some(g) = self.cache.lock().unwrap().get(&(c, wide)) {
            return g.clone();
        }
        let g = Arc::new(self.outline(c, wide));
        // Another thread may have been first; shapes in the cache are never replaced.
        self.cache.lock().unwrap().entry((c, wide)).or_insert(g).clone()
    }

    fn outline(&self, c: char, wide: bool) -> Glyph {
        let advance = if wide { 1.0 } else { 0.5 };
        if c.is_whitespace() {
            return Glyph { advance, ..Glyph::default() };
        }
        let first = if wide { self.main_japanese().unwrap_or(0) } else { 0 };
        for f in (first..self.files.len()).chain(0..first).filter_map(|n| self.face(n)) {
            let Some(id) = f.face.glyph_index(c) else { continue };
            let em = f.face.units_per_em() as f64;
            // Capitals are three quarters of the em in every font.
            let k = match f.face.capital_height() {
                Some(h) if h > 0 => (0.75 / (h as f64 / em)).clamp(0.9, 1.15),
                _ => 1.0,
            } / em;
            let mut b = Builder { k, ..Builder::default() };
            f.face.outline_glyph(id, &mut b);
            b.finish();
            let advance = f.face.glyph_hor_advance(id).map_or(advance, |a| a as f64 * k);
            let tris = crate::scene::triangulate(&b.contours, FillRule::NonZero);
            return Glyph { advance, contours: b.contours, tris };
        }
        // Unknown: an empty box.
        let (l, r, t) = (0.06, advance - 0.06, 0.75);
        let frame = |d: f64| vec![vec2(l + d, d), vec2(r - d, d), vec2(r - d, t - d), vec2(l + d, t - d)];
        let contours = vec![frame(0.0), frame(0.05).into_iter().rev().collect()];
        let tris = crate::scene::triangulate(&contours, FillRule::NonZero);
        Glyph { advance, contours, tris }
    }
}

#[derive(Default)]
struct Builder {
    k: f64,
    cur: Vec<Vec2>,
    contours: Vec<Vec<Vec2>>,
}

impl Builder {
    fn p(&self, x: f32, y: f32) -> Vec2 {
        vec2(x as f64, y as f64) * self.k
    }
    fn finish(&mut self) {
        let mut c = std::mem::take(&mut self.cur);
        c.dedup_by(|a, b| a.near(*b, 1e-9));
        if c.len() > 2 {
            self.contours.push(c);
        }
    }
    fn curve(&mut self, n: usize, f: impl Fn(f64) -> Vec2) {
        self.cur.extend((1..=n).map(|i| f(i as f64 / n as f64)));
    }
    /// Steps that keep the error of a curve below 1/500 em.
    fn steps(bend: f64) -> usize {
        ((bend / 8.0 / 0.002).sqrt().ceil() as usize).clamp(2, 12)
    }
}

impl OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push(self.p(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push(self.p(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let Some(&a) = self.cur.last() else { return };
        let (b, c) = (self.p(x1, y1), self.p(x, y));
        self.curve(Self::steps((a - b * 2.0 + c).len() * 2.0), |t| a.lerp(b, t).lerp(b.lerp(c, t), t));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let Some(&a) = self.cur.last() else { return };
        let (b, c, d) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        let bend = (a - b * 2.0 + c).len().max((b - c * 2.0 + d).len()) * 6.0;
        self.curve(Self::steps(bend), |t| {
            let (p, q, r) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
            p.lerp(q, t).lerp(q.lerp(r, t), t)
        });
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// Calls `f` with each glyph of a text and its place in the drawing.
pub fn layout(t: &Text, mut f: impl FnMut(&Glyph, Transform)) {
    let em = t.em();
    for l in t.split_lines(t.cell) {
        // Cell texts are placed by the bottom of the cell.
        let base = if t.cell { CELL_BASE * em } else { 0.0 };
        let mut x = 0.0;
        for c in l.content.chars() {
            let cell = l.cell_width(c);
            let g = font().glyph(c, cell > 0.75);
            // Centre in the cell; squeeze what does not fit.
            let k = if g.advance > cell { cell / g.advance } else { 1.0 };
            let off = (cell - g.advance * k) / 2.0;
            let m = Transform::scale(em * l.width * k, em)
                .then(Transform::translate(vec2(x + off * em * l.width, base)))
                .then(Transform::rotate(l.rotation))
                .then(Transform::translate(l.pos));
            f(&g, m);
            x += cell * em * l.width + l.spacing * l.height;
        }
    }
}

const CELL_BASE: f64 = shaku_core::entity::CELL_DESCENT;
