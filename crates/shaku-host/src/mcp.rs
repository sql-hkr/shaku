//! Model Context Protocol server: newline-delimited JSON-RPC 2.0.
//!
//! Made for programs that pay for every word they read and every call they make: few tools,
//! short answers that are true, and one call that draws, checks and shows the result.
//! One drawing is open at a time. Files are only touched inside the root directory.
use crate::live::{Ask, Feed, News, Was, was};
use crate::versions::Versions;
use crate::files::Loss;
use crate::{compare, files, say};
use serde_json::{Value, json};
use shaku_core::*;
use shaku_engine::{COMMANDS, Command, Cursor, Failed, Ran, Request, Session, check, cmd, i18n, refs};
use shaku_render::{Look, Page, png};
use shaku_symbols::{LIBRARY, Symbol, circuit};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, SystemTime};

/// Steps that people have asked for in the window.
const TAKEBACK: &str = "TAKEBACK";
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Shaku is a 2D CAD program: architecture, mechanics, sequence circuits, ladder diagrams, piping. \
Send a whole drawing in one or two `draw` calls with look: \"all\", mend what the reply reports, then `save`. The reply names new objects and lists mistakes, so there is no need to list or check again.";

/// Everything most drawings need, so that nobody has to ask first.
const DRAW: &str = r#"Draw and edit: one command per line, answers separated by blanks in the order given. After an error the lines before it are kept: send only the rest.
Millimetres at real size, x right, y up, degrees counter-clockwise. Point: x,y | @dx,dy | @length<angle | by name: #12.mid, MC1.2 (pin 2 of device MC1), PL1.b@0,-5. After the dot: c l r t b tl tr bl br (box), s e m (start, end, middle), 1 2 … (pins); .x .y for sums: MC1.2.x+10,50. `name: COMMAND …` labels what a line draws. all.c and sheet.c work too.
Select: ALL | L (last) | #12 | #4-9,12 | tag | label | W x,y x,y (inside) | C x,y x,y (touching), several if needed, then _ (which is Enter). "Quotes" around texts with blanks, \n breaks a line.
Calculate and repeat: `w = 910*4` names a number, a point or a "text"; {…} puts a calculation anywhere, in texts and labels too: {p.x+10} {i:02} {h/1000:.2} {w:,}. `FOR i IN 0..5: c{i}: CIRCLE {i*w},0 300` repeats one command, and several like this:
FOR x,name IN 0,LDK {w},"Bed room":
  LINE {x},0 {x},5460
  TEXT MC {x+w/2},2730 250 0 "{name}"
END
After IN, with blanks between them: values, ranges first..last or first..last..step, or several values each as here. ^ is power; sqrt sin atan2 min round pi …, in degrees. Names stay for later calls. A loop with a mistake is taken back whole.
Set DWGSCALE and PAPER first; heights of texts and scales of hatches are real size (2.5 mm on paper at 1:100 is 250, and the usual hatch scale is 100), symbols and dimensions follow the scale.
DWGSCALE 100 / PAPER A3 (or width,height) / FRAME "title" "number" "author" (10 mm inside the sheet, title block 120x24 mm lower right) / LANG ja (words in parts lists and frames)
Input is in the order of AutoCAD's command line.
LAYER M walls C 3 walls LT CENTER walls LW 0.5 walls (M makes and uses it, S name goes back) — linetypes CENTER DASHED DOT PHANTOM
LINE p p … [C], so PLINE / RECTANG p p / CIRCLE center r / ARC start through end / HATCH [P ANSI31 scale angle | P SOLID] inside_point / TEXT [MC] point height angle "text" / MTEXT corner [H height] corner "long text" (wrapped) / TABLE top_left "a|b" "1|2" … _ (heading first)
MLINE [S 150] p p … [C] walls by centre line / WALLJOIN corner corner joins the walls that meet in this box / DOOR point_on_wall width N|S|E|W (opens to) N|S|E|W (hinge end) / WINDOW point_on_wall width; both cut the wall
DIMLINEAR p1 p2 position / DIMCONTINUE p … / DIM #12 position (radius, diameter or length) / LEADER tip p … _ "text"
MOVE select _ from to, so COPY / ROTATE select _ base angle / MIRROR select _ p p N / ARRAY select _ R rows columns row_spacing column_spacing / ARRAY select _ P center count 360 Y / OFFSET distance pick side / TRIM part_to_remove … / FILLET R 5 pick pick
CIRCUIT top_left width_mm first_number "rung" "rung" … draws a sequence circuit, wired: "PB_B:PB2 (PB_A:PB1 | A:MC1) THR_B:THR1 COIL:MC1" "A:MC1 PL:PL1". SYMBOL:TAG in series, ( | ) in parallel, the last device is the load; about 30 mm of width per device, 15 mm of height per rung and branch, 5 between rungs. A = NO contact, B = NC contact, PB_A PB_B push buttons, EMG, THR_B thermal relay, TLR timer coil, COIL, PL lamp.
SYMBOL id [T tag] [R angle] point / WIRE MC1.2 PL1.1 (right angles) / WIRENUM 1 numbers the wires / COILREF coil and contact references / PARTS top_left (list 166 mm wide)
`help` has the other commands and symbols; LAYOUT, MVIEW: sheets of several scales; CURSOR: points ahead, left and right of a place."#;

/// Too long for `DRAW`, which everybody pays for; `help` tells it to who asks.
const CURSOR: &str = "CURSOR p [H heading] [T turn] is a place of your own that stays between calls; the reply tells what the last one touches and how far it is to the next objects. Seen from it: ^ahead,left | ^100 | ^d<angle | ^ itself | ^F ^L ^B ^R the next object there (front left back right); as an angle ^ is the heading, ^90 a quarter left. The same lines after `CURSOR ^2000 T 90` are drawn there, turned (RECTANG ^ R ^ ^900,600). `look` and `list` take \"cursor\" for what is around it.";

pub struct Server {
    session: Session,
    path: Option<PathBuf>,
    /// The file was written here, so nothing of anybody else is in it.
    ours: bool,
    /// What saving over the file would remove from it, and whether that has been said.
    loss: Option<Loss>,
    warned: bool,
    /// When that file was written, as far as this server knows.
    stamp: Option<SystemTime>,
    root: PathBuf,
    /// Revision last saved or opened.
    saved: u64,
    /// Objects of the last change.
    changed: Vec<Id>,
    /// What each step changed, as long as a window may ask for it to be taken back; the last step, and
    /// the one at which this drawing was opened.
    log: Vec<(u64, Vec<Was>)>,
    step: u64,
    opened: u64,
    /// The drawing before people took something back that the AI has not been told of.
    untold: Option<Document>,
    /// Mistakes already told.
    known: Vec<String>,
    feed: Option<Feed>,
    /// Opens a window for the first drawing.
    opener: Option<Box<dyn FnOnce()>>,
    /// Selection in the window already told.
    pointed: Vec<Id>,
    /// The program at the other end, as people call it.
    who: String,
    /// Keeps what a file held before it is saved over.
    pub versions: Option<Versions>,
}

/// Answer of a tool: content blocks, or a message for the model.
type Answer = Result<Vec<Value>, String>;

/// Mistakes told after drawing; `check` tells more.
const TOLD: usize = 8;

/// What is wrong, in the words AI always gets.
fn problems(d: &Document) -> Vec<String> {
    check::check(d).iter().map(check::Problem::english).collect()
}
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}
fn text(s: impl Into<String>) -> Vec<Value> {
    vec![json!({"type": "text", "text": s.into()})]
}

impl Server {
    pub fn new(root: &Path) -> std::io::Result<Server> {
        let session = Session::new(Document::new());
        let saved = session.doc.revision();
        Ok(Server { session, path: None, ours: false, loss: None, warned: false, stamp: None, root: root.canonicalize()?, saved, changed: vec![], log: vec![], step: 0, opened: 0, untold: None, known: vec![], feed: None, opener: None, pointed: vec![], who: String::new(), versions: None })
    }

    /// Let windows show what is drawn.
    pub fn show_in_windows(&mut self, folder: &Path) -> std::io::Result<()> {
        self.feed = Some(Feed::start(folder)?);
        Ok(())
    }
    /// What to do when there is something to show for the first time. Not earlier: programs start
    /// their servers whether they are going to be used or not.
    pub fn at_first_drawing(&mut self, f: impl FnOnce() + 'static) {
        self.opener = Some(Box::new(f));
    }

    pub fn serve(&mut self, input: impl BufRead + Send + 'static, mut out: impl Write) -> std::io::Result<()> {
        let (to, lines) = channel();
        std::thread::spawn(move || input.lines().try_for_each(|l| to.send(l)));
        loop {
            // People go through the changes when the AI is done, so the window has to be heard between the calls.
            let wait = self.feed.as_ref().filter(|_| !self.log.is_empty()).map(|f| Duration::from_millis(if f.watched() { 250 } else { 2000 }));
            let line = match wait {
                Some(t) => lines.recv_timeout(t),
                None => lines.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let line = match line {
                Ok(l) => l?,
                Err(RecvTimeoutError::Timeout) => {
                    self.listen();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            if line.trim().is_empty() {
                continue;
            }
            if let Some(r) = self.handle(&line) {
                writeln!(out, "{r}")?;
                out.flush()?;
            }
        }
    }

    /// One message in, at most one out.
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let fail = |id: Value, code: i32, m: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}});
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(fail(Value::Null, -32700, &format!("not JSON: {e}")).to_string()),
        };
        let id = v.get("id").cloned();
        let Some(method) = v.get("method").and_then(Value::as_str) else {
            // Answers to requests are not expected: the server sends none.
            let answer = v.get("result").is_some() || v.get("error").is_some();
            return (!answer).then(|| fail(id.unwrap_or_default(), -32600, "not a request").to_string());
        };
        let id = id?;
        let p = v.get("params").cloned().unwrap_or_default();
        let r = match method {
            "initialize" => {
                self.who = called(&p["clientInfo"]);
                let asked = p["protocolVersion"].as_str().unwrap_or_default();
                let version = if VERSIONS.contains(&asked) { asked } else { VERSIONS[0] };
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "shaku", "title": "Shaku CAD", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => {
                let name = p["name"].as_str().unwrap_or_default().to_string();
                let args = p.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match self.call(&name, &args) {
                    None => return Some(fail(id, -32602, &format!("unknown tool: {name}")).to_string()),
                    Some(Ok(c)) => json!({"content": c, "isError": false}),
                    Some(Err(e)) => json!({"content": text(e), "isError": true}),
                }
            }
            _ => return Some(fail(id, -32601, &format!("unknown method: {method}")).to_string()),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": r}).to_string())
    }

    fn call(&mut self, name: &str, a: &Value) -> Option<Answer> {
        self.listen();
        let back = self.taken_back();
        let mut r = match name {
            // It would bring back what somebody has just taken back.
            "undo" if back.is_some() => Err("Nothing was undone.".into()),
            "draw" => self.draw(a),
            "look" => self.look(a),
            "list" => self.list(a),
            "check" => Ok(text(self.check(60))),
            "help" => help(a["topic"].as_str().unwrap_or_default()),
            "open" => self.open(a),
            "save" => self.save(a),
            "undo" => self.undo(a["redo"] == json!(true)),
            _ => return None,
        };
        for s in [back, self.pointed_at()].into_iter().flatten() {
            match &mut r {
                Ok(c) => c.extend(text(s)),
                Err(e) => *e += &format!("\n{s}"),
            }
        }
        Some(r)
    }

    fn dirty(&self) -> bool {
        self.session.doc.revision() != self.saved
    }
    fn set(&mut self, doc: Document, path: Option<PathBuf>, loss: Option<Loss>) {
        self.session = Session::new(doc);
        self.saved = self.session.doc.revision();
        self.stamp = path.as_deref().and_then(files::stamp);
        self.path = path;
        (self.loss, self.warned) = (loss, false);
        self.ours = false;
        self.changed.clear();
        // What a drawing brings along is not news.
        self.known = problems(&self.session.doc);
        self.log.clear();
        self.untold = None;
        self.step += 1;
        self.opened = self.step;
        self.publish("", None);
    }

    /// What windows ask for. Anything that has changed since stays as it is, and the window sees that.
    pub fn listen(&mut self) {
        let asked = self.feed.as_ref().map(Feed::asked).unwrap_or_default();
        let before = self.session.doc.snapshot();
        for a in asked.iter().filter(|a| a.from.min(a.to) >= self.opened) {
            if let Some(v) = self.swaps(a).filter(|v| self.session.doc.can_swap(v, false)) {
                self.session.edit(TAKEBACK, |d| d.swap(&v, false));
            }
        }
        if self.session.doc.revision() != before.revision() {
            self.publish("", Some(&before));
            self.untold.get_or_insert(before);
        }
    }
    fn swaps(&self, a: &Ask) -> Option<Vec<Swap>> {
        // An object was after a step what it was before the next one that changed it.
        let after = |step: u64| {
            let mut all: HashMap<Id, &Was> = HashMap::new();
            self.log.iter().filter(|l| l.0 > step).flat_map(|l| &l.1).for_each(|w| _ = all.entry(w.id).or_insert(w));
            all
        };
        let (from, to) = (after(a.from), after(a.to));
        let one = |id: &Id| {
            let now = self.session.doc.lookup(*id);
            let space = now.map(|x| x.0).or_else(|| to.get(id).or(from.get(id)).map(|w| w.space))?;
            let at = |m: &HashMap<Id, &Was>| m.get(id).map_or_else(|| now.map(|x| x.1.clone()), |w| w.before.clone());
            Some(Swap { space, id: *id, was: at(&from), is: at(&to) })
        };
        a.ids.iter().map(one).collect()
    }
    /// What people have taken back or brought back since the last call.
    fn taken_back(&mut self) -> Option<String> {
        let (before, d) = (self.untold.take()?, &self.session.doc);
        let file = if self.ours && !self.written_since() { " The file still has them until you save." } else { "" };
        (!was(&before, d).is_empty()).then(|| format!("The user has taken back changes of yours in the window; leave it at that. {}{file}", say::changes(&before, d)))
    }

    /// `before` is the drawing before something was done to it.
    fn publish(&mut self, said: &str, before: Option<&Document>) {
        if self.session.doc.total() > 0
            && let Some(f) = self.opener.take()
        {
            f();
        }
        if let Some(f) = &self.feed {
            let s = &self.session;
            let (from, was) = (self.step, before.map(|b| was(b, &s.doc)).unwrap_or_default());
            if !was.is_empty() {
                self.step += 1;
                self.log.push((self.step, was.clone()));
            }
            // Without one of its own, the place of the last point shows where it is at work.
            let cursor = s.env.cursor.or(s.last_point.map(|at| Cursor { at, angle: 0.0 }));
            f.publish(&s.doc, News { path: self.path.clone(), saved: !self.dirty(), loss: self.loss.clone().map(Box::new), was, from, step: self.step, opened: self.opened, cursor, said: said.into(), who: self.who.clone(), ..News::default() });
        }
    }
    /// Somebody at the window has selected something else.
    fn pointed_at(&mut self) -> Option<String> {
        let d = &self.session.doc;
        let now: Vec<Id> = self.feed.as_ref()?.selected().into_iter().filter(|i| d.lookup(*i).is_some()).collect();
        if now == self.pointed {
            return None;
        }
        self.pointed = now;
        let v = &self.pointed;
        match v[..] {
            [] => None,
            [i] => d.lookup(i).map(|(_, e)| format!("The user has selected #{i} in the window: {}", say::kind(d, &e.kind, false))),
            _ => Some(format!("The user has selected {} in the window.", say::ids(v))),
        }
    }

    fn draw(&mut self, a: &Value) -> Answer {
        let script = match &a["commands"] {
            Value::String(s) => s.clone(),
            Value::Array(l) => l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
            _ => return Err("commands is missing".into()),
        };
        // Before anything is drawn, as it decides on the words.
        script.lines().filter_map(|l| l.trim().strip_prefix("LANG ")).for_each(|l| {
            i18n::set_lang(l.trim());
        });
        self.session.log.clear();
        let (before, cursor) = (self.session.doc.snapshot(), self.session.env.cursor);
        let ran = self.session.script_kept("MCP", &script);
        let (root, step) = (self.root.clone(), self.session.doc.revision());
        let filed = files::fulfil(&mut self.session, None, None, |p| inside(&root, p));
        let compared = compare::asked(&mut self.session, self.path.as_deref(), |p| inside(&root, p));
        // All that one call did is undone at once.
        if step != before.revision() && self.session.doc.revision() != step {
            (0..filed.iter().filter(|r| r.is_ok()).count()).for_each(|_| self.session.doc.join());
        }
        let (mut changed, more, _) = say::difference(&before, &self.session.doc);
        changed.extend(more);
        let mut out = vec![say::changes(&before, &self.session.doc)];
        out.extend(messages(&ran));
        out.extend(filed.into_iter().map(|r| r.map_or_else(|e| e, |m| m.to_string())));
        out.extend(compared.into_iter().map(|r| r.unwrap_or_else(|e| e)));
        let moved = self.session.doc.space() != before.space();
        if moved {
            out.push(say::place(&self.session.doc));
        }
        if let Some(c) = self.session.env.cursor.filter(|_| ran.placed) {
            out.push(c.describe(&self.session.doc));
        }
        let line = |n: usize| script.lines().nth(n - 1).unwrap_or_default().trim();
        let mut idle: BTreeMap<usize, usize> = BTreeMap::new();
        ran.idle.iter().for_each(|n| *idle.entry(*n).or_default() += 1);
        out.extend(idle.iter().map(|(n, times)| {
            let times = if *times > 1 { format!(" {times} times") } else { String::new() };
            format!("Line {n} changed nothing{times}: {}", line(*n))
        }));
        let file = |r: &Request| matches!(r, Request::New | Request::Open(_) | Request::Save(_) | Request::SaveAs | Request::Export(_) | Request::Close | Request::Quit);
        if self.session.requests.iter().any(file) {
            out.push("File commands do nothing here: use open and save.".into());
        }
        self.session.requests.clear();
        if self.session.doc.revision() != before.revision() {
            self.changed = changed;
            self.publish(&script, Some(&before));
            let now = problems(&self.session.doc);
            let known: HashSet<&String> = self.known.iter().collect();
            let fresh: Vec<&String> = now.iter().filter(|i| !known.contains(i)).collect();
            if !fresh.is_empty() {
                out.push(format!("Check: {}", count(fresh.len(), "problem")));
                out.extend(fresh.iter().take(TOLD).map(|s| format!("- {s}")));
                if fresh.len() > TOLD {
                    out.push(format!("- … {} more, see check", fresh.len() - TOLD));
                }
            } else if now.is_empty() && self.session.doc.total() > 0 {
                out.push("Check: no problems.".into());
            }
            self.known = now;
        } else if moved || self.session.env.cursor != cursor {
            // Nothing is new but the place.
            self.publish(&script, None);
        }
        if let Some(f) = ran.failed {
            if ran.lines == 0 {
                out.remove(0);
            }
            out.insert(0, failure(&f, ran.lines));
            return Err(out.join("\n"));
        }
        let mut c = text(out.join("\n"));
        if let Some(s) = a["look"].as_str().filter(|s| *s != "none" && !s.is_empty()) {
            c.extend(self.picture(s, a)?);
        }
        Ok(c)
    }

    fn undo(&mut self, redo: bool) -> Answer {
        if !redo && self.session.doc.last_step() == Some(TAKEBACK) {
            return Err("The last step was the user's, in the window. Nothing was undone.".into());
        }
        let before = self.session.doc.snapshot();
        if redo { self.session.redo() } else { self.session.undo() }
        if self.session.doc.revision() == before.revision() {
            return Err(format!("There is nothing to {}.", if redo { "redo" } else { "undo" }));
        }
        let (mut v, more, _) = say::difference(&before, &self.session.doc);
        v.extend(more);
        self.changed = v;
        self.known = problems(&self.session.doc);
        self.publish(if redo { "REDO" } else { "UNDO" }, Some(&before));
        let mut out = say::changes(&before, &self.session.doc);
        if self.session.doc.space() != before.space() {
            out += &format!(" {}", say::place(&self.session.doc));
        }
        Ok(text(out))
    }

    fn check(&mut self, most: usize) -> String {
        let d = &self.session.doc;
        self.known = problems(d);
        let v = &self.known;
        if v.is_empty() {
            return "No problems: connections, coils and contacts, tags, overlapping texts, double lines, open corners, sheet.".into();
        }
        let more = if v.len() > most { format!("\n… {} more", v.len() - most) } else { String::new() };
        format!("{}\n- {}{more}", count(v.len(), "problem"), v.iter().take(most).cloned().collect::<Vec<_>>().join("\n- "))
    }

    /// Seen from where the name of a layout, or `model`, leads to; and what else is asked for.
    fn from<'a>(&self, s: &'a str) -> (Document, &'a str) {
        let d = &self.session.doc;
        let at = if s.trim().eq_ignore_ascii_case("model") { Some(MODEL) } else { d.tables().layout_by_name(s.trim()).map(|l| l.id) };
        at.map_or_else(|| (d.snapshot(), s), |x| (d.view(x), "all"))
    }

    /// What a word or two mean: an area, or objects.
    fn find(&self, d: &Document, s: &str) -> Result<What, String> {
        let s = s.trim();
        let n: Vec<f64> = s.split([',', ' ']).filter(|w| !w.is_empty()).map_while(|w| w.parse().ok()).collect();
        if let [x0, y0, x1, y1] = n[..] {
            let b = BBox::new(vec2(x0, y0), vec2(x1, y1));
            return if x0 == x1 || y0 == y1 || !(b.min.is_finite() && b.max.is_finite()) { Err("The area is empty.".into()) } else { Ok(What::Area(b)) };
        }
        Ok(match s.to_lowercase().as_str() {
            "" | "all" => What::All,
            "sheet" => What::Area(refs::sheet(d)),
            "cursor" => What::Area(self.session.env.cursor.ok_or("There is no cursor yet: CURSOR x,y puts it somewhere.")?.around(d)),
            "changed" => What::These(self.changed.iter().copied().filter(|i| d.get(*i).is_some()).collect()),
            "selected" => What::These(self.feed.as_ref().map(Feed::selected).unwrap_or_default().into_iter().filter(|i| d.get(*i).is_some()).collect()),
            _ => {
                let mut v = vec![];
                for w in s.split([',', ' ']).filter(|w| !w.is_empty()) {
                    let range = w.strip_prefix('#').and_then(|r| r.split_once('-')).and_then(|(a, b)| Some((a.parse::<Id>().ok()?, b.trim_start_matches('#').parse::<Id>().ok()?)));
                    let found: Vec<Id> = match range {
                        Some((a, b)) => d.iter().map(|x| x.0).filter(|i| (a..=b).contains(i)).collect(),
                        None => refs::named(d, &self.session.names, w),
                    };
                    if found.is_empty() {
                        return Err(format!("Nothing is called {w}. Use all, sheet, changed, selected, cursor, #id, #1-9, a tag, a label or x0,y0 x1,y1."));
                    }
                    v.extend(found);
                }
                What::These(v)
            }
        })
    }

    fn list(&self, a: &Value) -> Answer {
        let named = a["what"].as_str().unwrap_or_default();
        let (d, rest) = self.from(named);
        let d = &d;
        let what = self.find(d, rest)?;
        let layer = match a["layer"].as_str() {
            Some(l) => Some(d.tables().layer_by_name(l).ok_or(format!("There is no layer {l}."))?),
            None => None,
        };
        let hit: Vec<(Id, &Entity)> = d
            .iter()
            .filter(|(i, e)| match &what {
                What::All => true,
                What::Area(b) => d.bbox_of(&e.kind).intersects(b),
                What::These(v) => v.contains(i),
            })
            .filter(|(_, e)| layer.is_none_or(|l| e.props.layer == l))
            .filter(|(_, e)| a["type"].as_str().is_none_or(|t| e.kind.type_name() == t))
            .map(|(i, e)| (i, &**e))
            .collect();
        let (skip, limit) = (a["offset"].as_u64().unwrap_or(0) as usize, a["limit"].as_u64().unwrap_or(100).clamp(0, 1000) as usize);
        let mut out = String::new();
        if named.is_empty() && layer.is_none() && a["type"].is_null() && skip == 0 {
            let file = self.path.as_ref().map_or("Not saved yet".into(), |p| self.show(p));
            out = format!("{file}{}. {}\n", if self.dirty() { ", with unsaved changes" } else { "" }, say::summary(d));
        }
        out += &say::objects(d, hit.iter().skip(skip).take(limit).copied(), hit.len() == 1);
        let end = (skip + limit).min(hit.len());
        if end < hit.len() {
            out += &format!("{} of {} objects; more with offset {end}", end.saturating_sub(skip), hit.len());
        } else if hit.is_empty() {
            out += "No such objects.";
        }
        Ok(text(out.trim_end()))
    }

    fn look(&self, a: &Value) -> Answer {
        self.picture(a["what"].as_str().unwrap_or("all"), a)
    }

    /// The picture, and what it shows in numbers.
    fn picture(&self, what: &str, a: &Value) -> Answer {
        let (d, what) = self.from(what);
        let d = &d;
        if d.is_empty() {
            return Err(if d.total() > 0 { format!("There is nothing here yet. {}", say::place(d)) } else { "The drawing is empty.".into() });
        }
        let k = d.settings().scale;
        let room = |b: BBox| b.grow((b.size().x.max(b.size().y) * 0.03).max(2.0 * k));
        let b = match self.find(d, what)? {
            // The sheet is what matters there, and what has slipped off it.
            What::All if d.space() != MODEL => refs::sheet(d).union(&d.extents()),
            What::All => room(d.extents()),
            What::Area(b) => b,
            What::These(v) => {
                let b = v.iter().filter_map(|i| d.get(*i)).map(|e| d.bbox_of(&e.kind)).fold(BBox::EMPTY, |a, b| a.union(&b));
                if b.is_empty() {
                    return Err(format!("There is nothing to see of “{what}”."));
                }
                // Some of what is around helps to find one's way.
                let small = (30.0 * k - b.size().x.max(b.size().y)).max(0.0) / 2.0;
                room(b).grow(small)
            }
        };
        let long = a["size"].as_u64().unwrap_or(900).clamp(200, 2400) as u32;
        let page = Page::window(b, 280.0);
        let look = if a["paper"] == json!(true) { Look::PAPER } else { Look::SCREEN };
        let pixel = b.size().x.max(b.size().y) / long as f64;
        let mut marked;
        let mut shown = d;
        if a["ids"] == json!(true) {
            marked = with_ids(d, &b, pixel);
            shown = &marked;
        }
        if let Some(c) = self.session.env.cursor.filter(|_| what.trim().eq_ignore_ascii_case("cursor")) {
            marked = shown.snapshot();
            let arrow = Polyline::new(c.arrow(22.0 * pixel), true);
            marked.insert(Entity { props: Props { color: Color::Aci(6), ..Props::default() }, kind: Kind::Polyline(arrow) });
            shown = &marked;
        }
        let png = png::write(shown, &page, look, long).ok_or("The picture could not be made.")?;
        let mut c = vec![json!({"type": "image", "data": base64(&png), "mimeType": "image/png"})];
        c.extend(text(format!("Picture of {}, 1 pixel = {} mm", say::area(&b), say::num(b.size().x.max(b.size().y) / long as f64))));
        Ok(c)
    }

    fn open(&mut self, a: &Value) -> Answer {
        // Unsaved work is only thrown away when asked to.
        if self.dirty() && a["discard"] != json!(true) {
            return Err("The drawing has unsaved changes. Save it, or pass discard: true.".into());
        }
        let Some(p) = a["path"].as_str().filter(|p| !p.is_empty()) else {
            self.set(Document::new(), None, None);
            return Ok(text("New empty drawing, 1:1 on A3."));
        };
        let p = self.inside(p)?;
        let stamp = files::stamp(&p);
        let (mut doc, r) = files::open(&p).map_err(|e| format!("{}: {e}", self.show(&p)))?;
        let lost = files::refresh(&mut doc, &p, Some(&self.root));
        let loss = Loss::of(&p, &r);
        self.set(doc, Some(p), loss);
        self.stamp = stamp;
        let mut s = say::summary(&self.session.doc);
        files::warnings(&r).iter().for_each(|m| s += &format!("\n{m}"));
        if !lost.is_empty() {
            s += &format!("\nAttached drawings not found, shown as they were: {}", lost.join(", "));
        }
        if let Some(k) = r.unit_scale {
            s += &format!("\nConverted to millimetres (factor {k}).");
        }
        Ok(text(s))
    }

    fn save(&mut self, a: &Value) -> Answer {
        let paths: Vec<PathBuf> = match a["path"].as_str() {
            Some(s) => s.split(',').map(|s| self.inside(s.trim())).collect::<Result<_, _>>()?,
            None => vec![self.path.clone().ok_or("path is missing")?],
        };
        // All or none, as far as that can be known.
        for p in &paths {
            if self.path.as_ref() == Some(p) && self.written_since() {
                // Said once. Whoever asks again knows what is replaced.
                (self.stamp, self.ours) = (files::stamp(p), false);
                return Err(format!("{} has been saved by somebody else since. To replace it, save again with overwrite: true.", self.show(p)));
            }
            if let Some(gone) = self.loss.as_ref().filter(|_| !self.warned).and_then(|l| l.by(p)) {
                self.warned = true;
                return Err(format!("Saving over {} removes what Shaku could not read: {gone}. Save under another name, or again with overwrite: true.", self.show(p)));
            }
            if p.exists() && a["overwrite"] != json!(true) && !(self.ours && self.path.as_ref() == Some(p)) {
                return Err(format!("{} exists. Pass overwrite: true to replace it.", self.show(p)));
            }
        }
        let look = if a["dark"] == json!(true) { Look::SCREEN } else { Look::PAPER };
        let r12 = a["r12"] == json!(true);
        let mut out = vec![];
        for p in paths {
            let done = if out.is_empty() { String::new() } else { format!("{}\n", out.join("\n")) };
            let over = self.loss.as_ref().is_some_and(|l| l.by(&p).is_some());
            let bytes = files::encode(&self.session.doc, &p, r12, look).map_err(|e| format!("{done}{e}"))?;
            let warning = files::write(&p, &bytes, self.versions.as_ref()).map_err(|e| format!("{done}{}: {e}", self.show(&p)))?;
            if over {
                self.loss = None;
            }
            out.push(format!("Wrote {} ({} bytes).", self.show(&p), bytes.len()));
            out.extend(warning.map(|m| m.to_string()));
            out.extend(files::changes(&self.session.doc, &p, r12).iter().map(|(_, m)| m.to_string()));
            if shaku_io::Format::from_path(&p).is_some() {
                self.saved = self.session.doc.revision();
                self.stamp = files::stamp(&p);
                self.path = Some(p);
                self.ours = true;
            }
        }
        self.publish("", None);
        let left = problems(&self.session.doc).len();
        if left > 0 {
            out.push(format!("The drawing still has {}, see check.", count(left, "problem")));
        }
        Ok(text(out.join("\n")))
    }

    /// Has somebody else written the file of this drawing? One that is gone is nobody's work.
    fn written_since(&self) -> bool {
        self.path.as_deref().and_then(files::stamp).is_some_and(|t| self.stamp != Some(t))
    }

    fn inside(&self, s: &str) -> Result<PathBuf, String> {
        inside(&self.root, s)
    }
    fn show(&self, p: &Path) -> String {
        p.strip_prefix(&self.root).unwrap_or(p).display().to_string()
    }
}

/// Resolve a path and make sure it stays below the root, links included.
fn inside(root: &Path, s: &str) -> Result<PathBuf, String> {
    let outside = || format!("{s} is outside of {}", root.display());
    let p = Path::new(s);
    // Before anything is asked of the system, as that alone would reach another computer.
    if files::elsewhere(s, root) || p.components().any(|c| c == Component::ParentDir) {
        return Err(outside());
    }
    let p = root.join(p);
    let name = p.file_name().ok_or_else(outside)?;
    let dir = p.parent().ok_or_else(outside)?.canonicalize().map_err(|e| format!("{s}: {e}"))?;
    let full = match dir.join(name).canonicalize() {
        Ok(f) => f,
        // A link to nowhere would be followed when writing.
        Err(_) if dir.join(name).is_symlink() => return Err(outside()),
        Err(_) => dir.join(name),
    };
    if full.starts_with(root) { Ok(full) } else { Err(outside()) }
}

/// Programs introduce themselves as `claude-code` or `codex-mcp-client`; people know them by shorter names.
fn called(info: &Value) -> String {
    const KNOWN: [(&str, &str); 11] = [
        ("claude", "Claude"),
        ("codex", "Codex"),
        ("chatgpt", "ChatGPT"),
        ("openai", "ChatGPT"),
        ("gemini", "Gemini"),
        ("antigravity", "Antigravity"),
        ("copilot", "Copilot"),
        ("windsurf", "Windsurf"),
        ("cursor", "Cursor"),
        ("vscode", "VS Code"),
        ("visual studio code", "VS Code"),
    ];
    let given = |k: &str| info[k].as_str().map(|s| s.chars().filter(|c| !c.is_control()).take(24).collect::<String>().trim().to_string()).filter(|s| !s.is_empty());
    let name = given("name").unwrap_or_default().to_lowercase();
    match KNOWN.iter().find(|k| name.contains(k.0)) {
        Some(k) => k.1.into(),
        None if name == "zed" => "Zed".into(),
        None => given("title").or_else(|| given("name")).unwrap_or_default(),
    }
}

#[test]
fn names_of_programs() {
    let n = |s: &str| called(&json!({"name": s, "version": "1"}));
    let v = ["claude-code", "claude-ai", "codex-mcp-client", "gemini-cli-mcp-client", "cursor-vscode", "Visual Studio Code", "Zed", "my-agent"];
    assert_eq!(v.map(n), ["Claude", "Claude", "Codex", "Gemini", "Cursor", "VS Code", "Zed", "my-agent"]);
    assert_eq!(called(&json!({"name": "x1", "title": "Drafting\n helper"})), "Drafting helper");
    assert_eq!((called(&Value::Null), called(&json!({"name": "a".repeat(99)})).len()), (String::new(), 24));
}

enum What {
    All,
    Area(BBox),
    These(Vec<Id>),
}

/// A copy with the ids of the objects written on them.
fn with_ids(d: &Document, b: &BBox, pixel: f64) -> Document {
    let mut out = d.snapshot();
    let mut places: Vec<BBox> = vec![];
    let h = 11.0 * pixel;
    for (i, e) in d.iter().filter(|(i, e)| d.is_visible(*i, e) && d.bbox_of(&e.kind).intersects(b)).take(300) {
        // On the longest piece that can be seen; the middle of a room is not on its walls.
        let seen = |c: &Curve| b.contains(c.point(0.5));
        let c = match e.kind.curves().iter().filter(|c| seen(c)).max_by(|a, b| a.length().total_cmp(&b.length())) {
            Some(c) => c.point(0.5),
            None => d.bbox_of(&e.kind).center(),
        };
        let mut t = Text::new(c, h, format!("#{i}"));
        (t.halign, t.valign) = (HAlign::Center, VAlign::Middle);
        // Next to one that is already there.
        let mut at = BBox::of(t.corners());
        for _ in 0..12 {
            if !places.iter().any(|p| p.intersects(&at)) {
                break;
            }
            t.pos.y -= h * 1.3;
            at = BBox::of(t.corners());
        }
        places.push(at);
        out.insert(Entity { props: Props { color: Color::Aci(6), ..Props::default() }, kind: Kind::Text(t) });
    }
    out
}

/// The line, the reason, how it should look, and where to go on.
/// Told by the lines of a script; a loop may say much the same many times.
fn messages(ran: &Ran) -> Vec<String> {
    let mut by: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for (n, s) in &ran.said {
        let v = by.entry(*n).or_default();
        if !v.contains(&s.as_str()) {
            v.push(s);
        }
    }
    let few = |(n, v): (&usize, &Vec<&str>)| {
        let more = if v.len() > 3 { format!(" … {} more", v.len() - 3) } else { String::new() };
        format!("Line {n}: {}{more}", v[..v.len().min(3)].join(" / "))
    };
    by.iter().map(few).collect()
}

fn failure(f: &Failed, done: usize) -> String {
    let at = if f.at.is_empty() { String::new() } else { format!(" with {}", f.at.join(", ")) };
    let mut s = format!("Line {} failed{at}: {}\n{}", f.line, f.text, f.why);
    match f.command {
        Some(c) if matches!(c.name, "SYMBOL" | "CIRCUIT") && f.why.split_whitespace().last().is_some_and(|w| circuit::symbol(w).is_none()) => {
            let v = symbols_like(f.why.split_whitespace().last().unwrap_or_default());
            if !v.is_empty() {
                s += &format!("\nDid you mean: {}", v.iter().take(6).map(|s| format!("{} ({})", s.id, s.en)).collect::<Vec<_>>().join(", "));
            }
        }
        Some(c) => s += &format!("\nUsage: {} {}", c.name, c.usage),
        None if !f.unknown => {}
        None => {
            let word = f.text.split_whitespace().find(|w| !w.ends_with(':')).unwrap_or_default();
            let v = cmd::similar(word);
            if !v.is_empty() {
                s += &format!("\nDid you mean: {}", v.iter().map(|c| format!("{} {}", c.name, c.usage)).collect::<Vec<_>>().join(" / "));
            }
        }
    }
    s + &match done {
        0 => "\nNothing was changed.".to_string(),
        _ if f.from.is_some() => {
            let from = f.from.unwrap_or_default();
            format!("\nWhat comes before line {from} is done and kept ({}); nothing is left of the loop. Send from line {from} on again, corrected.", count(done, "command"))
        }
        _ => format!("\nWhat comes before it is done and kept ({}); send this line corrected and the rest.", count(done, "command")),
    }
}

fn symbols_like(q: &str) -> Vec<&'static Symbol> {
    let q = q.to_lowercase();
    let short = |s: &Symbol| s.id.to_lowercase().trim_start_matches("seq_").to_string();
    let has = |s: &Symbol| [s.id, s.en, s.ja, s.category.key()].iter().any(|t| t.to_lowercase().contains(&q));
    let v: Vec<&Symbol> = LIBRARY.iter().filter(|s| has(s)).collect();
    if !v.is_empty() || q.is_empty() {
        return v;
    }
    let mut v: Vec<(usize, &Symbol)> = LIBRARY.iter().map(|s| (cmd::distance(&short(s), &q), s)).filter(|x| x.0 <= 2 && x.0 < q.chars().count()).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// Commands that make sense without a window, but for those that do for a pick what LAYER and LAYOUT do for a name.
fn usable(c: &&Command) -> bool {
    use cmd::Group::*;
    let window = ["OPTIONS", "TAKEBACK", "UNDO", "REDO", "COPYCLIP", "CUTCLIP", "PASTECLIP", "SELECT", "SELECTSIMILAR", "SELECTINVERT", "LAYISO", "LAYUNISO", "LAYMCUR", "LAYOFF", "LAYFRZ", "LAYLCK", "LAYULK", "MODEL", "ISOLATEOBJECTS", "HIDEOBJECTS", "UNISOLATEOBJECTS", "COPYBASE", "CUTBASE", "PASTEORIG", "PASTEBLOCK", "SELECTALL", "CHECK", "AGAIN"];
    !matches!(c.group, File | View) && !window.contains(&c.name)
}

/// What few drawings need. The list of all commands gives only the names of these.
const RARE: &[&str] = &[
    "XLINE", "RAY", "DONUT", "REVCLOUD", "WIPEOUT", "BOUNDARY", "BREAKLINE",
    "PEDIT", "LENGTHEN", "REVERSE", "BLEND", "BREAKATPOINT", "EXTRIM", "ARRAYPATH", "NCOPY", "CHSPACE", "HATCHEDIT", "SETBYLAYER", "TEXTTOFRONT", "HATCHTOBACK", "OOPS",
    "SCALETEXT", "JUSTIFYTEXT", "TXT2MTXT", "TCASE", "TCOUNT", "TORIENT", "TEXTFIT",
    "DIMORDINATE", "DIMARC", "DIMSPACE", "DIMEDIT", "DIMTEDIT", "CENTERLINE", "TOLERANCE",
    "LAYON", "LAYTHW", "LAYMCH", "LAYCUR", "COPYTOLAYER", "LAYMRG", "LAYDEL", "LAYERP", "LAYERSTATE", "GROUP", "UNGROUP",
    "ATTDEF", "BLOCKREPLACE", "RENAME", "WBLOCK", "XATTACH", "IMAGEATTACH", "VPLAYER", "MEASUREGEOM", "MASSPROP", "COUNT", "COMPARE",
    "DIMSTYLE", "QDIM", "DIMBASELINE", "DRAWORDER", "OVERKILL", "QSELECT", "MEASURE", "DIVIDE", "BREAK", "MATCHPROP", "PENWIDTH", "LTSCALE", "INSUNITS", "PURGE", "ALIGN", "ARRANGE", "DISTRIBUTE", "CURSOR",
];

fn help(topic: &str) -> Answer {
    let topic = topic.trim();
    if topic.is_empty() {
        let v: Vec<String> = COMMANDS.iter().filter(usable).filter(|c| !RARE.contains(&c.name)).map(|c| format!("{} {}", c.name, c.usage)).collect();
        return Ok(text(format!("{}\nAlso, ask help for how: {}\nTopics: a command, a word (\"valve\", \"接点\"), \"symbols\" for all {} ids, \"symbols piping\" for one field.", v.join("\n"), RARE.join(" "), LIBRARY.len())));
    }
    let short = |s: &Symbol| s.id.strip_prefix("SEQ_").unwrap_or(s.id).to_string();
    let mut out: Vec<String> = vec![];
    for q in topic.split(',').map(str::trim).filter(|q| !q.is_empty()) {
        let low = q.to_lowercase();
        if let Some(field) = low.strip_prefix("symbols") {
            let field = field.trim();
            let of = shaku_symbols::Category::ALL.iter().filter(|c| field.is_empty() || c.key().to_lowercase().contains(field) || c.start().to_lowercase().contains(field));
            // What all names of a field begin with is said once.
            out.extend(of.map(|c| {
                let names: Vec<&str> = LIBRARY.iter().filter(|s| s.category == *c).map(|s| s.id.strip_prefix(c.start()).unwrap_or(s.id)).collect();
                let real = if *c == shaku_symbols::Category::Interior { "(real size; the point is the middle of the back, the front looks down) " } else { "" };
                format!("{} {real}{}…: {}", c.key(), c.start(), names.join(" "))
            }));
            continue;
        }
        let has = |c: &&Command| [c.name, c.label, c.group.name()].iter().chain(c.alias).any(|t| t.to_lowercase().contains(&low));
        let exact = cmd::find(q);
        let commands: Vec<&Command> = match exact {
            Some(c) => vec![c],
            None => COMMANDS.iter().filter(usable).filter(has).collect(),
        };
        out.extend(commands.iter().map(|c| format!("{} {} — {}", c.name, c.usage, c.label)));
        if let Some(c) = exact {
            if c.name == "CURSOR" {
                out.push(CURSOR.into());
            }
            continue;
        }
        let v = symbols_like(q);
        out.extend(v.iter().take(40).map(|s| {
            let pins: Vec<String> = s.parse().1.into_iter().map(say::at).collect();
            let tag = if s.prefix.is_empty() { String::new() } else { format!(" tag {}1", s.prefix) };
            format!("{} {} {}{tag} pins {}", short(s), s.en, s.ja, pins.join(" "))
        }));
        if v.len() > 40 {
            out.push(format!("… {} more symbols", v.len() - 40));
        }
        if commands.is_empty() && v.is_empty() {
            out.push(format!("Nothing about “{q}”."));
        }
    }
    Ok(text(out.join("\n")))
}

fn tools() -> Vec<Value> {
    let tool = |name: &str, about: &str, props: Value, required: &[&str], reads: bool| {
        let mut hints = json!({"readOnlyHint": reads, "openWorldHint": false});
        if !reads {
            hints["destructiveHint"] = matches!(name, "save" | "open").into();
        }
        json!({
            "name": name,
            "description": about,
            "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false},
            "annotations": hints,
        })
    };
    let s = |d: &str| json!({"type": "string", "description": d});
    let yes = |d: &str| json!({"type": "boolean", "description": d});
    let whole = |d: &str| json!({"type": "integer", "description": d});
    let what = "all (default), sheet, model, a layout by name, changed (last call), selected (by the user in the window), #12, #1-9, a tag, a label, or x0,y0 x1,y1";
    let size = whole("Longer side in pixels, default 900");
    vec![
        tool("draw", DRAW, json!({"commands": s("One per line"), "look": s("Also return a picture, as for `look`"), "size": whole("As for look")}), &["commands"], false),
        tool("look", "Picture of the drawing or a part of it.", json!({
            "what": s(what), "size": size, "ids": yes("Show the #ids"), "paper": yes("White background"),
        }), &[], true),
        tool("list", "Scale, sheet, layers, and the objects with ids and coordinates.", json!({
            "what": s("As for look"), "type": s("circle, text, dimension, insert (symbols) …"), "layer": {"type": "string"},
            "offset": whole("Skip so many"), "limit": whole("Default 100; 0 for the summary alone"),
        }), &[], true),
        tool("check", "All mistakes in the drawing, also those already told.", json!({}), &[], true),
        tool("help", "Commands with the order of their answers, and symbols with their pins.", json!({"topic": s("A command, a word in English or Japanese, or \"symbols\"; several with commas. Empty: all commands")}), &[], true),
        tool("open", "Open a .shaku, .jww (Jw_cad), .dxf or .dwg file, or an empty drawing.", json!({"path": s("Leave out for an empty drawing"), "discard": yes("Throw away unsaved changes")}), &[], false),
        tool("save", "Write .shaku, .jww, .dxf, .pdf, .svg or .png, as the extension says.", json!({
            "path": s("Several with commas. Default: the file at hand"), "overwrite": yes("Replace files you have not written yourself"),
            "r12": yes("Old DXF format for Jw_cad"), "dark": yes("Black background in pictures"),
        }), &[], false),
        tool("undo", "Take back the last draw call.", json!({"redo": yes("Do it again instead")}), &[], false),
    ]
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

#[test]
fn base64_pads() {
    assert_eq!([&b"M"[..], b"Ma", b"Man"].map(base64), ["TQ==", "TWE=", "TWFu"]);
}
