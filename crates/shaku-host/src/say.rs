//! Drawings in few words, for programs that read them. Objects look much like the commands
//! that draw them: `#4 line 0,0 100,0`.
use shaku_core::*;
pub use shaku_engine::check::{area, at, ids, num, quoted};
use shaku_engine::input;
use std::collections::BTreeMap;

/// Vertices of a long polyline that are told unasked.
const FEW: usize = 12;

/// Kinds and tags of new objects that are told one by one.
const MANY: usize = 30;

fn list(v: impl IntoIterator<Item = Vec2>) -> String {
    v.into_iter().map(at).collect::<Vec<_>>().join(" ")
}
/// Type and geometry. `all`: every vertex, however many.
pub fn kind(doc: &Document, k: &Kind, all: bool) -> String {
    let deg = |r: f64| num(r.to_degrees());
    match k {
        Kind::Line { a, b } => format!("line {} {}", at(*a), at(*b)),
        Kind::Circle { c, r } => format!("circle {} r{}", at(*c), num(*r)),
        Kind::Arc { c, r, start, sweep } => format!("arc c{} r{} {}°..{}°", at(*c), num(*r), deg(*start), deg(start + sweep)),
        Kind::Polyline(p) => {
            let n = p.verts.len();
            let shown = if all || n <= FEW { n } else { FEW };
            let v: Vec<String> = p.verts[..shown].iter().map(|v| if v.bulge == 0.0 { at(v.p) } else { format!("{}(bulge {})", at(v.p), num(v.bulge)) }).collect();
            let more = if shown < n { format!(" … {} more", n - shown) } else { String::new() };
            format!("pline {}{more}{}", v.join(" "), if p.closed { " closed" } else { "" })
        }
        Kind::Text(t) => {
            let turn = if t.rotation == 0.0 { String::new() } else { format!(" {}°", deg(t.rotation)) };
            format!("text {} h{}{turn} {}", at(t.pos), num(t.height), quoted(&t.content))
        }
        Kind::Insert(i) => {
            let attrs: Vec<&str> = i.attrs.iter().map(|(_, v)| v.as_str()).filter(|v| !v.is_empty()).collect();
            let turn = if i.rotation == 0.0 { String::new() } else { format!(" {}°", deg(i.rotation)) };
            let pins = doc.pins_of(i);
            let pins = if pins.is_empty() || &*i.block == "JUNCTION" { String::new() } else { format!(" pins {}", list(pins)) };
            format!("{} {}{turn} {}{pins}", i.block, at(i.pos), attrs.join(" ")).replace("  ", " ").trim_end().into()
        }
        Kind::Dimension(d) => {
            let (name, pts, by) = match d.kind {
                DimKind::Linear { a, b, at, .. } => ("dim", vec![a, b], at),
                DimKind::Radius { c, on, at } => ("radius", vec![c, on], at),
                DimKind::Diameter { c, on, at } => ("diameter", vec![c, on], at),
                DimKind::Angular { v, a, b, at } => ("angle", vec![v, a, b], at),
                DimKind::ArcLength { c, a, b, at } => ("arc length", vec![c, a, b], at),
                DimKind::Ordinate { base, on, at, .. } => ("ordinate", vec![base, on], at),
            };
            format!("{name} {} {} line at {}", quoted(&d.label()), list(pts), at(by))
        }
        Kind::Viewport(v) => {
            let f = v.frame();
            let without: Vec<&str> = v.frozen.iter().map(|l| doc.tables().layer(*l).name.as_str()).collect();
            let without = if without.is_empty() { String::new() } else { format!(" without {}", without.join(",")) };
            let turn = if v.turn == 0.0 { String::new() } else { format!(" turned {}°", deg(v.turn)) };
            format!("viewport {} {} 1:{}{turn} shows {}{without}{}", at(f.min), at(f.max), num(v.scale), area(&v.seen()), if v.off { " off" } else { "" })
        }
        Kind::Ray { p, d, .. } => format!("{} {} {}°", k.type_name(), at(*p), deg(d.angle())),
        k => {
            let b = doc.bbox_of(k);
            format!("{} {}", k.type_name(), area(&b))
        }
    }
}

/// Lines for these objects under the names of their layers.
pub fn objects<'a>(doc: &Document, v: impl Iterator<Item = (Id, &'a Entity)>, all: bool) -> String {
    let mut out = String::new();
    let mut layer = None;
    for (i, e) in v {
        if layer != Some(e.props.layer) {
            layer = Some(e.props.layer);
            out += &format!("[{}]\n", doc.tables().layer(e.props.layer).name);
        }
        let mut own = String::new();
        if e.props.color != Color::ByLayer {
            own += &format!(" color {}", input::color_name(e.props.color));
        }
        if let LinetypeRef::Named(n) = &e.props.linetype {
            own += &format!(" {n}");
        }
        out += &format!("#{i} {}{own}\n", kind(doc, &e.kind, all));
    }
    out
}

/// Which objects differ between two states, in the model and on all layouts: new, changed, gone.
pub fn difference(old: &Document, new: &Document) -> (Vec<Id>, Vec<Id>, Vec<Id>) {
    let (mut fresh, mut changed) = (vec![], vec![]);
    for (_, i, e) in new.everywhere() {
        match old.lookup(i).map(|x| x.1) {
            None => fresh.push(i),
            Some(o) if !std::sync::Arc::ptr_eq(o, e) && o != e => changed.push(i),
            _ => {}
        }
    }
    let gone = old.everywhere().map(|x| x.1).filter(|i| new.lookup(*i).is_none()).collect();
    (fresh, changed, gone)
}

/// `Added line #1-4, text #5 (0,0 to 100,50). Changed #3. Removed #9.`
pub fn changes(old: &Document, new: &Document) -> String {
    let (fresh, changed, gone) = difference(old, new);
    let mut out = vec![];
    // Those of the model and of each layout by themselves: their coordinates have nothing in common.
    for (space, only) in std::iter::once((MODEL, String::new())).chain(new.tables().layouts.iter().map(|l| (l.id, format!(" on {}:", l.name)))) {
        let mut by: BTreeMap<String, Vec<Id>> = BTreeMap::new();
        let mut b = BBox::EMPTY;
        for i in &fresh {
            let Some((_, e)) = new.lookup(*i).filter(|x| x.0 == space) else { continue };
            let name = match &e.kind {
                Kind::Insert(x) => match x.attr(shaku_symbols::TAG) {
                    Some(t) => format!("{t}={}", x.block),
                    None => x.block.to_string(),
                },
                k => k.type_name().into(),
            };
            by.entry(name).or_default().push(*i);
            let c = new.bbox_of(&e.kind);
            b = if c.is_empty() || c.is_endless() { b } else { b.union(&c) };
        }
        if by.is_empty() {
            continue;
        }
        if by.len() > MANY {
            // With one entry for each tag it would be a list of the drawing.
            let mut kinds: BTreeMap<String, Vec<Id>> = BTreeMap::new();
            for (n, v) in by {
                let what = n.rsplit_once('=').map_or(n.as_str(), |x| x.1).to_string();
                kinds.entry(what).or_default().extend(v);
            }
            kinds.values_mut().for_each(|v| v.sort_unstable());
            by = kinds;
        }
        let v: Vec<String> = by.iter().map(|(n, v)| format!("{n} {}", ids(v))).collect();
        out.push(format!("Added{only} {} ({})", v.join(", "), area(&b)));
    }
    if !changed.is_empty() {
        out.push(format!("Changed {}", ids(&changed)));
    }
    if !gone.is_empty() {
        out.push(format!("Removed {}", ids(&gone)));
    }
    if out.is_empty() { "No objects changed.".into() } else { out.join(". ") + "." }
}

/// Where the next commands draw.
pub fn place(doc: &Document) -> String {
    match doc.tables().layout(doc.space()) {
        Some(l) => format!("You are on the layout {}.", l.name),
        None => "You are in the model.".into(),
    }
}

/// Scale, sheet, layers and what else is worth knowing before drawing on.
pub fn summary(doc: &Document) -> String {
    let t = doc.tables();
    let s = &t.settings;
    let mut per: BTreeMap<LayerId, usize> = BTreeMap::new();
    doc.everywhere().for_each(|(_, _, e)| *per.entry(e.props.layer).or_default() += 1);
    let layers: Vec<String> = t
        .layers
        .iter()
        .map(|(i, l)| {
            let state = [(*i == t.current_layer, "current"), (!l.visible, "hidden"), (l.locked, "locked")];
            let mut v = vec![per.get(i).copied().unwrap_or(0).to_string(), format!("color {}", input::color_name(l.color))];
            if &*l.linetype != style::CONTINUOUS {
                v.push(l.linetype.to_string());
            }
            v.extend(state.iter().filter(|x| x.0).map(|x| x.1.to_string()));
            format!("{} ({})", l.name, v.join(", "))
        })
        .collect();
    let blocks: Vec<&str> = t.blocks.keys().map(|k| &**k).filter(|k| shaku_symbols::get(k).is_none()).take(40).collect();
    let mut out = format!(
        "{} objects, {}. Scale 1:{}, sheet {}x{} mm = {}.\nLayers: {}",
        doc.len(),
        area(&doc.extents()),
        input::fmt(s.scale),
        num(s.paper.0),
        num(s.paper.1),
        area(&shaku_engine::refs::sheet(doc)),
        layers.join("; ")
    );
    if !t.layouts.is_empty() {
        let one = |l: &Layout| {
            let p = doc.paper_of(l.id);
            let views: Vec<String> = doc.iter_in(l.id).filter_map(|(_, e)| if let Kind::Viewport(v) = &e.kind { Some(format!(", 1:{}", num(v.scale))) } else { None }).take(FEW).collect();
            format!("{} ({}x{} mm, {} objects{})", l.name, num(p.0), num(p.1), doc.count_in(l.id), views.concat())
        };
        let all: Vec<String> = t.layouts.iter().map(one).collect();
        out += &format!("\nLayouts: {}. {}", all.join("; "), place(doc));
    }
    if !t.hidden.is_empty() {
        out += &format!("\n{} objects are hidden; UNISOLATEOBJECTS shows them", t.hidden.len());
    }
    if !blocks.is_empty() {
        out += &format!("\nBlocks: {}", blocks.join(", "));
    }
    out
}
