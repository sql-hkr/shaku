//! Changing an answer of the command that ran last. It runs again from where
//! it started, with everything else as it was, and stays one undo step.
use crate::again::Again;
use crate::io::{Ask, Input, Io, Stop};
use crate::{Env, Group, Msg, Rubber, Session, Want, input, m};
use shaku_core::*;

/// A finished command with all it needs to run again.
pub(crate) struct Done {
    pub cmd: &'static crate::Command,
    pub inputs: Vec<Input>,
    pub asks: Vec<Ask>,
    /// Where the objects were that it was used on.
    pub over: BBox,
    /// Settings, last point and pick radius it started with.
    pub env: Env,
    pub last: Option<Vec2>,
    pub radius: f64,
    /// The drawing as it left it.
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Point(Vec2),
    /// Distance and direction in degrees from the point before.
    Polar(f64, f64),
    /// Width and height from the first corner.
    Size(Vec2),
    Text(String),
    Yes(bool),
}

#[derive(Clone, Debug)]
pub struct Answer {
    /// Which of the inputs it is.
    pub index: usize,
    pub msg: Msg,
    pub value: Value,
}

impl Done {
    /// Commands that draw or change objects; settings have places of their own.
    pub fn wanted(cmd: &crate::Command) -> bool {
        matches!(cmd.group, Group::Draw | Group::Modify | Group::Annotate | Group::Schematic) || matches!(cmd.name, "INSERT" | "PASTECLIP")
    }

    /// For `AGAIN`, if it is something to do to objects or places. Defaults that were taken become answers, as they may have changed by then.
    pub fn again(&self) -> Option<Again> {
        let on_objects = self.inputs.iter().any(|i| matches!(i, Input::Ids(_)));
        let given = |i: usize| match self.inputs[i] {
            // The base point may move with other objects, and the displacement must not.
            Input::Enter if self.asks.get(i).is_some_and(|a| a.aloud) => self.asks[i].base.map_or(Input::Enter, |b| Input::Point(b * 2.0)),
            Input::Enter => self.value(i).and_then(|v| self.input(i, v)).unwrap_or(Input::Enter),
            ref v => v.clone(),
        };
        (Done::wanted(self.cmd) || on_objects).then(|| Again { cmd: self.cmd, inputs: (0..self.inputs.len()).map(given).collect(), over: self.over })
    }

    fn value(&self, i: usize) -> Option<Value> {
        let ask = self.asks.get(i)?;
        let number = |s: &str| input::number(s).map(Value::Num);
        Some(match (&self.inputs[i], ask.want) {
            (Input::Num(n), _) => Value::Num(*n),
            (Input::Text(s), _) => Value::Text(s.clone()),
            (Input::Point(p), Want::Num | Want::Angle) if ask.base.is_some() => {
                let d = *p - ask.base?;
                Value::Num(if ask.want == Want::Angle { geom::norm_angle(d.angle()).to_degrees() } else { d.len() })
            }
            (Input::Point(p), _) => match (ask.base, ask.rubber) {
                (Some(b), Rubber::Rect | Rubber::None) => Value::Size(*p - b),
                (Some(b), Rubber::Line) => Value::Polar(p.dist(b), geom::norm_angle((*p - b).angle()).to_degrees()),
                _ => Value::Point(*p),
            },
            (Input::Key(k), Want::Key) if is_yes_no(ask) => Value::Yes(*k == "Y"),
            // Enter took the default.
            (Input::Enter, Want::Num | Want::Angle) => number(ask.default.as_deref()?)?,
            (Input::Enter, Want::Text) => Value::Text(ask.default.clone()?),
            (Input::Enter, Want::Key) if is_yes_no(ask) => Value::Yes(ask.default.as_deref() == Some("Y")),
            _ => return None,
        })
    }

    fn input(&self, i: usize, v: Value) -> Option<Input> {
        let base = self.asks.get(i)?.base.unwrap_or_default();
        Some(match v {
            Value::Num(n) => Input::Num(n),
            Value::Point(p) => Input::Point(p),
            Value::Polar(d, a) => Input::Point(base + Vec2::polar(a.to_radians(), d)),
            Value::Size(d) => Input::Point(base + d),
            Value::Text(s) => Input::Text(s),
            Value::Yes(y) => Input::Key(if y { "Y" } else { "N" }),
        })
    }
}

fn is_yes_no(a: &Ask) -> bool {
    let k = &a.keys;
    matches!(k[..], [("Y", _), ("N", _)])
}

impl Session {
    /// The last command and its answers, as long as the drawing is the way it left it.
    pub fn adjustable(&self) -> Option<(&'static crate::Command, Vec<Answer>)> {
        let d = self.done.as_ref().filter(|d| self.command().is_none() && d.revision == self.doc.revision())?;
        let v: Vec<Answer> = (0..d.inputs.len()).filter_map(|i| Some(Answer { index: i, msg: d.asks.get(i)?.msg.clone(), value: d.value(i)? })).collect();
        (!v.is_empty()).then_some((d.cmd, v))
    }

    /// Give another answer. If the command cannot do anything with it, all stays as it was.
    pub fn adjust(&mut self, index: usize, v: Value) -> bool {
        if self.adjustable().is_none() {
            return false;
        }
        let Some(mut done) = self.done.take() else { return false };
        let Some(input) = done.input(index, v) else {
            self.done = Some(done);
            return false;
        };
        let old = std::mem::replace(&mut done.inputs[index], input);
        let Some(taken) = self.doc.take_back() else { return false };
        let mut env = done.env.clone();
        self.doc.begin(done.cmd.name);
        let mut io = Io::new(&mut self.doc, &mut env, &done.inputs, done.last, done.radius);
        let r = (done.cmd.run)(&mut io);
        let (asks, select, keep, last) = (io.asked, io.select, io.keep, io.last);
        let failed = match r {
            Err(Stop::Fail(m)) => Some(m),
            Err(Stop::Need) if !keep => Some(m!("The command needs more answers for that")),
            _ if self.doc.commit() => None,
            _ => Some(m!("That would change nothing")),
        };
        if let Some(m) = failed {
            self.doc.put_back(taken);
            done.inputs[index] = old;
            self.done = Some(done);
            self.error(m);
            return false;
        }
        // Switches such as object snap may have been used since.
        let now = &self.env;
        (env.osnap, env.snaps, env.ortho, env.polar) = (now.osnap, now.snaps, now.ortho, now.polar);
        (env.grid, env.grid_snap, env.grid_step, env.tracking) = (now.grid, now.grid_snap, now.grid_step, now.tracking);
        self.env = env;
        self.last_point = last;
        self.selection = select.unwrap_or_default().into_iter().collect();
        done.asks = asks;
        done.revision = self.doc.revision();
        self.env.again = done.again().map(Into::into);
        self.done = Some(done);
        self.tidy();
        self.left = self.selection.clone();
        true
    }
}
