//! What differs between two drawings.
//!
//! Files do not say which object of one is which of the other, so objects are told by what they
//! look like. Two belong together only if nothing else could be meant. Otherwise one is removed
//! and one added, which is true in any case.
use crate::entity::*;
use crate::geom::*;
use crate::*;
use std::collections::{BTreeMap, HashMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Added,
    Removed,
    Moved,
    /// Another shape, text, layer or color in the same place.
    Changed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub what: What,
    /// In the new drawing, or in the old one if the layout is gone.
    pub space: Space,
    pub gone: bool,
    pub old: Option<Id>,
    pub new: Option<Id>,
    /// Where it is and where it was.
    pub at: BBox,
}

/// Objects of one drawing that are not yet paired with one of the other.
type Rest = Vec<(Id, Shape)>;

/// An object taken apart: moving changes the points only.
struct Shape {
    points: Vec<Vec2>,
    word: u8,
    /// Everything but the points.
    form: u64,
    look: u64,
}

fn hash(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
/// Files round in their own way, so 1/1000 mm is the same place. The odd part keeps round numbers off the edges.
fn mm(v: f64) -> i64 {
    (v * 1e3 + 0.371_3).floor() as i64
}
/// Factors, and angles as their cosine and sine, which do not jump at a full turn.
fn fine(v: f64) -> i64 {
    (v * 1e6 + 0.371_3).floor() as i64
}
fn turn(a: f64) -> [i64; 2] {
    [fine(a.cos()), fine(a.sin())]
}
fn place(p: Vec2) -> (i64, i64) {
    (mm(p.x), mm(p.y))
}

/// What the blocks of a drawing look like, inner ones included.
struct Blocks<'a> {
    doc: &'a Document,
    known: HashMap<Arc<str>, u64>,
}

impl Blocks<'_> {
    fn look(&mut self, name: &Arc<str>) -> u64 {
        if let Some(h) = self.known.get(name) {
            return *h;
        }
        // Blocks that hold themselves are not let in when reading, but must not hang either.
        self.known.insert(name.clone(), 0);
        let Some(b) = self.doc.tables().blocks.get(name).cloned() else { return 0 };
        let all: Vec<u64> = b.entities.iter().map(|e| self.shape(e).whole(Vec2::ZERO)).collect();
        let h = hash((place(b.base), all));
        self.known.insert(name.clone(), h);
        h
    }

    fn shape(&mut self, e: &Entity) -> Shape {
        let (p, t) = (&e.props, self.doc.tables());
        let linetype = match &p.linetype {
            LinetypeRef::Named(n) => Some(&**n),
            LinetypeRef::ByLayer => None,
            LinetypeRef::ByBlock => Some(""),
        };
        let look = hash((&t.layer(p.layer).name, p.color, linetype, fine(p.ltscale), p.weight));
        let (word, points, form): (u8, Vec<Vec2>, u64) = match &e.kind {
            Kind::Line { a, b } => (0, if place(*a) <= place(*b) { vec![*a, *b] } else { vec![*b, *a] }, 0),
            Kind::Ray { p, d, both } => (1, vec![*p], hash((turn(d.angle()), both))),
            Kind::Circle { c, r } => (2, vec![*c], hash(mm(*r))),
            Kind::Arc { c, r, start, sweep } => (3, vec![*c], hash((mm(*r), turn(*start), fine(*sweep)))),
            Kind::Ellipse { c, major, ratio, start, sweep } => (4, vec![*c], hash((place(*major), fine(*ratio), turn(*start), fine(*sweep)))),
            Kind::Polyline(l) => (5, l.verts.iter().map(|v| v.p).collect(), hash((l.closed, mm(l.width), bulges(&l.verts)))),
            Kind::Spline(s) => (6, s.ctrl.clone(), hash((s.degree, s.knots.iter().chain(&s.weights).map(|v| fine(*v)).collect::<Vec<_>>()))),
            Kind::Point { p } => (7, vec![*p], 0),
            // Fonts are not compared: Shaku does not show them, and DXF does not keep them.
            Kind::Text(t) => (8, vec![t.pos], hash((mm(t.height), turn(t.rotation), fine(t.width), fine(t.spacing), t.cell, t.halign as u8, t.valign as u8, &t.content, &t.tag))),
            Kind::Dimension(d) => {
                let (n, points, more) = match d.kind {
                    DimKind::Linear { a, b, at, angle } => (0, vec![a, b, at], turn(angle)),
                    DimKind::Radius { c, on, at } => (1, vec![c, on, at], [0, 0]),
                    DimKind::Diameter { c, on, at } => (2, vec![c, on, at], [0, 0]),
                    DimKind::Angular { v, a, b, at } => (3, vec![v, a, b, at], [0, 0]),
                    DimKind::ArcLength { c, a, b, at } => (4, vec![c, a, b, at], [0, 0]),
                    DimKind::Ordinate { base, on, at, y } => (5, vec![base, on, at], [y as i64, 0]),
                };
                (9, points, hash((n, more, &d.text, format!("{:?}", d.style))))
            }
            Kind::Hatch(h) => (10, h.loops.iter().flatten().map(|v| v.p).collect(), hash((h.loops.iter().map(|l| bulges(l)).collect::<Vec<_>>(), format!("{:?}", h.fill)))),
            Kind::Insert(i) => (11, vec![i.pos], hash((&i.block, self.look(&i.block), fine(i.sx), fine(i.sy), turn(i.rotation), &i.attrs))),
            Kind::Image(i) => (12, vec![i.pos], hash((picture::base_name(&i.file), mm(i.width), mm(i.height), turn(i.rotation), &i.extra))),
            Kind::Viewport(v) => {
                let frozen: Vec<&String> = v.frozen.iter().map(|l| &t.layer(*l).name).collect();
                (13, vec![v.center], hash((mm(v.width), mm(v.height), place(v.target), fine(v.scale), turn(v.turn), frozen, v.off)))
            }
        };
        Shape { points, word, form, look }
    }
}

fn bulges(v: &[PVertex]) -> Vec<i64> {
    v.iter().map(|v| fine(v.bulge)).collect()
}

impl Shape {
    /// All of it, after moving by `by`.
    fn whole(&self, by: Vec2) -> u64 {
        hash((self.word, self.form, self.look, self.points.iter().map(|p| place(*p + by)).collect::<Vec<_>>()))
    }
    /// The same for copies elsewhere.
    fn copy(&self) -> u64 {
        self.whole(-self.first())
    }
    /// Kind and place.
    fn spot(&self) -> u64 {
        hash((self.word, self.points.iter().map(|p| place(*p)).collect::<Vec<_>>()))
    }
    fn first(&self) -> Vec2 {
        self.points.first().copied().unwrap_or(Vec2::ZERO)
    }
    /// Most of the points are the same ones: a line that got longer, a polyline with a corner elsewhere.
    fn is_part_of(&self, o: &Shape) -> bool {
        let (a, b) = (&self.points, &o.points);
        let same = a.iter().filter(|p| b.iter().any(|q| place(**p) == place(*q))).count();
        // Lines meet others in corners. Only one in the same direction is the same line.
        let along = self.word != 0 || (a[1] - a[0]).unit().cross((b[1] - b[0]).unit()).abs() < 1e-6;
        self.word == o.word && self.look == o.look && a.len() > 1 && same * 2 >= a.len().max(b.len()) && along
    }
}

/// Places in a list by what is there.
fn index<K: Hash + Eq>(v: &Rest, key: impl Fn(&Shape) -> K) -> HashMap<K, Vec<usize>> {
    let mut m: HashMap<K, Vec<usize>> = HashMap::new();
    v.iter().enumerate().for_each(|(n, x)| m.entry(key(&x.1)).or_default().push(n));
    m
}

/// Takes these pairs out of both lists.
fn take(old: &mut Rest, new: &mut Rest, pairs: &[(usize, usize)]) -> Vec<(Id, Id)> {
    let out = pairs.iter().map(|(a, b)| (old[*a].0, new[*b].0)).collect();
    for (v, which) in [(old, pairs.iter().map(|p| p.0).collect::<Vec<_>>()), (new, pairs.iter().map(|p| p.1).collect())] {
        let gone: std::collections::HashSet<usize> = which.into_iter().collect();
        let mut n = 0;
        v.retain(|_| (!gone.contains(&n), n += 1).0);
    }
    out
}

/// Pairs with the same key, if it is the only one on either side.
fn single<K: Hash + Eq>(old: &Rest, new: &Rest, key: impl Fn(&Shape) -> K) -> Vec<(usize, usize)> {
    let (a, b) = (index(old, &key), index(new, &key));
    let mut v: Vec<(usize, usize)> = a.iter().filter_map(|(k, x)| Some((x, b.get(k)?))).filter(|(x, y)| x.len() == 1 && y.len() == 1).map(|(x, y)| (x[0], y[0])).collect();
    v.sort_unstable();
    v
}

/// Pairs that lie at the same distance from each other as `by` says.
fn shifted(old: &Rest, new: &Rest, by: Vec2) -> Vec<(usize, usize)> {
    let mut free = index(new, |s| s.whole(Vec2::ZERO));
    let mut out = vec![];
    for (n, x) in old.iter().enumerate() {
        out.extend(free.get_mut(&x.1.whole(by)).and_then(Vec::pop).map(|m| (n, m)));
    }
    out
}

/// By how much things have moved, the most frequent first.
fn moves(old: &Rest, new: &Rest) -> Vec<Vec2> {
    /// More than these are no longer one thing moved, but another drawing.
    const MOST: usize = 20;
    let (a, b) = (index(old, Shape::copy), index(new, Shape::copy));
    let mut votes: BTreeMap<(i64, i64), (usize, Vec2)> = BTreeMap::new();
    for (k, x) in &a {
        let Some(y) = b.get(k).filter(|y| y.len() == x.len()) else { continue };
        let sorted = |v: &Rest, of: &[usize]| {
            let mut p: Vec<Vec2> = of.iter().map(|n| v[*n].1.first()).collect();
            p.sort_by_key(|p| place(*p));
            p
        };
        let (p, q) = (sorted(old, x), sorted(new, y));
        let by = q[0] - p[0];
        if p.iter().zip(&q).all(|(p, q)| (*p + by).near(*q, 1e-3)) {
            votes.entry(place(by)).or_insert((0, by)).0 += x.len();
        }
    }
    let mut v: Vec<(usize, Vec2)> = votes.into_values().collect();
    v.sort_by_key(|v| std::cmp::Reverse(v.0));
    v.into_iter().take(MOST).map(|v| v.1).collect()
}

/// Objects of which each shares most of its points with only the other one.
fn altered(old: &Rest, new: &Rest) -> Vec<(usize, usize)> {
    /// A point where so many meet says nothing about any of them.
    const CROWD: usize = 50;
    let mut by: HashMap<(u8, (i64, i64)), Vec<usize>> = HashMap::new();
    for (n, (_, s)) in new.iter().enumerate().filter(|x| x.1.1.points.len() > 1) {
        s.points.iter().for_each(|p| by.entry((s.word, place(*p))).or_default().push(n));
    }
    let mut all = vec![];
    for (n, (_, s)) in old.iter().enumerate().filter(|x| x.1.1.points.len() > 1) {
        let mut v: Vec<usize> = s.points.iter().filter_map(|p| by.get(&(s.word, place(*p)))).filter(|v| v.len() <= CROWD).flatten().copied().filter(|m| s.is_part_of(&new[*m].1)).collect();
        v.sort_unstable();
        v.dedup();
        all.extend(v.into_iter().map(|m| (n, m)));
    }
    let count = |f: fn(&(usize, usize)) -> usize| {
        let mut c: HashMap<usize, usize> = HashMap::new();
        all.iter().for_each(|p| *c.entry(f(p)).or_default() += 1);
        c
    };
    let (a, b) = (count(|p| p.0), count(|p| p.1));
    all.iter().copied().filter(|(x, y)| a[x] == 1 && b[y] == 1).collect()
}

/// What has to be done to `old` to get `new`. Only objects count, not layers and settings, nor which lies above which.
pub fn compare(old: &Document, new: &Document) -> Vec<Change> {
    let _p = prof::span("compare");
    let (mut a, mut b) = (Blocks { doc: old, known: HashMap::new() }, Blocks { doc: new, known: HashMap::new() });
    let mut out = vec![];
    // Layouts of the same name are the same sheet.
    let twin = |s: Space| old.tables().layout(s).and_then(|l| new.tables().layout_by_name(&l.name)).map(|l| l.id);
    let mut spaces: Vec<(Option<Space>, Option<Space>)> = vec![(Some(MODEL), Some(MODEL))];
    spaces.extend(old.tables().layouts.iter().map(|l| (Some(l.id), twin(l.id))));
    let there: Vec<Space> = spaces.iter().filter_map(|s| s.1).collect();
    spaces.extend(new.tables().layouts.iter().filter(|l| !there.contains(&l.id)).map(|l| (None, Some(l.id))));
    for (from, to) in spaces {
        let mut x: Rest = from.map(|s| old.iter_in(s).map(|(i, e)| (i, a.shape(e))).collect()).unwrap_or_default();
        let mut y: Rest = to.map(|s| new.iter_in(s).map(|(i, e)| (i, b.shape(e))).collect()).unwrap_or_default();
        let same = shifted(&x, &y, Vec2::ZERO);
        take(&mut x, &mut y, &same);
        let mut found: Vec<(What, Id, Id)> = vec![];
        let mut pair = |x: &mut Rest, y: &mut Rest, what: What, by: Vec<(usize, usize)>| found.extend(take(x, y, &by).into_iter().map(|(a, b)| (what, a, b)));
        let v = single(&x, &y, Shape::spot);
        pair(&mut x, &mut y, What::Changed, v);
        for by in moves(&x, &y) {
            let v = shifted(&x, &y, by);
            // Less than what counts: numbers that were rounded to either side.
            if by.len() < 1e-3 {
                take(&mut x, &mut y, &v);
                continue;
            }
            pair(&mut x, &mut y, What::Moved, v);
        }
        let v = altered(&x, &y);
        pair(&mut x, &mut y, What::Changed, v);

        let all = found.into_iter().map(|(w, a, b)| (w, Some(a), Some(b)));
        let all = all.chain(x.iter().map(|x| (What::Removed, Some(x.0), None))).chain(y.iter().map(|y| (What::Added, None, Some(y.0))));
        out.extend(all.map(|(what, i, j)| Change { what, space: to.or(from).unwrap_or(MODEL), gone: to.is_none(), old: i, new: j, at: area(old, i).union(&area(new, j)) }));
    }
    out
}

/// The same for two states of one drawing, where the numbers say which object is which.
pub fn by_number(old: &Document, new: &Document) -> Vec<Change> {
    let mut out = vec![];
    for (space, i, e) in new.everywhere() {
        let what = match old.lookup(i).map(|x| x.1) {
            None => What::Added,
            Some(o) if Arc::ptr_eq(o, e) || o == e => continue,
            Some(o) if has_moved((old, o), (new, e)) => What::Moved,
            Some(_) => What::Changed,
        };
        let was = (what != What::Added).then_some(i);
        out.push(Change { what, space, gone: false, old: was, new: Some(i), at: area(old, was).union(&area(new, Some(i))) });
    }
    for (space, i, _) in old.everywhere().filter(|x| new.lookup(x.1).is_none()) {
        out.push(Change { what: What::Removed, space, gone: space != MODEL && new.tables().layout(space).is_none(), old: Some(i), new: None, at: area(old, Some(i)) });
    }
    out
}

fn has_moved(old: (&Document, &Entity), new: (&Document, &Entity)) -> bool {
    let [a, b] = [old, new].map(|(doc, e)| Blocks { doc, known: HashMap::new() }.shape(e));
    a.copy() == b.copy() && a.first() != b.first()
}

/// Where an object is; one without an extent, such as an XLINE, by its first point.
fn area(d: &Document, i: Option<Id>) -> BBox {
    let Some((_, e)) = i.and_then(|i| d.lookup(i)) else { return BBox::EMPTY };
    let b = d.bbox_of(&e.kind);
    if !b.is_empty() && !b.is_endless() {
        return b;
    }
    let p = Blocks { doc: d, known: HashMap::new() }.shape(e).first();
    BBox::new(p, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: Vec2, b: Vec2) -> Kind {
        Kind::Line { a, b }
    }
    fn drawing(v: &[Kind]) -> Document {
        let mut d = Document::new();
        for k in v {
            d.add(k.clone());
        }
        d
    }
    fn told(old: &[Kind], new: &[Kind]) -> Vec<(What, Option<Id>, Option<Id>)> {
        let mut v: Vec<_> = compare(&drawing(old), &drawing(new)).iter().map(|c| (c.what, c.old, c.new)).collect();
        v.sort();
        v
    }

    #[test]
    fn rounding_and_direction_do_not_count() {
        let a = [line(vec2(0.0, 0.0), vec2(1.5875, 7.0005)), Kind::Arc { c: vec2(3.0, 3.0), r: 2.0, start: 0.0, sweep: 1.0 }];
        let b = [line(vec2(1.5875 - 1e-9, 7.0005 + 1e-9), vec2(-1e-9, 0.0)), Kind::Arc { c: vec2(3.0, 3.0), r: 2.0, start: std::f64::consts::TAU - 1e-9, sweep: 1.0 }];
        assert_eq!(told(&a, &b), []);
        // The same line twice is not the same as once.
        assert_eq!(told(&[a[0].clone(), a[0].clone()], &b[..1]), [(What::Removed, Some(2), None)]);
    }

    #[test]
    fn a_row_of_equal_things_moves_as_one() {
        let row = |x: f64| -> Vec<Kind> { (0..4).map(|i| Kind::Circle { c: vec2(x + 10.0 * i as f64, 0.0), r: 3.0 }).collect() };
        assert_eq!(told(&row(0.0), &row(100.0)).iter().map(|c| c.0).collect::<Vec<_>>(), [What::Moved; 4]);
        // By one step, three of them are there already: one went from the beginning to the end.
        let v = told(&row(0.0), &row(10.0));
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, What::Moved);
        // Two gone and one new: nobody can say which of them it was.
        let v = told(&row(0.0)[..2], &[Kind::Circle { c: vec2(77.0, 5.0), r: 3.0 }]);
        assert_eq!(v.iter().map(|c| c.0).collect::<Vec<_>>(), [What::Added, What::Removed, What::Removed]);
    }

    #[test]
    fn longer_lines_are_changed_and_others_replaced() {
        let o = Vec2::ZERO;
        assert_eq!(told(&[line(o, vec2(10.0, 0.0))], &[line(o, vec2(15.0, 0.0))]), [(What::Changed, Some(1), Some(1))]);
        // Another direction from the same corner is another line.
        assert_eq!(told(&[line(o, vec2(10.0, 0.0))], &[line(o, vec2(3.0, 9.0))]).len(), 2);
        let t = |s: &str| Kind::Text(Text::new(vec2(5.0, 5.0), 3.0, s));
        assert_eq!(told(&[t("50A")], &[t("65A")]), [(What::Changed, Some(1), Some(1))]);
    }

    #[test]
    fn two_states_of_one_drawing() {
        let a = drawing(&[line(vec2(0.0, 0.0), vec2(9.0, 0.0)), Kind::Point { p: vec2(5.0, 5.0) }, Kind::Circle { c: vec2(1.0, 1.0), r: 2.0 }, Kind::Point { p: vec2(7.0, 7.0) }]);
        let mut b = a.snapshot();
        b.set_kind(1, line(vec2(0.0, 0.0), vec2(8.0, 0.0)));
        b.set_kind(2, Kind::Point { p: vec2(6.0, 5.0) });
        b.remove(3);
        // It looks like the one that is gone, but it is another.
        b.add(Kind::Circle { c: vec2(1.0, 1.0), r: 2.0 });
        let v: Vec<_> = by_number(&a, &b).iter().map(|c| (c.what, c.old, c.new)).collect();
        assert_eq!(v, [(What::Changed, Some(1), Some(1)), (What::Moved, Some(2), Some(2)), (What::Added, None, Some(5)), (What::Removed, Some(3), None)]);
        assert_eq!(by_number(&a, &b)[1].at, BBox::new(vec2(5.0, 5.0), vec2(6.0, 5.0)));
        assert_eq!(compare(&a, &b).len(), 2);
    }

    #[test]
    fn blocks_and_layouts() {
        let make = |r: f64, sheets: &[&str]| {
            let mut d = drawing(&[]);
            let b = Block { entities: vec![Entity { props: Props::default(), kind: Kind::Circle { c: Vec2::ZERO, r } }], ..Block::default() };
            d.tables_mut().blocks.insert("A".into(), b.into());
            d.add(Kind::Insert(Insert::new("A", vec2(1.0, 1.0))));
            for s in sheets {
                let s = d.add_layout(s, (420.0, 297.0));
                d.switch(s);
                d.add(Kind::Point { p: vec2(9.0, 9.0) });
            }
            d.switch(MODEL);
            d
        };
        let v = compare(&make(1.0, &["1F", "2F"]), &make(2.0, &["2F", "3F"]));
        let of: Vec<_> = v.iter().map(|c| (c.what, c.gone, c.space == MODEL)).collect();
        // The block looks different, 1F is gone, 2F is as it was, and 3F is new.
        assert_eq!(of, [(What::Changed, false, true), (What::Removed, true, false), (What::Added, false, false)]);
    }
}
