//! Shows what AI programs draw through the MCP server, while they are drawing, in a tab of its own.
use crate::app::{App, Tab};
use eframe::egui;
use shaku_core::{BBox, Curve, Document, Entity, Id, Kind, MODEL, Vec2};
use shaku_engine::{Line, Session, m};
use shaku_host::live::{Change, News, Watcher, folder, select};
use std::collections::{BTreeMap, BTreeSet};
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
    /// Ids of the server for the objects of the tab.
    ids: BTreeMap<Id, Id>,
    path: Option<PathBuf>,
    who: String,
    saved: bool,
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
}

/// Ids here that stand for these ids of the server.
fn here(doc: &Document, ids: &[Id], wanted: impl Fn(Id) -> bool) -> Vec<Id> {
    doc.all_ids().into_iter().zip(ids).filter(|(_, s)| wanted(**s)).map(|(i, _)| i).collect()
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
                let ids: Vec<Id> = f.told.iter().filter_map(|i| f.ids.get(i)).copied().collect();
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
        let before = old.map(|f| f.ids).unwrap_or_default();
        let there = |ids: &BTreeSet<Id>| ids.iter().filter_map(|i| before.get(i)).copied().collect::<BTreeSet<Id>>();
        let (picked, hidden) = (there(&self.s.selection), there(&self.s.doc.tables().hidden));
        // Lines of objects that are gone now.
        let kept: BTreeSet<Id> = news.ids.iter().copied().collect();
        let d = &self.s.doc;
        let gone: Vec<_> = before.iter().filter(|(_, there)| !kept.contains(there)).filter_map(|(i, _)| d.get(*i).filter(|e| d.is_visible(*i, e))).collect();
        let left = gone.iter().fold(BBox::EMPTY, |a, e| a.union(&d.bbox_of(&e.kind)));
        let gone: Vec<Curve> = gone.iter().flat_map(|e| e.kind.curves()).take(2000).collect();
        let (env, at) = (self.s.env.clone(), self.s.doc.space());
        let log = std::mem::take(&mut self.s.log);
        self.s = Session::new(doc);
        let came = self.s.doc.snapshot();
        // Somebody looking at another sheet stays there until the AI changes its own.
        if was == Some(came.space()) && (at == MODEL || came.tables().layout(at).is_some()) {
            self.s.doc.switch(at);
        }
        // What was hidden here stays so.
        if !hidden.is_empty() {
            self.s.doc.tables_mut().hidden = here(&self.s.doc, &news.ids, |i| hidden.contains(&i)).into_iter().collect();
        }
        self.s.env = env.moved_to(&self.s.env);
        self.s.env.cursor = news.cursor;
        self.s.log = log;
        self.s.log.extend(news.said.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Line::Echo(l.into())));
        let d = &self.s.doc;
        let changed: BTreeSet<Id> = news.changed.iter().copied().collect();
        self.s.selection = here(d, &news.ids, |i| picked.contains(&i)).into_iter().filter(|i| d.get(*i).is_some()).collect();
        let glow = here(d, &news.ids, |i| changed.contains(&i));
        // A wall cut for a door comes back in pieces, which are not new to anybody.
        let glow: BTreeSet<Id> = glow.into_iter().filter(|i| gone.is_empty() || !d.get(*i).is_some_and(|e| remains(&gone, e))).collect();
        let ids: BTreeMap<Id, Id> = d.all_ids().into_iter().zip(news.ids).collect();
        let new: BTreeMap<Id, Id> = ids.iter().map(|(here, there)| (*there, *here)).collect();
        self.places.renamed(&before.iter().filter_map(|(old, there)| Some((*old, *new.get(there)?))).collect());
        self.against.iter_mut().for_each(crate::compare::Against::stale);
        // Saving and looking tell of the same changes again.
        if !news.said.is_empty() {
            self.places.changed(d, &glow.iter().copied().collect::<Vec<_>>(), left);
        }
        self.canvas = self.canvas.follow(glow);
        let who = if news.who.is_empty() { "AI".to_string() } else { news.who };
        self.canvas.who = who.clone();
        self.live = Some(Follow { who, dir, revision: d.revision(), came, ids, path: news.path, saved: news.saved, told: self.s.selection.clone() });
        self.clean();
    }

    /// The server is gone: from now on this is a drawing like any other.
    fn keep(&mut self) {
        let Some(f) = self.live.take() else { return };
        self.s.env.cursor = None;
        if !f.untouched(&self.s.doc) {
            return;
        }
        match f.path {
            Some(p) if f.saved => self.belongs_to(p),
            // It exists nowhere else.
            _ if self.s.doc.total() > 0 => self.unsaved(),
            _ => {}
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
    use crate::places::Source;
    use shaku_core::{Polyline, Props, vec2};

    /// Three calls of an AI: draw, move and add far away, erase a text.
    #[test]
    fn what_an_ai_does_can_be_gone_through() {
        let mut ai = Session::default();
        let mut t = Tab::new(Document::new(), 1);
        let mut call = |script: &str, changed: &[Id]| {
            ai.script(script).unwrap();
            let news = News { ids: ai.doc.all_ids(), changed: changed.into(), said: script.into(), ..News::default() };
            // The window gets a file, in which the objects have other ids.
            let bytes = shaku_io::save_bytes(&ai.doc, shaku_io::Format::Shaku).unwrap();
            t.follow(PathBuf::new(), shaku_io::load_bytes(&bytes, None).unwrap().0, news);
            let l = t.places.list(Source::Changes).all.clone();
            l.into_iter().map(|p| (p.at, p.ids.iter().filter_map(|i| Some(t.s.doc.get(*i)?.kind.type_name())).collect::<Vec<_>>())).collect::<Vec<_>>()
        };
        assert_eq!(call("CIRCLE 0,0 10\nTEXT 12,0 5 0 \"A\"", &[1, 2])[0].1, ["circle", "text"]);
        let v = call("ERASE #1 _\nLINE 500,0 510,0\nLINE 900,0 910,0", &[3, 4]);
        assert_eq!(v.iter().map(|p| p.1.clone()).collect::<Vec<_>>(), [vec!["text"], vec!["line"], vec!["line"]]);
        let v = call("ERASE #2 _", &[]);
        assert!(v.len() == 4 && v[3].1.is_empty() && v[3].0.min.x >= 11.0 && v[3].0.max.x < 20.0, "{v:?}");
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
