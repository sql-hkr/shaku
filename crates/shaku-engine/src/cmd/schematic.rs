use super::draw::positive;
use crate::i18n::{japanese, tr};
use crate::io::*;
use crate::{input, m};
use shaku_core::*;
use shaku_symbols::circuit::{self, Trouble};
use shaku_symbols::{self as sym, Role, net, piping, schematic};

pub fn symbol(io: &mut Io) -> Res {
    let id = io.text(m!("Symbol id"), &io.env.symbol.clone())?.trim().to_uppercase();
    let s = circuit::symbol(&id).ok_or_else(|| Stop::Fail(m!("No such symbol: {}", id)))?;
    io.env.symbol = s.id.into();
    let (mut tag, mut value, mut turn) = (None::<String>, String::new(), None::<f64>);
    loop {
        let k = io.env.symbol_scale;
        let next = tag.clone().unwrap_or_else(|| if s.prefix.is_empty() { String::new() } else { schematic::next_tag(io.doc, s.prefix) });
        let a = io
            .ask(Want::Point, m!("Place {} {}", s.name(japanese()), next))
            .key("T", "Tag")
            .key("V", "Value")
            .key("R", "Rotate")
            .key("S", "Scale")
            .rubber(Rubber::None)
            .enter()
            .undo()
            .get()?;
        match a {
            Input::Point(p) => {
                let wire = schematic::wire_at(io.doc, p, io.aperture).filter(|_| s.category.on_lines());
                let (pos, angle) = wire.unwrap_or((p, 0.0));
                let scale = k * s.size(io.doc.settings().scale);
                schematic::place(io.doc, s, pos, angle + turn.unwrap_or(0.0), scale, &next, &value);
                // A given tag stays for contacts of the same relay, others count on.
                if !matches!(s.role, Role::ContactA | Role::ContactB) {
                    tag = None;
                }
                io.keep();
            }
            Input::Key("T") => tag = Some(io.text(m!("Tag"), &next)?),
            Input::Key("V") => value = io.text(m!("Value"), &value)?,
            Input::Key("R") => turn = Some(io.angle(m!("Specify rotation angle"), turn.unwrap_or(0.0) + std::f64::consts::FRAC_PI_2, None)?),
            Input::Key(_) => io.env.symbol_scale = positive(io.num(m!("Symbol scale"), k)?)?,
            _ => return Ok(()),
        }
    }
}

pub fn wire(io: &mut Io) -> Res {
    let layer = sym::schematic_layer(io.doc, sym::WIRE_LAYER);
    let mut p = vec![io.point(m!("Specify first point"))?];
    let mut square = true;
    let mut id = None;
    loop {
        let from = p[p.len() - 1];
        let a = io
            .ask(Want::Point, m!("Specify next point"))
            .key_if(square, "D", "Direct")
            .key_if(!square, "O", "Right angles")
            .base(from)
            .rubber(Rubber::None)
            .enter()
            .undo()
            .get()?;
        match a {
            Input::Point(q) if q.near(from, 0.0) => continue,
            Input::Point(q) => {
                if square && q.x != from.x && q.y != from.y {
                    // Carry on in the direction of the last piece first.
                    let upright = p.len() > 1 && (from.x - p[p.len() - 2].x).abs() < 1e-9;
                    p.push(if upright { vec2(from.x, q.y) } else { vec2(q.x, from.y) });
                }
                p.push(q);
            }
            Input::Key(k) => {
                square = k == "O";
                continue;
            }
            _ => break,
        }
        let kind = if p.len() == 2 { Kind::Line { a: p[0], b: p[1] } } else { Kind::Polyline(Polyline::new(p.iter().copied(), false)) };
        match id {
            Some(i) => io.doc.set_kind(i, kind),
            None => id = Some(io.doc.insert(Entity { props: Props { layer, ..Props::default() }, kind })),
        }
    }
    let Some(id) = id else { return Ok(()) };
    if let Some(dot) = sym::get("JUNCTION") {
        let k = io.doc.settings().scale * io.env.symbol_scale;
        for p in net::missing_junctions(io.doc, id) {
            schematic::place(io.doc, dot, p, 0.0, k, "", "");
        }
    }
    Ok(())
}

pub fn ladder(io: &mut Io) -> Res {
    let at = io.point(m!("Specify upper left corner"))?;
    let width = positive(io.num(m!("Width on paper in mm"), 160.0)?)?;
    let pitch = positive(io.num(m!("Rung spacing on paper in mm"), 20.0)?)?;
    let rungs = io.num(m!("Number of rungs"), 8.0)?.round();
    if !(1.0..=1000.0).contains(&rungs) {
        return Err(Stop::Fail(m!("Between 1 and 1000 rungs")));
    }
    let first = io.num(m!("First rung number"), 1.0)?.round().clamp(0.0, 1e6);
    schematic::ladder(io.doc, &schematic::Ladder { at, width, pitch, rungs: rungs as u32, first: first as u32 });
    Ok(())
}

pub fn from_text(io: &mut Io) -> Res {
    let at = io.point(m!("Specify upper left corner"))?;
    let width = positive(io.num(m!("Width on paper in mm"), 160.0)?)?;
    let first = io.num(m!("First rung number"), 1.0)?.round().clamp(0.0, 1e6);
    let mut rungs = vec![];
    loop {
        let s = io.text(m!("Rung {}, for example {}", rungs.len() + 1, "PB_B:PB2 (PB_A:PB1 | A:MC1) COIL:MC1"), "")?;
        if s.trim().is_empty() {
            break;
        }
        // Several in one text, one per line.
        rungs.extend(s.lines().filter(|l| !l.trim().is_empty()).map(String::from));
    }
    if rungs.is_empty() {
        return Ok(());
    }
    let height = circuit::draw(io.doc, at, width, first as u32, &rungs).map_err(|(i, t)| {
        let n = i + 1;
        Stop::Fail(match t {
            Trouble::Syntax(p) => m!("Rung {}: a device or a bracket is missing at “{}”", n, rungs[i].get(p..).filter(|s| !s.is_empty()).unwrap_or("…")),
            Trouble::Unknown(s) => m!("Rung {}: no such symbol: {}", n, s),
            Trouble::Ends(s) => m!("Rung {}: {} has no connections left and right", n, s),
            Trouble::Narrow(w) => m!("Rung {} needs a width of {} mm", n, input::fmt(w.ceil())),
        })
    })?;
    io.say(m!("{} rungs, {} mm high", rungs.len(), input::fmt(height)));
    Ok(())
}

pub fn pipe(io: &mut Io) -> Res {
    let first = loop {
        let mode = tr(if io.env.double_pipe { m!("double line") } else { m!("single line") }.key);
        let a = io.ask(Want::Point, m!("Specify first point ({}, {})", io.env.pipe, mode)).key("S", "Size").key("M", "Mode").get()?;
        match a {
            Input::Point(p) => break p,
            Input::Key("S") => {
                let list: Vec<&str> = piping::SIZES.iter().map(|s| s.name).collect();
                let s = io.text(m!("Nominal size ({})", list.join(", ")), &io.env.pipe.clone())?;
                io.env.pipe = piping::size(&input::normalize(&s)).ok_or_else(|| Stop::Fail(m!("Unknown pipe size: {}", s)))?.name.into();
            }
            _ => {
                let a = io.ask(Want::Key, m!("Draw pipes as")).key("S", "Single line").key("D", "Double line").get()?;
                io.env.double_pipe = a == Input::Key("D");
            }
        }
    };
    let layer = sym::schematic_layer(io.doc, sym::PIPE_LAYER);
    let center = sym::schematic_layer(io.doc, sym::PIPE_CL_LAYER);
    let size = piping::size(&io.env.pipe).ok_or_else(|| Stop::Fail(m!("Unknown pipe size: {}", io.env.pipe)))?;
    let mut p = vec![first];
    let mut ids: Vec<Id> = vec![];
    loop {
        match io.ask(Want::Point, m!("Specify next point")).base(p[p.len() - 1]).enter().undo().get()? {
            Input::Point(q) if q.near(p[p.len() - 1], 0.0) => continue,
            Input::Point(q) => p.push(q),
            _ => return Ok(()),
        }
        ids.drain(..).for_each(|i| io.doc.remove(i));
        let mut add = |layer, kind| ids.push(io.doc.insert(Entity { props: Props { layer, ..Props::default() }, kind }));
        if io.env.double_pipe {
            let Some(d) = piping::double_line(&p, size) else {
                return Err(Stop::Fail(m!("Too short for an elbow of this size")));
            };
            d.walls.into_iter().chain(d.joints).for_each(|k| add(layer, k));
            add(center, d.center);
        } else {
            add(layer, Kind::Polyline(Polyline::new(p.iter().copied(), false)));
        }
        io.keep();
    }
}

pub fn wire_numbers(io: &mut Io) -> Res {
    let first = io.num(m!("First wire number"), 1.0)?.round().clamp(0.0, 1e6);
    // New ones next to the old ones would be worse than none.
    let held = schematic::wire_numbers(io.doc).map(|(_, e)| io.doc.tables().layer(e.props.layer)).find(|l| l.locked);
    if let Some(l) = held {
        return Err(Stop::Fail(m!("The layer is locked: {}", l.name)));
    }
    let n = schematic::number_wires(io.doc, first as u32);
    if n == 0 {
        return Err(Stop::Fail(m!("There are no wires")));
    }
    io.say(m!("Numbered {} nets", n));
    Ok(())
}

pub fn cross_reference(io: &mut Io) -> Res {
    let r = schematic::cross_reference(io.doc);
    io.say(m!("Updated references of {} coils", r.coils));
    if r.locked > 0 {
        io.say(m!("{} references on locked layers are out of date", r.locked));
    }
    if !r.orphans.is_empty() {
        io.say(m!("Contacts without a coil: {}", r.orphans.join(", ")));
    }
    Ok(())
}

pub fn parts(io: &mut Io) -> Res {
    let rows = part_rows(io.doc);
    if rows.len() < 2 {
        return Err(Stop::Fail(m!("There are no devices")));
    }
    let at = io.ask(Want::Point, m!("Specify upper left corner")).point()?;
    let k = io.doc.settings().scale;
    for kind in schematic::table(at, k, &[12.0, 50.0, 50.0, 40.0, 14.0], &rows, false) {
        io.doc.add(kind);
    }
    Ok(())
}

/// Parts list with a heading row: number, tags, name, value, count.
pub fn part_rows(doc: &Document) -> Vec<Vec<String>> {
    let mut rows = vec![[m!("No."), m!("Tag"), m!("Name"), m!("Value"), m!("Qty")].map(|m| m.to_string()).to_vec()];
    for (i, p) in schematic::parts(doc).iter().enumerate() {
        rows.push(vec![(i + 1).to_string(), p.tags.join(", "), p.symbol.name(japanese()).into(), p.value.clone(), p.count.to_string()]);
    }
    rows
}
