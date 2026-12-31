//! Putting objects in line, spacing them, and joining walls.
use crate::io::*;
use crate::{input, m};
use shaku_core::walls::{self, Trouble};
use shaku_core::*;
use std::collections::BTreeMap;

fn shift(io: &mut Io, id: Id, d: Vec2) {
    if let Some(k) = io.doc.get(id).filter(|_| d != Vec2::ZERO).map(|e| e.kind.transform(&Transform::translate(d))) {
        io.doc.set_kind(id, k);
    }
}

fn boxes(io: &Io, ids: &[Id]) -> Vec<(Id, BBox)> {
    ids.iter().filter_map(|i| Some((*i, io.doc.bbox_of(&io.doc.get(*i)?.kind)))).filter(|b| !b.1.is_empty()).collect()
}

pub fn arrange(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let a = io
        .ask(Want::Key, m!("Align"))
        .key("L", "Left edges")
        .key("C", "Centers on a horizontal line")
        .key("R", "Right edges")
        .key("T", "Top edges")
        .key("M", "Centers on a vertical line")
        .key("B", "Bottom edges")
        .get()?;
    let Input::Key(k) = a else { return Ok(()) };
    let all = boxes(io, &ids);
    let to = match io.ask(Want::Pick, m!("Select the object to align with (Enter: the whole group)")).locked().enter().get()? {
        Input::Pick(id, _) => boxes(io, &[id]).first().map(|b| b.1),
        _ => None,
    };
    let to = to.unwrap_or_else(|| all.iter().fold(BBox::EMPTY, |b, x| b.union(&x.1)));
    for (id, b) in &all {
        let d = to.center() - b.center();
        let by = match k {
            "L" => vec2(to.min.x - b.min.x, 0.0),
            "R" => vec2(to.max.x - b.max.x, 0.0),
            "T" => vec2(0.0, to.max.y - b.max.y),
            "B" => vec2(0.0, to.min.y - b.min.y),
            "C" => vec2(0.0, d.y),
            _ => vec2(d.x, 0.0),
        };
        shift(io, *id, by);
    }
    io.leave_selected(ids);
    Ok(())
}

pub fn distribute(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    let across = io.ask(Want::Key, m!("Direction")).key("H", "Horizontal").key("V", "Vertical").default("H".into()).get()? != Input::Key("V");
    let a = io.ask(Want::Num, m!("Gap between the objects (Enter: even between the first and the last)")).key("C", "Even centers").enter().measure()?;
    let x = |p: Vec2| if across { p.x } else { p.y };
    let mut all: Vec<(Id, f64, f64)> = boxes(io, &ids).into_iter().map(|(i, b)| (i, x(b.min), x(b.max))).collect();
    let centers = matches!(a, Input::Key(_));
    all.sort_by(|a, b| (a.1 + a.2).total_cmp(&(b.1 + b.2)));
    let n = all.len();
    let few = if matches!(a, Input::Num(_)) { 2 } else { 3 };
    if n < few {
        return Err(Stop::Fail(m!("Select at least {} objects", few)));
    }
    let (first, last) = (all[0], all[n - 1]);
    let gap = match a {
        Input::Num(g) => g,
        _ => (last.2 - first.1 - all.iter().map(|b| b.2 - b.1).sum::<f64>()) / (n - 1) as f64,
    };
    let mut at = first.1;
    for (i, (id, lo, hi)) in all.iter().enumerate() {
        let d = if centers {
            let mid = |b: (Id, f64, f64)| (b.1 + b.2) / 2.0;
            mid(first) + (mid(last) - mid(first)) * i as f64 / (n - 1) as f64 - (lo + hi) / 2.0
        } else {
            let d = at - lo;
            at += hi - lo + gap;
            d
        };
        // Nothing moves by rounding errors alone.
        let d = if d.abs() < 1e-9 { 0.0 } else { d };
        shift(io, *id, if across { vec2(d, 0.0) } else { vec2(0.0, d) });
    }
    if gap < 0.0 && !centers {
        io.say(m!("The objects overlap by {}", input::fmt(-gap)));
    }
    io.leave_selected(ids);
    Ok(())
}

/// WALLJOIN: walls that meet in a box become one outline.
pub fn join_walls(io: &mut Io) -> Res {
    let a = io.point(m!("Specify first corner around the meeting walls"))?;
    let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
    let area = BBox::new(a, b);
    // Only lines that look the same belong together; a centre line is not part of the wall.
    let mut groups: BTreeMap<(LayerId, String), Vec<Id>> = BTreeMap::new();
    for (id, e) in io.doc.iter().filter(|(i, e)| io.doc.is_editable(*i, e)) {
        let straight = match &e.kind {
            Kind::Line { .. } => true,
            Kind::Polyline(p) => p.width == 0.0 && p.verts.len() > 1,
            _ => false,
        };
        if straight && e.kind.curves().iter().any(|c| c.bbox().intersects(&area)) {
            groups.entry((e.props.layer, format!("{:?} {:?}", e.props.color, e.props.linetype))).or_default().push(id);
        }
    }
    let (mut done, mut inside, mut why) = (0, 0, Trouble::Nothing);
    for ids in groups.values() {
        let kinds: Vec<Kind> = ids.iter().filter_map(|i| io.doc.get(*i)).map(|e| e.kind.clone()).collect();
        match walls::join(&kinds.iter().collect::<Vec<_>>(), area) {
            Err(t) => why = if t == Trouble::Nothing { why } else { t },
            Ok(new) => {
                done += 1;
                for ((id, old), new) in ids.iter().zip(kinds).zip(new) {
                    inside += (new.is_empty() && area.contains_box(&io.doc.bbox_of(&old))) as usize;
                    let Some(props) = io.doc.get(*id).map(|e| e.props.clone()) else { continue };
                    let mut it = new.into_iter();
                    match it.next() {
                        Some(k) if k == old => {}
                        Some(k) => io.doc.set_kind(*id, k),
                        None => io.doc.remove(*id),
                    }
                    for kind in it {
                        io.doc.insert(Entity { props: props.clone(), kind });
                    }
                }
            }
        }
    }
    if done == 0 {
        return Err(Stop::Fail(match why {
            Trouble::Nothing => m!("No lines cross the box"),
            Trouble::NotWalls => m!("The lines crossing the box are not pairs of parallels"),
            Trouble::OneWall => m!("Only one wall enters the box"),
            Trouble::NoCorner => m!("The faces of the walls do not meet inside the box"),
            Trouble::Curved => m!("Curved walls cannot be joined"),
        }));
    }
    if inside > 0 {
        io.say(m!("Removed {} lines inside the box", inside));
    }
    Ok(())
}
