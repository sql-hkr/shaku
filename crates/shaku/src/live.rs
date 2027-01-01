//! Shows what AI programs draw through the MCP server, while they are drawing, in a tab of its own.
use crate::app::{App, Tab};
use crate::places::Source;
use eframe::egui;
use shaku_core::{Curve, Document, Entity, Id, Kind, MODEL, Vec2};
use shaku_engine::{Line, Session, m};
use shaku_host::files::stamp;
use shaku_host::live::{Ask, Change, News, Watcher, ask, folder, select};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

pub struct Live {
    changes: Receiver<Change>,
    /// Drawings whose tab was closed by hand.
    closed: Vec<PathBuf>,
}

/// What a tab knows about the server it belongs to.
pub struct Follow {
    dir: PathBuf,
    /// The document as it came; another one means that somebody has edited it here.
    revision: u64,
    /// The same, to tell edits from objects that are only hidden for a better look.
    came: Document,
    pub path: Option<PathBuf>,
    who: String,
    pub saved: bool,
    /// Step of the server at which this drawing was opened.
    opened: u64,
    /// What was taken back or brought back here.
    asked: Vec<Ask>,
    /// Selection the server knows of.
    told: BTreeSet<Id>,
}

impl Follow {
    /// Whether nobody has edited it here.
    pub fn untouched(&self, doc: &Document) -> bool {
        self.revision == doc.revision() || self.came.same_objects(doc)
    }
    pub fn title(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| format!(" {}", n.to_string_lossy())).unwrap_or_default();
        format!("{}{name}", self.who)
    }
    /// The server does it, as only one may write the drawing.
    pub fn ask(&mut self, a: Ask) {
        ask(&self.dir, &a);
        self.asked.push(a);
    }
    pub fn can_undo(&self) -> bool {
        !self.asked.is_empty()
    }
    pub fn undo(&mut self) {
        if let Some(a) = self.asked.pop() {
            ask(&self.dir, &Ask { from: a.to, to: a.from, ..a });
        }
    }
}

impl Live {
    /// Looks for servers in the background, so that the window can rest until there is something to show.
    pub fn start(ctx: &egui::Context) -> Option<Live> {
        // Without it everything else works.
        let mut watcher = Watcher::start(&folder()?).ok()?;
        let (to, changes) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            loop {
                for c in watcher.poll() {
                    if to.send(c).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_millis(if watcher.busy() { 150 } else { 1000 }));
            }
        });
        Some(Live { changes, closed: vec![] })
    }
    pub fn close(&mut self, f: &Follow) {
        self.closed.push(f.dir.clone());
    }
}

impl App {
    pub fn follow(&mut self) {
        let Some(live) = &self.live else { return };
        for t in &mut self.tabs {
            let Some(f) = &mut t.live else { continue };
            if t.s.selection != f.told {
                f.told = t.s.selection.clone();
                let ids: Vec<Id> = f.told.iter().copied().collect();
                select(&f.dir, &ids);
            }
        }
        for c in live.changes.try_iter().collect::<Vec<_>>() {
            match c {
                Change::Drawing(dir, doc, news) => self.drawn(dir, *doc, news),
                Change::Ended(dir) => {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.live.as_ref().is_some_and(|f| f.dir == dir)) {
                        t.keep();
                    }
                }
            }
        }
    }

    fn drawn(&mut self, dir: PathBuf, doc: Document, news: News) {
        if self.live.as_ref().is_some_and(|l| l.closed.contains(&dir)) {
            return;
        }
        let mut at = self.tabs.iter().position(|t| t.live.as_ref().is_some_and(|f| f.dir == dir));
        if let Some(t) = at.map(|i| &mut self.tabs[i])
            && t.live.as_ref().is_some_and(|f| !f.untouched(&t.s.doc))
        {
            t.live = None;
            t.s.env.cursor = None;
            t.s.info(m!("You have edited this drawing, so it does not follow the AI any longer"));
            at = None;
        }
        let i = match at {
            Some(i) => i,
            None => {
                // Not away from something somebody is working on.
                let (now, busy) = (self.now, self.tab().dirty() || self.tab().s.command().is_some());
                self.add_over_blank(Document::new());
                let i = self.tabs.len() - 1;
                if busy {
                    self.show_tab(now);
                }
                i
            }
        };
        self.tabs[i].follow(dir, doc, news);
    }
}

impl Tab {
    fn follow(&mut self, dir: PathBuf, doc: Document, news: News) {
        let old = self.live.take();
        let was = old.as_ref().map(|f| f.came.space());
        if news.saved || old.as_ref().is_none_or(|f| f.path != news.path) {
            self.stamp = news.path.as_deref().and_then(stamp);
        }
        let asked = old.filter(|f| f.opened == news.opened).map(|f| f.asked);
        // Lines of objects that are gone now.
        let gone = news.was.iter().filter(|w| doc.lookup(w.id).is_none()).filter_map(|w| w.before.as_ref().filter(|e| doc.is_visible(w.id, e)));
        let gone: Vec<Curve> = gone.flat_map(|e| e.kind.curves()).take(2000).collect();
        let (env, at) = (self.s.env.clone(), self.s.doc.space());
        let (picked, hidden) = (std::mem::take(&mut self.s.selection), self.s.doc.tables().hidden.clone());
        let log = std::mem::take(&mut self.s.log);
        self.s = Session::new(doc);
        let came = self.s.doc.snapshot();
        // Somebody looking at another sheet stays there until the AI changes its own.
        if was == Some(came.space()) && (at == MODEL || came.tables().layout(at).is_some()) {
            self.s.doc.switch(at);
        }
        self.s.env = env.moved_to(&self.s.env);
        self.s.env.cursor = news.cursor;
        self.s.log = log;
        self.s.log.extend(news.said.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Line::Echo(l.into())));
        if asked.is_some() {
            // What was hidden here stays so.
            if !hidden.is_empty() {
                let hidden = hidden.into_iter().filter(|i| came.lookup(*i).is_some()).collect();
                self.s.doc.tables_mut().hidden = hidden;
            }
            self.s.selection = picked.into_iter().filter(|i| self.s.doc.get(*i).is_some()).collect();
        } else {
            self.places.list(Source::Changes).set(vec![]);
        }
        let d = &self.s.doc;
        // A wall cut for a door comes back in pieces, which are not new to anybody.
        let changed = news.was.iter().map(|w| w.id).filter(|i| d.lookup(*i).is_some());
        let (pieces, glow): (BTreeSet<Id>, BTreeSet<Id>) = changed.partition(|i| !gone.is_empty() && d.get(*i).is_some_and(|e| remains(&gone, e)));
        self.places.stale();
        self.shown = None;
        self.against.iter_mut().for_each(crate::compare::Against::stale);
        // Without a command it is somebody here who has taken something back.
        if !news.said.is_empty() {
            self.places.changed(d, &news, &pieces);
        }
        self.canvas = self.canvas.follow(glow);
        let who = if news.who.is_empty() { "AI".to_string() } else { news.who };
        self.canvas.who = who.clone();
        if news.saved && self.path == news.path && let Some(p) = news.path.clone() {
            self.belongs_to(p);
        }
        let d = &self.s.doc;
        self.loss = news.loss.map(|l| *l);
        self.live = Some(Follow { who, dir, revision: d.revision(), came, path: news.path, saved: news.saved, opened: news.opened, asked: asked.unwrap_or_default(), told: self.s.selection.clone() });
        self.clean();
    }

    /// The server is gone: from now on this is a drawing like any other.
    fn keep(&mut self) {
        let Some(f) = self.live.take() else { return };
        self.s.env.cursor = None;
        if !f.untouched(&self.s.doc) {
            return;
        }
        if let Some(p) = self.path.take().or(f.path) {
            self.belongs_to(p);
        }
        // It exists nowhere else.
        if !f.saved && self.s.doc.total() > 0 {
            self.unsaved();
        }
        self.s.info(m!("The AI has finished"));
    }
}

/// Is this but a piece of lines that were there?
fn remains(old: &[Curve], e: &Entity) -> bool {
    let c = e.kind.curves();
    let on = |p: Vec2| old.iter().any(|o| o.bbox().grow(1e-6).contains(p) && o.project(p).1.near(p, 1e-6));
    !c.is_empty() && !matches!(e.kind, Kind::Hatch(_)) && c.iter().all(|c| [0.0, 0.3, 0.7, 1.0].iter().all(|t| on(c.point(*t))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::State;
    use shaku_core::{Polyline, Props, vec2};

    /// An AI without a server, and the tab that shows it.
    struct Ai {
        s: Session,
        t: Tab,
        step: u64,
    }
    impl Ai {
        fn new() -> Ai {
            Ai { s: Session::default(), t: Tab::new(Document::new(), 1), step: 0 }
        }
        /// What the list says then: the text, the types of the objects, and how it stands.
        fn call(&mut self, script: &str) -> Vec<(String, Vec<&'static str>, State)> {
            let before = self.s.doc.snapshot();
            if script == "UNDO" { self.s.undo() } else { _ = self.s.script_kept("MCP", script) }
            self.show(before, script)
        }
        fn show(&mut self, before: Document, said: &str) -> Vec<(String, Vec<&'static str>, State)> {
            let d = &self.s.doc;
            self.step += 1;
            let news = News { ids: d.all_ids(), was: shaku_host::live::was(&before, d), from: self.step - 1, step: self.step, said: said.into(), ..News::default() };
            let mut doc = shaku_io::load_bytes(&shaku_io::save_bytes(d, shaku_io::Format::Shaku).unwrap(), None).unwrap().0;
            assert!(doc.renumber(&news.ids));
            self.t.follow(PathBuf::new(), doc, news);
            self.list()
        }
        fn list(&mut self) -> Vec<(String, Vec<&'static str>, State)> {
            let (p, d) = (&mut self.t.places, &self.t.s.doc);
            let of = |p: &crate::places::Place| p.ids.iter().filter_map(|i| Some(d.get(*i)?.kind.type_name())).collect();
            p.list(Source::Changes).all.iter().map(|p| (p.text.clone(), of(p), p.did.as_ref().unwrap().state(d))).collect()
        }
    }

    #[test]
    fn what_an_ai_does_can_be_gone_through() {
        let mut ai = Ai::new();
        assert_eq!(ai.call("CIRCLE 0,0 10\nTEXT 12,0 5 0 \"A\""), [("Added: Circle, Text (\"A\")".into(), vec!["circle", "text"], State::Stands)]);
        // What is erased is in the list as well, and the first place has been changed again.
        let v = ai.call("ERASE #1 _\nLINE 500,0 510,0\nLINE 900,0 910,0");
        assert_eq!(v.iter().map(|p| &*p.0).collect::<Vec<_>>(), ["Added: Circle, Text (\"A\")", "Removed: Circle", "Added: Line", "Added: Line"]);
        assert_eq!(v.iter().map(|p| p.2).collect::<Vec<_>>(), [State::Changed, State::Stands, State::Stands, State::Stands]);
        // What the AI has undone itself is no news.
        let v = ai.call("UNDO");
        assert_eq!(v, [("Added: Circle, Text (\"A\")".into(), vec!["circle", "text"], State::Stands)]);
        let v = ai.call("MOVE #2 _ 0,0 300,0");
        assert_eq!((v.len(), &*v[1].0), (2, "Moved: Text (300,0)"));
        // Somebody takes the text back: the list stays and says so.
        let before = ai.s.doc.snapshot();
        ai.s.undo();
        let v = ai.show(before, "");
        assert_eq!(v.iter().map(|p| p.2).collect::<Vec<_>>(), [State::Stands, State::TakenBack]);
    }

    /// The server has gone; the list still works on the drawing itself.
    #[test]
    fn changes_are_taken_back_without_the_ai() {
        let mut ai = Ai::new();
        ai.call("LINE 0,0 10,0");
        ai.call("LINE 500,0 510,0");
        ai.t.keep();
        let did = ai.t.places.list(Source::Changes).all[0].did.clone().unwrap();
        ai.t.s.edit("TAKEBACK", |d| did.swap(d, true));
        assert_eq!(ai.list().iter().map(|p| p.2).collect::<Vec<_>>(), [State::TakenBack, State::Stands]);
        ai.t.s.undo();
        assert_eq!(ai.list()[0].2, State::Stands);
    }

    #[test]
    fn what_was_there_does_not_glow() {
        let line = |a, b| Entity { props: Props::default(), kind: Kind::Line { a, b } };
        let wall = Polyline::new([vec2(0., 0.), vec2(100., 0.), vec2(100., 50.)], false);
        let old = Kind::Polyline(wall).curves();
        assert!(remains(&old, &line(vec2(0., 0.), vec2(40., 0.))));
        assert!(remains(&old, &Entity { props: Props::default(), kind: Kind::Polyline(Polyline::new([vec2(60., 0.), vec2(100., 0.), vec2(100., 50.)], false)) }));
        // The end of the opening, and a longer line.
        assert!(!remains(&old, &line(vec2(40., 0.), vec2(40., 5.))) && !remains(&old, &line(vec2(0., 0.), vec2(120., 0.))));
    }
}
