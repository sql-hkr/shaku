//! The conversation between a command and its user.
//!
//! A command is a plain function that asks for what it needs. It is run from
//! the start with all inputs so far each time a new one arrives; when it asks
//! for more than there is, it stops with [`Stop::Need`]. Taking back an input,
//! previews that follow the cursor and scripts all fall out of this.
use crate::{Env, Request, i18n::Msg, input, m};
use shaku_core::*;

pub enum Stop {
    /// Waiting for input.
    Need,
    Fail(Msg),
}

pub type Res<T = ()> = Result<T, Stop>;

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Point(Vec2),
    Num(f64),
    Text(String),
    Key(&'static str),
    Pick(Id, Vec2),
    Ids(Vec<Id>),
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Point,
    /// A length; two points or the distance from the base will do.
    Num,
    /// Degrees typed, or a direction pointed at.
    Angle,
    Text,
    Pick,
    Select,
    Key,
}

/// Shape shown between the base point and the cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rubber {
    #[default]
    Line,
    Rect,
    None,
}

#[derive(Clone, Debug)]
pub struct Ask {
    pub want: Want,
    pub msg: Msg,
    /// Typed short form and English label.
    pub keys: Vec<(&'static str, &'static str)>,
    /// Accepted as well, but not offered: what belongs to the next question.
    pub quiet: &'static [&'static str],
    pub default: Option<String>,
    pub enter: bool,
    /// Enter does something here instead of ending it, so the end of a line in a script does not count as one.
    pub aloud: bool,
    pub undo: bool,
    pub base: Option<Vec2>,
    pub rubber: Rubber,
    pub filter: fn(&Entity) -> bool,
    /// Locked layers may be picked too.
    pub locked: bool,
    /// An object that passes the filter is as good as a point.
    pub object: bool,
    /// Follow the cursor with a preview.
    pub live: bool,
}

pub struct Io<'a> {
    pub doc: &'a mut Document,
    pub env: &'a mut Env,
    pub(crate) inputs: &'a [Input],
    pub(crate) at: usize,
    pub(crate) ask: Option<Ask>,
    /// The questions the inputs answered.
    pub(crate) asked: Vec<Ask>,
    pub(crate) said: Vec<Msg>,
    pub(crate) requests: Vec<Request>,
    pub(crate) keep: bool,
    pub(crate) select: Option<Vec<Id>>,
    /// To choose them was the purpose, so that the next command takes them.
    pub(crate) chosen: bool,
    pub(crate) last: Option<Vec2>,
    /// What `AGAIN` has run.
    pub(crate) inside: Option<crate::again::Inside>,
    /// Size of the pick box in drawing units.
    pub aperture: f64,
    /// Running only to show what would happen.
    pub preview: bool,
}

pub struct Asking<'i, 'a> {
    io: &'i mut Io<'a>,
    ask: Ask,
}

impl<'a> Io<'a> {
    pub(crate) fn new(doc: &'a mut Document, env: &'a mut Env, inputs: &'a [Input], last: Option<Vec2>, aperture: f64) -> Io<'a> {
        Io {
            doc,
            env,
            inputs,
            at: 0,
            ask: None,
            asked: vec![],
            said: vec![],
            requests: vec![],
            keep: false,
            select: None,
            chosen: false,
            last,
            inside: None,
            aperture,
            preview: false,
        }
    }

    pub fn ask<'i>(&'i mut self, want: Want, msg: Msg) -> Asking<'i, 'a> {
        let ask = Ask {
            want,
            msg,
            keys: vec![],
            quiet: &[],
            default: None,
            enter: false,
            aloud: false,
            undo: false,
            base: None,
            rubber: Rubber::Line,
            filter: |_| true,
            locked: false,
            object: false,
            live: true,
        };
        Asking { io: self, ask }
    }

    pub fn say(&mut self, m: Msg) {
        self.said.push(m);
    }
    pub fn request(&mut self, r: Request) {
        self.requests.push(r);
    }
    /// What has been drawn so far stays, even if the command is cancelled.
    pub fn keep(&mut self) {
        self.keep = true;
    }
    /// Selection after the command.
    pub fn leave_selected(&mut self, ids: Vec<Id>) {
        self.select = Some(ids);
    }
    pub fn last_point(&self) -> Option<Vec2> {
        self.last
    }

    // ---- shorthands -------------------------------------------------------

    pub fn point(&mut self, msg: Msg) -> Res<Vec2> {
        self.ask(Want::Point, msg).point()
    }
    pub fn point_from(&mut self, msg: Msg, base: Vec2) -> Res<Vec2> {
        self.ask(Want::Point, msg).base(base).point()
    }
    /// Where things go from `base`. As in AutoCAD, Enter takes the base point itself for the displacement.
    pub fn target<'i>(&'i mut self, base: Vec2) -> Asking<'i, 'a> {
        let mut a = self.ask(Want::Point, m!("Specify target point (Enter: by the coordinates of the base point)")).base(base).enter();
        a.ask.aloud = true;
        a
    }
    pub fn displacement(&mut self, base: Vec2) -> Res<Vec2> {
        Ok(if let Input::Point(p) = self.target(base).get()? { p - base } else { base })
    }
    pub fn num(&mut self, msg: Msg, default: f64) -> Res<f64> {
        self.ask(Want::Num, msg).default(input::fmt(default)).num(default)
    }
    /// Radians.
    pub fn angle(&mut self, msg: Msg, default: f64, base: Option<Vec2>) -> Res<f64> {
        let mut a = self.ask(Want::Angle, msg).default(input::fmt(default.to_degrees()));
        a.ask.base = base;
        a.angle(default)
    }
    /// Empty unless `default` is given.
    pub fn text(&mut self, msg: Msg, default: &str) -> Res<String> {
        let mut a = self.ask(Want::Text, msg);
        if !default.is_empty() {
            a = a.default(default.into());
        }
        a.ask.enter = true;
        Ok(match a.get()? {
            Input::Text(s) => s,
            _ => default.into(),
        })
    }
    /// At least one object on an unlocked layer.
    pub fn select(&mut self, msg: Msg) -> Res<Vec<Id>> {
        match self.ask(Want::Select, msg).get()? {
            Input::Ids(v) if !v.is_empty() => Ok(v),
            _ => Err(Stop::Fail(m!("Nothing selected"))),
        }
    }
    pub fn yes(&mut self, msg: Msg, default: bool) -> Res<bool> {
        let a = self.ask(Want::Key, msg).key("Y", "Yes").key("N", "No").default(if default { "Y" } else { "N" }.into());
        Ok(match a.get()? {
            Input::Key(k) => k == "Y",
            _ => default,
        })
    }

    fn next(&mut self, ask: Ask) -> Res<Input> {
        match self.inputs.get(self.at) {
            Some(i) => {
                self.at += 1;
                if let Input::Point(p) | Input::Pick(_, p) = i {
                    self.last = Some(*p);
                }
                // `AGAIN` has answers from before the layer was locked.
                if let (Input::Pick(id, _), false) = (i, ask.locked)
                    && self.doc.get(*id).is_some_and(|e| self.doc.tables().layer(e.props.layer).locked)
                {
                    return Err(Stop::Fail(m!("The selected objects are on locked layers")));
                }
                if !self.preview {
                    self.asked.push(ask);
                }
                Ok(i.clone())
            }
            None => {
                self.ask = Some(ask);
                Err(Stop::Need)
            }
        }
    }
}

impl Asking<'_, '_> {
    /// `short` is what gets typed, `label` the English word shown (and accepted).
    pub fn key(mut self, short: &'static str, label: &'static str) -> Self {
        self.ask.keys.push((short, label));
        self
    }
    pub fn quiet(mut self, k: &'static [&'static str]) -> Self {
        self.ask.quiet = k;
        self
    }
    pub fn key_if(self, on: bool, short: &'static str, label: &'static str) -> Self {
        if on { self.key(short, label) } else { self }
    }
    pub fn base(mut self, p: Vec2) -> Self {
        self.ask.base = Some(p);
        self
    }
    pub fn rubber(mut self, r: Rubber) -> Self {
        self.ask.rubber = r;
        self
    }
    /// Enter is an answer.
    pub fn enter(mut self) -> Self {
        self.ask.enter = true;
        self
    }
    pub fn default(mut self, s: String) -> Self {
        self.ask.default = Some(s);
        self.ask.enter = true;
        self
    }
    /// `U` takes back the previous input.
    pub fn undo(mut self) -> Self {
        self.ask.undo = true;
        self
    }
    pub fn filter(mut self, f: fn(&Entity) -> bool) -> Self {
        self.ask.filter = f;
        self
    }
    /// A point, or an object that passes: pointing at one picks it, except at its ends.
    pub fn or_object(mut self, f: fn(&Entity) -> bool) -> Self {
        (self.ask.filter, self.ask.object, self.ask.locked) = (f, true, true);
        self
    }
    pub fn locked(mut self) -> Self {
        self.ask.locked = true;
        self
    }
    pub fn still(mut self) -> Self {
        self.ask.live = false;
        self
    }

    pub fn get(self) -> Res<Input> {
        self.io.next(self.ask)
    }
    pub fn point(self) -> Res<Vec2> {
        match self.get()? {
            Input::Point(p) => Ok(p),
            _ => Err(Stop::Fail(m!("A point is required"))),
        }
    }
    pub fn pick(self) -> Res<(Id, Vec2)> {
        match self.get()? {
            Input::Pick(i, p) => Ok((i, p)),
            _ => Err(Stop::Fail(m!("Nothing selected"))),
        }
    }
    /// The answer with lengths given by points turned into numbers.
    pub fn measure(self) -> Res<Input> {
        let base = self.ask.base;
        let angle = self.ask.want == Want::Angle;
        let io = self.io;
        let Input::Point(p) = io.next(self.ask)? else {
            return Ok(io.inputs[io.at - 1].clone());
        };
        let (a, b) = match base {
            Some(b) => (b, p),
            None => (p, io.ask(Want::Point, m!("Specify second point")).base(p).point()?),
        };
        Ok(Input::Num(if angle { (b - a).angle().to_degrees() } else { a.dist(b) }))
    }
    pub fn num(self, default: f64) -> Res<f64> {
        Ok(match self.measure()? {
            Input::Num(n) => n,
            _ => default,
        })
    }
    /// Radians in, radians out.
    pub fn angle(self, default: f64) -> Res<f64> {
        Ok(match self.measure()? {
            Input::Num(n) => n.to_radians(),
            _ => default,
        })
    }
}
