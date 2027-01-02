//! Everything around the canvas: ribbon, panels, command line, dialogs.
use crate::app::{App, Tab};
use crate::icons;
use crate::panels;
use crate::{places, status};
use crate::theme::{Choice, RADIUS, Theme};
use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{
    self, Align, Align2, Button, CentralPanel, Color32, FontId, Frame, Key, Layout, Margin, Modifiers, Panel, Popup, Pos2, Rect, Response, RichText,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, WidgetText, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use shaku_core::style::aci_rgb;
use shaku_core::*;
use shaku_engine::i18n::{self, japanese, tr};
use shaku_engine::fields::{self, Field};
use shaku_engine::{Command, Line, Value, Want, cmd, find, input, m, search};
use shaku_host::recovery::Found;
use shaku_host::versions::{self, Version};
use shaku_io::Format;
use shaku_render::{Fill, Ink, Options, Pen, Sink, draw_entity, triangulate};
use shaku_symbols::{Category, LIBRARY, Symbol};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

/// Marks the system clipboard when objects were copied.
pub const CLIP: &str = "[Shaku]";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub ribbon: usize,
    /// Nothing but the drawing: the rest comes when it is asked for.
    pub clean: bool,
    // Under names of their own, as older settings had both open at the start.
    #[serde(rename = "library")]
    pub symbols: bool,
    #[serde(rename = "properties")]
    pub side: bool,
    /// The last two as they are left on the other kind of screen.
    other: (bool, bool),
}
impl Default for Panels {
    fn default() -> Self {
        Panels { ribbon: 0, clean: true, symbols: false, side: false, other: (false, true) }
    }
}
impl Panels {
    pub fn clean(&mut self, on: bool) {
        if on != self.clean {
            self.clean = on;
            let now = std::mem::replace(&mut self.other, (self.symbols, self.side));
            (self.symbols, self.side) = now;
        }
    }
}

pub enum Dialog {
    Settings,
    Unsaved,
    /// The file changed on disk since it was read.
    Overwrite,
    /// The file holds more than could be read: where to save, whether as R12, and what would go.
    Lossy(PathBuf, bool, String),
    Print,
    /// Drawings of a program that ended without saving them.
    Recover(Vec<Found>),
    /// A drawing, and what was in its file before it was saved over.
    History(PathBuf, Vec<Version>),
    Message(String),
    About,
}

pub struct State {
    /// Put the keyboard back to the command line.
    pub focus: bool,
    pub title: String,
    /// The list of places is shown.
    pub places: bool,
    /// The buttons lie over the drawing, on a clean screen.
    pub tools: bool,
    /// Where the heading is that they belong to.
    under: f32,
    /// All messages lie over the drawing, on a clean screen.
    pub history: bool,
    /// How many messages of which drawing have been read: longer answers go away after that.
    read: (u64, usize),
    search: String,
    category: Option<Category>,
    thumbs: HashMap<&'static str, Thumb>,
    /// Part of the ids of text fields; a new number drops what was typed.
    fields: u64,
    layer_search: String,
    pub quick: Option<panels::Quick>,
    pub finder: Option<panels::Finder>,
    pub connect: crate::connect::State,
    pub picked: Rc<Picked>,
    /// Line of the list of commands that Enter takes, once the arrow keys were used.
    chosen: Option<usize>,
    /// What was typed after the end of an input, for the next frame.
    later: Vec<egui::Event>,
    /// Width of each group of the ribbon by language, tab, title and whether it is small.
    widths: HashMap<(&'static str, usize, &'static str, bool), f32>,
}
impl Default for State {
    fn default() -> Self {
        State {
            focus: true,
            title: String::new(),
            places: false,
            tools: false,
            under: 0.0,
            history: false,
            read: (0, 0),
            search: String::new(),
            category: None,
            thumbs: HashMap::new(),
            fields: 0,
            layer_search: String::new(),
            quick: None,
            finder: None,
            connect: Default::default(),
            picked: Default::default(),
            chosen: None,
            later: vec![],
            widths: HashMap::new(),
        }
    }
}

impl State {
    pub fn round(&self) -> u64 {
        self.fields
    }
}

pub fn command_id() -> egui::Id {
    egui::Id::unique("command line")
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let bar = |m: Margin| Frame::new().fill(t.window.0).inner_margin(m);
    let side = Frame::new().fill(t.panel.0).inner_margin(Margin::same(6));
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        app.ui.fields += 1;
    }
    let p = prof::span("panels");
    pick_up(app);
    let clean = app.config.panels.clean;
    let mut over = None;
    if clean {
        let top = Panel::top("top").resizable(false).frame(bar(Margin::symmetric(6, 4))).show(ui, |ui| top(app, ui)).response.rect;
        Panel::bottom("status").resizable(false).frame(bar(Margin::symmetric(6, 3))).show(ui, |ui| status::show(app, ui));
        let line = Panel::bottom("line").resizable(false).frame(side).show(ui, |ui| {
            last_message(app, ui);
            prompt(app, ui);
        });
        over = Some((top, line.response.rect));
    } else {
        Panel::top("ribbon").resizable(false).frame(bar(Margin::symmetric(6, 4))).show(ui, |ui| {
            ui.horizontal(|ui| {
                headings(app, ui);
                ui.separator();
                quick(app, ui, true);
                around(app, ui, |_, _| {});
            });
            ui.add_space(3.0);
            tools(app, ui);
        });
        Panel::top("files").resizable(false).frame(bar(Margin::symmetric(6, 3))).show(ui, |ui| files(app, ui));
        Panel::bottom("status").resizable(false).frame(bar(Margin::symmetric(6, 3))).show(ui, |ui| status::show(app, ui));
        Panel::bottom("commands").resizable(true).default_size(96.0).size_range(52.0..=400.0).frame(side).show(ui, |ui| {
            Panel::bottom("prompt").resizable(false).show_separator_line(false).frame(Frame::new()).show(ui, |ui| prompt(app, ui));
            let all = app.tab().s.log.len();
            messages(app, ui, all.saturating_sub(300));
        });
    }
    if app.ui.places {
        Panel::bottom("places").resizable(true).default_size(130.0).size_range(70.0..=500.0).frame(side).show(ui, |ui| places::panel(app, ui));
    }
    if app.config.panels.symbols {
        Panel::left("symbols").resizable(true).default_size(236.0).size_range(130.0..=500.0).frame(side).show(ui, |ui| symbols(app, ui));
    }
    if app.config.panels.side {
        Panel::right("side").resizable(true).default_size(290.0).size_range(240.0..=480.0).frame(side).show(ui, |ui| {
            Panel::bottom("layers")
                .resizable(true)
                .default_size(270.0)
                .size_range(120.0..=700.0)
                .frame(Frame::new().fill(t.panel.0).inner_margin(Margin { top: 6, ..Margin::ZERO }))
                .show(ui, |ui| layers(app, ui));
            if panels::can_adjust(app) {
                Panel::bottom("adjust").resizable(false).frame(Frame::new().inner_margin(Margin { top: 6, bottom: 6, ..Margin::ZERO })).show(ui, |ui| panels::adjust(app, ui));
            }
            CentralPanel::no_frame().show(ui, |ui| properties(app, ui));
        });
    }
    if !clean || !app.tab().s.doc.tables().layouts.is_empty() {
        Panel::bottom("layouts").resizable(false).frame(bar(Margin::symmetric(6, 2))).show(ui, |ui| layouts(app, ui));
    }
    drop(p);
    let p = prof::span("canvas");
    CentralPanel::no_frame().show(ui, |ui| app.canvas(ui));
    drop(p);
    if let Some((top, line)) = over {
        overlays(app, ui.ctx(), top, line);
    }
    dialogs(app, ui.ctx());
    panels::quick(app, ui.ctx());
    panels::finder(app, ui.ctx());
    crate::prof::show(app, ui.ctx());

    let ctx = ui.ctx();
    let free = ctx.memory(|m| m.focused().is_none());
    if app.dialog.is_none() && (free || app.ui.focus) && !Popup::is_any_open(ctx) {
        ctx.memory_mut(|m| m.request_focus(command_id()));
        app.ui.focus = false;
    }
}

// ---- small widgets ------------------------------------------------------------

pub fn icon_button(ui: &mut Ui, t: &Theme, icon: &str, size: f32, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    plate(ui, t, r, &resp, on);
    let (c, a) = ink(t, &resp, on);
    icons::paint(ui.painter(), r.shrink(size * 0.12), icon, c, a);
    resp
}

pub fn plate(ui: &Ui, t: &Theme, r: Rect, resp: &Response, on: bool) {
    let fill = if on || resp.is_pointer_button_down_on() { t.accent.0 } else { t.hover.0 };
    if on || resp.hovered() {
        ui.painter().rect_filled(r, RADIUS as f32, fill);
    }
}
pub fn ink(t: &Theme, resp: &Response, on: bool) -> (Color32, Color32) {
    if on || resp.is_pointer_button_down_on() {
        (t.accent_ink.0, t.accent_ink.0)
    } else if resp.hovered() {
        (t.hover_ink.0, t.hover_ink.0)
    } else {
        (t.icon.0, t.icon_accent.0)
    }
}

/// Icon with its name below.
fn big_button(ui: &mut Ui, t: &Theme, c: &Command, on: bool) -> Response {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let g = ui.painter().layout(c.title().into(), font, t.text.0, 74.0);
    let w = (g.size().x + 8.0).max(46.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), Sense::click());
    plate(ui, t, r, &resp, on);
    let (col, acc) = ink(t, &resp, on);
    let icon = Rect::from_center_size(pos2(r.center().x, r.top() + 17.0), vec2(28.0, 28.0));
    icons::paint(ui.painter(), icon, c.name, col, acc);
    let at = pos2(r.center().x - g.size().x / 2.0, r.top() + 33.0);
    let col = if on || resp.hovered() { col } else { t.text.0 };
    ui.painter().with_clip_rect(r).galley_with_override_text_color(at, g, col);
    resp
}

pub fn tip(r: Response, c: &Command) -> Response {
    let alias = c.short().map(|a| format!(" ({a})")).unwrap_or_default();
    r.on_hover_text(format!("{}\n{}{alias}", c.title(), c.name))
}

/// Text field that hands over its content once, when Enter is pressed or it
/// is left. Escape drops what was typed.
pub fn field(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, round: u64, value: &str, width: f32) -> Option<String> {
    let id = egui::Id::unique(("field", salt, round));
    let kept = ui.data(|d| d.get_temp::<String>(id));
    let mut s = kept.clone().unwrap_or_else(|| value.to_string());
    let r = typing(ui, TextEdit::singleline(&mut s).id(id).desired_width(width));
    if r.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (s != value).then_some(s);
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, s));
    }
    None
}

/// The same for a number. Returns whether it changed.
pub fn number(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, round: u64, v: &mut f64) -> bool {
    let w = ui.available_width().min(200.0);
    match field(ui, salt, round, &input::fmt(*v), w).and_then(|s| input::number(&input::normalize(&s))) {
        Some(n) if n != *v => {
            *v = n;
            true
        }
        _ => false,
    }
}

pub fn swatch(ui: &mut Ui, c: Color32, size: egui::Vec2, edge: Color32) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    ui.painter().rect(r, 0.0, c, Stroke::new(1.0, edge), StrokeKind::Inside);
    resp
}

pub fn color32(c: Color, theme: &Theme) -> Color32 {
    match c {
        Color::Aci(7) | Color::ByLayer | Color::ByBlock => theme.ink.0,
        Color::Aci(i) => {
            let Rgb(r, g, b) = aci_rgb(i);
            Color32::from_rgb(r, g, b)
        }
        Color::True(Rgb(r, g, b)) => Color32::from_rgb(r, g, b),
    }
}

/// Palette of the 255 numbered colours.
fn palette(ui: &mut Ui, t: &Theme, by_layer: bool, round: u64) -> Option<Color> {
    let mut out = None;
    if by_layer && ui.button(t!("ByLayer")).clicked() {
        out = Some(Color::ByLayer);
    }
    ui.spacing_mut().item_spacing = vec2(1.0, 1.0);
    let mut cell = |ui: &mut Ui, i: u8, s: f32| {
        let c = Color::Aci(i);
        if swatch(ui, color32(c, t), vec2(s, s), t.window.0).on_hover_text(input::color_name(c)).clicked() {
            out = Some(c);
        }
    };
    ui.horizontal(|ui| (1..=9).for_each(|i| cell(ui, i, 24.0)));
    ui.add_space(4.0);
    for row in [8, 6, 4, 2, 0, 1, 3, 5, 7, 9] {
        ui.horizontal(|ui| (1..25).for_each(|c| cell(ui, c * 10 + row, 12.0)));
    }
    ui.horizontal(|ui| (250..=255).for_each(|i| cell(ui, i, 24.0)));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("#rrggbb ");
        if let Some(s) = field(ui, "true colour", round, "", 90.0) {
            out = input::color(&s).or(out);
        }
    });
    if out.is_some() {
        ui.close();
    }
    out
}

pub const WEIGHTS: [u16; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

pub fn weight_name(w: Option<u16>) -> String {
    w.map_or_else(|| t!("ByLayer").into(), |w| format!("{:.2} mm", w as f64 / 100.0))
}
fn weight_combo(ui: &mut Ui, id: &str, now: Option<u16>, mixed: bool, width: f32) -> Option<Option<u16>> {
    let mut out = None;
    let text = if mixed { "*".into() } else { weight_name(now) };
    egui::ComboBox::from_id_salt(id).selected_text(text).width(width).show_ui(ui, |ui| {
        for w in std::iter::once(None).chain(WEIGHTS.iter().map(|w| Some(*w))) {
            if ui.selectable_label(!mixed && w == now, weight_name(w)).clicked() {
                out = Some(w);
            }
        }
    });
    out
}

fn linetype_combo(ui: &mut Ui, id: &str, doc: &Document, now: &str, width: f32, by_layer: bool) -> Option<LinetypeRef> {
    let mut out = None;
    let shown = if now == "BYLAYER" { t!("ByLayer") } else { now };
    egui::ComboBox::from_id_salt(id).selected_text(shown).width(width).show_ui(ui, |ui| {
        if by_layer && ui.selectable_label(now == "BYLAYER", t!("ByLayer")).clicked() {
            out = Some(LinetypeRef::ByLayer);
        }
        for l in &doc.tables().linetypes {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(60.0, 14.0), Sense::hover());
                sample(ui, r, &l.pattern);
                if ui.selectable_label(*l.name == *now, &*l.name).clicked() {
                    out = Some(LinetypeRef::Named(l.name.clone()));
                    ui.close();
                }
            });
        }
    });
    out
}

/// A short piece of a linetype.
fn sample(ui: &Ui, r: Rect, pattern: &[f64]) {
    let s = Stroke::new(1.0, ui.visuals().text_color());
    let total: f64 = pattern.iter().map(|p| p.abs()).sum();
    let mut x = 0.0f32;
    if total <= 0.0 {
        ui.painter().hline(r.x_range(), r.center().y, s);
        return;
    }
    let k = (r.width() / 1.6) as f64 / total;
    for p in pattern.iter().cycle().take(200) {
        let l = ((p.abs() * k) as f32).max(1.0);
        if *p >= 0.0 {
            ui.painter().hline(r.left() + x..=(r.left() + x + l).min(r.right()), r.center().y, s);
        }
        x += l;
        if x >= r.width() {
            break;
        }
    }
}

// ---- ribbon ---------------------------------------------------------------------

type Part = (&'static str, &'static [&'static str], &'static [&'static str]);

#[rustfmt::skip]
const HOME: &[Part] = &[
    ("Draw", &["LINE", "PLINE", "CIRCLE", "ARC", "RECTANG"], &["POLYGON", "ELLIPSE", "SPLINE", "MLINE", "DOOR", "WINDOW", "POINT", "HATCH", "XLINE", "BOUNDARY"]),
    ("Modify", &["MOVE", "COPY", "TRIM", "ERASE"], &["ROTATE", "MIRROR", "SCALE", "STRETCH", "EXTEND", "BREAK", "FILLET", "CHAMFER", "OFFSET", "ARRAY", "JOIN", "EXPLODE"]),
    ("Annotate", &["TEXT", "DIM"], &["MTEXT", "TEXTEDIT", "DIMLINEAR", "LEADER"]),
    ("Properties", &[], &["LAYER"]),
    ("Blocks", &[], &["BLOCK", "INSERT", "SYMBOL", "MATCHPROP", "CHPROP"]),
    ("Utilities", &[], &["DIST", "AREA", "ID", "LIST", "CHECK", "COMPARE"]),
];
#[rustfmt::skip]
const EDIT: &[Part] = &[
    ("Selection", &["SELECTSIMILAR", "QSELECT", "FIND"], &["SELECTINVERT"]),
    ("Layers", &["LAYISO", "LAYUNISO"], &["LAYMCUR", "LAYOFF", "LAYON", "LAYFRZ", "LAYTHW", "LAYLCK", "LAYULK", "LAYMCH", "LAYMRG"]),
    ("Objects", &["ISOLATEOBJECTS", "UNISOLATEOBJECTS"], &["HIDEOBJECTS", "DRAWORDER", "GROUP", "UNGROUP"]),
    ("Modify", &["AGAIN", "ALIGN", "WALLJOIN"], &["PEDIT", "LENGTHEN", "BLEND", "ARRAYPATH", "ARRANGE", "DISTRIBUTE", "MATCHPROP", "CHPROP", "DIVIDE", "MEASURE", "OVERKILL", "HATCHEDIT"]),
];
/// What comes from elsewhere, and what is used many times.
#[rustfmt::skip]
const INSERT: &[Part] = &[
    ("Blocks", &["INSERT", "BLOCK", "SYMBOL"], &["ATTDEF", "BLOCKREPLACE", "WBLOCK", "COUNT"]),
    ("Reference", &["XATTACH", "IMAGEATTACH"], &[]),
];
#[rustfmt::skip]
const ANNOTATE: &[Part] = &[
    ("Text", &["TEXT", "MTEXT", "TEXTEDIT", "LEADER", "TABLE"], &[]),
    ("Dimensions", &["DIM", "DIMLINEAR", "DIMALIGNED", "DIMCONTINUE", "DIMRADIUS", "DIMDIAMETER", "DIMANGULAR"], &["DIMBASELINE", "DIMORDINATE", "DIMARC", "QDIM", "DIMSPACE", "TOLERANCE"]),
    ("Markup", &[], &["CENTERMARK", "CENTERLINE", "REVCLOUD", "WIPEOUT", "BREAKLINE", "ROOMTAG"]),
    ("Sheet", &["DWGSCALE", "PAPER", "FRAME"], &[]),
    ("Sizes", &["TEXTSIZE", "DIMSTYLE", "LTSCALE"], &[]),
    ("Hatch", &["HATCH"], &[]),
];
/// The library for all fields, and what joins and counts its symbols.
const SYMBOLS: &[Part] = &[
    ("Symbols", &["SYMBOL"], &[]),
    ("Fields", &[], &[]),
    ("Connect", &["WIRE", "PIPE"], &[]),
    ("Circuits", &["LADDER", "WIRENUM", "COILREF"], &[]),
    ("Quantities", &["PARTS", "COUNT"], &[]),
];
const VIEW: &[Part] = &[("Zoom", &["ZOOM", "PAN"], &[]), ("Layouts", &["LAYOUT", "MVIEW", "VPLAYER", "MODEL"], &[]), ("Appearance", &["THEME", "OPTIONS"], &[]), ("Tidy up", &["PURGE"], &[])];

/// Everything above the drawing in one row, on a clean screen.
fn top(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        // What the menu has as well makes room for the files.
        let all = ui.available_width() > 900.0;
        headings(app, ui);
        ui.separator();
        quick(app, ui, all);
        ui.separator();
        around(app, ui, files);
    });
}

/// What is shown around the drawing, at the right end of the top row, and the rest of the row.
fn around(app: &mut App, ui: &mut Ui, rest: impl FnOnce(&mut App, &mut Ui)) {
    let t = app.theme.clone();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let p = &mut app.config.panels;
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let clean = p.clean;
        let icon = if clean { "CLEANSCREENOFF" } else { "CLEANSCREENON" };
        if icon_button(ui, &t, icon, 24.0, false).on_hover_text(format!("{} ({cmd}0)", t!("Clean screen"))).clicked() {
            p.clean(!clean);
            app.ui.tools = false;
        }
        let p = &mut app.config.panels;
        for (icon, name, on) in [("LAYER", format!("{} ({cmd}1)", t!("Properties and layers")), &mut p.side), ("SYMBOL", t!("Symbols").into(), &mut p.symbols)] {
            *on ^= icon_button(ui, &t, icon, 24.0, *on).on_hover_text(name).clicked();
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| rest(app, ui));
    });
}

/// What lies over the drawing for a while, so that the drawing never moves.
fn overlays(app: &mut App, ctx: &egui::Context, top: Rect, line: Rect) {
    let t = app.theme.clone();
    let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
    let area = |id: &str| egui::Area::new(egui::Id::unique(id)).order(egui::Order::Middle);
    let frame = |c: Color32| Frame::new().fill(c).stroke(Stroke::new(1.0, t.border.0)).inner_margin(Margin::same(6));
    if app.ui.tools {
        // Under its heading, and no wider than it has to be: what lies behind is the drawing.
        let most = top.width() - 14.0;
        let wide = tools_width(app).map_or(most, |w| w.min(most));
        let x = app.ui.under.min(top.right() - wide - 14.0).max(top.left());
        let r = area("tools").fixed_pos(pos2(x, top.bottom())).show(ctx, |ui| {
            frame(t.window.0).show(ui, |ui| {
                ui.set_width(wide);
                tools(app, ui);
            });
        });
        let out = |p: Pos2| !r.response.rect.contains(p) && !top.contains(p);
        if pressed.is_some_and(out) && !Popup::is_any_open(ctx) {
            app.ui.tools = false;
        }
    }
    let (key, busy) = (app.tab().key(), !app.input.is_empty() || app.tab().s.command().is_some());
    let log = &app.tab().s.log;
    let (all, answer) = (log.len(), log.iter().rev().take_while(|l| !matches!(l, Line::Echo(_))).count());
    if app.ui.read.0 != key {
        app.ui.read = (key, 0);
    }
    // One line has room below.
    let long = answer > 1 && all > app.ui.read.1;
    if app.ui.history || long && !busy {
        let from = if app.ui.history { all.saturating_sub(300) } else { all - answer };
        let r = area("history").pivot(Align2::LEFT_BOTTOM).fixed_pos(line.left_top()).show(ctx, |ui| {
            frame(t.panel.0).show(ui, |ui| {
                ui.set_width((line.width() - 14.0).min(760.0));
                ui.set_height(if app.ui.history { 260.0 } else { answer.min(12) as f32 * 18.0 });
                messages(app, ui, from);
            });
        });
        let out = pressed.is_some_and(|p| !r.response.rect.contains(p) && !line.contains(p));
        app.ui.history &= !out;
        if out {
            app.ui.read.1 = all;
        }
    }
    if busy || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.ui.read.1 = all;
    }
}

/// The last line of the history. A click shows the others.
fn last_message(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let (s, c) = app.tab().s.log.last().map_or((String::new(), t.dim.0), |l| message(l, &t));
    let s = RichText::new(s.replace('\n', " ")).color(c);
    let r = ui.add(egui::Label::new(s).truncate().selectable(false).sense(Sense::click()));
    if r.on_hover_text(t!("Click to see all messages")).clicked() {
        app.ui.history ^= true;
    }
}

/// What is needed at any time. The files only if there is room.
fn quick(app: &mut App, ui: &mut Ui, all: bool) {
    let t = app.theme.clone();
    for (icon, name) in [("NEW", "New"), ("OPEN", "Open…"), ("SAVE", "Save"), ("PLOT", "Plot…")].into_iter().filter(|_| all) {
        if icon_button(ui, &t, icon, 24.0, false).on_hover_text(tr(name)).clicked() {
            match icon {
                "NEW" | "PLOT" => app.run(icon),
                "OPEN" => app.open_dialog(),
                _ => {
                    app.save();
                }
            }
        }
    }
    for name in ["UNDO", "REDO"] {
        let Some(c) = find(name) else { continue };
        let tab = app.tab();
        let d = &tab.s.doc;
        let can = if name == "UNDO" { d.can_undo() || d.is_open() || tab.live.as_ref().is_some_and(|f| f.can_undo()) } else { d.can_redo() };
        let r = ui.add_enabled_ui(can, |ui| tip(icon_button(ui, &t, name, 24.0, false), c)).inner;
        if r.clicked() {
            if name == "UNDO" { app.undo() } else { app.tab().s.redo() }
        }
    }
}

fn headings(app: &mut App, ui: &mut Ui) {
    let clean = app.config.panels.clean;
    MenuButton::from_button(Button::selectable(false, t!("File"))).ui(ui, |ui| file_menu(app, ui));
    // The numbers are kept in the settings.
    for (i, n) in [(0, t!("Home")), (4, t!("Edit")), (5, t!("Insert")), (1, t!("Annotate")), (2, t!("Symbols")), (3, t!("View"))] {
        let on = app.config.panels.ribbon == i && (app.ui.tools || !clean);
        let r = ui.selectable_label(on, n);
        // As with menus, the next one opens when the pointer comes to it.
        let slide = clean && app.ui.tools && !on && r.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        if r.clicked() || slide {
            app.config.panels.ribbon = i;
            app.ui.tools = clean && !on;
            app.ui.under = r.rect.left();
        }
    }
}

fn parts(app: &App) -> &'static [Part] {
    match app.config.panels.ribbon {
        1 => ANNOTATE,
        2 => SYMBOLS,
        3 => VIEW,
        4 => EDIT,
        5 => INSERT,
        _ => HOME,
    }
}

/// Beside each group.
const EDGE: f32 = 13.0;

/// With all names, once each group has been shown.
fn tools_width(app: &App) -> Option<f32> {
    parts(app).iter().map(|p| Some(app.ui.widths.get(&(i18n::lang(), app.config.panels.ribbon, p.0, false))? + EDGE)).sum()
}

/// The buttons under the headings.
fn tools(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let parts = parts(app);
    // In a narrow window the last groups give up their names first. Widths are known once a
    // group has been shown.
    let key = |p: &Part, small: bool| (i18n::lang(), app.config.panels.ribbon, p.0, small);
    let keys: Vec<_> = parts.iter().map(|p| [key(p, false), key(p, true)]).collect();
    let width = |large: usize| keys.iter().enumerate().map(|(i, k)| app.ui.widths.get(&k[(i >= large) as usize]).unwrap_or(&0.0) + EDGE).sum::<f32>();
    let large = (0..=parts.len()).rev().find(|n| width(*n) <= ui.available_width()).unwrap_or(0);
    ScrollArea::horizontal().auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            for (i, p) in parts.iter().enumerate() {
                let w = part(app, ui, &t, p, i >= large);
                if app.ui.widths.insert(keys[i][(i >= large) as usize], w) != Some(w) {
                    ui.ctx().request_repaint();
                }
                let (r, _) = ui.allocate_exact_size(vec2(9.0, 74.0), Sense::hover());
                ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1.0, t.border.0));
            }
        });
    });
}

/// A group of the ribbon. Returns its width.
fn part(app: &mut App, ui: &mut Ui, t: &Theme, (title, big, small): &Part, tight: bool) -> f32 {
    let (big, small) = if tight { (&[][..], [*big, *small].concat()) } else { (*big, small.to_vec()) };
    let running = app.tab().s.command().map(|c| c.name);
    ui.vertical(|ui| {
        let r = ui.horizontal_top(|ui| {
            ui.set_height(58.0);
            for c in big.iter().filter_map(|n| find(n)) {
                if tip(big_button(ui, t, c, running == Some(c.name)), c).clicked() {
                    app.run(c.name);
                }
            }
            if *title == "Properties" {
                return current(app, ui, t);
            }
            if *title == "Zoom" {
                view_buttons(app, ui, t);
            }
            if *title == "Fields" {
                fields_of_symbols(app, ui, tight);
            }
            if !small.is_empty() {
                ui.vertical(|ui| {
                    for row in small.chunks(small.len().div_ceil(2)) {
                        ui.horizontal(|ui| {
                            for c in row.iter().filter_map(|n| find(n)) {
                                if tip(icon_button(ui, t, c.name, 28.0, running == Some(c.name)), c).clicked() {
                                    app.run(c.name);
                                }
                            }
                        });
                    }
                });
            }
        });
        let name = ui.painter().layout_no_wrap(tr(title).into(), egui::TextStyle::Small.resolve(ui.style()), t.dim.0);
        let (row, _) = ui.allocate_exact_size(vec2(r.response.rect.width().max(name.size().x), 14.0), Sense::hover());
        ui.painter().galley(row.center() - name.size() / 2.0, name, t.dim.0);
        row.width()
    })
    .inner
}

/// A click shows the symbols of a field in the panel.
fn fields_of_symbols(app: &mut App, ui: &mut Ui, tight: bool) {
    let now = app.ui.category.filter(|_| app.config.panels.symbols);
    let mut go = None;
    let one = |ui: &mut Ui, c: &Category| ui.selectable_label(now == Some(*c), tr(c.key())).clicked().then_some(*c);
    if tight {
        ui.menu_button(t!("Fields"), |ui| Category::ALL.iter().for_each(|c| go = go.or(one(ui, c))));
    } else {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().button_padding.y = 0.0;
        for col in Category::ALL.chunks(3) {
            ui.vertical(|ui| col.iter().for_each(|c| go = go.or(one(ui, c))));
        }
    }
    if go.is_some() {
        app.ui.category = go;
        app.config.panels.symbols = true;
        app.ui.tools = false;
    }
}

/// Layer, colour, linetype and weight: of the selection, or for new objects.
fn current(app: &mut App, ui: &mut Ui, t: &Theme) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.horizontal(|ui| {
            if tip(icon_button(ui, t, "LAYER", 24.0, false), find("LAYER").expect("exists")).clicked() {
                app.config.panels.side = true;
            }
            layer_combo(app, ui, t, "ribbon layer", 190.0);
        });
        ui.horizontal(|ui| {
            color_picker(app, ui, t, "ribbon", 70.0);
            line_pickers(app, ui, "ribbon", 74.0);
        });
    });
}

fn view_buttons(app: &mut App, ui: &mut Ui, t: &Theme) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if icon_button(ui, t, "EXTENTS", 28.0, false).on_hover_text(t!("Zoom extents")).clicked() {
                let x = app.tab();
                x.canvas.zoom_extents(&x.s.doc);
            }
            if icon_button(ui, t, "UNDO", 28.0, false).on_hover_text(t!("Zoom previous")).clicked() {
                app.tab().canvas.zoom_previous();
            }
        });
        ui.horizontal(|ui| {
            for (icon, k) in [("PLUS", 1.5), ("MINUS", 1.0 / 1.5)] {
                if icon_button(ui, t, icon, 28.0, false).clicked() {
                    app.tab().canvas.zoom_by(k);
                }
            }
        });
    });
}

fn file_menu(app: &mut App, ui: &mut Ui) {
    let item = |ui: &mut Ui, s: &str, keys: &str| ui.add(Button::new(s).shortcut_text(keys.to_string())).clicked();
    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
    if item(ui, t!("New"), &format!("{cmd}N")) {
        app.run("NEW");
    }
    if item(ui, t!("Open…"), &format!("{cmd}O")) {
        ui.close();
        app.open_dialog();
    }
    ui.menu_button(t!("Open recent"), |ui| {
        if app.config.recent.is_empty() {
            ui.weak(t!("None"));
        }
        for p in app.config.recent.clone() {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            if ui.button(name).on_hover_text(p.display().to_string()).clicked() {
                app.open(&p);
            }
        }
    });
    ui.separator();
    if item(ui, t!("Save"), &format!("{cmd}S")) {
        ui.close();
        app.save();
    }
    ui.menu_button(t!("Save as"), |ui| {
        for (n, f) in [("Shaku (.shaku)", Format::Shaku), ("Jw_cad (.jww)", Format::Jww), ("AutoCAD DXF 2007 (.dxf)", Format::Dxf), ("DXF R12 (.dxf)", Format::DxfR12)] {
            if ui.button(n).clicked() {
                ui.close();
                app.save_as(f);
            }
        }
    });
    ui.menu_button(t!("Export"), |ui| {
        for e in files_out() {
            if ui.button(e.1).clicked() {
                ui.close();
                app.export(e.0);
            }
        }
        ui.separator();
        ui.checkbox(&mut app.config.mono, t!("Black and white"));
    });
    if item(ui, t!("Drawing history…"), "") {
        app.run("DWGHISTORY");
    }
    if item(ui, t!("Compare drawings…"), "") {
        app.run("COMPARE");
    }
    if item(ui, t!("Plot…"), &format!("{cmd}P")) {
        app.run("PLOT");
    }
    ui.separator();
    if item(ui, t!("Options…"), &format!("{cmd},")) {
        app.ui.connect.shown = false;
        app.dialog = Some(Dialog::Settings);
    }
    if item(ui, t!("Connect AI apps…"), "") {
        crate::connect::open(app);
    }
    if ui.button(t!("About Shaku")).clicked() {
        app.dialog = Some(Dialog::About);
    }
    ui.separator();
    if item(ui, t!("Close"), &format!("{cmd}W")) {
        app.close(app.now);
    }
    if item(ui, t!("Quit"), &format!("{cmd}Q")) {
        app.quit();
    }
}

fn files_out() -> [(&'static str, &'static str); 4] {
    [("pdf", "PDF (.pdf)"), ("svg", "SVG (.svg)"), ("png", "PNG (.png)"), ("csv", t!("Parts list (.csv)"))]
}

fn files(app: &mut App, ui: &mut Ui) {
    let (mut go, mut shut) = (None, None);
    let label = |x: &Tab| format!("{}{}", if x.dirty() { "● " } else { "" }, x.title());
    let font = egui::TextStyle::Button.resolve(ui.style());
    let wide = |s: String| ui.painter().layout_no_wrap(s, font.clone(), Color32::WHITE).size().x;
    let need: f32 = app.tabs.iter().map(|x| wide(label(x)) + 46.0).sum();
    if need + 24.0 > ui.available_width() {
        // Where they do not fit side by side, the one that is shown has its name there and the others are in a list.
        let mut new = false;
        let n = app.tabs.len();
        let text = if n > 1 { format!("{}/{n}  {}", app.now + 1, label(&app.tabs[app.now])) } else { label(&app.tabs[app.now]) };
        let b = Button::selectable(true, text).truncate();
        MenuButton::from_button(b).ui(ui, |ui| {
            for (i, x) in app.tabs.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.add(Button::new("×").frame(false)).on_hover_text(t!("Close")).clicked() {
                        shut = Some(i);
                        ui.close();
                    }
                    if ui.selectable_label(i == app.now, label(x)).clicked() {
                        go = Some(i);
                        ui.close();
                    }
                });
            }
            ui.separator();
            new = ui.button(t!("New")).clicked();
        });
        if new {
            app.run("NEW");
        }
    } else {
        ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, x) in app.tabs.iter().enumerate() {
                    let name = label(x);
                    let r = ui.selectable_label(i == app.now, name);
                    let r = if let Some(p) = &x.path { r.on_hover_text(p.display().to_string()) } else { r };
                    if r.clicked() {
                        go = Some(i);
                    }
                    if r.middle_clicked() || ui.add(Button::new("×").frame(false)).on_hover_text(t!("Close")).clicked() {
                        shut = Some(i);
                    }
                    ui.add_space(4.0);
                }
                if ui.add(Button::new("+").frame(false)).on_hover_text(t!("New")).clicked() {
                    app.run("NEW");
                }
            });
        });
    }
    if let Some(i) = go {
        app.show_tab(i);
        app.ui.focus = true;
    }
    if let Some(i) = shut {
        app.close(i);
    }
}

/// The model and the layouts, below the drawing as in AutoCAD.
fn layouts(app: &mut App, ui: &mut Ui) {
    let round = app.ui.fields;
    let d = &app.tab().s.doc;
    let now = d.space();
    let list: Vec<(Space, String)> = d.tables().layouts.iter().map(|l| (l.id, l.name.clone())).collect();
    let mut act = None;
    ScrollArea::horizontal().show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.selectable_label(now == MODEL, t!("Model")).clicked() {
                act = Some("MODEL".to_string());
            }
            for (id, name) in &list {
                let r = ui.selectable_label(now == *id, name);
                if r.clicked() {
                    act = Some(format!("LAYOUT S \"{name}\""));
                }
                r.context_menu(|ui| {
                    ui.menu_button(t!("Rename"), |ui| {
                        if let Some(new) = field(ui, ("layout", id), round, name, 160.0) {
                            act = Some(format!("LAYOUT R \"{name}\" \"{}\"", new.replace('"', "")));
                            ui.close();
                        }
                    });
                    for (key, label) in [("C", t!("Copy")), ("D", t!("Delete"))] {
                        if ui.button(label).clicked() {
                            act = Some(format!("LAYOUT {key} \"{name}\"{}", if key == "C" { " _" } else { "" }));
                            ui.close();
                        }
                    }
                });
            }
            if ui.add(Button::new("+").frame(false)).on_hover_text(t!("New layout with a view of the whole model")).clicked() {
                let n = cmd::next_name(&app.tab().s.doc);
                act = Some(format!("LAYOUT N \"{n}\"\nLAYOUT S \"{n}\"\nMVIEW F"));
            }
        });
    });
    if let Some(script) = act {
        let s = &mut app.tab().s;
        // A new layout with its viewport is one step to undo.
        if let Err(e) = s.script_atomic("LAYOUT", &script) {
            s.log.push(Line::Error(e));
        }
        app.ui.focus = true;
    }
}

// ---- properties -------------------------------------------------------------------

/// Change the selected objects, or what new ones get.
fn set_props(app: &mut App, f: impl Fn(&mut Props)) {
    let s = &mut app.tab().s;
    let ids: Vec<Id> = s.selection.iter().copied().filter(|i| s.doc.get(*i).is_some_and(|e| s.doc.is_editable(*i, e))).collect();
    if ids.is_empty() && !s.selection.is_empty() {
        return s.error(m!("The selected objects are on locked layers"));
    }
    let r = s.edit("CHPROP", |d| {
        if ids.is_empty() {
            let mut p = d.current_props();
            f(&mut p);
            if p.layer != d.tables().current_layer {
                cmd::set_current(d, p.layer)?;
            }
            let t = d.tables_mut();
            (t.current.color, t.current.linetype, t.current.weight) = (p.color, p.linetype, p.weight);
        }
        for i in ids {
            if let Some(e) = d.get(i) {
                let mut e = (**e).clone();
                f(&mut e.props);
                d.replace(i, e);
            }
        }
        Ok(())
    });
    if let Err(e) = r {
        s.error(e);
    }
}

/// The selection and its common properties; `None` where they differ. Kept, as gathering them
/// from many objects takes longer than a frame may.
#[derive(Default)]
pub struct Picked {
    /// Drawing, revision and layout.
    of: Option<(u64, u64, Space)>,
    ids: Vec<Id>,
    pub layer: Option<LayerId>,
    color: Option<Color>,
    linetype: Option<LinetypeRef>,
    weight: Option<Option<u16>>,
    fields: Vec<(Field, Option<Value>)>,
}

fn pick_up(app: &mut App) {
    let tab = &app.tabs[app.now];
    let (of, s) = (Some((tab.key(), tab.s.doc.revision(), tab.s.doc.space())), &tab.s);
    let old = &app.ui.picked;
    if old.of == of && old.ids.len() == s.selection.len() && old.ids.iter().eq(&s.selection) {
        return;
    }
    let ids: Vec<Id> = s.selection.iter().copied().collect();
    let one = s.doc.current_props();
    let all: Vec<&Props> = ids.iter().filter_map(|i| s.doc.get(*i)).map(|e| &e.props).collect();
    let first = all.first().copied().unwrap_or(&one).clone();
    let new = Picked {
        of,
        layer: all.iter().all(|p| p.layer == first.layer).then_some(first.layer),
        color: all.iter().all(|p| p.color == first.color).then_some(first.color),
        linetype: all.iter().all(|p| p.linetype == first.linetype).then_some(first.linetype.clone()),
        weight: all.iter().all(|p| p.weight == first.weight).then_some(first.weight),
        fields: fields::common(&s.doc, &ids),
        ids,
    };
    app.ui.picked = Rc::new(new);
}

pub fn layer_combo(app: &mut App, ui: &mut Ui, t: &Theme, id: &str, width: f32) {
    let c = app.ui.picked.clone();
    let d = &app.tab().s.doc;
    let list: Vec<(LayerId, String, Color)> = d.tables().layers.iter().map(|(i, l)| (*i, l.name.clone(), l.color)).collect();
    let text = c.layer.map_or("*".to_string(), |l| d.tables().layer(l).name.clone());
    let mut pick = None;
    egui::ComboBox::from_id_salt(id).selected_text(text).width(width).height(400.0).show_ui(ui, |ui| {
        for (i, n, col) in &list {
            ui.horizontal(|ui| {
                swatch(ui, color32(*col, t), vec2(12.0, 12.0), t.border.0);
                if ui.selectable_label(c.layer == Some(*i), n).clicked() {
                    pick = Some(*i);
                    ui.close();
                }
            });
        }
    });
    if let Some(l) = pick {
        set_props(app, |p| p.layer = l);
    }
}

fn color_picker(app: &mut App, ui: &mut Ui, t: &Theme, id: &str, width: f32) {
    let c = app.ui.picked.clone();
    let text = match c.color {
        None => "*".into(),
        Some(Color::ByLayer) => t!("ByLayer").to_string(),
        Some(c) => input::color_name(c),
    };
    let shown = match (c.color, c.layer) {
        (Some(Color::ByLayer), Some(l)) => app.tab().s.doc.tables().layer(l).color,
        (Some(c), _) => c,
        _ => Color::Aci(8),
    };
    let r = ui.push_id(id, |ui| {
        ui.horizontal(|ui| {
            let a = swatch(ui, color32(shown, t), vec2(18.0, 18.0), t.border.0);
            let b = ui.add(Button::new(text).truncate().min_size(vec2(width, 0.0)));
            a.union(b)
        })
        .inner
    });
    let round = app.ui.fields;
    if let Some(Some(c)) = Popup::menu(&r.inner).show(|ui| palette(ui, t, true, round)).map(|r| r.inner) {
        set_props(app, |p| p.color = c);
    }
}

fn line_pickers(app: &mut App, ui: &mut Ui, id: &str, width: f32) {
    let c = app.ui.picked.clone();
    let now = match &c.linetype {
        None => "*".to_string(),
        Some(LinetypeRef::Named(n)) => n.to_string(),
        Some(_) => "BYLAYER".into(),
    };
    if let Some(l) = linetype_combo(ui, &format!("{id} lt"), &app.tab().s.doc, &now, width, true) {
        set_props(app, |p| p.linetype = l.clone());
    }
    if let Some(w) = weight_combo(ui, &format!("{id} lw"), c.weight.flatten(), c.weight.is_none(), width) {
        set_props(app, |p| p.weight = w);
    }
}

/// Room for the name of a value in the panels.
const LABEL: f32 = 124.0;

pub fn row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(LABEL, 20.0), Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().with_clip_rect(r).text(r.left_center(), Align2::LEFT_CENTER, name, font, ui.visuals().weak_text_color());
        add(ui)
    })
    .inner
}

/// A text field with a visible edge while typing: egui draws that edge in the colour of
/// selected text, which can hardly be seen on a field.
pub fn typing(ui: &mut Ui, field: TextEdit) -> Response {
    let r = ui.add(field);
    if r.has_focus() {
        let v = ui.visuals();
        ui.painter().rect_stroke(r.rect, v.widgets.active.corner_radius, Stroke::new(1.0, v.selection.bg_fill), egui::StrokeKind::Inside);
    }
    r
}

pub fn heading(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = ui.visuals().widgets.inactive.fg_stroke.color;
    ui.label(RichText::new(s).color(c))
}

fn properties(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let picked = app.ui.picked.clone();
    let ids = &picked.ids;
    ScrollArea::vertical().id_salt("properties").auto_shrink([false, false]).min_scrolled_height(0.0).show(ui, |ui| {
        let one = if let [i] = ids[..] { app.tab().s.doc.get(i).cloned().map(|e| (i, e)) } else { None };
        match (&one, ids.len()) {
            (Some((i, e)), _) => heading(ui, format!("{}  #{i}", kind_name(&e.kind))),
            (_, 0) => heading(ui, t!("New objects")),
            (_, n) => heading(ui, m!("{} objects", n).to_string()),
        };
        ui.add_space(4.0);
        let w = ui.available_width() - LABEL - 16.0;
        row(ui, t!("Layer"), |ui| layer_combo(app, ui, &t, "layer", w));
        row(ui, t!("Color"), |ui| color_picker(app, ui, &t, "side", w - 24.0));
        let c = app.ui.picked.clone();
        row(ui, t!("Linetype"), |ui| {
            let now = match &c.linetype {
                None => "*".to_string(),
                Some(LinetypeRef::Named(n)) => n.to_string(),
                Some(_) => "BYLAYER".into(),
            };
            if let Some(l) = linetype_combo(ui, "side lt", &app.tab().s.doc, &now, w, true) {
                set_props(app, |p| p.linetype = l.clone());
            }
        });
        row(ui, t!("Lineweight"), |ui| {
            if let Some(v) = weight_combo(ui, "side lw", c.weight.flatten(), c.weight.is_none(), w) {
                set_props(app, |p| p.weight = v);
            }
        });
        ui.separator();
        if let Some((id, e)) = one {
            let round = app.ui.fields;
            let s = &mut app.tab().s;
            let editable = s.doc.is_editable(id, &e);
            let mut k = e.kind.clone();
            let changed = ui.add_enabled_ui(editable, |ui| geometry(ui, (id, round), &mut k, &s.doc)).inner;
            if changed && k.is_valid() {
                s.edit("CHPROP", |d| d.set_kind(id, k));
            }
        } else if ids.is_empty() {
            drawing(app, ui);
        } else {
            panels::shared(app, ui, ids, &picked.fields);
        }
    });
}

fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Line { .. } => t!("Line"),
        Kind::Ray { both, .. } => if *both { t!("Construction line") } else { t!("Ray") },
        Kind::Circle { .. } => t!("Circle"),
        Kind::Arc { .. } => t!("Arc"),
        Kind::Ellipse { .. } => t!("Ellipse"),
        Kind::Polyline(_) => t!("Polyline"),
        Kind::Spline(_) => t!("Spline"),
        Kind::Point { .. } => t!("Point"),
        Kind::Text(_) => t!("Text"),
        Kind::Dimension(_) => t!("Dimension"),
        Kind::Hatch(_) => t!("Hatch"),
        Kind::Insert(_) => t!("Block"),
        Kind::Image(_) => t!("Image"),
        Kind::Viewport(_) => t!("Viewport"),
    }
}

/// Fields for one object. Returns whether something was changed.
fn geometry(ui: &mut Ui, key: (Id, u64), k: &mut Kind, doc: &Document) -> bool {
    let mut hit = false;
    let mut num = |ui: &mut Ui, n: &str, v: &mut f64| {
        let c = row(ui, n, |ui| number(ui, (key.0, n), key.1, v));
        hit |= c;
        c
    };
    let text = |ui: &mut Ui, n: &str, v: &str| row(ui, n, |ui| field(ui, (key.0, n, "s"), key.1, v, ui.available_width()));
    let show = |ui: &mut Ui, n: &str, v: f64| row(ui, n, |ui| ui.label(input::fmt((v * 1e4).round() / 1e4)));
    let mut typed = false;
    match k {
        Kind::Line { a, b } => {
            num(ui, t!("Start X"), &mut a.x);
            num(ui, t!("Start Y"), &mut a.y);
            num(ui, t!("End X"), &mut b.x);
            num(ui, t!("End Y"), &mut b.y);
            let (mut l, mut d) = (a.dist(*b), geom::norm_angle((*b - *a).angle()).to_degrees());
            if num(ui, t!("Length"), &mut l) | num(ui, t!("Angle"), &mut d) {
                *b = *a + Vec2::polar(d.to_radians(), l);
            }
        }
        Kind::Ray { p, d, .. } => {
            num(ui, "X", &mut p.x);
            num(ui, "Y", &mut p.y);
            let mut a = geom::norm_angle(d.angle()).to_degrees();
            if num(ui, t!("Angle"), &mut a) {
                *d = Vec2::polar(a.to_radians(), 1.0);
            }
        }
        Kind::Circle { c, r } => {
            num(ui, t!("Center X"), &mut c.x);
            num(ui, t!("Center Y"), &mut c.y);
            num(ui, t!("Radius"), r);
            let mut d = *r * 2.0;
            if num(ui, t!("Diameter"), &mut d) {
                *r = d / 2.0;
            }
        }
        Kind::Arc { c, r, start, sweep } => {
            num(ui, t!("Center X"), &mut c.x);
            num(ui, t!("Center Y"), &mut c.y);
            num(ui, t!("Radius"), r);
            let (mut a, mut b) = (start.to_degrees(), geom::norm_angle(*start + *sweep).to_degrees());
            if num(ui, t!("Start angle"), &mut a) | num(ui, t!("End angle"), &mut b) {
                *start = geom::norm_angle(a.to_radians());
                *sweep = geom::norm_angle((b - a).to_radians());
            }
        }
        Kind::Ellipse { c, ratio, .. } => {
            num(ui, t!("Center X"), &mut c.x);
            num(ui, t!("Center Y"), &mut c.y);
            num(ui, t!("Radius ratio"), ratio);
        }
        Kind::Point { p } => {
            num(ui, "X", &mut p.x);
            num(ui, "Y", &mut p.y);
        }
        Kind::Polyline(p) => {
            num(ui, t!("Width"), &mut p.width);
            typed |= row(ui, t!("Closed"), |ui| ui.checkbox(&mut p.closed, "").changed());
            show(ui, t!("Vertices"), p.verts.len() as f64);
        }
        Kind::Text(x) => {
            if let Some(s) = text(ui, t!("Text"), &x.content.replace('\n', "\\P")) {
                x.content = s.replace("\\P", "\n");
                typed = true;
            }
            num(ui, t!("Height"), &mut x.height);
            num(ui, t!("Width factor"), &mut x.width);
            let mut a = x.rotation.to_degrees();
            if num(ui, t!("Angle"), &mut a) {
                x.rotation = a.to_radians();
            }
            num(ui, "X", &mut x.pos.x);
            num(ui, "Y", &mut x.pos.y);
            if let Some(f) = &x.font {
                let style = [(f.bold, t!("Bold")), (f.italic, t!("Italic"))].iter().filter(|s| s.0).map(|s| format!(" {}", s.1)).collect::<String>();
                row(ui, t!("Font"), |ui| ui.label(format!("{}{style}", f.name)));
            }
        }
        Kind::Dimension(d) => {
            show(ui, t!("Measured"), d.measurement());
            if let Some(s) = text(ui, t!("Text"), d.text.as_deref().unwrap_or("<>")) {
                d.text = Some(s).filter(|s| s != "<>" && !s.is_empty());
                typed = true;
            }
            num(ui, t!("Text height"), &mut d.style.text_height);
            num(ui, t!("Arrow size"), &mut d.style.arrow_size);
            let mut n = d.style.decimals as f64;
            if num(ui, t!("Precision"), &mut n) {
                d.style.decimals = n.clamp(0.0, 8.0) as u8;
            }
            let mut f = d.style.factor;
            if num(ui, t!("Dim scale linear"), &mut f) && f > 0.0 {
                d.style.factor = f;
            }
            for (name, s) in [(t!("Dim prefix"), &mut d.style.prefix), (t!("Dim suffix"), &mut d.style.suffix)] {
                if let Some(v) = text(ui, name, s) {
                    *s = v;
                    typed = true;
                }
            }
        }
        Kind::Hatch(h) => {
            if let HatchFill::Pattern { name, angle, scale } = &mut h.fill {
                row(ui, t!("Pattern"), |ui| {
                    egui::ComboBox::from_id_salt("pattern").selected_text(name.as_str()).show_ui(ui, |ui| {
                        for p in shaku_core::hatch::PATTERNS {
                            if ui.selectable_label(name == p, *p).clicked() {
                                *name = (*p).into();
                                typed = true;
                            }
                        }
                    });
                });
                num(ui, t!("Scale"), scale);
                let mut a = angle.to_degrees();
                if num(ui, t!("Angle"), &mut a) {
                    *angle = a.to_radians();
                }
            } else {
                ui.label(if h.fill == HatchFill::Mask { t!("Wipeout") } else { t!("Solid fill") });
            }
        }
        Kind::Insert(i) => {
            let lib = LIBRARY.iter().find(|s| s.id == &*i.block);
            row(ui, t!("Name"), |ui| ui.label(lib.map_or(&*i.block, |s| s.name(japanese()))));
            let tags: Vec<String> = doc.tables().blocks.get(&i.block).into_iter().flat_map(|b| b.attdefs.iter().map(|a| a.tag.clone())).collect();
            for g in tags {
                let label = match g.as_str() {
                    "TAG" => t!("Tag"),
                    "VALUE" => t!("Value"),
                    g => g,
                };
                let now = i.attr(&g).unwrap_or_default().to_string();
                if let Some(s) = text(ui, label, &now) {
                    i.set_attr(&g, s);
                    typed = true;
                }
            }
            num(ui, "X", &mut i.pos.x);
            num(ui, "Y", &mut i.pos.y);
            let (mut s, mut a) = (i.sx, i.rotation.to_degrees());
            if num(ui, t!("Scale"), &mut s) && s != 0.0 {
                (i.sx, i.sy) = (s, s * i.sy.signum() * i.sx.signum());
            }
            if num(ui, t!("Angle"), &mut a) {
                i.rotation = a.to_radians();
            }
        }
        Kind::Image(i) => {
            row(ui, t!("File"), |ui| ui.label(picture::base_name(&i.file)).on_hover_text(&i.file));
            num(ui, "X", &mut i.pos.x);
            num(ui, "Y", &mut i.pos.y);
            let (mut w, mut h) = (i.width, i.height);
            if num(ui, t!("Width"), &mut w) && w > 0.0 {
                i.width = w;
            }
            if num(ui, t!("Height"), &mut h) && h > 0.0 {
                i.height = h;
            }
        }
        Kind::Viewport(v) => {
            num(ui, t!("Scale 1:"), &mut v.scale);
            num(ui, t!("Center X"), &mut v.center.x);
            num(ui, t!("Center Y"), &mut v.center.y);
            num(ui, t!("Width"), &mut v.width);
            num(ui, t!("Height"), &mut v.height);
            num(ui, t!("View center X"), &mut v.target.x);
            num(ui, t!("View center Y"), &mut v.target.y);
            let mut on = !v.off;
            typed |= row(ui, t!("Show the model"), |ui| ui.checkbox(&mut on, "").changed());
            v.off = !on;
            let t = doc.tables();
            let names: Vec<&str> = v.frozen.iter().map(|l| t.layer(*l).name.as_str()).collect();
            if !names.is_empty() {
                row(ui, t!("Frozen layers"), |ui| ui.label(names.join(", ")));
            }
        }
        Kind::Spline(_) => {}
    }
    if let Some((a, _)) = edit::area(k).filter(|a| a.0 > 0.0) {
        show(ui, t!("Area"), a);
    }
    if matches!(k, Kind::Polyline(_) | Kind::Spline(_) | Kind::Arc { .. } | Kind::Circle { .. } | Kind::Ellipse { .. }) {
        show(ui, t!("Length"), k.curves().iter().map(|c| c.length()).sum());
    }
    hit | typed
}

/// Settings of the drawing, shown while nothing is selected.
fn drawing(app: &mut App, ui: &mut Ui) {
    let round = app.ui.fields;
    heading(ui, t!("Drawing"));
    let mut script = None;
    let s = app.tab().s.doc.settings().clone();
    let mut num = |ui: &mut Ui, name: &str, v: f64, cmd: &str| {
        let mut n = v;
        if row(ui, name, |ui| number(ui, ("drawing", name), round, &mut n)) {
            script = Some(format!("{cmd} {n}"));
        }
    };
    if app.tab().s.doc.space() == MODEL {
        num(ui, t!("Scale 1:"), s.scale, "DWGSCALE");
    }
    num(ui, t!("Text height"), s.text_height * s.scale, "TEXTSIZE");
    num(ui, t!("Linetype scale"), s.ltscale * s.scale, "LTSCALE");
    num(ui, t!("Dimension text"), s.dim.text_height, "DIMSTYLE T");
    num(ui, t!("Arrow size"), s.dim.arrow_size, "DIMSTYLE A");
    num(ui, t!("Precision"), s.dim.decimals as f64, "DIMSTYLE P");
    row(ui, t!("Paper"), |ui| {
        let now = cmd::PAPERS.iter().find(|p| (p.1, p.2) == s.paper || (p.2, p.1) == s.paper);
        let text = now.map_or_else(|| format!("{} × {}", input::fmt(s.paper.0), input::fmt(s.paper.1)), |p| p.0.into());
        let up = s.paper.1 > s.paper.0;
        egui::ComboBox::from_id_salt("paper").selected_text(text).width(70.0).show_ui(ui, |ui| {
            for p in cmd::PAPERS {
                if ui.selectable_label(now.is_some_and(|n| n.0 == p.0), p.0).clicked() {
                    script = Some(format!("PAPER {}{}", p.0, if up { "V" } else { "" }));
                }
            }
        });
        let mut v = up;
        if ui.checkbox(&mut v, t!("Portrait")).changed() {
            script = Some(format!("PAPER {},{}", s.paper.1, s.paper.0));
        }
    });
    if let Some(c) = script {
        let s = &mut app.tab().s;
        if let Err(e) = s.script(&c) {
            s.log.push(Line::Error(e));
        }
    }
}

// ---- layers --------------------------------------------------------------------------

fn layers(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let round = app.ui.fields;
    enum Act {
        Current(LayerId),
        Set(LayerId, Box<dyn FnOnce(&mut Layer)>),
        Add,
        Delete(LayerId),
        Pick(LayerId),
        All(bool),
    }
    let mut act = None;
    let search = app.ui.layer_search.to_lowercase();
    let tables = app.tab().s.doc.tables().clone();
    ui.horizontal(|ui| {
        heading(ui, t!("Layers"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, &t, "PLUS", 20.0, false).on_hover_text(t!("New layer")).clicked() {
                act = Some(Act::Add);
            }
            if icon_button(ui, &t, "MINUS", 20.0, false).on_hover_text(t!("Delete the current layer")).clicked() {
                act = Some(Act::Delete(tables.current_layer));
            }
            if icon_button(ui, &t, "EYE", 20.0, false).on_hover_text(t!("Show all")).clicked() {
                act = Some(Act::All(true));
            }
        });
    });
    if tables.layers.len() > 12 {
        typing(ui, TextEdit::singleline(&mut app.ui.layer_search).hint_text(t!("Search")).desired_width(f32::INFINITY));
    }
    // The current layer in detail.
    let cur = tables.current_layer;
    let l = tables.layer(cur).clone();
    Panel::bottom("layer detail").resizable(false).frame(Frame::new().inner_margin(Margin { top: 5, ..Margin::ZERO })).show(ui, |ui| {
        let w = ui.available_width() - LABEL - 16.0;
        row(ui, t!("Name"), |ui| {
            if let Some(n) = field(ui, ("layer", cur.0), round, &l.name, w).map(|n| n.trim().to_string())
                && !n.is_empty()
                && tables.layer_by_name(&n).is_none_or(|i| i == cur)
            {
                act = Some(Act::Set(cur, Box::new(|l| l.name = n)));
            }
        });
        row(ui, t!("Linetype"), |ui| {
            if let Some(LinetypeRef::Named(n)) = linetype_combo(ui, "layer lt", &app.tab().s.doc, &l.linetype, w, false) {
                act = Some(Act::Set(cur, Box::new(|l| l.linetype = n)));
            }
        });
        row(ui, t!("Lineweight"), |ui| {
            if let Some(v) = weight_combo(ui, "layer lw", l.weight, false, w) {
                act = Some(Act::Set(cur, Box::new(move |l| l.weight = v)));
            }
        });
        row(ui, t!("Plot"), |ui| {
            let mut on = l.plot;
            if ui.checkbox(&mut on, "").changed() {
                act = Some(Act::Set(cur, Box::new(move |l| l.plot = on)));
            }
        });
    });
    ScrollArea::vertical().id_salt("layers").auto_shrink([false, false]).min_scrolled_height(0.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (id, l) in tables.layers.iter().filter(|(_, l)| search.is_empty() || l.name.to_lowercase().contains(&search)) {
            let id = *id;
            ui.push_id(id.0, |ui| {
                ui.horizontal(|ui| {
                    let v = l.visible;
                    if l.frozen {
                        if icon_button(ui, &t, "FROZEN", 20.0, false).on_hover_text(t!("Thaw")).clicked() {
                            act = Some(Act::Set(id, Box::new(|l| l.frozen = false)));
                        }
                    } else if icon_button(ui, &t, if v { "EYE" } else { "EYE_OFF" }, 20.0, false).on_hover_text(t!("Show or hide")).clicked() {
                        act = Some(Act::Set(id, Box::new(move |l| l.visible = !v)));
                    }
                    let k = l.locked;
                    if icon_button(ui, &t, if k { "LOCK" } else { "UNLOCK" }, 20.0, false).on_hover_text(t!("Lock or unlock")).clicked() {
                        act = Some(Act::Set(id, Box::new(move |l| l.locked = !k)));
                    }
                    let r = swatch(ui, color32(l.color, &t), vec2(16.0, 16.0), t.border.0).on_hover_text(t!("Color"));
                    if let Some(Some(c)) = Popup::menu(&r).show(|ui| palette(ui, &t, false, round)).map(|r| r.inner) {
                        act = Some(Act::Set(id, Box::new(move |l| l.color = c)));
                    }
                    let mut name = RichText::new(&l.name);
                    if !l.is_shown() {
                        name = name.color(t.dim.0).strikethrough();
                    }
                    let r = ui.add(Button::selectable(id == cur, name).right_text("").truncate().min_size(vec2(ui.available_width(), 0.0)));
                    r.context_menu(|ui| {
                        if ui.button(t!("Select its objects")).clicked() {
                            act = Some(Act::Pick(id));
                            ui.close();
                        }
                        // The current one stays, as in the command.
                        if ui.add_enabled(id != cur, Button::new(if l.frozen { t!("Thaw") } else { t!("Freeze") })).clicked() {
                            let f = !l.frozen;
                            act = Some(Act::Set(id, Box::new(move |l| l.frozen = f)));
                            ui.close();
                        }
                        if ui.button(t!("Hide all others")).clicked() {
                            act = Some(Act::All(false));
                            ui.close();
                        }
                        if ui.button(t!("Delete")).clicked() {
                            act = Some(Act::Delete(id));
                            ui.close();
                        }
                    });
                    if r.clicked() {
                        act = Some(Act::Current(id));
                    }
                });
            });
        }
    });
    let s = &mut app.tab().s;
    match act {
        None => {}
        Some(Act::Current(i)) => {
            if let Err(e) = s.edit("LAYER", |d| cmd::set_current(d, i)) {
                s.error(e);
            }
        }
        Some(Act::Set(i, f)) => s.edit("LAYER", |d| {
            if let Some(l) = d.tables_mut().layers.get_mut(&i) {
                f(l);
            }
        }),
        Some(Act::Add) => s.edit("LAYER", |d| {
            let name = (1..).map(|n| m!("Layer {}", n).to_string()).find(|n| d.tables().layer_by_name(n).is_none()).unwrap_or_default();
            let i = d.tables_mut().add_layer(Layer::new(name));
            d.tables_mut().current_layer = i;
        }),
        Some(Act::Delete(i)) => {
            // The current layer has to stay, so another one takes over.
            let r = s.edit("LAYER", |d| {
                let old = d.tables().current_layer;
                let rest = || d.tables().layers.iter().filter(|(k, _)| **k != i);
                let other = rest().find(|(_, l)| l.is_shown()).or(rest().find(|(_, l)| !l.frozen)).map(|(k, _)| *k);
                if let (true, Some(o)) = (old == i, other) {
                    d.tables_mut().current_layer = o;
                }
                let r = cmd::delete_layer(d, i);
                if r.is_err() {
                    d.tables_mut().current_layer = old;
                    return r;
                }
                if let (true, Some(o)) = (old == i, other) { cmd::set_current(d, o) } else { r }
            });
            if let Err(e) = r {
                s.error(e);
            }
        }
        Some(Act::Pick(i)) => {
            s.cancel();
            s.selection = s.doc.iter().filter(|(n, e)| e.props.layer == i && s.doc.is_visible(*n, e)).map(|(n, _)| n).collect();
            s.claim();
        }
        Some(Act::All(on)) => {
            let cur = s.doc.tables().current_layer;
            let hide = s.doc.tables().layers.iter().filter(|(i, l)| !on && l.visible && **i != cur).map(|(i, _)| *i).collect();
            s.edit("LAYER", |d| d.tables_mut().layers.iter_mut().for_each(|(i, l)| l.visible = on || *i == cur));
            // LAYUNISO brings them back.
            s.env.isolated = hide;
        }
    }
}

// ---- symbols ---------------------------------------------------------------------------

/// A symbol as strokes and triangles, scaled to the unit square.
#[derive(Default)]
struct Thumb {
    lines: Vec<Vec<Vec2>>,
    tris: Vec<Vec2>,
}
impl Sink for Thumb {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, _: Pen) {
        let mut v = pts.to_vec();
        if closed {
            v.extend(pts.first());
        }
        self.lines.push(v);
    }
    fn fill(&mut self, f: &Fill, _: Ink) {
        let t = f.tris.map_or_else(|| triangulate(f.loops, f.rule), <[_]>::to_vec);
        self.tris.extend(t.into_iter().map(|p| f.m.apply(p)));
    }
}

fn thumb(s: &Symbol) -> Thumb {
    let mut d = Document::new();
    shaku_symbols::ensure(&mut d, s);
    let id = d.add(Kind::Insert(Insert::new(s.id, Vec2::ZERO)));
    let mut t = Thumb::default();
    if let Some(e) = d.get(id) {
        draw_entity(&d, e, &Options { tol: 0.05, detail: 0.0, plot: false, area: None }, &mut t);
    }
    let b = BBox::of(t.lines.iter().flatten().chain(&t.tris).copied());
    // Small symbols stay smaller than large ones, but not tiny.
    let k = 1.0 / b.size().x.max(b.size().y).max(10.0);
    let c = b.center();
    let fit = |p: &mut Vec2| *p = (*p - c) * k;
    t.lines.iter_mut().flatten().for_each(fit);
    t.tris.iter_mut().for_each(fit);
    t
}

fn symbols(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    ui.horizontal(|ui| {
        heading(ui, t!("Symbols"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(Button::new("×").frame(false)).on_hover_text(t!("Close")).clicked() {
                app.config.panels.symbols = false;
            }
        });
    });
    let now = app.ui.category;
    let w = ui.available_width() - 14.0;
    egui::ComboBox::from_id_salt("category").selected_text(now.map_or(t!("All"), |c| tr(c.key()))).width(w).show_ui(ui, |ui| {
        for c in std::iter::once(None).chain(Category::ALL.iter().map(|c| Some(*c))) {
            if ui.selectable_label(c == now, c.map_or(t!("All"), |c| tr(c.key()))).clicked() {
                app.ui.category = c;
            }
        }
    });
    typing(ui, TextEdit::singleline(&mut app.ui.search).hint_text(t!("Search")).desired_width(f32::INFINITY));
    let q = app.ui.search.trim().to_lowercase();
    let hit: Vec<&'static Symbol> = LIBRARY
        .iter()
        .filter(|s| app.ui.category.is_none_or(|c| c == s.category))
        .filter(|s| q.is_empty() || [s.id, s.en, s.ja, s.prefix].iter().any(|x| x.to_lowercase().contains(&q)))
        .collect();
    let running = (app.tab().s.command().map(|c| c.name) == Some("SYMBOL")).then(|| app.tab().s.env.symbol.clone());
    let mut pick = None;
    let small = egui::TextStyle::Small.resolve(ui.style());
    ScrollArea::vertical().id_salt("symbol list").auto_shrink([false, false]).min_scrolled_height(0.0).show(ui, |ui| {
        let cols = ((ui.available_width() + 3.0) / 73.0).floor().max(1.0);
        let size = vec2(ui.available_width() / cols - 3.0, 78.0);
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for r in hit.chunks(cols as usize) {
            ui.horizontal(|ui| {
                for s in r {
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let on = running.as_deref() == Some(s.id);
                    plate(ui, &t, r, &resp, on);
                    let c = ink(&t, &resp, on).0;
                    ui.painter().rect_stroke(r, RADIUS as f32, Stroke::new(1.0, if on { t.accent.0 } else { t.grid_major.0 }), StrokeKind::Inside);
                    let th = app.ui.thumbs.entry(s.id).or_insert_with(|| thumb(s));
                    let mid = pos2(r.center().x, r.top() + 29.0);
                    let at = |p: &Vec2| -> Pos2 { mid + vec2(p.x as f32, -p.y as f32) * 48.0 };
                    let p = ui.painter().with_clip_rect(r);
                    for l in &th.lines {
                        p.add(Shape::line(l.iter().map(at).collect(), Stroke::new(1.0, c)));
                    }
                    let mut mesh = egui::Mesh::default();
                    for (i, q) in th.tris.iter().enumerate() {
                        mesh.colored_vertex(at(q), c);
                        mesh.indices.push(i as u32);
                    }
                    p.add(Shape::mesh(mesh));
                    let name = s.name(japanese());
                    let g = {
                        let mut j = egui::text::LayoutJob::simple(name.into(), small.clone(), c, size.x - 4.0);
                        j.wrap.max_rows = 2;
                        j.halign = Align::Center;
                        p.layout_job(j)
                    };
                    p.galley(pos2(r.center().x, r.bottom() - 3.0 - g.size().y), g, c);
                    if resp.on_hover_text(format!("{name}\n{}", s.id)).clicked() {
                        pick = Some(s.id);
                    }
                }
            });
        }
        if hit.is_empty() {
            ui.weak(t!("Nothing found"));
        }
    });
    if let Some(id) = pick {
        app.run("SYMBOL");
        app.tab().s.submit(id);
    }
}

// ---- command line ------------------------------------------------------------------------

fn matches(q: &str, used: &[String]) -> Vec<&'static Command> {
    search::search(&input::normalize(q), used)
}

/// What runs: the command marked in the list, unless another one is called just that.
fn meant(typed: String, chosen: Option<usize>, idle: bool, used: &[String]) -> String {
    if !idle || chosen.is_none() && find(&input::normalize(&typed)).is_some() {
        return typed;
    }
    matches(&typed, used).get(chosen.unwrap_or(0)).map_or(typed, |c| c.name.into())
}

fn message(l: &Line, t: &Theme) -> (String, Color32) {
    match l {
        Line::Echo(s) => (format!("> {s}"), t.dim.0),
        Line::Info(s) => (s.clone(), t.text.0),
        Line::Error(s) => (s.clone(), t.error.0),
    }
}

/// The history from this line on.
fn messages(app: &mut App, ui: &mut Ui, from: usize) {
    let t = app.theme.clone();
    ScrollArea::vertical().id_salt("history").auto_shrink([false, false]).min_scrolled_height(0.0).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for l in &app.tab().s.log[from..] {
            let (s, c) = message(l, &t);
            ui.add(egui::Label::new(RichText::new(s).color(c)).selectable(true));
        }
    });
}

/// The space bar ends an input, and so does that of Japanese input.
fn blank(c: char) -> bool {
    c == ' ' || c == '　'
}

/// Leaves one input for this frame. Keys can come faster than the window draws, and the next word
/// has to meet the prompt that this one leads to.
pub fn one_input(app: &mut App, ctx: &egui::Context, events: &mut Vec<egui::Event>) {
    use egui::{Event, ImeEvent};
    let later = &mut app.ui.later;
    events.splice(..0, later.drain(..));
    if ctx.memory(|m| m.focused()) != Some(command_id()) {
        return;
    }
    let end = events.iter().position(|e| match e {
        Event::Text(s) | Event::Paste(s) | Event::Ime(ImeEvent::Commit(s)) => s.ends_with(blank),
        Event::Key { key, pressed, .. } => *key == Key::Enter && *pressed,
        _ => false,
    });
    if let Some(i) = end.filter(|i| i + 1 < events.len()) {
        *later = events.split_off(i + 1);
    }
}

fn prompt(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    let ask = app.tab().s.ask().cloned();
    let mut send: Option<String> = None;
    if !app.ui.later.is_empty() {
        ui.ctx().request_repaint();
    }
    let edge = Frame::new().fill(t.field.0).stroke(Stroke::new(1.0, t.border.0)).corner_radius(RADIUS).inner_margin(Margin::symmetric(8, 4));
    edge.show(ui, |ui| {
        ui.horizontal(|ui| {
            let running = app.tab().s.command();
            if let Some(c) = running {
                ui.label(RichText::new(c.title()).color(t.icon_accent.0));
            }
            match &ask {
                Some(a) => {
                    ui.label(a.msg.to_string());
                    for (k, l) in &a.keys {
                        let b = Button::new(RichText::new(format!("{}({k})", tr(l))).color(t.icon_accent.0)).small();
                        if ui.add(b).clicked() {
                            send = Some(k.to_string());
                        }
                    }
                    if let Some(d) = &a.default {
                        ui.weak(format!("<{d}>"));
                    }
                }
                None => {
                    ui.weak(t!("Type a command"));
                }
            }
            ui.label(":");
            let typed = edit(app, ui, &t, ask.as_ref().is_some_and(|a| a.want == Want::Text));
            send = send.take().or(typed);
        });
    });
    if let Some(s) = send {
        app.input.clear();
        app.enter(&s);
        app.ui.focus = true;
    }
}

fn edit(app: &mut App, ui: &mut Ui, t: &Theme, text: bool) -> Option<String> {
    let idle = app.tab().s.command().is_none();
    let list = if idle { matches(&app.input, &app.config.used) } else { vec![] };
    let focused = ui.memory(|m| m.has_focus(command_id()));
    let press = |k: Key| focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    // Before the field sees it, as the space bar also ends an input.
    if focused && app.input.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Space)) {
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == " " || t == "　")));
        let tab = app.tab();
        if let Some(p) = tab.canvas.pointer {
            tab.s.next_under(p);
        }
    }
    if press(Key::Tab)
        && let Some(c) = list.get(app.ui.chosen.unwrap_or(0))
    {
        app.input = c.name.into();
        app.ui.chosen = None;
    }
    let n = app.history.len();
    let step = if press(Key::ArrowUp) { -1 } else if press(Key::ArrowDown) { 1 } else { 0 };
    // The arrow keys move in the list, unless they have already gone back to an earlier input.
    if step != 0 && !list.is_empty() && app.at >= n {
        let last = list.len() - 1;
        app.ui.chosen = Some(match app.ui.chosen {
            None => if step > 0 { 0 } else { last },
            Some(i) => i.saturating_add_signed(step).min(last),
        });
    } else if step != 0 && n > 0 {
        app.at = app.at.saturating_add_signed(step).min(n);
        app.input = app.history.get(app.at).cloned().unwrap_or_default();
    }
    let out = TextEdit::singleline(&mut app.input).id(command_id()).frame(Frame::NONE).desired_width(f32::INFINITY).min_size(vec2(0.0, ui.spacing().interact_size.y)).align(Align2::LEFT_CENTER).lock_focus(true).show(ui);
    let r = out.response.response;
    if step != 0 {
        let mut st = out.state;
        let end = egui::text::CCursor::new(app.input.chars().count());
        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        st.store(ui.ctx(), command_id());
    }
    if r.changed() {
        (app.at, app.ui.chosen) = (n, None);
    }
    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        app.ui.focus = true;
        let typed = std::mem::take(&mut app.input);
        return Some(meant(typed, app.ui.chosen.take(), idle, &app.config.used));
    }
    // The space bar ends an input too, except inside of texts.
    if r.changed() && !text && app.input.ends_with(blank) && !app.input.contains('"') {
        let typed = std::mem::take(&mut app.input).trim_end_matches(blank).to_string();
        return Some(meant(typed, None, idle, &app.config.used));
    }
    let mut pick = None;
    const WIDE: f32 = 420.0;
    if !list.is_empty() && focused {
        egui::Area::new(egui::Id::unique("completions")).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(r.rect.left_top() - vec2(8.0, 8.0)).show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).fill(t.panel.0).show(ui, |ui| {
                ui.set_width(WIDE);
                for (i, c) in list.iter().enumerate() {
                    let on = i == app.ui.chosen.unwrap_or(0);
                    let r = ui.add_sized([WIDE, 20.0], Button::selectable(on, c.name).right_text(WidgetText::from(c.title())));
                    // The short form in a column of its own, to be learned in passing.
                    if let Some(s) = c.short() {
                        let color = if on { ui.visuals().selection.stroke.color } else { t.icon_accent.0 };
                        ui.painter().text(r.rect.left_center() + vec2(150.0, 0.0), Align2::LEFT_CENTER, s, egui::TextStyle::Button.resolve(ui.style()), color);
                    }
                    if r.clicked() {
                        pick = Some(c.name.to_string());
                    }
                }
            });
        });
    }
    pick
}

// ---- status bar -------------------------------------------------------------------------------

/// The selection in a few words: what one object is and how long, or how many there are.
pub fn picked(d: &Document, ids: &std::collections::BTreeSet<Id>) -> String {
    let one = ids.first().filter(|_| ids.len() == 1).and_then(|i| Some((i, d.get(*i)?)));
    let Some((i, e)) = one else { return m!("{} selected", ids.len()).to_string() };
    let long = reshape::length(&e.kind);
    let long = if long > 0.0 && long < 1e9 { format!("  {}", input::fmt((long * 100.0).round() / 100.0)) } else { String::new() };
    format!("{} #{i}{long}", kind_name(&e.kind))
}

// ---- menus and dialogs ----------------------------------------------------------------------------

fn dialogs(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.dialog.take() else { return };
    let ask = |title: &str, text: String, buttons: &[&'static str]| -> Option<usize> {
        let mut hit = None;
        egui::Modal::new(egui::Id::unique("question")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(title);
            ui.add_space(6.0);
            ui.label(text);
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (i, b) in buttons.iter().enumerate() {
                    if ui.button(*b).clicked() {
                        hit = Some(i);
                    }
                }
            });
        });
        hit
    };
    let keep = match d {
        Dialog::Message(s) => match ask("Shaku", s.clone(), &[t!("OK")]) {
            Some(_) => None,
            None => Some(Dialog::Message(s)),
        },
        Dialog::About => {
            let s = m!("Version {}. Free software under the GNU General Public License, version 3.", env!("CARGO_PKG_VERSION")).to_string();
            let file = shaku_host::licenses::find();
            let buttons = [t!("OK"), t!("Licenses")];
            match (ask("Shaku", s, &buttons[..if file.is_some() { 2 } else { 1 }]), file) {
                (Some(1), Some(p)) => shaku_host::printer::open(&p).err().map(|e| Dialog::Message(format!("{}: {e}", p.display()))),
                (Some(_), _) => None,
                _ => Some(Dialog::About),
            }
        }
        Dialog::Unsaved => {
            let s = m!("{} has changes that are not saved.", app.tab().title()).to_string();
            match ask(t!("Save the drawing?"), s, &[t!("Save"), t!("Don't save"), t!("Cancel")]) {
                Some(0) => {
                    if app.save() {
                        app.drop_tab();
                    } else {
                        app.stay();
                    }
                    // Saving may have asked something itself.
                    app.dialog.take()
                }
                Some(1) => {
                    app.drop_tab();
                    None
                }
                Some(_) => {
                    app.stay();
                    None
                }
                None => Some(Dialog::Unsaved),
            }
        }
        Dialog::Overwrite => {
            let s = m!("{} was changed by another program since it was opened.", app.tab().title()).to_string();
            match ask(t!("Replace the file?"), s, &[t!("Cancel"), t!("Replace")]) {
                Some(1) => {
                    if let Some(p) = app.tab().path.clone() {
                        let r12 = app.tab().r12;
                        app.write(&p, r12);
                    }
                    app.dialog.take()
                }
                Some(_) => None,
                None => Some(Dialog::Overwrite),
            }
        }
        Dialog::Lossy(p, r12, gone) => {
            let s = m!("Shaku could not read everything in {}. Saving over it removes: {}", crate::app::title(Some(&p), 0), gone).to_string();
            match ask(t!("Replace the file?"), s, &[t!("Save as…"), t!("Replace"), t!("Cancel")]) {
                Some(0) => {
                    let f = Format::from_path(&p).unwrap_or(Format::Shaku);
                    app.save_as(if r12 { Format::DxfR12 } else { f });
                    app.dialog.take()
                }
                Some(1) => {
                    let loss = app.tab().loss.take();
                    if !app.write(&p, r12) {
                        app.tab().loss = loss;
                    }
                    app.dialog.take()
                }
                Some(_) => None,
                None => Some(Dialog::Lossy(p, r12, gone)),
            }
        }
        Dialog::Recover(found) => {
            let mut s = t!("Shaku ended without saving these drawings:").to_string();
            for f in &found {
                s += "\n    ";
                s += &match &f.meta {
                    Some(x) => format!("{} — {}", crate::app::title(x.path.as_deref(), x.number), ago(x.at)),
                    None => m!("{} (damaged)", f.file.display()).to_string(),
                };
            }
            match ask(t!("Restore the drawings?"), s, &[t!("Restore"), t!("Later"), t!("Discard")]) {
                Some(0) => {
                    app.restore(&found);
                    app.dialog.take()
                }
                Some(2) => {
                    app.discard();
                    None
                }
                // They are offered again at the next start.
                Some(_) => None,
                None => Some(Dialog::Recover(found)),
            }
        }
        Dialog::History(of, list) => {
            let (mut pick, mut look) = (None, None);
            let shut = egui::Modal::new(egui::Id::unique("versions")).show(ctx, |ui| {
                ui.set_width(440.0);
                ui.heading(t!("Drawing history"));
                ui.add_space(6.0);
                let name = crate::app::title(Some(&of), 0);
                ui.label(if list.is_empty() { t!("No earlier versions of this drawing are kept yet.").to_string() } else { m!("What was in {} before it was saved over:", name).to_string() });
                ui.add_space(6.0);
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("versions").num_columns(5).striped(true).spacing(vec2(20.0, 6.0)).show(ui, |ui| {
                        for v in &list {
                            ui.label(versions::date(v.at));
                            ui.weak(ago(v.at));
                            ui.weak(versions::size(v.size));
                            if ui.button(t!("Open")).on_hover_text(t!("Opens as a new drawing. The file stays as it is.")).clicked() {
                                pick = Some(v);
                            }
                            if ui.button(t!("Compare")).on_hover_text(t!("Shows what has changed since")).clicked() {
                                look = Some(v);
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.button(t!("Close")).clicked()).inner
            });
            if let Some(v) = pick {
                app.open_version(&of, v);
                app.dialog.take()
            } else if let Some(v) = look {
                app.compare_version(&of, v);
                app.dialog.take()
            } else {
                (!shut.inner).then_some(Dialog::History(of, list))
            }
        }
        Dialog::Print => crate::print::show(app, ctx),
        Dialog::Settings => settings(app, ctx).then_some(Dialog::Settings),
    };
    app.dialog = keep;
}

fn ago(t: std::time::SystemTime) -> String {
    let min = t.elapsed().unwrap_or_default().as_secs() / 60;
    match min {
        0 => t!("just now").into(),
        1..60 => m!("{} min ago", min).to_string(),
        60..2880 => m!("{} h ago", min / 60).to_string(),
        _ => m!("{} days ago", min / 1440).to_string(),
    }
}

/// Returns whether the window stays open.
fn settings(app: &mut App, ctx: &egui::Context) -> bool {
    let mut open = true;
    egui::Window::new(t!("Options"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.set_width(620.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.ui.connect.shown, false, t!("General"));
                ui.selectable_value(&mut app.ui.connect.shown, true, t!("AI apps"));
            });
            ui.separator();
            if app.ui.connect.shown {
                return crate::connect::page(app, ui);
            }
            heading(ui, t!("Appearance"));
            appearance(app, ui);
            ui.add_space(8.0);
            ui.separator();
            heading(ui, t!("Drawing"));
            let mut clean = app.config.panels.clean;
            if ui.checkbox(&mut clean, t!("Clean screen: only the drawing, everything else on request")).changed() {
                app.config.panels.clean(clean);
            }
            ui.checkbox(&mut app.config.cross, t!("Full-screen crosshairs"));
            ui.checkbox(&mut app.config.weights, t!("Display lineweight"));
            ui.checkbox(&mut app.config.wheel_pans, t!("The mouse wheel moves the view (zoom with ⌘ or Ctrl)"));
            let round = app.ui.fields;
            row(ui, t!("Grid (mm)"), |ui| {
                let mut g = app.tab().s.env.grid_step;
                if number(ui, "grid step", round, &mut g) && g > 0.0 && g.is_finite() {
                    app.tab().s.env.grid_step = g;
                }
            });
            row(ui, t!("Autosave"), |ui| {
                let name = |n: u32| if n == 0 { t!("Never").to_string() } else { m!("every {} min", n).to_string() };
                let now = &mut app.config.autosave;
                egui::ComboBox::from_id_salt("autosave").selected_text(name(*now)).show_ui(ui, |ui| {
                    for n in [1, 3, 5, 10, 0] {
                        ui.selectable_value(now, n, name(n));
                    }
                });
            });
            if let Some(v) = app.versions.clone() {
                row(ui, t!("Earlier versions"), |ui| {
                    let name = |n: usize| if n == 0 { t!("None").to_string() } else { m!("{} for each drawing", n).to_string() };
                    let (now, mut new) = (v.number(), v.number());
                    egui::ComboBox::from_id_salt("versions").selected_text(name(now)).show_ui(ui, |ui| {
                        for n in [5, 10, 20, 50, 0] {
                            ui.selectable_value(&mut new, n, name(n));
                        }
                    });
                    if let Some(Err(e)) = (new != now).then(|| v.choose(new)) {
                        app.tab().s.error(m!("Cannot save {}: {}", t!("Options"), e));
                    }
                });
            }
            ui.checkbox(&mut app.config.updates, t!("Ask GitHub once a day whether there is a new version"));
            ui.separator();
            heading(ui, t!("Language"));
            ui.horizontal(|ui| {
                for (c, n, _) in i18n::LANGS {
                    if ui.selectable_label(i18n::lang() == *c, *n).clicked() {
                        app.config.lang = c.to_string();
                        i18n::set_lang(c);
                    }
                }
            });
        });
    open
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    ui.horizontal(|ui| {
        for x in [Theme::dark(), Theme::light()] {
            if card(ui, &t, &x).clicked() {
                app.config.theme = Choice::of(x.dark);
            }
        }
    });
}

/// A theme as a small picture of the window.
fn card(ui: &mut Ui, now: &Theme, v: &Theme) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(149.0, 104.0), Sense::click());
    let p = ui.painter().with_clip_rect(r);
    let edge = if v.dark == now.dark { Stroke::new(3.0, now.accent.0) } else { Stroke::new(1.0, if resp.hovered() { now.text.0 } else { now.border.0 }) };
    let line = Stroke::new(1.0, v.border.0);
    p.rect_filled(r, RADIUS as f32, v.window.0);
    let body = r.shrink(5.0).with_max_y(r.bottom() - 24.0);
    let side = Rect::from_min_max(pos2(body.right() - 34.0, body.top() + 14.0), body.max);
    let area = Rect::from_min_max(pos2(body.left(), body.top() + 14.0), pos2(side.left(), body.bottom()));
    for i in 0..4 {
        let b = Rect::from_min_size(body.min + vec2(i as f32 * 13.0, 1.0), vec2(10.0, 9.0));
        p.rect(b, 0.0, if i == 1 { v.accent.0 } else { v.field.0 }, line, StrokeKind::Inside);
    }
    p.rect(area, 0.0, v.canvas.0, line, StrokeKind::Inside);
    p.rect(side, 0.0, v.panel.0, line, StrokeKind::Inside);
    for i in 1..6 {
        p.vline(area.left() + i as f32 * area.width() / 6.0, area.shrink(1.0).y_range(), Stroke::new(1.0, v.grid_minor.0));
    }
    for i in 0..4 {
        let y = side.top() + 8.0 + i as f32 * 10.0;
        p.hline(side.left() + 5.0..=side.right() - 6.0, y, Stroke::new(2.0, if i == 0 { v.text.0 } else { v.dim.0 }));
    }
    let c = area.center();
    p.circle_stroke(c - vec2(16.0, 0.0), 13.0, Stroke::new(1.0, v.ink.0));
    p.line_segment([c + vec2(2.0, 14.0), c + vec2(34.0, -14.0)], Stroke::new(1.5, v.selection.0));
    p.text(pos2(r.center().x, r.bottom() - 12.0), Align2::CENTER_CENTER, v.title(), FontId::proportional(12.0), v.text.0);
    p.rect_stroke(r, RADIUS as f32, edge, StrokeKind::Inside);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_a_command_and_an_icon() {
        for p in [HOME, EDIT, INSERT, ANNOTATE, SYMBOLS, VIEW] {
            for (_, big, small) in p {
                for n in big.iter().chain(*small) {
                    assert!(find(n).is_some() && icons::has(n), "{n}");
                }
            }
        }
    }

    #[test]
    fn every_text_is_translated() {
        let mut keys = vec![];
        for s in [include_str!("ui.rs"), include_str!("app.rs"), include_str!("canvas.rs"), include_str!("print.rs"), include_str!("prof.rs"), include_str!("panels.rs"), include_str!("live.rs"), include_str!("connect.rs"), include_str!("places.rs"), include_str!("menu.rs"), include_str!("status.rs"), include_str!("theme.rs")] {
            let s = s.split("#[cfg(test)]").next().unwrap();
            // `format!` is not translated.
            let s = s.replace("format!(", "").replace("println!(", "");
            keys.extend(i18n::literals(&s, "m!(\""));
            keys.extend(i18n::literals(&s, "t!(\""));
        }
        for p in [HOME, EDIT, INSERT, ANNOTATE, SYMBOLS, VIEW] {
            keys.extend(p.iter().map(|p| p.0.to_string()));
        }
        let m = i18n::missing(keys);
        assert!(m.is_empty(), "{m:#?}");
    }

    #[test]
    fn completion() {
        assert_eq!(matches("l", &[])[0].name, "LINE");
        assert_eq!(matches("dimr", &[])[0].name, "DIMRADIUS");
        assert_eq!(matches("線", &[])[0].name, "LINE");
        assert!(matches("", &[]).is_empty());
    }

    #[test]
    fn enter_takes_what_is_marked() {
        let runs = |s: &str, i| meant(s.into(), i, true, &[]);
        assert_eq!(runs("offs", None), "OFFSET");
        // A short form is that command, whatever else begins with it, and other input stays as it is.
        assert_eq!((runs("l", None), runs("co", None)), ("l".into(), "co".into()));
        assert_eq!((runs("LINE 0,0 5,5", None), runs("qqq", None), runs("", None)), ("LINE 0,0 5,5".into(), "qqq".into(), "".into()));
        assert_eq!(runs("l", Some(1)), matches("l", &[])[1].name);
        assert_eq!(runs("lmc", None), "LAYMCUR");
        assert_eq!(meant("lay".into(), None, true, &["LAYISO".into()]), "LAYISO");
        // An answer to a command is no name.
        assert_eq!(meant("offs".into(), None, false, &[]), "offs");
    }

    /// What the drawing and the messages are after these events, so many in a frame.
    fn typed(events: &[egui::Event], at_once: usize) -> (Vec<String>, Vec<String>, String) {
        use eframe::App as _;
        let ctx = egui::Context::default();
        let mut shot = crate::app::Shot::default();
        shot.file = Some("unused.png".into());
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()), 1, &[], Some("en".into()), shot, None);
        let mut frame = |events: &[egui::Event]| {
            let mut raw = egui::RawInput { events: events.to_vec(), focused: true, ..Default::default() };
            app.raw_input_hook(&ctx, &mut raw);
            ctx.run_ui(raw, |ui| app.ui(ui, &mut eframe::Frame::_new_kittest())).textures_delta.clear();
        };
        // The command line has the keyboard after the first.
        frame(&[]);
        events.chunks(at_once).for_each(&mut frame);
        // What is still waiting.
        (0..12).for_each(|_| frame(&[]));
        let log = app.tab().s.log.iter().map(|l| format!("{l:?}")).collect();
        let all = app.tab().s.doc.iter().map(|(_, e)| format!("{:?}", e.kind)).collect();
        (all, log, app.input.clone())
    }

    /// The events of these keys, as the system sends them.
    fn keys(s: &str) -> Vec<egui::Event> {
        let press = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        s.chars().flat_map(|c| match c {
            '\n' => vec![press(Key::Enter, true), press(Key::Enter, false)],
            ' ' => vec![press(Key::Space, true), egui::Event::Text(" ".into()), press(Key::Space, false)],
            c => vec![egui::Event::Text(c.into())],
        }).collect()
    }

    #[test]
    fn fast_typing_is_as_good_as_slow() {
        for (s, objects) in [("LINE 0,0 1000,1000 ", 1), ("l\n0,0\n5,0\n5,5\n\n", 2), ("C .5,0 2 ", 1), ("LINE 0,0　7,0　", 1), ("TEXT 0,0 5 0 Pump  room 2\n", 1)] {
            let slow = typed(&keys(s), 1);
            assert_eq!(slow.0.len(), objects, "{s:?} {slow:#?}");
            assert!(!slow.1.iter().any(|l| l.starts_with("Error")), "{s:?} {slow:#?}");
            for n in [2, 7, 1000] {
                assert_eq!(typed(&keys(s), n), slow, "{s:?} by {n}");
            }
        }
    }

    #[test]
    fn spaces_inside_of_texts_stay() {
        let text = typed(&keys("TEXT 0,0 5 0 Pump  room 2\n"), 1000);
        assert!(text.0[0].contains("\"Pump  room 2\""), "{text:#?}");
        // In quotes nothing ends before Enter, and a line that was pasted is one input.
        assert_eq!(typed(&keys("LAYER \"a b "), 1000).2, "\"a b ");
        let mut line = vec![egui::Event::Paste("LINE 0,0 9,0".into())];
        assert_eq!(typed(&line, 1000).2, "LINE 0,0 9,0");
        line.extend(keys("\n\n"));
        assert_eq!(typed(&line, 1000).0.len(), 1);
    }

    #[test]
    fn each_screen_keeps_its_panels() {
        let mut p = Panels::default();
        assert!(p.clean && !p.side && !p.symbols);
        p.symbols = true;
        p.clean(false);
        assert!(p.side && !p.symbols);
        p.clean(false);
        p.clean(true);
        assert!(!p.side && p.symbols);
        // Settings from before had the panel open.
        let old: Panels = serde_json::from_str(r#"{"ribbon":3,"symbols":true,"side":true}"#).unwrap();
        assert!(old == Panels { ribbon: 3, ..Panels::default() });
    }
}
