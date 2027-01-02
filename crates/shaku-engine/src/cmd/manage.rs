use super::draw::positive;
use crate::io::*;
use crate::{Request, i18n, input, m};
use shaku_core::*;
use std::sync::Arc;

// ---- asking for properties ------------------------------------------------

pub fn ask_color(io: &mut Io, default: Color) -> Res<Color> {
    let s = io.text(m!("Color (1-255, name, #rrggbb, BYLAYER)"), &input::color_name(default))?;
    color_named(&s)
}

pub fn color_named(s: &str) -> Res<Color> {
    input::color(s).ok_or_else(|| Stop::Fail(m!("Unknown color: {}", s)))
}

pub fn ask_layer(io: &mut Io) -> Res<LayerId> {
    let s = io.text(m!("Layer name"), &io.doc.tables().layer(io.doc.tables().current_layer).name.clone())?;
    layer_named(io, &s)
}

pub fn layer_named(io: &Io, s: &str) -> Res<LayerId> {
    io.doc.tables().layer_by_name(s).ok_or_else(|| Stop::Fail(m!("No such layer: {}", s)))
}

pub fn ask_linetype(io: &mut Io) -> Res<LinetypeRef> {
    let s = io.text(linetypes(io), "BYLAYER")?;
    linetype_named(io, &s)
}

pub fn linetypes(io: &Io) -> i18n::Msg {
    let names: Vec<String> = io.doc.tables().linetypes.iter().map(|l| l.name.to_string()).collect();
    m!("Linetype (BYLAYER, {})", names.join(", "))
}

pub fn linetype_named(io: &Io, s: &str) -> Res<LinetypeRef> {
    if s.eq_ignore_ascii_case("BYLAYER") {
        return Ok(LinetypeRef::ByLayer);
    }
    let l = io.doc.tables().linetype(s).ok_or_else(|| Stop::Fail(m!("Unknown linetype: {}", s)))?;
    Ok(LinetypeRef::Named(l.name.clone()))
}

pub fn ask_weight(io: &mut Io) -> Res<Option<u16>> {
    let s = io.text(m!("Lineweight in mm (0-2.11, BYLAYER)"), "BYLAYER")?;
    weight_named(&s)
}

pub fn weight_named(s: &str) -> Res<Option<u16>> {
    if s.eq_ignore_ascii_case("BYLAYER") {
        return Ok(None);
    }
    match input::number(&input::normalize(s)) {
        Some(v) if (0.0..=2.11).contains(&v) => Ok(Some((v * 100.0).round() as u16)),
        _ => Err(Stop::Fail(m!("Not a number: {}", s))),
    }
}

// ---- layers ------------------------------------------------------------------

pub fn layer(io: &mut Io) -> Res {
    loop {
        let now = io.doc.tables().layer(io.doc.tables().current_layer).name.clone();
        let a = io
            .ask(Want::Key, m!("Layer (current: {})", now))
            .key("M", "Make")
            .key("S", "Set current")
            .key("N", "New")
            .key("R", "Rename")
            .key("ON", "On")
            .key("OFF", "Off")
            .key("C", "Color")
            .key("LT", "Linetype")
            .key("LW", "Lineweight")
            .key("LO", "Lock")
            .key("U", "Unlock")
            .key("DEL", "Delete")
            .key("F", "Freeze")
            .key("T", "Thaw")
            .quiet(&["L", "UN"])
            .enter()
            .get()?;
        let Input::Key(k) = a else { return Ok(()) };
        match k {
            "M" | "N" => {
                let s = io.text(m!("New layer name"), "")?;
                for s in if k == "N" { s.split(',').collect() } else { vec![&s[..]] } {
                    let s = layer_name(s)?;
                    // One that is there is as good: loops and later scripts may say it again.
                    let old = io.doc.tables().layer_by_name(&s);
                    let id = old.unwrap_or_else(|| io.doc.tables_mut().add_layer(Layer::new(s)));
                    if k == "M" {
                        set_current(io.doc, id).map_err(Stop::Fail)?;
                    }
                }
            }
            "S" => {
                let id = ask_layer(io)?;
                set_current(io.doc, id).map_err(Stop::Fail)?;
            }
            "R" => {
                let id = ask_layer(io)?;
                let s = new_name(io)?;
                with(io, &[id], |l| l.name = s.clone());
            }
            "DEL" => {
                for id in ask_layers(io)? {
                    delete_layer(io.doc, id).map_err(Stop::Fail)?;
                }
            }
            // The value first, then the layers.
            "C" => {
                let s = io.text(m!("Color (1-255, name, #rrggbb, BYLAYER)"), "7")?;
                // `-1` is color 1 and turns the layers off.
                let s = input::normalize(&s);
                let on = !s.starts_with('-');
                let c = color_named(s.strip_prefix('-').unwrap_or(&s))?;
                if matches!(c, Color::ByLayer | Color::ByBlock) {
                    return Err(Stop::Fail(m!("A layer needs a color of its own")));
                }
                let ids = ask_layers(io)?;
                with(io, &ids, |l| (l.color, l.visible) = (c, on));
                tell_hidden(io, &ids);
            }
            "LT" | "L" => {
                let LinetypeRef::Named(n) = ask_linetype(io)? else { return Err(Stop::Fail(m!("Unknown linetype: {}", "BYLAYER"))) };
                let ids = ask_layers(io)?;
                with(io, &ids, |l| l.linetype = n.clone());
            }
            "LW" => {
                let w = ask_weight(io)?;
                let ids = ask_layers(io)?;
                with(io, &ids, |l| l.weight = w);
            }
            "ON" | "OFF" => {
                let ids = ask_layers(io)?;
                with(io, &ids, |l| l.visible = k == "ON");
                tell_hidden(io, &ids);
            }
            "F" => {
                let ids = ask_layers(io)?;
                freeze(io, ids)?;
            }
            "T" => {
                let ids = ask_layers(io)?;
                with(io, &ids, |l| l.frozen = false);
            }
            _ => {
                let ids = ask_layers(io)?;
                with(io, &ids, |l| l.locked = k == "LO");
            }
        }
        io.keep();
    }
}

/// New objects have to be seen: a layer that is off goes on, and a frozen one was put away on purpose.
pub fn set_current(doc: &mut Document, id: LayerId) -> Result<(), i18n::Msg> {
    if doc.tables().layer(id).frozen {
        return Err(m!("A frozen layer cannot be made current: {}", doc.tables().layer(id).name));
    }
    let t = doc.tables_mut();
    t.current_layer = id;
    if let Some(l) = t.layers.get_mut(&id) {
        l.visible = true;
    }
    Ok(())
}

/// One may turn the current layer off, but what is drawn next cannot be seen.
pub fn tell_hidden<'a>(io: &mut Io, changed: impl IntoIterator<Item = &'a LayerId>) {
    let t = io.doc.tables();
    if changed.into_iter().any(|i| *i == t.current_layer) && !t.layer(t.current_layer).visible {
        io.say(m!("The current layer is hidden now"));
    }
}

/// All but the current one.
pub fn freeze(io: &mut Io, mut ids: Vec<LayerId>) -> Res {
    let t = io.doc.tables();
    let cur = t.current_layer;
    if ids.contains(&cur) {
        let no = m!("The current layer cannot be frozen: {}", t.layer(cur).name);
        ids.retain(|i| *i != cur);
        if ids.is_empty() {
            return Err(Stop::Fail(no));
        }
        io.say(no);
    }
    with(io, &ids, |l| l.frozen = true);
    Ok(())
}

pub fn with(io: &mut Io, ids: &[LayerId], f: impl Fn(&mut Layer)) {
    for id in ids {
        if let Some(l) = io.doc.tables_mut().layers.get_mut(id) {
            f(l);
        }
    }
}

/// `walls`, `walls,doors` or `*`; Enter is the current one.
pub fn ask_layers(io: &mut Io) -> Res<Vec<LayerId>> {
    let t = io.doc.tables();
    let s = io.text(m!("Layer name"), &t.layer(t.current_layer).name.clone())?;
    let t = io.doc.tables();
    if s == "*" {
        return Ok(t.layers.keys().copied().collect());
    }
    // A comma may be part of a name.
    if let Some(id) = t.layer_by_name(&s) {
        return Ok(vec![id]);
    }
    s.split(',').map(|s| t.layer_by_name(s.trim()).ok_or_else(|| Stop::Fail(m!("No such layer: {}", s)))).collect()
}

fn layer_name(s: &str) -> Res<String> {
    let s = s.trim().to_string();
    if s.is_empty() || s.contains(['<', '>', '/', '\\', '"', ':', ';', '?', '*', '|', '=', '`']) {
        return Err(Stop::Fail(m!("Not a valid name: {}", s)));
    }
    Ok(s)
}

pub fn new_name(io: &mut Io) -> Res<String> {
    let s = layer_name(&io.text(m!("New layer name"), "")?)?;
    if io.doc.tables().layer_by_name(&s).is_some() {
        return Err(Stop::Fail(m!("The name is taken: {}", s)));
    }
    Ok(s)
}

/// Layers in use, the current one and layer 0 have to stay.
pub fn delete_layer(doc: &mut Document, id: LayerId) -> Result<(), i18n::Msg> {
    let t = doc.tables();
    // A viewport that hides the layer would hide the next one to get its number.
    let needs = |e: &Entity| e.props.layer == id || matches!(&e.kind, Kind::Viewport(v) if v.frozen.contains(&id));
    let used = doc.everywhere().any(|(_, _, e)| needs(e)) || t.blocks.values().any(|b| b.entities.iter().any(|e| e.props.layer == id));
    if used || t.current_layer == id || id == LayerId(0) {
        return Err(m!("The layer is in use"));
    }
    doc.tables_mut().layers.remove(&id);
    Ok(())
}

pub fn color(io: &mut Io) -> Res {
    let c = ask_color(io, io.doc.tables().current.color)?;
    io.doc.tables_mut().current.color = c;
    Ok(())
}
pub fn linetype(io: &mut Io) -> Res {
    let l = ask_linetype(io)?;
    io.doc.tables_mut().current.linetype = l;
    Ok(())
}
pub fn lweight(io: &mut Io) -> Res {
    let w = ask_weight(io)?;
    io.doc.tables_mut().current.weight = w;
    Ok(())
}

// ---- blocks ------------------------------------------------------------------

pub fn block(io: &mut Io) -> Res {
    let name = io.text(m!("Block name"), "")?.trim().to_string();
    if name.is_empty() || name.starts_with('*') {
        return Err(Stop::Fail(m!("Not a valid name: {}", name)));
    }
    if io.doc.tables().blocks.keys().any(|k| k.eq_ignore_ascii_case(&name)) {
        return Err(Stop::Fail(m!("The name is taken: {}", name)));
    }
    let base = io.point(m!("Specify base point"))?;
    let ids = io.select(m!("Select objects"))?;
    let mut entities: Vec<Entity> = ids.iter().filter_map(|i| io.doc.get(*i).map(|e| (**e).clone())).collect();
    entities.iter_mut().for_each(|e| e.props.group = None);
    if entities.iter().any(super::layout::is_viewport) {
        return Err(Stop::Fail(m!("Viewports lie on a layout. Make one with LAYOUT and go there")));
    }
    let (tagged, entities): (Vec<Entity>, Vec<Entity>) = entities.into_iter().partition(|e| matches!(&e.kind, Kind::Text(t) if t.tag.is_some()));
    let attdefs = tagged.into_iter().filter_map(|e| if let Kind::Text(t) = e.kind { Some(AttDef { tag: t.tag.as_deref()?.into(), text: Text { tag: None, ..t } }) } else { None }).collect();
    let b = Block { base, entities, attdefs, ..Block::default() };
    io.doc.tables_mut().blocks.insert(name.as_str().into(), Arc::new(b));
    ids.iter().for_each(|i| io.doc.remove(*i));
    io.doc.add(Kind::Insert(Insert::new(name.as_str(), base)));
    io.env.block = name;
    Ok(())
}

/// Name of a block of the drawing.
pub fn block_name(io: &mut Io) -> Res<String> {
    block_name_or(io, "")
}
/// Or this word, which is no name.
pub fn block_name_or(io: &mut Io, word: &str) -> Res<String> {
    let list: Vec<String> = io.doc.tables().blocks.keys().filter(|k| !k.starts_with('*')).map(|k| k.to_string()).collect();
    if list.is_empty() {
        return Err(Stop::Fail(m!("The drawing has no blocks")));
    }
    let default = if list.contains(&io.env.block) { io.env.block.clone() } else { list[0].clone() };
    let name = io.text(m!("Block name ({})", list.iter().take(12).cloned().collect::<Vec<_>>().join(", ")), &default)?;
    if !word.is_empty() && name.trim() == word {
        return Ok(word.into());
    }
    let Some(name) = list.into_iter().find(|k| k.eq_ignore_ascii_case(name.trim())) else {
        return Err(Stop::Fail(m!("No such block: {}", name)));
    };
    io.env.block = name.clone();
    Ok(name)
}

pub fn insert(io: &mut Io) -> Res {
    let name = block_name(io)?;
    let (mut scale, mut turn) = (None, None);
    let pos = loop {
        match io.ask(Want::Point, m!("Specify insertion point")).key("S", "Scale").key("R", "Rotation").get()? {
            Input::Point(p) => break p,
            Input::Key("S") => scale = Some(io.num(m!("Specify scale factor"), 1.0)?),
            _ => turn = Some(io.angle(m!("Specify rotation angle"), 0.0, None)?),
        }
    };
    let ins = |sx, sy, rotation| Kind::Insert(Insert { sx, sy, rotation, ..Insert::new(name.as_str(), pos) });
    let id = io.doc.add(ins(scale.unwrap_or(1.0), scale.unwrap_or(1.0), turn.unwrap_or(0.0)));
    let (x, y) = match scale {
        Some(k) => (k, k),
        None => {
            let x = io.ask(Want::Num, m!("Specify X scale factor")).default("1".into()).still().num(1.0)?;
            (x, io.ask(Want::Num, m!("Specify Y scale factor")).default(input::fmt(x)).still().num(x)?)
        }
    };
    if x == 0.0 || y == 0.0 {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    io.doc.set_kind(id, ins(x, y, turn.unwrap_or(0.0)));
    if turn.is_none() {
        let a = io.angle(m!("Specify rotation angle"), 0.0, Some(pos))?;
        io.doc.set_kind(id, ins(x, y, a));
    }
    Ok(())
}

pub fn purge(io: &mut Io) -> Res {
    let mut blocks = 0;
    // Removing one block may free those inside it.
    loop {
        let d = &io.doc;
        let mut used = std::collections::HashSet::new();
        let inner = d.tables().blocks.values().flat_map(|b| b.entities.iter());
        for e in d.everywhere().map(|(_, _, e)| &**e).chain(inner) {
            if let Kind::Insert(i) = &e.kind {
                used.insert(i.block.clone());
            }
        }
        let dead: Vec<Arc<str>> = d.tables().blocks.keys().filter(|k| !used.contains(*k)).cloned().collect();
        if dead.is_empty() {
            break;
        }
        blocks += dead.len();
        let t = io.doc.tables_mut();
        dead.iter().for_each(|k| {
            t.blocks.remove(k);
        });
    }
    let all: Vec<LayerId> = io.doc.tables().layers.keys().copied().collect();
    let layers = all.into_iter().filter(|i| delete_layer(io.doc, *i).is_ok()).count();
    io.say(m!("Removed {} blocks and {} layers", blocks, layers));
    Ok(())
}

// ---- drawing settings -----------------------------------------------------------

pub fn drawing_scale(io: &mut Io) -> Res {
    if io.doc.space() != MODEL {
        return Err(Stop::Fail(m!("A layout is always 1:1. The scale is that of its viewports")));
    }
    let old = io.doc.settings().scale;
    let s = positive(io.num(m!("Scale 1:n, enter n"), old)?)?;
    io.doc.tables_mut().settings.scale = s;
    // Layer groups follow, and existing dimensions keep the drawing consistent.
    for g in &mut io.doc.tables_mut().settings.groups {
        if g.scale == old {
            g.scale = s;
        }
    }
    let dims: Vec<Id> = io.doc.iter().filter(|(_, e)| matches!(&e.kind, Kind::Dimension(d) if d.style.scale == old)).map(|(i, _)| i).collect();
    for i in dims {
        if let Some(Kind::Dimension(d)) = io.doc.get(i).map(|e| e.kind.clone()) {
            let mut d = *d;
            d.style.scale = s;
            io.doc.set_kind(i, Kind::Dimension(Box::new(d)));
        }
    }
    // Texts belong to the drawing like lines do; nobody can tell which of them are captions.
    let texts = io.doc.iter().filter(|(_, e)| matches!(e.kind, Kind::Text(_))).count();
    if s != old && texts > 0 {
        io.say(m!("{} texts keep their height. SCALE or the properties change it.", texts));
    }
    Ok(())
}

pub const PAPERS: [(&str, f64, f64); 5] =
    [("A0", 1189.0, 841.0), ("A1", 841.0, 594.0), ("A2", 594.0, 420.0), ("A3", 420.0, 297.0), ("A4", 297.0, 210.0)];

pub fn paper(io: &mut Io) -> Res {
    let (w, h) = io.doc.settings().paper;
    let now = PAPERS.iter().find(|p| (p.1, p.2) == (w, h)).map_or_else(|| format!("{},{}", input::fmt(w), input::fmt(h)), |p| p.0.into());
    let s = input::normalize(&io.text(m!("Paper size (A0-A4, A4V for portrait, or width,height)"), &now)?).to_uppercase();
    let (name, portrait) = s.strip_suffix('V').map_or((s.as_str(), false), |n| (n, true));
    let size = match PAPERS.iter().find(|p| p.0 == name) {
        Some(p) if portrait => (p.2, p.1),
        Some(p) => (p.1, p.2),
        None => match input::point(&s, None) {
            Some(p) if p.x >= 10.0 && p.y >= 10.0 && p.x <= 10_000.0 && p.y <= 10_000.0 => (p.x, p.y),
            _ => return Err(Stop::Fail(m!("Unknown paper size: {}", s))),
        },
    };
    io.doc.tables_mut().settings.paper = size;
    Ok(())
}

pub fn ltscale(io: &mut Io) -> Res {
    let s = io.doc.settings();
    let (k, now) = (s.scale, s.ltscale * s.scale);
    let v = positive(io.num(m!("Linetype scale"), now)?)?;
    io.doc.tables_mut().settings.ltscale = v / k;
    Ok(())
}

/// As in AutoCAD the numbers in the file stay and mean another unit. Here everything is in millimetres,
/// so it is the drawing that gets larger or smaller.
pub fn units(io: &mut Io) -> Res {
    let now = io.doc.settings().unit;
    let n = io.num(m!("Unit of the drawing: 1 inches, 2 feet, 4 millimetres, 5 centimetres, 6 metres"), if now == 0 { 4.0 } else { now as f64 })?;
    let Some(unit) = [0, 4].into_iter().chain(style::UNITS.map(|u| u.0)).find(|u| *u as f64 == n) else {
        return Err(Stop::Fail(m!("There is no such unit")));
    };
    let k = style::unit(unit).unwrap_or(1.0) / style::unit(now).unwrap_or(1.0);
    if k != 1.0 {
        // Symbols of the library keep their size for the next ones.
        io.doc.resize(k, |block| shaku_symbols::get(block).is_some());
        io.say(m!("The numbers in the DXF stay, and 1 now means {} mm. The drawing changed its size to match.", input::fmt(style::unit(unit).unwrap_or(1.0))));
        io.request(Request::ZoomExtents);
    }
    io.doc.tables_mut().settings.unit = if unit == 4 { 0 } else { unit };
    Ok(())
}

pub fn text_size(io: &mut Io) -> Res {
    let s = io.doc.settings();
    let (k, now) = (s.scale, s.text_height * s.scale);
    let v = positive(io.num(m!("Text height"), now)?)?;
    io.doc.tables_mut().settings.text_height = v / k;
    Ok(())
}

pub fn dimset(io: &mut Io) -> Res {
    loop {
        let d = io.doc.settings().dim.clone();
        let a = io
            .ask(Want::Key, m!("Dimension style option"))
            .key("T", "Text height")
            .key("A", "Arrow size")
            .key("S", "Arrowhead")
            .key("P", "Precision")
            .key("C", "Thousands separator")
            .key("AP", "Apply")
            .enter()
            .undo()
            .get()?;
        let Input::Key(k) = a else { return Ok(()) };
        let mut n = d.clone();
        match k {
            "T" => n.text_height = positive(io.num(m!("Text height on paper in mm"), d.text_height)?)?,
            "A" => n.arrow_size = positive(io.num(m!("Arrow size on paper in mm"), d.arrow_size)?)?,
            "P" => n.decimals = io.num(m!("Precision"), d.decimals as f64)?.round().clamp(0.0, 8.0) as u8,
            "AP" => return super::notes::dim_update(io),
            "C" => n.comma = io.yes(m!("Thousands separator"), d.comma)?,
            _ => {
                let a = io.ask(Want::Key, m!("Arrowhead")).key("F", "Filled").key("D", "Dot").key("T", "Tick").key("N", "None").get()?;
                n.arrow = match a {
                    Input::Key("D") => Arrow::Dot,
                    Input::Key("T") => Arrow::Tick,
                    Input::Key("N") => Arrow::None,
                    _ => Arrow::Filled,
                };
            }
        }
        io.doc.tables_mut().settings.dim = n;
        io.keep();
    }
}

// ---- files and view ----------------------------------------------------------------

pub fn new(io: &mut Io) -> Res {
    io.request(Request::New);
    Ok(())
}
pub fn open(io: &mut Io) -> Res {
    // An empty answer opens the file dialog.
    let s = io.text(m!("File to open (Enter to choose)"), "")?;
    io.request(Request::Open(Some(s).filter(|s| !s.is_empty())));
    Ok(())
}
pub fn save(io: &mut Io) -> Res {
    io.request(Request::Save(None));
    Ok(())
}
pub fn save_as(io: &mut Io) -> Res {
    io.request(Request::SaveAs);
    Ok(())
}
pub fn export(io: &mut Io) -> Res {
    let s = io.text(m!("File to write (Enter to choose)"), "")?;
    io.request(Request::Export(Some(s).filter(|s| !s.is_empty())));
    Ok(())
}
pub fn print(io: &mut Io) -> Res {
    io.request(Request::Print(None));
    Ok(())
}
pub fn print_window(io: &mut Io) -> Res {
    let p = io.point(m!("Specify first corner"))?;
    let q = io.ask(Want::Point, m!("Specify opposite corner")).base(p).rubber(Rubber::Rect).point()?;
    let b = BBox::new(p, q);
    if b.size().x <= 0.0 || b.size().y <= 0.0 {
        return Err(Stop::Fail(m!("The window is empty")));
    }
    io.request(Request::Print(Some(b)));
    Ok(())
}
/// For objects without a weight of their own, as in Jw_cad.
pub fn pen_width(io: &mut Io) -> Res {
    let n = io.num(m!("Color number (1-255)"), 1.0)?;
    if n.fract() != 0.0 || !(1.0..=255.0).contains(&n) {
        return Err(Stop::Fail(m!("Color numbers go from 1 to 255")));
    }
    let n = n as u8;
    let now = io.doc.settings().pens.get(&n).copied().unwrap_or(0.0);
    let w = io.num(m!("Lineweight in mm (0 for standard)"), now)?;
    if w != 0.0 && !(0.01..=20.0).contains(&w) {
        return Err(Stop::Fail(m!("Lineweights go from 0.01 to 20 mm")));
    }
    let pens = &mut io.doc.tables_mut().settings.pens;
    if w == 0.0 { pens.remove(&n) } else { pens.insert(n, w) };
    Ok(())
}
pub fn close(io: &mut Io) -> Res {
    io.request(Request::Close);
    Ok(())
}
pub fn quit(io: &mut Io) -> Res {
    io.request(Request::Quit);
    Ok(())
}
pub fn options(io: &mut Io) -> Res {
    io.request(Request::Settings);
    Ok(())
}
pub fn take_back(io: &mut Io) -> Res {
    io.request(Request::TakeBack);
    Ok(())
}
pub fn history(io: &mut Io) -> Res {
    io.request(Request::History);
    Ok(())
}
pub fn profile(io: &mut Io) -> Res {
    io.request(Request::Profile);
    Ok(())
}
pub fn clean_on(io: &mut Io) -> Res {
    io.request(Request::Clean(true));
    Ok(())
}
pub fn clean_off(io: &mut Io) -> Res {
    io.request(Request::Clean(false));
    Ok(())
}
pub fn properties(io: &mut Io) -> Res {
    io.request(Request::Properties);
    Ok(())
}
/// The window shows them as a list to go through instead.
pub fn check(io: &mut Io) -> Res {
    let v = crate::check::check(io.doc);
    if v.is_empty() {
        io.say(m!("No problems found"));
    }
    v.iter().for_each(|p| io.say(m!("{}", p)));
    Ok(())
}
pub fn theme(io: &mut Io) -> Res {
    let a = io.ask(Want::Key, m!("Enter an option")).key("D", "Dark").key("L", "Light").get()?;
    io.request(Request::Theme { dark: matches!(a, Input::Key("D")) });
    Ok(())
}
pub fn language(io: &mut Io) -> Res {
    let codes: Vec<&str> = i18n::LANGS.iter().map(|l| l.0).collect();
    let s = io.text(m!("Language ({})", codes.join(", ")), i18n::lang())?;
    if !codes.contains(&s.to_lowercase().as_str()) {
        return Err(Stop::Fail(m!("Unknown language: {}", s)));
    }
    io.request(Request::Lang(s.to_lowercase()));
    Ok(())
}

pub fn zoom(io: &mut Io) -> Res {
    let a = io
        .ask(Want::Num, m!("Specify a corner or a zoom factor"))
        .key("E", "Extents")
        .key("P", "Previous")
        .key("W", "Window")
        .quiet(&["A"])
        .default("E".into())
        .rubber(Rubber::None)
        .get()?;
    let r = match a {
        Input::Point(p) => window_from(io, p)?,
        Input::Key("W") => {
            let p = io.point(m!("Specify first corner"))?;
            window_from(io, p)?
        }
        Input::Key("P") => Request::ZoomPrevious,
        Input::Num(n) => Request::ZoomFactor(positive(n)?),
        _ => Request::ZoomExtents,
    };
    io.request(r);
    Ok(())
}

fn window_from(io: &mut Io, p: Vec2) -> Res<Request> {
    let q = io.ask(Want::Point, m!("Specify opposite corner")).base(p).rubber(Rubber::Rect).point()?;
    Ok(Request::ZoomWindow(BBox::new(p, q)))
}

pub fn pan(io: &mut Io) -> Res {
    let a = io.point(m!("Specify base point"))?;
    let b = io.point_from(m!("Specify target point"), a)?;
    io.request(Request::Pan(b - a));
    Ok(())
}

// ---- inquiry --------------------------------------------------------------------------

pub fn dist(io: &mut Io) -> Res {
    let a = io.point(m!("Specify first point"))?;
    let b = io.point_from(m!("Specify second point"), a)?;
    let d = b - a;
    io.say(m!("Distance {}, angle {}°, ΔX {}, ΔY {}", input::fmt(d.len()), input::fmt(geom::norm_angle(d.angle()).to_degrees()), input::fmt(d.x), input::fmt(d.y)));
    Ok(())
}

pub fn area(io: &mut Io) -> Res {
    let (area, len) = match io.ask(Want::Point, m!("Specify first corner, or a point inside an area")).key("O", "Object").rubber(Rubber::None).still().get()? {
        Input::Point(p) => {
            let mut v = vec![p];
            while let Input::Point(q) = io.ask(Want::Point, m!("Specify next corner")).base(v[v.len() - 1]).enter().undo().still().get()? {
                v.push(q);
            }
            let one = |l: &Vec<PVertex>| edit::area(&Kind::Polyline(Polyline { verts: l.clone(), closed: true, width: 0.0 })).unwrap_or_default();
            match v.len() {
                1 => {
                    let d = &io.doc;
                    let curves: Vec<Curve> = d
                        .iter()
                        .filter(|(i, e)| d.is_visible(*i, e) && !matches!(e.kind, Kind::Hatch(_) | Kind::Text(_) | Kind::Dimension(_) | Kind::Image(_) | Kind::Point { .. }))
                        .flat_map(|(_, e)| d.curves_of(e))
                        .collect();
                    let loops = boundary::find_boundary(&curves, p, io.aperture * 0.05).ok_or(Stop::Fail(m!("No closed area around that point")))?;
                    let outer = one(&loops[0]);
                    (outer.0 - loops[1..].iter().map(|l| one(l).0).sum::<f64>(), outer.1)
                }
                2 => return Err(Stop::Fail(m!("It has no area"))),
                _ => one(&v.into_iter().map(Into::into).collect()),
            }
        }
        _ => {
            let (i, _) = io.ask(Want::Pick, m!("Select object")).locked().still().pick()?;
            io.doc.get(i).and_then(|e| edit::area(&e.kind)).ok_or(Stop::Fail(m!("It has no area")))?
        }
    };
    // Areas are read in square metres on Japanese building drawings.
    io.say(m!("Area {} ({} m²), perimeter {}", input::fmt(area), input::fmt(area / 1e6), input::fmt(len)));
    Ok(())
}

pub fn id(io: &mut Io) -> Res {
    let p = io.point(m!("Specify point"))?;
    io.say(m!("X {}, Y {}", input::fmt(p.x), input::fmt(p.y)));
    Ok(())
}

/// Puts the cursor that needs no mouse somewhere, and tells what is around it.
pub fn cursor(io: &mut Io) -> Res {
    loop {
        let mut c = io.env.cursor.unwrap_or_default();
        match io.ask(Want::Point, m!("Specify place of the cursor")).key("H", "Heading").key("T", "Turn").key("OFF", "Off").base(c.at).enter().still().get()? {
            Input::Point(p) => c.at = p,
            Input::Key("H") => c.angle = io.ask(Want::Angle, m!("Specify heading")).base(c.at).still().angle(0.0)?,
            Input::Key("T") => c.angle += io.ask(Want::Angle, m!("Specify turn, left is positive")).base(c.at).still().angle(0.0)?,
            Input::Key(_) => {
                io.env.cursor = None;
                return Ok(());
            }
            _ => break,
        }
        io.env.cursor = Some(c);
        io.keep();
    }
    let s = io.env.cursor.unwrap_or_default().describe(io.doc);
    io.say(m!("{}", s));
    Ok(())
}

pub fn list(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    for i in ids.iter().take(50) {
        let Some(e) = io.doc.get(*i).cloned() else { continue };
        let s = describe(io.doc, *i, &e);
        io.say(m!("{}", s));
    }
    io.leave_selected(ids);
    Ok(())
}

/// One line about an entity.
pub fn describe(doc: &Document, id: Id, e: &Entity) -> String {
    let f = input::fmt;
    let p = input::fmt_point;
    let body = match &e.kind {
        Kind::Line { a, b } => format!("({}) - ({}), L={}", p(*a), p(*b), f(a.dist(*b))),
        Kind::Circle { c, r } => format!("({}), R={}", p(*c), f(*r)),
        Kind::Arc { c, r, start, sweep } => {
            format!("({}), R={}, {}° - {}°", p(*c), f(*r), f(start.to_degrees()), f((start + sweep).to_degrees()))
        }
        Kind::Text(t) => format!("({}), H={}, \"{}\"", p(t.pos), f(t.height), t.content.replace('\n', "\\P")),
        Kind::Insert(i) => {
            let a: Vec<String> = i.attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
            format!("{} ({}) {}", i.block, p(i.pos), a.join(" "))
        }
        Kind::Dimension(d) => d.label(),
        Kind::Viewport(v) => format!("({}) {} x {}, 1:{}", p(v.frame().min), f(v.width), f(v.height), f(v.scale)),
        Kind::Image(i) => format!("({}) {} x {}, {}", p(i.pos), f(i.width), f(i.height), i.file),
        k => {
            let b = doc.bbox_of(k);
            let len: f64 = k.curves().iter().map(|c| c.length()).sum();
            format!("({}) - ({}), L={}", p(b.min), p(b.max), f(len))
        }
    };
    format!("#{id} {} [{}] {body}", e.kind.type_name(), doc.tables().layer(e.props.layer).name)
}

// ---- clipboard -------------------------------------------------------------------------

/// Copied objects with everything another drawing needs to show them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub base: Vec2,
    pub entities: Vec<Entity>,
    pub layers: std::collections::BTreeMap<LayerId, Layer>,
    pub blocks: std::collections::BTreeMap<Arc<str>, Arc<Block>>,
    pub pictures: Vec<Picture>,
}

pub fn clip(doc: &Document, ids: &[Id]) -> Clip {
    clip_of(doc, ids.iter().filter_map(|i| doc.get(*i).map(|e| (**e).clone())).collect())
}

pub fn clip_of(doc: &Document, entities: Vec<Entity>) -> Clip {
    let t = doc.tables();
    let mut c = Clip { base: entities.iter().fold(BBox::EMPTY, |b, e| b.union(&doc.bbox_of(&e.kind))).min, ..Clip::default() };
    let mut todo: Vec<&Entity> = entities.iter().collect();
    while let Some(e) = todo.pop() {
        let frozen = if let Kind::Viewport(v) = &e.kind { v.frozen.as_slice() } else { &[] };
        for l in frozen.iter().chain([&e.props.layer]) {
            c.layers.entry(*l).or_insert_with(|| t.layer(*l).clone());
        }
        if let Kind::Image(i) = &e.kind
            && let Some(p) = t.pictures.get(&i.file)
            && !c.pictures.contains(p)
        {
            c.pictures.push(p.clone());
        }
        if let Kind::Insert(i) = &e.kind
            && let Some(b) = t.blocks.get(&i.block)
            && c.blocks.insert(i.block.clone(), b.clone()).is_none()
        {
            todo.extend(&b.entities);
        }
    }
    c.entities = entities;
    c
}

pub fn copy_clip(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    io.env.clip = Some(Arc::new(clip(io.doc, &ids)));
    io.say(m!("Copied {}", ids.len()));
    io.leave_selected(ids);
    Ok(())
}

pub fn cut_clip(io: &mut Io) -> Res {
    let ids = io.select(m!("Select objects"))?;
    io.env.clip = Some(Arc::new(clip(io.doc, &ids)));
    ids.iter().for_each(|i| io.doc.remove(*i));
    io.say(m!("Copied {}", ids.len()));
    Ok(())
}

/// With a base point of one's own instead of the lower left corner.
pub fn copy_base(io: &mut Io) -> Res {
    let base = io.point(m!("Specify base point"))?;
    let ids = io.select(m!("Select objects"))?;
    io.env.clip = Some(Arc::new(Clip { base, ..clip(io.doc, &ids) }));
    io.say(m!("Copied {}", ids.len()));
    io.leave_selected(ids);
    Ok(())
}
pub fn cut_base(io: &mut Io) -> Res {
    copy_base(io)?;
    let ids = std::mem::take(&mut io.select).unwrap_or_default();
    ids.iter().for_each(|i| io.doc.remove(*i));
    Ok(())
}

pub fn paste_original(io: &mut Io) -> Res {
    let c = io.env.clip.clone().ok_or(Stop::Fail(m!("Nothing has been copied")))?;
    paste_at(io, &c, &Transform::IDENTITY)
}

pub fn paste_block(io: &mut Io) -> Res {
    let c = io.env.clip.clone().ok_or(Stop::Fail(m!("Nothing has been copied")))?;
    let p = io.point(m!("Specify insertion point"))?;
    let mut n = 1;
    while io.doc.tables().blocks.contains_key(format!("PASTE{n}").as_str()) {
        n += 1;
    }
    let name = format!("PASTE{n}");
    if c.entities.iter().any(super::layout::is_viewport) {
        return Err(Stop::Fail(m!("Viewports lie on a layout. Make one with LAYOUT and go there")));
    }
    let ids = paste(io.doc, &c, &Transform::translate(-c.base));
    let entities = ids.iter().filter_map(|i| io.doc.get(*i).map(|e| (**e).clone())).collect();
    ids.iter().for_each(|i| io.doc.remove(*i));
    io.doc.tables_mut().blocks.insert(name.as_str().into(), Arc::new(Block { entities, ..Block::default() }));
    let id = io.doc.add(Kind::Insert(Insert::new(name.as_str(), p)));
    io.leave_selected(vec![id]);
    Ok(())
}

pub fn paste_clip(io: &mut Io) -> Res {
    let c = io.env.clip.clone().ok_or(Stop::Fail(m!("Nothing has been copied")))?;
    let at = io.ask(Want::Point, m!("Specify insertion point")).key("O", "Original coordinates").get()?;
    let t = Transform::translate(match at {
        Input::Point(p) => p - c.base,
        _ => Vec2::ZERO,
    });
    paste_at(io, &c, &t)
}

fn paste_at(io: &mut Io, c: &Clip, t: &Transform) -> Res {
    if io.doc.space() == MODEL && c.entities.iter().any(super::layout::is_viewport) {
        return Err(Stop::Fail(m!("Viewports lie on a layout. Make one with LAYOUT and go there")));
    }
    let ids = paste(io.doc, c, t);
    io.leave_selected(ids);
    Ok(())
}

/// The copied objects as a drawing of their own, the base point at its origin.
pub fn drawing(c: &Clip, settings: Settings) -> Document {
    let mut d = Document::new();
    d.tables_mut().settings = settings;
    paste(&mut d, c, &Transform::translate(-c.base));
    d
}

/// How deep attached drawings go into each other. Two may have each other attached.
const DEEP: usize = 4;

/// Another drawing as the block `name` of this one. Its layers and pictures come along, and its
/// blocks as `name|block`, so that they never mix with those that are here.
pub fn attach_block(doc: &mut Document, other: &Document, name: &str, source: String) {
    let model = other.view(MODEL);
    let mut c = clip_of(&model, model.iter().filter(|(i, e)| model.is_drawn(*i, e)).map(|(_, e)| (**e).clone()).collect());
    let inner = |n: &str| format!("{name}|{n}");
    let renamed = |v: &[Entity]| -> Vec<Entity> {
        let deep = |e: &&Entity| !matches!(&e.kind, Kind::Insert(i) if inner(&i.block).matches('|').count() >= DEEP);
        v.iter().filter(deep).map(|e| {
            let kind = if let Kind::Insert(i) = &e.kind { Kind::Insert(Insert { block: inner(&i.block).into(), ..i.clone() }) } else { e.kind.clone() };
            Entity { props: Props { group: None, ..e.props.clone() }, kind }
        }).collect()
    };
    c.entities = renamed(&c.entities);
    c.blocks = c.blocks.iter().map(|(n, b)| (inner(n).into(), Arc::new(Block { entities: renamed(&b.entities), source: None, ..(**b).clone() }))).collect();
    c.blocks.retain(|n, _| n.matches('|').count() < DEEP);
    let before = inner("");
    doc.tables_mut().blocks.retain(|n, _| !n.starts_with(&before));
    let ids = paste(doc, &c, &Transform::IDENTITY);
    let entities = ids.iter().filter_map(|i| doc.get(*i).map(|e| (**e).clone())).collect();
    ids.iter().for_each(|i| doc.remove(*i));
    doc.tables_mut().blocks.insert(name.into(), Arc::new(Block { entities, source: Some(source), ..Block::default() }));
}

/// Put the objects into a drawing with all they need.
pub fn paste(doc: &mut Document, c: &Clip, t: &Transform) -> Vec<Id> {
    // Layers go by name; `add_layer` returns the existing one if there is one.
    let to: std::collections::BTreeMap<LayerId, LayerId> = c.layers.iter().map(|(i, l)| (*i, doc.tables_mut().add_layer(l.clone()))).collect();
    // The same file name may stand for another picture here.
    let mut names: Vec<(String, String)> = vec![];
    for p in &c.pictures {
        let here = &doc.tables().pictures;
        let old = picture::base_name(&p.name);
        let new = match here.get(old) {
            Some(q) if q.data == p.data => continue,
            Some(_) => {
                let (stem, ext) = old.rsplit_once('.').unwrap_or((old, "bmp"));
                (2..).map(|n| format!("{stem}-{n}.{ext}")).find(|n| here.get(n).is_none()).unwrap_or_default()
            }
            None => old.to_string(),
        };
        let gz = if old.len() < p.name.len() && p.name.to_ascii_lowercase().ends_with(".gz") { ".gz" } else { "" };
        doc.tables_mut().pictures.files.push(Picture { name: format!("{new}{gz}"), data: p.data.clone() });
        if new != old {
            names.push((old.to_string(), new));
        }
    }
    let moved = |e: &Entity| {
        let mut kind = e.kind.clone();
        if let Kind::Image(i) = &mut kind
            && let Some(n) = names.iter().find(|n| n.0.eq_ignore_ascii_case(picture::base_name(&i.file)))
        {
            i.file = n.1.clone();
        }
        if let Kind::Viewport(v) = &mut kind {
            v.frozen = v.frozen.iter().filter_map(|l| to.get(l).copied()).collect();
        }
        Entity { props: Props { layer: to.get(&e.props.layer).copied().unwrap_or_default(), ..e.props.clone() }, kind }
    };
    for (n, b) in &c.blocks {
        if !doc.tables().blocks.contains_key(n) {
            let b = Block { entities: b.entities.iter().map(moved).collect(), ..(**b).clone() };
            doc.tables_mut().blocks.insert(n.clone(), Arc::new(b));
        }
    }
    let mut groups = std::collections::BTreeMap::new();
    c.entities.iter().map(|e| {
        let m = moved(e);
        let group = e.props.group.map(|g| *groups.entry(g).or_insert_with(|| doc.new_group()));
        doc.insert(Entity { kind: m.kind.transform(t), props: Props { group, ..m.props } })
    }).collect()
}
