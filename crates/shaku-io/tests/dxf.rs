use shaku_core::*;
use shaku_io::{Format, changed_names, load_bytes, save_bytes};
use std::collections::HashSet;
use std::f64::consts::TAU;
use std::sync::Arc;

/// One of everything.
pub fn sample() -> Document {
    let mut d = Document::new();
    let t = d.tables_mut();
    t.settings.scale = 10.0;
    let l = t.add_layer(Layer { color: Color::True(Rgb(10, 200, 30)), linetype: "CENTER".into(), weight: Some(50), locked: true, ..Layer::new("通り芯") });
    t.current_layer = l;
    let tag = AttDef { tag: "TAG".into(), text: Text { halign: HAlign::Center, ..Text::new(vec2(0., 5.), 2.5, "") } };
    let circle = Entity { props: Props { color: Color::ByBlock, ..Props::default() }, kind: Kind::Circle { c: vec2(0., 0.), r: 4. } };
    t.blocks.insert("機器".into(), Arc::new(Block { base: vec2(1., 0.), entities: vec![circle], attdefs: vec![tag], ..Block::default() }));
    let st = t.settings.dim_style();
    let v = |x: f64, y: f64, bulge: f64| PVertex { p: vec2(x, y), bulge };
    let mut ins = Insert { sx: 2.0, sy: -2.0, rotation: 0.4, ..Insert::new("機器", vec2(50., 60.)) };
    ins.set_attr("TAG", "MC1");
    for k in [
        Kind::Line { a: vec2(0.1, 0.2), b: vec2(100. / 3., 1e-7) },
        Kind::Circle { c: vec2(5., 5.), r: 2.5 },
        Kind::Arc { c: vec2(5., 5.), r: 3.0, start: 5.0, sweep: 2.0 },
        Kind::Ellipse { c: vec2(9., 9.), major: vec2(3., 4.), ratio: 0.5, start: 1.0, sweep: 2.0 },
        Kind::Ellipse { c: vec2(9., 9.), major: vec2(3., 4.), ratio: 2.0, start: 0.0, sweep: TAU },
        Kind::Polyline(Polyline { verts: vec![v(0., 0., 0.5), v(10., 0., 0.), v(10., 10., -1.)], closed: true, width: 0.7 }),
        Kind::Spline(Spline::through(&[vec2(0., 0.), vec2(5., 9.), vec2(12., 3.)], false).unwrap()),
        Kind::Point { p: vec2(-3., -4.) },
        Kind::Text(Text { rotation: 0.3, halign: HAlign::Center, valign: VAlign::Middle, ..Text::new(vec2(10., 10.), 3.5, "図面 φ20 \"引用\" a\\b{c}") }),
        Kind::Text(Text { valign: VAlign::Top, ..Text::new(vec2(10., 40.), 3.5, "一行目\nsecond {line} \\ end") }),
        Kind::Hatch(Hatch { loops: vec![vec![v(0., 0., 0.), v(30., 0., 0.4), v(30., 30., 0.)], vec![v(12., 5., 1.), v(20., 5., 1.)]], fill: HatchFill::Pattern { name: "ANSI31".into(), angle: 0.2, scale: 2.0 } }),
        Kind::Hatch(Hatch { loops: vec![vec![v(0., 0., 0.), v(3., 0., 0.), v(3., 3., 0.)]], fill: HatchFill::Solid }),
        Kind::Insert(ins),
        Kind::Dimension(Box::new(Dimension::new(DimKind::Linear { a: vec2(0., 0.), b: vec2(80., 30.), at: vec2(0., 50.), angle: 0.0 }, st.clone()))),
        Kind::Dimension(Box::new(Dimension { text: Some("約<>".into()), ..Dimension::aligned(vec2(0., 0.), vec2(80., 30.), vec2(0., 50.), DimStyle { scale: 3.0, arrow: Arrow::Tick, ..st.clone() }) })),
        Kind::Dimension(Box::new(Dimension::new(DimKind::Radius { c: vec2(5., 5.), on: vec2(7.5, 5.), at: vec2(50., 30.) }, st.clone()))),
        Kind::Dimension(Box::new(Dimension::new(DimKind::Diameter { c: vec2(5., 5.), on: vec2(7.5, 5.), at: vec2(50., 5.) }, st.clone()))),
        Kind::Dimension(Box::new(Dimension::new(DimKind::Angular { v: vec2(0., 0.), a: vec2(50., 0.), b: vec2(0., 50.), at: vec2(60., 60.) }, st))),
    ] {
        d.add(k);
    }
    d
}

fn close(a: &Document, x: &Entity, b: &Document, y: &Entity, tol: f64) {
    let (p, q) = (a.bbox_of(&x.kind), b.bbox_of(&y.kind));
    assert!(p.min.near(q.min, tol) && p.max.near(q.max, tol), "{:?}\n{:?}\n{p:?}\n{q:?}", x.kind, y.kind);
}

#[test]
fn roundtrip_2007() {
    let d = sample();
    let bytes = save_bytes(&d, Format::Dxf).unwrap();
    if let Ok(dir) = std::env::var("SHAKU_DUMP") {
        std::fs::write(format!("{dir}/sample.dxf"), &bytes).unwrap();
        std::fs::write(format!("{dir}/sample_r12.dxf"), save_bytes(&d, Format::DxfR12).unwrap()).unwrap();
        std::fs::write(format!("{dir}/sample.jww"), save_bytes(&d, Format::Jww).unwrap()).unwrap();
        std::fs::write(format!("{dir}/sample.shaku"), save_bytes(&d, Format::Shaku).unwrap()).unwrap();
    }
    let (r, report) = load_bytes(&bytes, None).unwrap();
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(d.len(), r.len());
    for ((_, a), (_, b)) in d.iter().zip(r.iter()) {
        assert_eq!(a.kind.type_name(), b.kind.type_name());
        close(&d, a, &r, b, 1e-6);
        match (&a.kind, &b.kind) {
            (Kind::Text(x), Kind::Text(y)) => assert_eq!(x.content, y.content),
            (Kind::Dimension(x), Kind::Dimension(y)) => assert_eq!((x.label(), &x.style), (y.label(), &y.style)),
            (Kind::Insert(x), Kind::Insert(y)) => assert_eq!(x.attrs, y.attrs),
            _ => {}
        }
    }
    let l = r.tables().layer(r.tables().current_layer);
    assert_eq!((l.name.as_str(), l.color, &*l.linetype, l.weight, l.locked), ("通り芯", Color::True(Rgb(10, 200, 30)), "CENTER", Some(50), true));
    assert_eq!((r.settings().scale, r.settings().ltscale), (10.0, 1.0));
}

#[test]
fn r12_is_readable() {
    let d = sample();
    let bytes = save_bytes(&d, Format::DxfR12).unwrap();
    assert!(std::str::from_utf8(&bytes).is_err(), "Shift_JIS expected");
    let (r, report) = load_bytes(&bytes, None).unwrap();
    assert!(report.is_clean(), "{report:?}");
    assert!(r.tables().layer_by_name("通り芯").is_some());
    let (a, b) = (d.extents(), r.extents());
    assert!(a.min.near(b.min, 0.5) && a.max.near(b.max, 0.5), "{a:?} {b:?}");
}

#[test]
fn native_is_lossless() {
    let d = sample();
    let (r, _) = load_bytes(&save_bytes(&d, Format::Shaku).unwrap(), None).unwrap();
    assert_eq!(d.tables(), r.tables());
    assert!(d.iter().zip(r.iter()).all(|(a, b)| a.1 == b.1));
}

#[test]
fn inches_become_millimetres() {
    let s = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nA\n10\n0\n20\n0\n0\nLINE\n10\n0\n20\n0\n11\n1\n21\n0\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nA\n10\n1\n20\n1\n0\nMLINE\n8\n0\n0\nENDSEC\n0\nEOF\n";
    let (d, r) = load_bytes(s.as_bytes(), None).unwrap();
    assert_eq!(r.unit_scale, Some(25.4));
    assert_eq!(r.skipped.get("MLINE"), Some(&1));
    let b = d.extents();
    assert!(b.min.near(vec2(25.4, 25.4), 1e-9) && b.max.near(vec2(50.8, 25.4), 1e-9));
}

#[test]
fn a_file_that_is_cut_off_is_told() {
    let cut = |b: &[u8]| load_bytes(b, Some(Format::Dxf)).map(|x| x.1.skipped.contains_key(shaku_io::CUT_OFF)).unwrap_or(true);
    for f in [Format::Dxf, Format::DxfR12] {
        let b = save_bytes(&sample(), f).unwrap();
        assert!(!cut(&b));
        assert!((1..20).all(|i| cut(&b[..b.len() * i / 20])));
        // Even if only the mark is missing.
        assert!(cut(&b[..b.len() - 5]));
    }
}

#[test]
fn damaged_files_fail_politely() {
    for f in [Format::Dxf, Format::DxfR12, Format::Shaku] {
        let good = save_bytes(&sample(), f).unwrap();
        let mut x = 99u32;
        for _ in 0..150 {
            let mut b = good.clone();
            for _ in 0..6 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let i = (x as usize >> 4) % b.len();
                b[i] = b"0159-.\nA\xE9"[(x >> 28) as usize % 9];
            }
            b.truncate(b.len() - (x as usize >> 8) % (b.len() / 2));
            let _ = load_bytes(&b, Some(Format::Dxf));
        }
    }
    assert!(load_bytes(b"hello", None).is_err());
    assert!(load_bytes(b"AC1032 dwg", None).is_err());
}

fn dxf(sections: &[(&str, &str)]) -> Vec<u8> {
    let mut s = String::new();
    for (n, body) in sections {
        s += &format!("0\nSECTION\n2\n{n}\n");
        for l in body.split_whitespace() {
            // `code=value`, with `_` for a space.
            let (c, v) = l.split_once('=').unwrap();
            s += &format!("{c}\n{}\n", v.replace('_', " "));
        }
        s += "0\nENDSEC\n";
    }
    (s + "0\nEOF\n").into_bytes()
}

#[test]
fn dimension_factor_and_affixes() {
    let style = "0=TABLE 2=DIMSTYLE 0=DIMSTYLE 2=Half 3=<>_mm 144=0.5 0=ENDTAB";
    let dim = |x: &str| format!("0=DIMENSION 3=Half 70=0 10=0 20=20 13=0 23=0 14=100 24=0 50=0 {x}");
    let cases = [
        ("", "50 mm"),
        ("1001=ACAD 1000=DSTYLE 1002={ 1070=3 1000=約<> 1070=144 1040=2.0 1070=271 1070=0 1002=}", "約200"),
        ("1001=ACAD 1000=DSTYLE 1002={ 1070=144 1040=-3.0 1002=}", "100 mm"),
        ("1=(<>)", "(50 mm)"),
    ];
    for (x, want) in cases {
        let (d, _) = load_bytes(&dxf(&[("TABLES", style), ("ENTITIES", &dim(x))]), None).unwrap();
        let label = |d: &Document| if let Kind::Dimension(x) = &d.iter().next().unwrap().1.kind { x.label() } else { panic!() };
        assert_eq!(label(&d), want);
        let (r, _) = load_bytes(&save_bytes(&d, Format::Dxf).unwrap(), None).unwrap();
        assert_eq!(label(&r), want);
        let (n, _) = load_bytes(&save_bytes(&d, Format::Shaku).unwrap(), None).unwrap();
        assert_eq!(label(&n), want);
    }
    // Inches become millimetres, but a number with a unit of its own stays.
    let (d, _) = load_bytes(&dxf(&[("HEADER", "9=$INSUNITS 70=1"), ("TABLES", style), ("ENTITIES", &dim(""))]), None).unwrap();
    let Kind::Dimension(x) = &d.iter().next().unwrap().1.kind else { panic!() };
    assert_eq!(x.label(), "50 mm");
    assert!((x.measurement() - 2540.0).abs() < 1e-9);
}

#[test]
fn nothing_is_left_out_silently() {
    let ents = "0=INSERT 2=site 10=0 20=0 \
        0=HATCH 2=EARTH 70=0 71=0 91=1 92=2 72=0 73=1 93=3 10=0 20=0 10=9 20=0 10=9 20=9 97=0 75=0 76=1 52=0 41=1 77=0 78=0 98=0 \
        0=MTEXT 10=0 20=0 40=5 41=20 1=a_text_much_longer_than_its_column \
        0=MTEXT 10=0 20=0 40=5 41=200 1=short \
        0=LWPOLYLINE 90=2 70=0 10=0 20=0 40=1 41=3 10=9 20=0 40=3 41=3 \
        0=LWPOLYLINE 90=2 70=0 10=0 20=0 40=2 41=2 10=9 20=0 40=2 41=2 \
        0=POLYLINE 66=1 70=0 40=0 0=VERTEX 10=0 20=0 40=0 41=5 0=VERTEX 10=9 20=0 0=SEQEND";
    let blocks = "0=BLOCK 2=site 70=4 10=0 20=0 1=site.dwg 0=ENDBLK";
    let objects = "0=DICTIONARY 3=ACAD_GROUP 0=GROUP 70=0 71=1 0=GROUP 70=0 71=1";
    let (d, r) = load_bytes(&dxf(&[("BLOCKS", blocks), ("ENTITIES", ents), ("OBJECTS", objects)]), None).unwrap();
    let got: Vec<_> = r.skipped.iter().map(|(k, n)| (k.as_str(), *n)).collect();
    let want = [("changing line width", 2), ("external reference", 1), ("hatch pattern: EARTH", 1), ("line breaks in a text", 1)];
    assert_eq!(got, want);
    let widths: Vec<f64> = d.iter().filter_map(|(_, e)| if let Kind::Polyline(p) = &e.kind { Some(p.width) } else { None }).collect();
    assert_eq!(widths, [0.0, 2.0, 0.0]);
}

#[test]
fn images_leave_their_frame() {
    let mut d = Document::new();
    d.add(Kind::Image(Image { pos: vec2(5., 5.), width: 100., height: 50., rotation: 0.2, file: "x\\y.bmp".into(), extra: String::new(), label: 3., tilt: 0. }));
    for f in [Format::Dxf, Format::DxfR12] {
        assert_eq!(shaku_io::lost_pictures(&d, f), 1);
        let (r, _) = load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap();
        let (a, b) = (d.extents(), r.extents());
        assert!(a.min.near(b.min, 1e-6) && a.max.near(b.max, 1e-6));
        assert!(r.iter().any(|(_, e)| matches!(&e.kind, Kind::Text(t) if t.content == "y.bmp")));
    }
}

#[test]
fn arcs_that_turn_clockwise_are_mended() {
    let mut d = Document::new();
    d.add(Kind::Arc { c: vec2(10., 10.), r: 5., start: 0., sweep: -TAU / 4. });
    let (r, report) = load_bytes(&save_bytes(&d, Format::Shaku).unwrap(), None).unwrap();
    assert!(report.is_clean());
    let c = r.iter().next().unwrap().1.kind.curves()[0].clone();
    assert!(c.start().near(vec2(10., 5.), 1e-9) && c.end().near(vec2(15., 10.), 1e-9), "{c:?}");
}

#[test]
fn files_keep_the_drawing_order_and_all_objects() {
    let mut d = Document::new();
    let ids: Vec<Id> = (1..=3).map(|r| d.add(Kind::Circle { c: vec2(0., 0.), r: r as f64 })).collect();
    d.stack(&[ids[0]], &Stack::Front);
    d.tables_mut().hidden.insert(ids[1]);
    let radii = |d: &Document| d.iter().filter(|(i, e)| d.is_visible(*i, e)).filter_map(|(_, e)| if let Kind::Circle { r, .. } = e.kind { Some(r) } else { None }).collect::<Vec<_>>();
    for f in [Format::Dxf, Format::DxfR12, Format::Jww, Format::Shaku] {
        let back = load_bytes(&save_bytes(&d, f).unwrap(), Some(f)).unwrap().0;
        assert_eq!(radii(&back), [2., 3., 1.], "{f:?}");
    }
}

fn with_layouts() -> Document {
    let mut d = Document::new();
    let walls = d.tables_mut().add_layer(Layer::new("walls"));
    d.add(Kind::Line { a: vec2(0., 0.), b: vec2(5000., 0.) });
    let a = d.add_layout("平面図 A1", (841., 594.));
    let b = d.add_layout("Details", (297., 420.));
    d.add_layout("Empty", (420., 297.));
    d.switch(a);
    d.add(Kind::Circle { c: vec2(20., 20.), r: 5. });
    let v = Viewport { center: vec2(200., 150.), width: 300., height: 200., target: vec2(2500., 100.), scale: 50., turn: 0., frozen: vec![], off: false };
    d.add(Kind::Viewport(v.clone().into()));
    d.switch(b);
    d.add(Kind::Viewport(Viewport { scale: 12.5, turn: 0.5, frozen: vec![walls], ..v.clone() }.into()));
    d.add(Kind::Viewport(Viewport { center: vec2(100., 300.), off: true, ..v }.into()));
    d
}
fn viewports(d: &Document, s: Space) -> Vec<Viewport> {
    d.iter_in(s).filter_map(|(_, e)| if let Kind::Viewport(v) = &e.kind { Some((**v).clone()) } else { None }).collect()
}

#[test]
fn layouts_survive() {
    let d = with_layouts();
    for f in [Format::Shaku, Format::Dxf] {
        let (r, report) = load_bytes(&save_bytes(&d, f).unwrap(), Some(f)).unwrap();
        assert!(report.is_clean(), "{f:?} {report:?}");
        assert_eq!((r.space(), r.len()), (2, 2), "{f:?}: where one was");
        let sheets = |d: &Document| d.tables().layouts.iter().map(|l| (l.name.clone(), d.paper_of(l.id), d.count_in(l.id))).collect::<Vec<_>>();
        // One with nothing on it is no loss in DXF, where every file has one.
        let n = if f == Format::Shaku { 3 } else { 2 };
        assert_eq!(sheets(&r), sheets(&d)[..n], "{f:?}");
        assert_eq!(r.count_in(MODEL), 1);
        for s in [1, 2] {
            for (a, b) in viewports(&d, s).iter().zip(viewports(&r, s)) {
                let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
                assert!(near(a.scale, b.scale) && near(a.turn, b.turn) && near(a.width, b.width) && near(a.height, b.height), "{f:?} {a:?} {b:?}");
                assert!(a.center.near(b.center, 1e-6) && a.target.near(b.target, 1e-6) && a.off == b.off, "{f:?} {a:?} {b:?}");
                let names = |d: &Document, v: &Viewport| v.frozen.iter().map(|l| d.tables().layer(*l).name.clone()).collect::<Vec<_>>();
                assert_eq!(names(&d, a), names(&r, &b));
            }
        }
    }
    // The others have the model, from wherever they are saved.
    for f in [Format::DxfR12, Format::Jww] {
        let r = load_bytes(&save_bytes(&d, f).unwrap(), Some(f)).unwrap().0;
        assert_eq!((r.space(), r.tables().layouts.len(), r.len()), (MODEL, 0, 1), "{f:?}");
        assert!(matches!(r.iter().next().unwrap().1.kind, Kind::Line { a, b } if (b - a).near(vec2(5000., 0.), 1e-6)), "{f:?}");
        assert_eq!(shaku_io::lost_layouts(&d, f), 3);
    }
    assert_eq!(shaku_io::lost_layouts(&d, Format::Dxf), 0);
}

#[test]
fn damaged_layouts_are_errors_or_mended() {
    let s = String::from_utf8(save_bytes(&with_layouts(), Format::Shaku).unwrap()).unwrap();
    let load = |s: String| load_bytes(s.as_bytes(), Some(Format::Shaku));
    assert!(s.contains(r#""version":3"#) && load(s.clone()).is_ok());
    // Older files have none, and drawings without go on being readable by older programs.
    assert!(!String::from_utf8(save_bytes(&sample(), Format::Shaku).unwrap()).unwrap().contains(r#""version":3"#));
    let two = s.replacen(r#""id":2"#, r#""id":1"#, 1);
    assert!(two != s && load(two).is_err());
    let none = s.replacen(r#""space":2"#, r#""space":9"#, 1);
    assert!(none != s && load(none).unwrap().0.space() == MODEL);
    let bad = s.replace(r#""scale":12.5"#, r#""scale":0.0"#);
    let r = load(bad).unwrap().0;
    assert!(viewports(&r, 2).iter().all(|v| v.is_valid()));
}

#[test]
fn drafting_aids_come_back() {
    let mut d = Document::new();
    let st = d.settings().dim_style();
    d.add(Kind::Ray { p: vec2(1., 2.), d: vec2(0.6, 0.8), both: true });
    d.add(Kind::Ray { p: vec2(3., 4.), d: vec2(0., 1.), both: false });
    d.add(Kind::Hatch(Hatch { loops: vec![[vec2(0., 0.), vec2(30., 0.), vec2(30., 20.)].map(PVertex::from).to_vec()], fill: HatchFill::Mask }));
    d.add(Kind::Dimension(Box::new(Dimension::new(DimKind::Ordinate { base: vec2(5., 5.), on: vec2(25., 15.), at: vec2(25., 40.), y: false }, st.clone()))));
    d.add(Kind::Dimension(Box::new(Dimension::new(DimKind::Ordinate { base: vec2(5., 5.), on: vec2(25., 15.), at: vec2(50., 15.), y: true }, st.clone()))));
    d.add(Kind::Dimension(Box::new(Dimension::new(DimKind::ArcLength { c: Vec2::ZERO, a: vec2(10., 0.), b: vec2(0., 10.), at: vec2(15., 15.) }, st))));
    d.add(Kind::Text(Text { tag: Some("NO".into()), ..Text::new(vec2(0., 50.), 3., "1") }));
    let g = d.new_group();
    for i in [1, 3] {
        let e = d.get(i).unwrap().as_ref().clone();
        d.replace(i, Entity { props: Props { group: Some(g), ..e.props }, kind: e.kind });
    }
    for f in [Format::Dxf, Format::Shaku] {
        let (r, report) = load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap();
        assert!(report.is_clean(), "{:?}", report.skipped);
        assert_eq!(r.len(), 7);
        let (a, b): (Vec<_>, Vec<_>) = (d.iter().map(|x| x.1.clone()).collect(), r.iter().map(|x| x.1.clone()).collect());
        for (x, y) in a.iter().zip(&b) {
            match (&x.kind, &y.kind) {
                (Kind::Ray { p, d, both }, Kind::Ray { p: q, d: e, both: c }) => assert!(p.near(*q, 1e-6) && d.near(*e, 1e-6) && both == c),
                (Kind::Dimension(x), Kind::Dimension(y)) => {
                    assert_eq!((x.label(), std::mem::discriminant(&x.kind)), (y.label(), std::mem::discriminant(&y.kind)));
                }
                (Kind::Text(x), Kind::Text(y)) => assert_eq!((&x.tag, &x.content), (&y.tag, &y.content)),
                (Kind::Hatch(_), Kind::Hatch(h)) => {
                    assert_eq!(h.fill, HatchFill::Mask);
                    close(&d, x, &r, y, 1e-6);
                }
                (x, y) => panic!("{x:?} {y:?}"),
            }
        }
        let groups: Vec<bool> = b.iter().map(|e| e.props.group.is_some()).collect();
        assert_eq!(groups, [true, false, true, false, false, false, false], "{f:?}");
        assert_eq!(b[0].props.group, b[2].props.group);
    }
    // Older formats get lines a little longer than the drawing, and it is said what is missing.
    let e = d.extents();
    for f in [Format::DxfR12, Format::Jww] {
        assert_eq!(shaku_io::lost_objects(&d, f), (2, 1));
        let (r, _) = load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap();
// JWW has its origin in the middle of the sheet.
        let (a, b) = (r.extents().size(), e.size());
        assert!((b.x..b.x + 20.).contains(&a.x) && (b.y..b.y + 20.).contains(&a.y), "{f:?} {a:?} {b:?}");
    }
}

#[test]
fn images_by_name() {
    let ents = "0=IMAGE 10=5 20=6 11=0.5 21=0 12=0 22=0.5 13=40 23=20 340=2F";
    let (d, r) = load_bytes(&dxf(&[("ENTITIES", ents), ("OBJECTS", "0=IMAGEDEF 5=2f 1=C:\\pic\\site.png")]), None).unwrap();
    assert!(r.is_clean(), "{:?}", r.skipped);
    let Kind::Image(i) = &d.iter().next().unwrap().1.kind else { panic!() };
    assert_eq!((i.pos, i.width, i.height, i.file.as_str()), (vec2(5., 6.), 20., 10., "C:\\pic\\site.png"));
    // Without its definition nobody knows which picture it is.
    let (_, r) = load_bytes(&dxf(&[("ENTITIES", ents)]), None).unwrap();
    assert_eq!(r.skipped.get("IMAGE"), Some(&1));
}

/// Groups of a written file: a code and its value.
fn groups(d: &Document, f: Format) -> Vec<(i32, String)> {
    let bytes = save_bytes(d, f).unwrap();
    let text = if f == Format::DxfR12 { encoding_rs::SHIFT_JIS.decode(&bytes).0.into_owned() } else { String::from_utf8(bytes).unwrap() };
    let lines: Vec<&str> = text.lines().collect();
    lines.chunks(2).map(|c| (c[0].trim().parse().unwrap(), c[1].to_string())).collect()
}

/// Names of one kind of record, and the values of a code in one kind of object, which refer to them.
fn of(g: &[(i32, String)], kind: impl Fn(&str) -> bool, code: i32) -> Vec<&str> {
    let objects = g.chunk_by(|_, b| b.0 != 0).filter(|o| kind(&o[0].1));
    objects.filter_map(|o| o.iter().find(|x| x.0 == code)).map(|x| x.1.as_str()).collect()
}

/// Everything in the file has a name and a handle of its own, and what refers to them finds them.
/// Read without `load_bytes`, which would not notice what both sides get wrong.
fn is_consistent(d: &Document, f: Format) {
    let g = groups(d, f);
    let unique = |kind: &str, code: i32| {
        let v: Vec<String> = of(&g, |k| k == kind, code).iter().map(|s| s.to_uppercase()).collect();
        let set: HashSet<String> = v.iter().cloned().collect();
        assert!(set.len() == v.len() && !set.contains(""), "{f:?} {kind}: {v:?}");
        set
    };
    let (layers, linetypes, blocks) = (unique("LAYER", 2), unique("LTYPE", 2), unique("BLOCK", 2));
    let found = |set: &HashSet<String>, used: Vec<&str>, more: &[&str]| {
        for n in used.iter().map(|n| n.to_uppercase()) {
            assert!(set.contains(&n) || more.contains(&n.as_str()), "{f:?}: {n} is not in {set:?}");
        }
    };
    found(&layers, of(&g, |k| !matches!(k, "SECTION" | "LAYER"), 8), &[]);
    found(&layers, of(&g, |k| k == "SECTION", 8), &[]);
    found(&linetypes, of(&g, |k| !matches!(k, "LAYOUT" | "VPORT"), 6), &["BYLAYER", "BYBLOCK"]);
    found(&blocks, of(&g, |k| matches!(k, "INSERT" | "DIMENSION"), 2), &[]);
    if f == Format::DxfR12 {
        return;
    }
    assert_eq!(unique("BLOCK_RECORD", 2), blocks);
    // The name of a layout comes second, after the one of its page setup.
    let tabs: Vec<String> = g.iter().enumerate().filter(|(_, x)| x.1 == "AcDbLayout").map(|(i, _)| g[i + 1].1.to_uppercase()).collect();
    assert_eq!(tabs.iter().collect::<HashSet<_>>().len(), tabs.len(), "{tabs:?}");
    found(&unique("STYLE", 2), of(&g, |k| matches!(k, "TEXT" | "MTEXT" | "ATTRIB" | "ATTDEF"), 7), &[]);
    found(&unique("DIMSTYLE", 2), of(&g, |k| k == "DIMENSION", 3), &[]);
    // The seed in the header is above all of them.
    let hex = |s: &str| u64::from_str_radix(s, 16).unwrap();
    let mut handles: Vec<u64> = of(&g, |k| !matches!(k, "SECTION" | "DIMSTYLE"), 5).into_iter().chain(of(&g, |k| k == "DIMSTYLE", 105)).map(hex).collect();
    handles.sort();
    assert!(handles.windows(2).all(|w| w[0] < w[1]), "a handle comes twice");
    let seed = g.iter().position(|x| x.1 == "$HANDSEED").map(|i| hex(&g[i + 1].1)).unwrap();
    assert!(seed > *handles.last().unwrap());
    for (code, v) in &g {
        // Owners and other pointers; 0 stands for nothing.
        if matches!(code, 330..=369 | 390..=399) {
            assert!(hex(v) == 0 || handles.binary_search(&hex(v)).is_ok(), "{code} {v} leads nowhere");
        }
    }
}

#[test]
fn what_is_written_holds_together() {
    for f in [Format::Dxf, Format::DxfR12] {
        is_consistent(&Document::new(), f);
        is_consistent(&sample(), f);
        is_consistent(&with_layouts(), f);
    }
}

#[test]
fn names_that_become_the_same_stay_apart() {
    let mut d = Document::new();
    let t = d.tables_mut();
    // A block for each name: a circle as large as its number, and an insert at as many times 100.
    let names = ["a/b", "a?b", "a_b", "A_B", "a b", "", "a_b_2"];
    for (i, n) in names.iter().enumerate() {
        let circle = Entity { props: Props::default(), kind: Kind::Circle { c: Vec2::ZERO, r: i as f64 + 1.0 } };
        t.blocks.insert((*n).into(), Arc::new(Block { entities: vec![circle], ..Block::default() }));
    }
    for n in ["Dash:1", "dash*1", "BYLAYER"] {
        t.linetypes.push(Linetype { name: n.into(), description: String::new(), pattern: vec![1.0, -1.0] });
    }
    t.linetypes.push(Linetype { name: "Plain".into(), description: String::new(), pattern: vec![] });
    let layers: Vec<LayerId> = [("w/1", "Dash:1"), ("w?1", "dash*1"), ("W_1", "Plain"), ("ß", "BYLAYER"), ("SS", "gone")]
        .map(|(n, l)| t.add_layer(Layer { linetype: l.into(), ..Layer::new(n) }))
        .into();
    for (i, n) in names.iter().enumerate() {
        d.add(Kind::Insert(Insert::new(*n, vec2(i as f64 * 100.0, 0.0))));
    }
    for (i, l) in layers.iter().enumerate() {
        let props = Props { layer: *l, linetype: LinetypeRef::Named("dash*1".into()), ..Props::default() };
        d.insert(Entity { props, kind: Kind::Point { p: vec2(0.0, i as f64) } });
    }
    for f in [Format::Dxf, Format::DxfR12] {
        is_consistent(&d, f);
        let (r, report) = load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap();
        assert!(report.is_clean(), "{report:?}");
        let sizes: Vec<(f64, f64)> = r.iter().filter_map(|(_, e)| match &e.kind {
            Kind::Insert(i) => match r.tables().blocks[&i.block].entities[0].kind {
                Kind::Circle { r, .. } => Some((i.pos.x, r)),
                _ => None,
            },
            _ => None,
        }).collect();
        assert_eq!(sizes, [1., 2., 3., 4., 5., 6., 7.].map(|n| ((n - 1.) * 100., n)), "{f:?}");
        let used: HashSet<LayerId> = r.iter().filter(|(_, e)| matches!(e.kind, Kind::Point { .. })).map(|(_, e)| e.props.layer).collect();
        assert_eq!(used.len(), 5, "{f:?}");
        // What is allowed stays, and of two that differ only in case the first.
        let changed = changed_names(&d, f);
        assert!(!changed.iter().any(|(a, _)| a == "A_B" || a == "a_b_2"), "{changed:?}");
    }
    assert!(changed_names(&sample(), Format::Dxf).is_empty() && changed_names(&d, Format::Jww).is_empty());
}

#[test]
fn a_file_keeps_its_unit() {
    let number = |g: &[(i32, String)], name: &str| g.iter().position(|x| x.1 == name).map(|i| g[i + 1].1.clone()).unwrap();
    let lines = "0=LINE 10=204321 20=-45678.123 11=204326.25 21=0.1";
    // Labels in the unit of the file, and in millimetres by a factor.
    let style = |k: f64| format!("0=TABLE 2=DIMSTYLE 0=DIMSTYLE 2=mm 144={k:?} 271=2 0=DIMSTYLE 2=Standard 271=2 0=ENDTAB");
    let dims = ["Standard", "mm"].map(|s| format!("0=DIMENSION 3={s} 70=0 10=0 20=7 13=0 23=0 14=5.25 24=0 50=0")).join(" ");
    for (code, k) in style::UNITS {
        let file = dxf(&[("HEADER", &format!("9=$INSUNITS 70={code} 9=$DIMSCALE 40=0.5 9=$LTSCALE 40=0.5")), ("TABLES", &style(k)), ("ENTITIES", &format!("{lines} {dims}"))]);
        let (d, r) = load_bytes(&file, None).unwrap();
        assert_eq!((r.unit_scale, d.settings().unit), (Some(k), code));
        assert!(matches!(d.iter().next().unwrap().1.kind, Kind::Line { a, .. } if (a.x / (204321.0 * k) - 1.0).abs() < 1e-14));
        let labels = |d: &Document| d.iter().filter_map(|(_, e)| if let Kind::Dimension(x) = &e.kind { Some(x.label()) } else { None }).collect::<Vec<_>>();
        let said = ["5.25".to_string(), d.settings().dim.format(5.25 * k)];
        assert_eq!(labels(&d), said, "{code}");
        // By way of our own format as well.
        let d = load_bytes(&save_bytes(&d, Format::Shaku).unwrap(), None).unwrap().0;
        is_consistent(&d, Format::Dxf);
        let g = groups(&d, Format::Dxf);
        let head = ["$INSUNITS", "$DIMSCALE", "$LTSCALE"].map(|n| number(&g, n));
        assert_eq!(head, [code.to_string().as_str(), "0.5", "0.5"]);
        // Those before are of the blocks with the pictures of the dimensions.
        let g = &g[g.iter().position(|x| x.1 == "ENTITIES").unwrap()..];
        let at = [10, 20, 11, 21].map(|c| of(g, |k| k == "LINE", c)[0]);
        assert_eq!(at, ["204321.0", "-45678.123", "204326.25", "0.1"], "{code}");
        assert_eq!(of(g, |k| k == "DIMENSION", 42), ["5.25", "5.25"]);
        let back = load_bytes(&save_bytes(&d, Format::Dxf).unwrap(), None).unwrap().0;
        assert_eq!(labels(&back), said, "{code}");
        // R12 has no place for it, so it gets what programs expect that do not ask.
        let r12 = load_bytes(&save_bytes(&d, Format::DxfR12).unwrap(), None).unwrap();
        assert!(r12.1.unit_scale.is_none() && matches!(r12.0.iter().next().unwrap().1.kind, Kind::Line { a, .. } if (a.x / (204321.0 * k) - 1.0).abs() < 1e-14));
    }
    // Without a unit nothing is turned into anything.
    for head in ["", "9=$INSUNITS 70=0", "9=$INSUNITS 70=4"] {
        let (d, r) = load_bytes(&dxf(&[("HEADER", head), ("ENTITIES", lines)]), None).unwrap();
        assert_eq!((r.unit_scale, d.settings().unit), (None, 0));
        let g = groups(&d, Format::Dxf);
        assert_eq!((number(&g, "$INSUNITS").as_str(), of(&g, |k| k == "LINE", 10)[0]), ("4", "204321.0"));
        assert!(!String::from_utf8(save_bytes(&d, Format::Shaku).unwrap()).unwrap().contains("\"unit\""));
    }
}

/// The same drawing in any unit: blocks, texts and sheets as well.
#[test]
fn every_object_survives_a_unit() {
    let mut sheets = with_layouts();
    sheets.tables_mut().blocks.insert("dot".into(), Arc::new(Block { entities: vec![Entity { props: Props::default(), kind: Kind::Circle { c: vec2(1., 0.), r: 2. } }], ..Block::default() }));
    sheets.add(Kind::Insert(Insert { sx: 3.0, sy: 3.0, ..Insert::new("dot", vec2(50., 60.)) }));
    for (mut d, (code, _)) in [sample(), sheets].iter().flat_map(|d| style::UNITS.map(|u| (d.snapshot(), u))) {
        d.tables_mut().settings.unit = code;
        d.tables_mut().settings.paper = (841.0, 594.0);
        is_consistent(&d, Format::Dxf);
        let (r, report) = load_bytes(&save_bytes(&d, Format::Dxf).unwrap(), None).unwrap();
        assert!(report.is_clean(), "{report:?}");
        assert!((r.settings().scale / d.settings().scale - 1.0).abs() < 1e-12 && (r.settings().paper.0 - 841.0).abs() < 1e-9);
        let (a, b): (Vec<_>, Vec<_>) = (d.everywhere().collect(), r.everywhere().collect());
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.0, y.0);
            close(&d, x.2, &r, y.2, 1e-6);
            match (&x.2.kind, &y.2.kind) {
                (Kind::Dimension(x), Kind::Dimension(y)) => assert_eq!(x.label(), y.label()),
                (Kind::Viewport(x), Kind::Viewport(y)) => assert!((x.scale - y.scale).abs() < 1e-9 && x.target.near(y.target, 1e-6)),
                (Kind::Insert(x), Kind::Insert(y)) => assert!((x.sx - y.sx).abs() < 1e-9 && x.attrs == y.attrs),
                _ => {}
            }
        }
    }
}

#[test]
fn pictures_of_dimensions_do_not_pile_up() {
    let first = save_bytes(&sample(), Format::Dxf).unwrap();
    let d = load_bytes(&first, None).unwrap().0;
    assert_eq!(d.tables().blocks.keys().map(|n| &**n).collect::<Vec<_>>(), ["機器"]);
    assert!(changed_names(&d, Format::Dxf).is_empty());
    // One that is used stays.
    let used = dxf(&[("BLOCKS", "0=BLOCK 2=*U1 10=0 20=0 0=POINT 10=1 20=1 0=ENDBLK 0=BLOCK 2=*U2 10=0 20=0 0=POINT 10=1 20=1 0=ENDBLK"), ("ENTITIES", "0=INSERT 2=*U1 10=0 20=0")]);
    let d = load_bytes(&used, None).unwrap().0;
    assert_eq!((d.len(), d.tables().blocks.keys().map(|n| &**n).collect::<Vec<_>>()), (1, vec!["*U1"]));
}

/// Otherwise a new dimension beside an old one says twice as much in a detail at 2:1.
#[test]
fn new_dimensions_match_those_in_the_file() {
    let vars = "9=$DIMSTYLE 2=Detail 9=$TEXTSIZE 40=7";
    let style = "0=TABLE 2=DIMSTYLE 0=DIMSTYLE 2=Other 140=9 144=3 0=DIMSTYLE 2=DETAIL 3=<>mm 40=1 41=3 42=0.5 44=2 140=4 142=1 144=0.5 147=1 271=1 0=ENDTAB";
    let old = "0=DIMENSION 3=Detail 70=0 10=0 20=7 13=0 23=0 14=100 24=0 50=0";
    let open = |head: &str, tables: &str| load_bytes(&dxf(&[("HEADER", head), ("TABLES", tables), ("ENTITIES", old)]), None).unwrap().0;
    let there = |d: &Document| d.iter().find_map(|(_, e)| if let Kind::Dimension(x) = &e.kind { Some(x.as_ref().clone()) } else { None }).unwrap();
    // The style alone, as other programs write it.
    let d = open(vars, style);
    let st = d.settings().dim_style();
    assert_eq!((st.factor, st.text_height, st.arrow_size, st.ext_offset, st.ext_beyond, st.text_gap), (0.5, 4.0, 3.0, 0.5, 2.0, 1.0));
    assert_eq!((st.decimals, st.arrow, st.suffix.as_str(), d.settings().text_height), (1, Arrow::Tick, "mm", 7.0));
    assert_eq!(st, there(&d).style);
    assert_eq!(Dimension::new(there(&d).kind, st).label(), "50mm");
    // AutoCAD repeats the style in the header, with what was changed since. That counts for new ones only.
    let d = open(&format!("{vars} 9=$DIMSCALE 40=2 9=$DIMTXT 40=5 9=$DIMLFAC 40=0.25 9=$DIMTSZ 40=0 9=$DIMDEC 70=3 9=$DIMPOST 1=R<>"), style);
    let st = d.settings().dim_style();
    assert_eq!((st.scale, st.factor, st.text_height, st.arrow_size, st.decimals, st.arrow), (2.0, 0.25, 5.0, 3.0, 3, Arrow::Filled));
    assert_eq!((st.prefix.as_str(), st.suffix.as_str(), d.settings().text_height), ("R", "", 3.5));
    assert_eq!((there(&d).style.factor, there(&d).style.text_height, there(&d).label().as_str()), (0.5, 4.0, "50mm"));
    // A scale that only the style knows: 1:1 for the drawing, so the sizes take it.
    let d = open(vars, &style.replace("40=1 ", "40=50 "));
    assert_eq!((d.settings().scale, d.settings().dim.text_height, d.settings().dim.arrow_size), (1.0, 200.0, 150.0));
    // Metres: 0.25 m high, and 100 m drawn still say 50.
    let d = open(&format!("{vars} 9=$INSUNITS 70=6 9=$DIMTXT 40=0.25"), style);
    let st = d.settings().dim_style();
    assert!((st.text_height * st.scale - 250.0).abs() < 1e-9 && (d.settings().text_height * d.settings().scale - 7000.0).abs() < 1e-9);
    assert_eq!(Dimension::new(there(&d).kind, st).label(), "50mm");
    // Nothing said, or nonsense.
    for head in ["", "9=$TEXTSIZE 40=0 9=$DIMTXT 40=0 9=$DIMLFAC 40=-2 9=$DIMPOST 1=."] {
        let d = open(head, "");
        assert_eq!((d.settings().text_height, &d.settings().dim), (3.0, &DimStyle::default()));
    }
}

#[test]
fn settings_of_dimensions_come_back() {
    let mut d = Document::new();
    d.tables_mut().settings.scale = 50.0;
    d.tables_mut().settings.text_height = 3.5;
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(1., 1.) });
    for arrow in [Arrow::Tick, Arrow::Filled] {
        let dim = DimStyle { text_height: 4.0, arrow_size: 2.0, arrow, ext_offset: 0.5, ext_beyond: 2.0, text_gap: 1.0, decimals: 1, factor: 0.5, prefix: "約".into(), ..DimStyle::default() };
        // One that differs from the rest keeps its own arrow.
        let other = if arrow == Arrow::Tick { Arrow::Filled } else { Arrow::Tick };
        let style = DimStyle { arrow: other, ..DimStyle { scale: 50.0, ..dim.clone() } };
        d.add(Kind::Dimension(Box::new(Dimension::aligned(Vec2::ZERO, vec2(100., 0.), vec2(0., 20.), style.clone()))));
        d.tables_mut().settings.dim = dim.clone();
        for unit in [0, 6] {
            d.tables_mut().settings.unit = unit;
            let (r, _) = load_bytes(&save_bytes(&d, Format::Dxf).unwrap(), None).unwrap();
            let s = r.settings();
            assert!((s.dim.factor - 0.5).abs() < 1e-12 && (s.text_height - 3.5).abs() < 1e-12);
            assert_eq!(DimStyle { factor: 0.5, ..s.dim.clone() }, dim);
            assert!(r.iter().any(|(_, e)| matches!(&e.kind, Kind::Dimension(x) if x.style.arrow == other)));
        }
        // R12 knows no number of decimals.
        let s = load_bytes(&save_bytes(&d, Format::DxfR12).unwrap(), None).unwrap().0.settings().clone();
        assert_eq!((DimStyle { decimals: 1, ..s.dim }, s.text_height), (dim, 3.5));
    }
}

#[test]
fn frozen_layers_stay_frozen() {
    let mut d = Document::new();
    let t = d.tables_mut();
    t.add_layer(Layer { frozen: true, color: Color::Aci(7), ..Layer::new("F") });
    t.add_layer(Layer { visible: false, ..Layer::new("OFF") });
    t.add_layer(Layer { visible: false, frozen: true, locked: true, ..Layer::new("ALL") });
    d.add(Kind::Line { a: Vec2::ZERO, b: vec2(1., 1.) });
    let state = |d: &Document| d.tables().layers.values().map(|l| (l.name.clone(), l.visible, l.frozen, l.locked)).collect::<Vec<_>>();
    for f in [Format::Dxf, Format::DxfR12, Format::Shaku] {
        assert_eq!(state(&load_bytes(&save_bytes(&d, f).unwrap(), None).unwrap().0), state(&d), "{f:?}");
    }
    for f in [Format::Dxf, Format::DxfR12] {
        let g = groups(&d, f);
        let at = g.iter().position(|(c, v)| *c == 2 && v == "F").unwrap();
        let of = |code: i32| g[at..].iter().find(|(c, _)| *c == code).unwrap().1.trim().to_string();
        assert_eq!((of(70), of(62)), ("1".into(), "7".into()), "{f:?}");
    }
    // JWW knows only hidden ones.
    let (r, _) = load_bytes(&save_bytes(&d, Format::Jww).unwrap(), None).unwrap();
    assert!(r.tables().layers.values().filter(|l| ["F", "OFF", "ALL"].iter().any(|n| l.name.ends_with(n))).all(|l| !l.visible));
    // Files of older versions do not say anything about it.
    let old = save_bytes(&Document::new(), Format::Shaku).unwrap();
    assert!(!String::from_utf8(old.clone()).unwrap().contains("\"frozen\""));
    assert!(load_bytes(&old, None).unwrap().0.tables().layers.values().all(|l| !l.frozen && l.visible));
}
