use super::draw::positive;
use crate::io::*;
use crate::{input, m};
use shaku_core::openings::{self, Trouble, Wall};
use shaku_core::*;

fn wall(io: &mut Io, width: f64) -> Res<(Wall, f64)> {
    let p = io.point(m!("Specify a point on the wall, in the middle of the opening"))?;
    let w = positive(io.num(m!("Specify width"), width)?)?;
    let wall = openings::wall_at(io.doc, p, w).map_err(|t| {
        Stop::Fail(match t {
            Trouble::NoWall => m!("No wall at {}: two parallel lines at most 600 apart are needed", input::fmt_point(p)),
            Trouble::Short(a, b) => m!("The straight wall reaches only {} and {} from there, half the width is {}", input::fmt(a), input::fmt(b), input::fmt(w / 2.0)),
        })
    })?;
    openings::open(io.doc, &wall, w);
    Ok((wall, w))
}

fn towards(io: &mut Io, msg: crate::Msg, default: &'static str) -> Res<Vec2> {
    let a = io.ask(Want::Key, msg).key("N", "North").key("S", "South").key("E", "East").key("W", "West").default(default.into()).get()?;
    let k = if let Input::Key(k) = a { k } else { default };
    Ok(match k {
        "N" => vec2(0.0, 1.0),
        "S" => vec2(0.0, -1.0),
        "E" => vec2(1.0, 0.0),
        _ => vec2(-1.0, 0.0),
    })
}

pub fn door(io: &mut Io) -> Res {
    let (w, width) = wall(io, 800.0)?;
    let level = w.along.x.abs() > w.along.y.abs();
    let swing = towards(io, m!("Opens towards"), if level { "N" } else { "E" })?;
    let hinge = towards(io, m!("Hinges at the end in the"), if level { "W" } else { "S" })?;
    // A direction along the wall says nothing about the side it opens to.
    if w.across.dot(swing).abs() < 0.1 {
        return Err(Stop::Fail(m!("The door opens across the wall: {}", if level { "N, S" } else { "E, W" })));
    }
    if w.along.dot(hinge).abs() < 0.1 {
        return Err(Stop::Fail(m!("The hinges are at one end of the opening: {}", if level { "E, W" } else { "N, S" })));
    }
    for k in openings::door(&w, width, swing, hinge) {
        io.doc.add(k);
    }
    Ok(())
}

pub fn window(io: &mut Io) -> Res {
    let (w, width) = wall(io, 1650.0)?;
    for k in openings::window(&w, width) {
        io.doc.add(k);
    }
    Ok(())
}
