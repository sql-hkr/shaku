use super::draw::positive;
use super::manage;
use crate::io::*;
use crate::{input, m};
use shaku_core::*;
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::sync::Arc;

pub fn put(io: &mut Io, id: Id, kinds: Vec<Kind>) {
    let Some(e) = io.doc.get(id).cloned() else { return };
    let mut it = kinds.into_iter().filter(|k| k.is_valid());
    match it.next() {
        Some(kind) => io.doc.set_kind(id, kind),
        None => io.doc.remove(id),
    }
    for kind in it {
        io.doc.insert(Entity { props: e.props.clone(), kind });
    }
}

/// Texts and dimensions in front, hatches behind.
pub fn text_to_front(io: &mut Io) -> Res {
    restack(io, |k| matches!(k, Kind::Text(_) | Kind::Dimension(_)), Stack::Front)
}
pub fn hatch_to_back(io: &mut Io) -> Res {
    restack(io, |k| matches!(k, Kind::Hatch(_)), Stack::Back)
}
fn restack(io: &mut Io, of: fn(&Kind) -> bool, to: Stack) -> Res {
    let ids: Vec<Id> = io.doc.iter().filter(|(i, e)| of(&e.kind) && io.doc.is_editable(*i, e)).map(|x| x.0).collect();
    io.doc.stack(&ids, &to);
    io.say(m!("Changed {}", ids.len()));
    Ok(())
}

pub fn break_at_point(io: &mut Io) -> Res {
    let (id, _) = io.ask(Want::Pick, m!("Select object")).filter(cuttable).still().pick()?;
    let p = io.ask(Want::Point, m!("Specify break point")).rubber(Rubber::None).point()?;
    let Some(k) = io.doc.get(id).map(|e| e.kind.clone()) else { return Ok(()) };
    let parts = edit::break_at(&k, p, p).ok_or(Stop::Fail(m!("Cannot break it there")))?;
    put(io, id, parts);
    Ok(())
}

pub fn edit_hatch(io: &mut Io) -> Res {
    let ids = io.select(m!("Select hatch objects"))?;
    let of = |io: &Io, i: Id| if let Some(Kind::Hatch(h)) = io.doc.get(i).map(|e| &e.kind) { Some(h.clone()) } else { None };
    let Some(first) = ids.iter().find_map(|i| of(io, *i)) else { return Err(Stop::Fail(m!("No hatch was selected"))) };
    let old = match &first.fill {
        HatchFill::Pattern { name, angle, scale } => (name.clone(), *scale, angle.to_degrees()),
        _ => ("SOLID".into(), io.doc.settings().scale, 0.0),
    };
    let (name, scale, angle) = super::draw::ask_pattern(io, old)?;
    let fill = super::draw::filling(&name, scale, angle);
    for i in ids {
        if let Some(h) = of(io, i) {
            io.doc.set_kind(i, Kind::Hatch(Hatch { fill: fill.clone(), ..h }));
        }
    }
    Ok(())
}

/// Transform the objects, or copies of them.
pub fn transform(io: &mut Io, ids: &[Id], t: &Transform, copy: bool) -> Vec<Id> {
    let mut out = vec![];
    // Copies of a group are a group of their own.
    let mut groups = BTreeMap::new();
    for id in ids {
        let Some(e) = io.doc.get(*id).cloned() else { continue };
        let kind = e.kind.transform(t);
        if copy {
            let group = e.props.group.map(|g| *groups.entry(g).or_insert_with(|| io.doc.new_group()));
            out.push(io.doc.insert(Entity { props: Props { group, ..e.props.clone() }, kind }));
        } else {
            io.doc.set_kind(*id, kind);
            out.push(*id);
        }
    }
    out
}

pub fn erase(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    io.env.erased = Some(Arc::new(ids.iter().filter_map(|i| io.doc.get(*i).map(|e| (**e).clone())).collect()));
    ids.iter().for_each(|i| io.doc.remove(*i));
    io.say(m!("Erased {}", ids.len()));
    Ok(())
}

/// What ERASE took away last, even if other things have been done since.
pub fn oops(io: &mut Io) -> Res {
    let old = io.env.erased.take().ok_or(Stop::Fail(m!("Nothing has been erased")))?;
    // The layer may be gone by now.
    let ids = old.iter().map(|e| {
        let layer = if io.doc.tables().layers.contains_key(&e.props.layer) { e.props.layer } else { LayerId(0) };
        io.doc.insert(Entity { props: Props { layer, ..e.props.clone() }, kind: e.kind.clone() })
    }).collect();
    io.leave_selected(ids);
    Ok(())
}

pub fn move_(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.point(m!("Specify base point"))?;
    let d = io.displacement(a)?;
    transform(io, &ids, &Transform::translate(d), false);
    Ok(())
}

fn on_one_another() -> Stop {
    Stop::Fail(m!("That would put objects on one another"))
}

pub fn copy(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.point(m!("Specify base point"))?;
    let Input::Point(mut b) = io.target(a).undo().get()? else {
        if a == Vec2::ZERO {
            return Err(on_one_another());
        }
        transform(io, &ids, &Transform::translate(a), true);
        return Ok(());
    };
    loop {
        transform(io, &ids, &Transform::translate(b - a), true);
        io.keep();
        b = match io.ask(Want::Point, m!("Specify target point")).base(a).enter().undo().get()? {
            Input::Point(b) => b,
            _ => return Ok(()),
        };
    }
}

pub fn rotate(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let c = io.point(m!("Specify base point"))?;
    let mut copy = false;
    let a = loop {
        match io.ask(Want::Angle, m!("Specify rotation angle")).key("C", "Copy").key("R", "Reference").base(c).measure()? {
            Input::Num(d) => break d.to_radians(),
            Input::Key("C") => copy = true,
            Input::Key(_) => {
                let from = io.angle(m!("Specify reference angle"), 0.0, None)?;
                break io.ask(Want::Angle, m!("Specify new angle")).base(c).angle(0.0)? - from;
            }
            _ => return Ok(()),
        }
    };
    let ids = transform(io, &ids, &Transform::rotate(a).about(c), copy);
    io.leave_selected(ids);
    Ok(())
}

pub fn align(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.point(m!("Specify first source point"))?;
    let to = io.point_from(m!("Specify first destination point"), a)?;
    let mut t = Transform::translate(to - a);
    if let Input::Point(b) = io.ask(Want::Point, m!("Specify second source point (Enter: only move)")).enter().get()? {
        let end = io.point_from(m!("Specify second destination point"), b)?;
        if a.near(b, 1e-9) || to.near(end, 1e-9) {
            return Err(Stop::Fail(m!("The size must not be zero")));
        }
        t = t.then(Transform::rotate((end - to).angle() - (b - a).angle()).about(to));
        if io.yes(m!("Scale objects based on alignment points?"), false)? {
            let k = to.dist(end) / a.dist(b);
            t = t.then(Transform::scale(k, k).about(to));
        }
    }
    let ids = transform(io, &ids, &t, false);
    io.leave_selected(ids);
    Ok(())
}

pub fn draw_order(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let ask = io.ask(Want::Key, m!("Enter object ordering option")).key("A", "Above objects").key("U", "Under objects").key("F", "Front").key("B", "Back");
    let to = match ask.default("B".into()).get()? {
        Input::Key("A") => Stack::Above(io.select(m!("Select reference objects"))?),
        Input::Key("U") => Stack::Under(io.select(m!("Select reference objects"))?),
        Input::Key("F") => Stack::Front,
        _ => Stack::Back,
    };
    if !io.doc.stack(&ids, &to) {
        return Err(Stop::Fail(m!("The reference objects must be other objects")));
    }
    Ok(())
}

pub fn overkill(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let mut r = overlap::Rules { tol: 1e-6, partial: true, ends: true };
    loop {
        let ask = io.ask(Want::Key, m!("Enter an option to change (Enter: go)"));
        let ask = ask.key("O", "Tolerance").key("T", "Combine partial overlap").key("E", "Combine end to end");
        match ask.enter().get()? {
            Input::Key("O") => r.tol = positive(io.num(m!("Specify tolerance"), r.tol)?)?,
            Input::Key("T") => r.partial = io.yes(m!("Combine objects that partially overlap?"), r.partial)?,
            Input::Key("E") => r.ends = io.yes(m!("Combine objects aligned end to end?"), r.ends)?,
            _ => break,
        }
    }
    let list: Vec<(Id, &Entity)> = ids.iter().filter_map(|i| Some((*i, &**io.doc.get(*i)?))).collect();
    let c = overlap::clean(&list, &r);
    for (id, k) in c.longer {
        io.doc.set_kind(id, k);
    }
    c.twice.iter().chain(&c.joined).for_each(|i| io.doc.remove(*i));
    io.say(m!("{} duplicates deleted, {} objects combined into others", c.twice.len(), c.joined.len()));
    Ok(())
}

pub fn scale(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let c = io.point(m!("Specify base point"))?;
    let mut copy = false;
    let k = loop {
        match io.ask(Want::Num, m!("Specify scale factor")).key("C", "Copy").key("R", "Reference").base(c).measure()? {
            Input::Num(k) => break k,
            Input::Key("C") => copy = true,
            Input::Key(_) => {
                let from = positive(io.ask(Want::Num, m!("Specify reference length")).num(1.0)?)?;
                break io.ask(Want::Num, m!("Specify new length")).base(c).num(1.0)? / from;
            }
            _ => return Ok(()),
        }
    };
    let ids = transform(io, &ids, &{ let k = positive(k)?; Transform::scale(k, k).about(c) }, copy);
    io.leave_selected(ids);
    Ok(())
}

pub fn mirror(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.point(m!("Specify first point of mirror line"))?;
    let b = io.point_from(m!("Specify second point of mirror line"), a)?;
    if a.near(b, 0.0) {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    let t = Transform::mirror(a, b);
    let new = transform(io, &ids, &t, true);
    if io.yes(m!("Erase source objects?"), false)? {
        // Keep the identity of the originals.
        new.iter().for_each(|i| io.doc.remove(*i));
        transform(io, &ids, &t, false);
    }
    Ok(())
}

pub fn offset(io: &mut Io) -> Res {
    let d = positive(io.num(m!("Specify offset distance"), io.env.offset)?)?;
    io.env.offset = d;
    loop {
        let round = |e: &Entity| !matches!(e.kind, Kind::Text(_) | Kind::Hatch(_) | Kind::Insert(_) | Kind::Dimension(_) | Kind::Point { .. });
        let a = io.ask(Want::Pick, m!("Select object to offset")).filter(round).locked().enter().undo().still().get()?;
        let Input::Pick(id, _) = a else { return Ok(()) };
        let side = io.ask(Want::Point, m!("Specify point on side to offset")).rubber(Rubber::None).undo().point()?;
        let Some(e) = io.doc.get(id).cloned() else { continue };
        match edit::offset(&e.kind, d, side) {
            Some(kind) => {
                io.doc.insert(Entity { props: e.props.clone(), kind });
                io.keep();
            }
            None => io.say(m!("Cannot offset by that distance")),
        }
    }
}

/// Curves of everything visible except `id` that come near `area`.
fn others(io: &Io, id: Id, area: Option<BBox>) -> Vec<Curve> {
    let d = &io.doc;
    d.iter()
        .filter(|(i, e)| *i != id && d.is_visible(*i, e) && !matches!(e.kind, Kind::Hatch(_) | Kind::Text(_) | Kind::Dimension(_)))
        .filter(|(_, e)| area.is_none_or(|a| d.bbox_of(&e.kind).intersects(&a)))
        .flat_map(|(_, e)| d.curves_of(e))
        .collect()
}

pub fn cuttable(e: &Entity) -> bool {
    matches!(e.kind, Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. } | Kind::Ellipse { .. } | Kind::Polyline(_) | Kind::Spline(_))
}

/// Lines without end as well: what is left of them has one.
fn has_parts(e: &Entity) -> bool {
    cuttable(e) || matches!(e.kind, Kind::Ray { .. })
}

pub fn trim(io: &mut Io) -> Res {
    loop {
        let a = io.ask(Want::Pick, m!("Select object to trim")).filter(has_parts).enter().undo().get()?;
        let Input::Pick(id, p) = a else { return Ok(()) };
        let Some(k) = io.doc.get(id).map(|e| e.kind.clone()) else { continue };
        let cutters = others(io, id, Some(k.bbox().grow(io.aperture * 1e-3)));
        match edit::trim(&k, p, &cutters) {
            Some(v) => {
                put(io, id, v);
                io.keep();
            }
            None => io.say(m!("Nothing crosses it there")),
        }
    }
}

pub fn extend(io: &mut Io) -> Res {
    loop {
        let open = |e: &Entity| cuttable(e) && !e.kind.is_closed();
        let a = io.ask(Want::Pick, m!("Select object to extend")).filter(open).enter().undo().get()?;
        let Input::Pick(id, p) = a else { return Ok(()) };
        let Some(k) = io.doc.get(id).map(|e| e.kind.clone()) else { continue };
        let bounds = others(io, id, None);
        match edit::extend(&k, p, &bounds) {
            Some(v) => {
                put(io, id, vec![v]);
                io.keep();
            }
            None => io.say(m!("Nothing to extend to")),
        }
    }
}

fn corner_error(e: edit::CornerError) -> Stop {
    Stop::Fail(match e {
        edit::CornerError::Unsupported => m!("Select lines, arcs, circles or neighbouring polyline segments"),
        edit::CornerError::Parallel => m!("The objects do not meet"),
        edit::CornerError::TooLarge => m!("Too large for these objects"),
    })
}

fn corner(io: &mut Io, first: (Id, Vec2), d1: f64, d2: Option<f64>) -> Res {
    let (j, q) = io.ask(Want::Pick, m!("Select second object")).filter(cuttable).pick()?;
    let (i, p) = first;
    let (Some(a), Some(b)) = (io.doc.get(i).cloned(), io.doc.get(j).cloned()) else { return Ok(()) };
    if i == j {
        let Kind::Polyline(l) = &a.kind else { return Err(corner_error(edit::CornerError::Unsupported)) };
        let l = edit::polyline_corner(l, p, q, d1, d2).map_err(corner_error)?;
        io.doc.set_kind(i, Kind::Polyline(l));
        return Ok(());
    }
    let c = match d2 {
        None => edit::fillet(&a.kind, p, &b.kind, q, d1),
        Some(d2) => edit::chamfer(&a.kind, p, &b.kind, q, d1, d2),
    }
    .map_err(corner_error)?;
    io.doc.set_kind(i, c.first);
    io.doc.set_kind(j, c.second);
    if let Some(kind) = c.joint {
        let props = if a.props.layer == b.props.layer { a.props.clone() } else { io.doc.current_props() };
        io.doc.insert(Entity { props, kind });
    }
    Ok(())
}

pub fn fillet(io: &mut Io) -> Res {
    loop {
        let msg = m!("Select first object (radius {})", input::fmt(io.env.fillet));
        match io.ask(Want::Pick, msg).key("R", "Radius").filter(cuttable).still().get()? {
            Input::Pick(i, p) => return corner(io, (i, p), io.env.fillet, None),
            _ => io.env.fillet = io.num(m!("Specify radius"), io.env.fillet)?.max(0.0),
        }
    }
}

pub fn chamfer(io: &mut Io) -> Res {
    loop {
        let (a, b) = io.env.chamfer;
        let msg = m!("Select first object (distances {}, {})", input::fmt(a), input::fmt(b));
        match io.ask(Want::Pick, msg).key("D", "Distance").filter(cuttable).still().get()? {
            Input::Pick(i, p) => return corner(io, (i, p), a, Some(b)),
            _ => {
                let a = io.num(m!("Specify first chamfer distance"), a)?.max(0.0);
                let b = io.num(m!("Specify second chamfer distance"), a)?.max(0.0);
                io.env.chamfer = (a, b);
            }
        }
    }
}

pub fn stretch(io: &mut Io) -> Res {
    let a = loop {
        // C for a crossing box may be said; it is always one.
        if let Input::Point(p) = io.ask(Want::Point, m!("Specify first corner of the area to stretch")).quiet(&["C"]).get()? {
            break p;
        }
    };
    let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
    let w = BBox::new(a, b);
    let ids = io.doc.pick_box(w, true);
    if ids.is_empty() {
        return Err(Stop::Fail(m!("Nothing selected")));
    }
    // Enter may end the selection, as for other commands.
    let a = match io.ask(Want::Point, m!("Specify base point")).enter().get()? {
        Input::Point(p) => p,
        _ => io.point(m!("Specify base point"))?,
    };
    let d = io.displacement(a)?;
    for i in ids {
        if let Some(k) = io.doc.get(i).map(|e| edit::stretch(&e.kind, &w, d)) {
            io.doc.set_kind(i, k);
        }
    }
    Ok(())
}

pub const MAX_COPIES: f64 = 100_000.0;

pub fn array(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io.ask(Want::Key, m!("Array type")).key("R", "Rectangular").key("PA", "Path").key("P", "Polar").quiet(&["PO"]).default("R".into()).get()?;
    if a == Input::Key("PA") {
        return super::reshape::array_path(io, &ids);
    }
    let too_many = |n: f64| if n * ids.len() as f64 > MAX_COPIES { Err(Stop::Fail(m!("Too many copies"))) } else { Ok(()) };
    if !matches!(a, Input::Key("P" | "PO")) {
        let ny = io.num(m!("Number of rows"), 1.0)?.round().max(1.0);
        let nx = io.num(m!("Number of columns"), 3.0)?.round().max(1.0);
        too_many(nx * ny)?;
        let (mut dx, mut dy) = (None, 0.0);
        if ny > 1.0 {
            match io.ask(Want::Num, m!("Row spacing, or first corner of a cell")).get()? {
                Input::Num(n) => dy = n,
                Input::Point(a) => {
                    let d = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()? - a;
                    (dx, dy) = (Some(d.x), d.y);
                }
                _ => {}
            }
        }
        let dx = match dx {
            Some(d) => d,
            None if nx > 1.0 => io.ask(Want::Num, m!("Column spacing")).num(0.0)?,
            None => 0.0,
        };
        if nx > 1.0 && dx == 0.0 || ny > 1.0 && dy == 0.0 {
            return Err(on_one_another());
        }
        for r in 0..ny as i64 {
            for c in 0..nx as i64 {
                if (r, c) != (0, 0) {
                    transform(io, &ids, &Transform::translate(vec2(dx * c as f64, dy * r as f64)), true);
                }
            }
        }
        return Ok(());
    }
    // AutoCAD goes by the last object: the centre of a circle, the start of a line, the place of a block. That is the first grip.
    let mut base = ids.last().and_then(|i| io.doc.get(*i)?.kind.grips().first().copied()).unwrap_or_default();
    let c = loop {
        match io.ask(Want::Point, m!("Specify center point")).key("B", "Base point").get()? {
            Input::Point(p) => break p,
            _ => base = io.ask(Want::Point, m!("Specify base point")).still().point()?,
        }
    };
    let n = match io.ask(Want::Num, m!("Number of items (Enter: as many as fit)")).enter().measure()? {
        Input::Num(n) => Some(n.round().max(2.0)),
        _ => None,
    };
    let fill = io.angle(m!("Angle to fill"), TAU, None)?;
    let full = (fill.abs() - TAU).abs() < 1e-9;
    let between = if n.is_none() || fill == 0.0 { Some(io.ask(Want::Angle, m!("Angle between items")).base(c).angle(0.0)?) } else { None };
    let (n, step) = match (n, between) {
        (Some(n), Some(a)) => (n, a),
        (Some(n), None) => (n, fill / if full { n } else { n - 1.0 }),
        // The direction is that of the angle to fill.
        (None, a) => {
            let a = positive(a.unwrap_or(0.0).abs())?;
            ((fill.abs() / a + 1e-9).floor() + if full { 0.0 } else { 1.0 }, a.copysign(fill))
        }
    };
    if n < 2.0 {
        return Err(Stop::Fail(m!("No copy fits into that angle")));
    }
    too_many(n)?;
    let turn = io.yes(m!("Rotate arrayed objects?"), true)?;
    let back = |i: i64| (step * i as f64 / TAU - (step * i as f64 / TAU).round()).abs() < 1e-9;
    if (1..n as i64).any(back) || !turn && base.near(c, 1e-9) {
        return Err(on_one_another());
    }
    for i in 1..n as i64 {
        let r = Transform::rotate(step * i as f64).about(c);
        let t = if turn { r } else { Transform::translate(r.apply(base) - base) };
        transform(io, &ids, &t, true);
    }
    Ok(())
}

pub fn break_(io: &mut Io) -> Res {
    let (id, mut p) = io.ask(Want::Pick, m!("Select object at the first break point")).filter(has_parts).still().pick()?;
    let q = match io.ask(Want::Point, m!("Specify second break point")).key("F", "First point").key("S", "Break at point").rubber(Rubber::None).get()? {
        Input::Point(q) => q,
        Input::Key("F") => {
            p = io.ask(Want::Point, m!("Specify first break point")).rubber(Rubber::None).point()?;
            io.ask(Want::Point, m!("Specify second break point")).rubber(Rubber::None).point()?
        }
        _ => p,
    };
    let Some(k) = io.doc.get(id).map(|e| e.kind.clone()) else { return Ok(()) };
    match edit::break_at(&k, p, q) {
        Some(v) => put(io, id, v),
        None => return Err(Stop::Fail(m!("Cannot break it there"))),
    }
    Ok(())
}

pub fn join(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let kinds: Vec<Kind> = ids.iter().filter_map(|i| Some(io.doc.get(*i)?.kind.clone())).collect();
    let made = edit::join(&kinds, io.aperture * 0.05);
    if made.is_empty() {
        return Err(Stop::Fail(m!("No ends touch")));
    }
    let n = made.len();
    for (used, kind) in made {
        io.doc.set_kind(ids[used[0]], kind);
        used[1..].iter().for_each(|i| io.doc.remove(ids[*i]));
    }
    io.say(m!("Joined into {}", n));
    Ok(())
}

pub fn explode(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let mut n = 0;
    for i in ids {
        let Some(e) = io.doc.get(i).cloned() else { continue };
        if let Some(parts) = edit::explode(io.doc, &e) {
            io.doc.remove(i);
            parts.into_iter().for_each(|p| {
                io.doc.insert(p);
            });
            n += 1;
        }
    }
    if n == 0 {
        return Err(Stop::Fail(m!("Nothing to explode")));
    }
    io.say(m!("Exploded {}", n));
    Ok(())
}

pub fn matchprop(io: &mut Io) -> Res {
    let (i, _) = io.ask(Want::Pick, m!("Select source object")).locked().still().pick()?;
    let ids = io.select(m!("Select destination objects"))?;
    let Some(src) = io.doc.get(i).cloned() else { return Ok(()) };
    for id in ids {
        let Some(e) = io.doc.get(id).cloned() else { continue };
        let mut kind = e.kind.clone();
        match (&mut kind, &src.kind) {
            (Kind::Text(a), Kind::Text(b)) => (a.height, a.width, a.spacing) = (b.height, b.width, b.spacing),
            (Kind::Hatch(a), Kind::Hatch(b)) => a.fill = b.fill.clone(),
            (Kind::Dimension(a), Kind::Dimension(b)) => a.style = b.style.clone(),
            _ => {}
        }
        // What is moved together is not a look.
        io.doc.replace(id, Entity { props: Props { group: e.props.group, ..src.props.clone() }, kind });
    }
    Ok(())
}

/// What the objects have, or `*` where they differ, as in the side panel.
fn shared(io: &Io, ids: &[Id], of: impl Fn(&Props) -> String) -> String {
    let mut all = ids.iter().filter_map(|i| Some(of(&io.doc.get(*i)?.props)));
    let first = all.next().unwrap_or_default();
    if all.all(|x| x == first) { first } else { "*".into() }
}

/// `None` is Enter: every object keeps its own.
fn new_value(io: &mut Io, msg: crate::i18n::Msg, now: String) -> Res<Option<String>> {
    Ok(if let Input::Text(s) = io.ask(Want::Text, msg).default(now).get()? { Some(s) } else { None })
}

pub fn chprop(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    io.leave_selected(ids.clone());
    loop {
        let a = io
            .ask(Want::Key, m!("Property to change"))
            .key("C", "Color")
            .key("LA", "Layer")
            .key("LT", "Linetype")
            .key("S", "Linetype scale")
            .key("LW", "Lineweight")
            .enter()
            .undo()
            .get()?;
        let Input::Key(k) = a else { return Ok(()) };
        let set: Box<dyn Fn(&mut Props)> = match k {
            "C" => {
                let now = shared(io, &ids, |p| input::color_name(p.color));
                let Some(s) = new_value(io, m!("Color (1-255, name, #rrggbb, BYLAYER)"), now)? else { continue };
                let c = manage::color_named(&s)?;
                Box::new(move |p| p.color = c)
            }
            "LA" => {
                let now = shared(io, &ids, |p| io.doc.tables().layer(p.layer).name.clone());
                let Some(s) = new_value(io, m!("Layer name"), now)? else { continue };
                let l = manage::layer_named(io, &s)?;
                Box::new(move |p| p.layer = l)
            }
            "LT" => {
                let now = shared(io, &ids, |p| match &p.linetype {
                    LinetypeRef::ByLayer => "BYLAYER".into(),
                    LinetypeRef::ByBlock => "BYBLOCK".into(),
                    LinetypeRef::Named(n) => n.to_string(),
                });
                let Some(s) = new_value(io, manage::linetypes(io), now)? else { continue };
                let l = manage::linetype_named(io, &s)?;
                Box::new(move |p| p.linetype = l.clone())
            }
            "S" => {
                let now = shared(io, &ids, |p| input::fmt(p.ltscale));
                let Input::Num(v) = io.ask(Want::Num, m!("Linetype scale")).default(now).measure()? else { continue };
                let v = positive(v)?;
                Box::new(move |p| p.ltscale = v)
            }
            _ => {
                let now = shared(io, &ids, |p| p.weight.map_or("BYLAYER".into(), |w| input::fmt(w as f64 / 100.0)));
                let Some(s) = new_value(io, m!("Lineweight in mm (0-2.11, BYLAYER)"), now)? else { continue };
                let w = manage::weight_named(&s)?;
                Box::new(move |p| p.weight = w)
            }
        };
        for i in &ids {
            if let Some(e) = io.doc.get(*i) {
                let mut e = (**e).clone();
                set(&mut e.props);
                io.doc.replace(*i, e);
            }
        }
        io.keep();
    }
}
