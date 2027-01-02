//! Choosing objects, and layers by pointing at objects.
use super::manage::{ask_color, ask_layer, ask_linetype, ask_weight};
use crate::filter::{self, Filter, KINDS};
use crate::find::{self, Search};
use crate::io::*;
use crate::m;
use shaku_core::*;
use std::collections::BTreeSet;

fn leave(io: &mut Io, ids: Vec<Id>) -> Res {
    if ids.is_empty() {
        return Err(Stop::Fail(m!("Nothing there")));
    }
    io.say(filter::selected(ids.len()));
    io.leave_selected(ids);
    io.chosen = true;
    Ok(())
}

pub fn select(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    leave(io, ids)
}

pub fn all(io: &mut Io) -> Res {
    let ids = io.doc.iter().filter(|(i, e)| io.doc.is_editable(*i, e)).map(|x| x.0).collect();
    leave(io, ids)
}

pub fn similar(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects to find similar ones"))?;
    let all = filter::similar(io.doc, ids);
    leave(io, all)
}

pub fn invert(io: &mut Io) -> Res {
    let ids: BTreeSet<Id> = io.select(m!("Select objects"))?.into_iter().collect();
    let all = filter::others(io.doc, &ids);
    leave(io, all)
}

pub fn quick(io: &mut Io) -> Res {
    let mut f = Filter::default();
    loop {
        let a = io
            .ask(Want::Key, m!("Condition (Enter to select)"))
            .key("K", "Type")
            .key("LA", "Layer")
            .key("C", "Color")
            .key("LT", "Linetype")
            .key("W", "Lineweight")
            .key("H", "Text height")
            .key("B", "Block")
            .enter()
            .undo()
            .get()?;
        let Input::Key(k) = a else { break };
        match k {
            "K" => {
                let names: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
                let s = io.text(m!("Type ({})", names.join(", ")), "LINE")?;
                for w in s.split(',').map(str::trim) {
                    match KINDS.iter().position(|k| k.0.eq_ignore_ascii_case(w)) {
                        Some(i) => f.kinds.push(i),
                        None => return Err(Stop::Fail(m!("Unknown type: {}", w))),
                    }
                }
            }
            "LA" => f.layer = Some(ask_layer(io)?),
            "C" => f.color = Some(ask_color(io, Color::ByLayer)?),
            "LT" => f.linetype = Some(ask_linetype(io)?),
            "W" => f.weight = Some(ask_weight(io)?),
            "H" => f.height = Some(io.num(m!("Text height"), 3.0)?),
            _ => f.block = Some(io.text(m!("Block name"), "")?),
        }
    }
    if f == Filter::default() {
        return Err(Stop::Fail(m!("Give at least one condition")));
    }
    let ids = f.find(io.doc);
    leave(io, ids)
}

/// In the window there is a panel for this; here for scripts.
pub fn find_text(io: &mut Io) -> Res {
    let s = Search { what: io.text(m!("Text to find"), "")?, exact: true };
    if s.what.is_empty() {
        return Err(Stop::Fail(m!("Nothing to look for")));
    }
    let found = find::find(io.doc, &s, None);
    let with = io.text(m!("Replace with (Enter to select only)"), "")?;
    if !with.is_empty() {
        let n = find::replace(io.doc, &s, &with, &found.hits);
        io.say(m!("Replaced in {} places", n));
    } else if found.hits.is_empty() {
        io.say(m!("Nothing found"));
    }
    if found.locked + found.blocks > 0 {
        io.say(m!("Not changed: {} on locked or hidden layers, {} inside blocks", found.locked, found.blocks));
    }
    let ids: BTreeSet<Id> = found.hits.iter().map(|h| h.id).collect();
    if with.is_empty() && !ids.is_empty() {
        return leave(io, ids.into_iter().collect());
    }
    Ok(())
}

// ---- layers of the objects pointed at ----------------------------------------------

pub fn layers_of(io: &mut Io) -> Res<BTreeSet<LayerId>> {
    let ids = io.select(m!("Select objects on the layers"))?;
    Ok(ids.iter().filter_map(|i| io.doc.get(*i)).map(|e| e.props.layer).collect())
}

// ---- single objects, for now ---------------------------------------------------------

fn put_away(io: &mut Io, ids: Vec<Id>) {
    io.doc.tables_mut().hidden.extend(ids);
    io.say(m!("{} objects are hidden. UNISOLATEOBJECTS shows them again.", io.doc.tables().hidden.len()));
}

pub fn isolate_objects(io: &mut Io) -> Res {
    let keep: BTreeSet<Id> = io.select(m!("Select objects"))?.into_iter().collect();
    let rest = io.doc.iter().filter(|(i, e)| !keep.contains(i) && io.doc.is_visible(*i, e)).map(|x| x.0).collect();
    put_away(io, rest);
    Ok(())
}

pub fn hide_objects(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    put_away(io, ids);
    Ok(())
}

pub fn show_objects(io: &mut Io) -> Res {
    if io.doc.tables().hidden.is_empty() {
        return Err(Stop::Fail(m!("No objects are hidden")));
    }
    io.doc.tables_mut().hidden.clear();
    Ok(())
}

// ---- layers of the objects pointed at, one after another -----------------------------

/// Hide all other layers.
pub fn isolate(io: &mut Io) -> Res {
    let keep = layers_of(io)?;
    let t = io.doc.tables_mut();
    let hide: Vec<LayerId> = t.layers.iter().filter(|(i, l)| l.visible && !keep.contains(i)).map(|(i, _)| *i).collect();
    for i in &hide {
        t.layers.get_mut(i).expect("just listed").visible = false;
    }
    if let (false, Some(first)) = (keep.contains(&t.current_layer), keep.first()) {
        super::manage::set_current(io.doc, *first).map_err(Stop::Fail)?;
    }
    io.say(m!("Hid {} layers. LAYUNISO shows them again.", hide.len()));
    // Twice in a row: all of them come back.
    io.env.isolated.extend(hide);
    Ok(())
}

pub fn unisolate(io: &mut Io) -> Res {
    let list = std::mem::take(&mut io.env.isolated);
    if list.is_empty() {
        return Err(Stop::Fail(m!("No layers were hidden with LAYISO")));
    }
    let t = io.doc.tables_mut();
    for i in list {
        if let Some(l) = t.layers.get_mut(&i) {
            l.visible = true;
        }
    }
    Ok(())
}

pub fn hide(io: &mut Io) -> Res {
    let ids = layers_of(io)?;
    let t = io.doc.tables_mut();
    ids.iter().filter_map(|i| t.layers.get_mut(i).map(|l| l.visible = false)).count();
    super::manage::tell_hidden(io, &ids);
    Ok(())
}

pub fn freeze(io: &mut Io) -> Res {
    let ids = layers_of(io)?;
    super::manage::freeze(io, ids.into_iter().collect())
}

pub fn lock(io: &mut Io) -> Res {
    let ids = layers_of(io)?;
    let t = io.doc.tables_mut();
    ids.iter().filter_map(|i| t.layers.get_mut(i).map(|l| l.locked = true)).count();
    Ok(())
}

pub fn unlock(io: &mut Io) -> Res {
    let (id, _) = io.ask(Want::Pick, m!("Select object on the layer to unlock")).locked().pick()?;
    let layer = io.doc.get(id).map(|e| e.props.layer);
    if let Some(l) = layer.and_then(|l| io.doc.tables_mut().layers.get_mut(&l)) {
        l.locked = false;
    }
    Ok(())
}

pub fn make_current(io: &mut Io) -> Res {
    let (id, _) = io.ask(Want::Pick, m!("Select object whose layer will become current")).locked().pick()?;
    if let Some(l) = io.doc.get(id).map(|e| e.props.layer) {
        super::manage::set_current(io.doc, l).map_err(Stop::Fail)?;
        io.say(m!("Current layer: {}", io.doc.tables().layer(l).name));
    }
    Ok(())
}
