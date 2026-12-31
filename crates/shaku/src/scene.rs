//! The geometry of the drawing, kept in pieces: a change makes only its own piece anew, and only
//! that goes to the graphics card again.
use crate::gpu::{Builder, Draw, Mesh};
use shaku_core::*;
use shaku_render::raster::{self, Placed};
use shaku_render::{Look, Options, draw_entity};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Places in the drawing order that share a piece. Smaller ones are made faster but take more calls to draw.
const PIECE: i64 = 1024;
/// With more objects than this, zooming shows the old geometry until the new one is ready.
const MANY: usize = 10_000;

/// Geometry is made for a zoom range of a factor of two.
pub fn bucket(zoom: f64) -> i32 {
    zoom.log2().ceil() as i32
}
pub fn options(bucket: i32) -> Options {
    let top = 2f64.powi(bucket);
    Options { tol: 0.15 / top, detail: 1.5 / top, plot: false, area: None }
}

type Objects = Vec<(Id, Arc<Entity>)>;
/// Lines and triangles of each object, by id.
type Spans = Vec<(Id, Range<u32>, Range<u32>)>;

#[derive(Clone)]
struct Piece {
    /// Holding on to them makes comparing addresses safe.
    objects: Arc<Objects>,
    mesh: Arc<Mesh>,
    spans: Arc<Spans>,
}

/// What all pieces were made for.
struct Ground {
    /// The drawing without its objects.
    doc: Document,
    look: Look,
    weights: bool,
}

impl Ground {
    fn piece(&self, doc: &Document, objects: &Arc<Objects>, bucket: i32) -> Piece {
        let o = options(bucket);
        let drawn = || objects.iter().filter(|(i, e)| doc.is_drawn(*i, e));
        // Near its objects, so that numbers of the graphics card are precise enough far away from zero.
        let origin = drawn().map(|(_, e)| doc.bbox_of(&e.kind)).find(|b| !b.is_empty() && !b.is_endless()).map_or(Vec2::ZERO, |b| b.center());
        let mut b = Builder::new(origin, self.look);
        b.weights = self.weights;
        let mut spans = vec![];
        for (id, e) in drawn() {
            let from = b.mesh.sizes();
            draw_entity(doc, e, &o, &mut b);
            let to = b.mesh.sizes();
            spans.push((*id, from.0..to.0, from.1..to.1));
        }
        Piece { objects: objects.clone(), mesh: Arc::new(b.mesh), spans: Arc::new(spans) }
    }

    /// Many pieces, made by several threads.
    fn pieces(&self, doc: &Document, all: &[(i64, Arc<Objects>)], bucket: i32) -> Vec<(i64, Piece)> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(all.len());
        let next = AtomicUsize::new(0);
        let work = || {
            let mut out = vec![];
            while let Some((k, o)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                out.push((*k, self.piece(doc, o, bucket)));
            }
            out
        };
        std::thread::scope(|s| {
            let rest: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
            let mut out = work();
            rest.into_iter().for_each(|t| out.extend(t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))));
            out
        })
    }
}

/// Pieces for another zoom range, on their way.
struct Job {
    done: Receiver<Vec<(i64, Piece)>>,
    bucket: i32,
    ground: Arc<Ground>,
}

/// Of objects in drawing order, the pieces that are not as they were, and the numbers of all.
fn compare<'a>(old: &BTreeMap<i64, Piece>, doc: &Document, all: impl Iterator<Item = (Id, &'a Arc<Entity>)>) -> (Vec<(i64, Arc<Objects>)>, Vec<i64>) {
    let (mut new, mut kept): (Vec<(i64, Arc<Objects>)>, Vec<i64>) = (vec![], vec![]);
    let mut end = |at: Option<i64>, run: &mut Vec<(Id, &Arc<Entity>)>| {
        let Some(at) = at else { return };
        let same = |p: &Piece| p.objects.len() == run.len() && p.objects.iter().zip(run.iter()).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, b.1));
        if !old.get(&at).is_some_and(same) {
            new.push((at, Arc::new(run.iter().map(|(i, e)| (*i, (*e).clone())).collect())));
        }
        kept.push(at);
        run.clear();
    };
    let (mut at, mut run) = (None, vec![]);
    all.for_each(|(id, e)| {
        let k = Some(doc.place(id).div_euclid(PIECE));
        if k != at {
            end(at, &mut run);
            at = k;
        }
        run.push((id, e));
    });
    end(at, &mut run);
    (new, kept)
}

#[derive(Default)]
pub struct Scene {
    ground: Option<Arc<Ground>>,
    revision: u64,
    bucket: i32,
    pieces: BTreeMap<i64, Piece>,
    job: Option<Job>,
    pub pictures: Vec<Placed>,
}

impl Scene {
    /// `wake` is called from another thread when there is something new to show.
    pub fn refresh(&mut self, doc: &Document, zoom: f64, look: Look, weights: bool, wake: impl FnOnce() + Send + 'static) {
        let bucket = bucket(zoom);
        let same = self.ground.as_ref().filter(|g| g.look == look && g.weights == weights && g.doc.looks_like(doc)).cloned();
        let changed = same.is_none() || self.revision != doc.revision();
        let ground = same.unwrap_or_else(|| {
            (self.pieces, self.job, self.bucket) = (BTreeMap::new(), None, bucket);
            Arc::new(Ground { doc: doc.shell(), look, weights })
        });
        if changed {
            let new = self.sort(doc);
            self.pieces.extend(ground.pieces(doc, &new, self.bucket));
            self.pictures = raster::placed(doc);
            self.revision = doc.revision();
        }
        self.ground = Some(ground.clone());
        self.take(doc);
        if self.bucket == bucket || self.job.is_some() {
            return;
        }
        let all: Vec<(i64, Arc<Objects>)> = self.pieces.iter().map(|(k, p)| (*k, p.objects.clone())).collect();
        let seen = doc.len() + if doc.space() == MODEL { 0 } else { doc.count_in(MODEL) };
        if seen < MANY {
            (self.pieces, self.bucket) = (ground.pieces(doc, &all, bucket).into_iter().collect(), bucket);
            return;
        }
        let (ready, done) = channel();
        self.job = Some(Job { done, bucket, ground: ground.clone() });
        std::thread::spawn(move || {
            let _ = ready.send(ground.pieces(&ground.doc, &all, bucket));
            wake();
        });
    }

    /// Pieces made in the meantime. What has changed since they were asked for is made once more.
    fn take(&mut self, doc: &Document) {
        let Some(job) = &self.job else { return };
        let made = match job.done.try_recv() {
            Ok(m) => m,
            Err(TryRecvError::Empty) => return,
            // The thread has failed. Here at least the reason can be seen.
            Err(TryRecvError::Disconnected) => vec![],
        };
        let made: BTreeMap<i64, Piece> = made.into_iter().filter(|(k, p)| self.pieces.get(k).is_some_and(|q| Arc::ptr_eq(&p.objects, &q.objects))).collect();
        let left: Vec<(i64, Arc<Objects>)> = self.pieces.iter().filter(|(k, _)| !made.contains_key(k)).map(|(k, p)| (*k, p.objects.clone())).collect();
        let (left, bucket) = (job.ground.pieces(doc, &left, job.bucket), job.bucket);
        (self.pieces, self.bucket, self.job) = (made, bucket, None);
        self.pieces.extend(left);
    }

    /// The pieces to be made anew; those that are empty now are dropped.
    fn sort(&mut self, doc: &Document) -> Vec<(i64, Arc<Objects>)> {
        /// Pieces a thread takes at once.
        const SOME: Id = 32 * PIECE as Id;
        // Even looking which objects are still the same takes too long for one thread in a very large drawing.
        let threads = if doc.is_plain() && doc.len() > 50_000 { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) } else { 1 };
        let (mut new, mut kept, old) = (vec![], vec![], &self.pieces);
        if threads == 1 {
            (new, kept) = compare(old, doc, doc.iter());
        } else {
            let (last, next) = (doc.newest(), AtomicUsize::new(0));
            let work = || {
                let (mut new, mut kept) = (vec![], vec![]);
                loop {
                    let from = next.fetch_add(1, Ordering::Relaxed) as Id * SOME;
                    if from > last {
                        return (new, kept);
                    }
                    let (n, k) = compare(old, doc, doc.numbered(from..from + SOME));
                    new.extend(n);
                    kept.extend(k);
                }
            };
            std::thread::scope(|s| {
                let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
                for t in all {
                    let (n, k) = t.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
                    new.extend(n);
                    kept.extend(k);
                }
            });
            kept.sort_unstable();
        }
        self.pieces.retain(|k, _| kept.binary_search(k).is_ok());
        new
    }

    /// Everything but the hidden objects.
    pub fn draws(&self, layer: usize, doc: &Document, hidden: &BTreeSet<Id>) -> Vec<Draw> {
        let mut places: Vec<i64> = hidden.iter().map(|i| doc.place(*i)).collect();
        places.sort_unstable();
        let one = |(k, p): (&i64, &Piece)| {
            let mut d = Draw::all(layer, p.mesh.clone());
            let cut = |r: &mut Vec<Range<u32>>, x: &Range<u32>| {
                if let Some(l) = r.pop() {
                    r.push(l.start..x.start);
                    r.push(x.end..l.end);
                }
            };
            let from = places.partition_point(|n| *n < k * PIECE);
            // Both in drawing order.
            for at in places[from..].iter().take_while(|n| **n < (k + 1) * PIECE) {
                if let Ok(i) = p.spans.binary_search_by_key(at, |s| doc.place(s.0)) {
                    cut(&mut d.lines, &p.spans[i].1);
                    cut(&mut d.tris, &p.spans[i].2);
                }
            }
            d
        };
        self.pieces.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(n: usize) -> Document {
        let mut d = Document::new();
        (0..n).for_each(|i| _ = d.add(Kind::Line { a: vec2(i as f64, 0.), b: vec2(i as f64, 1.) }));
        d
    }
    fn ids(s: &Scene) -> Vec<u64> {
        s.pieces.values().map(|p| p.mesh.id).collect()
    }
    fn lines(s: &Scene, d: &Document, hidden: &[Id]) -> u32 {
        s.draws(1, d, &hidden.iter().copied().collect()).iter().flat_map(|x| &x.lines).map(|r| r.end - r.start).sum()
    }
    fn show(s: &mut Scene, d: &Document, zoom: f64) {
        s.refresh(d, zoom, Look::PAPER, true, || {});
    }

    #[test]
    fn only_what_has_changed_is_made_anew() {
        // The numbers 1 to 3000 lie in the pieces 0 to 2.
        let (mut d, mut s) = (drawing(3000), Scene::default());
        show(&mut s, &d, 1.);
        let old = ids(&s);
        assert_eq!((old.len(), lines(&s, &d, &[]), lines(&s, &d, &[1, 1023, 1024, 3000])), (3, 3000, 2996));

        d.begin("ERASE");
        d.remove(1500);
        d.commit();
        show(&mut s, &d, 1.);
        let new = ids(&s);
        assert_eq!((new[0] == old[0], new[1] == old[1], new[2] == old[2], lines(&s, &d, &[])), (true, false, true, 2999));

        // The current layer changes nothing to see, the color of a layer everything.
        d.tables_mut().current.weight = Some(50);
        show(&mut s, &d, 1.);
        assert_eq!(ids(&s), new);
        d.tables_mut().layers.get_mut(&LayerId(0)).unwrap().color = Color::Aci(1);
        show(&mut s, &d, 1.);
        assert!(ids(&s).iter().all(|i| !new.contains(i)));

        d.undo();
        show(&mut s, &d, 1.);
        assert_eq!(lines(&s, &d, &[]), 3000);
        (1..=1023).for_each(|i| d.remove(i));
        show(&mut s, &d, 1.);
        assert_eq!((ids(&s).len(), lines(&s, &d, &[])), (2, 1977));
    }

    #[test]
    fn large_drawings_are_compared_by_several_threads() {
        let (mut d, mut s) = (drawing(60_000), Scene::default());
        show(&mut s, &d, 1.);
        let old = ids(&s);
        assert_eq!((old.len(), lines(&s, &d, &[])), (59, 60_000));
        d.remove(30_000);
        d.remove(60_000);
        d.add(Kind::Line { a: Vec2::ZERO, b: vec2(5., 5.) });
        show(&mut s, &d, 1.);
        let new = ids(&s);
        assert_eq!((old.iter().zip(&new).filter(|(a, b)| a != b).count(), new.len(), lines(&s, &d, &[])), (2, 59, 59_999));
    }

    #[test]
    fn moved_in_the_drawing_order() {
        let (mut d, mut s) = (drawing(3000), Scene::default());
        show(&mut s, &d, 1.);
        assert!(d.stack(&[5, 2000], &Stack::Back));
        show(&mut s, &d, 1.);
        assert_eq!((s.pieces.keys().copied().collect::<Vec<_>>(), lines(&s, &d, &[]), lines(&s, &d, &[5])), (vec![-1, 0, 1, 2], 3000, 2999));
    }

    #[test]
    fn a_new_zoom_range_comes_later_and_keeps_what_was_drawn_meanwhile() {
        let (mut d, mut s) = (drawing(12_000), Scene::default());
        show(&mut s, &d, 1.);
        let old = ids(&s);
        show(&mut s, &d, 100.);
        assert_eq!(ids(&s), old);
        let new = d.add(Kind::Line { a: vec2(0., 5.), b: vec2(9., 5.) });
        for _ in 0..500 {
            show(&mut s, &d, 100.);
            if s.job.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!((s.bucket, lines(&s, &d, &[]), lines(&s, &d, &[new])), (7, 12_001, 12_000));
        assert!(ids(&s).iter().all(|i| !old.contains(i)));
    }
}
