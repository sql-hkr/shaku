//! Profiler for debugging: where the time goes.
//!
//! ```
//! # use shaku_core::prof;
//! let _p = prof::span("scene"); // until the end of the block
//! ```
//!
//! While it is off, which it normally is, a span costs one look at a flag.
//! While it is on, finished spans go into a ring of fixed size; the window
//! ([`tree`]) and the trace file ([`trace`]) are both made from that.
use std::cell::Cell;
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

/// Span around one frame of the window.
pub const FRAME: &str = "frame";

/// Spans kept, about 40 bytes each. The oldest make room.
const ROOM: usize = 1 << 16;

static ON: AtomicBool = AtomicBool::new(false);
static RING: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static EPOCH: OnceLock<Instant> = OnceLock::new();
static THREADS: AtomicU32 = AtomicU32::new(1);

thread_local! {
    static THREAD: u32 = THREADS.fetch_add(1, Relaxed);
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// A finished span. Times are nanoseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: &'static str,
    pub thread: u32,
    pub depth: u32,
    pub start: u64,
    pub time: u64,
}

#[must_use = "measures until it is dropped, so give it a name such as _p"]
pub struct Span(Option<(&'static str, Instant)>);

#[inline]
pub fn span(name: &'static str) -> Span {
    if !ON.load(Relaxed) {
        return Span(None);
    }
    DEPTH.set(DEPTH.get() + 1);
    Span(Some((name, Instant::now())))
}

impl Drop for Span {
    #[inline]
    fn drop(&mut self) {
        if let Some((name, from)) = self.0 {
            finish(name, from);
        }
    }
}

fn finish(name: &'static str, from: Instant) {
    let time = from.elapsed().as_nanos() as u64;
    let depth = DEPTH.get() - 1;
    DEPTH.set(depth);
    let start = EPOCH.get().map_or(0, |e| from.duration_since(*e).as_nanos() as u64);
    let mut r = ring();
    if r.len() == ROOM {
        r.pop_front();
    }
    r.push_back(Event { name, thread: THREAD.with(|t| *t), depth, start, time });
}

fn ring() -> MutexGuard<'static, VecDeque<Event>> {
    RING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Start with an empty ring, or stop and keep what there is.
pub fn set(on: bool) {
    if on && !ON.load(Relaxed) {
        EPOCH.get_or_init(Instant::now);
        ring().clear();
    }
    ON.store(on, Relaxed);
}

pub fn events() -> Vec<Event> {
    ring().iter().cloned().collect()
}

/// Everything during the last `n` complete frames.
pub fn frames(n: usize) -> Vec<Event> {
    let r = ring();
    let mut seen = 0;
    let mut v: Vec<Event> = r
        .iter()
        .rev()
        .skip_while(|e| e.name != FRAME)
        .take_while(|e| {
            seen += (e.name == FRAME) as usize;
            seen <= n
        })
        .cloned()
        .collect();
    v.reverse();
    v
}

/// All spans of one name in one place, added up.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub name: &'static str,
    pub depth: usize,
    pub count: usize,
    pub total: u64,
    pub max: u64,
}

/// What was called from where, in the order it first happened.
pub fn tree(mut events: Vec<Event>) -> Vec<Row> {
    // Spans arrive when they end, inner ones first.
    events.sort_by_key(|e| (e.thread, e.start, e.depth));
    let mut rows: Vec<Row> = vec![];
    let mut children: Vec<Vec<usize>> = vec![vec![]];
    let mut path: Vec<usize> = vec![];
    for e in events {
        path.truncate(e.depth as usize);
        // Place 0 is the root, row i has place i + 1.
        let parent = path.last().map_or(0, |i| i + 1);
        let at = children[parent].iter().copied().find(|i| rows[*i].name == e.name).unwrap_or_else(|| {
            rows.push(Row { name: e.name, depth: path.len(), count: 0, total: 0, max: 0 });
            children[parent].push(rows.len() - 1);
            children.push(vec![]);
            rows.len() - 1
        });
        let r = &mut rows[at];
        (r.count, r.total, r.max) = (r.count + 1, r.total + e.time, r.max.max(e.time));
        path.push(at);
    }
    let mut out = vec![];
    let mut todo: Vec<usize> = children[0].iter().rev().copied().collect();
    while let Some(i) = todo.pop() {
        out.push(rows[i].clone());
        todo.extend(children[i + 1].iter().rev());
    }
    out
}

/// The tree as text.
pub fn table() -> String {
    let ms = |ns: u64| ns as f64 / 1e6;
    let mut s = format!("{:<32}{:>8}{:>12}{:>12}{:>12}\n", "", "calls", "total ms", "mean ms", "max ms");
    let events = events();
    let full = events.len() == ROOM;
    for r in tree(events) {
        let name = format!("{:w$}{}", "", r.name, w = r.depth * 2);
        let _ = writeln!(s, "{name:<32}{:>8}{:>12.3}{:>12.3}{:>12.3}", r.count, ms(r.total), ms(r.total) / r.count as f64, ms(r.max));
    }
    if full {
        let _ = writeln!(s, "Only the last {ROOM} spans were kept.");
    }
    s
}

/// All spans in the trace format of Chrome, for ui.perfetto.dev or chrome://tracing.
pub fn trace() -> String {
    let mut s = String::from("{\"traceEvents\":[");
    for (i, e) in events().iter().enumerate() {
        let comma = if i > 0 { "," } else { "" };
        let us = |ns: u64| ns as f64 / 1e3;
        let _ = write!(s, "{comma}\n{{\"name\":{:?},\"ph\":\"X\",\"pid\":1,\"tid\":{},\"ts\":{},\"dur\":{}}}", e.name, e.thread, us(e.start), us(e.time));
    }
    s + "\n]}\n"
}
