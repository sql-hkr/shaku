//! Places to look at one after another: what is wrong, what was searched for, what an AI has changed.
use crate::app::App;
use crate::status::chip;
use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Ui};
use shaku_core::near::Near;
use shaku_core::*;
use shaku_engine::check::{Problem, check};
use shaku_engine::filter::{KINDS, kind_of};
use shaku_engine::i18n::{lang, tr};
use shaku_engine::m;
use std::collections::{BTreeMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Source {
    #[default]
    Problems,
    Found,
    Changes,
}
const ALL: [Source; 3] = [Source::Problems, Source::Found, Source::Changes];

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub text: String,
    pub space: Space,
    pub at: BBox,
    pub ids: Vec<Id>,
    /// The drawing had it when it was opened.
    pub old: bool,
}

/// One list and where one is in it.
#[derive(Default)]
pub struct List {
    pub all: Vec<Place>,
    at: usize,
    /// Whether that place is being looked at. If not, it is the next one.
    on: bool,
}

impl List {
    /// The place looked at stays the same one. Once it is mended, the one behind it is next.
    pub fn set(&mut self, new: Vec<Place>) {
        let now = self.now().and_then(|p| new.iter().position(|n| n == p));
        (self.on, self.at) = (now.is_some(), now.unwrap_or(self.at.min(new.len())));
        self.all = new;
    }
    pub fn now(&self) -> Option<&Place> {
        self.all.get(self.at).filter(|_| self.on)
    }
    /// The next or the one before, around the end.
    fn step(&self, forward: bool) -> usize {
        let n = self.all.len().max(1);
        if forward { (self.at + self.on as usize) % n } else { (self.at + n - 1) % n }
    }
    pub fn at(&self) -> usize {
        self.at.min(self.all.len().saturating_sub(1))
    }
}

/// The lists of one drawing.
#[derive(Default)]
pub struct Places {
    lists: [List; 3],
    pub of: Source,
    /// State and language the problems were looked for in.
    checked: Option<State>,
    /// The check broke off, which must not look like a drawing without problems.
    failed: bool,
    /// What the file brought along. Drawings of others have hundreds, among which a new one would be lost.
    known: Option<HashSet<String>>,
    /// Bring the line of the list into view.
    scroll: bool,
}

impl Places {
    pub fn list(&mut self, s: Source) -> &mut List {
        &mut self.lists[s as usize]
    }
    pub fn count(&self, s: Source) -> usize {
        self.lists[s as usize].all.len()
    }
    /// Look for problems again, whatever the number of the revision says.
    pub fn stale(&mut self) {
        self.checked = None;
    }
    /// The file has been read again.
    pub fn reset(&mut self) {
        *self = Places { known: self.known.take(), of: self.of, ..Places::default() };
    }
    /// New problems come first.
    fn told(&mut self, v: Vec<Problem>, of_file: bool) {
        let known = self.known.get_or_insert_with(|| if of_file { v.iter().map(Problem::english).collect() } else { HashSet::new() });
        let mut v: Vec<Place> = v.into_iter().map(|p| Place { old: known.contains(&p.english()), text: p.to_string(), space: p.space, at: p.at, ids: p.ids }).collect();
        v.sort_by_key(|p| p.old);
        self.list(Source::Problems).set(v);
    }
    /// What is to be marked in the drawing.
    pub fn mark(&self) -> Option<&Place> {
        self.lists[self.of as usize].now()
    }
    pub fn leave(&mut self) {
        self.lists.iter_mut().for_each(|l| l.on = false);
    }
    /// Another copy of the drawing has other ids.
    pub fn renamed(&mut self, new: &BTreeMap<Id, Id>) {
        for p in self.lists.iter_mut().flat_map(|l| &mut l.all) {
            p.ids = p.ids.iter().filter_map(|i| new.get(i)).copied().collect();
        }
        self.stale();
    }
    /// What an AI has just done, a place for each group of objects that lie together.
    pub fn changed(&mut self, d: &Document, ids: &[Id], gone: BBox) {
        /// Older ones are forgotten.
        const MOST: usize = 500;
        let k = d.settings().scale;
        let mut new = vec![];
        let mut by: BTreeMap<Space, Vec<(BBox, Id)>> = BTreeMap::new();
        for (s, i, e) in ids.iter().filter_map(|i| d.lookup(*i).map(|(s, e)| (s, *i, e))) {
            let b = d.bbox_of(&e.kind);
            if !b.is_empty() && !b.is_endless() {
                by.entry(s).or_default().push((b, i));
            }
        }
        for (space, v) in by {
            for (at, ids) in together(v, if space == MODEL { 5.0 * k } else { 5.0 }) {
                new.push(Place { text: kinds(d, &ids), space, at, ids, old: false });
            }
        }
        if new.is_empty() && !gone.is_empty() {
            new.push(Place { text: t!("Erased").into(), space: d.space(), at: gone, ids: vec![], old: false });
        }
        let l = self.list(Source::Changes);
        let all: Vec<Place> = l.all.iter().cloned().chain(new).collect();
        let from = all.len().saturating_sub(MOST);
        l.set(all[from..].to_vec());
    }
}

/// `Line 4, Text 1`
fn kinds(d: &Document, ids: &[Id]) -> String {
    let mut n: BTreeMap<usize, usize> = BTreeMap::new();
    ids.iter().filter_map(|i| d.lookup(*i)).for_each(|(_, e)| *n.entry(kind_of(&e.kind)).or_default() += 1);
    n.iter().map(|(k, n)| format!("{} {n}", tr(KINDS[*k].1))).collect::<Vec<_>>().join(", ")
}

/// Groups of boxes with gaps of less than `reach` between them.
fn together(v: Vec<(BBox, Id)>, reach: f64) -> Vec<(BBox, Vec<Id>)> {
    let near = Near::new(v.iter().enumerate().map(|(n, (b, _))| (b.grow(reach / 2.0), n)).collect());
    let mut free = vec![true; v.len()];
    let mut out = vec![];
    for first in 0..v.len() {
        if !std::mem::take(&mut free[first]) {
            continue;
        }
        let (mut all, mut next) = ((BBox::EMPTY, vec![]), vec![first]);
        while let Some(n) = next.pop() {
            all.0 = all.0.union(&v[n].0);
            all.1.push(v[n].1);
            next.extend(near.at(&v[n].0.grow(reach / 2.0)).copied().filter(|m| std::mem::take(&mut free[*m])));
        }
        all.1.sort_unstable();
        out.push(all);
    }
    out
}

/// Revision of a drawing, and the language.
type State = (u64, &'static str);

/// Looks for problems next to the window, which must not wait for it.
#[derive(Default)]
pub struct Checker {
    running: Option<(u64, State, Instant, Receiver<Vec<Problem>>)>,
    took: Duration,
}

impl App {
    /// After every change, unless that takes long and nobody is looking at the list.
    pub fn look_for_problems(&mut self, ctx: &egui::Context) {
        if let Some((key, state, since, r)) = &self.checker.running {
            let v = match r.try_recv() {
                Ok(v) => Some(v),
                Err(TryRecvError::Empty) => return,
                // It has failed, and would again.
                Err(TryRecvError::Disconnected) => None,
            };
            self.checker.took = since.elapsed();
            if let Some(t) = self.tabs.iter_mut().find(|t| t.key() == *key) {
                t.places.failed = v.is_none();
                t.places.told(v.unwrap_or_default(), t.path.is_some() && t.live.is_none());
                t.places.checked = Some(*state);
            }
            self.checker.running = None;
        }
        let slow = self.checker.took > Duration::from_secs(1) && !self.ui.places;
        let t = &self.tabs[self.now];
        let state = (t.s.doc.revision(), lang());
        if t.places.checked == Some(state) || t.s.command().is_some() || (slow && t.places.checked.is_some()) {
            return;
        }
        let (to, r) = channel();
        let (d, ctx) = (t.s.doc.snapshot(), ctx.clone());
        self.checker.running = Some((t.key(), state, Instant::now(), r));
        std::thread::spawn(move || {
            let _ = to.send(check(&d).into_iter().flat_map(|p| p.each(&d)).collect());
            ctx.request_repaint();
        });
    }

    /// Go to the next place or the one before.
    pub fn step(&mut self, forward: bool) {
        let t = self.tab();
        if t.places.count(t.places.of) == 0 {
            match ALL.into_iter().find(|s| t.places.count(*s) > 0) {
                Some(s) => t.places.of = s,
                None => return t.s.info(m!("There are no places to go to")),
            }
        }
        let i = t.places.list(t.places.of).step(forward);
        self.go(i);
    }

    pub fn go(&mut self, i: usize) {
        let only = self.ui.finder.as_ref().is_some_and(|f| f.selected);
        let t = self.tab();
        t.places.scroll = true;
        let l = t.places.list(t.places.of);
        (l.at, l.on) = (i, true);
        let Some(p) = l.now().cloned() else { return };
        let d = &mut t.s.doc;
        if p.space != MODEL && d.tables().layout(p.space).is_none() {
            return;
        }
        if t.s.command().is_none() && !only {
            t.s.doc.switch(p.space);
            let d = &t.s.doc;
            t.s.selection = p.ids.iter().copied().filter(|i| d.get(*i).is_some_and(|e| d.is_visible(*i, e))).collect();
        }
        if t.s.doc.space() == p.space {
            t.canvas.look_at(&t.s.doc, p.at);
        }
    }
}

/// Name and number of each list that has something in it. Returns the one clicked.
/// As icons in the bar below, with words above the list.
pub fn counts(app: &mut App, ui: &mut Ui, small: bool) -> Option<Source> {
    let t = app.theme.clone();
    let open = app.ui.places;
    let p = &app.tab().places;
    let mut hit = None;
    for s in ALL {
        let n = p.count(s);
        // While nothing is known, nothing is promised.
        let new = p.lists[s as usize].all.iter().take_while(|p| !p.old).count();
        let number = match s {
            Source::Problems if p.checked.is_none() => "…".to_string(),
            Source::Problems if p.failed => "?".to_string(),
            _ if new > 0 && new < n => format!("{n} (+{new})"),
            _ => n.to_string(),
        };
        let name = match s {
            Source::Problems => t!("Problems"),
            Source::Found => t!("Found"),
            Source::Changes => t!("Changes by AI"),
        };
        let on = open && p.of == s;
        if n == 0 && s != Source::Problems {
            continue;
        }
        // Not yet known is neither good nor bad.
        let waits = s == Source::Problems && p.checked.is_none();
        let color = if waits { Some(t.dim.0) } else { (s == Source::Problems && new > 0).then_some(t.error.0) };
        let r = if small {
            let icon = match s {
                Source::Problems if n == 0 && !p.failed => "CHECKED",
                Source::Problems => "PROBLEMS",
                Source::Found => "FIND",
                Source::Changes => "CHANGES",
            };
            chip(ui, &t, icon, &number, on, color)
        } else {
            let text = RichText::new(format!("{name} {number}"));
            ui.selectable_label(on, match color {
                Some(c) if !on => text.color(c),
                _ => text,
            })
        };
        if r.on_hover_text(format!("{name} {number}\n{}", t!("Places to look at. Next: ]  Previous: ["))).clicked() {
            hit = Some(s);
        }
    }
    hit
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let (mut step, mut go, mut open) = (None, None, true);
    ui.horizontal(|ui| {
        if let Some(s) = counts(app, ui, false) {
            app.tab().places.of = s;
        }
        let p = &mut app.tab().places;
        let of = p.of;
        let l = p.list(of);
        ui.add_enabled_ui(!l.all.is_empty(), |ui| {
            for (s, name, forward) in [("<", t!("Previous ([)"), false), (">", t!("Next (])"), true)] {
                if ui.button(s).on_hover_text(name).clicked() {
                    step = Some(forward);
                }
            }
        });
        if l.on {
            ui.weak(format!("{}/{}", l.at + 1, l.all.len()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| open = !ui.add(Button::new("×").frame(false)).on_hover_text(t!("Close")).clicked());
    });
    ui.add_space(2.0);
    let p = &mut app.tab().places;
    let scroll = std::mem::take(&mut p.scroll);
    let empty = match p.of {
        Source::Problems if p.checked.is_none() => t!("Checking…"),
        Source::Problems if p.failed => t!("The check broke off"),
        Source::Problems => t!("No problems found"),
        _ => t!("There are no places to go to"),
    };
    let of = p.of;
    let l = p.list(of);
    if l.all.is_empty() {
        ui.weak(empty);
    }
    let h = 20.0;
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut area = ScrollArea::vertical().id_salt("places").auto_shrink([false, false]);
    if scroll {
        area = area.vertical_scroll_offset((l.at as f32 * h - ui.available_height() / 2.0).max(0.0));
    }
    area.show_rows(ui, h, l.all.len(), |ui, r| {
        for i in r {
            let text = RichText::new(&l.all[i].text);
            let on = l.on && i == l.at;
            let text = if l.all[i].old && !on { text.weak() } else { text };
            let b = Button::selectable(on, text).truncate().min_size(egui::vec2(ui.available_width(), h));
            if ui.add(b).clicked() {
                go = Some(i);
            }
        }
    });
    if let Some(f) = step {
        app.step(f);
    }
    if let Some(i) = go {
        app.go(i);
    }
    if step.is_some() || go.is_some() {
        app.ui.focus = true;
    }
    app.ui.places = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(names: &[&str]) -> Vec<Place> {
        names.iter().map(|n| Place { text: n.to_string(), space: MODEL, at: BBox::EMPTY, ids: vec![], old: false }).collect()
    }

    #[test]
    fn mending_goes_on_to_the_next() {
        let mut l = List::default();
        l.set(some(&["a", "b", "c", "d"]));
        let seen = std::cell::RefCell::new(String::new());
        let go = |l: &mut List, forward| {
            (l.at, l.on) = (l.step(forward), true);
            *seen.borrow_mut() += &l.now().unwrap().text;
        };
        go(&mut l, true);
        go(&mut l, true);
        // `b` is mended.
        l.set(some(&["a", "c", "d"]));
        assert!(l.now().is_none());
        go(&mut l, true);
        // Something new in front of `c`, which stays the one looked at.
        l.set(some(&["a", "x", "c", "d"]));
        go(&mut l, true);
        go(&mut l, true);
        go(&mut l, false);
        assert_eq!(*seen.borrow(), "abcdad");
        // Even when the last one is gone.
        l.set(some(&["a"]));
        go(&mut l, true);
        l.set(vec![]);
        assert_eq!((l.step(true), l.step(false), l.now()), (0, 0, None));
    }

    #[test]
    fn what_a_file_brings_along_is_not_new() {
        let of = |s: &str| {
            let mut x = shaku_engine::Session::default();
            x.script(s).unwrap();
            check(&x.doc)
        };
        let twice = "LINE 0,0 9,0\nLINE 0,0 9,0\nLINE 0,5 9,5";
        let mut p = Places::default();
        p.told(of(twice), true);
        assert!(p.count(Source::Problems) == 1 && p.list(Source::Problems).all[0].old);
        p.told(of(&format!("{twice}\nLINE 9.1,5 9.1,9")), true);
        assert_eq!(p.list(Source::Problems).all.iter().map(|p| (p.old, p.ids.clone())).collect::<Vec<_>>(), [(false, vec![3, 4]), (true, vec![2])]);
        // Drawn here, everything is new.
        let mut p = Places::default();
        p.told(of(twice), false);
        assert!(!p.list(Source::Problems).all[0].old);
    }

    #[test]
    fn neighbours_are_one_place() {
        let b = |x: f64| BBox::new(vec2(x, 0.0), vec2(x + 10.0, 10.0));
        // Gaps of 4, 30 and 4.
        let v = together(vec![(b(0.0), 1), (b(68.0), 4), (b(14.0), 2), (b(54.0), 3)], 5.0);
        assert_eq!(v.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [vec![1, 2], vec![3, 4]]);
        assert_eq!((v[0].0.max.x, v[1].0.min.x), (24.0, 54.0));
    }
}
