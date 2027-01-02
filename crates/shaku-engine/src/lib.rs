//! The command engine: everything Shaku does, driven by typed text and points.
//! The window, scripts and the MCP server all sit on top of [`Session`].
mod adjust;
mod again;
pub mod check;
pub mod cmd;
pub mod cursor;
pub mod fields;
pub mod filter;
pub mod find;
pub mod i18n;
pub mod input;
pub mod io;
pub mod refs;
mod script;
pub mod search;
pub mod vars;

pub use adjust::{Answer, Value};
pub use cursor::Cursor;
pub use cmd::{COMMANDS, Command, Group, find};
pub use i18n::{Msg, tr};
pub use io::{Ask, Input, Rubber, Want};

pub use script::{Failed, Ran};

use io::{Io, Stop};
use shaku_core::snap::{self, Snap, SnapKind, SnapModes};
use shaku_core::*;
use std::collections::{BTreeSet, HashMap};

/// Remembered between commands.
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    pub osnap: bool,
    pub snaps: SnapModes,
    pub ortho: bool,
    pub polar: bool,
    pub grid: bool,
    pub grid_snap: bool,
    /// Grid spacing in paper millimetres.
    pub grid_step: f64,
    /// Guides through points the cursor rested on.
    pub tracking: bool,
    pub fillet: f64,
    pub chamfer: (f64, f64),
    pub offset: f64,
    pub hatch: (String, f64, f64),
    pub symbol: String,
    pub symbol_scale: f64,
    pub pipe: String,
    pub double_pipe: bool,
    pub block: String,
    pub sides: u32,
    pub wall: f64,
    /// The last dimension, and whether it was drawn clockwise, so that its `a` is the second foot.
    pub last_dim: Option<(Id, bool)>,
    /// Layers hidden by LAYISO.
    pub isolated: Vec<LayerId>,
    pub clip: Option<std::sync::Arc<cmd::Clip>>,
    /// Inside and outside of DONUT.
    pub donut: (f64, f64),
    /// Length of the arcs of REVCLOUD on paper; 0 for the usual one.
    pub cloud: f64,
    /// Where ordinate dimensions count from.
    pub datum: Vec2,
    /// What ERASE took away last.
    pub erased: Option<std::sync::Arc<Vec<Entity>>>,
    /// Layers as they were before the last command that changed them.
    pub layers_before: Option<std::sync::Arc<std::collections::BTreeMap<LayerId, Layer>>>,
    /// The one without a mouse, once it has been put somewhere.
    pub cursor: Option<Cursor>,
    /// What `AGAIN` does.
    pub again: Option<std::sync::Arc<again::Again>>,
}

impl Default for Env {
    fn default() -> Self {
        Env {
            osnap: true,
            snaps: SnapModes::default(),
            ortho: false,
            polar: true,
            grid: true,
            grid_snap: false,
            grid_step: 5.0,
            tracking: true,
            fillet: 0.0,
            chamfer: (0.0, 0.0),
            offset: 10.0,
            hatch: ("ANSI31".into(), 1.0, 0.0),
            symbol: "SEQ_A".into(),
            symbol_scale: 1.0,
            pipe: "50A".into(),
            double_pipe: false,
            block: String::new(),
            sides: 6,
            wall: 150.0,
            last_dim: None,
            isolated: vec![],
            clip: None,
            donut: (0.5, 1.0),
            cloud: 0.0,
            datum: Vec2::ZERO,
            erased: None,
            layers_before: None,
            cursor: None,
            again: None,
        }
    }
}

impl Env {
    /// The same settings for another drawing, which keeps what `own` knows about it.
    pub fn moved_to(&self, own: &Env) -> Env {
        Env {
            last_dim: own.last_dim,
            isolated: own.isolated.clone(),
            cursor: own.cursor,
            datum: own.datum,
            erased: own.erased.clone(),
            layers_before: own.layers_before.clone(),
            again: own.again.clone(),
            ..self.clone()
        }
    }
}

/// Things only the program around the engine can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    ZoomExtents,
    ZoomPrevious,
    ZoomWindow(BBox),
    ZoomFactor(f64),
    Pan(Vec2),
    New,
    Open(Option<String>),
    Save(Option<String>),
    SaveAs,
    Export(Option<String>),
    /// Of a chosen part, or as last time.
    Print(Option<BBox>),
    Close,
    Quit,
    Lang(String),
    Theme { dark: bool },
    Settings,
    /// Show what was in the file before it was saved over.
    History,
    /// Show or hide the profiler.
    Profile,
    /// Nothing but the drawing, or everything around it.
    Clean(bool),
    /// Show or hide the panel with properties and layers.
    Properties,
    /// Objects as a drawing of their own.
    Write(String, std::sync::Arc<cmd::Clip>),
    /// Show what differs from this file.
    Compare(String),
    /// Take back the change by an AI that is looked at, or bring it back.
    TakeBack,
    /// Another drawing as a block, a picture; place and scale.
    Attach(String, Vec2, f64),
    Image(String, Vec2, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Echo(String),
    Info(String),
    Error(String),
}

struct Active {
    cmd: &'static Command,
    inputs: Vec<Input>,
    ask: Ask,
    env: Env,
    /// Messages already shown.
    said: usize,
    keep: bool,
    last: Option<Vec2>,
    asked: Vec<Ask>,
    /// Where the first objects selected were.
    over: BBox,
    inside: Option<again::Inside>,
}

/// Where a click would go.
#[derive(Clone, Debug, Default)]
pub struct Aim {
    pub p: Vec2,
    pub snap: Option<Snap>,
    /// Guides it lies on: a remembered point and a direction.
    pub along: Vec<(Vec2, Vec2)>,
}

/// Remembered points at a time.
const GUIDES: usize = 4;

/// What would happen if the cursor were clicked.
#[derive(Default)]
pub struct Preview {
    /// Entities to leave out of the drawing.
    pub hidden: BTreeSet<Id>,
    pub shown: Vec<Entity>,
}

#[derive(Default)]
pub struct Session {
    pub doc: Document,
    pub env: Env,
    pub selection: BTreeSet<Id>,
    previous: BTreeSet<Id>,
    /// The selected objects answer the first question for objects, whenever it comes.
    given: bool,
    /// Selected by or for the last command, not for the next one.
    left: BTreeSet<Id>,
    /// What was selected before each step of this selection.
    steps: Vec<BTreeSet<Id>>,
    pub log: Vec<Line>,
    active: Option<Active>,
    done: Option<adjust::Done>,
    last_command: Option<&'static Command>,
    pub last_point: Option<Vec2>,
    pub requests: Vec<Request>,
    /// Pick radius in drawing units; the window sets it from the zoom.
    pub aperture: Option<f64>,
    /// Typing `END`, `MID`, … uses that snap for the next point only.
    pub snap_once: Option<SnapKind>,
    /// Direction for lengths typed without one.
    pub cursor: Option<Vec2>,
    /// First corner typed for a window selection, and whether it crosses.
    window: Option<(bool, Option<Vec2>)>,
    /// Asking for the middle between two points in place of a point; its base is the first of them.
    middle: Option<Ask>,
    /// Where objects lie on one another, and how many of them to pass over.
    turn: Option<(Vec2, usize)>,
    /// What labelled lines of scripts have drawn.
    pub names: refs::Names,
    /// Values named in scripts.
    pub vars: vars::Vars,
    /// Points the cursor rested on; guides go through them until the next answer.
    pub guides: Vec<Vec2>,
}

impl Session {
    pub fn new(doc: Document) -> Session {
        Session { doc, ..Session::default() }
    }

    pub fn info(&mut self, m: Msg) {
        self.log.push(Line::Info(m.to_string()));
    }
    pub fn error(&mut self, m: Msg) {
        self.log.push(Line::Error(m.to_string()));
    }

    pub fn ask(&self) -> Option<&Ask> {
        self.active.as_ref().map(|a| self.middle.as_ref().unwrap_or(&a.ask))
    }
    pub fn command(&self) -> Option<&'static Command> {
        self.active.as_ref().map(|a| a.cmd)
    }
    pub fn radius(&self) -> f64 {
        self.aperture.unwrap_or(self.doc.settings().scale)
    }

    /// Prompt with options, as shown in front of the command line.
    pub fn prompt(&self) -> String {
        let Some(a) = self.ask() else { return tr(m!("Type a command").key).into() };
        let mut s = a.msg.to_string();
        if !a.keys.is_empty() {
            let k: Vec<String> = a.keys.iter().map(|(k, l)| format!("{}({k})", tr(l))).collect();
            s += &format!(" [{}]", k.join(" / "));
        }
        if let Some(d) = &a.default {
            s += &format!(" <{d}>");
        }
        s
    }

    // ---- running ------------------------------------------------------------

    pub fn start(&mut self, cmd: &'static Command) {
        self.cancel();
        self.log.push(Line::Echo(cmd.name.into()));
        match cmd.name {
            "UNDO" => return self.undo(),
            "REDO" => return self.redo(),
            _ => {}
        }
        // What a command has left selected nobody has chosen. Only AGAIN is about the last change.
        if cmd.name != "AGAIN" && self.selection.is_subset(&self.left) {
            self.put_aside();
        }
        self.steps.clear();
        self.last_command = Some(cmd);
        // The first question is a formality until the command has been run.
        let ask = Ask {
            want: Want::Key,
            msg: m!("Type a command"),
            keys: vec![],
            quiet: &[],
            object: false,
            default: None,
            enter: false,
            aloud: false,
            undo: false,
            base: None,
            rubber: Rubber::None,
            filter: |_| true,
            locked: false,
            live: false,
        };
        self.active = Some(Active { cmd, inputs: vec![], ask, env: self.env.clone(), said: 0, keep: false, last: self.last_point, asked: vec![], over: BBox::EMPTY, inside: None });
        self.replay();
        // Objects selected beforehand answer the first question.
        if self.ask().is_some_and(|a| a.want == Want::Select) && !self.selection.is_empty() {
            self.finish_selection();
        }
    }

    /// From the menu of the selected objects: they are what the command is about, even if it asks for something else first,
    /// or for one object that is pointed at. The words are answered before that.
    pub fn start_on(&mut self, cmd: &'static Command, words: &str) {
        self.claim();
        self.start(cmd);
        for w in words.split_whitespace() {
            self.submit(w);
        }
        self.given = self.active.as_ref().is_some_and(|a| !a.inputs.iter().any(|i| matches!(i, Input::Ids(_))));
        self.give();
    }
    /// What is selected is meant for the next command, even if a command has left it so.
    pub fn claim(&mut self) {
        self.left.clear();
    }
    /// Nothing is selected then, but it is still there as P.
    fn put_aside(&mut self) {
        if !self.selection.is_empty() {
            self.previous = std::mem::take(&mut self.selection);
        }
    }
    fn give(&mut self) {
        let Some(a) = self.ask().filter(|_| self.given) else { return };
        match a.want {
            Want::Select if !self.selection.is_empty() => {
                self.given = false;
                self.finish_selection();
            }
            Want::Pick if self.selection.len() == 1 => {
                let ok = |i: &Id| self.doc.get(*i).filter(|e| (a.filter)(e) && (a.locked || self.doc.is_editable(*i, e)));
                let Some((id, p)) = self.selection.first().and_then(|i| Some((*i, middle(&self.doc, ok(i)?)))) else { return };
                self.given = false;
                self.selection.clear();
                self.answer(Input::Pick(id, p));
            }
            _ => {}
        }
    }

    pub fn undo(&mut self) {
        self.cancel();
        match self.doc.undo() {
            Some(l) => self.info(m!("Undid {}", l)),
            None => self.info(m!("Nothing to undo")),
        }
        self.tidy();
    }
    pub fn redo(&mut self) {
        self.cancel();
        match self.doc.redo() {
            Some(l) => self.info(m!("Redid {}", l)),
            None => self.info(m!("Nothing to redo")),
        }
        self.tidy();
    }

    /// Change the drawing outside of a command, as one undo step.
    pub fn edit<T>(&mut self, label: &str, f: impl FnOnce(&mut Document) -> T) -> T {
        self.cancel();
        self.doc.begin(label);
        let r = f(&mut self.doc);
        self.doc.commit();
        self.tidy();
        r
    }

    fn tidy(&mut self) {
        let d = &self.doc;
        self.selection.retain(|i| d.get(*i).is_some_and(|e| d.is_visible(*i, e)));
        self.previous.retain(|i| d.get(*i).is_some());
    }

    /// Escape.
    pub fn cancel(&mut self) {
        self.given = false;
        self.window = None;
        self.middle = None;
        self.snap_once = None;
        self.guides.clear();
        let Some(a) = self.active.take() else { return };
        // That was for this command.
        self.left = self.selection.clone();
        if a.keep {
            let changed = self.doc.commit();
            self.finished(a, changed);
        } else {
            self.doc.rollback();
            self.env = a.env;
        }
        self.tidy();
    }

    /// Remember a command for another try with other answers.
    fn finished(&mut self, a: Active, changed: bool) {
        let start = std::mem::replace(&mut self.last_point, a.last);
        // As if it had been typed out.
        let (cmd, inputs, asks, over) = match a.inside {
            Some(i) => (i.again.cmd, i.again.inputs, i.asks, i.again.over),
            None => (a.cmd, a.inputs, a.asked, a.over),
        };
        let done = changed.then(|| adjust::Done {
            cmd,
            inputs,
            asks,
            over,
            env: a.env,
            last: start,
            radius: self.radius(),
            revision: self.doc.revision(),
        });
        if let Some(a) = done.as_ref().and_then(|d| d.again()) {
            self.env.again = Some(a.into());
        }
        self.done = done.filter(|d| adjust::Done::wanted(d.cmd));
    }

    /// Run the active command from the start with all its inputs.
    fn replay(&mut self) {
        let radius = self.radius();
        let Some(a) = &mut self.active else { return };
        self.doc.rollback();
        self.env = a.env.clone();
        self.doc.begin(a.cmd.name);
        let layers = self.doc.tables().layers.clone();
        let mut io = Io::new(&mut self.doc, &mut self.env, &a.inputs, self.last_point, radius);
        let p = prof::span(a.cmd.name);
        let r = (a.cmd.run)(&mut io);
        drop(p);
        let (ask, asked, said, requests, select, chosen, keep, last) = (io.ask, io.asked, io.said, io.requests, io.select, io.chosen, io.keep, io.last);
        a.inside = io.inside;
        for m in said.iter().skip(a.said) {
            self.log.push(Line::Info(m.to_string()));
        }
        a.said = said.len();
        (a.keep, a.last, a.asked) = (keep, last, asked);
        match (r, ask) {
            (Err(Stop::Need), Some(ask)) => a.ask = ask,
            (Err(Stop::Fail(m)), _) => {
                self.cancel();
                self.error(m);
            }
            _ => {
                let changed = self.doc.commit();
                if changed && self.doc.tables().layers != layers {
                    self.env.layers_before = Some(std::sync::Arc::new(layers));
                }
                if let Some(a) = self.active.take() {
                    self.finished(a, changed);
                }
                self.requests.extend(requests);
                self.selection = select.unwrap_or_default().into_iter().collect();
                self.tidy();
                self.left = if chosen { BTreeSet::new() } else { self.selection.clone() };
            }
        }
    }

    fn answer(&mut self, i: Input) {
        self.snap_once = None;
        self.guides.clear();
        let i = match (self.middle.take(), i) {
            (Some(a), Input::Point(p)) => match a.base {
                None => return self.middle = Some(Ask { msg: m!("Second point of mid"), base: Some(p), ..a }),
                Some(q) => Input::Point(q.lerp(p, 0.5)),
            },
            (_, i) => i,
        };
        if let Some(a) = &mut self.active {
            a.inputs.push(i);
            let second = a.inputs.iter().any(|i| matches!(i, Input::Ids(_)));
            self.replay();
            // A second selection starts with nothing.
            if second && self.ask().is_some_and(|a| a.want == Want::Select) {
                self.selection.clear();
                self.steps.clear();
            }
            self.give();
        }
    }

    /// Take back the last step of a selection, or the last input of the running command.
    pub fn step_back(&mut self) {
        if self.middle.take().is_some() {
            return;
        }
        if let Some((crossing, first)) = self.window {
            self.window = first.map(|_| (crossing, None));
            return;
        }
        if self.ask().is_some_and(|a| a.want == Want::Select)
            && let Some(s) = self.steps.pop()
        {
            self.selection = s;
            return;
        }
        let Some(a) = &mut self.active else { return self.undo() };
        match a.inputs.pop() {
            None => return self.info(m!("Nothing to undo")),
            Some(Input::Ids(v)) => self.selection = v.into_iter().collect(),
            _ => {}
        }
        self.replay();
    }

    /// The drawing as it would be after clicking at `p` (already snapped).
    pub fn preview(&mut self, p: Vec2) -> Preview {
        let radius = self.radius();
        let Some(a) = &self.active else { return Preview::default() };
        if !a.ask.live {
            return Preview::default();
        }
        let input = match a.ask.want {
            _ if self.middle.is_some() => match self.middle.as_ref().and_then(|m| m.base) {
                Some(q) => Input::Point(q.lerp(p, 0.5)),
                None => return Preview::default(),
            },
            Want::Point | Want::Num | Want::Angle => self.pointed(&a.ask, p),
            Want::Pick => match self.pick_for(&a.ask, p) {
                Some(id) => Input::Pick(id, p),
                None => return Preview::default(),
            },
            _ => return Preview::default(),
        };
        let touched = self.doc.touched();
        let now: HashMap<Id, _> = touched.iter().filter_map(|i| Some((*i, self.doc.get(*i)?.clone()))).collect();
        let Some(pending) = self.doc.suspend() else { return Preview::default() };
        let mut env = a.env.clone();
        let mut inputs = a.inputs.clone();
        inputs.push(input);
        self.doc.begin("preview");
        let mut io = Io::new(&mut self.doc, &mut env, &inputs, self.last_point, radius);
        io.preview = true;
        let p = prof::span(a.cmd.name);
        let _ = (a.cmd.run)(&mut io);
        drop(p);
        let mut out = Preview::default();
        let mut then = self.doc.touched();
        then.extend(touched);
        for id in then {
            let e = self.doc.get(id);
            if now.get(&id) != e {
                out.hidden.insert(id);
                out.shown.extend(e.filter(|e| self.doc.is_visible(id, e)).map(|e| (**e).clone()));
            }
        }
        // Blocks new in the preview are unknown to the drawing: show them expanded.
        out.shown = out.shown.iter().flat_map(|e| if matches!(e.kind, Kind::Insert(_)) { self.doc.expand(e) } else { vec![e.clone()] }).collect();
        // The same goes for layers.
        let layers: Vec<LayerId> = out.shown.iter().map(|e| e.props.layer).collect();
        let looks: Vec<(Color, LinetypeRef)> = layers
            .iter()
            .map(|l| {
                let l = self.doc.tables().layer(*l);
                (l.color, LinetypeRef::Named(l.linetype.clone()))
            })
            .collect();
        self.doc.rollback();
        self.doc.resume(pending);
        for (e, (c, lt)) in out.shown.iter_mut().zip(looks) {
            if !self.doc.tables().layers.contains_key(&e.props.layer) {
                e.props.layer = LayerId(0);
                if e.props.color == Color::ByLayer {
                    e.props.color = c;
                }
                if e.props.linetype == LinetypeRef::ByLayer {
                    e.props.linetype = lt;
                }
            }
        }
        out
    }

    // ---- input ----------------------------------------------------------------

    fn pick_for(&self, a: &Ask, p: Vec2) -> Option<Id> {
        self.choose(p, |i, e| (a.filter)(e) && (a.locked || self.doc.is_editable(i, e)))
    }

    /// The object at a place, or the one gone on to there.
    fn choose(&self, p: Vec2, filter: impl Fn(Id, &Entity) -> bool) -> Option<Id> {
        let all = self.doc.pick_all(p, self.radius(), filter);
        all.get(self.passed(p) % all.len().max(1)).copied()
    }
    fn passed(&self, p: Vec2) -> usize {
        self.turn.filter(|t| t.0.near(p, self.radius() * 0.5)).map_or(0, |t| t.1)
    }
    /// Go on to the next of the objects that lie on one another there.
    pub fn next_under(&mut self, p: Vec2) {
        let n = self.passed(p) + 1;
        // The place stays that of the first time, or a slow drift would keep it alive.
        self.turn = Some((self.turn.filter(|_| n > 1).map_or(p, |t| t.0), n));
    }
    /// Which one of how many it is, where there are several.
    pub fn stacked(&self, p: Vec2) -> Option<(usize, usize)> {
        let all = match self.ask() {
            None => self.doc.pick_all(p, self.radius(), |_, _| true),
            Some(a) if a.want == Want::Select => self.doc.pick_all(p, self.radius(), |i, e| self.doc.is_editable(i, e)),
            Some(a) if a.want == Want::Pick => self.doc.pick_all(p, self.radius(), |i, e| (a.filter)(e) && (a.locked || self.doc.is_editable(i, e))),
            _ => return None,
        };
        (all.len() > 1).then(|| (self.passed(p) % all.len() + 1, all.len()))
    }

    /// What pointing there answers.
    fn pointed(&self, a: &Ask, p: Vec2) -> Input {
        if a.object && self.snap_once.is_none() && let Some(id) = self.pick_for(a, p) {
            let mut ends = SnapModes(0);
            [SnapKind::End, SnapKind::Intersection, SnapKind::Node].into_iter().for_each(|k| ends.set(k, true));
            if snap::find(&self.doc, p, self.radius() * 0.01, ends, None, &[]).is_none() {
                return Input::Pick(id, p);
            }
        }
        Input::Point(p)
    }

    /// The object a click there would take.
    pub fn under(&self, p: Vec2) -> Option<Id> {
        let Some(a) = self.ask() else { return self.choose(p, |_, _| true) };
        match a.want {
            Want::Pick => self.pick_for(a, p),
            Want::Select => self.choose(p, |i, e| self.doc.is_editable(i, e)),
            Want::Point => match self.pointed(a, p) {
                Input::Pick(id, _) => Some(id),
                _ => None,
            },
            _ => None,
        }
    }

    /// Last given point, the origin of relative coordinates.
    fn reference(&self) -> Option<Vec2> {
        if let Some(p) = self.middle.as_ref().and_then(|m| m.base) {
            return Some(p);
        }
        self.active.as_ref().map_or(self.last_point, |a| a.last)
    }

    /// Point after object snap, grid snap, ortho and polar tracking.
    pub fn track(&self, cur: Vec2) -> (Vec2, Option<Snap>) {
        let a = self.aim(cur);
        (a.p, a.snap)
    }

    /// The same with the guides used.
    pub fn aim(&self, cur: Vec2) -> Aim {
        let at = |p: Vec2| Aim { p, ..Aim::default() };
        let ask = self.ask();
        let base = ask.and_then(|a| a.base);
        let wants = ask.is_some_and(|a| matches!(a.want, Want::Point | Want::Num | Want::Angle));
        if !wants {
            return at(cur);
        }
        let r = self.radius();
        if let Some(k) = self.snap_once {
            // That or nothing: a click anywhere else is refused.
            let snap = snap::asked(&self.doc, cur, r, k, base);
            return Aim { snap, ..at(snap.map_or(cur, |s| s.p)) };
        }
        let modes = if self.env.osnap { self.env.snaps } else { SnapModes(0) };
        if modes.0 != 0
            && let Some(s) = snap::find(&self.doc, cur, r, modes, base, &[]) {
                return Aim { snap: Some(s), ..at(s.p) };
            }
        if let Some(a) = self.along_guides(cur, base.filter(|_| ask.is_some_and(|a| a.rubber == Rubber::Line))) {
            return a;
        }
        let mut p = cur;
        if self.env.grid_snap {
            let g = self.env.grid_step * self.doc.settings().scale;
            p = vec2((p.x / g).round() * g, (p.y / g).round() * g);
        }
        if let Some(b) = base.filter(|_| ask.is_some_and(|a| a.rubber == Rubber::Line)) {
            let d = p - b;
            if self.env.ortho {
                p = if d.x.abs() >= d.y.abs() { vec2(p.x, b.y) } else { vec2(b.x, p.y) };
            } else if self.env.polar && !self.env.grid_snap && d.len() > r {
                // Lock onto multiples of 15° when close to one.
                let step = 15f64.to_radians();
                let u = Vec2::polar((d.angle() / step).round() * step, 1.0);
                let q = b + u * d.dot(u);
                if q.dist(p) < r * 0.6 {
                    p = q;
                }
            }
        }
        at(p)
    }

    /// The cursor rests on a snap point: guides through it from now on, or no longer.
    pub fn rest(&mut self, p: Vec2) {
        let r = self.radius();
        let n = self.guides.len();
        self.guides.retain(|g| !g.near(p, r * 0.01));
        if self.guides.len() == n {
            if n == GUIDES {
                self.guides.remove(0);
            }
            self.guides.push(p);
        }
    }

    /// Cursor near a guide, or near where two of them cross.
    fn along_guides(&self, cur: Vec2, base: Option<Vec2>) -> Option<Aim> {
        if !self.env.tracking || self.guides.is_empty() {
            return None;
        }
        let r = self.radius();
        let straight = self.env.ortho;
        let step: f64 = if self.env.polar && !straight { 15.0 } else { 90.0 };
        // Ortho leaves only one line to choose from.
        let level = base.filter(|_| straight).map(|b| {
            let d = cur - b;
            (b, if d.x.abs() >= d.y.abs() { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) })
        });
        let cur = level.map_or(cur, |(b, u)| b + u * (cur - b).dot(u));
        // The nearest of the lines through each point.
        let line = |o: Vec2| {
            let d = cur - o;
            let u = Vec2::polar(((d.angle().to_degrees() / step).round() * step).to_radians(), 1.0);
            (d.dot(u).abs() > r && d.cross(u).abs() < r * 0.6).then_some((o, u))
        };
        let mut lines: Vec<(Vec2, Vec2)> = self.guides.iter().filter_map(|g| line(*g)).collect();
        if lines.is_empty() {
            return None;
        }
        let from_base = level.or_else(|| base.filter(|_| self.env.polar && !straight).and_then(line));
        if let Some(b) = from_base.filter(|b| !lines.iter().any(|l| l.0.near(b.0, r * 0.01))) {
            lines.push(b);
        }
        let mut best: Option<(f64, Aim)> = None;
        for (i, a) in lines.iter().enumerate() {
            for b in &lines[i + 1..] {
                let c = a.1.cross(b.1);
                if c.abs() < 0.1 || (level.is_some() && Some(*b) != from_base) {
                    continue;
                }
                let p = a.0 + a.1 * ((b.0 - a.0).cross(b.1) / c);
                let d = p.dist(cur);
                if d < r && best.as_ref().is_none_or(|x| d < x.0) {
                    best = Some((d, Aim { p, snap: None, along: vec![*a, *b] }));
                }
            }
        }
        if best.is_none() && level.is_none() {
            let a = lines.iter().filter(|l| Some(**l) != from_base).min_by(|a, b| (cur - a.0).cross(a.1).abs().total_cmp(&(cur - b.0).cross(b.1).abs()))?;
            return Some(Aim { p: a.0 + a.1 * (cur - a.0).dot(a.1), snap: None, along: vec![*a] });
        }
        best.map(|b| b.1)
    }

    /// A point that was given, or the snap asked for by name there. Taking the point as it is instead
    /// would leave gaps too small to see.
    fn place(&mut self, p: Vec2) {
        let Some(k) = self.snap_once.take() else { return self.answer(Input::Point(p)) };
        let base = self.ask().and_then(|a| a.base);
        match snap::asked(&self.doc, p, self.radius(), k, base) {
            Some(s) => self.answer(Input::Point(s.p)),
            None if base.is_none() && matches!(k, SnapKind::Perpendicular | SnapKind::Tangent) => {
                self.error(m!("Perpendicular and Tangent need a point to come from"));
            }
            None => self.error(m!("No snap point near there: {}", tr(k.key()))),
        }
    }

    /// A click at an already tracked point.
    pub fn click(&mut self, p: Vec2) {
        let Some(a) = self.ask() else { return };
        match a.want {
            Want::Point | Want::Num | Want::Angle if self.snap_once.is_some() => self.place(p),
            Want::Point | Want::Num | Want::Angle => self.answer(self.pointed(a, p)),
            Want::Pick => match self.pick_for(a, p) {
                Some(id) => self.answer(Input::Pick(id, p)),
                None => self.error(m!("Nothing there")),
            },
            Want::Select => {
                match self.under(p) {
                    Some(id) => self.toggle(&[id], true),
                    None => self.error(m!("Nothing there")),
                }
            }
            _ => {}
        }
    }

    /// Add to the selection (or remove from it).
    /// Groups go as a whole.
    pub fn toggle(&mut self, ids: &[Id], add: bool) {
        let before = self.selection.clone();
        self.change(ids, add);
        self.step(before);
    }
    /// Remember what `U` goes back to.
    fn step(&mut self, before: BTreeSet<Id>) {
        if before != self.selection && self.ask().is_some_and(|a| a.want == Want::Select) {
            self.steps.push(before);
        }
    }
    fn change(&mut self, ids: &[Id], add: bool) {
        // What a command has left selected shows what it did. Picking begins anew, or `.` would change those objects again.
        let left = std::mem::take(&mut self.left);
        if add && self.command().is_none() && self.selection.is_subset(&left) {
            self.selection.clear();
        }
        let groups: BTreeSet<u32> = ids.iter().filter_map(|i| self.doc.get(*i)?.props.group).collect();
        let mates: Vec<Id> = if groups.is_empty() {
            vec![]
        } else {
            let mate = |i: Id, e: &Entity| e.props.group.is_some_and(|g| groups.contains(&g)) && self.doc.is_editable(i, e);
            self.doc.iter().filter(|(i, e)| mate(*i, e)).map(|x| x.0).collect()
        };
        for i in ids.iter().chain(&mates) {
            if add { self.selection.insert(*i) } else { self.selection.remove(i) };
        }
    }

    fn finish_selection(&mut self) {
        let mut ids: Vec<Id> = self.selection.iter().copied().filter(|i| self.doc.get(*i).is_some_and(|e| self.doc.can_change(*i, e))).collect();
        // Copies are made in this order and cover each other like the originals.
        ids.sort_by_key(|i| self.doc.place(*i));
        self.previous = self.selection.clone();
        if let Some(a) = self.active.as_mut().filter(|a| !a.inputs.iter().any(|i| matches!(i, Input::Ids(_)))) {
            a.over = again::around(&self.doc, &ids);
        }
        self.answer(Input::Ids(ids));
    }

    pub fn enter(&mut self) {
        match self.ask() {
            None => {
                if let Some(c) = self.last_command {
                    self.start(c);
                }
            }
            Some(a) if a.want == Want::Select => self.finish_selection(),
            Some(a) if a.enter => self.answer(Input::Enter),
            Some(_) => self.error(m!("An answer is required")),
        }
    }

    /// A line typed at the prompt.
    pub fn submit(&mut self, raw: &str) {
        let text = input::normalize(raw);
        let Some(ask) = self.ask().cloned() else {
            if text.is_empty() {
                return self.enter();
            }
            // Arguments may follow the command.
            let mut words = script::split(&text);
            let name = words.remove(0);
            match find(&name) {
                Some(c) => {
                    self.start(c);
                    for w in words {
                        self.submit(&w);
                    }
                }
                None => {
                    self.log.push(Line::Echo(raw.into()));
                    self.error(m!("Unknown command: {}", name));
                }
            }
            return;
        };
        if ask.want == Want::Text {
            self.log.push(Line::Echo(raw.into()));
            // Kept as typed, full-width characters included.
            return if raw.is_empty() { self.enter() } else { self.answer(Input::Text(raw.into())) };
        }
        if text.is_empty() || text == "_" {
            return self.enter();
        }
        self.log.push(Line::Echo(text.clone()));
        let text = match refs::expand(&self.doc, &self.names, &text) {
            Ok(t) => t.unwrap_or(text),
            Err(e) => return self.error(e),
        };
        let up = text.to_uppercase();
        if let Some((k, _)) = ask.keys.iter().find(|(k, l)| up == *k || up == l.to_uppercase() || text == tr(l)) {
            return self.answer(Input::Key(k));
        }
        if let Some(k) = ask.quiet.iter().find(|k| up == **k) {
            return self.answer(Input::Key(k));
        }
        if up == "U" && (ask.undo || ask.want == Want::Select) {
            return self.step_back();
        }
        if matches!(ask.want, Want::Point | Want::Num | Want::Angle) && self.middle.is_none() && matches!(&*up, "M2P" | "MTP" | "2点間の中点" | "2点間中点") {
            self.middle = Some(Ask { want: Want::Point, msg: m!("First point of mid"), keys: vec![], quiet: &[], default: None, enter: false, undo: true, base: None, rubber: Rubber::Line, object: false, ..ask });
            return;
        }
        if up == "'" || up == "CANCEL" {
            return self.cancel();
        }
        // As an angle, `^` is the heading and `^90` a quarter turn from it.
        if let Some(a) = text.strip_prefix('^').filter(|_| ask.want == Want::Angle)
            && let Some(a) = if a.is_empty() { Some(0.0) } else { input::number(a) }
        {
            return self.answer(Input::Num(self.env.cursor.unwrap_or_default().angle.to_degrees() + a));
        }
        let coordinate = match cursor::from(self.env.cursor, &self.doc, &self.names, &text) {
            Some(Ok(p)) => Some(p),
            Some(Err(e)) => return self.error(e),
            None => input::is_point(&text).then(|| input::point(&text, self.reference())).flatten(),
        };
        let number = input::number(&text);
        match ask.want {
            Want::Point => {
                let named = if ask.object { refs::named(&self.doc, &self.names, &text) } else { vec![] };
                if let [id] = named[..]
                    && let Some(e) = self.doc.get(id).filter(|e| (ask.filter)(e))
                {
                    let p = middle(&self.doc, e);
                    self.answer(Input::Pick(id, p));
                } else if let Some(k) = snap_word(&up) {
                    self.snap_once = Some(k);
                } else if let Some(p) = coordinate {
                    self.place(p);
                } else if let (Some(d), Some((o, u))) = (number, self.guide()) {
                    // The distance from the remembered point.
                    self.place(o + u * d);
                } else if let (Some(d), Some(b), Some(c)) = (number, ask.base, self.cursor) {
                    let u = (c - b).unit();
                    self.place(b + u * d);
                } else {
                    self.error(m!("Not a point: {}", text));
                }
            }
            Want::Num | Want::Angle => match (number, coordinate) {
                (Some(n), _) => self.answer(Input::Num(n)),
                (_, Some(p)) => self.answer(Input::Point(p)),
                _ => self.error(m!("Not a number: {}", text)),
            },
            Want::Pick => {
                let id = match refs::named(&self.doc, &self.names, &text)[..] {
                    [id] => Some(id),
                    _ => if up == "L" { self.doc.last_id() } else { None },
                };
                match (id, coordinate) {
                    (Some(id), _) if self.doc.get(id).is_some_and(|e| (ask.filter)(e) && (ask.locked || self.doc.is_editable(id, e))) => {
                        let e = self.doc.get(id).unwrap();
                        let p = middle(&self.doc, e);
                        self.answer(Input::Pick(id, p));
                    }
                    (None, Some(p)) => self.click(p),
                    _ => self.error(m!("Nothing there")),
                }
            }
            Want::Select => self.select_word(&text, coordinate),
            _ => {
                let options = self.prompt();
                self.error(m!("Not an option: {}. {}", text, options));
            }
        }
    }

    /// The one guide the cursor is on.
    fn guide(&self) -> Option<(Vec2, Vec2)> {
        match self.aim(self.cursor?).along[..] {
            [l] => Some(l),
            _ => None,
        }
    }

    fn select_word(&mut self, w: &str, coordinate: Option<Vec2>) {
        let d = &self.doc;
        if let Some((crossing, first)) = self.window {
            match (first, coordinate) {
                (None, Some(p)) => self.window = Some((crossing, Some(p))),
                (Some(a), Some(b)) => {
                    let ids = d.pick_box(BBox::new(a, b), crossing);
                    self.window = None;
                    self.toggle(&ids, true);
                }
                _ => self.error(m!("Not a point: {}", w)),
            }
            return;
        }
        let before = self.selection.clone();
        let ids: Vec<Id> = match w.to_uppercase().as_str() {
            "ALL" => d.iter().filter(|(i, e)| d.can_change(*i, e)).map(|(i, _)| i).collect(),
            "L" | "LAST" => d.last_id().filter(|i| d.get(*i).is_some_and(|e| d.is_visible(*i, e))).into_iter().collect(),
            "P" | "PREVIOUS" => self.previous.iter().copied().collect(),
            "SIM" => filter::similar(d, self.selection.iter().copied()),
            "INV" => {
                let ids = filter::others(d, &self.selection);
                self.selection.clear();
                ids
            }
            "W" | "WINDOW" => return self.window = Some((false, None)),
            "C" | "CROSSING" => return self.window = Some((true, None)),
            _ => match (w.strip_prefix('#'), coordinate) {
                (Some(l), _) => numbered(d, l),
                (_, Some(p)) => return self.click(p),
                _ if !refs::named(d, &self.names, w).is_empty() => refs::named(d, &self.names, w),
                _ => return self.error(m!("Select objects: click, or type ALL, L, P, W, C, SIM, INV or #id")),
            },
        };
        if ids.is_empty() {
            self.error(m!("Nothing there"));
        }
        // By its number one object alone, even out of a group.
        if w.starts_with('#') { self.selection.extend(ids) } else { self.change(&ids, true) }
        self.step(before);
    }
}

/// Where an object is taken that was named instead of pointed at.
fn middle(d: &Document, e: &Entity) -> Vec2 {
    // Halfway between the extension lines, or the name would choose one of them.
    if let Kind::Dimension(x) = &e.kind
        && let Some(p) = x.parts().iter().find_map(|k| if let Kind::Text(t) = k { Some(t.pos) } else { None })
    {
        return p;
    }
    e.kind.curves().first().map_or(d.bbox_of(&e.kind).center(), |c| c.point(0.5))
}

/// `4`, `4,7,#9` and `4-9`: ids the way they are told.
fn numbered(d: &Document, s: &str) -> Vec<Id> {
    let mut out = vec![];
    for w in s.split([',', '#']).map(str::trim) {
        let (a, b) = w.split_once('-').unwrap_or((w, w));
        if let (Ok(a), Ok(b)) = (a.parse::<Id>(), b.parse::<Id>()) {
            out.extend(d.iter().map(|(i, _)| i).filter(|i| (a..=b).contains(i)));
        }
    }
    out
}

fn snap_word(s: &str) -> Option<SnapKind> {
    Some(match s {
        "END" | "ENDP" => SnapKind::End,
        "MID" => SnapKind::Mid,
        "CEN" => SnapKind::Center,
        "NOD" => SnapKind::Node,
        "QUA" => SnapKind::Quadrant,
        "INT" => SnapKind::Intersection,
        "INS" => SnapKind::Insertion,
        "PER" => SnapKind::Perpendicular,
        "TAN" => SnapKind::Tangent,
        "NEA" => SnapKind::Nearest,
        _ => return None,
    })
}
