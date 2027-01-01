//! Scripts: one command per line, with names for values and with loops.
//!
//! ```text
//! w = 3640
//! FOR i IN 0..5: LINE {i*w},0 {i*w},9000
//! FOR x,name IN 0,LDK 3640,"Bed room":
//!   TEXT MC {x+w/2},4500 250 0 "{name}"
//! END
//! ```
use crate::io::Want;
use crate::vars::{self, Scope, Var};
use crate::*;

/// Commands and values one script may come to, loops counted out.
const STEPS: usize = 20_000;

/// How a script went.
#[derive(Clone, Debug, Default)]
pub struct Ran {
    /// Commands that did their work.
    pub lines: usize,
    pub failed: Option<Failed>,
    /// Messages, with the number of the line.
    pub said: Vec<(usize, String)>,
    /// The cursor was placed. What is around it is left to the caller: only the last place matters.
    pub placed: bool,
    /// Lines that should have changed the drawing and did not.
    pub idle: Vec<usize>,
    steps: usize,
}

#[derive(Clone, Debug)]
pub struct Failed {
    /// Counted from 1.
    pub line: usize,
    /// With the values filled in.
    pub text: String,
    pub why: String,
    pub command: Option<&'static Command>,
    /// There is no such command.
    pub unknown: bool,
    /// Where the outermost loop around it begins. All it had done is taken back.
    pub from: Option<usize>,
    /// Values of the loops at that moment, such as `i=3`.
    pub at: Vec<String>,
}

type Lines<'a> = [(usize, &'a str)];

/// The head of a loop. Without a command the colon may be missing.
struct For<'a> {
    names: Vec<&'a str>,
    items: &'a str,
    /// A command on the same line.
    body: &'a str,
}

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or_default()
}

fn is_for(s: &str) -> bool {
    first_word(s).eq_ignore_ascii_case("FOR")
}

fn head(line: &str) -> Option<For<'_>> {
    let rest = line.trim().get(3..)?;
    let at = rest.to_ascii_uppercase().find(" IN ")?;
    let names: Vec<&str> = rest[..at].split(',').map(str::trim).collect();
    if !names.iter().all(|n| vars::is_name(n)) {
        return None;
    }
    let rest = &rest[at + 4..];
    // The colon ends a word; there may be others in quotes and braces.
    let mut end = 0;
    for p in vars::parts(rest, |c| c == ':') {
        end += p.len();
        if rest[end..].starts_with(':') && rest[end + 1..].chars().next().is_none_or(char::is_whitespace) {
            return Some(For { names, items: rest[..end].trim(), body: rest[end + 1..].trim() });
        }
        end += 1;
    }
    Some(For { names, items: rest.trim(), body: "" })
}

impl Session {
    /// Runs one command per line: `LINE 0,0 100,0 100,50 C`. Words are inputs,
    /// `_` is Enter, quotes hold texts with spaces, `;` starts a comment, and `name:` in
    /// front labels what the line draws. The end of the line presses Enter as long as the
    /// command accepts it. Stops at the first error.
    pub fn run_lines(&mut self, text: &str) -> Ran {
        let lines: Vec<(usize, &str)> = text.lines().enumerate().map(|(n, l)| (n + 1, l.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with(';')).collect();
        let mut ran = Ran::default();
        if let Err(f) = self.block(&lines, &mut ran, 0) {
            ran.failed = Some(f);
        }
        ran
    }

    fn block(&mut self, lines: &Lines, ran: &mut Ran, depth: usize) -> Result<(), Failed> {
        let mut i = 0;
        while let Some(&(n, line)) = lines.get(i) {
            i += 1;
            let fail = |why: Msg| Failed { line: n, text: line.into(), why: why.to_string(), command: None, unknown: false, from: None, at: vec![] };
            ran.steps += 1;
            if ran.steps > STEPS {
                return Err(fail(m!("The script comes to more than {} steps", STEPS)));
            }
            if is_for(line) {
                let h = head(line).ok_or_else(|| fail(m!("Write loops as FOR i IN 0..9: or FOR x,name IN 0,A 500,B: with a command after the colon, or commands on the next lines and END")))?;
                let one = [(n, h.body)];
                let body = if h.body.is_empty() {
                    let from = i;
                    let mut open = 1;
                    while open > 0 {
                        let Some((_, l)) = lines.get(i) else { return Err(fail(m!("This loop has no END. A single command goes behind a colon: FOR i IN 0..9: CIRCLE …"))) };
                        open += (is_for(l) && head(l).is_none_or(|h| h.body.is_empty())) as usize;
                        open -= l.eq_ignore_ascii_case("END") as usize;
                        i += 1;
                    }
                    &lines[from..i - 1]
                } else {
                    &one[..]
                };
                if depth > 7 {
                    return Err(fail(m!("Too many loops inside each other")));
                }
                let items = self.items(&h).map_err(fail)?;
                if depth > 0 {
                    self.repeat(&h, &items, body, ran, depth)?;
                    continue;
                }
                // All of it or nothing: nobody could tell where to go on.
                let old = (ran.clone(), self.env.clone(), self.last_point, self.names.clone(), self.vars.clone(), self.previous.clone(), self.requests.len());
                let g = self.doc.group("FOR");
                let r = self.repeat(&h, &items, body, ran, depth);
                self.doc.end_group(g, r.is_ok());
                if let Err(mut f) = r {
                    let requests;
                    (*ran, self.env, self.last_point, self.names, self.vars, self.previous, requests) = old;
                    self.requests.truncate(requests);
                    self.tidy();
                    f.from = Some(n);
                    return Err(f);
                }
            } else if line.eq_ignore_ascii_case("END") {
                return Err(fail(m!("There is no loop to end here")));
            } else if let Some((name, value)) = vars::assignment(line) {
                let v = self.assigned(value).map_err(fail)?;
                self.vars.insert(name.into(), v);
            } else {
                let text = self.scope().fill(line).map_err(fail)?;
                self.line(n, &text, ran)?;
            }
        }
        Ok(())
    }

    fn scope(&self) -> Scope<'_> {
        Scope { doc: &self.doc, names: &self.names, vars: &self.vars, cursor: self.env.cursor }
    }

    fn assigned(&self, s: &str) -> Result<Var, Msg> {
        let s = self.scope().fill(s)?;
        match (s.starts_with('"'), &split(&s)[..]) {
            (true, [one]) => Ok(Var::Text(one.clone())),
            (true, _) => Err(m!("Not a calculation: {}", s)),
            _ => self.scope().value(&s),
        }
    }

    /// The values of each turn.
    fn items(&self, h: &For) -> Result<Vec<Vec<Var>>, Msg> {
        let scope = self.scope();
        let text = scope.fill(h.items)?;
        let one = |s: &str| match s.strip_prefix('"') {
            Some(_) => Var::Text(split(s).concat()),
            // Tags and other words need no quotes.
            None => scope.value(s).unwrap_or_else(|_| Var::Text(s.into())),
        };
        let mut out = vec![];
        for w in vars::parts(&text, char::is_whitespace).into_iter().filter(|w| !w.is_empty()) {
            if let [_] = h.names[..] {
                let w = w.strip_suffix(',').unwrap_or(w);
                let ends: Vec<&str> = if w.starts_with('"') { vec![w] } else { w.split("..").collect() };
                if let [a, b] | [a, b, _] = ends[..] {
                    let n = |s: &str| match scope.value(s)? {
                        Var::Num(n) => Ok(n),
                        v => Err(m!("{} is “{}”, not a number", s, v)),
                    };
                    let (a, b, step) = (n(a)?, n(b)?, ends.get(2).map_or(Ok(1.0), |s| n(s))?);
                    let turns = (b - a) / step;
                    if step == 0.0 || turns > STEPS as f64 {
                        return Err(m!("The script comes to more than {} steps", STEPS));
                    }
                    // The last one may be off by a rounding error.
                    out.extend((0..=(turns + 1e-6).floor() as i64).map(|i| vec![Var::Num(a + i as f64 * step)]));
                } else {
                    // Two with a comma are a point, more of them can only be a list.
                    let v = vars::parts(w, |c| c == ',');
                    let v = if v.len() > 2 { v } else { vec![w] };
                    out.extend(v.into_iter().map(|s| vec![one(s)]));
                }
            } else {
                let v: Vec<Var> = vars::parts(w, |c| c == ',').into_iter().map(one).collect();
                if v.len() != h.names.len() {
                    return Err(m!("{} should be {} values with commas between them and no blanks", w, h.names.len()));
                }
                out.push(v);
            }
        }
        Ok(out)
    }

    fn repeat(&mut self, h: &For, items: &[Vec<Var>], body: &Lines, ran: &mut Ran, depth: usize) -> Result<(), Failed> {
        for item in items {
            for (n, v) in h.names.iter().zip(item) {
                self.vars.insert(n.to_string(), v.clone());
            }
            self.block(body, ran, depth + 1).map_err(|mut f| {
                f.at.splice(0..0, h.names.iter().zip(item).map(|(n, v)| format!("{n}={v}")));
                f
            })?;
        }
        Ok(())
    }

    fn line(&mut self, n: usize, line: &str, ran: &mut Ran) -> Result<(), Failed> {
        self.cancel();
        // What a line does must not depend on what the last one left selected; that is still there as P.
        if !self.selection.is_empty() {
            self.previous = std::mem::take(&mut self.selection);
        }
        let mut words = split(line);
        let label = words.first().and_then(|w| w.strip_suffix(':')).filter(|l| !l.is_empty()).map(String::from);
        if label.is_some() {
            words.remove(0);
        }
        let (seen, last, revision) = (self.log.len(), self.doc.newest(), self.doc.revision());
        let command = words.first().and_then(|w| find(&input::normalize(w)));
        let done = self.run_words(&words);
        self.cancel();
        if let Err(why) = done {
            return Err(Failed { line: n, text: line.into(), why, command, unknown: command.is_none(), from: None, at: vec![] });
        }
        ran.lines += 1;
        if command.is_some_and(|c| c.name == "CURSOR") {
            ran.placed = true;
        } else {
            ran.said.extend(self.log[seen..].iter().filter_map(|l| if let Line::Info(s) = l { Some((n, s.clone())) } else { None }));
        }
        let draws = |c: &Command| matches!(c.group, Group::Draw | Group::Modify | Group::Annotate | Group::Schematic);
        if self.doc.revision() == revision && command.is_some_and(draws) {
            ran.idle.push(n);
        }
        if let Some(l) = label {
            self.names.insert(l, self.doc.ids().rev().take_while(|i| *i > last).collect());
        }
        Ok(())
    }

    fn run_words(&mut self, words: &[String]) -> Result<(), String> {
        let seen = self.log.len();
        let fail = |s: &Session| s.log[seen..].iter().find_map(|l| if let Line::Error(e) = l { Some(e.clone()) } else { None }).map_or(Ok(()), Err);
        for (i, w) in words.iter().enumerate() {
            if i > 0 && self.active.is_none() {
                return Err(m!("The command ended before “{}”", w).to_string());
            }
            if i > 0 && self.ask().is_some_and(|a| a.want == Want::Text) && w == "_" {
                self.enter();
            } else if i == 0 {
                match find(&input::normalize(w)) {
                    Some(c) => self.start(c),
                    None => self.error(m!("Unknown command: {}", w)),
                }
            } else {
                self.submit(w);
            }
            fail(self)?;
        }
        for _ in 0..20 {
            match self.ask() {
                Some(a) if a.enter || a.want == Want::Select => self.enter(),
                Some(_) => return Err(m!("Incomplete, still asking: {}", self.prompt()).to_string()),
                None => break,
            }
            fail(self)?;
        }
        Ok(())
    }

    /// The same, with the first error as a message that names the line.
    pub fn script(&mut self, text: &str) -> Result<(), String> {
        match self.run_lines(text).failed {
            Some(f) if f.at.is_empty() => Err(m!("Line {}: {}: {}", f.line, f.text, f.why).to_string()),
            Some(f) => Err(m!("Line {} with {}: {}: {}", f.line, f.at.join(", "), f.text, f.why).to_string()),
            None => Ok(()),
        }
    }

    /// A script as one undo step. Lines before a mistake stay, so that only the rest has to be sent again.
    pub fn script_kept(&mut self, label: &str, text: &str) -> Ran {
        self.cancel();
        let g = self.doc.group(label);
        let r = self.run_lines(text);
        self.doc.end_group(g, true);
        self.done = None;
        self.tidy();
        r
    }

    /// A script as one undo step, or nothing at all if a line fails.
    pub fn script_atomic(&mut self, label: &str, text: &str) -> Result<(), String> {
        self.cancel();
        let (env, last) = (self.env.clone(), self.last_point);
        let g = self.doc.group(label);
        let r = self.script(text);
        self.doc.end_group(g, r.is_ok());
        self.done = None;
        if r.is_err() {
            (self.env, self.last_point) = (env, last);
            self.requests.clear();
        }
        self.tidy();
        r
    }
}

/// Words separated by blanks; `"…"` keeps blanks, `\n` in quotes breaks the line.
pub fn split(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut w = String::new();
        if c == '"' {
            while let Some(c) = it.next() {
                match (c, it.peek()) {
                    ('"', _) => break,
                    ('\\', Some('n')) => {
                        it.next();
                        w.push('\n');
                    }
                    ('\\', Some('"' | '\\')) => w.extend(it.next()),
                    _ => w.push(c),
                }
            }
        } else {
            w.push(c);
            while let Some(c) = it.next_if(|c| !c.is_whitespace()) {
                w.push(c);
            }
        }
        out.push(w);
    }
    out
}

