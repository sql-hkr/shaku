//! Drawings, files and everything that happens around the canvas.
use crate::canvas::{Canvas, Setup};
use crate::gpu::Gpu;
use crate::live::{Follow, Live};
use crate::menu;
use crate::panels::Finder;
use crate::compare::Against;
use crate::places::{Checker, Places, Shown, Source};
use crate::theme::{Choice, Theme};
use crate::ui::{self, Dialog, Panels};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use serde::{Deserialize, Serialize};
use shaku_core::snap::SnapModes;
use shaku_core::*;
use shaku_engine::{Line, Request, Session, find, i18n, input, m};
use shaku_host::files::{Loss, stamp};
use shaku_host::recovery::{Found, Meta, Recovery};
use shaku_host::{files, updates};
use shaku_host::versions::{self, Version, Versions};
use shaku_io::Format;
use shaku_render::Look;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Kept between sessions.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Empty: as the system says.
    pub lang: String,
    pub theme: Choice,
    pub recent: Vec<PathBuf>,
    /// Commands people have used, the last one first.
    pub used: Vec<String>,
    pub panels: Panels,
    pub weights: bool,
    pub cross: bool,
    pub wheel_pans: bool,
    /// Exports in black only.
    pub mono: bool,
    pub osnap: bool,
    pub snaps: SnapModes,
    pub ortho: bool,
    pub polar: bool,
    pub tracking: bool,
    pub grid: bool,
    pub grid_snap: bool,
    pub grid_step: f64,
    /// Minutes between copies of unsaved drawings; 0 for none.
    pub autosave: u32,
    pub print: crate::print::Choice,
    /// Where AI programs may read and write drawings; none: with the documents.
    pub ai_folder: Option<PathBuf>,
    /// Ask for new versions.
    pub updates: bool,
    /// When there was an answer, in seconds since 1970, and the newest version it told.
    asked: u64,
    newest: String,
}

impl Config {
    /// It comes first among commands that fit what is typed equally well.
    pub fn uses(&mut self, name: &str) {
        self.used.retain(|u| u != name);
        self.used.insert(0, name.into());
        self.used.truncate(30);
    }

    /// A version after this one.
    pub fn newer(&self) -> Option<&str> {
        Some(&*self.newest).filter(|v| self.updates && updates::newer(v, env!("CARGO_PKG_VERSION")))
    }
}

impl Default for Config {
    fn default() -> Self {
        let e = shaku_engine::Env::default();
        Config {
            lang: String::new(),
            theme: Choice::default(),
            recent: vec![],
            used: vec![],
            panels: Panels::default(),
            weights: true,
            cross: false,
            wheel_pans: false,
            mono: false,
            osnap: e.osnap,
            snaps: e.snaps,
            ortho: e.ortho,
            polar: e.polar,
            tracking: e.tracking,
            grid: e.grid,
            grid_snap: e.grid_snap,
            grid_step: e.grid_step,
            autosave: 1,
            print: Default::default(),
            ai_folder: None,
            updates: true,
            asked: 0,
            newest: String::new(),
        }
    }
}

pub struct Tab {
    pub s: Session,
    pub canvas: Canvas,
    pub path: Option<PathBuf>,
    /// The file is an R12 DXF and stays one.
    pub r12: bool,
    saved: u64,
    pub stamp: Option<SystemTime>,
    /// What saving over the file would remove from it.
    pub loss: Option<Loss>,
    /// Number in the name of a drawing without a file.
    number: usize,
    /// A file the user agreed to replace.
    agreed: Option<PathBuf>,
    /// Name of the copy for a restart, unlike that of any other drawing.
    key: u64,
    /// Revision of that copy, if there is one.
    copied: Option<u64>,
    /// An AI is drawing it.
    pub live: Option<Follow>,
    pub places: Places,
    /// Another file it is compared with.
    pub against: Option<Against>,
    /// The change by an AI that is looked at.
    pub shown: Option<Shown>,
}

impl Tab {
    pub fn new(doc: Document, number: usize) -> Tab {
        let s = Session::new(doc);
        Tab { saved: s.doc.revision(), s, canvas: Canvas::default(), path: None, r12: false, stamp: None, loss: None, number, agreed: None, key: 0, copied: None, live: None, places: Places::default(), against: None, shown: None }
    }
    pub fn dirty(&self) -> bool {
        self.s.doc.revision() != self.saved
    }
    pub fn key(&self) -> u64 {
        self.key
    }
    pub fn title(&self) -> String {
        self.live.as_ref().map_or_else(|| title(self.path.as_deref(), self.number), Follow::title)
    }
    pub fn clean(&mut self) {
        self.saved = self.s.doc.revision();
    }
    pub fn unsaved(&mut self) {
        self.saved = u64::MAX;
    }
    pub fn belongs_to(&mut self, p: PathBuf) {
        self.stamp = stamp(&p);
        self.path = Some(p);
    }
    /// A new drawing nobody has touched yet.
    fn blank(&self) -> bool {
        self.path.is_none() && !self.dirty() && self.s.doc.total() == 0
    }
}

/// `--shot` and `--do`: draw something, take a picture of the window, quit.
#[derive(Default)]
pub struct Shot {
    pub file: Option<PathBuf>,
    pub script: String,
    /// `--film`: pictures of the window into this folder while an AI draws, until it is done.
    pub film: Option<PathBuf>,
    filmed: Option<Instant>,
    /// The frame that got the last key: a film has several for each picture.
    handed: u32,
    /// `--keys`: what a hand does before the picture, a step in every other frame.
    pub keys: Vec<String>,
    pub frames: u32,
    /// Milliseconds spent on each frame, printed with the picture.
    pub times: Vec<f64>,
}

impl Shot {
    pub fn on(&self) -> bool {
        self.file.is_some() || self.film.is_some()
    }

    /// `400,300` moves the mouse there, `click` and `rclick` press its buttons, `Shift+Space` a key, and `'text` types.
    fn hand(&mut self, raw: &mut egui::RawInput) {
        if std::mem::replace(&mut self.handed, self.frames) == self.frames {
            return;
        }
        let Some((step, false)) = self.frames.checked_sub(4).map(|n| (n as usize / 2, n % 2 == 1)) else { return };
        let Some(word) = self.keys.get(step) else { return };
        let at = |w: &str| w.split_once(',').and_then(|(x, y)| Some(egui::pos2(x.parse().ok()?, y.parse().ok()?)));
        if let Some(t) = word.strip_prefix('\'') {
            raw.events.push(egui::Event::Text(t.into()));
        } else if let Some(p) = at(word) {
            raw.events.push(egui::Event::PointerMoved(p));
        } else if word == "click" || word == "rclick" {
            let Some(pos) = self.keys[..step].iter().rev().find_map(|w| at(w)) else { return };
            let button = if word == "click" { egui::PointerButton::Primary } else { egui::PointerButton::Secondary };
            raw.events.extend([true, false].map(|pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE }));
        } else if let Some(key) = Key::from_name(word.trim_start_matches("Shift+")) {
            let modifiers = if word.starts_with("Shift+") { Modifiers::SHIFT } else { Modifiers::NONE };
            raw.events.extend([true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }));
            // The system sends both.
            if key == Key::Space {
                raw.events.push(egui::Event::Text(" ".into()));
            }
        }
    }
}

pub struct App {
    pub tabs: Vec<Tab>,
    pub now: usize,
    pub config: Config,
    pub theme: Theme,
    applied: Option<(Theme, &'static str)>,
    pub dialog: Option<Dialog>,
    pub input: String,
    pub history: Vec<String>,
    pub at: usize,
    pub ui: ui::State,
    pub print: crate::print::State,
    gpu: bool,
    count: usize,
    checked: Instant,
    files: Arc<Files>,
    quitting: bool,
    pub shot: Shot,
    recovery: Option<Recovery>,
    pub versions: Option<Versions>,
    pub live: Option<Live>,
    newest: Option<Receiver<String>>,
    keys: u64,
    copied_at: Option<Instant>,
    copy_error: String,
    pub profiler: bool,
    pub checker: Checker,
    /// Where `--profile` wants the trace.
    trace: Option<PathBuf>,
}

pub fn title(path: Option<&Path>, number: usize) -> String {
    match path {
        Some(p) => p.file_name().unwrap_or_default().to_string_lossy().into(),
        None => m!("Drawing {}", number).to_string(),
    }
}

/// Extensions of drawings, for file dialogs that tell large letters from small ones.
fn readable() -> Vec<&'static str> {
    files::READABLE.into_iter().chain(["JWW", "DXF", "DWG"]).collect()
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Open files and when they were written, as far as the window knows.
type Files = Mutex<Vec<(PathBuf, Option<SystemTime>)>>;

/// Wakes the window when one of them has changed. If it looked itself, it could never rest.
fn look_after(ctx: &egui::Context) -> Arc<Files> {
    let files = Arc::new(Files::default());
    let (weak, ctx) = (Arc::downgrade(&files), ctx.clone());
    std::thread::spawn(move || {
        while let Some(f) = weak.upgrade() {
            let known = f.lock().unwrap_or_else(PoisonError::into_inner).clone();
            drop(f);
            if known.iter().any(|(p, s)| stamp(p).is_some_and(|now| Some(now) != *s)) {
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_millis(1100));
        }
    });
    files
}

impl App {
    pub fn new(cc: &eframe::CreationContext, samples: u16, open: &[PathBuf], lang: Option<String>, shot: Shot, trace: Option<PathBuf>) -> App {
        let test = shot.on();
        let config: Config = cc.storage.filter(|_| !test).and_then(|s| eframe::get_value(s, "config")).unwrap_or_default();
        let gpu = cc.wgpu_render_state.as_ref().map(|r| {
            let g = Gpu::new(r, samples as u32);
            r.renderer.write().callback_resources.insert(g);
        });
        fonts(&cc.egui_ctx);
        // Zooming is for the drawing, not for the window.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut a = App {
            tabs: vec![],
            now: 0,
            theme: config.theme.current(),
            config,
            applied: None,
            dialog: None,
            input: String::new(),
            history: vec![],
            at: 0,
            ui: ui::State::default(),
            print: Default::default(),
            gpu: gpu.is_some(),
            count: 0,
            checked: Instant::now(),
            files: look_after(&cc.egui_ctx),
            quitting: false,
            shot,
            recovery: None,
            versions: Versions::standard(),
            live: None,
            newest: None,
            keys: 0,
            copied_at: None,
            copy_error: String::new(),
            profiler: false,
            checker: Checker::default(),
            trace,
        };
        // Before the window shows: Windows often keeps the colour of the title bar that it had then.
        #[cfg(windows)]
        if let Some(w) = cc.winit_window() {
            w.set_theme(Some(if a.theme.dark { winit::window::Theme::Dark } else { winit::window::Theme::Light }));
        }
        a.language();
        // For this run only.
        if let Some(l) = lang {
            i18n::set_lang(&l);
        }
        a.add(Document::new());
        open.iter().for_each(|p| a.open(p));
        if !test {
            a.look_for_copies();
            a.live = Live::start(&cc.egui_ctx);
            a.look_for_updates(&cc.egui_ctx);
        }
        if a.shot.film.is_some() {
            a.live = Live::start(&cc.egui_ctx);
        }
        let script = std::mem::take(&mut a.shot.script);
        for l in script.split(';').map(str::trim).filter(|l| !l.is_empty()) {
            // `NAME...` leaves the command waiting.
            match l.strip_suffix("...") {
                Some(l) => a.run(l),
                None => {
                    if let Err(e) = a.tab().s.script(l) {
                        eprintln!("{e}");
                    }
                }
            }
        }
        a
    }

    /// Once a day. Without an answer, the next start asks again.
    fn look_for_updates(&mut self, ctx: &egui::Context) {
        if !self.config.updates || now().abs_diff(self.config.asked) < updates::DAY {
            return;
        }
        let (to, from) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(v) = updates::ask() {
                let _ = to.send(v);
                ctx.request_repaint();
            }
        });
        self.newest = Some(from);
    }

    fn language(&self) {
        let system = sys_locale::get_locale().unwrap_or_default();
        let chosen = !self.config.lang.is_empty() && i18n::set_lang(&self.config.lang);
        if !chosen && !i18n::set_lang(&system) {
            i18n::set_lang("en");
        }
    }

    pub fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.now]
    }

    fn add(&mut self, doc: Document) {
        self.count += 1;
        let mut t = Tab::new(doc, self.count);
        self.keys += 1;
        t.key = self.keys;
        let c = &self.config;
        let e = &mut t.s.env;
        (e.osnap, e.snaps, e.ortho, e.polar, e.tracking) = (c.osnap, c.snaps, c.ortho, c.polar, c.tracking);
        (e.grid, e.grid_snap, e.grid_step) = (c.grid, c.grid_snap, c.grid_step);
        if let Some(old) = self.tabs.get(self.now) {
            t.s.env = old.s.env.moved_to(&t.s.env);
        }
        self.tabs.push(t);
        self.show_tab(self.tabs.len() - 1);
    }

    /// Settings and the clipboard belong to the window, not to one drawing.
    pub fn show_tab(&mut self, i: usize) {
        if i != self.now && self.now < self.tabs.len() && i < self.tabs.len() {
            self.tabs[self.now].s.cancel();
            let env = self.tabs[self.now].s.env.clone();
            let t = &mut self.tabs[i].s;
            t.cancel();
            t.env = env.moved_to(&t.env);
        }
        self.now = i;
    }

    /// The empty drawing of the start makes room.
    pub fn add_over_blank(&mut self, doc: Document) {
        let blank = self.tabs.get(self.now).is_some_and(Tab::blank).then_some(self.now);
        self.add(doc);
        if let Some(i) = blank {
            self.tabs.remove(i);
            self.now = self.tabs.len() - 1;
        }
    }

    // ---- copies for a restart -----------------------------------------------------

    fn look_for_copies(&mut self) {
        let root = eframe::storage_dir("shaku").ok_or(std::io::ErrorKind::NotFound.into()).map(|d| d.join("recovery"));
        match root.and_then(|d| Recovery::start(&d)) {
            Ok(r) => {
                let found = r.found();
                if !found.is_empty() {
                    self.dialog = Some(Dialog::Recover(found));
                }
                self.recovery = Some(r);
            }
            Err(e) => self.tab().s.error(m!("Unsaved drawings cannot be copied automatically: {}", e)),
        }
    }

    /// Bring the copies in line with the drawings: write those of changed drawings when it is
    /// time, or `now`, and remove those of drawings that were saved or closed.
    fn copy_unsaved(&mut self, ctx: &egui::Context, now: bool) {
        let Some(r) = &self.recovery else { return };
        for t in &mut self.tabs {
            if !t.dirty() && t.copied.take().is_some() {
                r.remove(t.key);
            }
        }
        let stale = |t: &Tab| t.dirty() && t.copied != Some(t.s.doc.revision());
        if (now || self.config.autosave > 0) && self.tabs.iter().any(stale) {
            let every = Duration::from_secs(self.config.autosave as u64 * 60);
            let wait = self.copied_at.map_or(Duration::ZERO, |at| every.saturating_sub(at.elapsed()));
            if now || wait.is_zero() {
                self.copied_at = Some(Instant::now());
                for t in self.tabs.iter_mut().filter(|t| stale(t)) {
                    let meta = Meta { path: t.path.clone(), stamp: t.stamp, r12: t.r12, number: t.number, at: SystemTime::now(), loss: t.loss.clone() };
                    r.write(t.key, &t.s.doc, meta);
                    t.copied = Some(t.s.doc.revision());
                }
            } else {
                // Also while the window is hidden.
                ctx.request_repaint_after(wait);
            }
        }
        for done in r.results() {
            let Err(e) = done else {
                self.copy_error.clear();
                continue;
            };
            // All of them again next time.
            self.tabs.iter_mut().filter_map(|t| t.copied.as_mut()).for_each(|c| *c = u64::MAX);
            // Said once, not every minute.
            if e != self.copy_error {
                self.tabs[self.now].s.error(m!("Unsaved drawings cannot be copied automatically: {}", e));
                self.copy_error = e;
            }
        }
    }

    pub fn restore(&mut self, found: &[Found]) {
        let mut failed = vec![];
        for f in found {
            let (doc, meta) = match (files::open(&f.file), &f.meta) {
                (Ok((doc, _)), Some(m)) => (doc, m),
                (Err(e), _) => {
                    failed.push(format!("{}: {e}", f.file.display()));
                    continue;
                }
                (_, None) => {
                    failed.push(f.file.display().to_string());
                    continue;
                }
            };
            // The older state from the file itself, opened at the start.
            if meta.path.is_some()
                && let Some(i) = self.tabs.iter().position(|t| t.path == meta.path && !t.dirty())
            {
                self.show_tab(i);
                self.drop_tab();
            }
            self.add_over_blank(doc);
            let key = self.keys;
            let adopted = self.recovery.as_mut().map(|r| r.adopt(f, key));
            self.count = self.count.max(meta.number);
            let t = self.tab();
            (t.path, t.stamp, t.r12, t.number) = (meta.path.clone(), meta.stamp, meta.r12, meta.number);
            t.loss = meta.loss.clone();
            // Like no revision: not saved yet.
            t.saved = u64::MAX;
            t.copied = matches!(adopted, Some(Ok(()))).then(|| t.s.doc.revision());
            t.s.info(m!("Restored {} ({} objects). Save it to keep it.", t.title(), t.s.doc.total()));
        }
        if !failed.is_empty() {
            self.fail(m!("These copies cannot be read. They were left where they are: {}", failed.join("\n")).to_string());
        }
    }

    pub fn discard(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.discard();
        }
    }

    // ---- files ------------------------------------------------------------------

    pub fn open(&mut self, p: &Path) {
        let p = &std::path::absolute(p).unwrap_or(p.into());
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref() == Some(p)) {
            return self.show_tab(i);
        }
        match files::open(p) {
            Ok((mut doc, r)) => {
                let lost = files::refresh(&mut doc, p, None);
                self.add_over_blank(doc);
                self.count -= 1;
                let t = self.tab();
                t.path = Some(p.into());
                t.stamp = stamp(p);
                t.loss = Loss::of(p, &r);
                t.s.info(m!("Opened {} ({} objects)", p.display(), t.s.doc.total()));
                if let Some(k) = r.unit_scale {
                    t.s.info(m!("Converted to millimetres (factor {})", k));
                }
                if !r.is_clean() {
                    t.s.error(m!("Not carried over: {}", files::skipped(&r)));
                }
                if !lost.is_empty() {
                    t.s.error(m!("Attached drawings not found, shown as they were: {}", lost.join(", ")));
                }
                self.config.recent.retain(|x| x != p);
                self.config.recent.insert(0, p.into());
                self.config.recent.truncate(12);
            }
            Err(e) => {
                self.config.recent.retain(|x| x != p);
                self.fail(m!("Cannot open {}: {}", p.display(), e).to_string());
            }
        }
    }

    pub fn fail(&mut self, s: String) {
        self.tab().s.log.push(Line::Error(s.clone()));
        self.dialog = Some(Dialog::Message(s));
    }

    pub fn open_dialog(&mut self) {
        let mut d = rfd::FileDialog::new().add_filter(m!("Drawings").to_string(), &readable());
        if let Some(dir) = self.tab().path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        for p in d.pick_files().unwrap_or_default() {
            self.open(&p);
        }
    }

    /// A file to take something from.
    fn choose(&mut self, ext: &[&str], kind: String) -> Option<PathBuf> {
        let mut d = rfd::FileDialog::new().add_filter(kind, ext);
        if let Some(dir) = self.tab().path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        d.pick_file()
    }

    /// Ask for a name; the extension is added when missing.
    pub fn ask_path(&mut self, ext: &str, kind: &str) -> Option<PathBuf> {
        let t = self.tab();
        let mut stem = t.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| t.title(), |s| s.to_string_lossy().into());
        // Not the one name under which something would be lost.
        if let (Some(l), Some(p)) = (&t.loss, &t.path)
            && l.by(&p.with_file_name(format!("{stem}.{ext}"))).is_some()
        {
            stem += "-2";
        }
        let mut d = rfd::FileDialog::new().add_filter(kind, &[ext]).set_file_name(format!("{stem}.{ext}"));
        if let Some(dir) = t.path.as_ref().and_then(|p| p.parent()) {
            d = d.set_directory(dir);
        }
        let p = d.save_file()?;
        let right = p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
        Some(if right { p } else { p.with_file_name(format!("{}.{ext}", p.file_name()?.to_string_lossy())) })
    }

    /// Returns whether the drawing is safe on disk.
    pub fn save(&mut self) -> bool {
        // DWG can only be read, so its drawing goes to a file of another kind.
        let t = self.tab();
        let path = t.path.clone().or_else(|| t.live.as_ref()?.path.clone());
        match path.filter(|p| Format::from_path(p).is_some()) {
            Some(p) => {
                let r12 = self.tab().r12;
                // Somebody else may have written the file in the meantime.
                if self.tab().stamp.is_some() && stamp(&p) != self.tab().stamp {
                    self.dialog = Some(Dialog::Overwrite);
                    return false;
                }
                self.write(&p, r12)
            }
            None => self.save_as(Format::Shaku),
        }
    }

    pub fn save_as(&mut self, f: Format) -> bool {
        let (ext, kind) = match f {
            Format::Shaku => ("shaku", "Shaku"),
            Format::Jww => ("jww", "Jw_cad (JWW)"),
            Format::Dxf => ("dxf", "DXF 2007"),
            Format::DxfR12 => ("dxf", "DXF R12"),
        };
        let Some(p) = self.ask_path(ext, kind) else { return false };
        self.write(&p, f == Format::DxfR12)
    }

    pub fn write(&mut self, p: &Path, r12: bool) -> bool {
        if let Some(gone) = self.tab().loss.as_ref().and_then(|l| l.by(p)) {
            self.dialog = Some(Dialog::Lossy(p.into(), r12, gone));
            return false;
        }
        let versions = self.versions.clone();
        let t = self.tab();
        t.s.cancel();
        let done = files::encode(&t.s.doc, p, r12, Look::PAPER).and_then(|b| files::write(p, &b, versions.as_ref()));
        let warning = match done {
            Ok(w) => w,
            Err(e) => {
                self.fail(m!("Cannot save {}: {}", p.display(), e).to_string());
                return false;
            }
        };
        t.s.info(m!("Saved {}", p.display()));
        if let Some(m) = warning {
            t.s.error(m);
        }
        for (loud, m) in files::changes(&t.s.doc, p, r12) {
            if loud { t.s.error(m) } else { t.s.info(m) }
        }
        (t.path, t.r12, t.saved, t.stamp) = (Some(p.into()), r12, t.s.doc.revision(), stamp(p));
        t.live.iter_mut().for_each(|f| f.saved = true);
        self.config.recent.retain(|x| x != p);
        self.config.recent.insert(0, p.into());
        true
    }

    // ---- what was there before it was saved over --------------------------------

    fn show_versions(&mut self) {
        let Some(p) = self.tab().path.clone() else {
            return self.tab().s.info(m!("No earlier versions of this drawing are kept yet."));
        };
        let list = self.versions.as_ref().map(|v| v.list(&p)).unwrap_or_default();
        self.dialog = Some(Dialog::History(p, list));
    }

    /// As a new drawing, so that neither the file nor the drawing of now is touched.
    pub fn open_version(&mut self, of: &Path, v: &Version) {
        match files::open_of(&v.file, of) {
            Ok((mut doc, r)) => {
                files::refresh(&mut doc, of, None);
                self.add(doc);
                let t = self.tab();
                t.unsaved();
                t.loss = Loss::of(of, &r);
                t.s.info(m!("Opened {} as it was on {}. Save it to keep it.", title(Some(of), 0), versions::date(v.at)));
            }
            Err(e) => self.fail(m!("Cannot open {}: {}", v.file.display(), e).to_string()),
        }
    }

    pub fn export(&mut self, ext: &str) {
        let Some(p) = self.ask_path(ext, &ext.to_uppercase()) else { return };
        self.export_to(&p);
    }

    fn export_to(&mut self, p: &Path) {
        let look = Look { mono: self.config.mono, ..Look::PAPER };
        let versions = self.versions.clone();
        let t = self.tab();
        let csv = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        let bytes = if csv { Ok(files::parts_csv(&t.s.doc).into_bytes()) } else { files::encode(&t.s.doc, p, false, look) };
        match bytes.and_then(|b| files::write(p, &b, versions.as_ref())) {
            Ok(warning) => {
                t.s.info(m!("Wrote {}", p.display()));
                if let Some(m) = warning {
                    t.s.error(m);
                }
            }
            Err(e) => self.fail(m!("Cannot save {}: {}", p.display(), e).to_string()),
        }
    }

    /// Close a drawing, asking first when something would be lost.
    pub fn close(&mut self, i: usize) {
        self.show_tab(i);
        self.tab().s.cancel();
        if self.tab().dirty() {
            self.dialog = Some(Dialog::Unsaved);
        } else {
            self.drop_tab();
        }
    }

    pub fn drop_tab(&mut self) {
        let env = self.tab().s.env.clone();
        let t = self.tabs.remove(self.now);
        if let Some(r) = &self.recovery {
            r.remove(t.key);
        }
        if let (Some(l), Some(f)) = (&mut self.live, &t.live) {
            l.close(f);
        }
        if self.tabs.is_empty() {
            self.add(Document::new());
        }
        self.now = self.now.min(self.tabs.len() - 1);
        self.tab().s.env = shaku_engine::Env { last_dim: None, ..env };
    }

    pub fn quit(&mut self) {
        self.quitting = true;
    }
    pub fn stay(&mut self) {
        self.quitting = false;
    }

    /// Files changed by other programs, an MCP client for example.
    fn watch(&mut self) {
        {
            let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
            let open = || self.tabs.iter().filter_map(|t| Some((t.path.as_ref()?, t.stamp)));
            if !files.iter().map(|f| (&f.0, f.1)).eq(open()) {
                *files = open().map(|(p, s)| (p.clone(), s)).collect();
            }
        }
        if self.checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.checked = Instant::now();
        for t in &mut self.tabs {
            // What an AI draws comes from its server.
            let Some(p) = t.path.as_ref().filter(|_| t.live.is_none()) else { continue };
            let now = stamp(p);
            // Busy or edited drawings are left alone; saving asks then.
            if now.is_none() || now == t.stamp || t.dirty() || t.s.command().is_some() {
                continue;
            }
            if let Ok((doc, r)) = files::open(p) {
                t.loss = Loss::of(p, &r);
                let (env, view) = (t.s.env.clone(), t.canvas.view);
                t.s = Session::new(doc);
                t.s.env = env.moved_to(&t.s.env);
                t.canvas = Canvas::default();
                (t.canvas.view, t.canvas.fit) = (view, false);
                t.saved = t.s.doc.revision();
                t.places.reset();
                t.against.iter_mut().for_each(Against::stale);
                t.s.info(m!("Reloaded {}", p.display()));
                if !r.is_clean() {
                    t.s.error(m!("Not carried over: {}", files::skipped(&r)));
                }
                t.stamp = now;
            }
        }
    }

    // ---- commands -------------------------------------------------------------------

    pub fn run(&mut self, name: &str) {
        self.config.uses(name);
        self.input.clear();
        self.ui.tools = false;
        let t = self.tab();
        t.canvas.cancel();
        match name {
            // In the window these are panels.
            "FIND" => return self.ui.finder = Some(Finder::new()),
            "QSELECT" => return self.ui.quick = Some(Default::default()),
            "CHECK" => {
                self.tab().places.of = Source::Problems;
                return self.ui.places = true;
            }
            "UNDO" => return self.undo(),
            _ => {}
        }
        // The command asks for the name of a file, for scripts. Here people choose it.
        let file = match name {
            "WBLOCK" => Some(self.ask_path("shaku", "Shaku")),
            "XATTACH" | "COMPARE" => Some(self.choose(&readable(), m!("Drawings").to_string())),
            "IMAGEATTACH" => Some(self.choose(&["png", "jpg", "jpeg", "bmp", "PNG", "JPG", "JPEG", "BMP"], m!("Images").to_string())),
            _ => None,
        };
        if file == Some(None) {
            return;
        }
        let t = self.tab();
        if let Some(c) = find(name) {
            t.s.start(c);
        }
        if let Some(p) = file.flatten() {
            // The dialog has asked before replacing a file.
            t.agreed = Some(p.clone());
            t.s.submit(&p.display().to_string());
        }
        if name == "SYMBOL" {
            self.config.panels.symbols = true;
        }
        self.ui.focus = true;
    }

    /// A line from the command line.
    pub fn enter(&mut self, text: &str) {
        self.ui.tools = false;
        let typed = input::normalize(text);
        let panel = find(&typed).filter(|c| matches!(c.name, "FIND" | "QSELECT" | "CHECK" | "UNDO"));
        let idle = self.tab().s.command().is_none();
        // What Japanese input makes of the keys counts too.
        match (&*typed, panel) {
            ("]" | "」", _) if idle => return self.step(true),
            ("[" | "「", _) if idle => return self.step(false),
            (_, Some(c)) if idle => self.run(c.name),
            _ => {
                if let Some(c) = typed.split(' ').next().and_then(find).filter(|_| idle) {
                    self.config.uses(c.name);
                }
                self.tab().s.submit(text)
            }
        }
        if !text.trim().is_empty() {
            self.history.retain(|h| h != text);
            self.history.push(text.into());
        }
        self.at = self.history.len();
    }

    fn requests(&mut self, ctx: &egui::Context) {
        let versions = self.versions.clone();
        let t = self.tab();
        let dir = t.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf).or_else(std::env::home_dir).unwrap_or_default();
        for r in files::fulfil(&mut t.s, t.agreed.take().as_deref(), versions.as_ref(), |p| Ok(dir.join(p))) {
            match r {
                Ok(m) => t.s.info(m),
                Err(e) => t.s.log.push(Line::Error(e)),
            }
        }
        for r in std::mem::take(&mut self.tab().s.requests) {
            let t = &mut self.tabs[self.now];
            match r {
                Request::ZoomExtents => t.canvas.zoom_extents(&t.s.doc),
                Request::ZoomPrevious => t.canvas.zoom_previous(),
                Request::ZoomWindow(b) => t.canvas.zoom_window(b),
                Request::ZoomFactor(k) => t.canvas.zoom_by(k),
                Request::Pan(d) => t.canvas.view.center = t.canvas.view.center - d,
                Request::New => self.add(Document::new()),
                Request::Open(Some(p)) => self.open(Path::new(&p)),
                Request::Open(None) => self.open_dialog(),
                Request::Save(_) => {
                    self.save();
                }
                Request::SaveAs => {
                    self.save_as(Format::Shaku);
                }
                Request::Export(Some(p)) => self.export_to(Path::new(&p)),
                Request::Export(None) => self.export("pdf"),
                Request::Print(b) => self.open_print(b, ctx),
                Request::Close => self.close(self.now),
                Request::Quit => self.quit(),
                Request::Lang(l) => {
                    self.config.lang = l;
                    self.language();
                }
                Request::History => self.show_versions(),
                Request::Compare(p) => self.compare(&dir.join(p)),
                Request::TakeBack => self.take_back(),
                Request::Profile => self.toggle_profiler(),
                Request::Clean(on) => self.config.panels.clean(on),
                Request::Properties => self.config.panels.side ^= true,
                Request::Write(..) | Request::Attach(..) | Request::Image(..) => {}
                Request::Settings => self.dialog = Some(Dialog::Settings),
                Request::Theme { dark } => self.config.theme = Choice::of(dark),
            }
        }
        ctx.request_repaint();
    }

    // ---- profiler -------------------------------------------------------------------

    pub fn toggle_profiler(&mut self) {
        self.profiler = !self.profiler;
        prof::set(self.profiler || self.trace.is_some());
    }

    pub fn save_trace(&mut self, p: &Path) {
        match shaku_io::write_file(p, prof::trace().as_bytes()) {
            Ok(()) => self.tab().s.info(m!("Saved the trace: {}", p.display())),
            Err(e) => self.fail(m!("Cannot save {}: {}", p.display(), e).to_string()),
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) && !self.quitting {
                self.dialog = None;
            }
            return;
        }
        // Escape closes an open menu first.
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let press = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        let cmd = Modifiers::COMMAND;
        let shift = cmd | Modifiers::SHIFT;
        // Fields of the panels keep their own editing keys.
        let own = ctx.memory(|m| m.focused()).is_none_or(|f| f == ui::command_id());
        if press(Modifiers::NONE, Key::Escape) {
            self.input.clear();
            self.ui.focus = true;
            if std::mem::take(&mut self.ui.tools) | std::mem::take(&mut self.ui.history) {
                return;
            }
            let t = self.tab();
            t.places.leave();
            if !t.canvas.cancel() {
                if t.s.command().is_some() {
                    t.s.cancel();
                } else {
                    t.s.selection.clear();
                }
            }
        }
        let e = &mut self.tabs[self.now].s.env;
        for (k, v) in [(Key::F3, &mut e.osnap), (Key::F7, &mut e.grid), (Key::F8, &mut e.ortho), (Key::F9, &mut e.grid_snap), (Key::F10, &mut e.polar), (Key::F11, &mut e.tracking)] {
            if press(Modifiers::NONE, k) {
                *v = !*v;
            }
        }
        if press(Modifiers::NONE, Key::F12) {
            self.toggle_profiler();
        }
        if press(shift, Key::S) {
            self.save_as(Format::Shaku);
        }
        for (k, name) in [(Key::N, "NEW"), (Key::W, "CLOSE"), (Key::Q, "QUIT"), (Key::Comma, "OPTIONS")] {
            if press(cmd, k) {
                self.run(name);
            }
        }
        // As in AutoCAD.
        if press(cmd, Key::Num0) {
            self.config.panels.clean(!self.config.panels.clean);
        }
        if press(cmd, Key::Num1) {
            self.config.panels.side ^= true;
        }
        if press(cmd, Key::O) {
            self.open_dialog();
        }
        if press(cmd, Key::S) {
            self.save();
        }
        if press(cmd, Key::F) {
            self.run("FIND");
        }
        if press(cmd, Key::P) {
            self.run("PLOT");
        }
        if !own || !self.input.is_empty() {
            return;
        }
        if press(shift, Key::Z) || press(cmd, Key::Y) {
            self.tab().s.redo();
        }
        if press(cmd, Key::Z) {
            // While a command runs this takes back its last step.
            self.undo();
        }
        if press(cmd, Key::A) {
            let s = &mut self.tab().s;
            let all: Vec<Id> = s.doc.iter().filter(|(i, e)| s.doc.is_editable(*i, e)).map(|(i, _)| i).collect();
            s.toggle(&all, true);
        }
        let idle = self.tab().s.command().is_none();
        if idle {
            let mut to = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    let egui::Event::Text(s) = e else { return true };
                    to = match &**s {
                        "]" | "］" => Some("]"),
                        "[" | "［" => Some("["),
                        "." | "．" | "。" => Some("."),
                        _ => return true,
                    };
                    false
                })
            });
            match to {
                Some(".") => self.run("AGAIN"),
                Some(k) => self.step(k == "]"),
                None => {}
            }
        }
        let some = !self.tab().s.selection.is_empty();
        // Unlike a typed command, these keys are about what is lit.
        if idle && some && (press(Modifiers::NONE, Key::Delete) || press(Modifiers::NONE, Key::Backspace)) {
            self.tab().s.claim();
            self.run("ERASE");
        }
        // Copy and paste arrive as events of their own.
        let (mut copy, mut cut, mut paste) = (false, false, false);
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    // Text goes to the command line, unless objects were copied here.
                    egui::Event::Paste(s) if s.is_empty() || s == ui::CLIP => paste = true,
                    _ => return true,
                }
                false
            })
        });
        if (copy || cut) && idle && some {
            self.tab().s.claim();
            self.run(if cut { "CUTCLIP" } else { "COPYCLIP" });
            ctx.copy_text(ui::CLIP.into());
        }
        if paste && self.tab().s.env.clip.is_some() {
            self.run("PASTECLIP");
        }
    }

    fn restyle(&mut self, ctx: &egui::Context) {
        self.theme = self.config.theme.current();
        let now = (self.theme.clone(), i18n::lang());
        if self.applied.as_ref() != Some(&now) {
            self.theme.apply(ctx);
            self.applied = Some(now);
        }
    }

    fn remember(&mut self) {
        let e = &self.tabs[self.now].s.env;
        let c = &mut self.config;
        (c.osnap, c.snaps, c.ortho, c.polar, c.tracking) = (e.osnap, e.snaps, e.ortho, e.polar, e.tracking);
        (c.grid, c.grid_snap, c.grid_step) = (e.grid, e.grid_snap, e.grid_step);
    }

    fn film(&mut self, ctx: &egui::Context, folder: PathBuf) {
        const EVERY: Duration = Duration::from_millis(200);
        ctx.request_repaint_after(EVERY / 4);
        if self.shot.filmed.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        self.shot.filmed = Some(Instant::now());
        self.shot.frames += 1;
        let p = folder.join(format!("{:05}.png", self.shot.frames));
        let done = egui::ScreenshotCallback::new(move |img| {
            let [w, h] = img.resolution();
            let map = shaku_render::png::encode_rgba(w as u32, h as u32, img.as_raw());
            if let Some(Err(e)) = map.map(|m| std::fs::write(&p, m)) {
                eprintln!("{}: {e}", p.display());
            }
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
    }

    fn picture(&mut self, ctx: &egui::Context) {
        if let Some(f) = self.shot.film.clone() {
            self.shot.times.clear();
            return self.film(ctx, f);
        }
        let Some(p) = self.shot.file.clone() else { return self.shot.times.clear() };
        self.shot.frames += 1;
        ctx.request_repaint();
        if self.shot.frames == 30 + 2 * self.shot.keys.len() as u32 {
            let t = &self.shot.times;
            println!("frames: first {:.1} ms, then {:.1} ms", t.iter().take(5).fold(0.0f64, |a, b| a.max(*b)), t[10..].iter().sum::<f64>() / (t.len() - 10) as f64);
            let c = ctx.clone();
            let done = egui::ScreenshotCallback::new(move |img| {
                let Some(map) = shaku_render::png::encode_rgba(img.resolution()[0] as u32, img.resolution()[1] as u32, img.as_raw()) else { return };
                if let Err(e) = std::fs::write(&p, map) {
                    eprintln!("{}: {e}", p.display());
                }
                c.send_viewport_cmd(egui::ViewportCommand::Close);
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !self.shot.keys.is_empty() {
            // Nobody else at the mouse meanwhile.
            raw.events.clear();
            raw.focused = true;
            self.shot.hand(raw);
        }
        ui::one_input(self, ctx, &mut raw.events);
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.copy_unsaved(ctx, false);
        self.follow();
        if let Some(v) = self.newest.as_ref().and_then(|n| n.try_recv().ok()) {
            (self.config.asked, self.config.newest) = (now(), v);
        }
    }

    /// The system may end the program without asking about unsaved drawings; Quit in the menu of
    /// macOS does. They are copied then, whatever the settings say.
    fn on_exit(&mut self) {
        self.copy_unsaved(&egui::Context::default(), true);
        self.recovery = None;
        if let Some(p) = self.trace.take() {
            shaku_host::cli::save_trace(&p);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let start = Instant::now();
        let _p = prof::span(prof::FRAME);
        self.restyle(&ctx);
        self.watch();
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            self.open(f.path());
        }
        self.keys(&ctx);
        self.print_results(&ctx);
        self.look_for_problems(&ctx);
        self.compare_again();
        ui::show(self, ui);
        if !self.tabs[self.now].s.requests.is_empty() {
            self.requests(&ctx);
        }

        // Quitting goes through every unsaved drawing.
        if ctx.input(|i| i.viewport().close_requested()) && !self.shot.on() {
            self.quitting = true;
            if self.tabs.iter().any(Tab::dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if self.quitting && self.dialog.is_none() {
            match self.tabs.iter().position(Tab::dirty) {
                Some(i) => self.close(i),
                None => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        let t = &self.tabs[self.now];
        let title = format!("{}{} — Shaku", if t.dirty() { "● " } else { "" }, t.title());
        if self.ui.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.ui.title = title;
        }
        self.shot.times.push(start.elapsed().as_secs_f64() * 1e3);
        self.picture(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if !self.shot.on() {
            self.remember();
            eframe::set_value(storage, "config", &self.config);
        }
    }

    fn persist_egui_memory(&self) -> bool {
        !self.shot.on()
    }
}

impl App {
    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let t = &mut self.tabs[self.now];
        // Put back below, as the drawing changes while this is only read.
        let against = t.against.take();
        let looked = t.places.change().filter(|_| self.ui.places);
        if looked.is_none_or(|c| t.shown.as_ref().is_none_or(|s| !s.is(c, &t.s.doc))) {
            t.shown = looked.map(|c| Shown::new(c, &t.s.doc));
        }
        let shown = t.shown.take();
        let mark = t.places.mark().cloned();
        let color = if t.places.of == Source::Problems { self.theme.error.0 } else { self.theme.accent.0 };
        let set = Setup {
            theme: &self.theme,
            weights: self.config.weights,
            cross: self.config.cross,
            wheel_pans: self.config.wheel_pans,
            gpu: self.gpu,
            mark: mark.as_ref().map(|m| (m, color)),
            against: against.as_ref().filter(|_| self.ui.places && t.places.of == Source::Differences).or(shown.as_ref().and_then(|s| s.with.as_ref())),
        };
        let t = &mut self.tabs[self.now];
        let idle = t.s.command().is_none();
        let resp = t.canvas.show(ui, &mut t.s, &set);
        (t.against, t.shown) = (against, shown);
        // The menu is about what lies there, if nothing else is selected.
        if idle && resp.secondary_clicked() && t.s.selection.is_empty()
            && let Some(id) = t.canvas.cursor.and_then(|w| t.s.under(w))
        {
            t.s.toggle(&[id], true);
        }
        if resp.double_clicked() {
            t.canvas.double_click(&mut t.s);
        }
        if resp.clicked() || resp.secondary_clicked() {
            self.ui.focus = true;
        }
        if resp.contains_pointer() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        // The click that ends a command is not one for the menu.
        if self.tab().s.command().is_none() && (idle || !resp.secondary_clicked()) {
            menu::show(self, &resp);
        }
    }
}

/// Japanese letters come from the system's font, in its Japanese forms.
fn fonts(ctx: &egui::Context) {
    let Some((data, index)) = shaku_render::font::font().japanese() else { return };
    let mut f = egui::FontDefinitions::default();
    let mut d = egui::FontData::from_static(data);
    d.index = index;
    f.font_data.insert("japanese".into(), std::sync::Arc::new(d));
    for list in f.families.values_mut() {
        list.insert(1.min(list.len()), "japanese".into());
    }
    ctx.set_fonts(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changed_by_others_wakes_the_window() {
        let p = std::env::temp_dir().join(format!("shaku-wake-{}.txt", std::process::id()));
        std::fs::write(&p, "1").unwrap();
        let (to, woken) = std::sync::mpsc::channel();
        let ctx = egui::Context::default();
        ctx.set_request_repaint_callback(move |_| _ = to.send(()));
        let files = look_after(&ctx);
        *files.lock().unwrap() = vec![(p.clone(), stamp(&p))];
        assert!(woken.recv_timeout(Duration::from_millis(1500)).is_err());
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert!(woken.recv_timeout(Duration::from_secs(5)).is_ok());
        std::fs::remove_file(&p).unwrap();
    }
}
