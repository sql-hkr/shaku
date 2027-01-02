//! Changing what is there: length, outline, direction, and where things belong.
use super::draw::positive;
use super::modify::{cuttable, transform};
use crate::io::*;
use crate::{input, m};
use shaku_core::*;

pub fn lengthen(io: &mut Io) -> Res {
    let ask = io.ask(Want::Key, m!("Select what to measure to lengthen by"));
    let ask = ask.key("DE", "Delta").key("P", "Percent").key("T", "Total").key("DY", "Dynamic");
    let Input::Key(how) = ask.default("T".into()).get()?.or_key("T") else { return Ok(()) };
    let v = match how {
        "DE" => io.ask(Want::Num, m!("Enter delta length")).num(0.0)?,
        "P" => positive(io.num(m!("Enter percentage length"), 100.0)?)?,
        "T" => positive(io.ask(Want::Num, m!("Specify total length")).num(1.0)?)?,
        _ => 0.0,
    };
    loop {
        let open = |e: &Entity| cuttable(e) && !e.kind.is_closed() && !matches!(e.kind, Kind::Ray { .. });
        let Input::Pick(id, p) = io.ask(Want::Pick, m!("Select an object to change")).filter(open).enter().undo().get()? else { return Ok(()) };
        let Some(k) = io.doc.get(id).map(|e| e.kind.clone()) else { continue };
        let now = reshape::length(&k);
        let len = match how {
            "DE" => now + v,
            "P" => now * v / 100.0,
            "T" => v,
            _ => {
                // As far as the point is along the last segment, seen from the end that stays.
                let q = io.ask(Want::Point, m!("Specify new end point")).rubber(Rubber::None).point()?;
                let c = k.curves();
                let first = p.dist(c[0].start()) < p.dist(c[c.len() - 1].end());
                let last = if first { c[0].reversed() } else { c[c.len() - 1].clone() };
                now - last.length() + along(&last, q)
            }
        };
        match reshape::with_length(&k, p, len) {
            Some(k) => {
                io.doc.set_kind(id, k);
                io.keep();
            }
            None => io.say(m!("Cannot give it that length")),
        }
    }
}

/// Length from the start of a curve to the place next to `q`, also past its end.
fn along(c: &Curve, q: Vec2) -> f64 {
    match c {
        Curve::Line { a, b } => (q - *a).dot((*b - *a).unit()),
        Curve::Arc { c, r, start, sweep } => geom::norm_angle(((q - *c).angle() - start) * sweep.signum()) * r,
        c => c.sub(0.0, c.project(q).0.max(1e-9)).length(),
    }
}

impl Input {
    /// Enter stands for the default key.
    pub fn or_key(self, k: &'static str) -> Input {
        if self == Input::Enter { Input::Key(k) } else { self }
    }
}

pub fn pedit(io: &mut Io) -> Res {
    let (id, _) = io.ask(Want::Pick, m!("Select polyline")).filter(cuttable).still().pick()?;
    let Some(e) = io.doc.get(id).cloned() else { return Ok(()) };
    // Lines and arcs become polylines, as when AutoCAD is told not to ask.
    let mut l = match (&e.kind, edit::join(std::slice::from_ref(&e.kind), 0.0)) {
        (Kind::Polyline(p), _) => p.clone(),
        (Kind::Line { .. } | Kind::Arc { .. }, _) => {
            let c = e.kind.curves();
            let first = entity::curve_vertex(&c[0]).ok_or(Stop::Need)?;
            Polyline { verts: vec![first, c[0].end().into()], closed: false, width: 0.0 }
        }
        _ => return Err(Stop::Fail(m!("Select a polyline, line or arc"))),
    };
    io.doc.set_kind(id, Kind::Polyline(l.clone()));
    loop {
        let ask = io.ask(Want::Key, m!("Enter an option"));
        let ask = ask.key_if(!l.closed, "C", "Close").key_if(l.closed, "O", "Open").key("J", "Join").key("W", "Width").key("E", "Edit vertex");
        let ask = ask.key("S", "Spline").key("D", "Decurve").key("R", "Reverse");
        let Input::Key(k) = ask.enter().undo().get()? else { return Ok(()) };
        match k {
            "C" => l.closed = true,
            "O" => l.closed = false,
            "W" => l.width = io.ask(Want::Num, m!("Specify new width for all segments")).num(l.width)?.max(0.0),
            "D" => l.verts.iter_mut().for_each(|v| v.bulge = 0.0),
            "R" => {
                if let Some(Kind::Polyline(p)) = reshape::reversed(&Kind::Polyline(l.clone())) {
                    l = p;
                }
            }
            "S" => {
                let pts: Vec<Vec2> = l.verts.iter().map(|v| v.p).collect();
                let s = Spline::controlled(&pts, l.closed).filter(|_| pts.len() > 2).ok_or(Stop::Fail(m!("At least three points are needed")))?;
                io.doc.set_kind(id, Kind::Spline(s));
                return Ok(());
            }
            "J" => {
                let mut ids = vec![id];
                ids.extend(io.select(m!("Select objects"))?.into_iter().filter(|i| *i != id));
                let kinds: Vec<Kind> = ids.iter().filter_map(|i| Some(io.doc.get(*i)?.kind.clone())).collect();
                let made = edit::join(&kinds, io.aperture * 0.05).into_iter().find(|(used, _)| used.contains(&0));
                let Some((used, Kind::Polyline(p))) = made else { return Err(Stop::Fail(m!("No ends touch"))) };
                used.iter().filter(|i| **i != 0).for_each(|i| io.doc.remove(ids[*i]));
                l = Polyline { width: l.width, ..p };
            }
            _ => vertex(io, &mut l)?,
        }
        io.doc.set_kind(id, Kind::Polyline(l.clone()));
        io.keep();
    }
}

fn vertex(io: &mut Io, l: &mut Polyline) -> Res {
    let p = io.ask(Want::Point, m!("Specify the vertex")).rubber(Rubber::None).point()?;
    let i = (0..l.verts.len()).min_by(|a, b| l.verts[*a].p.dist(p).total_cmp(&l.verts[*b].p.dist(p))).unwrap_or(0);
    let from = l.verts[i].p;
    let ask = io.ask(Want::Key, m!("Vertex at {}", input::fmt_point(from))).key("M", "Move").key("I", "Insert").key("D", "Delete").key("S", "Straighten");
    // R is Regen in AutoCAD: always up to date here, and it must not take anything away.
    match ask.quiet(&["R"]).default("M".into()).get()? {
        Input::Key("R") => {}
        Input::Key("I") => {
            let q = io.point_from(m!("Specify location for new vertex"), from)?;
            l.verts[i].bulge = 0.0;
            l.verts.insert(i + 1, q.into());
        }
        Input::Key("D") => {
            if l.verts.len() < 3 {
                return Err(Stop::Fail(m!("A polyline needs two vertices")));
            }
            l.verts.remove(i);
            let before = if i > 0 { i - 1 } else { l.verts.len() - 1 };
            l.verts[before].bulge = 0.0;
        }
        Input::Key("S") => l.verts[i].bulge = 0.0,
        _ => l.verts[i].p = io.point_from(m!("Specify new location for marked vertex"), from)?,
    }
    Ok(())
}

pub fn reverse(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let mut n = 0;
    for i in ids {
        if let Some(k) = io.doc.get(i).and_then(|e| reshape::reversed(&e.kind)) {
            io.doc.set_kind(i, k);
            n += 1;
        }
    }
    io.say(m!("Reversed {}", n));
    Ok(())
}

pub fn blend(io: &mut Io) -> Res {
    let open = |e: &Entity| cuttable(e) && !e.kind.is_closed() && !matches!(e.kind, Kind::Ray { .. });
    let (i, p) = io.ask(Want::Pick, m!("Select first object")).filter(open).still().pick()?;
    let (j, q) = io.ask(Want::Pick, m!("Select second object")).filter(open).pick()?;
    let (Some(a), Some(b)) = (io.doc.get(i).cloned(), io.doc.get(j).cloned()) else { return Ok(()) };
    let kind = reshape::blend(&a.kind, p, &b.kind, q).ok_or(Stop::Fail(m!("The size must not be zero")))?;
    io.doc.insert(Entity { props: a.props.clone(), kind });
    Ok(())
}

/// Everything on one side of a closed object goes.
pub fn extrim(io: &mut Io) -> Res {
    let edge = |e: &Entity| cuttable(e) && e.kind.is_closed();
    let (id, _) = io.ask(Want::Pick, m!("Select a closed object to trim along")).filter(edge).still().pick()?;
    let side = io.ask(Want::Point, m!("Specify the side to trim on")).rubber(Rubber::None).point()?;
    let Some(e) = io.doc.get(id).cloned() else { return Ok(()) };
    let cutter = e.kind.curves();
    let area = vec![cutter.iter().flat_map(|c| c.flatten(e.kind.bbox().size().len() * 1e-4)).collect::<Vec<_>>()];
    let inside = geom::point_in_loops(side, &area);
    let ids: Vec<Id> = io.doc.near(&e.kind.bbox()).into_iter().filter(|i| *i != id && io.doc.get(*i).is_some_and(|x| io.doc.is_editable(*i, x) && cuttable(x))).collect();
    let mut n = 0;
    for i in ids {
        let Some(x) = io.doc.get(i).cloned() else { continue };
        let Some(parts) = edit::keep_parts(&x.kind, &cutter, |mid| geom::point_in_loops(mid, &area) != inside) else { continue };
        super::modify::put(io, i, parts);
        n += 1;
    }
    io.say(m!("Trimmed {}", n));
    Ok(())
}

/// Copies along a curve. The first one stays where it is.
pub fn array_path(io: &mut Io, ids: &[Id]) -> Res {
    let path = |e: &Entity| cuttable(e) && !matches!(e.kind, Kind::Ray { .. });
    let (id, p) = io.ask(Want::Pick, m!("Select path curve")).filter(path).locked().still().pick()?;
    let mut path = io.doc.get(id).map(|e| e.kind.curves()).unwrap_or_default();
    if path.is_empty() || ids.contains(&id) {
        return Err(Stop::Fail(m!("The path must be another object")));
    }
    let closed = path[0].start().near(path[path.len() - 1].end(), 1e-9);
    if !closed && p.dist(path[path.len() - 1].end()) < p.dist(path[0].start()) {
        path = path.iter().rev().map(|c| c.reversed()).collect();
    }
    let total: f64 = path.iter().map(|c| c.length()).sum();
    let (n, step) = match io.ask(Want::Num, m!("Number of items")).key("D", "Distance between items").still().measure()? {
        Input::Num(n) => {
            let n = n.round().max(2.0);
            (n, total / if closed { n } else { n - 1.0 })
        }
        _ => {
            let d = positive(io.ask(Want::Num, m!("Specify distance between items along path")).num(0.0)?)?;
            ((total / d + 1e-9).floor() + if closed { 0.0 } else { 1.0 }, d)
        }
    };
    if n * ids.len() as f64 > super::modify::MAX_COPIES {
        return Err(Stop::Fail(m!("Too many copies")));
    }
    let turn = io.yes(m!("Align items with path?"), true)?;
    let at = |d: f64| {
        let mut left = d;
        let last = path.len() - 1;
        let i = path.iter().position(|c| if left <= c.length() + 1e-9 { true } else { left -= c.length(); false }).unwrap_or(last);
        let t = path[i].at_length(left.min(path[i].length()));
        (path[i].point(t), path[i].deriv(t).angle())
    };
    let (from, first) = at(0.0);
    for i in 1..n as usize {
        let (to, a) = at(step * i as f64);
        let t = if turn { Transform::rotate(a - first).about(from) } else { Transform::IDENTITY };
        transform(io, ids, &t.then(Transform::translate(to - from)), true);
    }
    Ok(())
}

pub fn array_along(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    array_path(io, &ids)
}

// ---- texts ------------------------------------------------------------------

/// Change every selected text; how many there were.
fn texts(io: &mut Io, ids: &[Id], mut f: impl FnMut(&mut Text, usize)) -> Res {
    let mut n = 0;
    for i in ids {
        let Some(Kind::Text(t)) = io.doc.get(*i).map(|e| e.kind.clone()) else { continue };
        let mut t = t;
        f(&mut t, n);
        n += 1;
        if Kind::Text(t.clone()).is_valid() {
            io.doc.set_kind(*i, Kind::Text(t));
        }
    }
    if n == 0 {
        return Err(Stop::Fail(m!("No text was selected")));
    }
    io.say(m!("Changed {}", n));
    Ok(())
}

/// Put `at` of the box where `to` is: 0 is left or bottom, 1 is right or top.
fn anchor(t: &Text, h: HAlign, v: VAlign) -> Vec2 {
    let c = t.corners();
    let x = match h { HAlign::Left => 0.0, HAlign::Center => 0.5, HAlign::Right => 1.0 };
    let y = match v { VAlign::Baseline | VAlign::Bottom => 0.0, VAlign::Middle => 0.5, VAlign::Top => 1.0 };
    c[0] + (c[1] - c[0]) * x + (c[3] - c[0]) * y
}

pub fn scale_text(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    // Enter keeps the heights, so the prompt shows what they are.
    let mut heights = ids.iter().filter_map(|i| if let Kind::Text(t) = &io.doc.get(*i)?.kind { Some(t.height) } else { None });
    let first = heights.next();
    let now = first.filter(|h| heights.all(|x| x == *h)).map_or("*".into(), input::fmt);
    let base = super::annotate::ask_base(io)?;
    let (h, k) = match io.ask(Want::Num, m!("Specify new height")).key("P", "Paper height").key("S", "Scale factor").default(now).measure()? {
        Input::Num(h) => (Some(positive(h)?), 1.0),
        Input::Key("P") => (Some(positive(io.ask(Want::Num, m!("Specify new paper height")).num(2.5)?)? * io.doc.settings().scale), 1.0),
        Input::Key(_) => (None, positive(io.ask(Want::Num, m!("Specify scale factor")).num(1.0)?)?),
        _ => (None, 1.0),
    };
    texts(io, &ids, |t, _| {
        let k = h.map_or(k, |h| h / t.height);
        if let Some((halign, valign)) = base {
            let fixed = rejustified(t, halign, valign).pos;
            t.pos = fixed + (t.pos - fixed) * k;
        }
        t.height *= k;
    })
}

/// The letters stay where they are, only their point moves.
fn rejustified(t: &Text, halign: HAlign, valign: VAlign) -> Text {
    let new = Text { halign, valign, ..t.clone() };
    Text { pos: t.pos + (t.corners()[0] - new.corners()[0]), ..new }
}

pub fn justify_text(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let (h, v) = super::annotate::ask_justify(io)?;
    texts(io, &ids, |t, _| *t = rejustified(t, h, v))
}

pub fn text_case(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let ask = io.ask(Want::Key, m!("Select case")).key("S", "Sentence case").key("L", "Lowercase").key("U", "Uppercase").key("T", "Title").key("O", "Toggle case");
    let Input::Key(k) = ask.default("U".into()).get()?.or_key("U") else { return Ok(()) };
    texts(io, &ids, |t, _| {
        let mut start = true;
        t.content = t.content.chars().flat_map(|c| {
            let up = match k { "U" => true, "L" => false, "O" => c.is_lowercase(), _ => start };
            start = match k { "T" => !c.is_alphanumeric(), _ => (start && !c.is_alphanumeric()) || matches!(c, '.' | '!' | '?' | '\n') };
            if up { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() }
        }).collect();
    })
}

pub fn number_texts(io: &mut Io) -> Res {
    let mut ids = io.select(m!("Select objects"))?;
    let by = io.ask(Want::Key, m!("Sort selected objects by")).key("X", "X").key("Y", "Y").key("S", "Select order").default("S".into()).get()?;
    let at = |i: &Id| match io.doc.get(*i).map(|e| &e.kind) { Some(Kind::Text(t)) => t.pos, _ => Vec2::ZERO };
    match by {
        Input::Key("X") => ids.sort_by(|a, b| at(a).x.total_cmp(&at(b).x)),
        // From the top down, as one reads.
        Input::Key("Y") => ids.sort_by(|a, b| at(b).y.total_cmp(&at(a).y)),
        _ => {}
    }
    let from = io.num(m!("Specify starting number"), 1.0)?;
    let step = io.num(m!("Specify increment"), 1.0)?;
    let ask = io.ask(Want::Key, m!("Placement of numbers in text")).key("O", "Overwrite").key("P", "Prefix").key("S", "Suffix").key("F", "Find and replace");
    let Input::Key(k) = ask.default("P".into()).get()?.or_key("P") else { return Ok(()) };
    let find = if k == "F" { io.text(m!("Find"), "")? } else { String::new() };
    texts(io, &ids, |t, i| {
        let n = input::fmt(from + step * i as f64);
        t.content = match k {
            "O" => n,
            "P" => format!("{n} {}", t.content),
            "S" => format!("{} {n}", t.content),
            _ if !find.is_empty() => t.content.replacen(&find, &n, 1),
            _ => return,
        };
    })
}

pub fn rotate_text(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.ask(Want::Angle, m!("New absolute rotation")).key("M", "Most readable").default("M".into()).get()?;
    let a = if let Input::Num(d) = a { Some(d.to_radians()) } else { None };
    texts(io, &ids, |t, _| {
        let mid = anchor(t, HAlign::Center, VAlign::Middle);
        t.rotation = a.unwrap_or_else(|| geom::readable_angle(t.rotation));
        t.pos += mid - anchor(t, HAlign::Center, VAlign::Middle);
    })
}

pub fn fit_text(io: &mut Io) -> Res {
    let (id, _) = io.ask(Want::Pick, m!("Select text to stretch or shrink")).filter(|e| matches!(e.kind, Kind::Text(_))).still().pick()?;
    let Some(Kind::Text(t)) = io.doc.get(id).map(|e| e.kind.clone()) else { return Ok(()) };
    let c = t.corners();
    let len = positive(io.ask(Want::Num, m!("Specify new width")).base(c[0]).num(0.0)?)?;
    let now = positive(c[0].dist(c[1]))?;
    let new = Text { width: t.width * len / now, ..t.clone() };
    let pos = new.pos + (c[0] - new.corners()[0]);
    io.doc.set_kind(id, Kind::Text(Text { pos, ..new }));
    Ok(())
}

pub fn text_to_mtext(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let mut v: Vec<(Id, Text)> = ids.iter().filter_map(|i| if let Kind::Text(t) = &io.doc.get(*i)?.kind { Some((*i, t.clone())) } else { None }).collect();
    let Some(first) = v.first().cloned() else { return Err(Stop::Fail(m!("No text was selected"))) };
    // From the top down, seen the way the first one is turned.
    let key = |t: &Text| (t.pos - first.1.pos).rotate(-first.1.rotation);
    let row = first.1.height * 0.5;
    v.sort_by(|a, b| {
        let (p, q) = (key(&a.1), key(&b.1));
        if (p.y - q.y).abs() < row { p.x.total_cmp(&q.x) } else { q.y.total_cmp(&p.y) }
    });
    let top = v[0].1.clone();
    let content = v.iter().map(|x| x.1.content.as_str()).collect::<Vec<_>>().join("\n");
    let corner = anchor(&top, HAlign::Left, VAlign::Top);
    let kind = Kind::Text(Text { content, halign: HAlign::Left, valign: VAlign::Top, pos: corner, ..top });
    v.iter().skip(1).for_each(|x| io.doc.remove(x.0));
    io.doc.set_kind(v[0].0, kind);
    io.say(m!("Joined into {}", 1));
    Ok(())
}

// ---- where things belong ----------------------------------------------------

/// Objects of a block, taken out of it one at a time.
pub fn ncopy(io: &mut Io) -> Res {
    let nested = |e: &Entity| matches!(e.kind, Kind::Insert(_));
    let mut found: Vec<Entity> = vec![];
    while let Input::Pick(id, p) = io.ask(Want::Pick, m!("Select nested objects to copy")).filter(nested).locked().enter().undo().still().get()? {
        let Some(e) = io.doc.get(id).cloned() else { continue };
        let near = io.doc.expand(&e).into_iter().filter_map(|x| Some((io.doc.hit(&x, p, io.aperture)?, x)));
        if let Some((_, x)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            found.push(x);
        }
    }
    if found.is_empty() {
        return Err(Stop::Fail(m!("Nothing selected")));
    }
    let a = io.ask(Want::Point, m!("Specify base point (Enter: in place)")).enter().get()?;
    let d = if let Input::Point(a) = a { io.point_from(m!("Specify target point"), a)? - a } else { Vec2::ZERO };
    for e in found {
        io.doc.insert(Entity { kind: e.kind.transform(&Transform::translate(d)), ..e });
    }
    Ok(())
}

/// Between a layout and the model, at the scale of a viewport, so that nothing seems to move.
pub fn change_space(io: &mut Io) -> Res {
    if io.doc.space() == MODEL {
        return Err(Stop::Fail(m!("Go to a layout first")));
    }
    let views: Vec<(Id, Viewport)> = io.doc.iter().filter_map(|(i, e)| if let Kind::Viewport(v) = &e.kind { Some((i, (**v).clone())) } else { None }).collect();
    let ids = io.select(m!("Select objects"))?;
    let v = match &views[..] {
        [] => return Err(Stop::Fail(m!("The layout has no viewport"))),
        [one] => one.1.clone(),
        _ => {
            let (i, _) = io.ask(Want::Pick, m!("Select viewport")).filter(super::layout::is_viewport).locked().still().pick()?;
            views.iter().find(|x| x.0 == i).map(|x| x.1.clone()).ok_or(Stop::Fail(m!("Nothing selected")))?
        }
    };
    let here = io.doc.space();
    let back = v.back();
    let mut moved = vec![];
    for i in ids {
        let Some(e) = io.doc.get(i).cloned().filter(|e| !super::layout::is_viewport(e)) else { continue };
        moved.push(Entity { kind: e.kind.transform(&back), ..(*e).clone() });
        io.doc.remove(i);
    }
    let n = moved.len();
    io.doc.switch(MODEL);
    moved.into_iter().for_each(|e| {
        io.doc.insert(e);
    });
    io.doc.switch(here);
    io.say(m!("{} objects moved to the model", n));
    Ok(())
}

pub fn set_by_layer(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    for i in &ids {
        if let Some(e) = io.doc.get(*i) {
            let props = Props { layer: e.props.layer, ltscale: e.props.ltscale, ..Props::default() };
            let e = Entity { props, ..(**e).clone() };
            io.doc.replace(*i, e);
        }
    }
    io.say(m!("Changed {}", ids.len()));
    Ok(())
}
