//! Finds objects by place without looking at all of them. The drawing tells which
//! objects may have changed; they are sorted in again when somebody asks.
use crate::document::{Block, Id};
use crate::entity::{Entity, Kind};
use crate::geom::BBox;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub(crate) type Blocks = BTreeMap<Arc<str>, Arc<Block>>;

/// The most squares an object is put into.
const EACH: usize = 100;

#[derive(Default)]
pub(crate) struct Index {
    cell: f64,
    /// The object the box belongs to; holding on to it makes comparing addresses safe.
    items: HashMap<Id, (Arc<Entity>, BBox)>,
    cells: HashMap<(i64, i64), Vec<Id>>,
    /// Too large for squares.
    large: Vec<Id>,
    /// The boxes of inserts depend on these.
    blocks: Blocks,
    /// Number of objects the squares were chosen for.
    made_for: usize,
}

/// Snaps look for the centre of an arc, which may lie outside its box.
fn reach(e: &Entity, b: &BBox) -> BBox {
    match &e.kind {
        Kind::Arc { c, .. } | Kind::Ellipse { c, .. } if !b.is_empty() => b.union(&BBox::new(*c, *c)),
        _ => *b,
    }
}

impl Index {
    pub fn new<'a>(all: impl Iterator<Item = (Id, &'a Arc<Entity>)>, blocks: &Blocks, bbox: impl Fn(&Entity) -> BBox) -> Index {
        let items: HashMap<Id, (Arc<Entity>, BBox)> = all.map(|(i, e)| (i, (e.clone(), bbox(e)))).collect();
        let size = items.values().filter(|x| !x.1.is_empty() && !x.1.is_endless()).fold(BBox::EMPTY, |a, x| a.union(&x.1)).size();
        let n = items.len();
        let cell = ((size.x + size.y) / (n.max(1) as f64).sqrt()).clamp(1e-3, 1e12);
        let mut out = Index { cell: if cell.is_finite() { cell } else { 1.0 }, blocks: blocks.clone(), made_for: n, ..Index::default() };
        for (i, (e, b)) in &items {
            out.sort_in(*i, &reach(e, b));
        }
        out.items = items;
        out
    }

    /// Whether what is known here can be brought up to date object by object.
    pub fn fits(&self, blocks: &Blocks, len: usize, changed: usize) -> bool {
        let same = |a: &Blocks, b: &Blocks| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0 && Arc::ptr_eq(x.1, y.1));
        len <= self.made_for * 2 + 100 && changed <= len / 2 + 100 && same(&self.blocks, blocks)
    }

    pub fn set(&mut self, id: Id, new: Option<&Arc<Entity>>, bbox: impl Fn(&Entity) -> BBox) {
        match (self.items.get(&id), new) {
            (Some((old, _)), Some(e)) if Arc::ptr_eq(old, e) => return,
            _ => {}
        }
        if let Some((e, b)) = self.items.remove(&id) {
            match self.squares(&reach(&e, &b), EACH) {
                Some(c) => c.for_each(|c| {
                    if let Some(v) = self.cells.get_mut(&c) {
                        v.retain(|i| *i != id);
                    }
                }),
                None => self.large.retain(|i| *i != id),
            }
        }
        if let Some(e) = new {
            let b = bbox(e);
            self.sort_in(id, &reach(e, &b));
            self.items.insert(id, (e.clone(), b));
        }
    }

    fn sort_in(&mut self, id: Id, b: &BBox) {
        match self.squares(b, EACH) {
            Some(c) => c.for_each(|c| self.cells.entry(c).or_default().push(id)),
            None => self.large.push(id),
        }
    }

    /// The squares of a box, unless there are more than `most`.
    fn squares(&self, b: &BBox, most: usize) -> Option<impl Iterator<Item = (i64, i64)> + use<>> {
        let c = |v: f64| (v / self.cell).floor();
        let (x0, x1, y0, y1) = (c(b.min.x), c(b.max.x), c(b.min.y), c(b.max.y));
        let few = !b.is_endless() && (x1 - x0 + 1.0) * (y1 - y0 + 1.0) <= most as f64 && [x0, x1, y0, y1].iter().all(|v| v.abs() < 1e15);
        few.then(|| (x0 as i64..=x1 as i64).flat_map(move |x| (y0 as i64..=y1 as i64).map(move |y| (x, y))))
    }

    /// How many squares to go through before looking at all objects is quicker.
    fn worth(&self) -> usize {
        self.items.len().max(EACH)
    }

    /// Objects whose boxes meet `b`, in drawing order.
    pub fn at(&self, b: &BBox) -> Vec<Id> {
        let meets = |i: &Id| self.items.get(i).is_some_and(|(e, x)| reach(e, x).intersects(b));
        let mut v: Vec<Id> = match self.squares(b, self.worth()) {
            Some(c) => c.filter_map(|c| self.cells.get(&c)).flatten().chain(&self.large).copied().filter(meets).collect(),
            None => self.items.keys().copied().filter(meets).collect(),
        };
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The same if there are no more than `most`, found out without looking at many more.
    pub fn few(&self, b: &BBox, most: usize) -> Option<Vec<Id>> {
        let known = match self.squares(b, self.worth()) {
            // An object may be in several squares.
            Some(mut c) => c.try_fold(self.large.len(), |n, c| Some(n + self.cells.get(&c).map_or(0, Vec::len)).filter(|n| *n <= most * 4)),
            None => Some(self.items.len()).filter(|n| *n <= most * 4),
        };
        known.map(|_| self.at(b)).filter(|v| v.len() <= most)
    }

    pub fn large(&self) -> &[Id] {
        &self.large
    }

    pub fn boxes(&self) -> impl Iterator<Item = &BBox> {
        self.items.values().map(|x| &x.1)
    }
}
