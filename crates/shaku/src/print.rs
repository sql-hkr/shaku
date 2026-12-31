//! The print dialog with its preview.
use crate::app::App;
use crate::ui::{Dialog, field, heading, number, row, swatch};
use eframe::egui::{self, Align2, Button, Color32, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use serde::{Deserialize, Serialize};
use shaku_core::BBox;
use shaku_core::style::aci_rgb;
use shaku_engine::{Line, input, m};
use shaku_host::printer::{self, Printers};
use shaku_render::print::{Area, Layout, SHEETS, Setup, Turn, Zoom};
use shaku_render::{pdf, png};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Longer side of the preview in pixels, and the space it gets on the screen.
const PIXELS: u32 = 1100;
const SPACE: egui::Vec2 = vec2(430.0, 430.0);

/// Kept between sessions.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub setup: Setup,
    /// Empty for the standard one.
    printer: String,
    copies: u32,
}

/// What the picture shows: a drawing, its state, and how it is laid out.
type Key = (u64, shaku_core::Space, u64, Setup);
type Pixels = Option<(u32, u32, Vec<u8>)>;

#[derive(Default)]
pub struct State {
    printers: Option<Printers>,
    finding: Option<Receiver<Printers>>,
    jobs: Vec<Receiver<Result<String, String>>>,
    picture: Option<TextureHandle>,
    drawn: Option<Key>,
    drawing: Option<Receiver<Pixels>>,
}

/// Run `f` beside the window and wake the window when it is done.
fn aside<T: Send + 'static>(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    rx
}

impl App {
    pub fn open_print(&mut self, window: Option<BBox>, ctx: &egui::Context) {
        let s = &mut self.config.print.setup;
        match window {
            Some(b) => s.area = Area::Window(b),
            // It belonged to another occasion.
            None if matches!(s.area, Area::Window(_)) => s.area = Area::Sheet,
            None => {}
        }
        self.config.print.copies = 1;
        self.print.finding = Some(aside(ctx, printer::find));
        self.dialog = Some(Dialog::Print);
    }

    /// Results of what runs beside the window.
    pub fn print_results(&mut self, ctx: &egui::Context) {
        let p = &mut self.print;
        if let Some(Ok(r)) = p.finding.as_ref().map(|f| f.try_recv()) {
            (p.printers, p.finding) = (Some(r), None);
        }
        match p.drawing.as_ref().map(|d| d.try_recv()) {
            Some(Ok(d)) => {
                p.drawing = None;
                p.picture = d.map(|(w, h, data)| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &data);
                    ctx.load_texture("print preview", img, egui::TextureOptions::LINEAR)
                });
            }
            Some(Err(TryRecvError::Disconnected)) => p.drawing = None,
            _ => {}
        }
        let mut done = vec![];
        p.jobs.retain(|j| match j.try_recv() {
            Ok(r) => {
                done.push(r);
                false
            }
            Err(e) => e == TryRecvError::Empty,
        });
        for r in done {
            match r {
                Ok(s) => self.tab().s.info(m!("Sent to the printer. {}", s)),
                Err(e) => {
                    let s = m!("Cannot plot: {}", e).to_string();
                    self.tab().s.log.push(Line::Error(s.clone()));
                    self.dialog = Some(Dialog::Message(s));
                }
            }
        }
    }

    fn preview(&mut self, ctx: &egui::Context, layout: Layout) {
        let setup = self.config.print.setup.clone();
        let t = &self.tabs[self.now];
        let key = (t.key(), t.s.doc.space(), t.s.doc.revision(), setup.clone());
        // One at a time; a newer state is drawn after it.
        if self.print.drawing.is_some() || self.print.drawn.as_ref() == Some(&key) {
            return;
        }
        let doc = t.s.doc.snapshot();
        self.print.drawing = Some(aside(ctx, move || png::pixels(&doc, &layout.page, setup.look(), PIXELS)));
        self.print.drawn = Some(key);
    }
}

fn paper_name(size: (f64, f64)) -> String {
    let (w, h) = (size.0.min(size.1), size.0.max(size.1));
    SHEETS.iter().find(|s| s.1 == w && s.2 == h).map_or_else(|| format!("{} × {}", input::fmt(w), input::fmt(h)), |s| s.0.into())
}

/// Returns the dialog that stays open, if any.
pub fn show(app: &mut App, ctx: &egui::Context) -> Option<Dialog> {
    let mut open = true;
    let mut next = None;
    let layout = app.config.print.setup.layout(&app.tabs[app.now].s.doc);
    app.preview(ctx, layout);
    egui::Window::new(t!("Plot"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(330.0);
                    next = settings(app, ui, layout);
                });
                ui.separator();
                sheet(app, ui, layout);
            });
        });
    next.unwrap_or(open.then_some(Dialog::Print))
}

fn sheet(app: &App, ui: &mut Ui, layout: Layout) {
    let t = &app.theme;
    let (r, _) = ui.allocate_exact_size(SPACE, Sense::hover());
    let size = vec2(layout.page.size.0 as f32, layout.page.size.1 as f32);
    let k = (r.width() / size.x).min(r.height() / size.y);
    let paper = Rect::from_center_size(r.center(), size * k).shrink(3.0);
    let p = ui.painter();
    p.rect_filled(paper, 0.0, Color32::WHITE);
    if let Some(x) = &app.print.picture {
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        // While a sheet of another shape is on its way, the old one would be squeezed.
        let same = (x.aspect_ratio() - size.x / size.y).abs() < 0.01;
        if same {
            p.image(x.id(), paper, all, Color32::WHITE);
        }
    }
    let edge = if layout.cut { t.warning.0 } else { t.border.0 };
    p.rect_stroke(paper, 0.0, Stroke::new(if layout.cut { 2.0 } else { 1.0 }, edge), StrokeKind::Outside);
}

/// `Some` when the dialog gives way to something else, or to nothing.
fn settings(app: &mut App, ui: &mut Ui, layout: Layout) -> Option<Option<Dialog>> {
    let (mut next, mut pick) = (None, false);
    let round = app.ui.round();
    let theme = app.theme.clone();
    let own = app.tab().s.doc.settings().clone();
    let view = app.tab().canvas.visible();

    let found = app.print.printers.clone();
    let names = found.as_ref().map(|p| p.names.clone()).unwrap_or_default();
    let c = &mut app.config.print;
    let to = [Some(c.printer.clone()), found.as_ref().and_then(|p| p.default.clone()), names.first().cloned()];
    let to = to.into_iter().flatten().find(|n| names.contains(n));
    row(ui, t!("Printer"), |ui| match &to {
        Some(now) => {
            egui::ComboBox::from_id_salt("printer").selected_text(now).width(200.0).show_ui(ui, |ui| {
                for n in &names {
                    if ui.selectable_label(n == now, n).clicked() {
                        c.printer = n.clone();
                    }
                }
            });
        }
        None if found.is_none() => {
            ui.weak(t!("Looking for printers…"));
        }
        None => {
            ui.weak(t!("None found"));
        }
    });
    let mut copies = c.copies.max(1) as f64;
    if row(ui, t!("Copies"), |ui| number(ui, "copies", round, &mut copies)) {
        c.copies = copies.round().clamp(1.0, 999.0) as u32;
    }
    ui.separator();

    let s = &mut c.setup;
    heading(ui, t!("What to plot"));
    ui.horizontal_wrapped(|ui| {
        for (a, n) in [(Area::Sheet, t!("Whole sheet")), (Area::Extents, t!("Extents"))] {
            if ui.selectable_label(s.area == a, n).clicked() {
                s.area = a;
            }
        }
        let window = matches!(s.area, Area::Window(_));
        if ui.selectable_label(window && s.area != Area::Window(view), t!("Window…")).on_hover_text(t!("Specify two corners in the drawing")).clicked() {
            pick = true;
        }
        if ui.selectable_label(s.area == Area::Window(view), t!("Display")).clicked() {
            s.area = Area::Window(view);
        }
    });
    ui.add_space(4.0);
    row(ui, t!("Paper"), |ui| {
        let same = format!("{} ({})", t!("As drawn"), paper_name(own.paper));
        let now = if s.paper.is_empty() { same.clone() } else { s.paper.clone() };
        egui::ComboBox::from_id_salt("sheet").selected_text(now).width(200.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut s.paper, String::new(), same);
            for x in SHEETS {
                let n = if x.0.starts_with('B') { format!("{} (JIS)", x.0) } else { x.0.into() };
                ui.selectable_value(&mut s.paper, x.0.into(), n);
            }
        });
    });
    row(ui, t!("Drawing orientation"), |ui| {
        for (v, n) in [(Turn::Auto, t!("Automatic")), (Turn::Portrait, t!("Portrait")), (Turn::Landscape, t!("Landscape"))] {
            ui.selectable_value(&mut s.turn, v, n);
        }
    });
    row(ui, t!("Scale"), |ui| {
        if ui.selectable_label(s.zoom == Zoom::Fit, t!("Fit to paper")).clicked() {
            s.zoom = Zoom::Fit;
        }
        let fixed = matches!(s.zoom, Zoom::Ratio(_));
        if ui.selectable_label(fixed, "1:").clicked() && !fixed {
            s.zoom = Zoom::Ratio(own.scale);
        }
        let mut n = (layout.page.scale * 100.0).round() / 100.0;
        if number(ui, "print scale", round, &mut n) && n > 0.0 && n.is_finite() {
            s.zoom = Zoom::Ratio(n);
        }
    });
    if s.zoom == Zoom::Fit && s.area != Area::Sheet {
        row(ui, t!("Margin (mm)"), |ui| {
            let mut n = s.margin;
            if number(ui, "margin", round, &mut n) && (0.0..=100.0).contains(&n) {
                s.margin = n;
            }
        });
    }
    ui.checkbox(&mut s.mono, t!("Everything in black"));
    if layout.cut {
        ui.colored_label(theme.warning.0, t!("Larger than the paper: the edges are cut off."));
    }
    ui.separator();
    pens(app, ui, round);
    ui.separator();

    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(to.is_some(), Button::new(t!("Plot"))).clicked()
            && let Some(to) = to
        {
            let (doc, title) = (app.tab().s.doc.snapshot(), app.tab().title());
            let c = &app.config.print;
            let (setup, copies) = (c.setup.clone(), c.copies.max(1));
            app.print.jobs.push(aside(ui.ctx(), move || printer::send(&doc, &setup, &to, &title, copies)));
            next = Some(None);
        }
        if ui.button(t!("Open as PDF")).on_hover_text(t!("Print from the PDF viewer, at 100 %")).clicked() {
            let setup = app.config.print.setup.clone();
            let title = app.tab().title();
            match printer::view(&app.tab().s.doc, &setup, &title) {
                Ok(p) => app.tab().s.info(m!("Wrote {}", p.display())),
                Err(e) => next = Some(Some(Dialog::Message(m!("Cannot plot: {}", e).to_string()))),
            }
        }
        if ui.button(t!("Save as PDF…")).clicked()
            && let Some(p) = app.ask_path("pdf", "PDF")
        {
            let look = app.config.print.setup.look();
            let data = pdf::write(&app.tab().s.doc, &layout.page, look);
            match shaku_io::write_file(&p, &data) {
                Ok(()) => app.tab().s.info(m!("Wrote {}", p.display())),
                Err(e) => next = Some(Some(Dialog::Message(m!("Cannot save {}: {}", p.display(), e).to_string()))),
            }
        }
    });
    if pick {
        app.run("PLOTWINDOW");
        next = Some(None);
    }
    next
}

/// Line weights by colour. They belong to the drawing, as in Jw_cad.
fn pens(app: &mut App, ui: &mut Ui, round: u64) {
    let pens = app.tab().s.doc.settings().pens.clone();
    let mut script = None;
    ui.collapsing(t!("Lineweight of each color (mm)"), |ui| {
        ui.weak(t!("For objects and layers without a lineweight of their own."));
        let mut all: Vec<u8> = (1..=9).chain(pens.keys().copied()).collect();
        all.sort();
        all.dedup();
        egui::Grid::new("pens").num_columns(3).min_col_width(96.0).show(ui, |ui| {
            for (i, n) in all.into_iter().enumerate() {
                let c = aci_rgb(n);
                let ink = if n == 7 { app.theme.ink.0 } else { Color32::from_rgb(c.0, c.1, c.2) };
                ui.horizontal(|ui| {
                    swatch(ui, ink, vec2(16.0, 16.0), app.theme.border.0).on_hover_text(n.to_string());
                    let now = pens.get(&n).map_or(String::new(), |w| input::fmt(*w));
                    let shown = if now.is_empty() { "0.25".to_string() } else { now };
                    if let Some(s) = field(ui, ("pen", n), round, &shown, 56.0) {
                        let s = input::normalize(&s);
                        script = Some(format!("PENWIDTH {n} {}", if s.trim().is_empty() { "0" } else { s.trim() }));
                    }
                });
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    });
    if let Some(c) = script {
        let s = &mut app.tab().s;
        if let Err(e) = s.script(&c) {
            s.log.push(Line::Error(e));
        }
    }
}
