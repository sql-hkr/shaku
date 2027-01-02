//! More dimensions and marks.
use super::annotate::{add_dim, near_curve, own_text, side};
use super::draw::positive;
use crate::io::*;
use crate::m;
use shaku_core::*;
use shaku_symbols as sym;
use std::f64::consts::{PI, TAU};

fn is_linear(e: &Entity) -> bool {
    matches!(&e.kind, Kind::Dimension(d) if matches!(d.kind, DimKind::Linear { .. }))
}

/// Distance between dimension lines that lie side by side: the height of the text three times.
fn pitch(st: &DimStyle) -> f64 {
    st.text_height * 3.0 * st.scale
}

/// Those that others can go on from.
fn goes_on(e: &Entity) -> bool {
    matches!(&e.kind, Kind::Dimension(d) if matches!(d.kind, DimKind::Linear { .. } | DimKind::Angular { .. } | DimKind::Ordinate { .. }))
}

/// How much nearer `p` is to the extension line at `b` than to the one at `a`.
fn towards_b(k: &DimKind, p: Vec2) -> f64 {
    match *k {
        DimKind::Linear { a, b, angle, .. } => {
            let off = |q: Vec2| (p - q).dot(Vec2::polar(angle, 1.0)).abs();
            (off(a) - off(b)) / (1e-12 + a.dist(b))
        }
        DimKind::Angular { v, a, b, .. } => (p - v).unit().dot((b - v).unit() - (a - v).unit()),
        _ => 0.0,
    }
}

/// The next one from the extension line at `a`, or else at `b`, to `p`, and whether it runs clockwise, which puts `p` at its `a`.
fn next_dim(k: &DimKind, from_a: bool, p: Vec2, step: f64) -> Option<(DimKind, bool)> {
    match *k {
        DimKind::Linear { a, b, at, angle } => {
            let (u, from) = (Vec2::polar(angle, 1.0), if from_a { a } else { b });
            // Away from what is measured.
            let side = if (at - from).dot(u.perp()) < 0.0 { -1.0 } else { 1.0 };
            ((p - from).dot(u).abs() > 1e-12).then_some((DimKind::Linear { a: from, b: p, at: at + u.perp() * step * side, angle }, false))
        }
        DimKind::Angular { v, a, b, at } => {
            let from = if from_a { a } else { b };
            let start = (from - v).angle();
            let turn = geom::norm_angle((p - v).angle() - start);
            if p.near(v, 1e-9) || turn.min(TAU - turn) < 1e-9 {
                return None;
            }
            // The smaller of the two angles. Files know by `at` which one is meant, so that lies inside.
            let back = turn > PI + 1e-9;
            let at = v + Vec2::polar(start + if back { turn - TAU } else { turn } / 2.0, v.dist(at) + step);
            Some((if back { DimKind::Angular { v, a: p, b: from, at } } else { DimKind::Angular { v, a: from, b: p, at } }, back))
        }
        DimKind::Ordinate { base, on, at, y } => {
            let (d, at) = if y { (p.y - on.y, vec2(at.x, p.y)) } else { (p.x - on.x, vec2(p.x, at.y)) };
            (d.abs() > 1e-12).then_some((DimKind::Ordinate { base, on: p, at, y }, false))
        }
        _ => None,
    }
}

pub fn dim_continue(io: &mut Io) -> Res {
    go_on(io, true)
}
pub fn dim_baseline(io: &mut Io) -> Res {
    go_on(io, false)
}

/// More dimensions like the last one: in a row, or all from the same extension line.
fn go_on(io: &mut Io, row: bool) -> Res {
    let last = io.env.last_dim.filter(|(i, _)| io.doc.get(*i).is_some_and(|e| goes_on(e) && io.doc.is_visible(*i, e)));
    // The dimension, and whether it goes on from its `a`.
    let mut from = last.map(|(i, back)| (i, back == row));
    let mut first = from.is_some();
    loop {
        let (id, from_a) = match from {
            Some(f) => f,
            None => {
                let ask = io.ask(Want::Pick, if row { m!("Select continued dimension") } else { m!("Select base dimension") });
                let Input::Pick(i, p) = ask.filter(goes_on).locked().still().enter().undo().get()? else { return Ok(()) };
                let Some(Kind::Dimension(d)) = io.doc.get(i).map(|e| &e.kind) else { return Ok(()) };
                let near = towards_b(&d.kind, p);
                // In the middle it goes on as if it had not been picked.
                (i, if near.abs() < 1e-9 { !row } else { near < 0.0 })
            }
        };
        let Some(e) = io.doc.get(id).cloned() else { return Ok(()) };
        let Kind::Dimension(d) = &e.kind else { return Ok(()) };
        let (msg, base) = match d.kind {
            DimKind::Linear { a, b, .. } | DimKind::Angular { a, b, .. } => (m!("Specify second extension line origin"), if from_a { a } else { b }),
            DimKind::Ordinate { on, .. } => (m!("Specify feature location"), on),
            _ => return Ok(()),
        };
        let ask = io.ask(Want::Point, msg).key("S", "Select").base(base).rubber(Rubber::None).enter().undo();
        from = match if first { ask.default("S".into()) } else { ask }.get()? {
            Input::Point(p) => match next_dim(&d.kind, from_a, p, if row { 0.0 } else { pitch(&d.style) }) {
                Some((kind, back)) => {
                    let props = Props { layer: e.props.layer, ..io.doc.current_props() };
                    let new = io.doc.insert(Entity { props, kind: Kind::Dimension(Box::new(Dimension::new(kind, d.style.clone()))) });
                    io.env.last_dim = Some((new, back));
                    io.keep();
                    Some((new, back == row))
                }
                None => Some((id, from_a)),
            },
            Input::Enter if !first => return Ok(()),
            _ => None,
        };
        first = false;
    }
}

pub fn dim_ordinate(io: &mut Io) -> Res {
    let on = loop {
        match io.ask(Want::Point, m!("Specify feature location")).key("O", "Origin").get()? {
            Input::Point(p) => break p,
            _ => io.env.datum = io.point(m!("Specify origin of ordinates"))?,
        }
    };
    let (mut axis, mut text) = (None, None);
    let at = loop {
        match io.ask(Want::Point, m!("Specify leader endpoint")).key("X", "Xdatum").key("Y", "Ydatum").key("T", "Text").base(on).get()? {
            Input::Point(p) => break p,
            Input::Key("T") => text = own_text(io)?,
            k => axis = Some(k == Input::Key("Y")),
        }
    };
    let d = at - on;
    let kind = DimKind::Ordinate { base: io.env.datum, on, at, y: axis.unwrap_or(d.x.abs() > d.y.abs()) };
    let style = io.doc.settings().dim_style();
    add_dim(io, Dimension { text, ..Dimension::new(kind, style) });
    Ok(())
}

pub fn dim_arc(io: &mut Io) -> Res {
    let bent = |e: &Entity| matches!(&e.kind, Kind::Arc { .. } | Kind::Polyline(_));
    let (i, p) = io.ask(Want::Pick, m!("Select arc or polyline arc segment")).filter(bent).locked().still().pick()?;
    let Some(Curve::Arc { c, r, start, sweep }) = near_curve(io, i, p) else { return Err(Stop::Fail(m!("Select arc or circle"))) };
    let mut text = None;
    let at = loop {
        match io.ask(Want::Point, m!("Specify arc length dimension location")).key("T", "Text").rubber(Rubber::None).get()? {
            Input::Point(p) => break p,
            _ => text = own_text(io)?,
        }
    };
    let (s, e) = if sweep < 0.0 { (start + sweep, start) } else { (start, start + sweep) };
    let kind = DimKind::ArcLength { c, a: c + Vec2::polar(s, r), b: c + Vec2::polar(e, r), at };
    let style = io.doc.settings().dim_style();
    add_dim(io, Dimension { text, ..Dimension::new(kind, style) });
    Ok(())
}

/// Dimensions for everything selected, in one row or one above the other.
pub fn quick_dim(io: &mut Io) -> Res {
    let ids = io.select(m!("Select geometry to dimension"))?;
    let mut how = "C";
    let at = loop {
        let ask = io.ask(Want::Point, m!("Specify dimension line position"));
        let ask = ask.key("C", "Continuous").key("B", "Baseline").key("O", "Ordinate").key("R", "Radius").key("D", "Diameter");
        match ask.rubber(Rubber::None).get()? {
            Input::Point(p) => break p,
            Input::Key(k) => how = k,
            _ => {}
        }
    };
    let curves: Vec<Curve> = ids.iter().filter_map(|i| io.doc.get(*i)).filter(|e| !matches!(e.kind, Kind::Ray { .. })).flat_map(|e| io.doc.curves_of(e)).collect();
    let style = io.doc.settings().dim_style();
    if matches!(how, "R" | "D") {
        for c in &curves {
            let Curve::Arc { c, r, start, sweep } = c else { continue };
            let u = Vec2::polar(if sweep.abs() > TAU - 1e-9 { PI / 4.0 } else { start + sweep / 2.0 }, 1.0);
            let (c, on, at) = (*c, *c + u * *r, *c + u * (*r + pitch(&style)));
            add_dim(io, Dimension::new(if how == "D" { DimKind::Diameter { c, on, at } } else { DimKind::Radius { c, on, at } }, style.clone()));
        }
        return Ok(());
    }
    let mut p: Vec<Vec2> = vec![];
    for c in &curves {
        match c {
            Curve::Arc { c, sweep, .. } | Curve::Ellipse { c, sweep, .. } if sweep.abs() > TAU - 1e-9 => p.push(*c),
            c => p.extend([c.start(), c.end()]),
        }
    }
    let b = BBox::of(p.iter().copied());
    if p.len() < 2 {
        return Err(Stop::Fail(m!("At least two points are needed")));
    }
    let angle = side(b, at);
    let u = Vec2::polar(angle, 1.0);
    let across = |q: Vec2| (q - at).dot(u.perp()).abs();
    // One foot for each place along the row, the one nearest to it.
    p.sort_by(|a, b| a.dot(u).total_cmp(&b.dot(u)).then(across(*a).total_cmp(&across(*b))));
    let mut feet: Vec<Vec2> = vec![];
    for q in p {
        match feet.last_mut() {
            Some(f) if (q - *f).dot(u).abs() < 1e-6 => if across(q) < across(*f) { *f = q },
            _ => feet.push(q),
        }
    }
    let step = u.perp() * pitch(&style) * if (at - b.center()).dot(u.perp()) < 0.0 { -1.0 } else { 1.0 };
    for i in 1..feet.len() {
        let (a, at) = if how == "B" { (feet[0], at + step * (i as f64 - 1.0)) } else { (feet[i - 1], at) };
        if how != "O" {
            add_dim(io, Dimension::new(DimKind::Linear { a, b: feet[i], at, angle }, style.clone()));
        }
    }
    if how == "O" {
        for on in feet {
            let y = angle != 0.0;
            let end = if y { vec2(at.x, on.y) } else { vec2(on.x, at.y) };
            add_dim(io, Dimension::new(DimKind::Ordinate { base: io.env.datum, on, at: end, y }, style.clone()));
        }
    }
    Ok(())
}

pub fn dim_space(io: &mut Io) -> Res {
    let (i, _) = io.ask(Want::Pick, m!("Select base dimension")).filter(is_linear).locked().still().pick()?;
    let ids = io.select(m!("Select dimensions to space"))?;
    let line = |io: &Io, i: Id| match &io.doc.get(i)?.kind {
        Kind::Dimension(d) => match d.kind {
            DimKind::Linear { a, b, at, angle } => Some((a, b, at, angle, (**d).clone())),
            _ => None,
        },
        _ => None,
    };
    let Some((a, b, base, angle, d)) = line(io, i) else { return Ok(()) };
    // Zero puts them in one line.
    let step = match io.ask(Want::Num, m!("Enter value")).key("A", "Auto").default("A".into()).measure()? {
        Input::Num(v) if v >= 0.0 => v,
        _ => pitch(&d.style),
    };
    let n = Vec2::polar(angle, 1.0).perp();
    let away = (base - a.mid(b)).dot(n).signum();
    let mut rows: Vec<(f64, Id)> = vec![];
    for j in ids.into_iter().filter(|j| *j != i) {
        if let Some((.., at, t, _)) = line(io, j)
            && (t - angle).sin().abs() < 1e-9
        {
            rows.push(((at - base).dot(n), j));
        }
    }
    rows.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    let mut count = [0.0, 0.0];
    for (off, j) in rows {
        let sign = if off == 0.0 { away } else { off.signum() };
        let k = &mut count[(sign > 0.0) as usize];
        *k += 1.0;
        let to = sign * step * *k;
        if let Some((a, b, at, t, d)) = line(io, j) {
            let kind = DimKind::Linear { a, b, at: at + n * (to - (at - base).dot(n)), angle: t };
            io.doc.set_kind(j, Kind::Dimension(Box::new(Dimension { kind, ..d })));
        }
    }
    Ok(())
}

pub fn dim_edit(io: &mut Io) -> Res {
    let a = io.ask(Want::Key, m!("Enter type of dimension editing")).key("H", "Home").key("N", "New").default("H".into()).get()?;
    if a == Input::Key("N") {
        let new = own_text(io)?;
        return each_dim(io, |d| d.text = new.clone());
    }
    // Home moves texts back to their places, and Shaku never moves them away.
    let ids = io.select(m!("Select objects"))?;
    let n = ids.iter().filter(|i| io.doc.get(**i).is_some_and(|e| matches!(e.kind, Kind::Dimension(_)))).count();
    io.say(m!("The texts of {} dimensions are in their places already. N \"<>\" takes back a typed text.", n));
    Ok(())
}

/// Dimensions made before the style was changed take it on.
pub fn dim_update(io: &mut Io) -> Res {
    let st = io.doc.settings().dim_style();
    each_dim(io, |d| d.style = st.clone())
}

fn each_dim(io: &mut Io, f: impl Fn(&mut Dimension)) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let mut n = 0;
    for i in ids {
        if let Some(Kind::Dimension(d)) = io.doc.get(i).map(|e| e.kind.clone()) {
            let mut d = d;
            f(&mut d);
            io.doc.set_kind(i, Kind::Dimension(d));
            n += 1;
        }
    }
    if n == 0 {
        return Err(Stop::Fail(m!("No dimension was selected")));
    }
    io.say(m!("Changed {}", n));
    Ok(())
}

pub fn dim_move(io: &mut Io) -> Res {
    let (i, _) = io.ask(Want::Pick, m!("Select dimension")).filter(|e| matches!(e.kind, Kind::Dimension(_))).still().pick()?;
    let to = io.ask(Want::Point, m!("Specify new location for dimension")).rubber(Rubber::None).point()?;
    let Some(Kind::Dimension(mut d)) = io.doc.get(i).map(|e| e.kind.clone()) else { return Ok(()) };
    // The place is the last handle of every kind.
    d.move_grip(d.grips().len() - 1, to);
    io.doc.set_kind(i, Kind::Dimension(d));
    Ok(())
}

/// In the thin chain line of centres.
fn center_line(io: &mut Io, a: Vec2, b: Vec2) {
    let props = Props { linetype: LinetypeRef::Named("CENTER2".into()), color: Color::ByLayer, ..io.doc.current_props() };
    io.doc.insert(Entity { props, kind: Kind::Line { a, b } });
}

pub fn center_mark(io: &mut Io) -> Res {
    let round = |e: &Entity| matches!(e.kind, Kind::Circle { .. } | Kind::Arc { .. } | Kind::Ellipse { .. } | Kind::Polyline(_));
    loop {
        let Input::Pick(i, p) = io.ask(Want::Pick, m!("Select circle or arc to add centermark")).filter(round).locked().enter().undo().get()? else { return Ok(()) };
        let over = 3.5 * io.doc.settings().scale;
        let (c, u, v) = match near_curve(io, i, p) {
            Some(Curve::Arc { c, r, .. }) => (c, vec2(r + over, 0.0), vec2(0.0, r + over)),
            Some(Curve::Ellipse { c, u, v, .. }) => (c, u + u.unit() * over, v + v.unit() * over),
            _ => return Err(Stop::Fail(m!("Select arc or circle"))),
        };
        center_line(io, c - u, c + u);
        center_line(io, c - v, c + v);
        io.keep();
    }
}

pub fn center_line_between(io: &mut Io) -> Res {
    let straight = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Polyline(_));
    let mut side = |msg| -> Res<(Vec2, Vec2)> {
        let (i, p) = io.ask(Want::Pick, msg).filter(straight).locked().still().pick()?;
        match near_curve(io, i, p) {
            Some(Curve::Line { a, b }) => Ok((a, b)),
            _ => Err(Stop::Fail(m!("Select a straight segment"))),
        }
    };
    let (a, b) = side(m!("Select first line"))?;
    let (mut c, mut d) = side(m!("Select second line"))?;
    if (b - a).dot(d - c) < 0.0 {
        (c, d) = (d, c);
    }
    let (p, q) = (a.mid(c), b.mid(d));
    if p.near(q, 1e-9) {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    let over = (q - p).unit() * (3.5 * io.doc.settings().scale);
    center_line(io, p - over, q + over);
    Ok(())
}

/// Name, symbol of the library, and whether it refers to a datum.
const CHARACTERISTICS: &[(&str, &str)] = &[
    ("STRAIGHT", "ME_STRAIGHT"),
    ("FLAT", "ME_FLAT"),
    ("ROUND", "ME_ROUND"),
    ("CYL", "ME_CYL"),
    ("PROFL", "ME_PROFL"),
    ("PROFS", "ME_PROFS"),
    ("PAR", "ME_PAR"),
    ("PERP", "ME_PERP"),
    ("ANG", "ME_ANG"),
    ("POS", "ME_POS"),
    ("CONC", "ME_CONC"),
    ("SYM", "ME_SYM"),
    ("RUN", "ME_RUN"),
    ("RUNT", "ME_RUNT"),
];

pub fn tolerance(io: &mut Io) -> Res {
    let names: Vec<&str> = CHARACTERISTICS.iter().map(|c| c.0).collect();
    let k = io.text(m!("Characteristic ({})", names.join(", ")), "POS")?;
    let Some(s) = CHARACTERISTICS.iter().find(|c| c.0.eq_ignore_ascii_case(k.trim())).and_then(|c| sym::circuit::symbol(c.1)) else {
        return Err(Stop::Fail(m!("Unknown type: {}", k)));
    };
    let value = io.text(m!("Tolerance value"), "0.1")?;
    let datum = if s.body.contains("L 20 -3 20 3") { io.text(m!("Datum"), "A")? } else { String::new() };
    let p = io.point(m!("Enter tolerance location"))?;
    let scale = positive(io.env.symbol_scale)? * s.size(io.doc.settings().scale);
    sym::schematic::place(io.doc, s, p, 0.0, scale, &datum, &value);
    Ok(())
}

