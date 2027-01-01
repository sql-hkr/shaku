//! Panels for editing: the last command, many objects, quick select, find and replace.
use crate::app::App;
use crate::places::{Place, Source};
use crate::ui::{field, heading, number, row, typing};
use eframe::egui::{self, ComboBox, Grid, RichText, ScrollArea, TextEdit, Ui, pos2};
use shaku_core::*;
use shaku_engine::fields::{self, Field};
use shaku_engine::filter::{Filter, How, KINDS};
use shaku_engine::find::{Found, Hit, Search, find, replace};
use shaku_engine::i18n::tr;
use shaku_engine::{Value, input, m};

// ---- the last command ---------------------------------------------------------------

/// Whether there is something to adjust; decides if the panel gets room.
pub fn can_adjust(app: &mut App) -> bool {
    app.tab().s.adjustable().is_some()
}

pub fn adjust(app: &mut App, ui: &mut Ui) {
    let round = app.ui.round();
    let Some((cmd, answers)) = app.tab().s.adjustable() else { return };
    heading(ui, m!("Adjust: {}", cmd.title()).to_string()).on_hover_text(t!("Runs the last command again with other values. Closes when the drawing is changed."));
    let mut change = None;
    ScrollArea::vertical().id_salt("adjust").auto_shrink([false, true]).min_scrolled_height((answers.len() as f32 * 44.0).min(170.0)).max_height(170.0).show(ui, |ui| {
        let half = (ui.available_width() - 60.0) / 2.0;
        for a in &answers {
            ui.weak(a.msg.to_string());
            ui.horizontal(|ui| {
                let num = |ui: &mut Ui, name: &str, v: f64, w: f32| {
                    ui.monospace(name);
                    let s = field(ui, ("adjust", a.index, name), round, &input::fmt(v), w)?;
                    input::number(&input::normalize(&s)).filter(|n| *n != v)
                };
                let new = match &a.value {
                    Value::Num(n) => num(ui, " ", *n, half).map(Value::Num),
                    Value::Point(p) => {
                        let (x, y) = (num(ui, "X", p.x, half), num(ui, "Y", p.y, half));
                        (x.is_some() || y.is_some()).then(|| Value::Point(vec2(x.unwrap_or(p.x), y.unwrap_or(p.y))))
                    }
                    Value::Polar(l, d) => {
                        let (x, y) = (num(ui, "L", *l, half), num(ui, "∠", *d, half));
                        (x.is_some() || y.is_some()).then(|| Value::Polar(x.unwrap_or(*l), y.unwrap_or(*d)))
                    }
                    Value::Size(p) => {
                        let (x, y) = (num(ui, "W", p.x, half), num(ui, "H", p.y, half));
                        (x.is_some() || y.is_some()).then(|| Value::Size(vec2(x.unwrap_or(p.x), y.unwrap_or(p.y))))
                    }
                    Value::Text(s) => {
                        ui.monospace(" ");
                        let w = ui.available_width() - 8.0;
                        field(ui, ("adjust", a.index), round, &s.replace('\n', "\\P"), w).map(|s| Value::Text(s.replace("\\P", "\n")))
                    }
                    Value::Yes(y) => {
                        let mut y = *y;
                        ui.monospace(" ");
                        ui.checkbox(&mut y, t!("Yes")).changed().then_some(Value::Yes(y))
                    }
                };
                change = new.map(|v| (a.index, v)).or(change.take());
            });
        }
    });
    if let Some((i, v)) = change {
        app.tab().s.adjust(i, v);
    }
}

// ---- many objects ----------------------------------------------------------------------

/// Values the selected objects share; `*` where they differ.
pub fn shared(app: &mut App, ui: &mut Ui, ids: &[Id], common: &[(Field, Option<Value>)]) {
    let round = app.ui.round();
    let mut change = None;
    for (f, v) in common {
        let f = *f;
        let label = tr(f.label());
        // What the first of them has tells the type of the field.
        let text = matches!(v, Some(Value::Text(_))) || v.is_none() && ids.first().and_then(|i| app.tab().s.doc.get(*i)).is_some_and(|e| matches!(f.get(&e.kind), Some(Value::Text(_))));
        row(ui, label, |ui| {
            let now = match v {
                Some(Value::Num(n)) => input::fmt(*n),
                Some(Value::Text(s)) => s.replace('\n', "\\P"),
                _ => "*".into(),
            };
            let w = ui.available_width().min(200.0);
            let Some(s) = field(ui, ("shared", f.label()), round, &now, w) else { return };
            change = if text { Some(Value::Text(s.replace("\\P", "\n"))) } else { input::number(&input::normalize(&s)).map(Value::Num) }.map(|v| (f, v)).or(change.take());
        });
    }
    if let Some((f, v)) = change {
        app.tab().s.edit("CHPROP", |d| fields::set(d, ids, f, &v));
    }
}

// ---- quick select ----------------------------------------------------------------------

#[derive(Default)]
pub struct Quick {
    f: Filter,
    how: How,
}

pub fn quick(app: &mut App, ctx: &egui::Context) {
    let Some(mut q) = app.ui.quick.take() else { return };
    let (mut open, mut go) = (true, false);
    let round = app.ui.round();
    let tables = app.tab().s.doc.tables().clone();
    egui::Window::new(t!("Quick select")).open(&mut open).collapsible(false).resizable(false).default_pos(pos2(300.0, 180.0)).show(ctx, |ui| {
        ui.weak(t!("Type (any of these)"));
        Grid::new("kinds").num_columns(4).show(ui, |ui| {
            for (i, (_, label)) in KINDS.iter().enumerate() {
                let mut on = q.f.kinds.contains(&i);
                if ui.checkbox(&mut on, tr(label)).changed() {
                    q.f.kinds.retain(|k| *k != i);
                    if on {
                        q.f.kinds.push(i);
                    }
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(4.0);
        ui.weak(t!("and all of these"));
        let w = 190.0;
        row(ui, t!("Layer"), |ui| {
            let list = tables.layers.iter().map(|(i, l)| (*i, l.name.clone()));
            choice(ui, "q layer", w, &mut q.f.layer, list);
        });
        row(ui, t!("Color"), |ui| {
            // Only what occurs in the drawing.
            let mut all = vec![];
            app.tab().s.doc.iter().for_each(|(_, e)| {
                if !all.contains(&e.props.color) {
                    all.push(e.props.color);
                }
            });
            choice(ui, "q color", w, &mut q.f.color, all.into_iter().map(|c| (c, if c == Color::ByLayer { t!("ByLayer").into() } else { input::color_name(c) })));
        });
        row(ui, t!("Linetype"), |ui| {
            let list = tables.linetypes.iter().map(|l| (LinetypeRef::Named(l.name.clone()), l.name.to_string()));
            choice(ui, "q linetype", w, &mut q.f.linetype, std::iter::once((LinetypeRef::ByLayer, t!("ByLayer").to_string())).chain(list));
        });
        row(ui, t!("Lineweight"), |ui| {
            let list = crate::ui::WEIGHTS.iter().map(|w| Some(*w));
            choice(ui, "q weight", w, &mut q.f.weight, std::iter::once(None).chain(list).map(|w| (w, crate::ui::weight_name(w))));
        });
        row(ui, t!("Block"), |ui| {
            choice(ui, "q block", w, &mut q.f.block, tables.blocks.keys().map(|b| (b.to_string(), b.to_string())));
        });
        row(ui, t!("Text height"), |ui| {
            let mut on = q.f.height.is_some();
            if ui.checkbox(&mut on, "").changed() {
                q.f.height = on.then_some(tables.settings.text_height * tables.settings.scale);
            }
            if let Some(h) = &mut q.f.height {
                number(ui, "q height", round, h);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            for (h, n) in [(How::New, t!("New selection")), (How::Add, t!("Add")), (How::Remove, t!("Remove"))] {
                ui.selectable_value(&mut q.how, h, n);
            }
        });
        ui.horizontal(|ui| {
            go = ui.add_enabled(q.f != Filter::default(), egui::Button::new(t!("Select"))).clicked();
            if ui.button(t!("Clear")).clicked() {
                q.f = Filter::default();
            }
        });
    });
    if go {
        app.tab().s.select_by(&q.f, q.how);
    }
    app.ui.quick = open.then_some(q);
}

fn choice<T: PartialEq + Clone>(ui: &mut Ui, id: &str, w: f32, now: &mut Option<T>, list: impl Iterator<Item = (T, String)>) {
    let list: Vec<(T, String)> = list.collect();
    let shown = now.as_ref().and_then(|n| list.iter().find(|l| l.0 == *n)).map_or(t!("Any"), |l| &l.1).to_string();
    ComboBox::from_id_salt(id).selected_text(shown).width(w).show_ui(ui, |ui| {
        ui.selectable_value(now, None, t!("Any"));
        for (v, n) in list {
            ui.selectable_value(now, Some(v), n);
        }
    });
}

// ---- find and replace ---------------------------------------------------------------------

/// Drawing, layout and revision, what is looked for, and among which objects.
type Asked = (u64, (Space, u64), Search, Option<std::collections::BTreeSet<Id>>);

#[derive(Default)]
pub struct Finder {
    search: Search,
    with: String,
    /// What is selected is searched, so it has to stay selected.
    pub selected: bool,
    focus: bool,
    /// What the result was made for, and the result.
    key: Option<Asked>,
    found: Found,
}

impl Finder {
    pub fn new() -> Finder {
        Finder { focus: true, ..Finder::default() }
    }
}

pub fn finder(app: &mut App, ctx: &egui::Context) {
    let Some(mut f) = app.ui.finder.take() else { return };
    let mut open = true;
    let (mut jump, mut next, mut all, mut one) = (None, false, false, false);
    egui::Window::new(t!("Find and replace")).open(&mut open).collapsible(false).default_width(380.0).default_pos(pos2(300.0, 180.0)).show(ctx, |ui| {
        let w = 240.0;
        row(ui, t!("Find"), |ui| {
            let r = typing(ui, TextEdit::singleline(&mut f.search.what).desired_width(w));
            if std::mem::take(&mut f.focus) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                next = true;
                f.focus = true;
            }
        });
        row(ui, t!("Replace with"), |ui| typing(ui, TextEdit::singleline(&mut f.with).desired_width(w)));
        ui.horizontal(|ui| {
            let mut any = !f.search.exact;
            ui.checkbox(&mut any, t!("Ignore case"));
            f.search.exact = !any;
            ui.checkbox(&mut f.selected, t!("Selected objects only"));
        });
        let tab = app.tab();
        let only = f.selected.then(|| tab.s.selection.clone());
        let key = Some((tab.key(), (tab.s.doc.space(), tab.s.doc.revision()), f.search.clone(), only));
        if f.key != key {
            let only = key.as_ref().and_then(|k| k.3.as_ref());
            let d = &tab.s.doc;
            f.found = find(d, &f.search, only);
            f.key = key;
            let place = |h: &Hit| Place { text: h.text.replace('\n', " "), space: d.space(), at: d.get(h.id).map_or(BBox::EMPTY, |e| d.bbox_of(&e.kind)), ids: vec![h.id], old: false, did: None };
            tab.places.list(Source::Found).set(f.found.hits.iter().map(place).collect());
        }
        let n = f.found.hits.len();
        ui.horizontal(|ui| {
            ui.label(m!("{} found", n).to_string());
            ui.add_enabled_ui(n > 0, |ui| {
                next |= ui.button(t!("Next")).clicked();
                one = ui.button(t!("Replace this")).clicked();
                all = ui.button(t!("Replace all")).clicked();
            });
        });
        if f.found.locked + f.found.blocks > 0 {
            ui.weak(m!("Not changed: {} on locked or hidden layers, {} inside blocks", f.found.locked, f.found.blocks).to_string());
        }
        next &= n > 0;
        let list = tab.places.list(Source::Found);
        let h = 20.0;
        ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show_rows(ui, h, n, |ui, r| {
            for i in r {
                let s = RichText::new(&list.all[i].text);
                if ui.add(egui::Button::selectable(i == list.at(), s).truncate()).clicked() {
                    jump = Some(i);
                }
            }
        });
    });
    let tab = app.tab();
    if all || one {
        let at = tab.places.list(Source::Found).at();
        let hits = if all { &f.found.hits[..] } else { &f.found.hits[at..=at] };
        let n = tab.s.edit("FIND", |d| replace(d, &f.search, &f.with, hits));
        tab.s.info(m!("Replaced in {} places", n));
    }
    if next || jump.is_some() {
        tab.places.of = Source::Found;
    }
    app.ui.finder = Some(f);
    match jump {
        Some(i) => app.go(i),
        None if next => app.step(true),
        None => {}
    }
    if !open {
        app.ui.finder = None;
    }
}
