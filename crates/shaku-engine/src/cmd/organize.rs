//! Layers of whole sets of objects, groups, blocks and names.
use super::draw::positive;
use super::manage::{Clip, ask_layer, block_name, block_name_or, clip, clip_of, set_current, tell_hidden};
use super::select::layers_of;
use crate::io::*;
use crate::{Request, input, m};
use shaku_core::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

// ---- layers ------------------------------------------------------------------

pub fn all_on(io: &mut Io) -> Res {
    let t = io.doc.tables_mut();
    let n = t.layers.values_mut().filter(|l| !l.visible).map(|l| l.visible = true).count();
    io.say(m!("Showed {} layers", n));
    Ok(())
}

pub fn thaw_all(io: &mut Io) -> Res {
    let t = io.doc.tables_mut();
    let n = t.layers.values_mut().filter(|l| l.frozen).map(|l| l.frozen = false).count();
    io.say(m!("Thawed {} layers", n));
    Ok(())
}

/// The layer of an object pointed at, or one by name.
fn target_layer(io: &mut Io) -> Res<LayerId> {
    match io.ask(Want::Pick, m!("Select object on destination layer")).key("N", "Name").locked().still().get()? {
        Input::Pick(i, _) => Ok(io.doc.get(i).map(|e| e.props.layer).unwrap_or_default()),
        _ => ask_layer(io),
    }
}

fn move_to(io: &mut Io, ids: &[Id], layer: LayerId) {
    for i in ids {
        if let Some(e) = io.doc.get(*i).cloned() {
            io.doc.replace(*i, Entity { props: Props { layer, ..e.props.clone() }, kind: e.kind.clone() });
        }
    }
    io.say(m!("{} objects moved to layer {}", ids.len(), io.doc.tables().layer(layer).name));
}

pub fn match_layer(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects to be changed"))?;
    let l = target_layer(io)?;
    move_to(io, &ids, l);
    Ok(())
}

pub fn to_current_layer(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects to be changed to the current layer"))?;
    let l = io.doc.tables().current_layer;
    move_to(io, &ids, l);
    Ok(())
}

pub fn copy_to_layer(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects to copy"))?;
    let layer = target_layer(io)?;
    let a = io.ask(Want::Point, m!("Specify base point (Enter: in place)")).enter().get()?;
    let d = if let Input::Point(a) = a { io.point_from(m!("Specify target point"), a)? - a } else { Vec2::ZERO };
    let new = super::modify::transform(io, &ids, &Transform::translate(d), true);
    move_to(io, &new, layer);
    Ok(())
}

/// Objects of the layers `from` everywhere: in the model, on layouts and in blocks.
fn relayer(doc: &mut Document, from: &BTreeSet<LayerId>, to: Option<LayerId>) -> usize {
    let (at, mut n) = (doc.space(), 0);
    for s in doc.all_spaces() {
        doc.switch(s);
        let ids: Vec<Id> = doc.iter().filter(|(_, e)| from.contains(&e.props.layer)).map(|x| x.0).collect();
        n += ids.len();
        for i in ids {
            match (to, doc.get(i).cloned()) {
                (Some(layer), Some(e)) => doc.replace(i, Entity { props: Props { layer, ..e.props.clone() }, kind: e.kind.clone() }),
                _ => doc.remove(i),
            }
        }
    }
    doc.switch(at);
    let inside = |b: &Block| b.entities.iter().any(|e| from.contains(&e.props.layer));
    if doc.tables().blocks.values().any(|b| inside(b)) {
        for b in doc.tables_mut().blocks.values_mut().filter(|b| inside(b)) {
            let b = Arc::make_mut(b);
            match to {
                Some(l) => b.entities.iter_mut().filter(|e| from.contains(&e.props.layer)).for_each(|e| e.props.layer = l),
                None => b.entities.retain(|e| !from.contains(&e.props.layer)),
            }
        }
    }
    n
}

pub fn delete_layers(io: &mut Io) -> Res {
    let ids = match io.ask(Want::Pick, m!("Select object on layer to delete")).key("N", "Name").locked().still().get()? {
        Input::Pick(i, _) => io.doc.get(i).map(|e| BTreeSet::from([e.props.layer])).unwrap_or_default(),
        _ => super::manage::ask_layers(io)?.into_iter().collect(),
    };
    if ids.contains(&LayerId(0)) || ids.contains(&io.doc.tables().current_layer) {
        return Err(Stop::Fail(m!("Layer 0 and the current layer cannot be deleted")));
    }
    let names = |of: fn(&Layer) -> bool| ids.iter().map(|i| io.doc.tables().layer(*i)).filter(|l| of(l)).map(|l| l.name.clone()).collect::<Vec<_>>();
    let (names, locked) = (names(|_| true), names(|l| l.locked));
    if !locked.is_empty() {
        return Err(Stop::Fail(m!("The layer is locked: {}", locked.join(", "))));
    }
    if !io.yes(m!("Delete layer {} with all its objects?", names.join(", ")), false)? {
        return Ok(());
    }
    let n = relayer(io.doc, &ids, None);
    drop_layers(io, &ids);
    io.say(m!("Deleted {} layers and {} objects", ids.len(), n));
    Ok(())
}

fn drop_layers(io: &mut Io, ids: &BTreeSet<LayerId>) {
    let views: Vec<(Space, Id, Viewport)> = io
        .doc
        .everywhere()
        .filter_map(|(s, i, e)| if let Kind::Viewport(v) = &e.kind { v.frozen.iter().any(|l| ids.contains(l)).then(|| (s, i, (**v).clone())) } else { None })
        .collect();
    let at = io.doc.space();
    for (s, i, mut v) in views {
        v.frozen.retain(|l| !ids.contains(l));
        io.doc.switch(s);
        io.doc.set_kind(i, Kind::Viewport(Box::new(v)));
    }
    io.doc.switch(at);
    io.doc.tables_mut().layers.retain(|i, _| !ids.contains(i));
}

pub fn merge_layers(io: &mut Io) -> Res {
    let mut from = layers_of(io)?;
    let to = target_layer(io)?;
    from.remove(&to);
    if from.is_empty() {
        return Err(Stop::Fail(m!("Nothing to merge")));
    }
    if from.contains(&io.doc.tables().current_layer) {
        set_current(io.doc, to).map_err(Stop::Fail)?;
    }
    let n = relayer(io.doc, &from, Some(to));
    // Layer 0 stays, as there has to be one.
    from.remove(&LayerId(0));
    drop_layers(io, &from);
    io.say(m!("{} objects moved to layer {}", n, io.doc.tables().layer(to).name));
    Ok(())
}

/// Looks and states come back; names, new and deleted layers stay as they are.
fn restore(io: &mut Io, old: &BTreeMap<LayerId, Layer>) {
    for (i, l) in &mut io.doc.tables_mut().layers {
        if let Some(o) = old.get(i) {
            *l = Layer { name: l.name.clone(), ..o.clone() };
        }
    }
    // Another one may be current by now.
    let t = io.doc.tables_mut();
    if let Some(l) = t.layers.get_mut(&t.current_layer).filter(|l| l.frozen) {
        l.frozen = false;
        let name = l.name.clone();
        io.say(m!("The current layer cannot be frozen: {}", name));
    }
    tell_hidden(io, old.keys());
}

pub fn previous_layers(io: &mut Io) -> Res {
    let old = io.env.layers_before.take().ok_or(Stop::Fail(m!("No earlier layer settings")))?;
    restore(io, &old);
    io.say(m!("Restored the previous layer settings"));
    Ok(())
}

pub fn layer_state(io: &mut Io) -> Res {
    let ask = io.ask(Want::Key, m!("Layer state")).key("S", "Save").key("R", "Restore").key("D", "Delete").key("?", "List");
    let Input::Key(k) = ask.default("R".into()).get()?.or_key("R") else { return Ok(()) };
    let names: Vec<String> = io.doc.tables().layer_states.keys().cloned().collect();
    if k == "?" {
        io.say(m!("Layer states: {}", names.join(", ")));
        return Ok(());
    }
    let name = io.text(m!("Name of the layer state ({})", names.join(", ")), "")?.trim().to_string();
    if k == "S" {
        if name.is_empty() {
            return Err(Stop::Fail(m!("Not a valid name: {}", name)));
        }
        let now = io.doc.tables().layers.clone();
        io.doc.tables_mut().layer_states.insert(name, now);
        return Ok(());
    }
    let Some(old) = io.doc.tables().layer_states.get(&name).cloned() else { return Err(Stop::Fail(m!("No such layer state: {}", name))) };
    if k == "D" {
        io.doc.tables_mut().layer_states.remove(&name);
    } else {
        restore(io, &old);
    }
    Ok(())
}

// ---- groups ------------------------------------------------------------------

fn regroup(io: &mut Io, ids: &[Id], group: Option<u32>) {
    for i in ids {
        if let Some(e) = io.doc.get(*i).cloned() {
            io.doc.replace(*i, Entity { props: Props { group, ..e.props.clone() }, kind: e.kind.clone() });
        }
    }
}

pub fn group(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    if ids.len() < 2 {
        return Err(Stop::Fail(m!("A group needs two objects")));
    }
    let n = io.doc.new_group();
    regroup(io, &ids, Some(n));
    io.say(m!("Grouped {} objects", ids.len()));
    io.leave_selected(ids);
    Ok(())
}

pub fn ungroup(io: &mut Io) -> Res {
    let ids = io.select(m!("Select group"))?;
    let of: BTreeSet<u32> = ids.iter().filter_map(|i| io.doc.get(*i)?.props.group).collect();
    if of.is_empty() {
        return Err(Stop::Fail(m!("No group was selected")));
    }
    let all: Vec<Id> = io.doc.iter().filter(|(_, e)| e.props.group.is_some_and(|g| of.contains(&g))).map(|x| x.0).collect();
    regroup(io, &all, None);
    io.say(m!("Ungrouped {}", of.len()));
    Ok(())
}

// ---- blocks ------------------------------------------------------------------

/// A text that asks for its value once it is in a block.
pub fn attribute(io: &mut Io) -> Res {
    let tag = io.text(m!("Attribute tag"), "")?.trim().to_uppercase();
    if tag.is_empty() || tag.contains(char::is_whitespace) {
        return Err(Stop::Fail(m!("Not a valid name: {}", tag)));
    }
    let value = io.text(m!("Default value"), "")?;
    let (mut h, mut v) = (HAlign::Left, VAlign::Baseline);
    let p = loop {
        match io.ask(Want::Point, m!("Specify start point of text")).key("J", "Justify").get()? {
            Input::Point(p) => break p,
            _ => (h, v) = super::annotate::ask_justify(io)?,
        }
    };
    let s = io.doc.settings();
    let height = positive(io.num(m!("Specify height"), s.text_height * s.scale)?)?;
    let rotation = io.angle(m!("Specify rotation angle of text"), 0.0, Some(p))?;
    let content = if value.is_empty() { tag.clone() } else { value };
    io.doc.add(Kind::Text(Text { halign: h, valign: v, rotation, tag: Some(tag.into()), ..Text::new(p, height, content) }));
    Ok(())
}

pub fn replace_block(io: &mut Io) -> Res {
    // No block can have that name.
    let old = block_name_or(io, "*")?;
    let only = if old == "*" { Some(io.select(m!("Select objects"))?) } else { None };
    let new = block_name(io)?;
    let insert = |i: Id| io.doc.get(i).filter(|e| io.doc.is_editable(i, e)).and_then(|e| if let Kind::Insert(x) = &e.kind { Some((i, x.clone())) } else { None });
    let ids: Vec<(Id, Insert)> = match only {
        Some(v) => v.into_iter().filter_map(insert).filter(|x| *x.1.block != *new).collect(),
        None => io.doc.iter().filter_map(|(i, _)| insert(i)).filter(|x| *x.1.block == *old).collect(),
    };
    let inside = io.doc.tables().blocks.get(new.as_str()).is_some_and(|b| b.entities.iter().any(|e| matches!(&e.kind, Kind::Insert(i) if ids.iter().any(|x| x.1.block == i.block))));
    if old == new || inside {
        return Err(Stop::Fail(m!("The block must be another one")));
    }
    for (i, x) in &ids {
        io.doc.set_kind(*i, Kind::Insert(Insert { block: new.as_str().into(), ..x.clone() }));
    }
    io.say(m!("Changed {}", ids.len()));
    Ok(())
}

pub fn count(io: &mut Io) -> Res {
    let ids: Vec<Id> = match io.ask(Want::Select, m!("Select objects (Enter: all)")).enter().get()? {
        Input::Ids(v) if !v.is_empty() => v,
        _ => io.doc.iter().filter(|(i, e)| io.doc.is_visible(*i, e)).map(|x| x.0).collect(),
    };
    let mut n: BTreeMap<String, usize> = BTreeMap::new();
    for i in ids {
        if let Some(Kind::Insert(x)) = io.doc.get(i).map(|e| &e.kind) {
            *n.entry(x.block.to_string()).or_default() += 1;
        }
    }
    if n.is_empty() {
        return Err(Stop::Fail(m!("The drawing has no blocks")));
    }
    for (b, n) in n {
        io.say(m!("{} × {}", b, n));
    }
    Ok(())
}

pub fn rename(io: &mut Io) -> Res {
    let what = io.ask(Want::Key, m!("Enter object type")).key("B", "Block").key("LA", "Layer").key("S", "Layer state").get()?;
    let fresh = |s: String, taken: bool| {
        let s = s.trim().to_string();
        if s.is_empty() || s.starts_with('*') { Err(Stop::Fail(m!("Not a valid name: {}", s))) } else if taken { Err(Stop::Fail(m!("The name is taken: {}", s))) } else { Ok(s) }
    };
    match what {
        Input::Key("B") => {
            let old = block_name(io)?;
            let new = io.text(m!("Enter new name"), "")?;
            let taken = io.doc.tables().blocks.keys().any(|k| k.eq_ignore_ascii_case(new.trim()) && !k.eq_ignore_ascii_case(&old));
            let new = fresh(new, taken)?;
            rename_block(io.doc, &old, &new);
            io.env.block = new;
        }
        Input::Key("LA") => {
            let id = ask_layer(io)?;
            let s = super::manage::new_name(io)?;
            super::manage::with(io, &[id], |l| l.name = s.clone());
        }
        _ => {
            let names: Vec<String> = io.doc.tables().layer_states.keys().cloned().collect();
            let old = io.text(m!("Name of the layer state ({})", names.join(", ")), "")?;
            let new = io.text(m!("Enter new name"), "")?;
            let taken = io.doc.tables().layer_states.contains_key(new.trim());
            let new = fresh(new, taken)?;
            let Some(l) = io.doc.tables().layer_states.get(&old).cloned() else { return Err(Stop::Fail(m!("No such layer state: {}", old))) };
            let t = io.doc.tables_mut();
            t.layer_states.remove(&old);
            t.layer_states.insert(new, l);
        }
    }
    Ok(())
}

fn rename_block(doc: &mut Document, old: &str, new: &str) {
    let name: Arc<str> = new.into();
    let of = |e: &Entity| matches!(&e.kind, Kind::Insert(i) if *i.block == *old);
    let fix = |e: &Entity| match &e.kind {
        Kind::Insert(i) => Entity { props: e.props.clone(), kind: Kind::Insert(Insert { block: name.clone(), ..i.clone() }) },
        _ => e.clone(),
    };
    let t = doc.tables_mut();
    if let Some(b) = t.blocks.remove(old) {
        t.blocks.insert(name.clone(), b);
    }
    for b in t.blocks.values_mut().filter(|b| b.entities.iter().any(of)) {
        Arc::make_mut(b).entities.iter_mut().for_each(|e| *e = fix(e));
    }
    let at = doc.space();
    for s in doc.all_spaces() {
        doc.switch(s);
        let all: Vec<(Id, Entity)> = doc.iter().filter(|(_, e)| of(e)).map(|(i, e)| (i, fix(e))).collect();
        all.into_iter().for_each(|(i, e)| doc.replace(i, e));
    }
    doc.switch(at);
}

/// A block or objects as a drawing of their own.
pub fn write_block(io: &mut Io) -> Res {
    let path = io.text(m!("File name"), "")?;
    if path.trim().is_empty() {
        return Err(Stop::Fail(m!("Not a valid name: {}", path)));
    }
    let a = io.ask(Want::Key, m!("Write")).key("B", "Block").key("O", "Objects").default("O".into()).get()?;
    let c = if a == Input::Key("B") {
        let name = block_name(io)?;
        let Some(b) = io.doc.tables().blocks.get(name.as_str()).cloned() else { return Ok(()) };
        Clip { base: b.base, ..clip_of(io.doc, b.entities.clone()) }
    } else {
        let base = io.point(m!("Specify base point"))?;
        let ids = io.select(m!("Select objects"))?;
        Clip { base, ..clip(io.doc, &ids) }
    };
    io.request(Request::Write(path, Arc::new(c)));
    Ok(())
}

pub fn compare(io: &mut Io) -> Res {
    let path = io.text(m!("File name"), "")?;
    if path.trim().is_empty() {
        return Err(Stop::Fail(m!("Not a valid name: {}", path)));
    }
    io.request(Request::Compare(path));
    Ok(())
}

pub fn attach(io: &mut Io) -> Res {
    let (path, p) = file_at(io)?;
    let k = io.num(m!("Specify scale factor"), 1.0)?;
    io.request(Request::Attach(path, p, positive(k)?));
    Ok(())
}

pub fn attach_image(io: &mut Io) -> Res {
    let (path, p) = file_at(io)?;
    // The height follows from the picture.
    let w = io.ask(Want::Num, m!("Specify width")).base(p).num(0.0)?;
    io.request(Request::Image(path, p, positive(w)?));
    Ok(())
}

fn file_at(io: &mut Io) -> Res<(String, Vec2)> {
    let path = io.text(m!("File name"), "")?;
    if path.trim().is_empty() {
        return Err(Stop::Fail(m!("Not a valid name: {}", path)));
    }
    Ok((path, io.point(m!("Specify insertion point"))?))
}

// ---- views and measuring -----------------------------------------------------

pub fn view(io: &mut Io) -> Res {
    let ask = io.ask(Want::Key, m!("View")).key("W", "Window").key("R", "Restore").key("D", "Delete").key("?", "List");
    let Input::Key(k) = ask.default("R".into()).get()?.or_key("R") else { return Ok(()) };
    let names: Vec<String> = io.doc.tables().views.keys().cloned().collect();
    if k == "?" {
        io.say(m!("Views: {}", names.join(", ")));
        return Ok(());
    }
    let name = io.text(m!("View name ({})", names.join(", ")), "")?.trim().to_string();
    if k == "W" {
        if name.is_empty() {
            return Err(Stop::Fail(m!("Not a valid name: {}", name)));
        }
        let a = io.point(m!("Specify first corner"))?;
        let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
        io.doc.tables_mut().views.insert(name, BBox::new(a, b));
        return Ok(());
    }
    let Some(b) = io.doc.tables().views.get(&name).copied() else { return Err(Stop::Fail(m!("No such view: {}", name))) };
    if k == "D" {
        io.doc.tables_mut().views.remove(&name);
    } else {
        io.request(Request::ZoomWindow(b));
    }
    Ok(())
}

pub fn measure(io: &mut Io) -> Res {
    let ask = io.ask(Want::Key, m!("Enter an option")).key("D", "Distance").key("R", "Radius").key("A", "Angle").key("AR", "Area");
    match ask.default("D".into()).get()? {
        Input::Key("R") => {
            let (_, r, _) = super::annotate::pick_circle(io)?;
            io.say(m!("Radius {}, diameter {}", input::fmt(r), input::fmt(r * 2.0)));
        }
        Input::Key("A") => {
            let v = io.point(m!("Specify angle vertex point"))?;
            let a = io.point_from(m!("Specify angle start point"), v)?;
            let b = io.point_from(m!("Specify angle end point"), v)?;
            let t = geom::signed_angle((b - v).angle() - (a - v).angle()).abs();
            io.say(m!("Angle {}°", input::fmt(t.to_degrees())));
        }
        Input::Key("AR") => return super::manage::area(io),
        _ => return super::manage::dist(io),
    }
    Ok(())
}

/// Of areas, about the axes of the drawing.
pub fn mass(io: &mut Io) -> Res {
    let ids = io.select(m!("Select closed objects"))?;
    let (mut area, mut sx, mut sy, mut xx, mut yy, mut len) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for i in ids {
        let Some(e) = io.doc.get(i).filter(|e| e.kind.is_closed()) else { continue };
        let c = e.kind.curves();
        len += c.iter().map(|c| c.length()).sum::<f64>();
        let p: Vec<Vec2> = c.iter().flat_map(|c| { let mut p = c.flatten(c.length() * 1e-7); p.pop(); p }).collect();
        // Near the shape, so that far from the origin no digits are lost.
        let Some(o) = p.first().copied() else { continue };
        let (mut a, mut mx, mut my, mut ix, mut iy) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, u) in p.iter().enumerate() {
            let (u, v) = (*u - o, p[(i + 1) % p.len()] - o);
            let k = u.cross(v);
            a += k / 2.0;
            mx += k * (u.x + v.x) / 6.0;
            my += k * (u.y + v.y) / 6.0;
            ix += k * (u.y * u.y + u.y * v.y + v.y * v.y) / 12.0;
            iy += k * (u.x * u.x + u.x * v.x + v.x * v.x) / 12.0;
        }
        let s = a.signum();
        let (a, mx, my, ix, iy) = (a * s, mx * s, my * s, ix * s, iy * s);
        area += a;
        (sx, sy) = (sx + mx + a * o.x, sy + my + a * o.y);
        xx += ix + 2.0 * o.y * my + a * o.y * o.y;
        yy += iy + 2.0 * o.x * mx + a * o.x * o.x;
    }
    if area <= 0.0 {
        return Err(Stop::Fail(m!("Nothing closed was selected")));
    }
    let c = vec2(sx / area, sy / area);
    let round = |v: f64| input::fmt((v * 100.0).round() / 100.0);
    io.say(m!("Area {}, perimeter {}", round(area), round(len)));
    io.say(m!("Centroid X {}, Y {}", round(c.x), round(c.y)));
    io.say(m!("Moments of inertia about the centroid: X {}, Y {}", round(xx - area * c.y * c.y), round(yy - area * c.x * c.x)));
    Ok(())
}
