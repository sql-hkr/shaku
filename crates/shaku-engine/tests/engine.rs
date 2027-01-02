use shaku_core::*;
use shaku_engine::*;

fn run(script: &str) -> Session {
    let mut s = Session::default();
    s.script(script).unwrap_or_else(|e| panic!("{e}"));
    s
}
fn kinds(s: &Session) -> Vec<Kind> {
    s.doc.iter().map(|(_, e)| e.kind.clone()).collect()
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}
fn said(s: &Session, text: &str) -> bool {
    s.log.iter().any(|l| matches!(l, Line::Info(t) if t.contains(text)))
}

#[test]
fn every_text_is_translated() {
    let mut keys = vec![];
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let files = [src.to_string(), format!("{src}/cmd")].into_iter().flat_map(|d| std::fs::read_dir(d).unwrap()).map(|f| f.unwrap().path());
    let files = files.filter(|p| p.extension().is_some_and(|e| e == "rs") && !p.ends_with("i18n.rs"));
    for f in files.chain([format!("{src}/../../shaku-host/src/files.rs").into()]) {
        let s = std::fs::read_to_string(f).unwrap();
        keys.extend(i18n::literals(&s, "m!(\""));
        // Labels of options: the second text of `.key("X", "Label")`.
        for l in s.split(".key").skip(1) {
            let q: Vec<&str> = l.lines().next().unwrap().split('"').collect();
            if q.len() > 3 {
                keys.push(q[3].to_string());
            }
        }
    }
    keys.extend(COMMANDS.iter().map(|c| c.label.to_string()));
    keys.extend(fields::Field::ALL.iter().map(|f| f.label().to_string()));
    keys.extend(filter::KINDS.iter().map(|k| k.1.to_string()));
    keys.extend(Group::ALL.iter().map(|g| g.name().to_string()));
    keys.extend(snap::SnapKind::ALL.iter().map(|k| k.key().to_string()));
    keys.extend(shaku_symbols::Category::ALL.iter().map(|k| k.key().to_string()));
    let m = i18n::missing(keys);
    assert!(m.is_empty(), "{m:#?}");
}

#[test]
fn names_are_unique() {
    // The same key twice would mean that one of the translations is never seen.
    let ja = include_str!("../locales/ja.txt");
    let mut keys: Vec<&str> = ja.lines().filter_map(|l| Some(l.split_once(" = ")?.0)).collect();
    keys.sort();
    let twice: Vec<_> = keys.windows(2).filter(|w| w[0] == w[1]).collect();
    assert!(twice.is_empty(), "{twice:?}");
    let mut seen = std::collections::HashSet::new();
    for c in COMMANDS {
        for n in std::iter::once(&c.name).chain(c.alias) {
            assert!(seen.insert(n.to_uppercase()), "{n}");
        }
    }
    assert_eq!(find("線分").unwrap().name, "LINE");
    assert_eq!(find("co").unwrap().name, "COPY");
}

#[test]
fn drawing() {
    let s = run("LINE 0,0 100,0 @0,50 C\nCIRCLE 0,0 D 50\nCIRCLE 3P 10,0 0,10 -10,0\nARC 0,0 5,5 10,0\nRECTANG 0,0 @20,10\nPOLYGON 6 0,0 C 10\nELLIPSE C 0,0 20,0 5\nSPLINE 0,0 10,10 20,0\nPOINT 1,1 2,2");
    let k = kinds(&s);
    assert_eq!(k.len(), 12);
    assert_eq!(k[2], Kind::Line { a: vec2(100., 50.), b: vec2(0., 0.) });
    assert_eq!(k[3], Kind::Circle { c: vec2(0., 0.), r: 25. });
    assert!(matches!(k[4], Kind::Circle { r, .. } if close(r, 10.)));
    // Across flats 20, one side at the bottom.
    let b = k[7].bbox();
    assert!(close(b.min.y, -10.0) && close(b.max.y, 10.0));
}

#[test]
fn polyline_arcs_are_smooth() {
    let s = run("PLINE 0,0 10,0 A 10,10 L 0,10 C");
    let Kind::Polyline(p) = &kinds(&s)[0] else { panic!() };
    assert!(p.closed && p.verts.len() == 4);
    assert!(close(p.verts[1].bulge, 1.0));
}

#[test]
fn modifying() {
    let s = run("LINE 0,0 10,0\nCOPY ALL _ 0,0 0,10 0,20\nMOVE L _ 0,0 5,0\nROTATE #1 _ 0,0 90\nSCALE #2 _ 0,10 2");
    let k = kinds(&s);
    assert!(matches!(k[0], Kind::Line { b, .. } if b.near(vec2(0., 10.), 1e-9)));
    assert_eq!(k[1], Kind::Line { a: vec2(0., 10.), b: vec2(20., 10.) });
    assert_eq!(k[2], Kind::Line { a: vec2(5., 20.), b: vec2(15., 20.) });

    let s = run("LINE 0,0 100,0\nLINE 50,-10 50,10\nTRIM 80,0\nOFFSET 5 #1 20,3\nEXTEND 48,5");
    let k = kinds(&s);
    assert_eq!(k[0], Kind::Line { a: vec2(0., 0.), b: vec2(50., 0.) });
    assert_eq!(k.len(), 3);

    let s = run("LINE 0,0 10,0 10,10\nFILLET R 2 #1 #2\nMIRROR ALL _ 0,0 0,1 Y");
    assert_eq!(s.doc.len(), 3);
    assert!(close(s.doc.extents().min.x, -10.0) && close(s.doc.extents().max.x, 0.0));

    let s = run("CIRCLE 10,0 1\nARRAY ALL _ P 0,0 6 360 Y\nARRAY #1 _ R 2 3 7 5");
    assert_eq!(s.doc.len(), 6 + 5);

    let s = run("RECTANG 0,0 10,10\nSTRETCH 5,-5 15,15 0,0 5,0\nEXPLODE ALL _\nJOIN ALL _");
    assert_eq!(s.doc.len(), 1);
    assert!(close(edit::area(&kinds(&s)[0]).unwrap().0, 150.0));
}

#[test]
fn sizes_one_types_are_drawing_units() {
    let hatches = |s: &Session| {
        let scale = |k| if let Kind::Hatch(Hatch { fill: HatchFill::Pattern { scale, .. }, .. }) = k { Some(scale) } else { None };
        kinds(s).into_iter().filter_map(scale).map(|x| x.round()).collect::<Vec<_>>()
    };
    let mut s = run("DWGSCALE 100\nRECTANG 0,0 9000,6000\nHATCH 5,5\nHATCH P ANSI31 250 0 5,5\nHATCH 5,5\nTEXTSIZE 250\nTEXT 0,0 _ 0 a\nLTSCALE 50");
    // The first one fits the drawing by itself, the last one is like the one before.
    assert_eq!(hatches(&s), [100., 250., 250.]);
    assert!(matches!(&kinds(&s)[4], Kind::Text(t) if close(t.height, 250.)));
    // Files keep what it is on paper.
    let d = s.doc.settings();
    assert!(close(d.text_height, 2.5) && close(d.ltscale, 0.5));
    // What is asked for again shows drawing units too, and Enter changes nothing.
    s.script("TEXTSIZE _\nLTSCALE _\nHATCHEDIT #3 _ NET _ 0").unwrap();
    let d = s.doc.settings();
    assert!(close(d.text_height, 2.5) && close(d.ltscale, 0.5));
    assert_eq!(hatches(&s), [100., 250., 250.]);
    // Another scale takes along what comes next, and not what is there.
    s.script("DWGSCALE 50\nHATCH 5,5\nTEXT 0,0 _ 0 a").unwrap();
    assert_eq!(hatches(&s), [100., 250., 250., 125.]);
    assert!(matches!(kinds(&s).last(), Some(Kind::Text(t)) if close(t.height, 125.)));

    // 5 on paper: 250 up and down, and 2 on paper beyond the ends.
    for size in ["", "S 5"] {
        let b = run(&format!("DWGSCALE 100\nBREAKLINE {size} 0,0 9000,0")).doc.extents();
        assert!(at(b.min, -200., -250.) && at(b.max, 9200., 250.), "{b:?}");
    }
}

#[test]
fn corners_and_joints_become_what_one_expects() {
    // The last object, on the layer of the two lines or, if they differ, on the current one.
    let layer = |second: &str, now: &str, cmd: &str| {
        let s = run(&format!("LAYER M a\nLINE 0,0 10,0 _\nLAYER M {second}\nLINE 10,0 10,10 _\nLAYER M {now}\n{cmd} #1 #2"));
        let (_, e) = s.doc.iter().last().unwrap();
        assert_eq!(s.doc.len(), 3);
        s.doc.tables().layer(e.props.layer).name.to_string()
    };
    for cmd in ["FILLET R 2", "CHAMFER D 2 2"] {
        assert_eq!(layer("a", "c", cmd), "a");
        assert_eq!(layer("b", "b", cmd), "b");
        assert_eq!(layer("b", "a", cmd), "a");
        assert_eq!(layer("b", "c", cmd), "c");
    }

    let s = run("LINE 0,0 5,0 _\nLINE 7,0 9,0 _\nJOIN ALL _");
    assert_eq!(kinds(&s), [Kind::Line { a: vec2(0., 0.), b: vec2(9., 0.) }]);
    let quarters = "ARC C 0,0 10,0 A 90\nARC C 0,0 0,10 A 90\nARC C 0,0 -10,0 A 90\nARC C 0,0 0,-10 A 90\nJOIN ALL _";
    let k = kinds(&run(quarters));
    assert!(matches!(k[..], [Kind::Circle { c, r }] if at(c, 0., 0.) && close(r, 10.)), "{k:?}");
    // Parallels and lines with a corner apart stay as they are.
    assert!(Session::default().script("LINE 0,0 5,0 _\nLINE 7,1 9,1 _\nJOIN ALL _").is_err());
}

#[test]
fn annotations() {
    let s = run("TEXT J M 10,10 5 0 \"図面 A\"\nDIMLINEAR 0,0 100,30 50,60\nDIMCONTINUE 150,0\nLINE 0,0 50,0\nLINE 0,0 0,50\nDIMANGULAR #4 #5 20,20\nLEADER 0,0 10,10 _ \"note\"\nFRAME \"題\" \"D-1\" _");
    let labels: Vec<String> = kinds(&s).iter().filter_map(|k| if let Kind::Dimension(d) = k { Some(d.label()) } else { None }).collect();
    assert_eq!(labels, ["100", "50", "90°"]);
}

#[test]
fn hatch_and_area() {
    let s = run("RECTANG 0,0 100,100\nCIRCLE 50,50 10\nHATCH P NET 2 0 5,5\nAREA 5,5");
    let Kind::Hatch(h) = kinds(&s)[2].clone() else { panic!() };
    assert_eq!(h.loops.len(), 2);
    assert!(said(&s, "9685.84"), "{:?}", s.log);
}

#[test]
fn layers_blocks_and_settings() {
    let s = run("LAYER M 壁 C 赤 壁 LT CENTER 壁 LW 0.5 壁\nLINE 0,0 5,0\nBLOCK door 0,0 ALL _\nINSERT door 10,0 2 2 90\nDWGSCALE 50\nPAPER A2\nCHPROP L _ C 3\nLAYER S 0\nPURGE");
    let l = s.doc.tables().layer(s.doc.tables().layer_by_name("壁").unwrap());
    assert_eq!((l.color, &*l.linetype, l.weight), (Color::Aci(1), "CENTER", Some(50)));
    assert_eq!((s.doc.settings().scale, s.doc.settings().paper), (50.0, (594.0, 420.0)));
    assert!(s.doc.extents().max.near(vec2(10., 10.), 1e-6));
    assert!(s.doc.tables().blocks.contains_key("door"));
}

#[test]
fn schematics() {
    let mut s = run("LADDER 0,0 100 20 2 1\nSYMBOL SEQ_PB_A 20,-20\nSYMBOL SEQ_COIL T MC1 80,-20\nSYMBOL SEQ_A T MC1 20,-40\nSYMBOL SEQ_PL 80,-40\nWIRENUM 1\nCOILREF\nPARTS 0,-80");
    // An L-shaped wire between two rungs gets a dot at each end.
    s.script("WIRE 50,-20 50,-40").unwrap();
    let dots = kinds(&s).iter().filter(|k| matches!(k, Kind::Insert(i) if &*i.block == "JUNCTION")).count();
    assert_eq!(dots, 2);
    let s = run("PIPE S 50A M D 0,0 1000,0 1000,800\nPIPE M S 0,-500 900,-500");
    assert!(s.doc.len() > 3);
    // Every symbol can be placed.
    let mut s = Session::default();
    for x in shaku_symbols::LIBRARY {
        s.script(&format!("SYMBOL {} 0,0", x.id)).unwrap();
    }
    assert_eq!(s.doc.len(), shaku_symbols::LIBRARY.len());
}

#[test]
fn one_command_is_one_undo() {
    let mut s = run("LINE 0,0 10,0 10,10 0,10\nCIRCLE 0,0 5");
    s.submit("U");
    assert_eq!(s.doc.len(), 3);
    s.submit("U");
    assert_eq!(s.doc.len(), 0);
    s.submit("REDO");
    assert_eq!(s.doc.len(), 3);
}

#[test]
fn steps_back_and_escape() {
    let mut s = Session::default();
    for w in ["L", "0,0", "10,0", "20,0", "U"] {
        s.submit(w);
    }
    assert_eq!(s.doc.len(), 1);
    s.submit("10,5");
    assert_eq!(s.doc.len(), 2);
    // Escape keeps finished pieces of a line but nothing of a half move.
    s.cancel();
    assert_eq!(s.doc.len(), 2);
    let r = s.doc.revision();
    for w in ["M", "ALL", "", "0,0"] {
        s.submit(w);
    }
    s.cancel();
    assert_eq!(s.doc.revision(), r);
}

#[test]
fn previews_leave_no_trace() {
    let mut s = run("LINE 0,0 10,0\nLINE 5,-5 5,5");
    for w in ["COPY", "ALL", "", "0,0", "0,10"] {
        s.submit(w);
    }
    let r = s.doc.revision();
    let p = s.preview(vec2(0., 20.));
    assert_eq!((p.shown.len(), p.hidden.len()), (2, 2));
    assert_eq!((s.doc.revision(), s.doc.len()), (r, 4));
    s.cancel();
    s.submit("TRIM");
    s.aperture = Some(1.0);
    let p = s.preview(vec2(8., 0.));
    assert!(p.hidden.contains(&1));
    assert_eq!(p.shown[0].kind, Kind::Line { a: vec2(0., 0.), b: vec2(5., 0.) });
    // New layers and blocks exist only in the preview.
    s.cancel();
    s.submit("SYMBOL");
    s.submit("SEQ_COIL");
    assert!(!s.preview(vec2(50., 50.)).shown.is_empty());
    s.cancel();
    assert!(s.doc.tables().blocks.is_empty());
}

#[test]
fn preselection_and_tracking() {
    let mut s = run("LINE 0,0 10,0");
    s.toggle(&[1], true);
    s.submit("E");
    assert!(s.doc.is_empty() && s.command().is_none());
    s.env.ortho = true;
    s.aperture = Some(0.5);
    s.submit("L");
    s.click(vec2(0., 0.));
    assert_eq!(s.track(vec2(7., 2.)).0, vec2(7., 0.));
    s.cursor = Some(vec2(7., 0.));
    s.submit("25");
    s.enter();
    assert_eq!(kinds(&s)[0], Kind::Line { a: vec2(0., 0.), b: vec2(25., 0.) });
}

#[test]
fn displacements_and_arrays_as_in_autocad() {
    let centres = |t: &str| {
        let c = |k: &Kind| if let Kind::Circle { c, .. } = k { Some(*c) } else { None };
        kinds(&run(t)).iter().filter_map(c).collect::<Vec<_>>()
    };
    let same = |t: &str, want: &[(f64, f64)]| {
        let c = centres(t);
        assert!(c.len() == want.len() && want.iter().all(|w| c.iter().any(|c| c.near(vec2(w.0, w.1), 1e-9))), "{t}: {c:?}");
    };
    let wrong = |t: &str| Session::default().script(t).unwrap_err();

    // Enter at the target: the base point is the way to go.
    same("CIRCLE 0,0 1\nCOPY #1 _ 2,3 _", &[(0., 0.), (2., 3.)]);
    same("CIRCLE 1,1 1\nMOVE #1 _ 2,3 _", &[(3., 4.)]);
    same("CIRCLE 1,1 1\nCOPY #1 _ 0,0 2,3 4,0 _", &[(1., 1.), (3., 4.), (5., 1.)]);
    same("CIRCLE 1,1 1\nBLOCK b 0,0 #1 _\nINSERT b 10,0 1 1 0\nNCOPY 12,1 _ 2,3 _", &[(13., 4.)]);
    assert_eq!(run("RECTANG 0,0 10,10\nSTRETCH 5,-5 15,15 5,0 _").doc.extents().max, vec2(15., 10.));
    // A script that only leaves the target out has made a mistake.
    for c in ["COPY", "MOVE"] {
        assert!(wrong(&format!("CIRCLE 0,0 1\n{c} #1 _ 2,3")).contains("Incomplete"));
    }
    assert!(wrong("CIRCLE 0,0 1\nCOPY #1 _ 0,0 _").contains("on one another"));
    // Once more on another object it goes the same way, although the base point lay on the first.
    same("CIRCLE 2,3 1\nCIRCLE 50,50 1\nMOVE #1 _ 2,3 _\nAGAIN #2 _", &[(4., 6.), (52., 53.)]);

    // Two points are a cell: 20 to the right and 10 up, or down.
    same("CIRCLE 0,0 1\nARRAY #1 _ R 2 2 0,0 20,10", &[(0., 0.), (20., 0.), (0., 10.), (20., 10.)]);
    same("CIRCLE 0,0 1\nARRAY #1 _ R 2 2 5,5 25,-5", &[(0., 0.), (20., 0.), (0., -10.), (20., -10.)]);
    assert!(wrong("CIRCLE 0,0 1\nARRAY #1 _ R 2 2 0 10").contains("on one another"));

    // The angle between the items: for a given number, and as many as fit.
    same("CIRCLE 5,0 1\nARRAY #1 _ P 0,0 3 0 90 Y", &[(5., 0.), (0., 5.), (-5., 0.)]);
    same("CIRCLE 5,0 1\nARRAY #1 _ P 0,0 _ 360 90 Y", &[(5., 0.), (0., 5.), (-5., 0.), (0., -5.)]);
    same("CIRCLE 5,0 1\nARRAY #1 _ P 0,0 _ -180 90 Y", &[(5., 0.), (0., -5.), (-5., 0.)]);
    for (t, why) in [("4 0 0", "on one another"), ("5 0 90", "on one another"), ("3 720", "on one another"), ("_ 80 90", "No copy"), ("_ 0 90", "No copy")] {
        assert!(wrong(&format!("CIRCLE 5,0 1\nARRAY #1 _ P 0,0 {t} Y")).contains(why), "{t}");
    }

    // Not turned, the start of a line goes round and not its middle, or else the base point.
    let second = |t: &str| kinds(&run(t))[1].clone();
    assert!(matches!(second("LINE 5,0 9,0\nARRAY #1 _ P 0,0 4 360 N"), Kind::Line { a, b } if at(a, 0., 5.) && at(b, 4., 5.)));
    assert!(matches!(second("LINE 5,0 9,0\nARRAY #1 _ P B 9,0 0,0 4 360 N"), Kind::Line { a, b } if at(a, -4., 9.) && at(b, 0., 9.)));
}

#[test]
fn a_typed_snap_is_taken_or_refused() {
    let last = |t: &str| if let Some(Kind::Line { a, b }) = kinds(&run(t)).pop() { (a, b) } else { panic!("{t}") };
    assert!(last("LINE 0,0 10,0 _\nLINE 20,20 END 9,0.5 _").1.near(vec2(10., 0.), 1e-9));
    // On an object it may be further away. From 0,10 the tangents of this circle touch it at ±4.33,2.5.
    assert!(last("LINE 0,0 100,0 _\nLINE 20,20 END 70,0 _").1.near(vec2(100., 0.), 1e-9));
    assert!(last("LINE 0,0 100,0 _\nLINE 20,20 PER 70,0 _").1.near(vec2(20., 0.), 1e-9));
    assert!(last("CIRCLE 0,0 5\nLINE CEN 0,5 20,20 _").0.near(vec2(0., 0.), 1e-9));
    assert!(last("CIRCLE 0,0 5\nLINE 0,10 TAN 5,0 _").1.near(vec2(75f64.sqrt() / 2., 2.5), 1e-9));
    assert!(last("LINE 0,0 10,0 _\nLINE M2P END 1,0 END 9,0 5,5 _").0.near(vec2(5., 0.), 1e-9));
    // Typed coordinates go before the snaps that are always on.
    assert!(last("LINE 0,0 10,0 _\nLINE 20,20 9,0.5 _").1.near(vec2(9., 0.5), 1e-9));

    let wrong = |t: &str| Session::default().script(t).unwrap_err();
    assert!(wrong("LINE END 50,50 60,60 _").contains("Endpoint"));
    assert!(wrong("LINE 0,0 10,0 _\nLINE CEN 5,0 20,20 _").contains("Center"));
    assert!(wrong("CIRCLE 0,0 5\nLINE TAN 5,0 20,20 _").contains("Tangent need"));

    // In the window the question stays, and the next point is an ordinary one again.
    let mut s = run("CIRCLE 0,0 5");
    for w in ["LINE", "0,10", "END", "50,50"] {
        s.submit(w);
    }
    assert!(matches!(s.log.last(), Some(Line::Error(_))) && s.command().is_some());
    s.submit("CEN");
    assert!(s.aim(vec2(5., 0.)).p.near(vec2(0., 0.), 1e-9));
    s.click(vec2(50., 50.));
    assert!(matches!(s.log.last(), Some(Line::Error(_))) && s.doc.len() == 1);
    s.click(vec2(50., 50.));
    s.enter();
    assert_eq!(kinds(&s)[1], Kind::Line { a: vec2(0., 10.), b: vec2(50., 50.) });
}

#[test]
fn script_errors_name_the_line() {
    let mut s = Session::default();
    let e = s.script("LINE 0,0 10,0\nCIRCLE 0,0 abc\nLINE 0,0 1,1").unwrap_err();
    assert!(e.contains('2') && e.contains("abc"), "{e}");
    assert_eq!(s.doc.len(), 1);
    assert!(s.script("CIRCLE 0,0").is_err());
    assert!(s.script("CIRCLE 0,0 5 6").is_err());
    assert!(s.script("NOPE").is_err());
    assert!(s.command().is_none());
}

/// Any input in any order must never panic.
#[test]
fn nonsense_does_not_panic() {
    let words = [
        "", "0,0", "10,10", "@5<30", "3", "-2", "0", "ALL", "L", "Y", "N", "C", "R", "P", "T", "S", "A", "U", "#1", "#2", "1e300",
        "1e300,1e300", "D", "赤", "50A", "_", "W", "O", "\"",
    ];
    let mut x = 7u32;
    let mut next = |n: usize| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        (x >> 8) as usize % n
    };
    let start = "LINE 0,0 10,0\nCIRCLE 5,5 3\nRECTANG 0,0 20,20";
    let mut s = run(start);
    for round in 0..40000 {
        if round % 40 == 0 {
            s = run(start);
        }
        s.submit(COMMANDS[next(COMMANDS.len())].name);
        for _ in 0..next(9) {
            s.submit(words[next(words.len())]);
            s.preview(vec2(next(30) as f64, next(30) as f64));
        }
        if next(2) == 0 {
            s.cancel();
        }
    }
}

#[test]
fn atomic_scripts() {
    let mut s = run("LINE 0,0 10,0");
    let r = s.doc.revision();
    assert!(s.script_atomic("x", "ERASE ALL _\nLAYER M a\nNOPE").is_err());
    assert_eq!((s.doc.revision(), s.doc.len(), s.doc.tables().layers.len()), (r, 1, 1));
    s.script_atomic("x", "MOVE #1 _ 0,0 0,5\nLAYER M a\nCIRCLE 0,0 1\nUNDO\nCIRCLE 0,0 2").unwrap();
    assert_eq!(s.doc.len(), 2);
    s.undo();
    assert_eq!((s.doc.len(), s.doc.tables().layers.len()), (1, 1));
    assert_eq!(kinds(&s)[0], Kind::Line { a: vec2(0., 0.), b: vec2(10., 0.) });
    s.redo();
    assert_eq!((s.doc.len(), s.doc.tables().layers.len()), (2, 2));
}

#[test]
fn clipboard_carries_layers_and_blocks() {
    let mut a = run("LAYER M walls\nSYMBOL SEQ_COIL T MC1 100,100\nLINE 0,0 10,0\nCOPYCLIP ALL _");
    let mut b = run("LAYER M other");
    b.env.clip = a.env.clip.take();
    b.script("PASTECLIP 0,0").unwrap();
    assert_eq!(b.doc.len(), 2);
    assert!(b.doc.tables().blocks.contains_key("SEQ_COIL") && b.doc.tables().layer_by_name("walls").is_some());
    assert!(b.doc.extents().min.near(vec2(0., 0.), 1e-9));
}

#[test]
fn clipboard_carries_pictures() {
    let mut a = Session::default();
    let pic = |data: &[u8]| Picture { name: "plan.bmp".into(), data: std::sync::Arc::new(Blob(data.to_vec())) };
    let image = |x: f64| {
        let i = Image { pos: vec2(x, 0.), width: 40., height: 30., rotation: 0., file: "plan.bmp".into(), extra: String::new(), label: 3., tilt: 0. };
        Kind::Image(i)
    };
    a.edit("x", |d| {
        d.tables_mut().pictures.files.push(pic(b"one"));
        d.add(image(0.));
    });
    a.script("COPYCLIP ALL _").unwrap();
    let mut b = Session::default();
    b.edit("x", |d| {
        d.tables_mut().pictures.files.push(pic(b"other"));
        d.add(image(100.));
    });
    b.env.clip = a.env.clip.take();
    b.script("PASTECLIP 0,0").unwrap();
    let data: Vec<Vec<u8>> = b.doc.images().map(|i| b.doc.tables().pictures.get(&i.file).unwrap().data.0.clone()).collect();
    assert_eq!(data, [b"other".to_vec(), b"one".to_vec()], "pictures of the same name stay apart");
}

#[test]
fn a_new_scale_leaves_texts_alone_and_says_so() {
    let s = run("TEXT 0,0 5 0 a\nDWGSCALE 50");
    assert!(s.log.iter().any(|l| matches!(l, Line::Info(t) if t.starts_with("1 texts keep"))));
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Text(t) if t.height == 5.)));
}

#[test]
fn the_last_command_can_be_adjusted() {
    let value = |s: &Session, n: usize| s.adjustable().unwrap().1[n].value.clone();
    let mut s = run("LINE 0,0 100,0 100,50");
    assert_eq!((value(&s, 0), value(&s, 1), value(&s, 2)), (Value::Point(Vec2::ZERO), Value::Polar(100., 0.), Value::Polar(50., 90.)));
    // Longer; the third point stays where it was given.
    assert!(s.adjust(1, Value::Polar(120., 0.)));
    assert_eq!(kinds(&s), [Kind::Line { a: Vec2::ZERO, b: vec2(120., 0.) }, Kind::Line { a: vec2(120., 0.), b: vec2(100., 50.) }]);
    assert_eq!(s.doc.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 2], "numbers stay");
    s.undo();
    assert!(s.doc.is_empty(), "one step");
    assert!(s.adjustable().is_none());

    // The chosen objects and an accepted default.
    s.script("RECTANG 0,0 10,10\nOFFSET _ #1 5,5").unwrap_err();
    s.script("RECTANG 20,0 30,10\nCIRCLE 0,0 5\nARRAY ALL _ R 2 3 50 40").unwrap();
    let n = s.doc.len();
    let at = |s: &Session, m: &str| s.adjustable().unwrap().1.iter().find(|a| a.msg.to_string().to_lowercase().contains(m)).unwrap().index;
    let i = at(&s, "columns");
    assert!(s.adjust(i, Value::Num(4.)));
    assert_eq!(s.doc.len(), n / 6 * 8);

    // Something that cannot be done changes nothing at all.
    let (before, rev) = (kinds(&s), s.doc.revision());
    assert!(!s.adjust(i, Value::Num(1e9)));
    assert_eq!((kinds(&s), s.doc.revision()), (before, rev));
    assert!(matches!(s.log.last(), Some(Line::Error(_))));
    assert!(s.adjustable().is_some());

    // Closed by any other change, by settings and by looking around.
    s.edit("x", |d| d.add(Kind::Point { p: Vec2::ZERO }));
    assert!(s.adjustable().is_none());
    s.script("CIRCLE 0,0 9").unwrap();
    s.script("DIST 0,0 1,1").unwrap();
    assert!(s.adjustable().is_none());
}

#[test]
fn adjusting_other_kinds_of_answers() {
    let mut s = run("LINE 0,0 10,0\nMIRROR ALL _ 0,5 10,5 _");
    let last = |s: &Session| s.adjustable().unwrap().1.last().unwrap().clone();
    assert_eq!((s.doc.len(), last(&s).value), (2, Value::Yes(false)));
    assert!(s.adjust(last(&s).index, Value::Yes(true)));
    assert_eq!(kinds(&s), [Kind::Line { a: vec2(0., 10.), b: vec2(10., 10.) }]);
    s.script("RECTANG 100,100 130,120").unwrap();
    assert_eq!(last(&s).value, Value::Size(vec2(30., 20.)));
    assert!(s.adjust(last(&s).index, Value::Size(vec2(40., 40.))));
    assert!(s.doc.extents().max.near(vec2(140., 140.), 1e-9));
    s.script("TEXT 0,0 5 0 abc").unwrap();
    assert_eq!(last(&s).value, Value::Text("abc".into()));
    assert!(s.adjust(last(&s).index, Value::Text("xyz".into())));
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Text(t) if t.content == "xyz")));
    // Ended with Escape after something was drawn.
    s.submit("COPY");
    for w in ["ALL", "", "0,0", "0,500"] {
        s.submit(w);
    }
    s.cancel();
    let n = s.doc.len();
    assert_eq!(last(&s).value, Value::Polar(500., 90.));
    assert!(s.adjust(last(&s).index, Value::Polar(700., 90.)));
    assert_eq!(s.doc.len(), n);
    assert!(s.doc.extents().max.y > 800.);
}

#[test]
fn choosing_by_what_objects_are() {
    let mut s = run("LAYER M a\nLINE 0,0 10,0\nLINE 0,5 10,5\nCIRCLE 0,0 3\nLAYER M b\nLINE 0,9 10,9\nTEXT 0,0 5 0 x\nTEXT 0,0 7 0 y\nSYMBOL SEQ_A 50,50\nSYMBOL SEQ_B 80,50\nLAYER M c\nLINE 0,20 10,20\nLAYER LO c");
    let sel = |s: &Session| s.selection.iter().copied().collect::<Vec<_>>();
    s.script("SELECTSIMILAR #1").unwrap();
    assert_eq!(sel(&s), [1, 2]);
    s.script("SELECTSIMILAR #7").unwrap();
    assert_eq!(sel(&s), [7], "another block is not similar");
    s.script("QSELECT K line,CIRCLE LA a").unwrap();
    assert_eq!(sel(&s), [1, 2, 3]);
    s.script("QSELECT K TEXT H 7").unwrap();
    assert_eq!(sel(&s), [6]);
    s.script("QSELECT B seq_b").unwrap();
    assert_eq!(sel(&s), [8]);
    s.script("QSELECT K LINE").unwrap();
    assert_eq!(sel(&s), [1, 2, 4], "not the locked one");
    s.script("SELECTINVERT #1 #2").unwrap();
    assert_eq!(sel(&s), [3, 4, 5, 6, 7, 8]);
    s.script("ERASE #1 SIM").unwrap();
    assert_eq!(s.doc.len(), 7);
    s.script("QSELECT").unwrap_err();
    s.script("QSELECT K NOPE").unwrap_err();
    let f = filter::Filter { kinds: vec![7], ..Default::default() };
    s.selection.clear();
    s.selection.insert(3);
    assert_eq!(s.select_by(&f, filter::How::Add), 2);
    assert_eq!(sel(&s), [3, 5, 6]);
    s.select_by(&f, filter::How::Remove);
    assert_eq!(sel(&s), [3]);
}

#[test]
fn finding_and_replacing() {
    let mut s = run("TEXT 0,0 5 0 \"Room ROOM 1\"\nTEXT 0,9 5 0 none\nDIMLINEAR 0,0 10,0 T \"<> room\" 5,5\nSYMBOL SEQ_COIL T MC1 50,50\nLAYER M x\nTEXT 0,20 5 0 Room\nLAYER LO x");
    let any = find::Search { what: "room".into(), exact: false };
    let f = find::find(&s.doc, &any, None);
    assert_eq!((f.hits.len(), f.locked, f.blocks), (2, 1, 0));
    assert_eq!(f.hits[1].place, find::Place::Dimension);
    let n = s.edit("FIND", |d| find::replace(d, &any, "Raum", &f.hits));
    assert_eq!(n, 2);
    let text = |s: &Session| kinds(s).iter().find_map(|k| if let Kind::Text(t) = k { Some(t.content.clone()) } else { None }).unwrap();
    assert_eq!(text(&s), "Raum Raum 1");
    s.undo();
    assert_eq!(text(&s), "Room ROOM 1");
    // As a command, case counts; attributes too.
    s.script("FIND MC1 MC20\nFIND ROOM _").unwrap();
    assert_eq!(s.selection.len(), 1);
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Insert(i) if i.attr("TAG") == Some("MC20"))));
    // A text never becomes empty.
    let all = find::Search { what: "none".into(), exact: true };
    let f = find::find(&s.doc, &all, None);
    assert_eq!(find::replace(&mut s.doc, &all, "", &f.hits), 0);
    // Letters whose small form is longer.
    assert!(find::Search { what: "İx".into(), exact: false }.is_in("aİX"));
}

#[test]
fn layers_by_pointing() {
    let mut s = run("LAYER M a\nLINE 0,0 10,0\nLAYER M b\nLINE 0,5 10,5\nLAYER M c\nLINE 0,9 10,9\nLAYER OFF 0");
    let seen = |s: &Session| s.doc.tables().layers.values().filter(|l| l.visible).map(|l| l.name.clone()).collect::<Vec<_>>();
    s.script("LAYISO #1 #2").unwrap();
    assert_eq!(seen(&s), ["a", "b"]);
    assert_eq!(s.doc.tables().layer(s.doc.tables().current_layer).name, "a");
    s.script("LAYISO #1").unwrap();
    assert_eq!(seen(&s), ["a"]);
    s.script("LAYUNISO").unwrap();
    assert_eq!(seen(&s), ["a", "b", "c"], "layer 0 was hidden before and stays so");
    s.script("LAYUNISO").unwrap_err();
    s.script("LAYOFF #2\nLAYLOCK #1\nLAYMCUR #3").unwrap();
    assert_eq!(seen(&s), ["a", "c"]);
    assert!(s.doc.tables().layer(s.doc.get(1).unwrap().props.layer).locked);
    s.script("LAYULK #1").unwrap();
    assert!(!s.doc.tables().layer(s.doc.get(1).unwrap().props.layer).locked);
    assert_eq!(s.doc.tables().layer(s.doc.tables().current_layer).name, "c");
}

#[test]
fn the_current_layer_is_on() {
    // Which one is current, whether A is on, and its color.
    let state = |script: &str| {
        let s = run(&format!("LAYER N A\nLAYER OFF A\n{script}"));
        let t = s.doc.tables();
        let a = t.layer(t.layer_by_name("A").unwrap());
        (t.layer(t.current_layer).name.clone(), a.visible, a.color)
    };
    let is = |now: &str, on: bool, c: u8| (now.to_string(), on, Color::Aci(c));
    assert_eq!(state(""), is("0", false, 7));
    assert_eq!(state("LAYER S A"), is("A", true, 7));
    assert_eq!(state("LAYER M A"), is("A", true, 7));
    assert_eq!(state("LAYER N A"), is("0", false, 7));
    assert_eq!(state("LAYER C 1 A"), is("0", true, 1));
    assert_eq!(state("LAYER ON A C -1 A"), is("0", false, 1));
    assert_eq!(state("LAYER C －赤 A"), is("0", false, 1));
    // Object 1 is on A. Chosen by its number, it makes its layer current.
    let on_a = "LAYER S A\nLINE 0,0 5,0\nLAYER S 0\nLAYER OFF A\n";
    assert_eq!(state(&format!("{on_a}LAYISO #1")), is("A", true, 7));
    let s = run("LAYER N A\nLAYER OFF A\nLAYER S A\nLINE 0,0 5,0");
    assert!(s.doc.is_visible(1, s.doc.get(1).unwrap()));

    // Turned off afterwards it stays off, and one is told.
    for off in ["LAYER OFF A", "LAYER C -1 A", "LAYOFF #1"] {
        let s = run(&format!("LAYER M A\nLINE 0,0 5,0\n{off}"));
        assert!(said(&s, "The current layer is hidden now"), "{off}");
    }
    for other in ["LAYER OFF A", "LAYER OFF 0 C 1 A"] {
        let s = run(&format!("LAYER N A\n{other}"));
        assert_eq!(said(&s, "The current layer is hidden now"), other.contains("OFF 0"), "{other}");
    }
    let mut s = run("LAYER M A");
    for no in ["LAYER C - A", "LAYER C --1 A", "LAYER C -BYLAYER A", "LAYER C -256 A"] {
        assert!(s.script(no).is_err(), "{no}");
        s.cancel();
    }
}

#[test]
fn off_is_not_frozen() {
    // One line each on 0, a (off), b (frozen), c (locked).
    let start = "LINE 0,0 10,0\nLAYER M a\nLINE 0,5 10,5\nLAYER M b\nLINE 0,9 10,9\nLAYER M c\nLINE 0,12 10,12\nLAYER S 0\nLAYER OFF a\nLAYER F b\nLAYER LO c\n";
    // Of a, b and d, which is as it was made: is it on, is it frozen.
    let state = |script: &str| {
        let s = run(&format!("LAYER N d\n{start}{script}"));
        let t = s.doc.tables();
        ["a", "b", "d"].map(|n| t.layer(t.layer_by_name(n).unwrap())).map(|l| (l.visible, l.frozen))
    };
    let (new, off, frozen, both) = ((true, false), (false, false), (true, true), (false, true));
    assert_eq!(state(""), [off, frozen, new]);
    assert_eq!(state("LAYER F *"), [both, frozen, frozen]);
    assert_eq!(state("LAYER T *"), [off, new, new]);
    assert_eq!(state("LAYER ON *"), [new, frozen, new]);
    assert_eq!(state("LAYER OFF a,b,d"), [off, both, off]);
    assert_eq!(state("LAYON"), [new, frozen, new]);
    assert_eq!(state("LAYTHW"), [off, new, new]);
    let on_d = "LAYER S d\nLINE 0,20 10,20\nLAYER S 0\n";
    assert_eq!(state(&format!("{on_d}LAYFRZ #5")), [off, frozen, frozen]);
    assert_eq!(state(&format!("{on_d}LAYOFF #5")), [off, frozen, off]);
    assert_eq!(state("LAYERSTATE S x\nLAYTHW\nLAYON\nLAYERSTATE R x"), [off, frozen, new]);

    let mut s = run(start);
    // The current layer and a frozen one exclude each other.
    for no in ["LAYER F 0", "LAYFRZ #1", "LAYER S b", "LAYER M b"] {
        assert!(s.script(no).is_err(), "{no}");
        s.cancel();
    }
    assert_eq!(s.doc.tables().layer(s.doc.tables().current_layer).name, "0");
    // What is off is moved along with ALL, what is frozen or locked stays.
    s.script("MOVE ALL _ 0,0 100,0").unwrap();
    let x: Vec<f64> = s.doc.iter().map(|(_, e)| e.kind.bbox().min.x).collect();
    assert_eq!(x, [100., 100., 0., 0.]);
    // A layer state with a frozen layer that is current by now.
    let mut s = run("LAYER N a\nLAYER F a\nLAYERSTATE S x\nLAYTHW\nLAYER S a\nLAYERSTATE R x");
    let t = s.doc.tables();
    assert!(!t.layer(t.current_layer).frozen && said(&s, "cannot be frozen"));
    s.script("LINE 0,0 1,1").unwrap();
    assert!(s.doc.extents().max.near(vec2(1., 1.), 1e-9));
}

#[test]
fn only_what_was_asked_changes() {
    // Home moves texts back; a typed one stays until N takes it back.
    let dim = "DIMLINEAR 0,0 100,0 T \"3-<>\" 50,20\n";
    assert_eq!(dims(&run(&format!("{dim}DIMEDIT H ALL _")))[0].0, "3-100");
    assert_eq!(dims(&run(&format!("{dim}DIMEDIT N \"<>\" ALL _")))[0].0, "100");

    let two = "TEXT 0,0 5 0 \"a\"\nTEXT 0,20 8 0 \"b\"\n";
    let heights = |c: &str| kinds(&run(&format!("{two}{c}"))).iter().map(|k| if let Kind::Text(t) = k { (t.height, t.pos) } else { panic!() }).collect::<Vec<_>>();
    let (a, b) = (Vec2::ZERO, vec2(0., 20.));
    assert_eq!(heights("SCALETEXT ALL _ _"), [(5., a), (8., b)]);
    assert_eq!(heights("SCALETEXT ALL _ _ S 2"), [(10., a), (16., b)]);
    assert_eq!(heights("SCALETEXT ALL _ E 10"), [(10., a), (10., b)]);
    // Right: it grows to the left by its own width.
    let ends = |c: &str| { let b = run(&format!("TEXT 0,0 5 0 \"ab\"\n{c}")).doc.extents(); (b.min, b.max) };
    let (was, now) = (ends(""), ends("SCALETEXT ALL _ BR S 2"));
    assert!(now.1.near(vec2(was.1.x, was.0.y + 2. * (was.1.y - was.0.y)), 1e-9) && close(now.0.x, 2. * was.0.x - was.1.x), "{was:?} {now:?}");
    let now = ends("SCALETEXT ALL _ MC S 3");
    assert!(((now.0 + now.1) / 2.).near((was.0 + was.1) / 2., 1e-9));

    // Enter keeps every value, also where the objects differ.
    let red = "LAYER M a\nLINE 0,0 9,0\nLINE 0,5 9,5\nCHPROP #1 _ C 1 LT CENTER S 3 LW 0.5 _\nLAYER S 0\n";
    let props = |c: &str| run(&format!("{red}{c}")).doc.iter().map(|(_, e)| e.props.clone()).collect::<Vec<_>>();
    assert_eq!(props("CHPROP #1 _ C _ LA _ LT _ S _ LW _ _"), props(""));
    assert_eq!(props("CHPROP ALL _ C _ LA _ LT _ S _ LW _ _"), props(""));
    assert_eq!(props("CHPROP ALL _ C _ S 2 _").iter().map(|p| (p.color, p.ltscale)).collect::<Vec<_>>(), [(Color::Aci(1), 2.), (Color::ByLayer, 2.)]);

    // The look of an object, not the group it is in.
    let s = run("LINE 0,0 9,0\nLINE 0,5 9,5\nLINE 0,9 9,9\nLINE 0,12 9,12\nCHPROP #1 _ C 1 _\nGROUP #1 #2 _\nGROUP #3 #4 _\nUNGROUP #4 _\nMATCHPROP #1 #3 _\nMATCHPROP #3 #2 _");
    let p = |i: Id| s.doc.get(i).unwrap().props.clone();
    assert!(p(3).color == Color::Aci(1) && p(3).group.is_none());
    assert!(p(2).group.is_some() && p(2).group == p(1).group);
}

#[test]
fn many_objects_at_once() {
    use fields::{Field, common, set};
    let mut s = run("TEXT 0,0 5 0 a\nTEXT 0,9 7 0 b\nCIRCLE 0,0 3\nCIRCLE 0,0 3");
    let c = common(&s.doc, &[1, 2]);
    assert!(c.contains(&(Field::Height, None)) && c.contains(&(Field::WidthFactor, Some(Value::Num(1.)))));
    assert_eq!(common(&s.doc, &[3, 4]), [(Field::Radius, Some(Value::Num(3.)))]);
    assert_eq!(common(&s.doc, &[1, 3]), []);
    assert_eq!(s.edit("CHPROP", |d| set(d, &[1, 2], Field::Height, &Value::Num(6.))), 2);
    assert!(common(&s.doc, &[1, 2]).contains(&(Field::Height, Some(Value::Num(6.)))));
    assert_eq!(set(&mut s.doc, &[3, 4], Field::Radius, &Value::Num(-1.)), 0, "no invalid objects");
}

#[test]
fn arranging() {
    let start = "RECTANG 0,0 10,10\nRECTANG 30,5 50,25\nRECTANG 100,-7 110,3\n";
    let boxes = |s: &Session| kinds(s).iter().map(|k| s.doc.bbox_of(k).min).map(|p| (p.x, p.y)).collect::<Vec<_>>();
    assert_eq!(boxes(&run(&format!("{start}ARRANGE ALL _ B"))), [(0., -7.), (30., -7.), (100., -7.)]);
    assert_eq!(boxes(&run(&format!("{start}ARRANGE ALL _ L #2"))), [(30., 0.), (30., 5.), (30., -7.)]);
    assert_eq!(boxes(&run(&format!("{start}ARRANGE #1 #3 _ C #2"))), [(0., 10.), (30., 5.), (100., 10.)]);
    // Gaps: 110 - 40 = 70 for two of them.
    assert_eq!(boxes(&run(&format!("{start}DISTRIBUTE ALL _ H"))), [(0., 0.), (45., 5.), (100., -7.)]);
    assert_eq!(boxes(&run(&format!("{start}DISTRIBUTE ALL _ H 5"))), [(0., 0.), (15., 5.), (40., -7.)]);
    assert_eq!(boxes(&run(&format!("{start}DISTRIBUTE ALL _ H C"))), [(0., 0.), (45., 5.), (100., -7.)]);
    assert!(Session::default().script(&format!("{start}DISTRIBUTE #1 #2 _ V")).is_err());
}

#[test]
fn old_names_still_work() {
    for (old, name) in [
        ("DLINE", "MLINE"), ("DDEDIT", "TEXTEDIT"), ("LAYLOCK", "LAYLCK"), ("LAYUNLOCK", "LAYULK"),
        ("DIMSET", "DIMSTYLE"), ("PRINT", "PLOT"), ("PRINTWINDOW", "PLOTWINDOW"),
    ] {
        assert_eq!(cmd::find(old).unwrap().name, name);
        assert_eq!(cmd::find(name).unwrap().name, name);
    }
    // The width was W before, it is S in AutoCAD.
    assert_eq!(kinds(&run("MLINE S 10 0,0 100,0")), kinds(&run("DLINE W 10 0,0 100,0")));
}

#[test]
fn furniture_is_real_size_and_leaves_lines_whole() {
    for scale in [1, 50] {
        let s = run(&format!("DWGSCALE {scale}\nLINE 0,0 3000,0\nSYMBOL FU_BED_S 1500,0\nSYMBOL AR_GRID 0,5000"));
        let size = |id| s.doc.bbox_of(&s.doc.get(id).unwrap().kind).size();
        assert_eq!(s.doc.len(), 3, "the wall is not cut");
        assert!(size(2).near(vec2(1000., 2000.), 1e-6), "{:?}", size(2));
        assert!(size(3).near(vec2(8., 8.) * scale as f64, 1e-6), "{:?}", size(3));
    }
}

#[test]
fn walls_join() {
    let mut s = run("MLINE W 10 -100,0 100,0\nDLINE W 10 0,-100 0,-2\nLINETYPE CENTER\nLINE -100,0 100,0");
    let n = s.doc.len();
    s.script("WALLJOIN -20,-20 20,20").unwrap();
    // The lower face is in two parts now.
    assert_eq!(s.doc.len(), n + 1);
    assert!(matches!(s.doc.get(5).unwrap().kind, Kind::Line { a, b } if a.x == -100. && b.x == 100.), "the centre line stays");
    let faces: f64 = kinds(&s).iter().flat_map(|k| k.curves()).map(|c| c.length()).sum();
    assert!(close(faces, 200. + 200. + 190. + 2. * 95.), "{faces}");
    s.undo();
    assert_eq!(s.doc.len(), n);
    let r = s.doc.revision();
    let e = s.script("WALLJOIN 40,-20 60,-1").unwrap_err();
    assert!(e.contains("pairs"), "{e}");
    assert_eq!(s.doc.revision(), r);
}

#[test]
fn guides() {
    let mut s = run("LINE 0,0 10,0\nCIRCLE 200,100 5");
    s.aperture = Some(1.0);
    s.submit("LINE");
    s.rest(vec2(10., 0.));
    s.rest(vec2(200., 100.));
    // Straight above one point.
    let a = s.aim(vec2(10.3, 40.));
    assert!(a.p.near(vec2(10., 40.), 1e-9) && a.along.len() == 1);
    // Where two guides cross.
    let a = s.aim(vec2(10.3, 99.8));
    assert!(a.p.near(vec2(10., 100.), 1e-9) && a.along.len() == 2);
    // A number is the distance from the point.
    s.cursor = Some(vec2(10., 40.));
    s.submit("25");
    assert_eq!(s.ask().unwrap().base, Some(vec2(10., 25.)));
    assert!(s.guides.is_empty(), "used up");
    // Together with the direction from the last point: 45° up to x = 200.
    s.rest(vec2(200., 100.));
    let a = s.aim(vec2(200.2, 215.3));
    assert!(a.p.near(vec2(200., 215.), 1e-9), "{a:?}");
    // Ortho wins.
    s.env.ortho = true;
    let a = s.aim(vec2(199.7, 30.));
    assert!(a.p.near(vec2(200., 25.), 1e-9), "{a:?}");
    assert!(s.aim(vec2(150., 27.)).p.near(vec2(150., 25.), 1e-9));
    s.env.tracking = false;
    assert!(s.aim(vec2(199.7, 30.)).p.near(vec2(199.7, 25.), 1e-9));
    s.env.tracking = true;
    // Resting there again forgets it.
    s.rest(vec2(200., 100.));
    assert!(s.guides.is_empty());
}

#[test]
fn values_and_loops() {
    let s = run("w = 910*4\nn = 3\nFOR i IN 0..n: LINE {i*w},0 {i*w},9000\nFOR x,name IN 0,LDK {w},\"Bed room\":\n  ; the middle\n  t{x}: TEXT MC {x+w/2},4500 250 0 \"{name}\"\nEND\nMOVE t0 _ 0,0 0,100");
    let lines: Vec<f64> = kinds(&s).iter().filter_map(|k| if let Kind::Line { a, .. } = k { Some(a.x) } else { None }).collect();
    assert_eq!(lines, [0., 3640., 7280., 10920.]);
    let texts: Vec<_> = kinds(&s).iter().filter_map(|k| if let Kind::Text(t) = k { Some((t.pos.x, t.pos.y, t.content.clone())) } else { None }).collect();
    assert_eq!(texts, [(1820., 4600., "LDK".to_string()), (5460., 4500., "Bed room".to_string())]);

    let count = |t: &str| run(t).doc.len();
    // Steps, backwards, words, none at all, loops in loops, running totals, words of a variable.
    assert_eq!(count("FOR x IN 0..1..0.1: POINT {x},0"), 11);
    assert_eq!(count("FOR x IN 5..1..-2: POINT {x},0"), 3);
    assert_eq!(count("n = 0\nFOR i IN 1..n: POINT {i},0\nPOINT 0,0"), 1);
    assert_eq!(count("FOR i IN 1..3: FOR p IN 0,0 5,0: POINT {p.x+i},{i}"), 6);
    assert_eq!(count("FOR i IN 0,{1+1},5: POINT {i},0"), 3);
    assert_eq!(count("FOR i IN 1..3:\n FOR j IN 1, 2:\n  POINT {i},{j}\n END\n POINT {i},9\nEND"), 9);
    assert_eq!(count("v = \"0 700 900\"\nx = 0\nFOR d IN {v}:\n x = x+d\n POINT {x},0\nEND\nLINE {x},0 1600,5"), 4);
    let s = run("x = 0\nFOR d IN 5 6: x = x+d\nCIRCLE 0,0 {x}\nr: RECTANG 10,10 30,20\np = r.tr\nFOR t IN PB1 r.bl p: TEXT {p.x},0 5 0 \"{t}\"");
    assert!(matches!(s.doc.get(1).unwrap().kind, Kind::Circle { r, .. } if r == 11.));
    let texts: Vec<_> = kinds(&s).iter().filter_map(|k| if let Kind::Text(t) = k { Some((t.pos.x, t.content.clone())) } else { None }).collect();
    assert_eq!(texts, [(30., "PB1".to_string()), (30., "10,10".into()), (30., "30,20".into())]);
}

#[test]
fn the_column_grid() {
    let s = run(include_str!("../../../examples/column-grid.txt"));
    let n = |f: fn(&Kind) -> bool| kinds(&s).iter().filter(|k| f(k)).count();
    assert_eq!((n(|k| matches!(k, Kind::Polyline(_))), n(|k| matches!(k, Kind::Text(_))), n(|k| matches!(k, Kind::Dimension(_)))), (18, 6 + 3 + 18, 9));
}

#[test]
fn ids_as_they_are_told() {
    let mut s = run("FOR i IN 1..9\nPOINT {i},0\nEND\nERASE #2-4,7 #9 _");
    assert_eq!(s.doc.iter().map(|(i, _)| i).collect::<Vec<_>>(), [1, 5, 6, 8]);
    assert!(s.script("ERASE #20-30 _").is_err());
}

#[test]
fn a_loop_is_done_or_not() {
    let mut s = Session::default();
    let r = s.script_kept("x", "k = 1\nLAYER M a\nCIRCLE 0,0 5\nFOR i IN 0..4:\n k = 7\n LAYER M b\n q: CIRCLE {i*10},0 {3-i}\nEND\nLINE 0,0 1,1");
    let f = r.failed.unwrap();
    assert_eq!((f.line, f.from, r.lines, s.doc.len()), (7, Some(4), 2, 1));
    assert_eq!((f.text.as_str(), &f.at[..]), ("q: CIRCLE 30,0 0", &["i=3".to_string()][..]));
    assert!(s.doc.tables().layers.values().all(|l| l.name != "b") && !s.names.contains_key("q"));
    assert_eq!(s.vars.keys().collect::<Vec<_>>(), ["k"]);
    // Names are still known in the next call, and all of it is one step to undo.
    assert!(s.script_kept("x", "FOR i IN 1..3: CIRCLE 0,{i*10} {k}").failed.is_none());
    assert_eq!(s.doc.len(), 4);
    s.undo();
    assert_eq!(s.doc.len(), 1);
    s.undo();
    assert!(s.doc.is_empty());

    for (t, e) in [
        ("FOR i IN 1..3:\nPOINT 0,0", "no END"),
        ("END", "no loop"),
        ("FOR i = 1 TO 3", "FOR i IN"),
        ("FOR i IN 1..3 POINT 0,0", "no END"),
        ("FOR i IN 1..1e12: POINT 0,0", "steps"),
        ("FOR i IN 1..3..0: POINT 0,0", "steps"),
        ("FOR i IN 1..200: FOR j IN 1..200: x = 1", "steps"),
        ("FOR x,y IN 1,2 3: POINT {x},{y}", "3 should be 2 values"),
        ("w = widht/2", "Nothing is called widht"),
        ("w = Kitchen plan", "Kitchen"),
        ("TEXT XX 0,0 5 0 a", "Not a point"),
        ("POINT {q},0", "Nothing is called q"),
        ("FOR i IN 1..n: POINT 0,0", "Nothing is called n"),
    ] {
        let mut s = Session::default();
        let m = s.script(t).unwrap_err();
        assert!(m.contains(e) && s.doc.is_empty(), "{t}: {m}");
    }
}

/// The order of the input is that of AutoCAD's command line.
#[test]
fn as_on_the_autocad_command_line() {
    let one = |s: &str| kinds(&run(s)).last().cloned().unwrap();
    let arc = |s: &str| match one(s) {
        Kind::Arc { c, r, start, sweep } => (c, r, start.to_degrees(), sweep.to_degrees()),
        k => panic!("{s}: {k:?}"),
    };
    let same = |a: (Vec2, f64, f64, f64), b: (Vec2, f64, f64, f64)| assert!(a.0.near(b.0, 1e-9) && close(a.1, b.1) && close(a.2, b.2) && close(a.3, b.3), "{a:?} {b:?}");
    let quarter = (vec2(0., 0.), 10., 0., 90.);
    for s in ["ARC C 0,0 10,0 0,10", "ARC C 0,0 10,0 A 90", "ARC 10,0 C 0,0 0,10", "ARC 10,0 E 0,10 0,0", "ARC 10,0 E 0,10 A 90", "ARC 10,0 E 0,10 D 90", "ARC 10,0 E 0,10 R 10", "ARC C 0,0 10,0 L 10*sqrt(2)"] {
        same(arc(s), quarter);
    }
    same(arc("ARC 10,0 E 0,10 R -10"), (vec2(10., 10.), 10., 270., 270.));
    same(arc("ARC 0,10 E 10,0 A -90"), quarter);

    let flat = one("ELLIPSE C 10,0 30,0 5");
    assert_eq!(one("ELLIPSE -10,0 30,0 5"), flat);
    assert!(close(one("POLYGON 6 E 0,0 10,0").bbox().size().y, 10. * 3f64.sqrt()));

    let s = run("CIRCLE 0,0 1\n-ARRAY ALL  _ R 2 3 100 10");
    assert!(s.doc.extents().max.near(vec2(21., 101.), 1e-9));
    let s = run("LINE 0,0 1,1\nBLOCK b 0,0 ALL _\nERASE ALL _\nINSERT b 0,0 2 3 0\nINSERT b S 5 10,0 0");
    assert!(s.doc.extents().max.near(vec2(15., 5.), 1e-9) && kinds(&s)[0].bbox().is_empty() == kinds(&s)[1].bbox().is_empty());
    let s = run("RECTANG 0,0 10,10\nHATCH P ANSI31 2 45 5,5\nHATCH P SOLID S #1 _");
    assert!(matches!(&kinds(&s)[1], Kind::Hatch(h) if matches!(&h.fill, HatchFill::Pattern { scale, angle, .. } if close(*scale, 2.) && close(angle.to_degrees(), 45.))));
    assert!(matches!(&kinds(&s)[2], Kind::Hatch(h) if h.fill == HatchFill::Solid));
    assert_eq!(run("RECTANG 0,0 10,10\nSTRETCH C 5,-5 15,15 _ 0,0 5,0").doc.extents().max, vec2(15., 10.));
    assert_eq!(run("LINE 0,0 10,0\nBREAK #1 F 2,0 4,0").doc.len(), 2);
    assert!(said(&run("AREA 0,0 10,0 10,20"), "Area 100 ") && said(&run("RECTANG 0,0 10,10\nAREA 5,5"), "Area 100 "));

    let s = run("-LAYER M a N b,c C 1 a,b LW 0.5 * OFF c LO b\nLINE 0,0 1,0");
    let t = s.doc.tables();
    let l = |n: &str| t.layer(t.layer_by_name(n).unwrap()).clone();
    assert_eq!((l("a").color, l("b").color, l("c").color), (Color::Aci(1), Color::Aci(1), Color::Aci(7)));
    assert!(l("c").weight == Some(50) && !l("c").visible && l("b").locked && l("a").visible);
    assert_eq!(&*l("a").name, &*t.layer(t.current_layer).name);
    assert!(find("XREF").unwrap().name == "XATTACH" && find("T").unwrap().name == "MTEXT");
}

#[test]
fn dim_fits_the_object() {
    let label = |s: &str| -> Vec<String> { kinds(&run(s)).iter().filter_map(|k| if let Kind::Dimension(d) = k { Some(d.label()) } else { None }).collect() };
    let draw = "LINE 0,0 30,40\nLINE 0,0 50,0\nCIRCLE 100,0 10\nARC C 200,0 220,0 200,20\nRECTANG 300,0 340,20\n";
    let dims = |s: &str| label(&format!("{draw}{s}"));
    // Beside a slanted line its length, above it its width.
    assert_eq!(dims("DIM #1 0,30"), ["50"]);
    assert_eq!(dims("DIM #1 15,90"), ["30"]);
    assert_eq!(dims("DIM #2 25,-10 #3 120,10 #4 230,20"), ["50", "φ20", "R20"]);
    assert_eq!(dims("DIM #3 R 120,10 #2 T \"<> A\" 25,-10"), ["R10", "50 A"]);
    assert_eq!(dims("DIM #1 #2 30,10"), ["53.13°"]);
    // Coordinates are points even where something is.
    assert_eq!(dims("DIM 0,0 50,0 25,-10"), ["50"]);
    assert_eq!(dims("DIM 0,0 50,0 25,-10 C 80,0"), ["50", "30"]);

    // Pointing takes the object, except at its ends.
    let mut s = run(draw);
    s.submit("DIM");
    assert_eq!(s.under(vec2(20., 0.)), Some(2));
    assert_eq!(s.under(vec2(50., 0.)), None);
    s.click(vec2(340., 10.));
    s.click(vec2(350., 10.));
    s.enter();
    assert!(matches!(kinds(&s).last(), Some(Kind::Dimension(d)) if d.label() == "20"));
}

#[test]
fn text_in_a_box() {
    let text = |s: &str| if let Some(Kind::Text(t)) = kinds(&run(s)).last() { t.clone() } else { panic!() };
    let t = text("MTEXT 0,100 H 3 40,0 \"The quick brown fox\" \"jumps\"");
    assert_eq!((t.content.as_str(), t.pos, t.height, t.valign), ("The quick brown fox\njumps", vec2(0., 100.), 3., VAlign::Top));
    assert_eq!(text("MTEXT 0,100 H 3 J MC 20,0 \"The quick brown fox\"").content, "The quick\nbrown fox");
    assert_eq!(text("MTEXT 0,100 H 3 J MC 20,0 \"The quick brown fox\"").pos, vec2(10., 50.));
    // A full stop does not begin a line.
    assert_eq!(text("MTEXT 0,0 H 3 W 20 \"図面の注記。次\"").content, "図面の注\n記。次");
    assert_eq!(text("MTEXT 0,0 H 3 W 0 \"図面の注記を書く\"").content.lines().count(), 1);
}

#[test]
fn the_cursor_without_a_mouse() {
    let one = |s: &str| kinds(&run(s)).last().cloned().unwrap();
    // The same lines, turned, wherever it stands.
    let s = run("FOR i IN 0..3:\n  CURSOR {i*100},0 H {i*90}\n  LINE ^10,5 ^20<90\n  CIRCLE ^ 1\n  TEXT ^ 3 ^90 \"{i}\"\nEND");
    let k = kinds(&s);
    assert!(matches!(k[3], Kind::Line { a, b } if a.near(vec2(95., 10.), 1e-9) && b.near(vec2(80., 0.), 1e-9)), "{:?}", k[3]);
    assert!(matches!(&k[5], Kind::Text(t) if close(geom::norm_angle(t.rotation).to_degrees(), 180.)));
    // It stays where it is, whatever is drawn; `@` goes with what is drawn.
    assert!(s.env.cursor.unwrap().at.near(vec2(300., 0.), 1e-9));

    let mut s = run("RECTANG 0,0 100,50\nCURSOR 0,20\nLINE ^ ^F");
    assert!(said(&s, "Cursor 0, 20, heading 0°; on #1; ahead 100 #1"), "{:?}", s.log);
    assert_eq!(kinds(&s)[1], Kind::Line { a: vec2(0., 20.), b: vec2(100., 20.) });
    s.script("CURSOR ^30,0 T 90").unwrap();
    assert!(said(&s, "on #2; ahead 30 #1; to the left 30 #1; behind 20 #1; to the right 70 #1"), "{:?}", s.log);
    s.script("p = ^10,-5\nw = 4\nCIRCLE {p} {w}\nCIRCLE {^w*2,0} 1").unwrap();
    assert!(matches!(kinds(&s)[2], Kind::Circle { c, .. } if c.near(vec2(35., 30.), 1e-9)));
    assert!(matches!(kinds(&s)[3], Kind::Circle { c, .. } if c.near(vec2(30., 28.), 1e-9)));

    let Kind::Polyline(r) = one("CURSOR 10,0 H 90\nRECTANG ^ R ^ ^20,5") else { panic!() };
    assert!(r.verts.len() == 4 && close(edit::area(&Kind::Polyline(r.clone())).unwrap().0, 100.) && BBox::of(r.verts.iter().map(|v| v.p)).min.near(vec2(5., 0.), 1e-9));

    // A loop that fails takes the cursor back, too.
    let at = s.env.cursor;
    assert!(s.script("FOR i IN 0..2: CURSOR ^10 X").is_err() && s.env.cursor == at);
    s.script("CURSOR 500,500 H 0").unwrap();
    assert!(s.script("LINE ^ ^F").unwrap_err().contains("nothing in that direction"));
    assert!(s.script("LINE ^ ^x").unwrap_err().contains("Not a point: ^x"));
    s.script("CURSOR OFF").unwrap();
    assert!(s.env.cursor.is_none());
}

fn points(s: &Session) -> Vec<Vec2> {
    kinds(s).iter().filter_map(|k| if let Kind::Point { p } = k { Some(*p) } else { None }).collect()
}
fn at(p: Vec2, x: f64, y: f64) -> bool {
    p.near(vec2(x, y), 1e-6)
}

#[test]
fn divide_and_measure() {
    let p = points(&run("LINE 0,0 100,0 _\nDIVIDE L 4"));
    assert!(p.len() == 3 && at(p[0], 25., 0.) && at(p[2], 75., 0.), "{p:?}");
    // Round the corners of a closed shape, its start included: 200 long, 50 apart.
    let p = points(&run("RECTANG 0,0 60,40\nDIVIDE L 4"));
    assert!(p.len() == 4 && at(p[0], 0., 0.) && at(p[1], 50., 0.) && at(p[2], 60., 40.) && at(p[3], 10., 40.), "{p:?}");
    let p = points(&run("CIRCLE 0,0 10\nDIVIDE L 4"));
    assert!(p.len() == 4 && at(p[1], 0., 10.), "{p:?}");
    // Quarters of an ellipse are equally long, though not equally wide.
    let p = points(&run("ELLIPSE C 0,0 20,0 5\nDIVIDE L 4"));
    assert!(p.len() == 4 && p[1].near(vec2(0., 5.), 1e-4), "{p:?}");
    // From the end nearer to the pick.
    let p = points(&run("LINE 0,0 100,0 _\nMEASURE 90,0 30"));
    assert!(p.len() == 3 && at(p[0], 70., 0.) && at(p[2], 10., 0.), "{p:?}");
    let s = run("LINE 0,0 1,0 _\nBLOCK B 0,0 L _\nCIRCLE 0,0 10\nDIVIDE L B B Y 4");
    let turned = kinds(&s).iter().filter(|k| matches!(k, Kind::Insert(i) if at(i.pos, 0., 10.) && close(i.rotation.abs(), std::f64::consts::PI))).count();
    assert_eq!(turned, 1);
    for bad in ["DIVIDE L 1", "DIVIDE L 2.5", "MEASURE L 0", "MEASURE L 0.0001"] {
        assert!(Session::default().script(&format!("LINE 0,0 100,0 _\n{bad}")).is_err(), "{bad}");
    }
}

#[test]
fn align_moves_turns_and_scales() {
    let ends = |s: &str| match kinds(&run(&format!("LINE 0,0 10,0 _\n{s}")))[0] {
        Kind::Line { a, b } => (a, b),
        _ => panic!(),
    };
    let (a, b) = ends("ALIGN L _ 0,0 5,5 _");
    assert!(at(a, 5., 5.) && at(b, 15., 5.));
    let (a, b) = ends("ALIGN L _ 0,0 5,5 10,0 5,25 N");
    assert!(at(a, 5., 5.) && at(b, 5., 15.));
    let (a, b) = ends("ALIGN L _ 0,0 5,5 10,0 5,25 Y");
    assert!(at(a, 5., 5.) && at(b, 5., 25.));
    assert!(Session::default().script("LINE 0,0 10,0 _\nALIGN L _ 0,0 5,5 0,0 5,25 Y").is_err());
}

#[test]
fn overkill_leaves_one_of_each() {
    // The same circle twice; a line drawn backwards; lines that overlap and that touch.
    let s = run("CIRCLE 0,0 5\nCIRCLE 0,0 5\nLINE 0,20 10,20 _\nLINE 10,20 0,20 _\nLINE 0,30 10,30 _\nLINE 5,30 20,30 _\nLINE 30,30 20,30 _\nOVERKILL ALL _ _");
    let k = kinds(&s);
    assert_eq!(k.len(), 3, "{k:?}");
    assert!(matches!(k[2], Kind::Line { a, b } if at(a, 0., 30.) && at(b, 30., 30.)), "{k:?}");
    assert!(said(&s, "2 duplicates deleted, 2 objects combined"));
    // One UNDO brings all back.
    let mut s = s;
    s.script("UNDO").unwrap();
    assert_eq!(kinds(&s).len(), 7);
    let left = |script: &str| kinds(&run(script));
    // Parallels, gaps and corners stay, and so does what looks different.
    assert_eq!(left("LINE 0,0 10,0 _\nLINE 0,0.01 10,0.01 _\nLINE 11,0 20,0 _\nLINE 10,0 10,9 _\nOVERKILL ALL _ _").len(), 4);
    assert_eq!(left("CIRCLE 0,0 5\nCIRCLE 0,0 5\nCHPROP L _ C 1 _\nOVERKILL ALL _ _").len(), 2);
    assert_eq!(left("LINE 0,0 10,0 _\nLINE 10,0 20,0 _\nLINE 15,0 30,0 _\nOVERKILL ALL _ E N _").len(), 2);
    assert_eq!(left("LINE 0,0 10,0 _\nLINE 5,0 20,0 _\nOVERKILL ALL _ T N _").len(), 2);
    assert_eq!(left("LINE 0,0 10,0 _\nLINE 0,0.01 10,0.01 _\nOVERKILL ALL _ O 0.1 _").len(), 1);
    // Three thirds of a circle, across the angle 0.
    let k = left("ARC C 0,0 10,0 A 120\nARC C 0,0 10<120 A 120\nARC C 0,0 10<240 A 120\nOVERKILL ALL _ _");
    assert!(matches!(k[..], [Kind::Circle { r, .. }] if close(r, 10.)), "{k:?}");
    let k = left("ARC C 0,0 10<-60 A 80\nARC C 0,0 10,0 A 90\nOVERKILL ALL _ _");
    assert!(matches!(k[..], [Kind::Arc { sweep, .. }] if close(sweep.to_degrees(), 150.)), "{k:?}");
}

#[test]
fn table_fits_its_texts() {
    let s = run("TABLE H 6 0,0 \"部屋|面積\" \"リビング|24.5\" \"台所|9\" _");
    let k = kinds(&s);
    // 4 lines across, 3 down, 6 texts.
    assert_eq!(k.len(), 13);
    let mut size = BBox::EMPTY;
    for k in &k {
        size = size.union(&k.bbox());
    }
    assert!(close(size.size().y, 18.0) && close(size.min.x, 0.0), "{size:?}");
    let texts: Vec<_> = k.iter().filter_map(|k| if let Kind::Text(t) = k { Some(t) } else { None }).collect();
    assert!(texts.iter().all(|t| close(t.width, 1.0) && close(t.height, 2.5)));
    assert!(texts.iter().any(|t| t.content == "24.5" && t.halign == HAlign::Right));
    let s = run("TABLE W 30,40 H 6 0,0 \"a|b\" _");
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Line { a, b } if at(*a, 70., 0.) && at(*b, 70., -6.))));
    assert!(Session::default().script("TABLE W 30,x 0,0 \"a|b\" _").is_err());
}

fn order(s: &Session) -> Vec<Id> {
    s.doc.iter().map(|x| x.0).collect()
}

#[test]
fn draw_order() {
    let three = "CIRCLE 0,0 1\nCIRCLE 0,0 2\nCIRCLE 0,0 3\n";
    let after = |s: &str| order(&run(&format!("{three}{s}")));
    assert_eq!(after("DRAWORDER #1 _ F"), [2, 3, 1]);
    assert_eq!(after("DRAWORDER #3 _"), [3, 1, 2]);
    assert_eq!(after("DRAWORDER #2,3 _ B"), [2, 3, 1]);
    assert_eq!(after("DRAWORDER #3 _ A #1 _"), [1, 3, 2]);
    assert_eq!(after("DRAWORDER #3 _ U #1,2 _"), [3, 1, 2]);
    assert_eq!(after("DRAWORDER #1 _ A #2,3 _"), [2, 3, 1]);
    assert_eq!(after("DRAWORDER #1 _ F\nDRAWORDER #3 _ F\nDRAWORDER #2 _ B\nDRAWORDER #3 _ U #1 _"), [2, 3, 1]);
    assert!(Session::default().script(&format!("{three}DRAWORDER #1 _ A #1 _")).is_err());
    // What is drawn later lies on top of what was brought to the front.
    let mut s = run(&format!("{three}DRAWORDER #1 _ F\nCIRCLE 0,0 4"));
    let new = s.doc.last_id().unwrap();
    assert_eq!(order(&s), [2, 3, 1, new]);
    s.script("UNDO\nUNDO").unwrap();
    assert_eq!(order(&s), [1, 2, 3]);
    s.script("REDO").unwrap();
    assert_eq!(order(&s), [2, 3, 1]);
    // Labels name what a line has drawn, whatever lies on top.
    s.script("x: CIRCLE 0,0 9\nERASE x _").unwrap();
    assert_eq!(order(&s), [2, 3, 1]);
    // Copies cover each other like the originals.
    s.script("COPY ALL _ 0,0 50,0 _").unwrap();
    let r: Vec<f64> = kinds(&s).iter().map(|k| if let Kind::Circle { r, .. } = k { *r } else { 0. }).collect();
    assert_eq!(r, [2., 3., 1., 2., 3., 1.]);
}

#[test]
fn objects_hidden_for_now() {
    let mut s = run("CIRCLE 0,0 1\nCIRCLE 50,0 2\nCIRCLE 100,0 3\nISOLATEOBJECTS #2 _");
    let shown = |s: &Session| s.doc.iter().filter(|(i, e)| s.doc.is_visible(*i, e)).count();
    assert_eq!(shown(&s), 1);
    assert!(said(&s, "2 objects are hidden"));
    let b = s.doc.extents();
    assert!(close(b.min.x, 48.) && close(b.max.x, 52.), "{b:?}");
    // Not reached by ALL, by a pick or by a window. New objects show.
    s.script("LINE 0,50 9,50 _\nERASE ALL _").unwrap();
    assert_eq!((s.doc.len(), shown(&s)), (2, 0));
    assert!(s.script("ERASE C -10,-10 200,10 _").is_err());
    s.script("UNISOLATEOBJECTS").unwrap();
    assert_eq!(shown(&s), 2);
    assert!(s.script("UNISOLATEOBJECTS").is_err());
    s.script("HIDEOBJECTS #1 _\nHIDEOBJECTS #3 _").unwrap();
    assert_eq!(shown(&s), 0);
    s.script("UNDO").unwrap();
    assert_eq!(shown(&s), 1);
}

#[test]
fn middle_between_two_points() {
    let s = run("LINE M2P 0,0 10,20 100,0 _\nCIRCLE 0,0 MTP 0,0 @20,0");
    let k = kinds(&s);
    assert!(matches!(k[0], Kind::Line { a, b } if at(a, 5., 10.) && at(b, 100., 0.)), "{k:?}");
    assert!(matches!(k[1], Kind::Circle { r, .. } if close(r, 10.)), "{k:?}");
    for bad in ["LINE M2P 0,0", "LINE 0,0 M2P", "TEXT M2P 0,0 x"] {
        assert!(Session::default().script(bad).is_err(), "{bad}");
    }
    // By hand: the preview goes to the middle, and U takes back only the question.
    let mut s = Session::default();
    s.start(find("LINE").unwrap());
    s.submit("0,0");
    s.submit("M2P");
    assert!(s.preview(vec2(9., 9.)).shown.is_empty());
    s.click(vec2(10., 0.));
    assert_eq!(s.ask().unwrap().base, Some(vec2(10., 0.)));
    let p = s.preview(vec2(10., 10.)).shown;
    assert!(matches!(p[..], [Entity { kind: Kind::Line { b, .. }, .. }] if at(b, 10., 5.)), "{p:?}");
    s.submit("U");
    s.click(vec2(3., 0.));
    s.enter();
    assert!(matches!(kinds(&s)[..], [Kind::Line { b, .. }] if at(b, 3., 0.)));
}

#[test]
fn going_through_objects_on_one_another() {
    let mut s = run("LINE 0,0 10,0 _\nLINE 0,0 10,0 _\nLINE 5,-5 5,5 _\nLINE 0,50 10,50 _");
    s.aperture = Some(1.0);
    let p = vec2(5., 0.);
    assert_eq!((s.under(p), s.stacked(p)), (Some(3), Some((1, 3))));
    s.next_under(p);
    assert_eq!((s.under(p), s.stacked(p)), (Some(2), Some((2, 3))));
    s.next_under(vec2(5.1, 0.));
    assert_eq!(s.under(p), Some(1));
    // A command takes the same one, and elsewhere it starts from the top again.
    s.start(find("ERASE").unwrap());
    s.click(p);
    s.enter();
    assert_eq!(order(&s), [2, 3, 4]);
    assert_eq!(s.stacked(vec2(1., 50.)), None);
    assert_eq!(s.under(vec2(1., 0.)), Some(2));
    s.next_under(vec2(1., 50.));
    assert_eq!(s.under(vec2(1., 50.)), Some(4));
}

fn views(s: &Session) -> Vec<Viewport> {
    s.doc.iter().filter_map(|(_, e)| if let Kind::Viewport(v) = &e.kind { Some((**v).clone()) } else { None }).collect()
}
fn layouts(s: &Session) -> Vec<&str> {
    s.doc.tables().layouts.iter().map(|l| l.name.as_str()).collect()
}

#[test]
fn layouts_are_made_copied_renamed_and_deleted() {
    let mut s = run("PAPER A3\nLINE 0,0 9,0\nLAYOUT N Plan\nLAYOUT N \"\"\nLAYOUT C Plan _\nLAYOUT R Plan plan");
    assert_eq!((layouts(&s), s.doc.space(), s.doc.len()), (vec!["plan", "Plan (2)", "Layout1"], MODEL, 1));
    // Going there is not a change, and each has its own sheet and objects.
    let (revision, undo) = (s.doc.revision(), s.doc.can_undo());
    s.script("LAYOUT S PLAN").unwrap();
    assert_eq!((s.doc.revision(), s.doc.can_undo(), s.doc.len()), (revision, undo, 0));
    s.script("PAPER A1\nCIRCLE 5,5 1\nCIRCLE 9,9 1").unwrap();
    assert_eq!((s.doc.settings().paper, s.doc.settings().scale), ((841., 594.), 1.));
    s.script("LAYOUT ?").unwrap();
    assert!(said(&s, "plan: 841 x 594 mm, 2 objects") && said(&s, "Layout1: 420 x 297 mm, 0 objects"));
    s.script("MODEL").unwrap();
    assert_eq!((s.doc.settings().paper, s.doc.len()), ((420., 297.), 1));
    // Undo goes to where it was done.
    s.script("UNDO").unwrap();
    assert_eq!((s.doc.len(), s.doc.tables().layout(s.doc.space()).unwrap().name.as_str()), (1, "plan"));
    // Deleting the one that is shown leads back to the model, and can be undone.
    s.script("LAYOUT D plan").unwrap();
    assert_eq!((layouts(&s), s.doc.space(), s.doc.total()), (vec!["Plan (2)", "Layout1"], MODEL, 1));
    s.script("UNDO").unwrap();
    assert_eq!((layouts(&s).len(), s.doc.total()), (3, 2));
    for bad in ["LAYOUT N PLAN", "LAYOUT N Model", "LAYOUT N a/b", "LAYOUT N \"  \"", "LAYOUT S nowhere", "LAYOUT D Model", "LAYOUT R plan Layout1", "LAYOUT X"] {
        assert!(s.script(bad).is_err(), "{bad}");
        assert_eq!(layouts(&s).len(), 3, "{bad}");
    }
    assert!(Session::default().script("LAYOUT D _").is_err());
    let many: String = (0..260).map(|i| format!("LAYOUT N L{i}\n")).collect();
    assert!(Session::default().script(&many).unwrap_err().contains("255"));
}

#[test]
fn viewports_show_the_model_in_a_usual_scale() {
    // 9000 x 6000 on A3 less 10 mm at each side: 400 x 277, so 1:22.5 and 1:21.7, next 1:25.
    let mut s = run("RECTANG 0,0 9000,6000\nLAYOUT N A\nLAYOUT S A\nMVIEW F");
    let v = views(&s).remove(0);
    assert!(close(v.scale, 25.) && close(v.width, 400.) && close(v.height, 277.) && at(v.center, 210., 148.5) && at(v.target, 4500., 3000.), "{v:?}");
    assert!(at(v.map().apply(vec2(0., 0.)), 210. - 180., 148.5 - 120.));
    // Its frame does not print.
    let l = s.doc.tables().layer(s.doc.iter().next().unwrap().1.props.layer);
    assert_eq!((l.name.as_str(), l.plot), ("VIEWPORT", false));
    // Two corners, a given scale, and a part of the model at 1:20: 2000 x 1000 is 100 x 50.
    s.script("MVIEW S 50 20,20 120,80\nMVIEW NE 0,0 2000,1000 S 20 200,100").unwrap();
    let v = views(&s);
    assert!(close(v[1].scale, 50.) && close(v[1].width, 100.) && close(v[1].height, 60.), "{:?}", v[1]);
    assert!(close(v[2].scale, 20.) && at(v[2].frame().min, 200., 100.) && at(v[2].frame().max, 300., 150.) && at(v[2].target, 1000., 500.), "{:?}", v[2]);
    assert_ne!(s.doc.space(), MODEL);
    // Properties, and what a viewport does when it is moved or scaled.
    let id = s.doc.last_id().unwrap();
    s.script(&format!("MOVE #{id} _ 0,0 10,0\nSCALE #{id} _ 210,100 2")).unwrap();
    let v = views(&s).remove(2);
    assert!(close(v.scale, 20.) && close(v.width, 200.) && at(v.frame().min, 210., 100.) && at(v.target, 1000., 500.), "{v:?}");
    s.script(&format!("LAYER N walls,doors\nMVIEW OFF #{id} _\nVPLAYER F walls,doors #{id} _\nVPLAYER T doors ALL _")).unwrap();
    let v = views(&s).remove(2);
    assert!(v.off && v.frozen == [s.doc.tables().layer_by_name("walls").unwrap()]);
    assert!(s.script("LAYER DEL walls").is_err(), "a viewport needs it");
    s.script("PURGE").unwrap();
    assert!(s.doc.tables().layer_by_name("walls").is_some() && s.doc.tables().layer_by_name("doors").is_none());
    // Nothing of this in the model or in a block.
    for bad in ["MODEL\nMVIEW F", "MODEL\nVPLAYER F 0 ALL _", "LAYOUT S A\nBLOCK b 0,0 ALL _", "CIRCLE 0,0 1\nVPLAYER F 0 L _", "MVIEW S 0 0,0 9,9", "MVIEW 5,5 5,9"] {
        assert!(s.script_atomic("t", bad).is_err(), "{bad}");
    }
}

#[test]
fn the_example_with_layouts() {
    let s = run(include_str!("../../../examples/layouts.txt"));
    assert_eq!(layouts(&s), ["Plan", "Small"]);
    assert!(close(views(&s)[0].scale, 50.));
}

#[test]
fn a_viewport_by_hand_goes_through_the_model() {
    let mut s = run("RECTANG 0,0 900,600\nLAYOUT N A\nLAYOUT S A");
    let sheet = s.doc.space();
    s.start(find("MVIEW").unwrap());
    s.submit("NE");
    assert_eq!(s.doc.space(), MODEL);
    s.click(vec2(0., 0.));
    s.click(vec2(300., 200.));
    // Back on the sheet; the preview shows it at the pointer, and escape leaves nothing.
    assert_eq!(s.doc.space(), sheet);
    let p = s.preview(vec2(50., 50.)).shown;
    assert!(matches!(&p[..], [Entity { kind: Kind::Viewport(v), .. }] if at(v.frame().min, 50., 50.)), "{p:?}");
    s.cancel();
    assert_eq!((s.doc.space(), s.doc.len()), (sheet, 0));
    s.start(find("MVIEW").unwrap());
    s.submit("NE");
    s.cancel();
    assert_eq!(s.doc.space(), sheet);
}

#[test]
fn sheets_have_their_own_frame_and_one_scale() {
    let cells = |s: &Session| s.doc.iter().filter_map(|(_, e)| if let Kind::Text(t) = &e.kind { Some(t.content.clone()) } else { None }).collect::<Vec<_>>();
    let mut s = run("DWGSCALE 100\nSYMBOL PL T PL1 0,0\nLAYOUT N A\nLAYOUT S A\nMVIEW S 50 10,10 100,100\nFRAME t n a");
    assert!(cells(&s).contains(&"1:50".to_string()), "{:?}", cells(&s));
    // 10 mm inside A3 at 1:1, not at the scale of the model.
    assert!(s.doc.iter().any(|(_, e)| matches!(&e.kind, Kind::Polyline(p) if p.closed && at(p.verts[2].p, 410., 287.))));
    s.script("UNDO\nMVIEW S 20 110,10 200,100\nFRAME t n a").unwrap();
    assert!(cells(&s).contains(&"As shown".to_string()));
    assert!(s.script("DWGSCALE 50").unwrap_err().contains("1:1"));
    // The devices are in the model.
    s.script("PARTS 10,280").unwrap();
    assert!(cells(&s).contains(&"PL1".to_string()), "{:?}", cells(&s));
    // Viewports do not go into the model with the clipboard, other things do.
    s.script("COPYCLIP ALL _\nMODEL").unwrap();
    assert!(s.script("PASTECLIP 0,0").is_err());
}

fn length(k: &Kind) -> f64 {
    k.curves().iter().map(|c| c.length()).sum()
}
fn texts(s: &Session) -> Vec<String> {
    s.doc.iter().filter_map(|(_, e)| if let Kind::Text(t) = &e.kind { Some(t.content.clone()) } else { None }).collect()
}
fn layer_of(s: &Session, id: Id) -> String {
    s.doc.tables().layer(s.doc.get(id).unwrap().props.layer).name.to_string()
}

#[test]
fn lines_without_end() {
    let s = run("XLINE H 0,5 0,9 _\nXLINE B 0,0 10,0 0,10 _\nRAY 0,0 0,10 _\nLINE 0,0 100,0\nXLINE O 7 50,0 50,5 _");
    let v: Vec<(Vec2, Vec2, bool)> = kinds(&s).iter().filter_map(|k| if let Kind::Ray { p, d, both } = k { Some((*p, *d, *both)) } else { None }).collect();
    assert_eq!(v.len(), 5);
    assert!(at(v[0].0, 0., 5.) && v[0].1.cross(vec2(1., 0.)).abs() < 1e-9 && at(v[1].0, 0., 9.));
    // Half of a right angle.
    assert!(close(v[2].1.x.abs(), 0.5f64.sqrt()) && close(v[2].1.x, v[2].1.y) && v[2].2);
    assert!(!v[3].2 && at(v[3].1, 0., 1.));
    assert!(close(v[4].0.y, 7.));
    // They do not make the drawing larger, and the rest of one has an end.
    assert_eq!(s.doc.extents(), BBox::new(Vec2::ZERO, vec2(100., 0.)));
    let s = run("XLINE H 0,0 _\nLINE 10,-5 10,5\nTRIM 20,0");
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Ray { p, d, both: false } if at(*p, 10., 0.) && d.x < 0.0)), "{:?}", kinds(&s));
}

#[test]
fn more_shapes() {
    // A ring of half the width at the middle radius: area pi (10² - 5²).
    let s = run("DONUT 10 20 0,0 _");
    assert!(matches!(&kinds(&s)[..], [Kind::Polyline(p)] if close(p.width, 5.) && p.closed && close(length(&Kind::Polyline(p.clone())), 15. * std::f64::consts::PI)));
    assert_eq!(s.doc.extents(), BBox::new(vec2(-10., -10.), vec2(10., 10.)));
    assert!(Session::default().script("DONUT 20 10 0,0").is_err());

    let s = run("REVCLOUD A 10 0,0 100,50");
    let Kind::Polyline(p) = &kinds(&s)[0] else { panic!() };
    assert!(p.closed && p.verts.iter().all(|v| v.bulge != 0.0) && s.doc.extents().contains_box(&BBox::new(vec2(0., 0.), vec2(100., 50.))));

    let s = run("RECTANG 0,0 100,50\nCIRCLE 50,25 10\nBOUNDARY 5,5 _");
    let new: Vec<f64> = kinds(&s)[2..].iter().map(length).collect();
    assert_eq!(new.len(), 2);
    assert!(close(new[0], 300.) && close(new[1], 20. * std::f64::consts::PI));

    let s = run("RECTANG 0,0 5000,4000\nROOMTAG 100,100 \"LDK\"");
    assert!(texts(&s).iter().any(|t| t.contains("LDK") && t.contains("20.0")), "{:?}", texts(&s));

    let s = run("WIPEOUT 0,0 10,0 10,10 _\nRECTANG 20,0 30,10\nWIPEOUT P #2 Y");
    assert!(kinds(&s).iter().all(|k| matches!(k, Kind::Hatch(h) if h.fill == HatchFill::Mask)) && s.doc.len() == 2);

    let s = run("RECTANG F 5 0,0 20,10\nRECTANG F 0 C 2 2 30,0 50,10\nRECTANG C 0 0 W 1 60,0 D 7 3");
    let v = kinds(&s);
    assert!(close(length(&v[0]), 20. + 10. * std::f64::consts::PI));
    assert!(close(length(&v[1]), 60. - 16. + 8. * 2f64.sqrt()));
    assert!(matches!(&v[2], Kind::Polyline(p) if p.width == 1.0) && close(length(&v[2]), 20.));

    // The circle in a triangle with sides 3, 4 and 5 has a radius of 1.
    let s = run("LINE 0,0 30,0 0,40 C\nCIRCLE TTT 10,0 0,10 15,20");
    assert!(matches!(kinds(&s)[3], Kind::Circle { c, r } if at(c, 10., 10.) && close(r, 10.)), "{:?}", kinds(&s)[3]);

    // It goes on in the direction of the line.
    let s = run("LINE 0,0 10,0\nARC _ 20,10");
    assert!(matches!(kinds(&s)[1], Kind::Arc { c, r, .. } if at(c, 10., 10.) && close(r, 10.)));
    let s = run("ELLIPSE A -10,0 10,0 5 0 90");
    assert!(matches!(&kinds(&s)[0], Kind::Ellipse { .. }) && at(s.doc.extents().max, 10., 5.) && at(s.doc.extents().min, 0., 0.), "{:?}", s.doc.extents());
}

#[test]
fn lengths_and_vertices() {
    let after = |c: &str| length(&kinds(&run(&format!("LINE 0,0 10,0\nLENGTHEN {c} 9,0 _")))[0]);
    assert!(close(after("DE 5"), 15.) && close(after("P 50"), 5.) && close(after("T 25"), 25.));
    // The near end moves.
    assert!(at(run("LINE 0,0 10,0\nLENGTHEN DE 5 1,0 _").doc.extents().min, -5., 0.));
    let s = run("ARC C 0,0 10,0 A 90\nLENGTHEN P 200 0,10 _");
    assert!(close(length(&kinds(&s)[0]), 10. * std::f64::consts::PI));

    let one = |t: &str| if let Kind::Polyline(p) = kinds(&run(t)).remove(0) { p } else { panic!("{t}") };
    let p = one("PLINE 0,0 10,0 10,10\nPEDIT #1 C W 2 _");
    assert!(p.closed && p.width == 2.0);
    let p = one("PLINE 0,0 10,0 10,10\nPEDIT #1 E 10,0 M 20,0 _");
    assert!(at(p.verts[1].p, 20., 0.));
    let p = one("PLINE 0,0 10,0 10,10\nPEDIT #1 E 10,0 D _");
    assert_eq!(p.verts.len(), 2);
    // Regen in AutoCAD, which takes nothing away.
    let p = one("PLINE 0,0 10,0 10,10\nPEDIT #1 E 10,0 R _");
    assert_eq!(p.verts.len(), 3);
    let p = one("PLINE 0,0 10,0 10,10\nPEDIT #1 E 0,0 I 5,-5 _");
    assert!(p.verts.len() == 4 && at(p.verts[1].p, 5., -5.));
    let p = one("PLINE 0,0 10,0 10,10\nREVERSE #1 _");
    assert!(at(p.verts[0].p, 10., 10.));
    let s = run("LINE 0,0 10,0\nLINE 10,0 10,10\nPEDIT #1 J #2 _ _");
    assert!(s.doc.len() == 1 && matches!(&kinds(&s)[0], Kind::Polyline(p) if p.verts.len() == 3));

    // The vertices only pull: (0,0) + 2 (10,20) + (20,0) over 4 in the middle.
    let curve = |t: &str| if let Kind::Spline(p) = kinds(&run(t)).remove(0) { Kind::Spline(p) } else { panic!("{t}") };
    let c = curve("PLINE 0,0 10,20 20,0\nPEDIT #1 S").curves().remove(0);
    assert!(at(c.start(), 0., 0.) && at(c.point(0.5), 10., 10.) && at(c.end(), 20., 0.));
    // A closed one passes by all of them: (0,0) + 4 (10,0) + (10,10) over 6 at its start.
    let k = curve("RECTANG 0,0 10,10\nPEDIT #1 S");
    let c = k.curves().remove(0);
    assert!(k.is_closed() && at(c.start(), 50. / 6., 10. / 6.) && at(c.point(0.5), 10. / 6., 50. / 6.), "{c:?}");
    assert!(Session::default().script("PLINE 0,0 10,0\nPEDIT #1 S").is_err());

    let s = run("LINE 0,0 10,0\nLINE 20,10 30,10\nBLEND 9,0 21,10");
    let Kind::Spline(b) = &kinds(&s)[2] else { panic!() };
    let c = Kind::Spline(b.clone()).curves();
    assert!(at(c[0].point(0.), 10., 0.) && at(c[c.len() - 1].point(1.), 20., 10.));

    // The part inside is 20 of 40.
    let cut = |side: &str| run(&format!("CIRCLE 0,0 10\nLINE -20,0 20,0\nEXTRIM #1 {side}")).doc.iter().skip(1).map(|(_, e)| length(&e.kind)).sum::<f64>();
    assert!(close(cut("0,0"), 20.) && close(cut("50,0"), 20.));
    let s = run("CIRCLE 0,0 10\nLINE -20,0 20,0\nEXTRIM #1 0,0");
    assert_eq!(s.doc.len(), 3);
    let s = run("LINE 0,0 10,0\nBREAKATPOINT #1 4,0");
    assert!(s.doc.len() == 2 && close(length(&kinds(&s)[0]) + length(&kinds(&s)[1]), 10.));

    let s = run("CIRCLE 0,0 1\nLINE 0,0 90,0\nARRAYPATH #1 _ 1,0 4 N");
    let x: Vec<f64> = kinds(&s).iter().filter_map(|k| if let Kind::Circle { c, .. } = k { Some(c.x) } else { None }).collect();
    assert!(x.len() == 4 && [0., 30., 60., 90.].iter().all(|w| x.iter().any(|x| close(*x, *w))), "{x:?}");
    let s = run("LINE 0,0 10,0\nERASE #1 _\nOOPS");
    assert_eq!(s.doc.len(), 1);
}

#[test]
fn texts_in_order() {
    let t = "TEXT 0,0 5 0 \"abc\"\nTEXT 0,20 5 0 \"Def g\"\n";
    let after = |c: &str| texts(&run(&format!("{t}{c}")));
    assert_eq!(after("TCASE ALL _ U"), ["ABC", "DEF G"]);
    assert_eq!(after("TCASE ALL _ T"), ["Abc", "Def G"]);
    assert_eq!(after("TCASE ALL _ O"), ["ABC", "dEF G"]);
    // From the top down.
    assert_eq!(after("TCOUNT ALL _ Y 10 5 O"), ["15", "10"]);
    assert_eq!(after("TCOUNT #1 #2 _ S 1 1 S").len(), 2);
    let s = run(&format!("{t}SCALETEXT ALL _ E 10\nTORIENT ALL _ 90"));
    assert!(kinds(&s).iter().all(|k| matches!(k, Kind::Text(t) if t.height == 10. && close(t.rotation, std::f64::consts::FRAC_PI_2))));
    // The words stay where they are.
    let before = run(t).doc.extents();
    let s = run(&format!("{t}JUSTIFYTEXT ALL _ MC"));
    let b = s.doc.extents();
    assert!(b.min.near(before.min, 1e-6) && b.max.near(before.max, 1e-6));
    let s = run(&format!("{t}TXT2MTXT ALL _"));
    assert_eq!(texts(&s), ["Def g\nabc"]);
    let s = run("TEXT 0,0 5 0 \"abcdef\"\nTEXTFIT #1 60");
    assert!((s.doc.extents().size().x - 60.).abs() < 0.5, "{:?}", s.doc.extents());
}

fn dims(s: &Session) -> Vec<(String, f64)> {
    s.doc.iter().filter_map(|(_, e)| if let Kind::Dimension(d) = &e.kind { Some((d.label(), d.measurement())) } else { None }).collect()
}

#[test]
fn dimensions_go_on_from_the_right_one() {
    let v = |s: &str| dims(&run(s)).into_iter().map(|d| (d.1 * 1e6).round() / 1e6).collect::<Vec<_>>();
    let last = |s: &str| kinds(&run(s)).into_iter().rev().find_map(|k| if let Kind::Dimension(d) = k { Some(d.kind) } else { None }).unwrap();
    // The lines of 200,0 go to 0° and 45°. No linear dimension is continued behind one's back.
    let angle = "DIMLINEAR 0,0 100,0 50,20\nLINE 200,0 300,0 _\nLINE 200,0 270,70 _\nDIMANGULAR 250,0 235,35 260,20\n";
    assert_eq!(v(&format!("{angle}DIMCONTINUE 200,50 100,0 _")), [100., 45., 45., 90.]);
    assert_eq!(v(&format!("{angle}DIMBASELINE 200,50 100,0 _")), [100., 45., 90., 180.]);
    let DimKind::Angular { v: c, at: p, .. } = last(&format!("{angle}DIMCONTINUE 200,50 _")) else { panic!() };
    // On the same arc, between 45° and 90°.
    assert!(close(c.dist(p), 60f64.hypot(20.)) && close((p - c).angle().to_degrees(), 67.5));
    // Each one further out, by three times the height of the text.
    let DimKind::Angular { v: c, at: p, .. } = last(&format!("{angle}DIMBASELINE 200,50 _")) else { panic!() };
    let pitch = 3. * run("").doc.settings().dim_style().text_height;
    assert!(close(c.dist(p), 60f64.hypot(20.) + pitch));
    // The second line lies clockwise of the first: it goes on that way, in one command and in the next.
    let turned = angle.replace("250,0 235,35", "235,35 250,0");
    assert_eq!(v(&format!("{turned}DIMCONTINUE 200,-50 _\nDIMCONTINUE 150,-50 _")), [100., 45., 90., 45.]);
    assert_eq!(v(&format!("{turned}DIMBASELINE 200,-50 _")), [100., 45., 135.]);
    // Ordinates end on the same line, and stay with their axis.
    let ordinate = "DIMLINEAR 0,0 100,0 50,20\nDIMORDINATE O 5,5 25,15 X 25,40\n";
    for c in ["DIMCONTINUE", "DIMBASELINE"] {
        assert_eq!(v(&format!("{ordinate}{c} 45,18 65,0 _")), [100., 20., 40., 60.]);
        assert!(matches!(last(&format!("{ordinate}{c} 45,18 _")), DimKind::Ordinate { on, at: p, y: false, .. } if at(on, 45., 18.) && at(p, 45., 40.)));
    }
    // A radius is no start, so it asks.
    assert!(Session::default().script("CIRCLE 0,0 5\nDIMLINEAR 0,0 10,0 0,20\nDIMRADIUS #1 9,9\nDIMCONTINUE 30,0 _").is_err());
    assert_eq!(v("CIRCLE 0,0 5\nDIMLINEAR 0,0 10,0 0,20\nDIMRADIUS #1 9,9\nDIMCONTINUE #2 30,0 _"), [10., 5., 20.]);

    // From the extension line nearer to where it was picked, whether by S or Enter.
    let two = "DIMLINEAR 0,0 100,0 50,20\nDIMLINEAR 500,0 530,0 510,20\n";
    for (words, size) in [("S 5,20 -50,0", 50.), ("_ 5,20 -50,0", 50.), ("S 95,20 150,0", 50.), ("S #1 150,0", 50.), ("550,0", 20.)] {
        assert_eq!(v(&format!("{two}DIMCONTINUE {words} _")), [100., 30., size], "{words}");
    }
    for (words, size) in [("S 95,20 -50,0", 150.), ("S #1 150,0", 150.), ("550,0", 50.)] {
        assert_eq!(v(&format!("{two}DIMBASELINE {words} _")), [100., 30., size], "{words}");
    }
    // U takes back one of them. Enter twice ends it with nothing done.
    assert_eq!(v(&format!("{two}DIMCONTINUE 550,0 590,0 U 560,0 _")), [100., 30., 20., 10.]);
    assert_eq!(v(&format!("{two}DIMCONTINUE _ _")), [100., 30.]);
    // Layer and style are those of the one it goes on from, the rest is current.
    let s = run("LAYER M X\nDIMLINEAR 0,0 100,0 50,20\nLAYER S 0\nDIMSTYLE T 7\nDIMCONTINUE 150,0 _");
    let d = s.doc.iter().map(|x| x.1.clone()).collect::<Vec<_>>();
    assert_eq!(s.doc.tables().layer(d[1].props.layer).name.as_ref() as &str, "X");
    let (Kind::Dimension(a), Kind::Dimension(b)) = (&d[0].kind, &d[1].kind) else { panic!() };
    assert_eq!(a.style, b.style);
    // What is not seen is not gone on from.
    assert!(Session::default().script("LAYER M X\nDIMLINEAR 0,0 100,0 50,20\nLAYER S 0\nLAYER OFF X\nDIMCONTINUE 150,0 _").is_err());
}

#[test]
fn more_dimensions() {
    let v = |s: &str| dims(&run(s)).into_iter().map(|d| d.1.round()).collect::<Vec<_>>();
    assert_eq!(v("DIMLINEAR 0,0 10,0 0,20\nDIMBASELINE 30,0 60,0 _"), [10., 30., 60.]);
    assert_eq!(v("DIMORDINATE O 5,5 25,15 X 25,40\nDIMORDINATE 25,15 Y 50,15"), [20., 10.]);
    let s = run("ARC C 0,0 10,0 A 90\nDIMARC #1 20,20");
    assert!(close(dims(&s)[0].1, 5. * std::f64::consts::PI) && dims(&s)[0].0.starts_with('⌒'), "{:?}", dims(&s));
    assert_eq!(v("LINE 0,0 10,0\nLINE 10,0 10,5\nLINE 40,0 40,9\nQDIM ALL _ 20,-20"), [10., 30.]);
    // The second line 10 above the first.
    let s = run("DIMLINEAR 0,0 10,0 0,20\nDIMLINEAR 0,0 30,0 0,22\nDIMSPACE #1 #2 _ 10");
    let Kind::Dimension(d) = &kinds(&s)[1] else { panic!() };
    assert!(d.parts().iter().any(|k| matches!(k, Kind::Line { a, b } if close(a.y, 30.) && close(b.y, 30.))), "{:?}", d.parts());
    assert_eq!(dims(&run("DIMLINEAR 0,0 10,0 0,20\nDIMEDIT N \"2×<>\" #1 _"))[0].0, "2×10");
    let s = run("CIRCLE 50,50 10\nCENTERMARK #1 _\nLINE 0,0 100,0\nLINE 0,10 100,10\nCENTERLINE 50,0 50,10");
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Line { a, b } if close(a.y, 5.) && close(b.y, 5.))));
    assert!(s.doc.len() > 5);
    let s = run("TOLERANCE POS 0.05 A 10,10");
    assert!(matches!(&kinds(&s)[..], [Kind::Insert(_)]));
    assert!(Session::default().script("TOLERANCE NONSENSE 0.1 0,0").is_err());
}

#[test]
fn layers_all_at_once() {
    let start = "LAYER M a\nLINE 0,0 10,0\nLAYER M b\nLINE 0,5 10,5\nLAYER S 0\nLINE 0,9 10,9\n";
    let s = run(&format!("{start}LAYMCH #1 _ #2"));
    assert_eq!(layer_of(&s, 1), "b");
    let s = run(&format!("{start}LAYCUR #1 #2 _"));
    assert!(layer_of(&s, 1) == "0" && layer_of(&s, 2) == "0");
    let s = run(&format!("{start}COPYTOLAYER #1 _ N b 0,0 0,100"));
    assert!(s.doc.len() == 4 && layer_of(&s, 4) == "b" && at(s.doc.extents().max, 10., 100.));
    let s = run(&format!("{start}LAYMRG #1 _ #2"));
    assert!(layer_of(&s, 1) == "b" && s.doc.tables().layer_by_name("a").is_none());
    let mut s = run(&format!("{start}LAYDEL N a Y"));
    assert!(s.doc.len() == 2 && s.doc.tables().layer_by_name("a").is_none());
    assert!(s.script("LAYDEL N 0 Y").is_err());
    let seen = |s: &Session| s.doc.tables().layers.values().filter(|l| l.visible).count();
    let mut s = run(&format!("{start}LAYERSTATE S all\nLAYER OFF a,b"));
    assert_eq!(seen(&s), 1);
    s.script("LAYERP").unwrap();
    assert_eq!(seen(&s), 3);
    s.script("LAYER OFF a,b\nLAYERSTATE R all").unwrap();
    assert_eq!(seen(&s), 3);
    s.script("LAYER OFF a,b\nLAYON").unwrap();
    assert_eq!(seen(&s), 3);
    assert!(s.script("LAYERSTATE R nothing").is_err());
    let s = run("LINE 0,0 1,1\nCHPROP #1 _ C 1 _\nSETBYLAYER #1 _");
    assert_eq!(s.doc.get(1).unwrap().props.color, Color::ByLayer);
}

#[test]
fn groups_and_blocks() {
    let mut s = run("LINE 0,0 10,0\nLINE 0,5 10,5\nLINE 0,9 10,9\nGROUP #1 #2 _");
    s.click(vec2(5., 0.));
    assert_eq!(s.selection.iter().copied().collect::<Vec<_>>(), [1, 2]);
    s.cancel();
    s.selection.clear();
    // A copy is a group of its own.
    s.script("COPY #1 #2 _ 0,0 0,50 _").unwrap();
    let g = |i: Id| s.doc.get(i).unwrap().props.group;
    assert!(g(4).is_some() && g(4) == g(5) && g(4) != g(1) && g(3).is_none());
    s.script("UNGROUP #1 _").unwrap();
    assert!(s.doc.get(2).unwrap().props.group.is_none() && s.doc.get(4).unwrap().props.group.is_some());

    let mut s = run("CIRCLE 0,0 5\nATTDEF \"no\" \"1\" 0,0 3 0\nBLOCK valve 0,0 #1 #2 _\nINSERT valve 50,0 1 1 0");
    assert_eq!(s.doc.tables().blocks.get("valve").unwrap().attdefs.len(), 1);
    let shown = |s: &Session| s.doc.iter().flat_map(|(_, e)| s.doc.expand(e)).filter_map(|e| if let Kind::Text(t) = e.kind { Some(t.content) } else { None }).collect::<Vec<_>>();
    assert!(shown(&s).contains(&"1".to_string()), "{:?}", shown(&s));
    s.script("LINE 0,0 1,0\nBLOCK other 0,0 LAST _\nINSERT valve 70,0 1 1 0\nCOUNT _").unwrap();
    assert!(said(&s, "valve × "));
    // Only the selected ones.
    let last = s.doc.last_id().unwrap();
    s.script("BLOCKREPLACE * LAST _ other").unwrap();
    let of = |s: &Session, n: &str| kinds(s).iter().filter(|k| matches!(k, Kind::Insert(i) if &*i.block == n)).count();
    assert!(matches!(&s.doc.get(last).unwrap().kind, Kind::Insert(i) if &*i.block == "other") && of(&s, "valve") > 0);
    s.script("BLOCKREPLACE valve other").unwrap();
    assert!(kinds(&s).iter().all(|k| !matches!(k, Kind::Insert(i) if &*i.block == "valve")));
    s.script("RENAME B other new").unwrap();
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Insert(i) if &*i.block == "new")) && !s.doc.tables().blocks.contains_key("other"));
}

#[test]
fn clipboard_and_measures() {
    let s = run("LINE 0,0 10,0\nCOPYBASE 0,0 #1 _\nPASTECLIP 100,100\nPASTEORIG\nPASTEBLOCK 0,50");
    assert!(s.doc.len() == 4 && at(s.doc.extents().max, 110., 100.));
    assert!(matches!(kinds(&s)[3], Kind::Insert(_)));
    let s = run("LINE 0,0 10,0\nCUTBASE 0,0 #1 _\nPASTECLIP 5,5");
    assert!(s.doc.len() == 1 && at(s.doc.extents().min, 5., 5.));
    // b h³ / 12 for 20 × 10: about the horizontal axis 1666.67, about the other 6666.67.
    let s = run("RECTANG 0,0 20,10\nMASSPROP #1 _");
    assert!(said(&s, "Area 200, perimeter 60") && said(&s, "Centroid X 10, Y 5") && said(&s, "1666.6") && said(&s, "6666.6"), "{:?}", s.log);
    // Two of them have their centroid between them.
    let s = run("RECTANG 0,0 10,10\nRECTANG 30,0 40,10\nMASSPROP #1 #2 _");
    assert!(said(&s, "Area 200, perimeter 80") && said(&s, "Centroid X 20, Y 5"), "{:?}", s.log);
    let s = run("CIRCLE 0,0 7\nMEASUREGEOM R #1\nMEASUREGEOM A 0,0 10,0 0,10");
    assert!(said(&s, "Radius 7, diameter 14") && said(&s, "Angle 90°"));
    let s = run("VIEW W left 0,0 10,10");
    assert_eq!(s.doc.tables().views["left"], BBox::new(Vec2::ZERO, vec2(10., 10.)));
    assert!(Session::default().script("VIEW R nothing").is_err());
}

#[test]
fn from_the_sheet_to_the_model() {
    // At 1:10, 5 mm on the sheet are 50 in the model.
    let s = run("LINE 0,0 1000,0\nLAYOUT N A\nLAYOUT S A\nMVIEW S 10 0,0 100,100\nLINE 50,50 55,50\nCHSPACE LAST _\nMODEL");
    assert_eq!(s.doc.count_in(MODEL), 2);
    assert!(kinds(&s).iter().any(|k| close(length(k), 50.)), "{:?}", kinds(&s));
    let s = run("LINE 0,0 10,0\nLINE 0,5 10,5\nBLOCK b 0,0 #1 #2 _\nINSERT b 100,0 1 1 0\nNCOPY 105,5 _ 0,0 0,50");
    assert!(kinds(&s).iter().any(|k| matches!(k, Kind::Line { a, b } if close(a.y, 55.) && close(b.y, 55.) && close((b.x - a.x).abs(), 10.))), "{:?}", kinds(&s));
}

#[test]
fn problems_know_their_place() {
    let near = |b: BBox, c: BBox| b.min.near(c.min, 1e-6) && b.max.near(c.max, 1e-6);
    // Two lines 0.2 short of each other, a line drawn twice, and a text through which it runs.
    let s = run("LINE 0,0 50,0\nLINE 50.2,0 50.2,30\nLINE 100,100 150,100\nLINE 100,100 150,100\nTEXT 200,50 5 0 \"ABC\"\nLINE 190,52.5 240,52.5");
    let v = check::check(&s.doc);
    assert_eq!(v.len(), 3, "{v:#?}");
    let of = |w: &str| v.iter().find(|p| p.english().contains(w)).unwrap_or_else(|| panic!("{w}: {v:#?}"));
    let gap = of("they should meet");
    assert!(gap.ids == [1, 2] && near(gap.at, BBox::new(vec2(50., 0.), vec2(50.2, 0.))), "{gap:?}");
    let twice = of("Drawn twice");
    assert!(twice.ids == [4] && near(twice.at, BBox::new(vec2(100., 100.), vec2(150., 100.))), "{twice:?}");
    assert_eq!(of("is crossed by").ids, [6, 5]);
    // Many lines through one text are one mistake.
    let v = check::check(&run("TEXT 200,50 5 0 \"A　B\"\nLINE 190,52 240,52\nLINE 190,53 240,53").doc);
    assert!(v.len() == 1 && v[0].ids == [2, 3, 1] && v[0].english().contains("The text \"A　B\" (#1)") && v[0].english().ends_with("crossed by #2-3"), "{v:?}");
    // What nobody can see on paper is no gap: a thousandth of a millimetre there, 0.1 at 1:100.
    let gaps = |scale: u32, gap: f64| check::check(&run(&format!("DWGSCALE {scale}\nLINE 0,0 500,0\nLINE {},0 {0},300", 500.0 + gap)).doc).iter().filter(|p| p.english().contains("should meet")).count();
    assert_eq!((gaps(1, 0.05), gaps(100, 0.05), gaps(100, 0.2)), (1, 0, 1));
    // On a layout, and with its name in front.
    let s = run("LINE 0,0 50,0\nLAYOUT N P1\nLAYOUT S P1\nMVIEW F\nLINE 1000,0 1100,0\nMODEL");
    let v = check::check(&s.doc);
    let far = v.iter().find(|p| p.english().starts_with("P1: Beyond the sheet")).unwrap_or_else(|| panic!("{v:#?}"));
    assert!(far.space != MODEL && far.at.min.x == 1000.0 && far.ids.len() == 1);
    assert!(v.iter().all(|p| !p.at.is_empty()));
    // Told together, looked at one by one.
    let s = run("LINE 0,0 9,0\nLINE 0,0 9,0\nLINE 50,0 59,0\nLINE 50,0 59,0");
    let v = check::check(&s.doc);
    assert_eq!(v.len(), 1);
    assert!(v[0].english().contains("place: #2,#4. Undo by ERASE #2 #4"), "{v:?}");
    let v = v[0].clone().each(&s.doc);
    assert_eq!(v.iter().map(|p| (p.at.min.x, p.ids[0])).collect::<Vec<_>>(), [(0.0, 2), (50.0, 4)]);
    assert!(v[1].english().ends_with("place: #4. Undo by ERASE #4"));
}

#[test]
fn check_as_a_command() {
    assert!(said(&run("LINE 0,0 50,0\nCHECK"), "No problems found"));
    // Two lamps need two names. The ends of a section or a grid line, and equal doors, share one.
    assert!(said(&run("SYMBOL SEQ_GL T GL1 0,0\nSYMBOL SEQ_GL T GL1 0,50\nCHECK"), "2 devices are called GL1"));
    for s in ["ME_CUT", "ME_RUN", "AR_SECTION", "AR_GRID", "AR_OPENING"] {
        assert!(said(&run(&format!("SYMBOL {s} T A 50,50\nSYMBOL {s} T A 50,100\nCHECK")), "No problems found"), "{s}");
    }
    assert!(said(&run("LINE 0,0 50,0\nLINE 0,0 50,0\nCHECK"), "Drawn twice in the same place: #2"));
}

#[test]
fn title_blocks_give_the_scale() {
    let told = |s: &str| -> Vec<(String, Vec<Id>)> {
        let v = check::check(&run(s).doc).into_iter().map(|p| (p.english(), p.ids));
        v.filter(|p| p.0.contains("The title block says")).collect()
    };
    // The title block begins at 290,10 mm, and the scale is 60,4.5 further.
    let frame = "PAPER A3\nDWGSCALE 50\nFRAME A 1 B\n";
    assert_eq!(told(frame), []);
    assert_eq!(told(&format!("{frame}DWGSCALE 100")), [("The title block says 1:50 (#13) at 17500,725, but the scale is 1:100".into(), vec![13])]);
    assert_eq!(told("PAPER A3\nDWGSCALE 0.5\nFRAME A 1 B\nDWGSCALE 1")[0].0, "The title block says 2:1 (#13) at 175,7.25, but the scale is 1:1");

    // Written in other ways; what is no scale, or one of several, is left alone.
    let as_text = |s: &str| told(&format!("{frame}DWGSCALE 100\nFIND \"1:50\" \"{s}\"")).len();
    for t in ["1/50", "S=1:50", "Ｓ＝１／５０", "SCALE 1:50", "縮尺 1/50 (A3)", "1:2,500"] {
        assert_eq!(as_text(t), 1, "{t}");
    }
    for t in ["NTS", "As shown", "1:100", "1/100", "S=1/100 (A3)", "11:30", "1:50, 1:10", "-"] {
        assert_eq!(as_text(t), 0, "{t}");
    }
    let more = |s: &str| told(&format!("{frame}DWGSCALE 100\nLAYER S FRAME\nTEXT 14600,1000 150 0 \"{s}\"")).len();
    assert_eq!((more("S=1:20"), more("1:100"), more("B")), (0, 0, 1));
    // The first of three sheets is no scale, whether the value is below the word or beside it.
    assert_eq!(told("PAPER A3\nFRAME A 1/3 B\nFIND \"1:1\" NTS"), []);
    let rows = |scale: &str| told(&format!("DWGSCALE 1\nLAYER M FRAME\nTEXT 300,30 3 0 尺度\nTEXT 330,30 3 0 {scale}\nTEXT 300,22 3 0 図番\nTEXT 330,22 3 0 1/3")).len();
    assert_eq!((rows("1/50"), rows("NTS")), (1, 0));

    // On a layout it is that of a viewport. Without one nobody can tell.
    let sheet = "LINE 0,0 5000,0\nLAYOUT N P\nLAYOUT S P\nPAPER A3\nMVIEW S 50 20,50 200,200\nFRAME A 1 B\n";
    let other = |s: &str| told(&format!("{sheet}FIND \"1:50\" \"1:20\"\n{s}"));
    assert_eq!(told(sheet), []);
    let v = other("");
    assert!(v.len() == 1 && v[0].0.starts_with("P: The title block says 1:20 (#") && v[0].0.ends_with("but the scale is 1:50"), "{v:?}");
    assert_eq!(other("MVIEW S 20 210,50 400,200"), []);
    assert!(other("MVIEW S 10 210,50 400,200")[0].0.ends_with("but the scale is 1:10, 1:50"));
    assert_eq!(told("LAYOUT N P\nLAYOUT S P\nPAPER A3\nFRAME A 1 B\nFIND \"1:1\" \"1:50\""), []);
}

/// The coil of a contact is often on another sheet.
#[test]
fn circuits_go_on_over_sheets() {
    let start = "SYMBOL SEQ_COIL T MC1 V S-T10 50,50\nSYMBOL SEQ_PB_A T PB1 V red 20,50\nLAYOUT N E1\nLAYOUT N E2\nLAYOUT N E3\nLAYOUT S E1\nSYMBOL SEQ_A T MC1 30,30\nSYMBOL SEQ_PB_A T PB1 60,30\n";
    let names = |s: &Session| {
        let v = check::check(&s.doc).into_iter().filter(|p| !p.english().contains("is not connected"));
        v.map(|p| (p.english(), p.ids)).collect::<Vec<_>>()
    };
    let parts = |s: &Session| shaku_symbols::schematic::parts(&s.doc).iter().map(|p| (p.symbol.id, p.tags.join(" "), p.count)).collect::<Vec<_>>();
    let s = run(&format!("{start}COILREF"));
    assert_eq!(names(&s), []);
    assert!(!said(&s, "Contacts without a coil"));
    assert_eq!(parts(&s), [("SEQ_PB_A", "PB1".into(), 1), ("SEQ_COIL", "MC1".into(), 1)]);

    // A number is free if no sheet has it.
    let s = run(&format!("{start}SYMBOL SEQ_A T MC9 90,30\nLAYOUT S E2\nSYMBOL SEQ_COIL T MC2 V S-T10 30,30\nSYMBOL SEQ_PL 60,30\nLAYOUT S E3\nSYMBOL SEQ_PL 30,30\nSYMBOL SEQ_PL 60,30"));
    assert_eq!(names(&s), [("E1: Contact MC9 (#5) has no coil".into(), vec![5])]);
    let all = [("SEQ_A", "MC9".into(), 1), ("SEQ_PB_A", "PB1".into(), 1), ("SEQ_COIL", "MC1 MC2".into(), 2), ("SEQ_PL", "PL1 PL2 PL3".into(), 3)];
    assert_eq!(parts(&s), all);

    // Told once, with the sheets, also when none is in the model.
    let s = run(&format!("{start}SYMBOL SEQ_PL T PL1 90,30\nLAYOUT S E3\nSYMBOL SEQ_COIL T MC1 30,30\nSYMBOL SEQ_PL T PL1 60,30\nSYMBOL SEQ_PL T PL1 90,30"));
    let twice = [("2 coils are called MC1: #1, E3: #6".into(), vec![1, 6]), ("E1: 3 devices are called PL1: #5, E3: #7-8".into(), vec![5, 7, 8])];
    assert_eq!(names(&s), twice);
}

#[test]
fn dimensions_say_what_they_measure() {
    let told = |s: &str| -> Vec<(String, Vec<Id>)> {
        let v = check::check(&run(s).doc).into_iter().map(|p| (p.english(), p.ids));
        v.filter(|p| p.0.contains("but measures") || p.0.contains("add up to")).collect()
    };
    let one = |text: &str| told(&format!("DIMLINEAR 0,0 3000,0 100,-1000\nDIMEDIT N \"{text}\" L _"));
    let v = one("2500");
    assert!(v.len() == 1 && v[0].1 == [1] && v[0].0.ends_with("says 2500, but measures 3000"), "{v:?}");
    // One short is wrong. So is a zero too few, but metres on a drawing in millimetres are not.
    for t in ["2999", "300", "3,100", "φ2500"] {
        assert_eq!(one(t).len(), 1, "{t}");
    }
    for t in ["3000", "3,000", "3000.0", "3", "3-1000", "<>", "<> or less", "W"] {
        assert_eq!(one(t), [], "{t}");
    }
    // Drawn twice as large as it is, which the style knows.
    let half = |text: &str| {
        let mut d = run("DIMLINEAR 0,0 3000,0 100,-1000").doc;
        let mut e = Entity::clone(d.get(1).expect("the dimension"));
        let Kind::Dimension(x) = &mut e.kind else { panic!() };
        (x.style.factor, x.text) = (0.5, Some(text.into()));
        d.replace(1, e);
        check::check(&d).iter().filter(|p| p.english().contains("but measures 1500")).count()
    };
    assert_eq!((half("1500"), half("3000")), (0, 1));

    // Thirds of 1000: 333.33 three times. Whoever writes one as 333.34 has mended it.
    let thirds = "DIMLINEAR 0,0 {1000/3},0 100,-10\nDIMLINEAR {1000/3},0 {2000/3},0 400,-10\nDIMLINEAR {2000/3},0 1000,0 700,-10\nDIMLINEAR 0,0 1000,0 100,-20";
    let v = told(thirds);
    assert!(v.len() == 1 && v[0].1 == [1, 2, 3, 4] && v[0].0 == "Dimensions #1-3 add up to 999.99, but #4 over the same length says 1000", "{v:?}");
    assert_eq!(told(&format!("{thirds}\nDIMEDIT N \"333.34\" #2 _")), []);
    // Upright, from right to left, and one level only: 500 + 500 is right.
    let up = "DIMLINEAR 0,1000 0,{2000/3} -10,900\nDIMLINEAR 0,{2000/3} 0,{1000/3} -10,500\nDIMLINEAR 0,{1000/3} 0,0 -10,100\nDIMLINEAR 0,0 0,500 -20,100\nDIMLINEAR 0,500 0,1000 -20,700\nDIMLINEAR 0,0 0,1000 -30,100";
    assert_eq!(told(up), []);
    assert_eq!(told(&up.replace("-30,100", "-12,100")).len(), 1);
    assert_eq!(told("DIMSTYLE P 8 _\nDIMLINEAR 0,0 {1e10/3},0 100,-10\nDIMLINEAR {1e10/3},0 1e10,0 5e9,-10\nDIMLINEAR 0,0 1e10,0 100,-20"), []);
    // A part that is wrong is told once, and a gap makes no sum.
    let v = told("DIMLINEAR 0,0 400,0 100,-10\nDIMLINEAR 400,0 1000,0 500,-10\nDIMLINEAR 0,0 1000,0 100,-20\nDIMEDIT N \"500\" #2 _");
    assert!(v.len() == 1 && v[0].1 == [2], "{v:?}");
    assert_eq!(told("DIMLINEAR 0,0 400,0 100,-10\nDIMLINEAR 500,0 1000,0 600,-10\nDIMLINEAR 0,0 1000,0 100,-20"), []);
}

/// How the right command is found, in English. Japanese is in its own test, as the language holds for the whole program.
#[test]
fn a_few_letters_find_the_command() {
    let first = |q: &str, used: &[&str]| search::search(q, &used.iter().map(|s| s.to_string()).collect::<Vec<_>>()).first().map_or("", |c| c.name);
    for (q, name) in [("l", "LINE"), ("lmc", "LAYMCUR"), ("offs", "OFFSET"), ("dimr", "DIMRADIUS"), ("tmt", "TXT2MTXT"), ("nested", "NCOPY"), ("ido", "")] {
        assert_eq!(first(q, &[]), name, "{q}");
    }
    // What was used last comes first, but never before a name or short form that is typed in full.
    assert_eq!((first("lay", &["LAYDEL", "LAYISO"]), first("lay", &["LAYISO"]), first("l", &["LAYISO"])), ("LAYDEL", "LAYISO", "LINE"));
    // A better fit is not pushed away by an older habit.
    assert_eq!(first("offs", &["ISOLATEOBJECTS", "ORTHO"]), "OFFSET");
    assert!(search::search("", &[]).is_empty() && search::search("line 0,0", &[]).is_empty() && search::search("0,0", &[]).is_empty() && search::search("線、é", &[]).is_empty());
}

/// Keys with the Enter behind them, for the shortest way to each command.
#[test]
fn no_command_needs_many_keys() {
    let keys = |c: &cmd::Command| {
        let mut ways: Vec<String> = std::iter::once(&c.name).chain(c.alias).filter(|n| n.is_ascii()).flat_map(|n| (1..=n.len()).map(move |i| n[..i].to_string())).collect();
        let n = c.name.as_bytes();
        for i in 1..n.len() {
            for j in i + 1..=n.len() {
                ways.push([&n[..1], &n[i..=i], n.get(j..=j).unwrap_or_default()].concat().iter().map(|b| *b as char).collect());
            }
        }
        ways.sort_by_key(|w| w.len());
        ways.iter().find(|w| search::search(w, &[]).first().is_some_and(|f| f.name == c.name)).map_or(99, |w| w.len() + 1)
    };
    let all: Vec<(usize, &str)> = cmd::COMMANDS.iter().map(|c| (keys(c), c.name)).collect();
    let long: Vec<_> = all.iter().filter(|k| k.0 > 6).collect();
    println!("{:.2} keys on average, long: {long:?}", all.iter().map(|k| k.0).sum::<usize>() as f64 / all.len() as f64);
    assert!(long.len() <= 5, "{long:?}");
}

#[test]
fn the_last_change_again_on_other_objects() {
    let ends = |s: &Session, id: Id| match s.doc.get(id).unwrap().kind {
        Kind::Line { a, b } => (a, b),
        ref k => panic!("{k:?}"),
    };
    let near = |x: (Vec2, Vec2), y: (f64, f64, f64, f64)| assert!(x.0.near(vec2(y.0, y.1), 1e-6) && x.1.near(vec2(y.2, y.3), 1e-6), "{x:?} {y:?}");
    let mut s = run("LINE 0,0 10,0\nLINE 100,0 120,0\nLINE 200,50 210,50\nMOVE #1 _ 0,0 0,910");
    // What is selected already is taken at once.
    s.selection = [2].into();
    s.submit(".");
    assert!(s.command().is_none() && said(&s, "Repeats: Move"));
    near(ends(&s, 2), (100., 910., 120., 910.));
    // The next one as well, and undo takes back one of them.
    s.script(". #3 _\nU").unwrap();
    near(ends(&s, 3), (200., 50., 210., 50.));
    near(ends(&s, 2), (100., 910., 120., 910.));
    // Looking around in between changes nothing about it.
    s.script("ZOOM E\nLIST #1 _\n. #3 _").unwrap();
    near(ends(&s, 3), (200., 960., 210., 960.));
    // The values can be adjusted as if it had been typed out.
    let i = s.adjustable().unwrap().1.last().unwrap().index;
    assert!(s.adjust(i, Value::Polar(5., 90.)));
    near(ends(&s, 3), (200., 55., 210., 55.));
    s.script(". #1 _").unwrap();
    near(ends(&s, 1), (0., 915., 10., 915.));

    // A base point on the object goes along to the same place of a larger one, …
    let s = run("LINE 0,0 10,0\nLINE 100,0 120,0\nROTATE #1 _ 10,0 90\n. #2 _");
    near(ends(&s, 2), (120., -20., 120., 0.));
    // … one elsewhere is a place of the drawing.
    let s = run("LINE 10,0 20,0\nLINE 0,30 0,50\nROTATE #1 _ 0,0 90\n. #2 _");
    near(ends(&s, 2), (-30., 0., -50., 0.));
    // The first of two selections is replaced.
    let s = run("LINE 0,0 9,0\nLINE 0,5 9,5\nCIRCLE 50,50 5\nLAYER M A\nCIRCLE 60,60 5\nMATCHPROP #4 #1 _\n. #3 _");
    assert!(s.doc.get(3).unwrap().props.layer == s.doc.get(4).unwrap().props.layer && s.doc.get(2).unwrap().props.layer != s.doc.get(4).unwrap().props.layer);
    // Its other objects have to be there still.
    let mut s = run("LINE 0,0 9,0\nLINE 0,5 9,5\nLAYER M A\nCIRCLE 60,60 5\nMATCHPROP #3 #1 _");
    s.edit("test", |d| d.remove(3));
    assert!(s.script(". #2 _").unwrap_err().contains("no longer there"));
    // Picked by hand, the next object takes the place of what the command has left selected.
    let mut s = run("LINE 0,0 10,0\nLINE 0,50 10,50\nLINE 0,90 10,90");
    for t in ["ROTATE", "#1", "", "0,0", "90"] {
        s.submit(t);
    }
    assert_eq!(s.selection, [1].into());
    s.toggle(&[2], true);
    s.toggle(&[3], true);
    assert_eq!(s.selection, [2, 3].into());
    s.submit(".");
    near(ends(&s, 1), (0., 0., 0., 10.));
    // Around the left end of both together. A flat line has no upper or lower end, so that is their middle, 0,70.
    near(ends(&s, 2), (20., 70., 20., 80.));
    near(ends(&s, 3), (-20., 70., -20., 80.));
    // What was selected on purpose is added to.
    s.selection.clear();
    for t in ["SELECT", "#1", ""] {
        s.submit(t);
    }
    s.toggle(&[2], true);
    assert_eq!(s.selection, [1, 2].into());
    // Nothing to do at first.
    assert!(Session::default().script(".").unwrap_err().contains("Nothing to repeat"));
}

#[test]
fn the_last_change_again_in_another_place() {
    let s = run("RECTANG 0,0 30,10\n. 100,50\nLINE 0,0 10,0 10,5 _\n. 200,0");
    let boxes: Vec<BBox> = s.doc.iter().map(|(_, e)| s.doc.bbox_of(&e.kind)).collect();
    assert!(boxes[1].min.near(vec2(100., 50.), 1e-9) && boxes[1].max.near(vec2(130., 60.), 1e-9), "{boxes:?}");
    assert_eq!(boxes.len(), 6);
    assert!(boxes[5].max.near(vec2(210., 5.), 1e-9));
    // Ended with Escape.
    let mut s = Session::default();
    s.script("CIRCLE 0,0 5").unwrap();
    for t in ["LINE", "0,0", "10,0", "10,10"] {
        s.submit(t);
    }
    s.cancel();
    s.submit(".");
    let p = s.preview(vec2(50., 0.));
    assert_eq!(p.shown.len(), 2);
    s.submit("50,0");
    assert!(s.command().is_none() && s.doc.len() == 5);
    // A default that was taken is kept, whatever the default is by then.
    let mut s = run("POLYGON _ 0,0 I 10");
    s.env.sides = 3;
    s.script(". 50,0").unwrap();
    assert_eq!(s.doc.iter().last().unwrap().1.kind.curves().len(), 6);
}

#[test]
fn the_last_change_again_by_pointing() {
    let mut s = run("LINE 0,0 100,0\nLINE 0,50 100,50\nOFFSET 7 #1 50,10 _\nLINE 500,0 500,9\nOFFSET 7 #1 50,-10 _");
    let n = s.doc.len();
    s.submit(".");
    // The distance is known, the object is asked for.
    assert_eq!(s.ask().unwrap().want, Want::Pick);
    for t in ["#2", "50,60", ""] {
        s.submit(t);
    }
    assert!(s.command().is_none() && s.doc.len() == n + 1);
    let Kind::Line { a, .. } = s.doc.get(s.doc.last_id().unwrap()).unwrap().kind else { panic!() };
    assert!(close(a.y, 57.));
}

#[test]
fn commands_started_on_the_selected_object() {
    let on = |s: &mut Session, id: Id, cmd: &str, words: &str| {
        s.selection = [id].into();
        s.start_on(shaku_engine::find(cmd).unwrap(), words);
    };
    let mut s = run("LINE 0,0 10,0\nTEXT 0,20 3 0 \"a\"\nRECTANG 0,40 20,50");
    // The distance comes first, then the object is known.
    on(&mut s, 1, "OFFSET", "");
    s.submit("4");
    s.submit("5,9");
    assert!(matches!(s.doc.get(4).unwrap().kind, Kind::Line { a, b } if at(a, 0., 4.) && at(b, 10., 4.)), "{:?}", s.log);
    s.cancel();
    on(&mut s, 2, "TEXTEDIT", "");
    s.submit("b");
    assert!(matches!(&s.doc.get(2).unwrap().kind, Kind::Text(t) if t.content == "b"));
    on(&mut s, 3, "AREA", "O");
    assert!(said(&s, "Area 200"), "{:?}", s.log);
    on(&mut s, 3, "HATCH", "S");
    assert!(s.command().is_none() && matches!(kinds(&s).last(), Some(Kind::Hatch(_))));
    // Its first question alone: the second object is asked for.
    s.selection = [1, 4].into();
    s.start_on(shaku_engine::find("DIMSPACE").unwrap(), "");
    assert!(s.ask().is_some());
    // Typed, a command still asks.
    s.cancel();
    s.selection = [1].into();
    s.submit("OFFSET");
    s.submit("4");
    assert!(s.ask().is_some_and(|a| a.want == shaku_engine::Want::Pick));
}

#[test]
fn a_command_takes_only_what_was_chosen_for_it() {
    let lines = "LINE 0,0 10,0\nLINE 0,50 10,50\nLINE 0,90 10,90";
    let type_in = |s: &mut Session, words: &[&str]| words.iter().for_each(|w| s.submit(w));
    let left = |s: &Session| s.doc.iter().map(|x| x.0).collect::<Vec<_>>();
    let asks = |s: &Session| s.ask().is_some_and(|a| a.want == Want::Select) && s.selection.is_empty();
    for first in [&["ROTATE", "#1", "", "0,0", "90"][..], &["SCALE", "#1", "", "0,0", "2"], &["CHPROP", "#1", "", "C", "1", ""], &["GROUP", "#1,2", ""], &["LIST", "#1", ""], &["COPYCLIP", "#1", ""]] {
        let mut s = run(lines);
        type_in(&mut s, first);
        assert!(s.command().is_none() && !s.selection.is_empty(), "{first:?}");
        let was = s.selection.clone();
        s.submit("ERASE");
        assert!(asks(&s) && left(&s) == [1, 2, 3], "{first:?}");
        // They can still be had.
        s.submit("P");
        assert_eq!(s.selection, was, "{first:?}");
    }
    // Ended with Escape or by another command, it was not for the next one either.
    let mut s = run(lines);
    type_in(&mut s, &["ROTATE", "#1", ""]);
    s.cancel();
    s.submit("E");
    assert!(asks(&s));
    type_in(&mut s, &["#2", "MOVE"]);
    s.start(shaku_engine::find("ERASE").unwrap());
    assert!(asks(&s) && left(&s) == [1, 2, 3]);
    // A repeated command asks as well.
    s.cancel();
    type_in(&mut s, &["ROTATE", "#1", "", "0,0", "90", ""]);
    assert!(asks(&s));
    // What was chosen by hand, or with a command for that, is taken at once.
    for how in ["SELECT #1 _", "QSELECT LA 0 _", "hand", "the same by hand"] {
        let mut s = run(lines);
        if how.starts_with("the same") {
            type_in(&mut s, &["ROTATE", "#1", "", "0,0", "90"]);
        }
        if how.ends_with("hand") { s.toggle(&[1], true) } else { s.submit(how) }
        let n = s.selection.len();
        s.submit("ERASE");
        assert!(s.command().is_none() && n > 0 && s.doc.len() == 3 - n, "{how}");
    }
    // So is what the menu and the keys for it are about, and by AGAIN.
    let mut s = run(lines);
    type_in(&mut s, &["ROTATE", "#1", "", "0,0", "90", "."]);
    // Now upright, it turns around its middle, 0,5.
    assert!(s.command().is_none() && matches!(s.doc.get(1).unwrap().kind, Kind::Line { b, .. } if at(b, -5., 5.)), "{:?}", s.doc.get(1));
    s.start_on(shaku_engine::find("ERASE").unwrap(), "");
    assert_eq!(left(&s), [2, 3]);
}

#[test]
fn a_selection_is_taken_back_step_by_step() {
    let lines = "LINE 0,0 10,0\nLINE 0,50 10,50\nLINE 0,90 10,90\nGROUP #2 #3 _";
    let after = |words: &str| run(&format!("{lines}\n{words}")).doc.iter().map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(after("ERASE #1 #2 U _"), [2, 3]);
    assert_eq!(after("ERASE #1 ALL U _"), [2, 3]);
    assert_eq!(after("ERASE #1 INV U _"), [2, 3]);
    assert_eq!(after("ERASE #1 W -1,40 11,99 U _"), [2, 3]);
    // The first corner goes before what is selected already. Then the window does.
    assert_eq!(after("ERASE #1 W 99,99 U -1,40 11,99 _"), [0; 0]);
    assert_eq!(after("ERASE #1 W U #2 _"), [3]);
    // What changed nothing is no step.
    assert_eq!(after("ERASE #2 #1 #1 U _"), [1, 3]);
    let mut s = run(lines);
    let sel = |s: &Session| s.selection.iter().copied().collect::<Vec<_>>();
    for w in ["BLOCK", "X", "0,0"] {
        s.submit(w);
    }
    // A group is one step. Taken out again is one, too.
    s.click(vec2(5., 50.));
    s.toggle(&[1], true);
    s.toggle(&[2], false);
    assert_eq!(sel(&s), [1]);
    for was in [&[1, 2, 3][..], &[2, 3], &[]] {
        s.submit("U");
        assert_eq!(sel(&s), was);
        assert_eq!(s.ask().unwrap().want, Want::Select, "the base point stays");
    }
    s.submit("U");
    assert_eq!(s.ask().unwrap().want, Want::Point);
    // Back from a later question, and from the second of two selections.
    for w in ["'", "ROTATE", "#1", "#2", ""] {
        s.submit(w);
    }
    s.step_back();
    assert_eq!(sel(&s), [1, 2]);
    s.submit("U");
    assert_eq!(sel(&s), [1]);
    for w in ["'", "DRAWORDER", "#1", "", "A"] {
        s.submit(w);
    }
    assert!(sel(&s).is_empty() && s.ask().unwrap().want == Want::Select);
    s.submit("U");
    s.step_back();
    assert_eq!(sel(&s), [1]);
}

#[test]
fn the_unit_changes_what_numbers_mean() {
    // 5000 of the file are metres now, so 5,000,000 mm here.
    let mut s = run("LINE 0,0 5000,0\nDIM 0,0 5000,0 2500,800\nSYMBOL SEQ_A 1000,1000\n\nVIEW W a 0,0 10,10\nLAYOUT N S\nLAYOUT S S\nMVIEW S 100 10,10 110,60\nMODEL\nINSUNITS 6");
    let insert = |s: &Session| s.doc.iter().find_map(|(_, e)| if let Kind::Insert(i) = &e.kind { Some((i.pos.x, i.sx)) } else { None }).unwrap();
    let label = |s: &Session| s.doc.iter().find_map(|(_, e)| if let Kind::Dimension(d) = &e.kind { Some(d.label()) } else { None }).unwrap();
    let seen = |s: &Session| s.doc.iter_in(s.doc.tables().layouts[0].id).find_map(|(_, e)| if let Kind::Viewport(v) = &e.kind { Some((v.scale, v.width)) } else { None }).unwrap();
    let set = s.doc.settings().clone();
    assert_eq!((set.unit, set.scale, set.dim.factor), (6, 1000.0, 0.001));
    assert_eq!((s.doc.extents().max.x, insert(&s), label(&s), seen(&s)), (5e6, (1e6, 1000.0), "5000".into(), (1e5, 100.0)));
    assert_eq!(s.doc.tables().views["a"].max.x, 10000.0);
    // The symbol itself stays, so that the next one fits.
    assert_eq!(s.doc.tables().blocks["SEQ_A"].pins, shaku_symbols::get("SEQ_A").unwrap().block().pins);
    s.script("UNDO").unwrap();
    assert_eq!((s.doc.settings().unit, s.doc.extents().max.x, insert(&s), seen(&s)), (0, 5000.0, (1000.0, 1.0), (100.0, 100.0)));
    // There and back.
    let s = run("LINE 0,0 5000,0\nINSUNITS 6\nINSUNITS 4");
    assert_eq!((s.doc.settings().unit, s.doc.extents().max.x), (0, 5000.0));
    for bad in ["3", "6.5", "-1"] {
        assert!(Session::default().script(&format!("INSUNITS {bad}")).is_err(), "{bad}");
    }
    // There 4 is a way to show lengths, so it may not change the drawing here.
    assert!(Session::default().script("-UNITS 4").is_err());
}

// ---- locked layers: nothing on them changes, whatever is run with whatever answers ----

/// One of everything. All that has a name is called X, so that the same answer finds it.
const MANY: &str = "LAYER M X
MLINE S 100 0,0 1000,0 1000,800
LINE 0,2000 1000,2000
LINE 500,1800 500,2200
LINE 600,2000 1000,2000
LINE 1000,2100 1600,2100
LINE 1500,1800 1500,2050
ARC 2000,2000 2100,2100 2200,2000
CIRCLE 3000,2000 200
RECTANG 4000,1800 4400,2200
RECTANG 4400,1800 4800,2200
HATCH 4100,2000
TEXT 5000,2000 50 0 \"one X\"
CHPROP L _ C 1
TEXT 5000,1900 50 0 \"two 2\"
DIMLINEAR 0,2000 1000,2000 500,2500
DIMLINEAR 0,2000 1000,2000 500,2540
CIRCLE 6000,2000 50
BLOCK X 6000,2000 L _
INSERT X 6000,2000 1 1 0
INSERT X 6300,2050 1 1 0
LINE 6400,2000 6500,2000
BLOCK 5 6400,2000 L _
MLINE S 100 7400,2600 9000,2600
MLINE S 100 7700,2600 7700,3500
LINE 0,2000 1000,2000
SYMBOL SEQ_PB_A T PB1 7000,2000
SYMBOL SEQ_COIL T MC1 7100,2000
SYMBOL SEQ_A T MC1 7000,1900
WIRE 7000,1700 7100,1700 _
WIRENUM 1
VIEW W X 0,0 100,100
LAYERSTATE S X
LAYOUT N X
LAYOUT S X
TEXT 20,20 5 0 \"sheet\"
LINE 20,30 90,30
MVIEW S 50 20,50 200,200
LAYOUT S Model
COPYCLIP ALL _
";

/// What may be said next. Nothing of it has to make sense.
fn words(a: &Ask, d: &Document) -> Vec<String> {
    let mut v: Vec<String> = a.keys.iter().map(|k| k.0.to_string()).collect();
    if a.enter || a.default.is_some() {
        v.push("_".into());
    }
    let ids = || d.iter().filter(|(_, e)| (a.filter)(e)).map(|(i, _)| format!("#{i}"));
    match a.want {
        Want::Point => {
            v.extend(["4250,2050", "0,1900", "7050,1700", "500,0", "8000,3000"].map(String::from));
            v.extend(ids().take(if a.object { 2 } else { 0 }));
        }
        Want::Pick => v.extend(ids().step_by((ids().count() / 8).max(1))),
        Want::Select => v.extend(["ALL _".into(), "L _".into(), format!("{} _", ids().next().unwrap_or_default())]),
        Want::Num | Want::Angle => v.extend(["2", "300"].map(String::from)),
        Want::Text => v.extend(["X", "new", "5"].map(String::from)),
        _ => {}
    }
    v
}

/// Commands that change an object on a layer that is locked at the start, or with `all` any object, each with one way to do so.
fn changing(start: &Session, all: bool) -> std::collections::BTreeMap<&'static str, String> {
    let held = |d: &Document, e: &Entity| all || d.tables().layer(e.props.layer).locked;
    let before: Vec<(Space, Id, std::sync::Arc<Entity>)> = start.doc.everywhere().filter(|x| held(&start.doc, x.2)).map(|(s, i, e)| (s, i, e.clone())).collect();
    assert!(before.len() > 2);
    let mut out = std::collections::BTreeMap::new();
    // The history brings back what was, and is not asked about layers.
    for c in COMMANDS.iter().filter(|c| !matches!(c.name, "UNDO" | "REDO" | "TAKEBACK")) {
        let mut todo = std::collections::VecDeque::from([String::new()]);
        let mut left = 400;
        while let Some(said) = todo.pop_front().filter(|_| left > 0) {
            left -= 1;
            let mut s = Session::new(start.doc.snapshot());
            s.env = start.env.clone();
            s.start(c);
            for w in said.split_whitespace() {
                if w == "_" { s.enter() } else { s.submit(w) }
            }
            let next = s.ask().filter(|_| !s.log.iter().any(|l| matches!(l, Line::Error(_))) ).map(|a| words(a, &s.doc));
            s.cancel();
            if before.iter().any(|(at, i, e)| s.doc.lookup(*i).is_none_or(|(s, x)| s != *at || x != e)) {
                out.insert(c.name, said);
                break;
            }
            todo.extend(next.into_iter().flatten().map(|w| format!("{said} {w}")));
        }
    }
    out
}

#[test]
fn locked_layers_stay_as_they_are() {
    // What is about the whole drawing takes what is locked along: its scale and unit, the name of a block,
    // and a layout that is deleted. Objects do not know of a group, so it is undone for all of them.
    let whole = ["DWGSCALE", "INSUNITS", "LAYOUT", "RENAME", "UNGROUP"];
    // All of it, and with a copy on a layer that is not locked. There AGAIN has a polyline that is locked by now.
    let half = "LAYER N Y\nCOPYTOLAYER ALL _ N Y _\n";
    let again = "GROUP #3 L _\nPLINE 6000,3000 6100,3000\nLINE 6100,3000 6200,3000\nLAYER S Y\nLINE 6200,3000 6300,3000\nPEDIT 6050,3000 J 6150,3000 _\n";
    let locked = ["LAYER LO *", "LAYER LO *\nLAYOUT S X", &format!("{half}{again}LAYER LO * U Y"), &format!("LAYOUT S X\n{half}LAYER LO * U Y")];
    let all: Vec<(&str, bool)> = locked.into_iter().map(|m| (m, false)).chain([("", true), ("LAYOUT S X", true)]).collect();
    let mut found: Vec<_> = std::thread::scope(|t| {
        let runs: Vec<_> = all.iter().map(|(more, all)| t.spawn(move || changing(&run(&format!("{MANY}{more}")), *all))).collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let (sheet, model) = (found.pop().unwrap(), found.pop().unwrap());
    found.iter_mut().for_each(|f| f.retain(|name, _| !whole.contains(name)));
    assert!(found.iter().all(|f| f.is_empty()), "{found:?}");

    // The answers do reach what changes objects: of the commands to modify, only these do not.
    let not: Vec<&str> = COMMANDS.iter().filter(|c| c.group == Group::Modify && !model.contains_key(c.name) && !sheet.contains_key(c.name)).map(|c| c.name).collect();
    let adds_or_sorts = ["COPY", "OFFSET", "ARRAY", "BLEND", "ARRAYPATH", "NCOPY", "TEXTTOFRONT", "HATCHTOBACK", "OOPS", "DRAWORDER"];
    assert_eq!(not, adds_or_sorts);
    assert!(["COILREF", "WIRENUM", "LAYDEL", "DWGSCALE", "MVIEW", "FIND"].iter().all(|n| model.contains_key(n) || sheet.contains_key(n)));
}

#[test]
fn what_is_locked_is_told() {
    let start = "SYMBOL SEQ_COIL T MC1 60,0\nSYMBOL SEQ_A T MC1 20,-40\nWIRE 0,-80 50,-80 _\nWIRENUM 1\nLAYER M A\nLINE 0,9 5,9\nLAYER S 0\n";
    let refs = |s: &Session| {
        let of = |e: &Entity| if let Kind::Insert(i) = &e.kind { Some(i.attr("XREF").unwrap_or_default().to_string()) } else { None };
        s.doc.iter().filter_map(|(_, e)| of(e)).collect::<Vec<_>>()
    };
    let mut s = run(&format!("{start}LAYER LO *\nCOILREF"));
    assert_eq!(refs(&s), ["", ""]);
    assert!(said(&s, "Updated references of 0 coils") && said(&s, "2 references on locked layers are out of date"));
    for (line, layer) in [("WIRENUM 7", "WIRENO"), ("LAYDEL N A Y", "A")] {
        assert!(s.script(line).unwrap_err().contains(&format!("The layer is locked: {layer}")), "{line}");
    }
    // What is right already has not been left out.
    let s = run(&format!("{start}COILREF\nLAYER LO *\nCOILREF"));
    assert!(refs(&s).iter().all(|r| !r.is_empty()) && !said(&s, "out of date"), "{:?}", refs(&s));
    // New objects may go onto a locked layer.
    assert_eq!(run("LAYER LO 0\nLINE 0,0 5,0").doc.len(), 1);
}
