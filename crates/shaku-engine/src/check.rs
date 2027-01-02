//! Mistakes that are easy to make without looking, each with its place and, where there is an
//! obvious one, the way to mend it.
use crate::refs::sheet;
use crate::{Msg, input, m};
use shaku_core::geom::dist_to_segment;
use shaku_core::near::Near;
use shaku_core::*;
use shaku_symbols::{Category, Role, Symbol, TAG, get, net, on_layer, schematic};
use std::collections::{BTreeMap, HashMap, HashSet};

fn spot(p: Vec2, r: f64) -> BBox {
    BBox { min: p, max: p }.grow(r)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub msg: Msg,
    pub space: Space,
    /// Name of the layout, if it is on one.
    pub sheet: Option<String>,
    /// The part of the drawing to look at.
    pub at: BBox,
    pub ids: Vec<Id>,
    /// Values of the message that list the objects, where each of them is a mistake of its own.
    lists: &'static [usize],
}

impl Problem {
    /// Together they are short to tell, but have to be looked at one by one.
    pub fn each(self, doc: &Document) -> Vec<Problem> {
        if self.lists.is_empty() || self.ids.len() < 2 {
            return vec![self];
        }
        let one = |id: Id| {
            let mut p = Problem { ids: vec![id], ..self.clone() };
            p.at = doc.lookup(id).map_or(p.at, |(_, e)| doc.bbox_of(&e.kind));
            self.lists.iter().for_each(|n| p.msg.args[*n] = format!("#{id}"));
            p
        };
        self.ids.iter().map(|i| one(*i)).collect()
    }
    fn on(&self, s: String) -> String {
        self.sheet.as_ref().map_or_else(|| s.clone(), |l| format!("{l}: {s}"))
    }
    /// For AI, whatever language the window has.
    pub fn english(&self) -> String {
        self.on(self.msg.english())
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.on(self.msg.to_string()))
    }
}

fn found(msg: Msg, at: BBox, ids: impl Into<Vec<Id>>) -> Problem {
    Problem { msg, space: MODEL, sheet: None, at, ids: ids.into(), lists: &[] }
}
/// About the objects themselves.
fn these(doc: &Document, msg: Msg, ids: Vec<Id>, lists: &'static [usize]) -> Problem {
    let at = ids.iter().filter_map(|i| doc.get(*i)).fold(BBox::EMPTY, |a, e| a.union(&doc.bbox_of(&e.kind)));
    Problem { lists, ..found(msg, at, ids) }
}

pub fn num(v: f64) -> String {
    // A thousandth of a millimetre is plenty.
    input::fmt((v * 1e3).round() / 1e3)
}
pub fn at(p: Vec2) -> String {
    format!("{},{}", num(p.x), num(p.y))
}
pub fn area(b: &BBox) -> String {
    if b.is_empty() { "nothing".into() } else { format!("{} to {}", at(b.min), at(b.max)) }
}

/// `1-4,7` for ids in rising order.
pub fn ids(v: &[Id]) -> String {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j { format!("#{}", v[i]) } else { format!("#{}-{}", v[i], v[j]) });
        i = j + 1;
    }
    if out.len() > 6 {
        let n = out.len() - 6;
        out.truncate(6);
        out.push(format!("… {n} more"));
    }
    out.join(",")
}

pub fn check(doc: &Document) -> Vec<Problem> {
    let t = doc.tables();
    let mut out = vec![];
    let seen = Seen::new(doc);
    let names = Names::new(doc);
    for s in doc.all_spaces() {
        let other;
        let d = if s == doc.space() { doc } else { other = doc.view(s); &other };
        let from = out.len();
        circuit(d, &names, &mut out);
        // What viewports show is as large as they make it, whatever scale it was drawn for.
        texts(d, seen.views.is_empty() || s != MODEL, &mut out);
        lines(d, &mut out);
        dimensions(d, &mut out);
        // With layouts the model needs no sheet of its own.
        if s != MODEL || t.layouts.is_empty() {
            paper(d, &mut out);
            title(d, &seen.scales(d), &mut out);
        }
        if s == MODEL {
            seen.whole(&mut out);
        } else {
            seen.on(s, &mut out);
        }
        for p in &mut out[from..] {
            (p.space, p.sheet) = (s, t.layout(s).map(|l| l.name.clone()));
        }
    }
    out
}

/// The viewports of the drawing and the model they show.
struct Seen<'a> {
    views: Vec<(Space, Id, &'a Viewport)>,
    model: Document,
}

impl<'a> Seen<'a> {
    fn new(doc: &'a Document) -> Seen<'a> {
        let on = |e: &'a Entity| if let Kind::Viewport(v) = &e.kind { Some(&**v).filter(|v| !v.off) } else { None };
        Seen { views: doc.everywhere().filter(|(_, i, e)| doc.is_drawn(*i, e)).filter_map(|(s, i, e)| Some((s, i, on(e)?))).collect(), model: doc.view(MODEL) }
    }

    /// What a title block may say. None on a layout without viewports: what is drawn there can have any scale.
    fn scales(&self, d: &Document) -> Vec<f64> {
        let s = d.settings();
        if d.space() == MODEL {
            return std::iter::once(s.scale).chain(s.groups.iter().map(|g| g.scale)).collect();
        }
        self.views.iter().filter(|v| v.0 == d.space()).map(|v| v.2.scale).collect()
    }

    /// Objects of the model that no viewport shows from end to end. A detail may cut off what
    /// another one has whole, and what is frozen is left out on purpose.
    fn whole(&self, out: &mut Vec<Problem>) {
        let t = self.model.tables();
        let frames: Vec<(Transform, BBox)> = self.views.iter().map(|(_, _, v)| (v.map(), v.frame().grow(0.1))).collect();
        let Some((s, id, v)) = self.views.iter().max_by(|a, b| {
            let size = |v: &Viewport| v.width * v.height * v.scale * v.scale;
            size(a.2).total_cmp(&size(b.2))
        }) else { return };
        let mut all = BBox::EMPTY;
        let mut cut = vec![];
        for (i, e) in self.model.iter().filter(|(i, e)| self.model.is_visible(*i, e) && t.layer(e.props.layer).plot) {
            let b = self.model.bbox_of(&e.kind);
            if b.is_empty() {
                continue;
            }
            all = all.union(&b);
            if !frames.iter().any(|(m, f)| b.corners().iter().all(|p| f.contains(m.apply(*p)))) {
                cut.push(i);
            }
        }
        if !cut.is_empty() {
            let fit = Viewport::fit(v.frame(), &all).scale;
            let msg = if fit > v.scale {
                m!("Cut off or missing in every viewport: {}; #{} on {} (1:{}) would need 1:{}", ids(&cut), id, t.layout(*s).map_or("", |l| &l.name), num(v.scale), num(fit))
            } else {
                m!("Cut off or missing in every viewport: {}", ids(&cut))
            };
            out.push(these(&self.model, msg, cut, &[0]));
        }
    }

    /// Texts too small and views on top of each other, on one layout.
    fn on(&self, s: Space, out: &mut Vec<Problem>) {
        let own: Vec<(Id, &Viewport)> = self.views.iter().filter(|v| v.0 == s).map(|v| (v.1, v.2)).collect();
        for (id, v) in &own {
            let mut small: Vec<Id> = vec![];
            let area = v.seen();
            for (i, e) in self.model.seen_in(v).filter(|(_, e)| matches!(e.kind, Kind::Text(_) | Kind::Insert(_) | Kind::Dimension(_))) {
                let tiny = |k: &Kind| matches!(k, Kind::Text(t) if !t.content.trim().is_empty() && t.height < SMALL * v.scale && BBox::of(t.corners()).intersects(&area));
                if self.model.expand(e).iter().any(|x| tiny(&x.kind)) {
                    small.push(i);
                }
            }
            if !small.is_empty() {
                small.sort_unstable();
                // They are in the model; here their viewport can be seen.
                out.push(found(m!("Less than 1.5 mm high on paper, too small to read in viewport #{} (1:{}): {}", id, num(v.scale), ids(&small)), v.frame(), [*id]));
            }
        }
        for (n, (a, v)) in own.iter().enumerate() {
            for (b, w) in &own[n + 1..] {
                let (f, g) = (v.frame(), w.frame());
                let both = BBox { min: vec2(f.min.x.max(g.min.x), f.min.y.max(g.min.y)), max: vec2(f.max.x.min(g.max.x), f.max.y.min(g.max.y)) };
                // Frames may overlap where one of them is empty.
                if both.size().x > 0.1 && both.size().y > 0.1 && both.min.x < both.max.x && both.min.y < both.max.y && self.shows(v, &both) && self.shows(w, &both) {
                    out.push(found(m!("Viewports #{} and #{} are on top of each other ({})", a, b, area(&both)), both, [*a, *b]));
                }
            }
        }
    }

    /// Whether a viewport draws anything in this part of the sheet.
    fn shows(&self, v: &Viewport, part: &BBox) -> bool {
        let area = BBox::of(part.corners().map(|p| v.model(p)));
        self.model.seen_in(v).any(|(_, e)| self.model.touches(e, &area))
    }
}

/// Letters lower than this on paper cannot be read.
const SMALL: f64 = 1.5;

/// Where there is something to see. Of a viewport it is what it shows: an empty part may lie over anything.
fn covered(doc: &Document, e: &Entity) -> BBox {
    if let Kind::Ray { .. } = &e.kind {
        return BBox::EMPTY;
    }
    let Kind::Viewport(v) = &e.kind else { return doc.bbox_of(&e.kind) };
    let all = doc.extents_in(MODEL);
    if all.is_empty() || v.off {
        return BBox::EMPTY;
    }
    let (m, f) = (v.map(), v.frame());
    let b = BBox::of(all.corners().map(|p| m.apply(p)));
    let b = BBox { min: vec2(b.min.x.max(f.min.x), b.min.y.max(f.min.y)), max: vec2(b.max.x.min(f.max.x), b.max.y.min(f.max.y)) };
    if b.min.x > b.max.x || b.min.y > b.max.y { BBox::EMPTY } else { b }
}

fn name(id: Id, i: &Insert) -> String {
    match i.attr(TAG).filter(|t| !t.is_empty()) {
        Some(t) => format!("{t} (#{id})"),
        None => format!("{} (#{id})", i.block),
    }
}

/// Where the coils and the other devices of each name are. The contacts of a coil are often on other sheets.
#[derive(Default)]
struct Names {
    coils: BTreeMap<String, Vec<(Space, Id)>>,
    plain: BTreeMap<String, Vec<(Space, Id)>>,
    /// The symbols with which a plain one is drawn.
    kinds: HashMap<String, HashSet<&'static str>>,
}

impl Names {
    fn new(doc: &Document) -> Names {
        let mut n = Names::default();
        for (at, id, i, s) in schematic::symbols(doc) {
            let Some(tag) = i.attr(TAG).filter(|t| !t.is_empty()) else { continue };
            match s.role {
                Role::Coil => n.coils.entry(tag.into()).or_default().push((at, id)),
                // The marks at both ends of a section or a grid line share their name, as do rooms and doors of one kind.
                Role::Other if s.category.on_lines() && s.id != "JUNCTION" => {
                    n.plain.entry(tag.into()).or_default().push((at, id));
                    n.kinds.entry(tag.into()).or_default().insert(s.id);
                }
                _ => {}
            }
        }
        n
    }
}

/// `#4,#7, E-02: #31`: those of this sheet, then the others with theirs.
fn by_sheet(doc: &Document, v: &[(Space, Id)]) -> String {
    let sheets = v.chunk_by(|a, b| a.0 == b.0).map(|c| {
        let list = ids(&c.iter().map(|x| x.1).collect::<Vec<_>>());
        doc.tables().layout(c[0].0).filter(|_| c[0].0 != doc.space()).map_or(list.clone(), |l| format!("{}: {list}", l.name))
    });
    sheets.collect::<Vec<_>>().join(", ")
}

fn circuit(doc: &Document, names: &Names, out: &mut Vec<Problem>) {
    let symbols: Vec<(Id, &Insert, &Symbol)> =
        doc.iter().filter_map(|(id, e)| if let Kind::Insert(i) = &e.kind { get(&i.block).filter(|s| s.id != "JUNCTION").map(|s| (id, i, s)) } else { None }).collect();
    let nets = net::nets(doc);
    let joined: HashSet<(Id, usize)> = nets.iter().filter(|n| n.pins.len() + n.wires.len() > 1).flat_map(|n| n.pins.iter().copied()).collect();
    let point = |p: Vec2| BBox { min: p, max: p };
    let mut pins = vec![];
    let tol = net::tolerance(doc);
    // Pipes and signal lines are not wires: there any line will do, and spare nozzles are usual.
    let runs = |k: &Kind| matches!(k, Kind::Line { .. } | Kind::Polyline(_));
    let piped = |c: Category| matches!(c, Category::Piping | Category::Service | Category::Instrument | Category::Fluid);
    let any = symbols.iter().any(|s| piped(s.2.category));
    let lines = doc.iter().filter(|(_, e)| any && runs(&e.kind)).flat_map(|(_, e)| e.kind.curves()).map(|c| (c.bbox(), c)).collect();
    let lines = Near::new(lines);
    let held = |p: Vec2| lines.at(&spot(p, tol)).any(|c| c.project(p).1.near(p, tol));
    for (id, i, s) in &symbols {
        let ends = doc.pins_of(i);
        let spare = s.category == Category::Wiring || piped(s.category) && ends.len() != 2;
        for (n, p) in ends.into_iter().enumerate() {
            if !joined.contains(&(*id, n)) && !spare && !(piped(s.category) && held(p)) {
                out.push(found(m!("Pin {} of {} at {} is not connected", n + 1, name(*id, i), at(p)), point(p), [*id]));
            }
            pins.push((p, Some((n + 1, name(*id, i), *id))));
        }
    }

    // Wires that end nowhere. Rails may stick out, and lines with a word at the end go to another sheet.
    let k = doc.settings().scale;
    let wires: Vec<(Id, Vec<Curve>)> = doc.iter().filter(|(_, e)| net::is_wire(doc, e)).map(|(i, e)| (i, e.kind.curves())).collect();
    let on = |c: &Curve, p: Vec2| dist_to_segment(p, c.start(), c.end());
    let pins = Near::new(pins.into_iter().map(|p| (spot(p.0, 0.0), p)).collect());
    let pieces = Near::new(wires.iter().flat_map(|(i, c)| c.iter().map(|c| (c.bbox(), (*i, c)))).collect());
    let tips = |(i, c): &(Id, Vec<Curve>)| [c.first().map(Curve::start), c.last().map(Curve::end)].into_iter().flatten().map(|p| (*i, p)).collect::<Vec<_>>();
    let ends = Near::new(wires.iter().flat_map(tips).map(|p| (spot(p.1, 0.0), p)).collect());
    let words = Near::new(doc.iter().filter(|(_, e)| matches!(&e.kind, Kind::Text(t) if !t.content.is_empty())).map(|(_, e)| (doc.bbox_of(&e.kind), ())).collect());
    for w in &wires {
        let (id, c) = w;
        let loose = |p: Vec2| !pins.at(&spot(p, tol)).any(|x| x.0.near(p, tol)) && !pieces.at(&spot(p, tol)).any(|w| w.0 != *id && on(w.1, p) <= tol);
        let open: Vec<Vec2> = tips(w).into_iter().map(|t| t.1).filter(|p| loose(*p)).collect();
        for &p in &open {
            let others = |r: f64| pieces.at(&spot(p, r)).filter(|w| w.0 != *id);
            let pin = pins.at(&spot(p, 5.0 * k)).map(|x| (x.0.dist(p), x.0, x.1.clone(), None));
            let wire = others(5.0 * k).map(|w| (w.0, w.1.project(p).1)).map(|(i, q)| (q.dist(p), q, None, Some(i)));
            let near = pin.chain(wire).filter(|x| x.0 < 5.0 * k).min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, q, pin, wire)) = near {
                let both = [Some(*id), wire.or(pin.as_ref().map(|x| x.2))].into_iter().flatten().collect::<Vec<_>>();
                let msg = match pin {
                    Some((n, of, _)) => m!("Wire #{} ends at {}, {} short of pin {} of {} at {}", id, at(p), num(d), n, of, at(q)),
                    None => m!("Wire #{} ends at {}, {} short of wire #{} at {}", id, at(p), num(d), both[1], at(q)),
                };
                out.push(found(msg, BBox::new(p, q), both));
                continue;
            }
            let meets = c.iter().flat_map(|c| ends.at(&c.bbox().grow(tol)).filter(move |q| q.0 != *id && on(c, q.1) <= tol)).count();
            let labelled = words.at(&spot(p, 5.0 * k)).next().is_some();
            // Something in the middle and nothing at both ends: a rail.
            let rail = meets + open.len() > 2;
            if !rail && !labelled {
                out.push(found(m!("Wire #{} ends at {} without a connection", id, at(p)), point(p), [*id]));
            }
        }
    }

    let tag = |i: &Insert| i.attr(TAG).unwrap_or_default().to_string();
    // Told once, on the first sheet that has one.
    let twice = |v: &[(Space, Id)]| v.len() > 1 && v[0].0 == doc.space();
    let all = |v: &[(Space, Id)]| v.iter().map(|x| x.1).collect::<Vec<_>>();
    for (t, v) in names.coils.iter().filter(|c| twice(c.1)) {
        out.push(these(doc, m!("{} coils are called {}: {}", v.len(), t, by_sheet(doc, v)), all(v), &[]));
    }
    // Buttons and switches may have several contacts of one name, but two lamps may not.
    for (t, v) in names.plain.iter().filter(|c| twice(c.1)) {
        let kinds = &names.kinds[t];
        if kinds.len() == 1 && !kinds.iter().any(|k| k.contains("PB") || k.contains("LS") || k.contains("SS")) {
            out.push(these(doc, m!("{} devices are called {}: {}", v.len(), t, by_sheet(doc, v)), all(v), &[]));
        }
    }
    let lost = symbols.iter().filter(|(_, i, s)| schematic::needs_coil(s, &tag(i)) && !names.coils.contains_key(&tag(i)));
    for (id, i, _) in lost {
        out.push(these(doc, m!("Contact {} has no coil", name(*id, i)), vec![*id], &[]));
    }
    // Symbols drawn over each other. A lamp above a table and a circle on a weld are meant to be.
    let bodies: Vec<(Id, &Insert, BBox)> = symbols
        .iter()
        .filter(|s| s.2.category.on_lines())
        .filter_map(|(id, i, _)| {
            let b = doc.tables().blocks.get(&i.block)?;
            let m = i.transform(b.base);
            let c = b.entities.iter().fold(BBox::EMPTY, |a, e| a.union(&e.kind.bbox()));
            Some((*id, *i, BBox::of(c.corners().map(|p| m.apply(p))).grow(-0.5 * k)))
        })
        .collect();
    let all = Near::new(bodies.into_iter().filter(|b| b.2.min.x < b.2.max.x && b.2.min.y < b.2.max.y).map(|b| (b.2, b)).collect());
    for (_, a) in &all.items {
        for b in all.at(&a.2).filter(|b| b.0 > a.0) {
            out.push(found(m!("{} and {} are on top of each other at {}", name(a.0, a.1), name(b.0, b.1), at(a.1.pos)), a.2, [a.0, b.0]));
        }
    }
}

/// As in a script. Rust would write the wide space of Japanese as `\u{3000}`.
pub fn quoted(s: &str) -> String {
    let parts: Vec<String> = s.split('\u{3000}').map(|p| format!("{p:?}")).collect();
    format!("\"{}\"", parts.iter().map(|p| &p[1..p.len() - 1]).collect::<Vec<_>>().join("\u{3000}"))
}

struct Words {
    id: Id,
    b: BBox,
    s: String,
}

fn texts(doc: &Document, sizes: bool, out: &mut Vec<Problem>) {
    let k = doc.settings().scale;
    let mut v: Vec<Words> = vec![];
    let mut small = vec![];
    for (id, e) in doc.iter().filter(|(i, e)| doc.is_visible(*i, e)) {
        if !matches!(e.kind, Kind::Text(_) | Kind::Insert(_) | Kind::Dimension(_)) {
            continue;
        }
        for x in doc.expand(e) {
            let Kind::Text(t) = &x.kind else { continue };
            if t.content.trim().is_empty() {
                continue;
            }
            if sizes && t.height < SMALL * k {
                small.push(id);
            }
            // The box is roomier than the letters.
            v.push(Words { id, b: BBox::of(t.corners()).grow(-0.12 * t.height), s: t.content.replace('\n', " ").chars().take(20).collect() });
        }
    }
    if !small.is_empty() {
        small.dedup();
        out.push(these(doc, m!("Less than 1.5 mm high on paper, too small to read: {}", ids(&small)), small, &[0]));
    }
    let v = Near::new(v.into_iter().map(|w| (w.b, w)).collect());
    for (_, a) in &v.items {
        for b in v.at(&a.b).filter(|b| b.id > a.id) {
            out.push(found(m!("Texts {} (#{}) and {} (#{}) overlap at {}", quoted(&a.s), a.id, quoted(&b.s), b.id, at(a.b.center())), a.b.union(&b.b), [a.id, b.id]));
        }
    }
    // Many lines through one text are one mistake: move the text.
    let mut crossed: BTreeMap<Id, (&Words, Vec<Id>)> = BTreeMap::new();
    for (id, e) in doc.iter().filter(|(i, e)| doc.is_visible(*i, e)) {
        let own: Vec<Curve> = match &e.kind {
            Kind::Line { .. } | Kind::Polyline(_) | Kind::Arc { .. } | Kind::Circle { .. } => e.kind.curves(),
            Kind::Dimension(d) => d.parts().iter().filter(|k| matches!(k, Kind::Line { .. })).flat_map(|k| k.curves()).collect(),
            Kind::Insert(i) if get(&i.block).is_some() => {
                let Some(b) = doc.tables().blocks.get(&i.block) else { continue };
                let m = i.transform(b.base);
                b.entities.iter().flat_map(|e| e.kind.curves()).map(|c| c.transform(&m)).collect()
            }
            _ => continue,
        };
        for c in own {
            let near = c.bbox();
            for t in v.at(&near).filter(|t| t.id != id) {
                // Through the letters, not along their edge.
                let b = t.b.grow(-0.15 * t.b.size().y.min(t.b.size().x));
                let hit = c.flatten(0.1 * k).windows(2).any(|w| b.hits_segment(w[0], w[1]));
                let by = &mut crossed.entry(t.id).or_insert((t, vec![])).1;
                if hit && by.last() != Some(&id) {
                    by.push(id);
                }
            }
        }
    }
    for (t, by) in crossed.into_values().filter(|x| !x.1.is_empty()) {
        out.push(found(m!("The text {} (#{}) at {} is crossed by {}", quoted(&t.s), t.id, at(t.b.center()), ids(&by)), t.b, [by, vec![t.id]].concat()));
    }
}

fn lines(doc: &Document, out: &mut Vec<Problem>) {
    let k = doc.settings().scale;
    let mut same: HashMap<String, Id> = HashMap::new();
    let mut twice = vec![];
    let mut ends: Vec<(Id, Vec2)> = vec![];
    let mut curves: Vec<(BBox, (Id, Curve))> = vec![];
    for (id, e) in doc.iter().filter(|(i, e)| doc.is_visible(*i, e)) {
        // Hatches and long lines are rarely drawn twice, and long to compare.
        let short = !matches!(&e.kind, Kind::Hatch(_)) && !matches!(&e.kind, Kind::Polyline(p) if p.verts.len() > 200);
        if short && same.insert(format!("{:?}{:?}", e.props.layer, e.kind), id).is_some() {
            twice.push(id);
        }
        if !matches!(e.kind, Kind::Line { .. } | Kind::Arc { .. } | Kind::Polyline(_)) || net::is_wire(doc, e) || on_layer(doc, e, "FRAME") {
            continue;
        }
        let c = e.kind.curves();
        if let (Some(a), Some(b), false) = (c.first(), c.last(), e.kind.is_closed()) {
            ends.extend([(id, a.start()), (id, b.end())]);
        }
        curves.extend(c.into_iter().map(|c| (c.bbox(), (id, c))));
    }
    if !twice.is_empty() {
        let few = twice.iter().take(20).map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ");
        out.push(these(doc, m!("Drawn twice in the same place: {}. Undo by ERASE {}", ids(&twice), few), twice, &[0, 1]));
    }
    let curves = Near::new(curves);
    // Less than a thousandth of a millimetre on paper comes from rounding, mostly in files of other programs.
    let (touch, reach) = (1e-3 * k.max(1.0), 0.3 * k);
    let mut told = HashSet::new();
    for (id, p) in &ends {
        let near = curves.at(&spot(*p, reach)).filter(|c| c.0 != *id).map(|c| (c.1.project(*p).1, c.0)).map(|(q, i)| (q.dist(*p), i, q)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((d, other, q)) = near.filter(|n| n.0 > touch && n.0 <= reach)
            && told.insert((*id.min(&other), *id.max(&other)))
        {
            out.push(found(m!("Object #{} ends at {}, {} away from #{} at {}: they should meet", id, at(*p), num(d), other, at(q)), BBox::new(*p, q), [*id, other]));
        }
    }
}

/// A linear dimension seen along its own direction.
struct Span<'a> {
    id: Id,
    d: &'a Dimension,
    from: f64,
    to: f64,
    /// How far to the side its line is.
    side: f64,
    shown: f64,
    decimals: u8,
}

/// Numbers that are not true, and parts that do not add up to the whole.
fn dimensions(doc: &Document, out: &mut Vec<Problem>) {
    let tol = 1e-3 * doc.settings().scale.max(1.0);
    let mut along: BTreeMap<(i64, i64), Vec<Span>> = BTreeMap::new();
    for (id, e) in doc.iter().filter(|(i, e)| doc.is_visible(*i, e)) {
        let Kind::Dimension(d) = &e.kind else { continue };
        let Some((shown, decimals)) = d.number() else { continue };
        let real = d.value();
        // Less than one in the last place is rounding, also where somebody made the sum come out right.
        // Far away, numbers have fewer places than the style asks for.
        let place = (0.1f64.powi(decimals.into()) * (1.0 - 1e-6)).max(shown * 1e-14);
        // Metres on a drawing in millimetres, or the other way round.
        let units: &[f64] = if matches!(d.kind, DimKind::Angular { .. }) { &[1.0] } else { &[1.0, 1e-3, 1e3] };
        let Some(unit) = units.iter().find(|u| (real * **u - shown).abs() < place) else {
            let b = doc.bbox_of(&e.kind);
            out.push(found(m!("Dimension #{} at {} says {}, but measures {}", id, at(b.center()), d.label(), num(real)), b, [id]));
            continue;
        };
        if let DimKind::Linear { a, b, at, angle } = d.kind {
            let turn = (angle.rem_euclid(std::f64::consts::PI) * 1e6).round() as i64 % 3_141_593;
            let u = Vec2::polar(turn as f64 / 1e6, 1.0);
            let (p, q) = (a.dot(u), b.dot(u));
            let unit = (unit * d.style.factor * 1e6).round() as i64;
            along.entry((turn, unit)).or_default().push(Span { id, d, from: p.min(q), to: p.max(q), side: at.dot(u.perp()), shown, decimals });
        }
    }
    for v in along.values_mut() {
        v.sort_by(|a, b| a.from.total_cmp(&b.from).then(a.to.total_cmp(&b.to)));
        let starts = |x: f64| v[v.partition_point(|s| s.from < x - tol)..].iter().take_while(move |s| s.from <= x + tol);
        for all in v.iter() {
            // The chain nearest to it: the others are measured by dimensions of their own.
            let mut firsts: Vec<&Span> = starts(all.from).filter(|s| s.to < all.to - tol && s.to > s.from + tol).collect();
            firsts.sort_by(|a, b| (a.side - all.side).abs().total_cmp(&(b.side - all.side).abs()));
            let chain = firsts.into_iter().find_map(|first| {
                let mut chain = vec![first];
                while let Some(last) = chain.last().filter(|s| s.to < all.to - tol) {
                    chain.push(starts(last.to).find(|s| (s.side - first.side).abs() <= tol && s.to > s.from + tol && s.to <= all.to + tol)?);
                }
                Some(chain)
            });
            let Some(chain) = chain else { continue };
            let sum: f64 = chain.iter().map(|s| s.shown).sum();
            if (sum - all.shown).abs() < (0.5 * 0.1f64.powi(all.decimals.into())).max(5e-4) {
                continue;
            }
            let mut parts: Vec<Id> = chain.iter().map(|s| s.id).collect();
            parts.sort_unstable();
            let msg = m!("Dimensions {} add up to {}, but #{} over the same length says {}", ids(&parts), num(sum), all.id, all.d.label());
            out.push(these(doc, msg, [parts, vec![all.id]].concat(), &[]));
        }
    }
}

const SCALE: [&str; 3] = ["SCALE", "尺度", "縮尺"];

/// The scale a text gives, as `1:50`, `S=1/50 (A3)` or `2:1`, and whether it can be nothing else:
/// `1/3` alone may also be the first of three sheets.
fn scale_in(s: &str) -> Option<(f64, bool)> {
    let (word, rest) = s.split_at(s.find(|c: char| c.is_ascii_digit())?);
    let word = word.trim_end_matches([':', '=']);
    let rest = rest.split('(').next()?.replace(',', "");
    let (a, b) = rest.split_once([':', '/'])?;
    let n = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
    let (a, b) = (n(a)?, n(b)?);
    let known = word == "S" || SCALE.contains(&word);
    ((a == 1.0 || b == 1.0) && (word.is_empty() || known)).then(|| (b / a, known || rest.contains(':')))
}

/// The scale in the title block is a plain text and stays when that of the drawing changes.
fn title(doc: &Document, real: &[f64], out: &mut Vec<Problem>) {
    let mut v: Vec<(Id, BBox, String, String)> = vec![];
    for (id, e) in doc.iter().filter(|(i, e)| on_layer(doc, e, "FRAME") && matches!(e.kind, Kind::Text(_) | Kind::Insert(_)) && doc.is_visible(*i, e)) {
        for x in doc.expand(e) {
            let Kind::Text(t) = &x.kind else { continue };
            let plain = input::normalize(&t.content).to_uppercase().split_whitespace().collect::<String>();
            if !plain.is_empty() {
                v.push((id, BBox::of(t.corners()), t.content.trim().into(), plain));
            }
        }
    }
    // The value is beside the word or below it.
    let values: HashSet<usize> = v
        .iter()
        .filter(|w| SCALE.contains(&w.3.trim_end_matches(':')))
        .flat_map(|w| {
            let (l, c) = (w.1, w.1.center());
            let beside = |p: Vec2| p.x > l.max.x && (p.y - c.y).abs() < l.size().y;
            let below = |p: Vec2| p.y < l.min.y && p.x > l.min.x;
            let next = |fits: &dyn Fn(Vec2) -> bool| (0..v.len()).filter(|n| fits(v[*n].1.center())).min_by(|a, b| v[*a].1.center().dist(c).total_cmp(&v[*b].1.center().dist(c)));
            [next(&beside), next(&below)]
        })
        .flatten()
        .collect();
    let said: Vec<(usize, f64)> = (0..v.len()).filter_map(|n| scale_in(&v[n].3).filter(|s| s.1 || values.contains(&n)).map(|s| (n, s.0))).collect();
    // With several, others than that of the drawing are for details, or for another size of paper.
    let [(n, k)] = said[..] else { return };
    if real.is_empty() || real.iter().any(|r| (r - k).abs() <= 1e-3 * r) {
        return;
    }
    let mut right: Vec<String> = real.iter().take(if doc.space() == MODEL { 1 } else { real.len() }).map(|k| crate::cmd::ratio(*k)).collect();
    right.sort();
    right.dedup();
    let (id, b, s, _) = &v[n];
    out.push(found(m!("The title block says {} (#{}) at {}, but the scale is {}", s, id, at(b.center()), right.join(", ")), *b, [*id]));
}

fn paper(doc: &Document, out: &mut Vec<Problem>) {
    let (e, s) = (doc.extents(), sheet(doc));
    let k = doc.settings().scale;
    if e.is_empty() {
        return;
    }
    if s.grow(0.5 * k).contains_box(&e) {
        // Inside the frame, and not over the title block.
        let drawn = |closed: bool| {
            let own = doc.iter().filter(|(_, e)| on_layer(doc, e, "FRAME") && matches!(&e.kind, Kind::Polyline(p) if p.closed == closed));
            own.map(|(_, e)| e.kind.bbox()).max_by(|a, b| (a.size().x * a.size().y).total_cmp(&(b.size().x * b.size().y)))
        };
        let Some(frame) = drawn(true) else { return };
        let others = || doc.iter().filter(|(i, e)| !on_layer(doc, e, "FRAME") && doc.is_drawn(*i, e)).map(|(i, e)| (i, covered(doc, e)));
        let wide = frame.grow(1e-3 * k);
        let out_of: Vec<Id> = others().filter(|(_, b)| !b.is_empty() && !wide.contains_box(b)).map(|x| x.0).collect();
        if !out_of.is_empty() {
            out.push(these(doc, m!("Beyond the frame ({}): {}", area(&frame), ids(&out_of)), out_of, &[1]));
        }
        if let Some(block) = drawn(false) {
            let over: Vec<Id> = others().filter(|(_, b)| !b.is_empty() && b.intersects(&block.grow(-1e-3 * k))).map(|x| x.0).collect();
            if !over.is_empty() {
                out.push(these(doc, m!("Over the title block ({}): {}", area(&block), ids(&over)), over, &[1]));
            }
        }
        return;
    }
    if doc.space() != MODEL {
        let off: Vec<Id> = doc.iter().filter(|(i, e)| doc.is_visible(*i, e) && !s.grow(0.5).contains_box(&doc.bbox_of(&e.kind))).map(|x| x.0).collect();
        out.push(these(doc, m!("Beyond the sheet ({}): {}", area(&s), ids(&off)), off, &[1]));
        return;
    }
    let (d, room) = (e.size(), s.size());
    if d.x <= room.x && d.y <= room.y {
        out.push(found(m!("The drawing ({}) is not on the sheet ({}). MOVE ALL _ all.c sheet.c puts it in the middle", area(&e), area(&s)), e.union(&s), []));
    } else {
        let need = (d.x / room.x).max(d.y / room.y) * k;
        let nice = [1., 2., 5., 10., 20., 30., 50., 100., 200., 250., 300., 500., 1000., 2000., 2500., 5000., 10000.];
        let scale = nice.iter().find(|n| **n >= need).map_or(need.ceil(), |n| *n);
        out.push(found(m!("The drawing ({} x {}) is larger than the sheet at 1:{}; it needs 1:{}, or something was drawn far away", num(d.x), num(d.y), num(k), num(scale)), e.union(&s), []));
    }
}
