//! `speed [OBJECTS [OUT.shaku]]`: how long the usual things take in a large drawing.
//! Run it with `--release` before and after a change that is meant to make something faster.
use shaku_core::snap::{self, SnapModes};
use shaku_core::*;
use shaku_engine::{Session, find};
use shaku_io::Format;
use shaku_render::{Fill, Ink, Look, Options, Page, Pen, Sink, draw_entity, pdf, png};
use shaku_symbols::library::LIBRARY;
use std::hint::black_box;
use std::time::Instant;

/// Rows of what drawings are made of, each object in a square of 20.
fn drawing(n: usize) -> Document {
    let mut d = Document::new();
    LIBRARY[..2].iter().for_each(|s| shaku_symbols::ensure(&mut d, s));
    let row = (n as f64).sqrt().ceil() as usize;
    for i in 0..n {
        let p = vec2((i % row) as f64 * 20.0, (i / row) as f64 * 20.0);
        let sq = |w: f64| [vec2(0., 0.), vec2(w, 0.), vec2(w, w), vec2(0., w)].map(|q| PVertex::from(p + q)).to_vec();
        d.add(match i % 20 {
            0 | 1 => Kind::Circle { c: p + vec2(8., 8.), r: 7.0 },
            2 => Kind::Arc { c: p + vec2(8., 8.), r: 7.0, start: 0.3, sweep: 4.0 },
            3 | 4 => Kind::Polyline(Polyline { verts: sq(12.0), closed: true, width: 0.0 }),
            5 | 6 => Kind::Text(Text::new(p, 3.0, format!("寸法 A{i}"))),
            7 => Kind::Hatch(Hatch { loops: vec![sq(10.0)], fill: HatchFill::Solid }),
            8 | 9 => Kind::Insert(Insert::new(LIBRARY[i % 2].id, p + vec2(8., 8.))),
            k => Kind::Line { a: p, b: p + vec2(k as f64, 30.0 - k as f64) },
        });
    }
    d
}

#[derive(Default)]
struct Count(usize);

impl Sink for Count {
    fn stroke(&mut self, pts: &[Vec2], _: bool, _: Pen) {
        self.0 += pts.len();
    }
    fn fill(&mut self, f: &Fill, _: Ink) {
        self.0 += f.tris.map_or(0, <[Vec2]>::len);
    }
}

/// The middle of several runs, in milliseconds.
fn time<T>(name: &str, runs: usize, mut f: impl FnMut() -> T) {
    let mut v: Vec<f64> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            black_box(f());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    v.sort_by(f64::total_cmp);
    println!("{name:<34}{:>10.3} ms", v[runs / 2]);
}

fn main() {
    let mut a = std::env::args().skip(1);
    let n = a.next().and_then(|x| x.parse().ok()).unwrap_or(100_000);
    let d = drawing(n);
    if let Some(p) = a.next() {
        std::fs::write(&p, shaku_io::save_bytes(&d, Format::Shaku).expect("save")).expect("write");
    }
    println!("{n} objects");
    for (name, f) in [("shaku", Format::Shaku), ("dxf", Format::Dxf), ("jww", Format::Jww)] {
        let p = std::env::temp_dir().join(format!("shaku-speed-{}.{name}", std::process::id()));
        time(&format!("write {name}"), 3, || std::fs::write(&p, shaku_io::save_bytes(&d, f).expect("save")));
        time(&format!("open {name}"), 3, || shaku_host::files::open(&p).expect("open").0.len());
        let _ = std::fs::remove_file(&p);
    }
    let o = Options { tol: 0.1, detail: 1.0, plot: false, area: None };
    time("geometry of everything", 3, || {
        let mut c = Count::default();
        d.iter().for_each(|(_, e)| draw_entity(&d, e, &o, &mut c));
        c.0
    });
    time("extents", 9, || d.extents());
    let mid = d.extents().center();
    let mut k = 0.0;
    let mut at = || {
        k += 3.7;
        mid + vec2(k, k * 0.4)
    };
    time("object under the cursor", 9, || d.pick(at(), 2.0, |_, _| true));
    time("snap", 9, || snap::find(&d, at(), 2.0, SnapModes::default(), None, &[]));
    time("small crossing window", 9, || d.pick_box(BBox::new(mid, mid + vec2(100., 100.)), true).len());

    let mut s = Session::new(d);
    s.aperture = Some(2.0);
    time("draw a line", 9, || s.script("LINE 0,0 50,50;").is_ok());
    s.start(find("LINE").expect("a command"));
    s.submit("0,0");
    time("mouse move while drawing a line", 9, || {
        let p = s.aim(mid).p;
        s.preview(p).shown.len()
    });
    s.cancel();
    time("undo and redo", 9, || (s.undo(), s.redo()));
    time("check", 3, || shaku_engine::check::check(&s.doc).len());
    time("snapshot", 9, || s.doc.snapshot().len());
    time("move 1000 objects", 5, || s.script("MOVE #1-1000  1,1 2,2").is_ok());
    let p = Page::of(&s.doc);
    time("png, 900 pixels", 3, || png::write(&s.doc, &p, Look::PAPER, 900));
    time("pdf", 3, || pdf::write(&s.doc, &p, Look::PAPER));
}
