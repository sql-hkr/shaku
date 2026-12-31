//! The page of the settings that lets AI programs draw with Shaku.
use crate::app::App;
use crate::ui::{Dialog, heading, row};
use eframe::egui::{self, Align, Button, Layout, RichText, Ui};
use shaku_engine::m;
use shaku_host::connect::{self, Error, Start, State as Is};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

struct Seen {
    at: Instant,
    with: Start,
    apps: Vec<(connect::App, Is)>,
}

#[derive(Default)]
pub struct State {
    /// This page, not the general one.
    pub shown: bool,
    picked: BTreeSet<&'static str>,
    /// What the settings of the programs said a moment ago.
    seen: Option<Seen>,
    /// What came of the last click, and whether it is a mistake.
    told: Option<(String, bool)>,
}

fn why(e: &Error) -> String {
    match e {
        Error::Unclear => t!("Its settings are written in a way Shaku does not understand, so they were left as they are").into(),
        Error::Moved => t!("Move Shaku to the Applications folder first, and open it from there").into(),
        Error::Io(e) => e.to_string(),
    }
}

pub fn page(app: &mut App, ui: &mut Ui) {
    let t = app.theme.clone();
    heading(ui, t!("Let AI apps draw with Shaku"));
    ui.label(t!("Shaku is added to the settings of the apps you choose here. Nothing else in them is changed."));
    ui.add_space(6.0);
    let Some(folder) = app.config.ai_folder.clone().or_else(connect::documents) else { return };
    row(ui, t!("Folder"), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(t!("Change…")).clicked()
                && let Some(p) = rfd::FileDialog::new().set_directory(&folder).pick_folder()
            {
                app.config.ai_folder = Some(p);
                app.ui.connect.told = None;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(folder.display().to_string()).truncate());
            });
        });
    });
    ui.weak(t!("AI apps can read and write the drawings in this folder and the folders in it, and no others."));
    ui.add_space(8.0);
    let start = match Start::here(folder) {
        Ok(s) => s,
        Err(e) => {
            ui.colored_label(t.error.0, why(&e));
            return;
        }
    };

    let s = &mut app.ui.connect;
    // They may change without us, too.
    if s.seen.as_ref().is_none_or(|x| x.at.elapsed() > Duration::from_secs(2) || x.with != start) {
        let apps: Vec<_> = connect::apps().into_iter().map(|a| (a.state(&start), a)).map(|(i, a)| (a, i)).collect();
        s.picked.retain(|n| apps.iter().any(|(a, i)| a.name == *n && !matches!(i, Is::On | Is::Unclear)));
        s.seen = Some(Seen { at: Instant::now(), with: start.clone(), apps });
    }
    let apps = s.seen.as_ref().map(|x| x.apps.clone()).unwrap_or_default();
    if apps.is_empty() {
        ui.label(t!("No AI app that Shaku knows was found on this computer."));
    }
    let mut leave = None;
    egui::Grid::new("ai apps").num_columns(3).striped(true).min_col_width(80.0).spacing([16.0, 6.0]).show(ui, |ui| {
        for (a, is) in &apps {
            let mut on = s.picked.contains(a.name);
            let free = !matches!(is, Is::On | Is::Unclear);
            let r = ui.add_enabled(free, egui::Checkbox::new(&mut on, a.name)).on_hover_text(a.file.display().to_string());
            if r.changed() {
                if on { s.picked.insert(a.name) } else { s.picked.remove(a.name) };
            }
            ui.scope(|ui| {
                ui.set_width(300.0);
                let (text, color) = match is {
                    Is::Off => (t!("Not connected").to_string(), t.dim.0),
                    Is::On => (t!("Connected").to_string(), t.accent.0),
                    Is::Folder(p) => (m!("Connected with another folder: {}", p.display()).to_string(), t.text.0),
                    Is::Other => (t!("Connected with an older place of Shaku or other options").to_string(), t.text.0),
                    Is::Unclear => (t!("Its settings cannot be read").to_string(), t.error.0),
                };
                ui.add(egui::Label::new(RichText::new(text).color(color)).truncate());
            });
            if matches!(is, Is::Off | Is::Unclear) {
                ui.label("");
            } else if ui.button(t!("Disconnect")).clicked() {
                leave = Some(a.clone());
            }
            ui.end_row();
        }
    });
    ui.add_space(8.0);
    let mut done: Vec<(&str, Result<(), Error>)> = vec![];
    let mut join = false;
    ui.horizontal(|ui| {
        if ui.add_enabled(!s.picked.is_empty(), Button::new(t!("Connect the chosen apps"))).clicked() {
            join = true;
            let chosen = apps.iter().filter(|(a, _)| s.picked.contains(a.name));
            done = chosen.map(|(a, _)| (a.name, a.connect(&start))).collect();
        }
        if ui.button(t!("Copy the settings for another app")).on_hover_text(t!("For apps that are not in the list")).clicked() {
            ui.ctx().copy_text(start.text());
            s.told = Some((t!("Copied. Paste it into the MCP settings of the app.").into(), false));
        }
    });
    if let Some(a) = leave {
        done = vec![(a.name, a.disconnect())];
    }
    if !done.is_empty() {
        let bad: Vec<String> = done.iter().filter_map(|(n, r)| Some(format!("{n}: {}", why(r.as_ref().err()?)))).collect();
        let good: Vec<&str> = done.iter().filter(|(_, r)| r.is_ok()).map(|(n, _)| *n).collect();
        let mut lines = bad.clone();
        if !good.is_empty() {
            let n = good.join(", ");
            lines.push(if join { m!("Connected: {}. Restart it if it is open, then ask it for a drawing.", n) } else { m!("Disconnected: {}. This takes effect when it is restarted.", n) }.to_string());
        }
        s.told = Some((lines.join("\n"), !bad.is_empty()));
        s.seen = None;
        ui.ctx().request_repaint();
    }
    if let Some((text, bad)) = &s.told {
        ui.add_space(4.0);
        ui.colored_label(if *bad { t.error.0 } else { t.text.0 }, text);
    }
}

/// The page opened from somewhere else.
pub fn open(app: &mut App) {
    app.ui.connect.shown = true;
    app.dialog = Some(Dialog::Settings);
}
