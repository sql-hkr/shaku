//! The menu of a right click on the drawing: first what suits the selected objects, then what suits all.

use crate::app::App;
use crate::ui::{icon_button, tip};
use eframe::egui::{Button, Response, Ui};
use shaku_core::dimension::DimKind;
use shaku_core::*;
use shaku_engine::find;
use std::collections::BTreeSet;

/// A command, and what it is told before it gets the objects.
type Item = (&'static str, &'static str);
/// The place that is pointed at matters, so it asks for the objects itself.
const ASKS: &str = "?";

const TEXT: &[Item] = &[("TEXTEDIT", ""), ("SCALETEXT", ""), ("JUSTIFYTEXT", ""), ("TORIENT", ""), ("TEXTFIT", "")];
const TEXTS: &[Item] = &[("SCALETEXT", ""), ("JUSTIFYTEXT", ""), ("TORIENT", ""), ("TCOUNT", ""), ("TXT2MTXT", ""), ("ARRANGE", "")];
const LABELLED: &[Item] = &[("TEXTEDIT", ""), ("BLOCKREPLACE", "*"), ("EXPLODE", "")];
const BLOCK: &[Item] = &[("BLOCKREPLACE", "*"), ("EXPLODE", "")];
const BLOCKS: &[Item] = &[("BLOCKREPLACE", "*"), ("COUNT", ""), ("ARRANGE", ""), ("DISTRIBUTE", ""), ("EXPLODE", "")];
const MEASURED: &[Item] = &[("DIMCONTINUE", ASKS), ("DIMBASELINE", ASKS), ("DIMTEDIT", ""), ("TEXTEDIT", "")];
const DIMENSION: &[Item] = &[("DIMTEDIT", ""), ("TEXTEDIT", "")];
const DIMENSIONS: &[Item] = &[("DIMSPACE", "")];
const LINE: &[Item] = &[("OFFSET", ""), ("TRIM", ASKS), ("EXTEND", ASKS), ("FILLET", ASKS), ("LENGTHEN", ASKS)];
const ARC: &[Item] = &[("OFFSET", ""), ("TRIM", ASKS), ("DIMRADIUS", ""), ("DIMARC", ""), ("CENTERMARK", "")];
const CIRCLE: &[Item] = &[("OFFSET", ""), ("TRIM", ASKS), ("DIMDIAMETER", ""), ("DIMRADIUS", ""), ("CENTERMARK", ""), ("HATCH", "S")];
const POLYLINE: &[Item] = &[("PEDIT", ""), ("OFFSET", ""), ("TRIM", ASKS), ("EXTEND", ASKS), ("FILLET", ASKS), ("EXPLODE", "")];
const OUTLINE: &[Item] = &[("PEDIT", ""), ("OFFSET", ""), ("FILLET", ASKS), ("HATCH", "S"), ("AREA", "O"), ("EXPLODE", "")];
const CURVE: &[Item] = &[("OFFSET", ""), ("TRIM", ASKS), ("EXTEND", ASKS)];
const CLOSED: &[Item] = &[("OFFSET", ""), ("TRIM", ASKS), ("HATCH", "S")];
const ENDLESS: &[Item] = &[("TRIM", ASKS)];
const CURVES: &[Item] = &[("JOIN", ""), ("TRIM", ASKS), ("EXTEND", ASKS), ("FILLET", ASKS), ("OVERKILL", "")];
const OUTLINES: &[Item] = &[("HATCH", "S"), ("TRIM", ASKS), ("ARRANGE", ""), ("DISTRIBUTE", "")];
const HATCHES: &[Item] = &[("HATCHEDIT", "")];
const MIXED: &[Item] = &[("ARRANGE", ""), ("DISTRIBUTE", "")];

/// For all kinds alike: icons in one row, always in the same place, so that the menu fits into a small window.
const EDIT: &[&str] = &["MOVE", "COPY", "ROTATE", "SCALE", "MIRROR", "ERASE"];
const LAYERS: &[&str] = &["LAYMCUR", "LAYISO", "LAYOFF", "ISOLATEOBJECTS", "HIDEOBJECTS", "DRAWORDER"];

/// What is done most with objects of this kind.
fn suitable(d: &Document, ids: &BTreeSet<Id>) -> &'static [Item] {
    let mut all = ids.iter().filter_map(|i| d.get(*i));
    let Some(first) = all.next() else { return &[] };
    if ids.len() == 1 {
        return match &first.kind {
            Kind::Text(_) => TEXT,
            Kind::Insert(i) if d.tables().blocks.get(&i.block).is_some_and(|b| !b.attdefs.is_empty()) => LABELLED,
            Kind::Insert(_) => BLOCK,
            Kind::Dimension(x) if matches!(x.kind, DimKind::Linear { .. } | DimKind::Angular { .. } | DimKind::Ordinate { .. }) => MEASURED,
            Kind::Dimension(_) => DIMENSION,
            Kind::Line { .. } => LINE,
            Kind::Arc { .. } => ARC,
            Kind::Circle { .. } => CIRCLE,
            Kind::Polyline(p) if p.closed => OUTLINE,
            Kind::Polyline(_) => POLYLINE,
            Kind::Ellipse { .. } | Kind::Spline(_) if first.kind.is_closed() => CLOSED,
            Kind::Ellipse { .. } | Kind::Spline(_) => CURVE,
            Kind::Ray { .. } => ENDLESS,
            Kind::Hatch(_) => HATCHES,
            Kind::Point { .. } | Kind::Image(_) | Kind::Viewport(_) => &[],
        };
    }
    let several = |k: &Kind| match k {
        Kind::Text(_) => TEXTS,
        Kind::Insert(_) => BLOCKS,
        Kind::Dimension(_) => DIMENSIONS,
        Kind::Hatch(_) => HATCHES,
        Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. } | Kind::Ellipse { .. } | Kind::Polyline(_) | Kind::Spline(_) => if k.is_closed() { OUTLINES } else { CURVES },
        _ => MIXED,
    };
    let list = several(&first.kind);
    if all.all(|e| several(&e.kind) == list) { list } else { MIXED }
}

fn item(ui: &mut Ui, name: &'static str) -> bool {
    find(name).is_some_and(|c| ui.add(Button::new(c.title()).right_text(c.short().unwrap_or_default())).clicked())
}

pub fn show(app: &mut App, r: &Response) {
    r.context_menu(|ui| {
        let s = &app.tab().s;
        let (some, again, clip, hidden) = (!s.selection.is_empty(), s.env.again.is_some(), s.env.clip.is_some(), !s.doc.tables().hidden.is_empty());
        let mut go: Option<Item> = None;
        if !some {
            if ui.button(t!("Repeat the last command")).clicked() {
                app.tab().s.enter();
                app.ui.focus = true;
            }
            if ui.add_enabled(again, Button::new(t!("Repeat with the same answers")).right_text(".")).clicked() {
                go = Some(("AGAIN", ASKS));
            }
            ui.separator();
            if ui.add_enabled(clip, Button::new(t!("Paste"))).clicked() {
                go = Some(("PASTECLIP", ASKS));
            }
            for n in ["SELECTALL", "UNISOLATEOBJECTS"].into_iter().filter(|n| hidden || *n == "SELECTALL") {
                if item(ui, n) {
                    go = Some((n, ASKS));
                }
            }
            ui.separator();
            if ui.button(t!("Zoom extents")).clicked() {
                let x = app.tab();
                x.canvas.zoom_extents(&x.s.doc);
            }
        } else {
            let list = suitable(&s.doc, &s.selection);
            let grouped = s.selection.iter().any(|i| s.doc.get(*i).is_some_and(|e| e.props.group.is_some()));
            let many = s.selection.len() > 1;
            let t = app.theme.clone();
            ui.horizontal(|ui| {
                for c in EDIT.iter().filter_map(|n| find(n)) {
                    if tip(icon_button(ui, &t, c.name, 28.0, false), c).clicked() {
                        go = Some((c.name, ""));
                    }
                }
            });
            ui.separator();
            for i in list {
                if item(ui, i.0) {
                    go = Some(*i);
                }
            }
            if !list.is_empty() {
                ui.separator();
            }
            if again && ui.add(Button::new(t!("Repeat with the same answers")).right_text(".")).clicked() {
                go = Some(("AGAIN", ""));
            }
            for n in ["CUTCLIP", "COPYCLIP"] {
                if item(ui, n) {
                    go = Some((n, ""));
                }
            }
            if clip && ui.button(t!("Paste")).clicked() {
                go = Some(("PASTECLIP", ASKS));
            }
            ui.separator();
            let one = if many { "GROUP" } else { "MATCHPROP" };
            for n in ["SELECTSIMILAR", if grouped { "UNGROUP" } else { one }] {
                if item(ui, n) {
                    go = Some((n, ""));
                }
            }
            ui.menu_button(t!("Layer and visibility"), |ui| {
                // The current layer is that of one object.
                for n in LAYERS.iter().skip(many as usize) {
                    if item(ui, n) {
                        go = Some((n, ""));
                    }
                }
            });
        }
        if let Some((name, words)) = go {
            run(app, name, words);
            ui.close();
        }
    });
}

fn run(app: &mut App, name: &'static str, words: &str) {
    if words == ASKS {
        let s = &mut app.tab().s;
        // Continued from the dimension that is selected, not from the last one.
        if matches!(name, "DIMCONTINUE" | "DIMBASELINE") {
            s.env.last_dim = s.selection.first().map(|i| (*i, s.env.last_dim == Some((*i, true))));
        }
        s.claim();
        return app.run(name);
    }
    app.config.uses(name);
    app.ui.tools = false;
    app.ui.focus = true;
    let x = app.tab();
    x.canvas.cancel();
    if let Some(c) = find(name) {
        x.s.start_on(c, words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shaku_engine::Session;

    /// The commands offered after a script, with these objects selected.
    fn offered(script: &str, ids: &[Id]) -> Vec<&'static str> {
        let mut s = Session::default();
        s.script(script).unwrap();
        suitable(&s.doc, &ids.iter().copied().collect()).iter().map(|i| i.0).collect()
    }

    #[test]
    fn what_suits_the_objects() {
        let d = "LINE 0,0 10,0\nLINE 0,5 10,5\nCIRCLE 0,20 5\nTEXT 0,40 3 0 \"a\"\nTEXT 0,50 3 0 \"b\"\nRECTANG 20,0 30,10\nDIMLINEAR 0,0 10,0 0,-5";
        assert_eq!(offered(d, &[1])[0], "OFFSET");
        assert_eq!(offered(d, &[1, 2])[0], "JOIN");
        assert_eq!(offered(d, &[4])[0], "TEXTEDIT");
        assert!(offered(d, &[4, 5]).contains(&"TXT2MTXT") && !offered(d, &[4, 5]).contains(&"TEXTEDIT"));
        assert!(offered(d, &[3]).contains(&"DIMDIAMETER") && !offered(d, &[1]).contains(&"DIMDIAMETER"));
        assert!(offered(d, &[6]).contains(&"AREA"));
        assert_eq!(offered(d, &[7])[0], "DIMCONTINUE");
        assert_eq!(offered(d, &[1, 4]), ["ARRANGE", "DISTRIBUTE"]);
        assert!(offered(d, &[]).is_empty());
    }

    /// Each of them has to get on with what it is offered for.
    #[test]
    fn every_item_takes_the_objects() {
        let d = "LINE 0,0 10,0\nLINE 0,5 10,5\nCIRCLE 0,20 5\nCIRCLE 0,40 5\nARC 50,0 55,5 60,0\nPLINE 0,60 10,60 10,70 _\nRECTANG 20,0 30,10\nRECTANG 20,20 30,30\nTEXT 0,80 3 0 \"a\"\nTEXT 0,90 3 0 \"b\"\nDIMLINEAR 0,0 10,0 0,-5\nDIMLINEAR 0,0 10,0 0,-9\nSYMBOL EL_BRIDGE T \"Q1\" 100,0 100,50 _\nELLIPSE 200,0 210,0 3\nXLINE 0,-90 1,-90 _\nHATCH S #7 _\nDIMRADIUS #3 9,29";
        let mut s = Session::default();
        s.script(d).unwrap();
        let n = s.doc.iter().map(|x| x.0).collect::<Vec<_>>();
        let mut sets: Vec<Vec<Id>> = n.iter().map(|i| vec![*i]).collect();
        sets.extend(n.windows(2).map(|w| w.to_vec()));
        for ids in sets {
            let ids: BTreeSet<Id> = ids.into_iter().collect();
            for (name, words) in suitable(&s.doc, &ids) {
                let mut s = Session::default();
                s.script(d).unwrap();
                s.selection = ids.clone();
                let from = s.log.len();
                let c = find(name).expect(name);
                if *words == ASKS {
                    continue;
                }
                s.start_on(c, words);
                let wrong = s.log[from..].iter().any(|l| matches!(l, shaku_engine::Line::Error(_)));
                let kind = s.doc.get(*ids.first().unwrap()).map(|e| e.kind.clone());
                // These may have nothing in common.
                assert!(!wrong || *name == "JOIN", "{name} {kind:?} {:?}", &s.log[from..]);
                let first = s.ask().filter(|a| matches!(a.want, shaku_engine::Want::Select | shaku_engine::Want::Pick));
                let base = matches!(*name, "DIMSPACE" | "ARRANGE" | "CENTERMARK" | "OFFSET");
                assert!(first.is_none() || base, "{name} asks for the objects again");
            }
        }
    }
}
