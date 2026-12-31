//! Schematics keep working after a trip through the formats of other programs.
use shaku_core::*;
use shaku_engine::Session;
use shaku_engine::cmd::part_rows;
use shaku_host::files;
use std::path::PathBuf;

fn circuit() -> Session {
    let mut s = Session::default();
    s.script(include_str!("../../../examples/motor-starter.txt")).unwrap();
    s
}

fn trip(doc: &Document, name: &str, r12: bool) -> Document {
    let p: PathBuf = std::env::temp_dir().join(format!("shaku-{}-{name}", std::process::id()));
    shaku_io::write_file(&p, &files::encode(doc, &p, r12, shaku_render::Look::PAPER).unwrap()).unwrap();
    let r = files::open(&p);
    std::fs::remove_file(&p).unwrap();
    r.unwrap().0
}

fn attrs(d: &Document) -> Vec<(String, Vec<(String, String)>)> {
    let mut v: Vec<_> = d
        .iter()
        .filter_map(|(_, e)| if let Kind::Insert(i) = &e.kind { Some(i) } else { None })
        .map(|i| {
            let mut a: Vec<_> = i.attrs.iter().filter(|a| !a.1.is_empty()).cloned().collect();
            a.sort();
            (i.block.to_string(), a)
        })
        .collect();
    v.sort();
    v
}

fn texts(d: &Document) -> usize {
    d.iter().filter(|(_, e)| matches!(e.kind, Kind::Text(_))).count()
}

fn said(s: &Session) -> Vec<String> {
    s.log.iter().filter_map(|l| if let shaku_engine::Line::Info(t) = l { Some(t.clone()) } else { None }).collect()
}

fn check(name: &str, r12: bool) {
    let s = circuit();
    let back = trip(&s.doc, name, r12);
    assert_eq!(attrs(&s.doc), attrs(&back), "{name}");
    assert_eq!(part_rows(&s.doc), part_rows(&back), "{name}");
    // Polylines may fall into lines, texts must neither multiply nor vanish.
    assert_eq!(texts(&s.doc), texts(&back), "{name}");

    // Numbering and references find the same wires, contacts and layers.
    let (mut a, mut b) = (Session::default(), Session::default());
    (a.doc, b.doc) = (s.doc.snapshot(), back);
    for x in [&mut a, &mut b] {
        x.script("WIRENUM 1\nCOILREF\nLADDER 30,100 190 25 3 10").unwrap();
    }
    assert_eq!(said(&a), said(&b), "{name}");
    assert_eq!(attrs(&a.doc), attrs(&b.doc), "{name}");
    assert_eq!(texts(&a.doc), texts(&b.doc), "{name}");
    // No second set of layers.
    let wires = |d: &Document| d.tables().layers.values().filter(|l| shaku_symbols::plain_name(&l.name) == "WIRE").count();
    assert_eq!((wires(&a.doc), wires(&b.doc)), (1, 1), "{name}");
}

#[test]
fn jww() {
    check("a.jww", false);
}
#[test]
fn dxf() {
    check("b.dxf", false);
}
#[test]
fn dxf_r12() {
    check("c.dxf", true);
}

#[test]
fn turned_and_mirrored_symbols() {
    let mut s = Session::default();
    s.doc.tables_mut().settings.scale = 20.0;
    let coil = shaku_symbols::get("SEQ_COIL").unwrap();
    shaku_symbols::ensure(&mut s.doc, coil);
    for (n, a) in [0.0, 0.7, 1.6, 3.1, 4.5].into_iter().enumerate() {
        for flip in [1.0, -1.0] {
            let mut i = Insert { sx: 20.0, sy: 20.0 * flip, rotation: a, ..Insert::new(coil.id, vec2(n as f64 * 900.0, flip * 500.0)) };
            i.set_attr("TAG", format!("MC{n}"));
            i.set_attr("VALUE", "S-T20");
            i.set_attr("XREF", "a:1,2 b:3");
            s.doc.insert(Entity { props: Props::default(), kind: Kind::Insert(i) });
        }
    }
    // A text of its own nearby is left alone.
    s.doc.add(Kind::Text(Text::new(vec2(0.0, 560.0), 50.0, "MC9")));
    let back = trip(&s.doc, "d.jww", false);
    assert_eq!(attrs(&s.doc), attrs(&back));
    assert_eq!(s.doc.len(), back.len());
}

#[test]
fn a_foreign_block_with_a_symbol_name_is_left_alone() {
    let mut d = Document::new();
    let e = Entity { props: Props::default(), kind: Kind::Circle { c: vec2(0., 0.), r: 40. } };
    d.tables_mut().blocks.insert("SEQ_COIL".into(), std::sync::Arc::new(Block { entities: vec![e], ..Block::default() }));
    d.add(Kind::Insert(Insert::new("SEQ_COIL", vec2(10., 10.))));
    let back = trip(&d, "e.jww", false);
    let b = &back.tables().blocks["SEQ_COIL"];
    assert!(b.attdefs.is_empty() && b.pins.is_empty() && matches!(b.entities[..], [Entity { kind: Kind::Circle { r: 40., .. }, .. }]));
}
