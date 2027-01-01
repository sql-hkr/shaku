//! The bar below the drawing: where the cursor is, the drawing aids, what mouse and keys do right now,
//! and what is easily overlooked. Everything has its icon, so that the bar fits into the smallest window.

use crate::app::{App, Tab};
use crate::places;
use crate::theme::Theme;
use crate::ui::{color32, layer_combo, picked, plate, swatch};
use crate::{icons, ui};
use eframe::egui;
use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{Align, Button, Color32, Label, Layout, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextStyle, Ui, pos2, vec2};
use shaku_core::snap::SnapKind;
use shaku_core::*;
use shaku_engine::fields::{self, Field};
use shaku_engine::{Session, Value, Want, input, m, tr};
use shaku_host::updates;

/// Room for the current layer, which the panels show on the other screen.
const LAYER: f32 = 120.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let clean = app.config.panels.clean;
    ui.horizontal(|ui| {
        let at = app.tab().canvas.cursor.map_or_else(String::new, |p| format!("{:.2}, {:.2}", p.x, p.y));
        ui.add_sized([150.0, 18.0], Label::new(RichText::new(at).monospace()));
        aids(app, ui, &t);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            scale(app, ui);
            if clean {
                layer_combo(app, ui, &t, "status layer", LAYER);
                if let Some(l) = app.ui.picked.clone().layer {
                    let c = app.tab().s.doc.tables().layer(l).color;
                    swatch(ui, color32(c, &t), vec2(12.0, 12.0), t.border.0);
                }
            }
            if let Some(s) = places::counts(app, ui, true) {
                // A second click puts it away again.
                app.ui.places = !(app.ui.places && app.tab().places.of == s);
                app.tab().places.of = s;
            }
            // Easily forgotten, so it always shows.
            let hidden = app.tab().s.doc.tables().hidden.len();
            if hidden > 0 && chip(ui, &t, "HIDEOBJECTS", &hidden.to_string(), true, None).on_hover_text(format!("{}\n{}\nUNISOLATEOBJECTS", m!("{} hidden", hidden), t!("Show all objects again"))).clicked() {
                app.run("UNISOLATEOBJECTS");
            }
            if let Some(v) = app.config.newer() {
                let s = m!("Shaku {} is available", v).to_string();
                let short = wide(ui, &s, TextStyle::Button) + 450.0 > ui.available_width();
                let tip = format!("{s}\n{}", t!("Open the page to download it"));
                if chip(ui, &t, "UPDATE", if short { v } else { &s }, false, Some(t.accent.0)).on_hover_text(tip).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(updates::page(v)));
                }
            }
            let d = &app.tab().s;
            let (text, room) = if d.selection.is_empty() { (RichText::new(m!("{} objects", d.doc.len()).to_string()).weak(), 420.0) } else { (RichText::new(picked(&d.doc, &d.selection)), 0.0) };
            if wide(ui, text.text(), TextStyle::Body) + room < ui.available_width() {
                ui.label(text);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(6.0);
                for (what, does) in hints(&app.tabs[app.now].s, app.ui.places) {
                    let need = if icons::has(what) { 18.0 } else { wide(ui, what, TextStyle::Small) + 10.0 } + wide(ui, tr(does), TextStyle::Small) + 14.0;
                    if need > ui.available_width() {
                        break;
                    }
                    hint(ui, &t, what, tr(does));
                }
            });
        });
    });
}

fn wide(ui: &Ui, s: &str, style: TextStyle) -> f32 {
    ui.painter().layout_no_wrap(s.into(), style.resolve(ui.style()), Color32::WHITE).size().x.ceil()
}

/// The drawing aids, with the keys of AutoCAD.
fn aids(app: &mut App, ui: &mut Ui, t: &Theme) {
    let mut weights = app.config.weights;
    let Tab { s, .. } = app.tab();
    let e = &mut s.env;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, (on, icon, name, key)) in [
            (&mut e.osnap, "OSNAP", t!("Object snap"), " (F3)"),
            (&mut e.grid, "GRID", t!("Grid"), " (F7)"),
            (&mut e.ortho, "ORTHO", t!("Ortho mode"), " (F8)"),
            (&mut e.grid_snap, "SNAPMODE", t!("Snap mode"), " (F9)"),
            (&mut e.polar, "POLAR", t!("Polar tracking"), " (F10)"),
            (&mut e.tracking, "OTRACK", t!("Object snap tracking"), " (F11)"),
            (&mut weights, "LWEIGHT", t!("Lineweights"), ""),
        ]
        .into_iter()
        .enumerate()
        {
            *on ^= switch(ui, t, icon, *on).on_hover_text(format!("{name}{key}")).clicked();
            if i == 0 {
                let b = Button::new(RichText::new("⏷").small()).frame(false).min_size(vec2(12.0, 22.0));
                MenuButton::from_button(b).ui(ui, |ui| {
                    for s in SnapKind::ALL {
                        let mut on = e.snaps.has(s);
                        if ui.checkbox(&mut on, tr(s.key())).changed() {
                            e.snaps.set(s, on);
                        }
                    }
                });
            }
        }
    });
    app.config.weights = weights;
}

/// Bright with a line below, or dim: a row of filled squares would draw more attention than the drawing.
fn switch(ui: &mut Ui, t: &Theme, icon: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(25.0, 22.0), Sense::click());
    plate(ui, t, r, &resp, false);
    let (c, a) = match (resp.hovered(), on) {
        (true, _) => (t.hover_ink.0, t.hover_ink.0),
        (_, true) => (t.icon.0, t.icon_accent.0),
        _ => (t.dim.0.gamma_multiply(0.6), t.dim.0.gamma_multiply(0.6)),
    };
    icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, 1.0), vec2(17.0, 17.0)), icon, c, a);
    if on {
        ui.painter().hline(r.shrink(3.0).x_range(), r.bottom() - 1.0, Stroke::new(2.0, t.accent.0));
    }
    resp
}

/// An icon with a number.
pub fn chip(ui: &mut Ui, t: &Theme, icon: &str, text: &str, on: bool, color: Option<Color32>) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), TextStyle::Button.resolve(ui.style()), t.text.0);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 27.0, 22.0), Sense::click());
    plate(ui, t, r, &resp, on);
    let (c, a) = match color {
        Some(c) if !on && !resp.hovered() => (c, c),
        _ => ui::ink(t, &resp, on),
    };
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 12.0, r.center().y), vec2(16.0, 16.0)), icon, c, a);
    ui.painter().galley_with_override_text_color(pos2(r.left() + 23.0, r.center().y - g.size().y / 2.0), g, c);
    resp
}

fn scale(app: &mut App, ui: &mut Ui) {
    let d = &app.tab().s;
    // On a layout it is that of the selected viewports, as the sheet itself is always 1:1.
    let sheet = d.doc.space() != MODEL;
    let of = |i: &Id| if let Kind::Viewport(v) = &d.doc.get(*i)?.kind { Some(v.scale) } else { None };
    let views: Vec<f64> = if sheet { d.selection.iter().take(100).filter_map(of).collect() } else { vec![] };
    let scale = views.first().copied().unwrap_or(d.doc.settings().scale);
    let ratio = if views.iter().any(|v| *v != scale) { "1:*".into() } else { format!("1:{}", input::fmt((scale * 1e4).round() / 1e4)) };
    let name = if sheet { t!("Scale of the viewport") } else { t!("Drawing scale") };
    ui.add_enabled_ui(!sheet || !views.is_empty(), |ui| {
        ui.menu_button(ratio, |ui| {
            for n in [1, 2, 5, 10, 20, 30, 50, 100, 200, 500, 1000] {
                if ui.selectable_label(scale == n as f64, format!("1:{n}")).clicked() {
                    let s = &mut app.tab().s;
                    if sheet {
                        let is = |i: &Id| s.doc.get(*i).is_some_and(|e| matches!(e.kind, Kind::Viewport(_)));
                        let ids: Vec<Id> = s.selection.iter().copied().filter(is).collect();
                        s.edit("CHPROP", |d| fields::set(d, &ids, Field::Scale, &Value::Num(n as f64)));
                    } else {
                        let _ = s.script(&format!("DWGSCALE {n}"));
                    }
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(name);
    });
}

/// What mouse and keys do at this moment, the most needed first: a mouse button by its icon or a key, and the English text.
fn hints(s: &Session, places: bool) -> Vec<(&'static str, &'static str)> {
    let some = !s.selection.is_empty();
    let mut v = vec![];
    let Some(a) = s.ask() else {
        v.extend([("MOUSE_L", "Select"), ("MOUSE_R", "Menu")]);
        if places {
            v.push(("]", "Next"));
        }
        if s.env.again.is_some() {
            v.push((".", "Repeat"));
        }
        v.extend(if some { [("Shift", "Remove"), ("Esc", "Deselect")] } else { [("MOUSE_M", "Pan"), ("MOUSE_W", "Zoom")] });
        return v;
    };
    let mouse = !matches!(a.want, Want::Text | Want::Key);
    if mouse {
        v.push(("MOUSE_L", if matches!(a.want, Want::Select | Want::Pick) { "Select" } else { "Specify" }));
    }
    if a.enter || a.want == Want::Select && some {
        v.push((if mouse { "MOUSE_R" } else { "Enter" }, if a.default.is_some() { "Default" } else { "Done" }));
    }
    if a.want == Want::Select && some {
        v.push(("Shift", "Remove"));
    }
    if a.undo {
        v.push(("U", "Undo"));
    }
    v.push(("Esc", "Cancel"));
    v
}

fn hint(ui: &mut Ui, t: &Theme, what: &str, does: &str) {
    ui.spacing_mut().item_spacing.x = 3.0;
    if icons::has(what) {
        let (r, _) = ui.allocate_exact_size(vec2(15.0, 18.0), Sense::hover());
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(18.0, 18.0)), what, t.dim.0, t.accent.0);
    } else {
        let g = ui.painter().layout_no_wrap(what.into(), TextStyle::Small.resolve(ui.style()), t.dim.0);
        let (r, _) = ui.allocate_exact_size(vec2((g.size().x + 7.0).max(15.0), 16.0), Sense::hover());
        ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, t.dim.0), StrokeKind::Inside);
        ui.painter().galley(r.center() - g.size() / 2.0, g, t.dim.0);
    }
    ui.label(RichText::new(does).small().color(t.dim.0));
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(script: &str, more: &[&str]) -> Vec<(&'static str, &'static str)> {
        let mut s = Session::default();
        s.script(script).unwrap();
        more.iter().for_each(|w| s.submit(w));
        hints(&s, false)
    }

    #[test]
    fn hints_follow_the_question() {
        assert_eq!(told("", &[])[..2], [("MOUSE_L", "Select"), ("MOUSE_R", "Menu")]);
        // The first point of a line has to be given, after the second one it may end.
        assert_eq!(told("", &["LINE"]).last(), Some(&("Esc", "Cancel")));
        assert!(told("", &["LINE", "0,0", "10,0"]).contains(&("MOUSE_R", "Done")));
        assert!(!told("LINE 0,0 10,0", &["ERASE"]).contains(&("MOUSE_R", "Done")));
        assert!(told("LINE 0,0 10,0", &["ERASE", "#1"]).contains(&("MOUSE_R", "Done")));
        // Text has to be typed.
        assert!(told("TEXT 0,0 3 0 \"a\"", &["TEXTEDIT", "#1"]).contains(&("Enter", "Default")));
    }

    #[test]
    fn hints_are_translated() {
        let all = ["Select", "Menu", "Next", "Repeat", "Remove", "Deselect", "Pan", "Zoom", "Specify", "Default", "Done", "Undo", "Cancel"];
        assert!(shaku_engine::i18n::missing(all.map(String::from).to_vec()).is_empty());
        for i in ["OSNAP", "GRID", "ORTHO", "SNAPMODE", "POLAR", "OTRACK", "LWEIGHT", "HIDEOBJECTS", "UPDATE", "MOUSE_L", "MOUSE_R", "MOUSE_M", "MOUSE_W"] {
            assert!(icons::has(i), "{i}");
        }
    }
}
