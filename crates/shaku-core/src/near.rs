use crate::geom::BBox;
use std::collections::HashMap;

/// Finds what is near without looking at everything: boxes sorted into squares.
pub struct Near<T> {
    cell: f64,
    pub items: Vec<(BBox, T)>,
    cells: HashMap<(i64, i64), Vec<u32>>,
    /// Too large for squares.
    large: Vec<u32>,
}

impl<T> Near<T> {
    pub fn new(items: Vec<(BBox, T)>) -> Near<T> {
        let all = items.iter().fold(BBox::EMPTY, |a, i| a.union(&i.0));
        let cell = if items.is_empty() { 1.0 } else { ((all.size().x + all.size().y) / (items.len() as f64).sqrt()).max(1e-3) };
        let mut n = Near { cell, items, cells: HashMap::new(), large: vec![] };
        for (i, (b, _)) in n.items.iter().enumerate() {
            match n.around(b) {
                Some(c) => c.for_each(|c| n.cells.entry(c).or_default().push(i as u32)),
                None => n.large.push(i as u32),
            }
        }
        n
    }
    /// The squares of a box, unless there are very many.
    fn around(&self, b: &BBox) -> Option<impl Iterator<Item = (i64, i64)> + use<T>> {
        let c = |v: f64| (v / self.cell).floor() as i64;
        // Damaged files have coordinates beyond all numbers.
        let count = |a: i64, b: i64| b.saturating_sub(a).saturating_add(1);
        let (x0, x1, y0, y1) = (c(b.min.x), c(b.max.x), c(b.min.y), c(b.max.y));
        (count(x0, x1).saturating_mul(count(y0, y1)) <= 100).then(|| (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y))))
    }
    /// Each once, in the order given.
    pub fn at(&self, b: &BBox) -> impl Iterator<Item = &T> + use<'_, T> {
        let mut v: Vec<u32> = match self.around(b) {
            Some(c) => c.filter_map(|c| self.cells.get(&c)).flatten().chain(&self.large).copied().collect(),
            None => (0..self.items.len() as u32).collect(),
        };
        v.sort_unstable();
        v.dedup();
        let b = *b;
        v.into_iter().map(|i| &self.items[i as usize]).filter(move |i| i.0.intersects(&b)).map(|i| &i.1)
    }
}

/// Groups of boxes with gaps of less than `reach` between them.
pub fn together<T: Copy + Ord>(v: &[(BBox, T)], reach: f64) -> Vec<(BBox, Vec<T>)> {
    let near = Near::new(v.iter().enumerate().map(|(n, (b, _))| (b.grow(reach / 2.0), n)).collect());
    let mut free = vec![true; v.len()];
    let mut out = vec![];
    for first in 0..v.len() {
        if !std::mem::take(&mut free[first]) {
            continue;
        }
        let (mut all, mut next) = ((BBox::EMPTY, vec![]), vec![first]);
        while let Some(n) = next.pop() {
            all.0 = all.0.union(&v[n].0);
            all.1.push(v[n].1);
            next.extend(near.at(&v[n].0.grow(reach / 2.0)).copied().filter(|m| std::mem::take(&mut free[*m])));
        }
        all.1.sort_unstable();
        out.push(all);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::vec2;

    #[test]
    fn same_as_looking_at_everything() {
        let mut r = 7u64;
        let mut next = |m: f64| {
            r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (r >> 40) as f64 / (1u64 << 24) as f64 * m
        };
        let mut some = |n: usize, size: f64| -> Vec<BBox> {
            (0..n)
                .map(|i| {
                    let (p, w) = (vec2(next(1000.0) - 500.0, next(300.0)), if i % 50 == 0 { 900.0 } else { size });
                    BBox::new(p, p + vec2(next(w), next(w)))
                })
                .collect()
        };
        let boxes = some(500, 20.0);
        let near = Near::new(boxes.iter().copied().enumerate().map(|(i, b)| (b, i)).collect());
        for q in some(200, 60.0) {
            let slow: Vec<usize> = (0..500).filter(|i| boxes[*i].intersects(&q)).collect();
            assert_eq!(near.at(&q).copied().collect::<Vec<_>>(), slow);
        }
        assert_eq!(Near::<u8>::new(vec![]).at(&boxes[0]).count(), 0);
    }

    #[test]
    fn neighbours_are_one_place() {
        let b = |x: f64| BBox::new(vec2(x, 0.0), vec2(x + 10.0, 10.0));
        // Gaps of 4, 30 and 4.
        let v = together(&[(b(0.0), 1), (b(68.0), 4), (b(14.0), 2), (b(54.0), 3)], 5.0);
        assert_eq!(v.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [vec![1, 2], vec![3, 4]]);
        assert_eq!((v[0].0.max.x, v[1].0.min.x), (24.0, 54.0));
    }
}
