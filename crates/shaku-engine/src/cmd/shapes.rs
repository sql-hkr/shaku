//! Drawing beyond the basic shapes: lines without end, rings, clouds, masks, outlines of areas.
use super::draw::{positive, visible_curves};
use crate::io::*;
use crate::{input, m};
use shaku_core::*;

fn ray_through(p: Vec2, q: Vec2, both: bool) -> Res<Kind> {
    if p.near(q, 1e-9) {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    Ok(Kind::Ray { p, d: (q - p).unit(), both })
}

pub fn xline(io: &mut Io) -> Res {
    let ask = io.ask(Want::Point, m!("Specify a point"));
    let ask = ask.key("H", "Horizontal").key("V", "Vertical").key("A", "Angle").key("B", "Bisect").key("O", "Offset");
    let turn = match ask.get()? {
        Input::Point(p) => return through(io, p, true),
        Input::Key("H") => 0.0,
        Input::Key("V") => 90f64.to_radians(),
        Input::Key("A") => io.angle(m!("Enter angle of xline"), 0.0, None)?,
        Input::Key("B") => {
            let v = io.point(m!("Specify angle vertex point"))?;
            let a = io.point_from(m!("Specify angle start point"), v)?;
            loop {
                let Input::Point(b) = io.ask(Want::Point, m!("Specify angle end point")).base(v).enter().undo().get()? else { return Ok(()) };
                let (a, b) = ((a - v).unit(), (b - v).unit());
                let d = if (a + b).len() < 1e-9 { a.perp() } else { a + b };
                let k = ray_through(v, v + d, true)?;
                io.doc.add(k);
                io.keep();
            }
        }
        _ => {
            let d = positive(io.num(m!("Specify offset distance"), io.env.offset)?)?;
            io.env.offset = d;
            let straight = |e: &Entity| matches!(e.kind, Kind::Line { .. } | Kind::Ray { .. } | Kind::Polyline(_));
            loop {
                let a = io.ask(Want::Pick, m!("Select a line object")).filter(straight).locked().enter().undo().still().get()?;
                let Input::Pick(i, p) = a else { return Ok(()) };
                let side = io.ask(Want::Point, m!("Specify point on side to offset")).rubber(Rubber::None).point()?;
                let Some(Curve::Line { a, b }) = super::annotate::near_curve(io, i, p) else { return Err(Stop::Fail(m!("Select a straight segment"))) };
                let n = (b - a).unit().perp();
                let n = if (side - a).dot(n) < 0.0 { -n } else { n };
                let k = ray_through(a.mid(b) + n * d, a.mid(b) + n * d + (b - a), true)?;
                io.doc.add(k);
                io.keep();
            }
        }
    };
    loop {
        let Input::Point(p) = io.ask(Want::Point, m!("Specify through point")).rubber(Rubber::None).enter().undo().get()? else { return Ok(()) };
        io.doc.add(Kind::Ray { p, d: Vec2::polar(turn, 1.0), both: true });
        io.keep();
    }
}

fn through(io: &mut Io, p: Vec2, both: bool) -> Res {
    loop {
        let Input::Point(q) = io.ask(Want::Point, m!("Specify through point")).base(p).enter().undo().get()? else { return Ok(()) };
        let k = ray_through(p, q, both)?;
        io.doc.add(k);
        io.keep();
    }
}

pub fn ray(io: &mut Io) -> Res {
    let p = io.point(m!("Specify start point"))?;
    through(io, p, false)
}

pub fn donut(io: &mut Io) -> Res {
    let inner = io.num(m!("Specify inside diameter of donut"), io.env.donut.0)?.max(0.0);
    let outer = positive(io.num(m!("Specify outside diameter of donut"), io.env.donut.1)?)?;
    if inner >= outer {
        return Err(Stop::Fail(m!("The outside must be larger than the inside")));
    }
    io.env.donut = (inner, outer);
    loop {
        let Input::Point(c) = io.ask(Want::Point, m!("Specify center of donut")).rubber(Rubber::None).enter().undo().get()? else { return Ok(()) };
        // A round line as wide as the ring, as in AutoCAD.
        let r = vec2((inner + outer) / 4.0, 0.0);
        let verts = vec![PVertex { p: c - r, bulge: 1.0 }, PVertex { p: c + r, bulge: 1.0 }];
        io.doc.add(Kind::Polyline(Polyline { verts, closed: true, width: (outer - inner) / 2.0 }));
        io.keep();
    }
}

/// Points of a polygon; what has been drawn so far shows in the preview.
fn corners(io: &mut Io, first: Vec2) -> Res<Vec<Vec2>> {
    let mut p = vec![first];
    loop {
        let ask = io.ask(Want::Point, m!("Specify next point")).key_if(p.len() > 2, "C", "Close").base(p[p.len() - 1]);
        match ask.enter().undo().get()? {
            Input::Point(q) => p.push(q),
            _ if p.len() > 2 => return Ok(p),
            _ => return Err(Stop::Fail(m!("At least three points are needed"))),
        }
    }
}

pub fn revcloud(io: &mut Io) -> Res {
    let mut arc = if io.env.cloud > 0.0 { io.env.cloud } else { 10.0 } * io.doc.settings().scale;
    let k = loop {
        let msg = m!("Specify first corner (arc length {})", input::fmt(arc));
        match io.ask(Want::Point, msg).key("A", "Arc length").key("O", "Object").key("P", "Polygonal").get()? {
            Input::Point(a) => {
                let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
                break Kind::Polyline(Polyline::new(BBox::new(a, b).corners(), true));
            }
            Input::Key("A") => {
                arc = positive(io.num(m!("Specify approximate length of arc"), arc)?)?;
                io.env.cloud = arc / io.doc.settings().scale;
            }
            Input::Key("O") => {
                let (id, _) = io.ask(Want::Pick, m!("Select object")).filter(super::modify::cuttable).still().pick()?;
                let Some(e) = io.doc.get(id).cloned() else { return Ok(()) };
                let kind = reshape::cloud(&e.kind, arc).ok_or(Stop::Fail(m!("The size must not be zero")))?;
                io.doc.set_kind(id, kind);
                return Ok(());
            }
            _ => {
                let first = io.point(m!("Specify first point"))?;
                break Kind::Polyline(Polyline::new(corners(io, first)?, true));
            }
        }
    };
    let k = reshape::cloud(&k, arc).ok_or(Stop::Fail(m!("The size must not be zero")))?;
    io.doc.add(k);
    Ok(())
}

pub fn wipeout(io: &mut Io) -> Res {
    let loops = match io.ask(Want::Point, m!("Specify first point")).key("P", "Polyline").get()? {
        Input::Point(first) => corners(io, first)?.into_iter().map(PVertex::from).collect(),
        _ => {
            let closed = |e: &Entity| e.kind.is_closed() && super::modify::cuttable(e);
            let (id, _) = io.ask(Want::Pick, m!("Select a closed polyline")).filter(closed).still().pick()?;
            let Some(l) = io.doc.get(id).and_then(|e| super::draw::outline(&e.kind)) else { return Ok(()) };
            if io.yes(m!("Erase the polyline?"), false)? {
                io.doc.remove(id);
            }
            l
        }
    };
    io.doc.add(Kind::Hatch(Hatch { loops: vec![loops], fill: HatchFill::Mask }));
    Ok(())
}

/// The outline of the area around a point as polylines of their own.
pub fn boundary(io: &mut Io) -> Res {
    let mut n = 0;
    loop {
        let Input::Point(p) = io.ask(Want::Point, m!("Pick internal point")).rubber(Rubber::None).enter().undo().still().get()? else {
            io.say(m!("{} polylines created", n));
            return Ok(());
        };
        match boundary::find_boundary(&visible_curves(io), p, io.aperture * 0.05) {
            Some(loops) => {
                n += loops.len();
                for verts in loops {
                    io.doc.add(Kind::Polyline(Polyline { verts, closed: true, width: 0.0 }));
                }
                io.keep();
            }
            None => io.say(m!("No closed area around that point")),
        }
    }
}

/// A room: its name and its area in square metres, in the middle of the walls around a point.
pub fn room_tag(io: &mut Io) -> Res {
    let p = io.ask(Want::Point, m!("Pick internal point")).rubber(Rubber::None).still().point()?;
    let loops = boundary::find_boundary(&visible_curves(io), p, io.aperture * 0.05).ok_or(Stop::Fail(m!("No closed area around that point")))?;
    let name = io.text(m!("Room name"), "")?;
    let area = |l: &Vec<PVertex>| edit::area(&Kind::Polyline(Polyline { verts: l.clone(), closed: true, width: 0.0 })).map_or(0.0, |a| a.0);
    let area = area(&loops[0]) - loops[1..].iter().map(area).sum::<f64>();
    let s = io.doc.settings();
    let line = format!("{:.2} m²", area / 1e6);
    let content = if name.trim().is_empty() { line } else { format!("{}\n{line}", name.trim()) };
    let t = Text { halign: HAlign::Center, valign: VAlign::Middle, ..Text::new(p, s.text_height * s.scale, content) };
    io.doc.add(Kind::Text(t));
    Ok(())
}

pub fn break_line(io: &mut Io) -> Res {
    let k = io.doc.settings().scale;
    let mut size = 5.0;
    let a = loop {
        match io.ask(Want::Point, m!("Specify first point for breakline")).key("S", "Size").get()? {
            Input::Point(p) => break p,
            _ => size = positive(io.num(m!("Breakline symbol size"), size)?)?,
        }
    };
    let b = io.point_from(m!("Specify second point for breakline"), a)?;
    // As DIMSCALE does in AutoCAD.
    let size = size * k;
    if a.dist(b) <= size / 2.0 {
        return Err(Stop::Fail(m!("Too large for these objects")));
    }
    io.doc.add(reshape::break_line(a, b, size, 2.0 * k));
    Ok(())
}
