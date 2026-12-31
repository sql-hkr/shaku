//! Pointer movement has to stay fluid in a large drawing. The limits are
//! generous so that a busy computer does not fail them.
use shaku_core::*;
use shaku_engine::{Session, find};
use std::time::Instant;

fn drawing(n: usize) -> Document {
    let mut d = Document::new();
    let mut x = 1u64;
    let mut r = |m: f64| {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (x >> 33) as f64 / (1u64 << 31) as f64 * m
    };
    for i in 0..n {
        let a = vec2(r(40000.0), r(28000.0));
        if i % 5 == 0 {
            d.add(Kind::Circle { c: a, r: 5.0 + r(150.0) });
        } else {
            d.add(Kind::Line { a, b: a + vec2(r(400.0) - 200.0, r(400.0) - 200.0) });
        }
    }
    d
}

fn time(name: &str, limit: f64, n: usize, mut f: impl FnMut(usize)) {
    let t = Instant::now();
    (0..n).for_each(&mut f);
    let ms = t.elapsed().as_secs_f64() * 1e3 / n as f64;
    println!("{name}: {ms:.2} ms");
    let slow = if cfg!(debug_assertions) { 20.0 } else { 1.0 };
    assert!(ms < limit * slow, "{name} takes {ms:.1} ms");
}

/// Taken in the middle of work, for the copies of unsaved drawings.
#[test]
fn snapshot() {
    let d = drawing(100_000);
    time("snapshot", 40.0, 10, |_| assert_eq!(d.snapshot().len(), d.len()));
}

#[test]
fn moving_the_pointer() {
    let mut s = Session::new(drawing(100_000));
    s.aperture = Some(300.0);
    let at = |i: usize| vec2(1000.0 + i as f64 * 371.0, 2000.0 + i as f64 * 233.0);
    time("idle", 30.0, 50, |i| {
        s.track(at(i));
    });
    // The whole drawing is a few hundred pixels wide, so thousands of objects are in reach.
    s.aperture = Some(3000.0);
    time("seen from afar", 3.0, 50, |i| {
        s.track(at(i));
        s.under(at(i));
    });
    s.aperture = Some(300.0);
    s.start(find("LINE").unwrap());
    time("first point", 30.0, 50, |i| {
        s.track(at(i));
    });
    s.click(vec2(100.0, 100.0));
    time("line preview", 40.0, 50, |i| {
        let p = s.track(at(i)).0;
        s.preview(p);
    });
    s.cancel();
    time("click on something", 60.0, 5, |i| {
        s.start(find("ERASE").unwrap());
        s.click(at(i));
        s.enter();
    });
    s.submit("SELECT ALL");
    s.enter();
    s.start(find("MOVE").unwrap());
    s.click(vec2(0.0, 0.0));
    time("moving everything", 400.0, 5, |i| {
        s.preview(at(i));
    });
}
