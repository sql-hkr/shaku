//! Sequence circuits from a line of text per rung: `PB_B:PB0 (PB_A:PB1 | A:MC1) COIL:MC1`.
//!
//! Devices follow each other from the left rail to the right one, `( … | … )` puts branches
//! side by side, and the last device, the load, stands at the right rail.
use crate::schematic::place;
use crate::*;

#[derive(Debug)]
pub enum Trouble {
    /// What was expected, and where in the text.
    Syntax(usize),
    Unknown(String),
    /// Not a device with a connection on the left and one on the right.
    Ends(&'static str),
    /// Paper millimetres.
    Narrow(f64),
}

enum Node {
    Dev { sym: &'static Symbol, left: f64, right: f64, tag: String, value: String },
    Series(Vec<Node>),
    Branches(Vec<Node>),
}

/// Paper millimetres: wire on each side of a device, from a post to its branches, between rows.
const LEAD: f64 = 7.5;
const POST: f64 = 2.5;
const ROW: f64 = 15.0;
const GAP: f64 = 5.0;

/// A symbol by its id, `SEQ_` may be left out.
pub fn symbol(id: &str) -> Option<&'static Symbol> {
    let id = id.to_uppercase();
    get(&id).or_else(|| get(&format!("SEQ_{id}")))
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        let rest = &self.s[self.at..];
        self.at += rest.len() - rest.trim_start().len();
        self.s[self.at..].chars().next()
    }
    fn series(&mut self, depth: u32) -> Result<Node, Trouble> {
        let mut v = vec![];
        loop {
            match self.peek() {
                None | Some('|' | ')') => break,
                Some('(') if depth < 20 => {
                    self.at += 1;
                    let mut b = vec![self.series(depth + 1)?];
                    while self.peek() == Some('|') {
                        self.at += 1;
                        b.push(self.series(depth + 1)?);
                    }
                    if self.peek() != Some(')') {
                        return Err(Trouble::Syntax(self.at));
                    }
                    self.at += 1;
                    v.push(if b.len() == 1 { b.remove(0) } else { Node::Branches(b) });
                }
                Some('(') => return Err(Trouble::Syntax(self.at)),
                Some(_) => v.push(self.device()?),
            }
        }
        if v.is_empty() { Err(Trouble::Syntax(self.at)) } else { Ok(Node::Series(v)) }
    }
    fn device(&mut self) -> Result<Node, Trouble> {
        let rest = &self.s[self.at..];
        let word = &rest[..rest.find(|c: char| c.is_whitespace() || "()|".contains(c)).unwrap_or(rest.len())];
        self.at += word.len();
        let (id, more) = word.split_once(':').unwrap_or((word, ""));
        let (tag, value) = more.split_once('=').unwrap_or((more, ""));
        let sym = symbol(id).ok_or_else(|| Trouble::Unknown(id.into()))?;
        let mut x: Vec<f64> = sym.parse().1.iter().filter(|p| p.y == 0.0).map(|p| p.x).collect();
        x.sort_by(f64::total_cmp);
        match x[..] {
            [left, .., right] => Ok(Node::Dev { sym, left, right, tag: tag.into(), value: value.into() }),
            _ => Err(Trouble::Ends(sym.id)),
        }
    }
}

impl Node {
    fn width(&self) -> f64 {
        match self {
            Node::Dev { left, right, .. } => right - left + 2.0 * LEAD,
            Node::Series(v) => v.iter().map(Node::width).sum(),
            Node::Branches(v) => v.iter().map(Node::width).fold(0.0, f64::max) + 2.0 * POST,
        }
    }
    /// Begins or ends with branches, so that they can share the post of what is around.
    fn branches_at(&self, end: bool) -> bool {
        match self {
            Node::Dev { .. } => false,
            Node::Series(v) => if end { v.last() } else { v.first() }.is_some_and(|n| n.branches_at(end)),
            Node::Branches(_) => true,
        }
    }
    fn rows(&self) -> usize {
        match self {
            Node::Dev { .. } => 1,
            Node::Series(v) => v.iter().map(Node::rows).max().unwrap_or(1),
            Node::Branches(v) => v.iter().map(Node::rows).sum(),
        }
    }
}

struct Pen<'a> {
    doc: &'a mut Document,
    /// Upper left corner and drawing units per paper millimetre.
    at: Vec2,
    k: f64,
    wire: LayerId,
    /// Wires across, and upright ones: position, bottom and top. Drawn at the end, joined.
    level: Vec<(Vec2, Vec2)>,
    posts: Vec<(f64, f64, f64)>,
}

impl Pen<'_> {
    fn p(&self, x: f64, y: f64) -> Vec2 {
        self.at + vec2(x, y) * self.k
    }
    fn wire(&mut self, a: Vec2, b: Vec2) {
        if !a.near(b, 1e-9) {
            if a.y == b.y {
                self.level.push((a, b));
            }
            let (a, b) = (self.p(a.x, a.y), self.p(b.x, b.y));
            self.doc.insert(Entity { props: Props { layer: self.wire, ..Props::default() }, kind: Kind::Line { a, b } });
        }
    }
    /// Upright wires that touch become one, with a dot wherever three ends meet. Rails have none.
    fn finish(&mut self, rails: [f64; 2]) {
        let mut v = std::mem::take(&mut self.posts);
        v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut joined: Vec<(f64, f64, f64)> = vec![];
        for p in v {
            match joined.last_mut() {
                Some(l) if (l.0 - p.0).abs() < 1e-6 && p.1 <= l.2 + 1e-6 => l.2 = l.2.max(p.2),
                _ => joined.push(p),
            }
        }
        for (x, lo, hi) in joined {
            self.wire(vec2(x, lo), vec2(x, hi));
            let Some(dot) = get("JUNCTION").filter(|_| !rails.iter().any(|r| (r - x).abs() < 1e-6)) else { continue };
            let ends = |p: Vec2| (p.x - x).abs() < 1e-6 && p.y >= lo && p.y <= hi;
            let mut y: Vec<f64> = self.level.iter().flat_map(|(a, b)| [*a, *b]).filter(|p| ends(*p)).map(|p| p.y).collect();
            y.sort_by(f64::total_cmp);
            for same in y.chunk_by(|a, b| a == b) {
                let y = same[0];
                if same.len() + (y > lo) as usize + (y < hi) as usize > 2 {
                    place(self.doc, dot, self.p(x, y), 0.0, self.k, "", "");
                }
            }
        }
    }
    /// Between `x0` and `x1` at height `y`. `from` is where the wire comes from, and then where it goes on.
    fn draw(&mut self, n: &Node, x0: f64, x1: f64, y: f64, from: &mut Vec2) {
        match n {
            Node::Dev { sym, left, right, tag, value } => {
                // On the half grid, like everything drawn by hand.
                let x = (((x0 + x1 - left - right) / 2.0) / 1.25).round() * 1.25;
                self.wire(*from, vec2(x + left, y));
                let auto = if tag.is_empty() && !sym.prefix.is_empty() { schematic::next_tag(self.doc, sym.prefix) } else { tag.clone() };
                place(self.doc, sym, self.p(x, y), 0.0, self.k, &auto, value);
                *from = vec2(x + right, y);
            }
            Node::Series(v) => {
                let extra = (x1 - x0 - n.width()) / v.len() as f64;
                let mut x = x0;
                for c in v {
                    let w = c.width() + extra;
                    self.draw(c, x, x + w, y, from);
                    x += w;
                }
            }
            Node::Branches(v) => {
                let (a, b) = (x0 + POST, x1 - POST);
                self.wire(*from, vec2(a, y));
                let mut row = y;
                for (i, c) in v.iter().enumerate() {
                    let mut at = vec2(a, row);
                    let shared = |end| if c.branches_at(end) { POST } else { 0.0 };
                    self.draw(c, a - shared(false), b + shared(true), row, &mut at);
                    self.wire(at, vec2(b, row));
                    if i + 1 < v.len() {
                        let next = row - ROW * c.rows() as f64;
                        self.posts.extend([(a, next, row), (b, next, row)]);
                        row = next;
                    }
                }
                *from = vec2(b, y);
            }
        }
    }
}

/// Rails, rungs with their numbers, and all devices. Returns the height on paper.
/// Trouble names the rung, counted from 0.
pub fn draw(doc: &mut Document, at: Vec2, width: f64, first: u32, rungs: &[String]) -> Result<f64, (usize, Trouble)> {
    let mut all = vec![];
    for (i, s) in rungs.iter().enumerate() {
        let mut p = Parser { s, at: 0 };
        let n = p.series(0).map_err(|e| (i, e))?;
        if p.peek().is_some() {
            return Err((i, Trouble::Syntax(p.at)));
        }
        if n.width() > width {
            return Err((i, Trouble::Narrow(n.width())));
        }
        all.push(n);
    }
    let k = doc.settings().scale;
    let (wire, numbers) = (schematic_layer(doc, WIRE_LAYER), schematic_layer(doc, RUNG_LAYER));
    let mut pen = Pen { doc, at, k, wire, level: vec![], posts: vec![] };
    let mut y = -ROW;
    for (i, n) in all.iter().enumerate() {
        let mut from = vec2(0.0, y);
        let Node::Series(v) = n else { continue };
        // The load at the right rail, the rest from the left, not spread too far.
        if let [rest @ .., load] = &v[..] {
            // Branches at a rail start from the rail itself.
            let shared = |end| if n.branches_at(end) { POST } else { 0.0 };
            let mut x = -shared(false);
            let used: f64 = rest.iter().map(Node::width).sum();
            let space = (width - load.width() - x).min(used * 1.5);
            let extra = if rest.is_empty() { 0.0 } else { (space - used) / rest.len() as f64 };
            for c in rest {
                pen.draw(c, x, x + c.width() + extra, y, &mut from);
                x += c.width() + extra;
            }
            // A load with branches takes the room there is.
            let start = if load.branches_at(false) { x } else { width - load.width() };
            pen.draw(load, start, width + shared(true), y, &mut from);
        }
        pen.wire(from, vec2(width, y));
        let mut t = Text::new(pen.p(-2.0, y), 2.5 * k, (first as usize + i).to_string());
        (t.halign, t.valign) = (HAlign::Right, VAlign::Middle);
        pen.doc.insert(Entity { props: Props { layer: numbers, ..Props::default() }, kind: Kind::Text(t) });
        y -= ROW * n.rows() as f64 + GAP;
    }
    pen.posts.extend([(0.0, y + GAP, 0.0), (width, y + GAP, 0.0)]);
    pen.finish([0.0, width]);
    Ok(-y - GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(rungs: &[&str]) -> Result<Document, (usize, Trouble)> {
        let mut d = Document::new();
        let v: Vec<String> = rungs.iter().map(|s| s.to_string()).collect();
        draw(&mut d, vec2(30., 250.), 190.0, 1, &v).map(|_| d)
    }

    #[test]
    fn motor_starter() {
        let d = make(&["PB_B:PB2 (PB_A:PB1 | A:MC1) THR_B:THR1 COIL:MC1", "A:MC1 RL"]).unwrap();
        // Rails, before and after the branches, before the coil, before the lamp.
        let nets = net::nets(&d);
        assert_eq!(nets.len(), 6);
        // Every pin is on a net, two on the one between PB2 and the branches and so on.
        let pins: usize = nets.iter().map(|n| n.pins.iter().filter(|(i, _)| matches!(&d.get(*i).unwrap().kind, Kind::Insert(x) if &*x.block != "JUNCTION")).count()).sum();
        assert_eq!(pins, 14);
        assert_eq!(schematic::cross_reference(&mut d.snapshot()), schematic::Referenced { coils: 1, ..Default::default() });
    }

    #[test]
    fn branches_in_branches() {
        let d = make(&["((A:R1 | B:R2) A:R3 | A:R4 | (A:R5 | A:R6)) (COIL:MC1 | PL)"]).unwrap();
        for (_, e) in d.iter() {
            if let Kind::Line { a, b } = &e.kind {
                assert!(a.x == b.x || a.y == b.y);
            }
        }
        assert_eq!(net::nets(&d).len(), 4);
    }

    #[test]
    fn posts_are_shared() {
        let d = make(&["B:PB0 ((A:PB1 | A:MC1) B:MC2 COIL:MC1 | (A:PB2 | A:MC2) B:MC1 COIL:MC2)"]).unwrap();
        // Four rows leave one post; behind the contacts there are two; the right rail needs none.
        let dots = d.iter().filter(|(_, e)| matches!(&e.kind, Kind::Insert(i) if &*i.block == "JUNCTION")).count();
        assert_eq!(dots, 3 + 2);
        let upright: Vec<(Vec2, Vec2)> = d.iter().filter_map(|(_, e)| if let Kind::Line { a, b } = e.kind && a.x == b.x { Some((a, b)) } else { None }).collect();
        assert_eq!(upright.len(), 5);
        assert_eq!(net::nets(&d).len(), 7);
    }

    #[test]
    fn trouble_is_named() {
        let e = |s: &str| make(&["A COIL", s]).err().unwrap();
        assert!(matches!(e("(A | B"), (1, Trouble::Syntax(_))));
        assert!(matches!(e("A | B"), (1, Trouble::Syntax(2))));
        assert!(matches!(e("A () COIL"), (1, Trouble::Syntax(_))));
        assert!(matches!(e(""), (1, Trouble::Syntax(0))));
        assert!(matches!(e("NOPE COIL"), (1, Trouble::Unknown(s)) if s == "NOPE"));
        assert!(matches!(e("TERM COIL"), (1, Trouble::Ends("SEQ_TERM"))));
        assert!(matches!(e(&"A ".repeat(12)), (1, Trouble::Narrow(_))));
        assert!(matches!(e(&"(".repeat(5000)), (1, Trouble::Syntax(_))));
    }
}
