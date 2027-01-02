use shaku_core::*;
use shaku_io::{Format, load_bytes, save_bytes};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

fn counts(d: &Document) -> BTreeMap<&'static str, usize> {
    let mut m = BTreeMap::new();
    d.iter().for_each(|(_, e)| *m.entry(e.kind.type_name()).or_default() += 1);
    m
}

#[test]
fn roundtrip() {
    let mut d = Document::new();
    let t = d.tables_mut();
    t.settings.scale = 50.0;
    t.settings.paper = (594.0, 420.0);
    t.settings.pens = [(1, 0.5), (3, 0.13)].into();
    let wall = t.add_layer(Layer { color: Color::Aci(3), linetype: "CENTER".into(), ..Layer::new("0-1 躯体") });
    let free = t.add_layer(Layer { visible: false, ..Layer::new("Furniture") });
    t.current_layer = wall;
    let block = Block { entities: vec![Entity { props: Props::default(), kind: Kind::Circle { c: vec2(10., 0.), r: 5. } }], base: vec2(10., 0.), ..Block::default() };
    t.blocks.insert("DOOR".into(), Arc::new(block));
    d.add(Kind::Line { a: vec2(-1000., 0.), b: vec2(2500., 1250.) });
    d.add(Kind::Arc { c: vec2(10., 20.), r: 300., start: 1.0, sweep: 2.0 });
    d.add(Kind::Ellipse { c: vec2(10., 20.), major: vec2(300., 100.), ratio: 0.3, start: 0.0, sweep: TAU });
    d.add(Kind::Point { p: vec2(7., 8.) });
    d.add(Kind::Text(Text { cell: true, rotation: 0.5, spacing: 0.1, ..Text::new(vec2(100., 100.), 150.0, "平面図 S=1/50") }));
    d.add(Kind::Hatch(Hatch { loops: vec![[vec2(0., 0.), vec2(9., 0.), vec2(9., 9.), vec2(0., 9.)].map(PVertex::from).to_vec()], fill: HatchFill::Solid }));
    d.add(Kind::Insert(Insert { sx: 2.0, sy: -2.0, rotation: 1.0, ..Insert::new("DOOR", vec2(500., 600.)) }));
    d.insert(Entity { props: Props { layer: free, color: Color::True(Rgb(250, 5, 5)), ..Props::default() }, kind: Kind::Line { a: Vec2::ZERO, b: vec2(1., 1.) } });

    let bytes = save_bytes(&d, Format::Jww).unwrap();
    let (r, report) = load_bytes(&bytes, None).unwrap();
    assert!(report.is_clean());
    assert_eq!(counts(&d), counts(&r));
    assert_eq!(r.settings().pens, d.settings().pens);
    assert_eq!((r.settings().scale, r.settings().paper), (50.0, (594.0, 420.0)));
    for ((_, a), (_, b)) in d.iter().zip(r.iter()) {
        // The sheet began at the origin and now lies around it.
        let (x, y, o) = (d.bbox_of(&a.kind), r.bbox_of(&b.kind), vec2(594., 420.) * 25.);
        assert!(x.min.near(y.min + o, 1e-6) && x.max.near(y.max + o, 1e-6), "{:?}\n{:?}", a.kind, b.kind);
    }
    assert!(r.settings().sheet().center().near(Vec2::ZERO, 1e-9));
    // From then on nothing moves.
    let (again, _) = load_bytes(&save_bytes(&r, Format::Jww).unwrap(), None).unwrap();
    assert!(again.extents().min.near(r.extents().min, 1e-6) && again.extents().max.near(r.extents().max, 1e-6));
    let names: Vec<_> = r.tables().layers.values().map(|l| (l.name.as_str(), l.visible)).collect();
    assert!(names.contains(&("0-1 躯体", true)) && names.contains(&("0-2 Furniture", false)), "{names:?}");
    let e = r.iter().next().unwrap().1;
    assert_eq!((e.props.color, &e.props.linetype), (Color::Aci(3), &LinetypeRef::Named("CENTER".into())));
    assert_eq!(r.iter().last().unwrap().1.props.color, Color::Aci(1));
}

#[test]
fn fonts_of_texts_are_kept() {
    let mut d = Document::new();
    let font = |name: &str, italic, bold| Some(Arc::new(TextFont { name: name.into(), italic, bold }));
    let fonts = [None, font("ＭＳ 明朝", false, false), font("ＭＳ ゴシック", true, false), font("Arial", true, true)];
    for (i, f) in fonts.iter().enumerate() {
        d.add(Kind::Text(Text { font: f.clone(), ..Text::new(vec2(0., i as f64 * 10.), 3.0, "平面図") }));
    }
    let kept = |d: &Document| d.iter().map(|(_, e)| if let Kind::Text(t) = &e.kind { t.font.clone() } else { None }).collect::<Vec<_>>();
    let bytes = save_bytes(&d, Format::Jww).unwrap();
    for f in [Format::Jww, Format::Shaku] {
        assert_eq!(kept(&load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap().0), fonts, "{f:?}");
    }
    assert_eq!((shaku_io::lost_fonts(&d, Format::Dxf), shaku_io::lost_fonts(&d, Format::Jww)), (3, 0));
    // The place is the published one: x, y, x, y, kind, width, height, gap, angle, name.
    let name = [&[8u8][..], b"\x82\x6c\x82\x72 \x96\xbe\x92\xa9"].concat();
    assert!(bytes.windows(name.len() - 1).any(|w| w == &name[1..]));
}

#[test]
fn damaged_files_fail_politely() {
    let mut d = Document::new();
    d.add(Kind::Text(Text::new(Vec2::ZERO, 3.0, "壊れたファイル")));
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(1., 1.) });
    let good = save_bytes(&d, Format::Jww).unwrap();
    for n in (0..good.len()).step_by(97).chain(good.len() - 200..good.len()) {
        let _ = load_bytes(&good[..n], None);
    }
    // Flip bytes everywhere, most of all in the entity list.
    let mut x = 12345u32;
    for _ in 0..3000 {
        let mut b = good.clone();
        for _ in 0..4 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = if x & 1 == 0 { good.len() - 1 - (x as usize >> 8) % 300 } else { (x as usize >> 8) % good.len() };
            b[i] = (x >> 16) as u8;
        }
        let _ = load_bytes(&b, None);
    }
}

/// Files made by Jw_cad itself; not in the repository. Point
/// `SHAKU_JWW_SAMPLES` at a folder of them.
#[test]
fn real_files() {
    let Ok(dir) = std::env::var("SHAKU_JWW_SAMPLES") else { return };
    let (mut n, mut fonts) = (0, std::collections::BTreeSet::new());
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        if f.path().extension().is_none_or(|e| !e.eq_ignore_ascii_case("jww")) {
            continue;
        }
        let (d, report) = shaku_io::load(&f.path()).unwrap_or_else(|e| panic!("{:?}: {e}", f.path()));
        assert!(!d.is_empty() && !d.extents().is_empty());
        assert_eq!(report.untried, None, "{:?}", f.path());
        // Writing and reading again keeps every entity in place.
        let (r, _) = load_bytes(&save_bytes(&d, Format::Jww).unwrap(), None).unwrap();
        assert_eq!(counts(&d), counts(&r), "{:?}", f.path());
        for ((_, a), (_, b)) in d.iter().zip(r.iter()) {
            let (x, y) = (d.bbox_of(&a.kind), r.bbox_of(&b.kind));
            assert!(x.min.near(y.min, 1e-3) && x.max.near(y.max, 1e-3), "{:?}\n{:?}\n{:?}", f.path(), a, b);
        }
        let (a, b) = (d.extents(), r.extents());
        assert!(a.min.near(b.min, 1e-3) && a.max.near(b.max, 1e-3));
        println!("{:?} {:?} {:?} {:?}", f.file_name(), counts(&d), a.size(), report.skipped);
        fonts.extend(d.iter().filter_map(|(_, e)| if let Kind::Text(t) = &e.kind { t.font.as_ref().map(|f| format!("{f:?}")) } else { None }));
        n += 1;
    }
    println!("fonts other than the usual one: {fonts:?}");
    assert!(n > 0);
}

#[test]
fn characters_outside_shift_jis_are_kept() {
    use shaku_io::new_characters;
    let version = |d: &Document| u32::from_le_bytes(save_bytes(d, Format::Jww).unwrap()[8..12].try_into().unwrap());
    let mut d = Document::new();
    d.add(Kind::Text(Text::new(Vec2::ZERO, 3.0, "①髙﨑 平面図 φ50 ±0.1")));
    // Every Jw_cad since 2007 can read it.
    assert_eq!((new_characters(&d, Format::Jww), version(&d)), (String::new(), 600));
    d.add(Kind::Text(Text::new(Vec2::ZERO, 3.0, "café 😀 é")));
    let l = d.tables_mut().add_layer(Layer::new("0-3 한"));
    d.tables_mut().current_layer = l;
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(1., 1.) });
    let mut new: Vec<char> = new_characters(&d, Format::Jww).chars().collect();
    new.sort();
    assert_eq!((new, version(&d)), (vec!['é', '한', '😀'], 700));
    for f in [Format::Jww, Format::Shaku, Format::Dxf, Format::DxfR12] {
        let (r, report) = load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap();
        assert!(report.is_clean());
        for s in ["①髙﨑 平面図 φ50 ±0.1", "café 😀 é"] {
            assert!(r.iter().any(|(_, e)| matches!(&e.kind, Kind::Text(t) if t.content == s)), "{f:?} {s}");
        }
        assert!(r.tables().layers.values().any(|l| l.name.ends_with('한')), "{f:?}");
        if f != Format::Jww {
            assert_eq!(new_characters(&d, f), "");
        }
    }
    // With pictures behind the drawing as well.
    let mut d = with_pictures();
    d.add(Kind::Text(Text::new(Vec2::ZERO, 3.0, "é")));
    let (r, report) = load_bytes(&save_bytes(&d, Format::Jww).unwrap(), None).unwrap();
    assert!(report.is_clean());
    assert_eq!(r.tables().pictures, d.tables().pictures);
}

#[test]
fn dots_of_dimensions_are_points() {
    let dim = |arrow| {
        let mut d = Document::new();
        d.tables_mut().settings.scale = 100.0;
        let style = DimStyle { arrow, ..d.settings().dim_style() };
        d.add(Kind::Dimension(Box::new(Dimension::new(DimKind::Linear { a: vec2(1000., 0.), b: vec2(4200., 0.), at: vec2(0., -800.), angle: 0.0 }, style))));
        load_bytes(&save_bytes(&d, Format::Jww).unwrap(), None).unwrap().0
    };
    let d = dim(Arrow::Dot);
    assert_eq!(counts(&d), [("line", 3), ("point", 2), ("text", 1)].into());
    let ends: Vec<Vec2> = d.iter().filter_map(|(_, e)| if let Kind::Point { p } = e.kind { Some(p) } else { None }).collect();
    let middle = vec2(21000., 14850.);
    assert!(ends[0].near(vec2(1000., -800.) - middle, 1e-6) && ends[1].near(vec2(4200., -800.) - middle, 1e-6), "{ends:?}");
    assert_eq!(counts(&dim(Arrow::Filled)), [("line", 3), ("hatch", 2), ("text", 1)].into());
}

/// A drawing with two pictures, the way Jw_cad describes them.
fn with_pictures() -> Document {
    let mut d = Document::new();
    d.tables_mut().settings.scale = 50.0;
    let image = |file: &str, pos: Vec2, extra: &str, tilt: f64| Image {
        pos,
        width: 5000.0,
        height: 3750.0,
        rotation: 0.0,
        file: file.into(),
        extra: extra.into(),
        label: 125.0,
        tilt,
    };
    d.add(Kind::Image(image("%temp%現場写真.bmp", vec2(100., 200.), "0,0,1,0,255,255,255", 0.0)));
    d.add(Kind::Image(image("C:\\JWW\\a,b.bmp", vec2(9000., 200.), "", 0.0)));
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(9., 9.) });
    let data = |n: u8| Arc::new(Blob((0..200).map(|i| i ^ n).collect()));
    d.tables_mut().pictures.files =
        vec![Picture { name: "現場写真.bmp.gz".into(), data: data(3) }, Picture { name: "a,b.bmp".into(), data: data(77) }];
    d
}

#[test]
fn pictures_come_back_unchanged() {
    for wide in [false, true] {
        let mut d = with_pictures();
        d.tables_mut().pictures.wide = wide;
        let bytes = save_bytes(&d, Format::Jww).unwrap();
        assert_eq!(bytes[8..12], 700u32.to_le_bytes());
        let (r, report) = load_bytes(&bytes, None).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert_eq!(r.tables().pictures, d.tables().pictures);
        for (a, b) in d.images().zip(r.images()) {
            assert_eq!((&a.file, &a.extra), (&b.file, &b.extra));
            let o = d.settings().sheet().center();
            assert!(a.corners().iter().zip(b.corners()).all(|(p, q)| p.near(q + o, 1e-6)));
        }
        // Byte for byte the same file from then on.
        assert_eq!(save_bytes(&r, Format::Jww).unwrap(), bytes);
        let (n, _) = load_bytes(&save_bytes(&r, Format::Shaku).unwrap(), None).unwrap();
        assert_eq!(save_bytes(&n, Format::Jww).unwrap(), bytes);
    }
}

#[test]
fn a_version_nobody_tried_is_reported() {
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../drawings")).unwrap().flatten() {
        if f.path().extension().is_some_and(|e| e == "jww") {
            assert_eq!(shaku_io::load(&f.path()).unwrap().1.untried, None, "{:?}", f.path());
        }
    }
    let mut d = Document::new();
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(10., 0.) });
    let as_version = |v: u32| {
        let mut b = save_bytes(&d, Format::Jww).unwrap();
        b[8..12].copy_from_slice(&v.to_le_bytes());
        load_bytes(&b, None)
    };
    for (v, untried) in [(600, None), (1999, Some(1999))] {
        let (d, r) = as_version(v).unwrap();
        assert_eq!((d.len(), r.untried), (1, untried));
    }
    // The layout of 3.51 is another one, and the error says what may be the reason.
    let e = as_version(351).err().unwrap().to_string();
    assert!(e.contains("version 3.51"), "{e}");
}

#[test]
fn damaged_pictures_do_not_cost_the_drawing() {
    let d = with_pictures();
    let bytes = save_bytes(&d, Format::Jww).unwrap();
    let cut = &bytes[..bytes.len() - 50];
    let (r, report) = load_bytes(cut, None).unwrap();
    assert_eq!((r.len(), report.skipped.get("picture data")), (3, Some(&1)));
    // What cannot be understood is written back as it was.
    assert_eq!(save_bytes(&r, Format::Jww).unwrap(), cut);
}

#[test]
fn pictures_go_with_their_images() {
    let version = |d: &Document| u32::from_le_bytes(save_bytes(d, Format::Jww).unwrap()[8..12].try_into().unwrap());
    let native = |d: &Document| String::from_utf8(save_bytes(d, Format::Shaku).unwrap()).unwrap();
    let mut d = with_pictures();
    assert!(native(&d).contains("\"version\":2"));
    let ids: Vec<Id> = d.iter().map(|(i, _)| i).collect();
    d.remove(ids[0]);
    assert_eq!(d.used_pictures().files.len(), 1);
    // Turned: the angle in the string follows.
    d.remove(ids[1]);
    assert_eq!((version(&d), d.used_pictures().is_empty()), (600, true));
    assert!(native(&d).contains("\"version\":1") && !native(&d).contains("pictures"));

    let mut d = with_pictures();
    let k = d.get(ids[0]).unwrap().kind.transform(&Transform::rotate(std::f64::consts::FRAC_PI_6));
    d.set_kind(ids[0], k);
    let (r, _) = load_bytes(&save_bytes(&d, Format::Jww).unwrap(), None).unwrap();
    let i = r.images().next().unwrap();
    assert_eq!(i.extra, "0,0,1,30,255,255,255");
    assert!((i.rotation - std::f64::consts::FRAC_PI_6).abs() < 1e-9);
}

#[test]
fn block_names_and_sxf_marks_survive() {
    let mut d = Document::new();
    let dot = || Entity { props: Props::default(), kind: Kind::Circle { c: vec2(0., 0.), r: 5. } };
    for (n, sxf) in [("柱 H-300", None), ("設備", Some('4'))] {
        d.tables_mut().blocks.insert(n.into(), Arc::new(Block { entities: vec![dot()], sxf, ..Block::default() }));
        d.add(Kind::Insert(Insert::new(n, vec2(1., 2.))));
    }
    let bytes = save_bytes(&d, Format::Jww).unwrap();
    assert!(bytes.windows(17).any(|w| w == b"@@SfigorgFlag@@4\xFF" || w.starts_with(b"@@SfigorgFlag@@4")));
    let (r, _) = load_bytes(&bytes, None).unwrap();
    let names: Vec<_> = r.tables().blocks.iter().map(|(n, b)| (n.to_string(), b.sxf)).collect();
    assert_eq!(names, [("柱 H-300".to_string(), None), ("設備".to_string(), Some('4'))]);
    assert!(r.iter().all(|(_, e)| matches!(&e.kind, Kind::Insert(i) if r.tables().blocks.contains_key(&i.block))));
}

/// Where a text or an object of a class begins in the file.
fn find(b: &[u8], what: &[u8]) -> usize {
    b.windows(what.len()).position(|w| w == what).unwrap()
}

#[test]
fn settings_of_jw_cad_are_not_texts() {
    // Jw_cad 10 writes them at 0,-1000 on paper, in the construction pen and line type.
    let file = |content: &str, aux: bool| {
        let mut d = Document::new();
        d.tables_mut().settings.scale = 50.0;
        d.add(Kind::Text(Text { cell: true, ..Text::new(vec2(210.0, 148.5 - 1000.0) * 50.0, 150.0, content) }));
        d.add(Kind::Line { a: Vec2::ZERO, b: vec2(100.0, 0.0) });
        let mut b = save_bytes(&d, Format::Jww).unwrap();
        if aux {
            // Behind the class: the curve number, then the line type and the pen.
            let at = find(&b, b"CDataMoji") + 9 + 4;
            assert_eq!(b[at..at + 3], [1, 2, 0]);
            b[at..at + 3].copy_from_slice(&[9, 9, 0]);
        }
        load_bytes(&b, None).unwrap().0.iter().filter(|(_, e)| matches!(e.kind, Kind::Text(_))).count()
    };
    assert_eq!(file("Printer_PaperSize = 0", true), 0);
    assert_eq!(file("View_Direct2d = 1", true), 0);
    // Anything else there is a text of the drawing.
    assert_eq!(file("Printer_PaperSize = 0", false), 1);
    assert_eq!(file("W = 900", true), 1);
    assert_eq!(file("平面図 = 1", true), 1);
}

#[test]
fn line_types_and_points_look_the_same_again() {
    let mut d = Document::new();
    d.add(Kind::Point { p: vec2(1.0, 2.0) });
    let aux = Props { linetype: LinetypeRef::Named("AUXILIARY".into()), ..Props::default() };
    d.insert(Entity { props: aux.clone(), kind: Kind::Point { p: vec2(3.0, 4.0) } });
    let words = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut b = save_bytes(&d, Format::Jww).unwrap();
    // A drawing of our own gets the dashes of Jw_cad's own files: 2 on, 2 off, one dot each.
    let at = find(&b, &words(&[0x9999_9999, 4, 1, 10]));
    // 8 line types, 5 rough ones, 4 long ones, then the two switches for points.
    let switches = at + 8 * 16 + 5 * 20 + 4 * 16;
    assert_eq!(b[switches..switches + 8], words(&[0, 1]));
    // Another table, points as discs on the screen only, pen 9 with a radius of 1.25 mm.
    b[at..at + 16].copy_from_slice(&words(&[0xF0F0_F0F0, 8, 3, 15]));
    b[switches - 16..switches + 8].copy_from_slice(&words(&[0xFF00_FF00, 16, 5, 30, 1, 0]));
    b[at - 8..at].copy_from_slice(&1.25f64.to_le_bytes());

    let (r, report) = load_bytes(&b, None).unwrap();
    assert!(report.is_clean());
    let kinds: Vec<_> = r.iter().map(|(_, e)| e.props.linetype.clone()).collect();
    assert_eq!(kinds, [LinetypeRef::Named("Continuous".into()), aux.linetype]);
    // Through .shaku as well.
    let (s, _) = load_bytes(&save_bytes(&r, Format::Shaku).unwrap(), None).unwrap();
    for d in [&r, &s] {
        assert!(save_bytes(d, Format::Jww).unwrap() == b, "the file changed");
    }
    // A radius that is no number would spoil the .shaku file.
    b[at - 8..at].copy_from_slice(&f64::NAN.to_le_bytes());
    let (r, _) = load_bytes(&b, None).unwrap();
    assert!(load_bytes(&save_bytes(&r, Format::Shaku).unwrap(), None).is_ok());
}
