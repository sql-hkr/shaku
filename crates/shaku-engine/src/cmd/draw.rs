use crate::io::*;
use crate::{Msg, input, m};
use shaku_core::*;
use std::f64::consts::{PI, TAU};

pub fn line(io: &mut Io) -> Res {
    let last = io.last_point();
    let first = match io.ask(Want::Point, m!("Specify first point")).enter().get()? {
        Input::Point(p) => p,
        _ => last.unwrap_or_default(),
    };
    let mut p = vec![first];
    loop {
        let from = p[p.len() - 1];
        let a = io.ask(Want::Point, m!("Specify next point")).key_if(p.len() > 2, "C", "Close").base(from).enter().undo().get()?;
        let to = match a {
            Input::Point(q) => q,
            Input::Key(_) => p[0],
            _ => return Ok(()),
        };
        if !to.near(from, 0.0) {
            io.doc.add(Kind::Line { a: from, b: to });
            io.keep();
        }
        p.push(to);
        if matches!(a, Input::Key(_)) {
            return Ok(());
        }
    }
}

pub fn pline(io: &mut Io) -> Res {
    let mut l = Polyline { verts: vec![io.point(m!("Specify first point"))?.into()], closed: false, width: 0.0 };
    let mut arc = false;
    let id = io.doc.add(Kind::Polyline(l.clone()));
    loop {
        let n = l.verts.len();
        let last = l.verts[n - 1].p;
        let ask = io.ask(Want::Point, if arc { m!("Specify endpoint of arc") } else { m!("Specify next point") });
        let a = ask
            .key_if(!arc, "A", "Arc")
            .key_if(arc, "L", "Line")
            .key("W", "Width")
            .key_if(n > 2, "C", "Close")
            .base(last)
            .enter()
            .undo()
            .get()?;
        match a {
            Input::Point(p) => {
                if p.near(last, 0.0) {
                    continue;
                }
                if arc {
                    l.verts[n - 1].bulge = tangent_bulge(&l, p);
                }
                l.verts.push(p.into());
            }
            Input::Key("C") => {
                if arc {
                    l.verts[n - 1].bulge = tangent_bulge(&l, l.verts[0].p);
                }
                l.closed = true;
            }
            Input::Key("W") => l.width = io.num(m!("Specify width"), l.width)?.max(0.0),
            Input::Key(k) => arc = k == "A",
            _ => {
                if n < 2 {
                    io.doc.remove(id);
                }
                return Ok(());
            }
        }
        io.doc.set_kind(id, Kind::Polyline(l.clone()));
        if l.verts.len() > 1 {
            io.keep();
        }
        if l.closed {
            return Ok(());
        }
    }
}

/// Bulge of the arc to `p` that continues the last segment smoothly.
fn tangent_bulge(l: &Polyline, p: Vec2) -> f64 {
    let n = l.verts.len();
    let last = l.verts[n - 1].p;
    let dir = if n > 1 { entity::seg_curve(l.verts[n - 2], last).deriv(1.0).angle() } else { 0.0 };
    let half = geom::signed_angle((p - last).angle() - dir);
    (half / 2.0).tan().clamp(-1e3, 1e3)
}

pub fn circle(io: &mut Io) -> Res {
    let a = io.ask(Want::Point, m!("Specify center point")).key("2P", "2 points").key("3P", "3 points").key("T", "Tan, tan, radius").key("TTT", "Tan, tan, tan").get()?;
    let k = match a {
        Input::Point(c) => match io.ask(Want::Num, m!("Specify radius")).key("D", "Diameter").base(c).measure()? {
            Input::Num(r) => Kind::Circle { c, r },
            _ => Kind::Circle { c, r: io.ask(Want::Num, m!("Specify diameter")).base(c).num(0.0)? / 2.0 },
        },
        Input::Key("2P") => {
            let a = io.point(m!("Specify first point"))?;
            let b = io.point_from(m!("Specify second point"), a)?;
            Kind::Circle { c: a.mid(b), r: a.dist(b) / 2.0 }
        }
        Input::Key("3P") => {
            let a = io.point(m!("Specify first point"))?;
            let b = io.point_from(m!("Specify second point"), a)?;
            let c = io.point_from(m!("Specify third point"), b)?;
            let (c, r) = geom::circle_3p(a, b, c).ok_or_else(|| Stop::Fail(m!("The points lie on a line")))?;
            Kind::Circle { c, r }
        }
        Input::Key("TTT") => {
            let round = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. } | Kind::Polyline(_));
            let mut pick = |msg| -> Res<(Curve, Vec2)> {
                let (i, p) = io.ask(Want::Pick, msg).filter(round).locked().still().pick()?;
                super::annotate::near_curve(io, i, p).map(|c| (c, p)).ok_or(Stop::Fail(m!("No such circle")))
            };
            let a = pick(m!("Select object for first tangent of circle"))?;
            let b = pick(m!("Select object for second tangent of circle"))?;
            let c = pick(m!("Select object for third tangent of circle"))?;
            let (c, r) = tangent_to_three(&[a, b, c]).ok_or_else(|| Stop::Fail(m!("No such circle")))?;
            Kind::Circle { c, r }
        }
        _ => {
            let round = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Arc { .. } | Kind::Circle { .. });
            let (i, p) = io.ask(Want::Pick, m!("Select object for first tangent of circle")).filter(round).locked().pick()?;
            let (j, q) = io.ask(Want::Pick, m!("Select object for second tangent of circle")).filter(round).locked().pick()?;
            let r = io.ask(Want::Num, m!("Specify radius")).num(0.0)?;
            let c = [i, j].map(|i| io.doc.get(i).map(|e| e.kind.curves().remove(0)));
            let [Some(a), Some(b)] = c else { return Ok(()) };
            let c = tangent_center(&a, &b, r, p.mid(q)).ok_or_else(|| Stop::Fail(m!("No such circle")))?;
            Kind::Circle { c, r }
        }
    };
    valid(io, k)
}

fn tangent_center(a: &Curve, b: &Curve, r: f64, near: Vec2) -> Option<Vec2> {
    let shifted = |c: &Curve| -> Vec<Curve> {
        match c {
            Curve::Line { a, b } => {
                let n = (*b - *a).unit().perp() * r;
                [n, -n].map(|n| Curve::Line { a: *a + n, b: *b + n }).to_vec()
            }
            Curve::Arc { c, r: q, .. } => {
                [q + r, (q - r).abs()].into_iter().filter(|r| *r > 0.0).map(|r| Curve::Arc { c: *c, r, start: 0.0, sweep: TAU }).collect()
            }
            _ => vec![],
        }
    };
    let (sa, sb) = (shifted(a), shifted(b));
    let reach = (a.bbox().union(&b.bbox()).size().len() + r) * 10.0;
    sa.iter()
        .flat_map(|x| sb.iter().flat_map(move |y| x.meet(y, reach)))
        .min_by(|p, q| p.dist(near).total_cmp(&q.dist(near)))
}

/// The circle that touches three lines or circles next to where they were picked: Newton's
/// method on the distances, started from the circle through the picked points.
fn tangent_to_three(on: &[(Curve, Vec2); 3]) -> Option<(Vec2, f64)> {
    // Distance of a point from the line or the round, and its direction.
    let gap = |c: &Curve, p: Vec2| match c {
        Curve::Line { a, b } => {
            let n = (*b - *a).unit().perp();
            let d = (p - *a).dot(n);
            Some((d.abs(), n * d.signum()))
        }
        Curve::Arc { c, r, .. } => {
            let (d, u) = (p.dist(*c), (p - *c).unit());
            Some(((d - r).abs(), u * (d - r).signum()))
        }
        _ => None,
    };
    let start = geom::circle_3p(on[0].1, on[1].1, on[2].1).map(|x| x.0);
    let mid = (on[0].1 + on[1].1 + on[2].1) / 3.0;
    let size = on.iter().map(|x| x.1.dist(mid)).fold(0.0, f64::max).max(1e-9);
    let mut found: Vec<(f64, Vec2, f64)> = vec![];
    for from in [Some(mid), start].into_iter().flatten() {
        let (mut c, mut r) = (from, gap(&on[0].0, from)?.0);
        for _ in 0..60 {
            // gap(c) − r = 0 for all three: solve for the step (x, y, r).
            let e: Vec<(f64, Vec2)> = on.iter().map(|o| gap(&o.0, c)).collect::<Option<_>>()?;
            let (u, v) = (e[1].1 - e[0].1, e[2].1 - e[0].1);
            let (p, q) = (e[0].0 - e[1].0, e[0].0 - e[2].0);
            let det = u.cross(v);
            if det.abs() < 1e-12 {
                break;
            }
            let step = vec2(p * v.y - q * u.y, u.x * q - v.x * p) / det;
            c += step * (size * 2.0 / step.len().max(size * 2.0));
            r = gap(&on[0].0, c)?.0;
        }
        let miss = on.iter().map(|o| gap(&o.0, c).map_or(f64::MAX, |g| (g.0 - r).abs())).fold(0.0, f64::max);
        if miss < 1e-7 * size && r > 1e-9 * size && r < size * 1e4 {
            // Of several circles the one that touches near the picked places.
            found.push((on.iter().map(|o| (o.1.dist(c) - r).abs()).sum(), c, r));
        }
    }
    found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| (x.1, x.2))
}

/// Add the shape unless it is degenerate.
fn valid(io: &mut Io, k: Kind) -> Res {
    if !k.is_valid() {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    io.doc.add(k);
    Ok(())
}

pub fn arc(io: &mut Io) -> Res {
    let fail = || Stop::Fail(m!("No such arc"));
    let a = io.ask(Want::Point, m!("Specify start point (Enter: go on from the last object)")).key("C", "Center").enter().get()?;
    if a == Input::Enter {
        let last = io.doc.last_id().and_then(|i| io.doc.get(i)).filter(|e| super::modify::cuttable(e) && !e.kind.is_closed());
        let Some(c) = last.and_then(|e| e.kind.curves().pop()) else { return Err(Stop::Fail(m!("Nothing to go on from"))) };
        let (a, dir) = (c.end(), c.deriv(1.0).angle());
        let b = io.point_from(m!("Specify end point"), a)?;
        let k = bent(a, b, geom::signed_angle((b - a).angle() - dir) * 2.0).ok_or_else(fail)?;
        return valid(io, k.into());
    }
    let Input::Point(a) = a else {
        let c = io.point(m!("Specify center point"))?;
        let s = io.point_from(m!("Specify start point"), c)?;
        return arc_around(io, c, s);
    };
    let k = match io.ask(Want::Point, m!("Specify second point of arc")).key("C", "Center").key("E", "End").base(a).get()? {
        Input::Point(b) => {
            let c = io.point_from(m!("Specify end point"), b)?;
            entity::arc_3p(a, b, c).ok_or_else(fail)?
        }
        Input::Key("C") => {
            let c = io.point_from(m!("Specify center point"), a)?;
            return arc_around(io, c, a);
        }
        _ => {
            let b = io.point_from(m!("Specify end point (counter-clockwise)"), a)?;
            let chord = (b - a).angle();
            match io.ask(Want::Point, m!("Specify center point")).key("A", "Angle").key("D", "Direction").key("R", "Radius").base(b).get()? {
                Input::Point(c) => ccw(c, a, geom::norm_angle((b - c).angle() - (a - c).angle())),
                Input::Key("A") => {
                    let turn = io.ask(Want::Angle, m!("Specify included angle")).base(a).angle(0.0)?;
                    bent(a, b, turn).ok_or_else(fail)?
                }
                Input::Key("D") => {
                    let dir = io.ask(Want::Angle, m!("Specify tangent direction for the start point of arc")).base(a).angle(0.0)?;
                    bent(a, b, geom::signed_angle(chord - dir) * 2.0).ok_or_else(fail)?
                }
                _ => {
                    let r = io.ask(Want::Num, m!("Specify radius (negative for the longer arc)")).base(b).num(0.0)?;
                    let half = a.dist(b) / 2.0;
                    if half <= 0.0 || r.abs() < half {
                        return Err(fail());
                    }
                    let h = (r * r - half * half).sqrt() * r.signum();
                    let c = a.mid(b) + (b - a).unit().perp() * h;
                    ccw(c, a, geom::norm_angle((b - c).angle() - (a - c).angle()))
                }
            }
        }
    };
    valid(io, k.into())
}

/// The arc from `s` around `c`; a negative sweep goes clockwise.
fn ccw(c: Vec2, s: Vec2, sweep: f64) -> Curve {
    Curve::Arc { c, r: s.dist(c), start: (s - c).angle(), sweep }
}

/// The arc from `a` to `b` that turns by an angle.
fn bent(a: Vec2, b: Vec2, turn: f64) -> Option<Curve> {
    if turn.abs() < 1e-9 || turn.abs() >= TAU - 1e-9 || a.near(b, 0.0) {
        return None;
    }
    let c = a.mid(b) + (b - a).perp() * (0.5 / (turn / 2.0).tan());
    Some(ccw(c, a, turn))
}

fn arc_around(io: &mut Io, c: Vec2, s: Vec2) -> Res {
    let sweep = match io.ask(Want::Point, m!("Specify end point (counter-clockwise)")).key("A", "Angle").key("L", "Length of chord").base(c).get()? {
        Input::Point(e) => geom::norm_angle((e - c).angle() - (s - c).angle()),
        Input::Key("A") => io.ask(Want::Angle, m!("Specify included angle")).base(c).angle(0.0)?.clamp(-TAU, TAU),
        _ => {
            let l = io.ask(Want::Num, m!("Specify length of chord (negative for the longer arc)")).base(s).num(0.0)?;
            let half = l.abs() / 2.0 / s.dist(c);
            if half.is_nan() || half > 1.0 {
                return Err(Stop::Fail(m!("No such arc")));
            }
            let short = half.asin() * 2.0;
            if l < 0.0 { TAU - short } else { short }
        }
    };
    valid(io, ccw(c, s, sweep).into())
}

pub fn rectangle(io: &mut Io) -> Res {
    let (mut round, mut cut, mut width) = (0.0, (0.0, 0.0), 0.0);
    let a = loop {
        match io.ask(Want::Point, m!("Specify first corner")).key("C", "Chamfer").key("F", "Fillet").key("W", "Width").get()? {
            Input::Point(a) => break a,
            Input::Key("F") => round = io.num(m!("Specify fillet radius"), io.env.fillet)?.max(0.0),
            Input::Key("C") => {
                let d = io.num(m!("Specify first chamfer distance"), io.env.chamfer.0)?.max(0.0);
                cut = (d, io.num(m!("Specify second chamfer distance"), d)?.max(0.0));
            }
            _ => width = io.num(m!("Specify line width"), 0.0)?.max(0.0),
        }
    };
    let mut turn = 0.0;
    let b = loop {
        match io.ask(Want::Point, m!("Specify opposite corner")).key("D", "Dimensions").key("R", "Rotation").base(a).rubber(Rubber::None).get()? {
            Input::Point(b) => break b,
            Input::Key("D") => {
                let x = io.ask(Want::Num, m!("Specify length for rectangles")).num(0.0)?;
                break a + vec2(x, io.ask(Want::Num, m!("Specify width for rectangles")).num(0.0)?).rotate(turn);
            }
            _ => turn = io.angle(m!("Specify rotation angle"), 0.0, Some(a))?,
        }
    };
    let d = (b - a).rotate(-turn);
    if d.x.abs() < 1e-9 || d.y.abs() < 1e-9 {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    let corners = BBox::new(Vec2::ZERO, d).corners().map(|p| a + p.rotate(turn));
    let (d1, d2) = if round > 0.0 { (round, round) } else { cut };
    // Corners that do not fit are left out, as in AutoCAD.
    if d1 + d2 <= 0.0 || d1 + d2 > d.x.abs().min(d.y.abs()) + 1e-9 {
        return valid(io, Kind::Polyline(Polyline { width, ..Polyline::new(corners, true) }));
    }
    let bulge = if round > 0.0 { (PI / 8.0).tan() } else { 0.0 };
    let mut verts = vec![];
    for i in 0..4 {
        let (p, q, r) = (corners[(i + 3) % 4], corners[i], corners[(i + 1) % 4]);
        verts.push(PVertex { p: q + (p - q).unit() * d1, bulge });
        verts.push((q + (r - q).unit() * d2).into());
    }
    // Two arcs may meet in the middle of a side.
    verts.dedup_by(|b, a| if a.p.near(b.p, 1e-9) { a.bulge = b.bulge; true } else { false });
    if verts[0].p.near(verts[verts.len() - 1].p, 1e-9) {
        verts.pop();
    }
    valid(io, Kind::Polyline(Polyline { verts, closed: true, width }))
}

pub fn polygon(io: &mut Io) -> Res {
    let n = io.num(m!("Enter number of sides"), io.env.sides as f64)?.round();
    if !(3.0..=1024.0).contains(&n) {
        return Err(Stop::Fail(m!("Between 3 and 1024 sides")));
    }
    io.env.sides = n as u32;
    let Input::Point(c) = io.ask(Want::Point, m!("Specify center point")).key("E", "Edge").get()? else {
        let a = io.point(m!("Specify first endpoint of edge"))?;
        let b = io.point_from(m!("Specify second endpoint of edge"), a)?;
        let mut p = vec![a, b];
        for i in 1..n as usize - 1 {
            p.push(p[i] + (b - a).rotate(TAU * i as f64 / n));
        }
        return valid(io, Kind::Polyline(Polyline::new(p, true)));
    };
    let a = io.ask(Want::Key, m!("Polygon relative to circle")).key("I", "Inscribed").key("C", "Circumscribed").default("I".into()).get()?;
    let outside = a == Input::Key("C");
    let ask = io.ask(Want::Num, m!("Specify radius")).base(c);
    // Pointing also turns the polygon; a typed radius leaves a side at the bottom.
    let (mut r, mut turn) = match ask.get()? {
        Input::Point(p) => (p.dist(c), (p - c).angle() + if outside { PI / n } else { 0.0 }),
        Input::Num(r) => (r, -PI / 2.0 + PI / n),
        _ => return Ok(()),
    };
    if outside {
        r /= (PI / n).cos();
    }
    if r <= 0.0 {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    turn = geom::norm_angle(turn);
    valid(io, Kind::Polyline(Polyline::new((0..n as usize).map(|i| c + Vec2::polar(turn + TAU * i as f64 / n, r)), true)))
}

pub fn ellipse(io: &mut Io) -> Res {
    let mut arc = false;
    let first = loop {
        match io.ask(Want::Point, m!("Specify axis endpoint")).key_if(!arc, "A", "Arc").key("C", "Center").get()? {
            Input::Key("A") => arc = true,
            i => break i,
        }
    };
    let (c, major) = match first {
        Input::Point(a) => {
            let b = io.point_from(m!("Specify other endpoint of axis"), a)?;
            (a.mid(b), (b - a) * 0.5)
        }
        _ => {
            let c = io.point(m!("Specify center point"))?;
            (c, io.point_from(m!("Specify axis endpoint"), c)? - c)
        }
    };
    let r = io.ask(Want::Num, m!("Specify distance to other axis")).base(c).num(0.0)?;
    if major.len() <= 0.0 || r <= 0.0 {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    let v = major.unit().perp() * r;
    let (mut start, mut sweep) = (0.0, TAU);
    if arc {
        // Angles are seen from the middle; the curve counts along its circle.
        let on = |a: f64| (a.sin() * major.len()).atan2(a.cos() * r);
        let s = io.ask(Want::Angle, m!("Specify start angle")).base(c).get()?;
        let turn = |i: Input| match i {
            Input::Point(p) => (p - c).angle() - major.angle(),
            Input::Num(d) => d.to_radians(),
            _ => 0.0,
        };
        start = on(turn(s));
        sweep = geom::norm_angle(on(turn(io.ask(Want::Angle, m!("Specify end angle")).base(c).get()?)) - start);
        if sweep < 1e-9 {
            sweep = TAU;
        }
    }
    valid(io, Curve::Ellipse { c, u: major, v, start, sweep }.into())
}

pub fn spline(io: &mut Io) -> Res {
    let mut free = false;
    let mut p = vec![loop {
        match io.ask(Want::Point, m!("Specify first point")).key("CV", "Control vertices").get()? {
            Input::Point(p) => break p,
            _ => free = true,
        }
    }];
    let mut id = None;
    loop {
        let a = io.ask(Want::Point, m!("Specify next point")).key_if(p.len() > 2 && !free, "C", "Close").base(p[p.len() - 1]).rubber(Rubber::None).enter().undo().get()?;
        let closed = matches!(a, Input::Key(_));
        match a {
            Input::Point(q) if q.near(p[p.len() - 1], 0.0) => continue,
            Input::Point(q) => p.push(q),
            Input::Key(_) => {}
            _ => return Ok(()),
        }
        let made = if free { Spline::controlled(&p, false) } else { Spline::through(&p, closed) };
        if let Some(s) = made {
            match id {
                Some(i) => io.doc.set_kind(i, Kind::Spline(s)),
                None => id = Some(io.doc.add(Kind::Spline(s))),
            }
            io.keep();
        }
        if closed {
            return Ok(());
        }
    }
}

pub fn mline(io: &mut Io) -> Res {
    let a = io.ask(Want::Point, m!("Specify first point (width {})", input::fmt(io.env.wall))).key("S", "Width").quiet(&["W"]).get()?;
    let first = match a {
        Input::Point(p) => p,
        _ => {
            io.env.wall = io.num(m!("Specify width"), io.env.wall)?.abs();
            io.point(m!("Specify first point"))?
        }
    };
    let mut p = vec![first];
    let mut ids: Vec<Id> = vec![];
    loop {
        let a = io.ask(Want::Point, m!("Specify next point")).key_if(p.len() > 2, "C", "Close").base(p[p.len() - 1]).enter().undo().get()?;
        let closed = matches!(a, Input::Key(_));
        match a {
            Input::Point(q) if q.near(p[p.len() - 1], 0.0) => continue,
            Input::Point(q) => p.push(q),
            Input::Key(_) => {}
            _ => return Ok(()),
        }
        ids.drain(..).for_each(|i| io.doc.remove(i));
        let mid = Kind::Polyline(Polyline::new(p.iter().copied(), closed));
        let n = (p[1] - p[0]).unit().perp() * io.env.wall;
        for side in [n, -n] {
            if let Some(k) = edit::offset(&mid, io.env.wall / 2.0, p[0].mid(p[1]) + side) {
                ids.push(io.doc.add(k));
            }
        }
        io.keep();
        if closed {
            return Ok(());
        }
    }
}

pub fn point(io: &mut Io) -> Res {
    loop {
        match io.ask(Want::Point, m!("Specify point")).enter().undo().get()? {
            Input::Point(p) => io.doc.add(Kind::Point { p }),
            _ => return Ok(()),
        };
        io.keep();
    }
}

/// Points, or blocks that turn with the curve.
fn mark(io: &mut Io, path: &[Curve], at: impl Iterator<Item = f64>, block: Mark) -> usize {
    let (mut i, mut before, mut n) = (0, 0.0, 0);
    let long: Vec<f64> = path.iter().map(|c| c.length()).collect();
    for d in at {
        while i + 1 < path.len() && d > before + long[i] {
            before += long[i];
            i += 1;
        }
        let t = path[i].at_length(d - before);
        let p = path[i].point(t);
        io.doc.add(match &block {
            Some((name, turn)) => Kind::Insert(Insert { rotation: if *turn { path[i].deriv(t).angle() } else { 0.0 }, ..Insert::new(name.as_str(), p) }),
            None => Kind::Point { p },
        });
        n += 1;
    }
    n
}

/// A block, and whether it turns with the curve.
type Mark = Option<(String, bool)>;

/// More than this is a mistake, as in AutoCAD.
const MARKS: f64 = 32767.0;

/// The curve picked, and what to put on it, up to the number asked for by `msg`.
fn along(io: &mut Io, pick: Msg, msg: fn() -> Msg) -> Res<(Vec<Curve>, Vec2, Mark, f64)> {
    let round = |e: &Entity| !e.kind.curves().is_empty() && !matches!(e.kind, Kind::Hatch(_));
    let (id, p) = io.ask(Want::Pick, pick).filter(round).locked().still().pick()?;
    let path = io.doc.get(id).map(|e| e.kind.curves()).unwrap_or_default();
    let mut block = None;
    loop {
        match io.ask(Want::Num, msg()).key_if(block.is_none(), "B", "Block").measure()? {
            Input::Num(n) => return Ok((path, p, block, positive(n)?)),
            _ => {
                let name = super::manage::block_name(io)?;
                block = Some((name, io.yes(m!("Align block with object?"), true)?));
            }
        }
    }
}

pub fn divide(io: &mut Io) -> Res {
    let (path, _, block, n) = along(io, m!("Select object to divide"), || m!("Enter number of segments"))?;
    if n.fract() != 0.0 || !(2.0..=MARKS).contains(&n) {
        return Err(Stop::Fail(m!("Enter a whole number from {} to {}", 2, MARKS)));
    }
    let step = path.iter().map(|c| c.length()).sum::<f64>() / n;
    // A closed curve is also marked where it starts.
    let first = if path[0].start().near(path[path.len() - 1].end(), 1e-9) { 0 } else { 1 };
    mark(io, &path, (first..n as usize).map(|i| i as f64 * step), block);
    Ok(())
}

pub fn measure(io: &mut Io) -> Res {
    let (mut path, p, block, step) = along(io, m!("Select object to measure"), || m!("Specify length of segment"))?;
    let (a, b) = (path[0].start(), path[path.len() - 1].end());
    if p.dist(b) < p.dist(a) {
        path = path.iter().rev().map(|c| c.reversed()).collect();
    }
    let n = (path.iter().map(|c| c.length()).sum::<f64>() / step + 1e-9).floor();
    if n > MARKS {
        return Err(Stop::Fail(m!("That would be {} points", n)));
    }
    let n = mark(io, &path, (1..=n as usize).map(|i| i as f64 * step), block);
    if n == 0 {
        io.say(m!("The object is shorter than that"));
    }
    Ok(())
}

/// Everything that can bound an area.
pub fn visible_curves(io: &Io) -> Vec<Curve> {
    let d = &io.doc;
    d.iter()
        .filter(|(i, e)| d.is_visible(*i, e) && !matches!(e.kind, Kind::Hatch(_) | Kind::Text(_) | Kind::Dimension(_) | Kind::Point { .. }))
        .flat_map(|(_, e)| d.curves_of(e))
        .collect()
}

/// Scale in drawing units, angle in degrees.
pub fn filling(name: &str, scale: f64, angle: f64) -> HatchFill {
    if name == "SOLID" { HatchFill::Solid } else { HatchFill::Pattern { name: name.into(), angle: angle.to_radians(), scale } }
}

/// Shows and takes the scale in drawing units.
pub fn ask_pattern(io: &mut Io, (name, scale, angle): (String, f64, f64)) -> Res<(String, f64, f64)> {
    let list = format!("SOLID, {}", shaku_core::hatch::PATTERNS.join(", "));
    let s = io.text(m!("Pattern ({})", list), &name)?.trim().to_uppercase();
    if s == "SOLID" {
        return Ok((s, scale, angle));
    }
    if !shaku_core::hatch::PATTERNS.contains(&s.as_str()) {
        return Err(Stop::Fail(m!("Unknown pattern: {}", s)));
    }
    let scale = positive(io.num(m!("Pattern scale"), scale)?)?;
    Ok((s, scale, io.angle(m!("Pattern angle"), angle.to_radians(), None)?.to_degrees()))
}

pub fn hatch(io: &mut Io) -> Res {
    loop {
        // Kept for the paper, so that the next one fits after another DWGSCALE or in another drawing.
        let (name, on_paper, angle) = io.env.hatch.clone();
        let k = io.doc.settings().scale;
        let scale = on_paper * k;
        let fill = filling(&name, scale, angle);
        let a = io
            .ask(Want::Point, m!("Pick internal point ({}, scale {}, angle {})", name, input::fmt(scale), input::fmt(angle)))
            .key("P", "Pattern")
            .key("S", "Objects")
            .rubber(Rubber::None)
            .enter()
            .undo()
            .still()
            .get()?;
        match a {
            Input::Point(p) => {
                match boundary::find_boundary(&visible_curves(io), p, io.aperture * 0.05) {
                    Some(loops) => {
                        io.doc.add(Kind::Hatch(Hatch { loops, fill }));
                        io.keep();
                    }
                    None => io.say(m!("No closed area around that point")),
                }
            }
            Input::Key("P") => {
                let (name, scale, angle) = ask_pattern(io, (name, scale, angle))?;
                io.env.hatch = (name, scale / k, angle);
            }
            Input::Key(_) => {
                let ids = io.select(m!("Select closed objects"))?;
                let loops: Vec<Vec<PVertex>> = ids.iter().filter_map(|i| outline(&io.doc.get(*i)?.kind)).collect();
                if loops.is_empty() {
                    return Err(Stop::Fail(m!("Nothing closed was selected")));
                }
                io.doc.add(Kind::Hatch(Hatch { loops, fill }));
                return Ok(());
            }
            _ => return Ok(()),
        }
    }
}

pub fn positive(v: f64) -> Res<f64> {
    if v > 0.0 && v.is_finite() { Ok(v) } else { Err(Stop::Fail(m!("The value must be greater than zero"))) }
}

pub fn outline(k: &Kind) -> Option<Vec<PVertex>> {
    if !k.is_closed() {
        return None;
    }
    Some(match k {
        Kind::Polyline(p) => p.verts.clone(),
        Kind::Circle { c, r } => {
            let r = vec2(*r, 0.0);
            vec![PVertex { p: *c - r, bulge: 1.0 }, PVertex { p: *c + r, bulge: 1.0 }]
        }
        _ => {
            let c = k.curves().into_iter().next()?;
            let mut p = c.flatten(c.length() * 1e-4);
            p.pop();
            p.into_iter().map(Into::into).collect()
        }
    })
}
