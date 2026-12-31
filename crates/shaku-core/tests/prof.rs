//! The profiler is one per process, so all of it is one test.
use shaku_core::prof::{self, FRAME, span};
use std::time::{Duration, Instant};

fn frame() {
    let _f = span(FRAME);
    for _ in 0..2 {
        let _a = span("scene");
        let _b = span("lines");
        std::thread::sleep(Duration::from_millis(1));
    }
    let _c = span("lines");
}

fn cost(n: u32) -> u128 {
    let t = Instant::now();
    for _ in 0..n {
        let _p = std::hint::black_box(span("x"));
    }
    t.elapsed().as_nanos() / n as u128
}

#[test]
fn profiler() {
    frame();
    assert!(prof::events().is_empty(), "nothing is kept while it is off");

    prof::set(true);
    frame();
    frame();
    std::thread::spawn(|| drop(span("autosave"))).join().unwrap();
    let rows = prof::tree(prof::events());
    let shape: Vec<_> = rows.iter().map(|r| (r.name, r.depth, r.count)).collect();
    assert_eq!(shape, [(FRAME, 0, 2), ("scene", 1, 4), ("lines", 2, 4), ("lines", 1, 2), ("autosave", 0, 1)]);
    assert!(rows[0].total >= rows[1].total && rows[1].total >= 4_000_000 && rows[0].max <= rows[0].total);
    assert_eq!(prof::frames(1).iter().filter(|e| e.name == FRAME).count(), 1);
    assert_eq!(prof::frames(1).len(), 6);
    assert_eq!(prof::frames(9).len(), 12);
    assert!(prof::table().contains("    lines"));

    let json: serde_json::Value = serde_json::from_str(&prof::trace()).unwrap();
    let e = json["traceEvents"].as_array().unwrap();
    assert_eq!((e.len(), &e[0]["name"], &e[0]["ph"]), (13, &"lines".into(), &"X".into()));
    assert_ne!(e[12]["tid"], e[0]["tid"]);

    // Switched while a span runs.
    let open = span("open");
    prof::set(false);
    drop(open);
    drop(span("late"));
    assert_eq!(prof::events().last().unwrap().name, "open");

    let off = cost(1_000_000);
    prof::set(true);
    let on = cost(200_000);
    prof::set(false);
    println!("a span costs {off} ns while off, {on} ns while on");
    assert_eq!(prof::events().len(), 1 << 16, "the ring does not grow");
    assert!(prof::table().contains("Only the last"));
    assert!(off < 200 && on < 20_000);
}
