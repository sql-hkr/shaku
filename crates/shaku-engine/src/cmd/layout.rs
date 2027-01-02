//! Sheets for printing, and the views of the model on them.
use super::draw::positive;
use crate::i18n::tr;
use crate::input;
use crate::io::{Input, Io, Res, Rubber, Stop, Want};
use crate::m;
use shaku_core::*;

/// Kept free around the only viewport of a sheet; frames are drawn there.
const EDGE: f64 = 10.0;
const LONGEST: usize = 255;
const MOST: usize = 255;

/// The tab in front of the layouts goes by this name, in both languages.
fn is_model(s: &str) -> bool {
    s.eq_ignore_ascii_case("Model") || s == "モデル"
}

/// Name for the next layout: `Layout1`, `Layout2` …
pub fn next_name(doc: &Document) -> String {
    (1..).map(|i| format!("{}{i}", tr(m!("Layout").key))).find(|n| doc.tables().layout_by_name(n).is_none()).unwrap_or_default()
}

/// Asks for a name nobody has, but for the layout that gets it.
fn new_name(io: &mut Io, default: &str, own: Option<Space>) -> Res<String> {
    let s = io.text(m!("New layout name"), default)?.trim().to_string();
    // Other programs keep them as names of blocks and tabs.
    let bad = s.is_empty() || s.chars().count() > LONGEST || s.chars().any(|c| "<>/\\\":;?*|,=`".contains(c) || c.is_control());
    if bad || is_model(&s) {
        return Err(Stop::Fail(m!("Not a valid name: {}", s)));
    }
    if io.doc.tables().layout_by_name(&s).is_some_and(|l| Some(l.id) != own) {
        return Err(Stop::Fail(m!("The name is taken: {}", s)));
    }
    Ok(s)
}

fn names(doc: &Document) -> String {
    doc.tables().layouts.iter().map(|l| l.name.clone()).collect::<Vec<_>>().join(", ")
}

/// A layout that exists; the one shown if nothing else is said.
fn which(io: &mut Io, model: bool) -> Res<Space> {
    let t = io.doc.tables();
    let now = t.layout(io.doc.space()).or(t.layouts.first()).map(|l| l.name.clone()).unwrap_or_default();
    if now.is_empty() && !model {
        return Err(Stop::Fail(m!("The drawing has no layouts")));
    }
    let s = io.text(m!("Layout name ({})", names(io.doc)), &now)?;
    let s = s.trim();
    if model && is_model(s) {
        return Ok(MODEL);
    }
    io.doc.tables().layout_by_name(s).map(|l| l.id).ok_or(Stop::Fail(m!("No such layout: {}", s)))
}

pub fn layout(io: &mut Io) -> Res {
    let room = |io: &Io| if io.doc.tables().layouts.len() < MOST { Ok(()) } else { Err(Stop::Fail(m!("There is no room for more layouts"))) };
    let ask = io.ask(Want::Key, m!("Enter an option")).key("C", "Copy").key("D", "Delete").key("N", "New").key("R", "Rename").key("S", "Set current");
    match ask.key("?", "List").default("S".into()).get()? {
        Input::Key("N") => {
            room(io)?;
            let n = next_name(io.doc);
            let n = new_name(io, &n, None)?;
            // As large as the sheet one is working for.
            let paper = io.doc.settings().paper;
            io.doc.add_layout(&n, paper);
        }
        Input::Key("C") => {
            room(io)?;
            let from = which(io, false)?;
            let t = io.doc.tables();
            let old = t.layout(from).map(|l| l.name.clone()).unwrap_or_default();
            let n = layout::free_name(&old, &t.layouts);
            let n = new_name(io, &n, None)?;
            io.doc.copy_layout(from, &n);
        }
        Input::Key("D") => {
            let id = which(io, false)?;
            io.doc.remove_layout(id);
        }
        Input::Key("R") => {
            let id = which(io, false)?;
            let old = io.doc.tables().layout(id).map(|l| l.name.clone()).unwrap_or_default();
            let n = new_name(io, &old, Some(id))?;
            if let Some(l) = io.doc.tables_mut().layouts.iter_mut().find(|l| l.id == id) {
                l.name = n;
            }
        }
        Input::Key("?") => {
            let d = &io.doc;
            let one = |l: &Layout| {
                let p = d.paper_of(l.id);
                m!("{}: {} x {} mm, {} objects", l.name, input::fmt(p.0), input::fmt(p.1), d.count_in(l.id))
            };
            let said: Vec<_> = d.tables().layouts.iter().map(one).collect();
            if said.is_empty() {
                return Err(Stop::Fail(m!("The drawing has no layouts")));
            }
            said.into_iter().for_each(|m| io.say(m));
        }
        _ => {
            let id = which(io, true)?;
            io.doc.switch(id);
        }
    }
    Ok(())
}

pub fn model(io: &mut Io) -> Res {
    io.doc.switch(MODEL);
    Ok(())
}

fn on_sheet(io: &Io) -> Res {
    if io.doc.space() == MODEL {
        return Err(Stop::Fail(m!("Viewports lie on a layout. Make one with LAYOUT and go there")));
    }
    Ok(())
}

pub fn is_viewport(e: &Entity) -> bool {
    matches!(e.kind, Kind::Viewport(_))
}

fn viewports(io: &mut Io) -> Res<Vec<(Id, Viewport)>> {
    let ids = io.select(m!("Select viewports"))?;
    let v: Vec<(Id, Viewport)> = ids.iter().filter_map(|i| if let Kind::Viewport(v) = &io.doc.get(*i)?.kind { Some((*i, (**v).clone())) } else { None }).collect();
    if v.is_empty() { Err(Stop::Fail(m!("There is no viewport among them"))) } else { Ok(v) }
}

fn change(io: &mut Io, all: Vec<(Id, Viewport)>, f: impl Fn(&mut Viewport)) {
    for (id, mut v) in all {
        f(&mut v);
        io.doc.set_kind(id, Kind::Viewport(v.into()));
    }
}

/// The frame is a help on the screen and has no place on paper, so it gets a layer that does not print.
fn add(io: &mut Io, v: Viewport) -> Res {
    if !v.is_valid() {
        return Err(Stop::Fail(m!("The size must not be zero")));
    }
    let t = io.doc.tables();
    let layer = match t.layer_by_name("VIEWPORT") {
        Some(l) => l,
        None => io.doc.tables_mut().add_layer(Layer { plot: false, color: Color::Aci(8), ..Layer::new("VIEWPORT") }),
    };
    io.doc.insert(Entity { props: Props { layer, ..Props::default() }, kind: Kind::Viewport(v.into()) });
    Ok(())
}

pub fn mview(io: &mut Io) -> Res {
    on_sheet(io)?;
    let sheet = io.doc.space();
    let all = io.doc.extents_in(MODEL);
    let whole = io.doc.settings().sheet();
    let inner = if whole.size().x > EDGE * 4.0 && whole.size().y > EDGE * 4.0 { whole.grow(-EDGE) } else { whole };
    let mut scale = None;
    let sized = |v: Viewport, s: Option<f64>| Viewport { scale: s.unwrap_or(v.scale), ..v };
    loop {
        let ask = io.ask(Want::Point, m!("Specify first corner")).key("F", "Fit").key("NE", "New").key("S", "Scale").key("ON", "On").key("OFF", "Off");
        match ask.default("F".into()).get()? {
            Input::Point(a) => {
                let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
                return add(io, sized(Viewport::fit(BBox::new(a, b), &all), scale));
            }
            Input::Key("S") => scale = Some(positive(io.num(m!("Scale 1:n, enter n"), scale.unwrap_or(1.0))?)?),
            Input::Key(k @ ("ON" | "OFF")) => {
                let v = viewports(io)?;
                change(io, v, |v| v.off = k == "OFF");
                return Ok(());
            }
            Input::Key("NE") => {
                io.doc.switch(MODEL);
                let a = io.point(m!("Specify first corner"))?;
                let b = io.ask(Want::Point, m!("Specify opposite corner")).base(a).rubber(Rubber::Rect).point()?;
                io.doc.switch(sheet);
                let area = BBox::new(a, b);
                let mut v = sized(Viewport::fit(inner, &area), scale);
                loop {
                    (v.width, v.height) = (area.size().x / v.scale, area.size().y / v.scale);
                    match io.ask(Want::Point, m!("Specify lower left corner of the viewport, 1:{}", input::fmt(v.scale))).key("S", "Scale").rubber(Rubber::None).get()? {
                        Input::Point(p) => {
                            v.center = p + vec2(v.width, v.height) * 0.5;
                            return add(io, v);
                        }
                        _ => v.scale = positive(io.num(m!("Scale 1:n, enter n"), v.scale)?)?,
                    }
                }
            }
            _ => return add(io, sized(Viewport::fit(inner, &all), scale)),
        }
    }
}

pub fn vplayer(io: &mut Io) -> Res {
    on_sheet(io)?;
    let freeze = matches!(io.ask(Want::Key, m!("Enter an option")).key("F", "Freeze").key("T", "Thaw").get()?, Input::Key("F"));
    let ids = super::manage::ask_layers(io)?;
    let v = viewports(io)?;
    change(io, v, |v| {
        v.frozen.retain(|l| !ids.contains(l));
        if freeze {
            v.frozen.extend(&ids);
        }
    });
    Ok(())
}

/// What a title block says about the scale; on a layout that is up to its viewports.
pub fn scale_of_sheet(doc: &Document) -> String {
    let mut k = doc.settings().scale;
    let views: Vec<f64> = doc.iter().filter_map(|(_, e)| if let Kind::Viewport(v) = &e.kind { Some(v.scale) } else { None }).collect();
    if let Some(first) = views.first() {
        if views.iter().any(|s| (s - first).abs() > 1e-9 * first) {
            return m!("As shown").to_string();
        }
        k = *first;
    }
    ratio(k)
}

pub fn ratio(k: f64) -> String {
    if k >= 1.0 { format!("1:{}", input::fmt(k)) } else { format!("{}:1", input::fmt(1.0 / k)) }
}
