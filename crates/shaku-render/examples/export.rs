//! `export IN OUT.{svg,pdf,png}`, or `export --symbols OUT.png [PW_ [FROM [COUNT]]]` for a sheet of symbols.
use shaku_core::*;
use shaku_render::*;

fn symbols(start: &str, from: usize, count: usize) -> Document {
    let mut d = Document::new();
    let (mut col, mut row) = (0, 0);
    for s in shaku_symbols::library::LIBRARY.iter().filter(|s| s.id.starts_with(start)).skip(from).take(count) {
        shaku_symbols::ensure(&mut d, s);
        let b = d.tables().blocks[s.id].entities.iter().fold(BBox::EMPTY, |b, e| b.union(&e.kind.bbox()));
        let k = (22.0 / b.size().x.max(b.size().y)).min(1.0);
        let at = vec2(col as f64 * 32.0, row as f64 * -34.0);
        let mut i = Insert { sx: k, sy: k, ..Insert::new(s.id, at - b.center() * k) };
        i.set_attr("TAG", "T1");
        i.set_attr("VALUE", "V1");
        let e = Entity { props: Props::default(), kind: Kind::Insert(i) };
        d.insert(e);
        d.add(Kind::Text(Text { halign: HAlign::Center, ..Text::new(at + vec2(0.0, -16.0), 1.6, s.id) }));
        d.add(Kind::Text(Text { halign: HAlign::Center, ..Text::new(at + vec2(0.0, -19.0), 1.6, s.ja) }));
        col += 1;
        if col == 8 {
            (col, row) = (0, row + 1);
        }
    }
    d
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let doc = if a[0] == "--symbols" {
        let n = |i: usize, or: usize| a.get(i).and_then(|x| x.parse().ok()).unwrap_or(or);
        symbols(a.get(2).map_or("", |x| x), n(3, 0), n(4, usize::MAX))
    } else {
        let (d, r) = shaku_io::load(a[0].as_ref()).expect("load");
        eprintln!("{r:?}");
        d
    };
    let page = if a[0] == "--symbols" { Page::window(doc.extents().grow(5.0), 420.0) } else { Page::of(&doc) };
    let look = if a.iter().any(|x| x == "--dark") { Look::SCREEN } else { Look::PAPER };
    let out = match a[1].rsplit('.').next() {
        Some("svg") => svg::write(&doc, &page, look),
        Some("pdf") => pdf::write(&doc, &page, look),
        _ => png::write(&doc, &page, look, 2400).unwrap(),
    };
    std::fs::write(&a[1], out).unwrap();
}
