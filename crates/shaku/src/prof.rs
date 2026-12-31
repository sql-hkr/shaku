//! Window of the profiler; see `shaku_core::prof`.
use crate::app::App;
use eframe::egui::{self, Align, Grid, Layout, Rect, RichText, Sense, pos2, vec2};
use shaku_core::prof;

/// Frames looked at.
const LAST: usize = 120;

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.profiler {
        return;
    }
    // Its own work is on the list, too.
    let _p = prof::span("profiler");
    let events = prof::frames(LAST);
    let times: Vec<f32> = events.iter().filter(|e| e.name == prof::FRAME).map(|e| e.time as f32 / 1e6).collect();
    let n = times.len().max(1) as f64;
    let (mut open, mut save) = (true, false);
    egui::Window::new(t!("Profiler")).open(&mut open).default_pos(pos2(20.0, 170.0)).resizable(false).show(ctx, |ui| {
        // A bar per frame; the full height is a sixtieth of a second.
        let (r, _) = ui.allocate_exact_size(vec2(LAST as f32 * 3.0, 40.0), Sense::hover());
        let v = ui.visuals();
        ui.painter().rect_filled(r, 0.0, v.extreme_bg_color);
        for (i, t) in times.iter().rev().enumerate() {
            let x = r.right() - 3.0 * i as f32;
            let full = t * 60.0 / 1000.0;
            let c = if full > 1.0 { v.error_fg_color } else { v.hyperlink_color };
            ui.painter().rect_filled(Rect::from_min_max(pos2(x - 2.0, r.bottom() - r.height() * full.clamp(0.03, 1.0)), pos2(x, r.bottom())), 0.0, c);
        }
        Grid::new("spans").striped(true).num_columns(4).show(ui, |ui| {
            let cell = |ui: &mut egui::Ui, s: String| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.monospace(s));
            };
            ui.weak(t!("Average per frame"));
            for h in [t!("Calls"), "ms", t!("Longest")] {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak(h));
            }
            ui.end_row();
            for r in prof::tree(events) {
                ui.label(RichText::new(format!("{:w$}{}", "", r.name, w = r.depth * 2)).monospace());
                cell(ui, format!("{:.1}", r.count as f64 / n));
                cell(ui, format!("{:.3}", r.total as f64 / n / 1e6));
                cell(ui, format!("{:.3}", r.max as f64 / 1e6));
                ui.end_row();
            }
        });
        save = ui.button(t!("Save trace…")).on_hover_text(t!("Opens in ui.perfetto.dev or chrome://tracing")).clicked();
    });
    if save && let Some(p) = app.ask_path("json", "JSON") {
        app.save_trace(&p);
    }
    if !open {
        app.toggle_profiler();
    }
}
