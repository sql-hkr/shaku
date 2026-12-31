//! `.`: the last change once more, with the answers it had, on other objects or in another place.
//!
//! It is a command of its own that runs the other one inside, so previews, undo and scripts need nothing for it.
use crate::io::{Ask, Input, Io, Res, Stop};
use crate::{Command, m};
use shaku_core::*;

/// The last command that has changed something, with its answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Again {
    pub(crate) cmd: &'static Command,
    pub(crate) inputs: Vec<Input>,
    /// Where the objects were that it was used on.
    pub(crate) over: BBox,
}

/// The command as it ran inside, which is what gets remembered in the place of `AGAIN`.
pub(crate) struct Inside {
    pub again: Again,
    pub asks: Vec<Ask>,
}

/// Around objects.
pub(crate) fn around(doc: &Document, ids: &[Id]) -> BBox {
    ids.iter().filter_map(|i| doc.get(*i)).fold(BBox::EMPTY, |b, e| b.union(&doc.bbox_of(&e.kind)))
}

/// How far a base point goes along: one on the objects belongs to them, such as the corner of a door. One elsewhere
/// is a place in the drawing, such as the middle of a gear or the axis of a building, and stays.
fn along(p: Vec2, old: BBox, new: BBox) -> Vec2 {
    let near = 1e-6 * (1.0 + old.size().len());
    if old.is_empty() || new.is_empty() || !old.grow(near).contains(p) {
        return Vec2::ZERO;
    }
    // The corner of a larger object is still its corner.
    let axis = |p: f64, a: f64, b: f64, c: f64, d: f64| if b - a > near { c + (p - a) / (b - a) * (d - c) - p } else { (c + d - a - b) / 2.0 };
    vec2(axis(p.x, old.min.x, old.max.x, new.min.x, new.max.x), axis(p.y, old.min.y, old.max.y, new.min.y, new.max.y))
}

pub(crate) fn again(io: &mut Io) -> Res {
    let Some(a) = io.env.again.clone() else { return Err(Stop::Fail(m!("Nothing to repeat"))) };
    io.say(m!("Repeats: {}", a.cmd.title()));
    let (mut inputs, mut over) = (a.inputs.clone(), a.over);
    let place = |i: &Input| matches!(i, Input::Point(_) | Input::Pick(..));
    let first = inputs.iter().find_map(|i| if let Input::Point(p) = i { Some(*p) } else { None });
    let mut open = false;
    let shift = if let Some(n) = inputs.iter().position(|i| matches!(i, Input::Ids(_))) {
        let ids = io.select(m!("Select objects"))?;
        over = around(io.doc, &ids);
        inputs[n] = Input::Ids(ids);
        first.map_or(Vec2::ZERO, |p| along(p, a.over, over))
    } else if inputs.iter().any(|i| matches!(i, Input::Pick(..))) {
        // Each object is pointed at anew. What was said before, such as a distance, is kept.
        inputs.truncate(inputs.iter().position(place).unwrap_or(0));
        inputs.extend_from_slice(&io.inputs[io.at..]);
        open = true;
        Vec2::ZERO
    } else if let Some(p) = first {
        io.point(m!("Specify the new place of the first point"))? - p
    } else {
        Vec2::ZERO
    };
    let there = |i: &Id| io.doc.get(*i).is_some();
    if !inputs.iter().all(|i| match i {
        Input::Ids(v) => v.iter().all(there),
        Input::Pick(i, _) => there(i),
        _ => true,
    }) {
        return Err(Stop::Fail(m!("An object it was used with is no longer there")));
    }
    for i in &mut inputs {
        if let Input::Point(p) = i
            && !open
        {
            *p += shift;
        }
    }
    let mut inner = Io::new(io.doc, io.env, &inputs, io.last, io.aperture);
    inner.preview = io.preview;
    let r = (a.cmd.run)(&mut inner);
    let (at, ask, asks, said, requests, keep, select, last) = (inner.at, inner.ask, inner.asked, inner.said, inner.requests, inner.keep, inner.select, inner.last);
    (io.ask, io.keep, io.select, io.last) = (ask, keep, select, last);
    io.said.extend(said);
    io.requests.extend(requests);
    inputs.truncate(at);
    io.inside = Some(Inside { again: Again { cmd: a.cmd, inputs, over }, asks });
    match r {
        // It was ended with Escape, and has no answer for the end.
        Err(Stop::Need) if !open && keep => Ok(()),
        Err(Stop::Need) if !open => Err(Stop::Fail(m!("The command needs more answers for that"))),
        r => r,
    }
}
