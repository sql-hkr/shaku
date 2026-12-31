use shaku_core::*;
use shaku_host::files;
use shaku_host::recovery::{Meta, Recovery};
use std::path::PathBuf;
use std::time::SystemTime;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("shaku-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }
    fn folders(&self) -> usize {
        std::fs::read_dir(&self.0).unwrap().flatten().filter(|e| e.path().is_dir()).count()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn drawing(lines: usize) -> Document {
    let mut d = Document::new();
    for i in 0..lines {
        d.add(Kind::Line { a: Vec2::ZERO, b: vec2(i as f64 + 1.0, 1.0) });
    }
    d.add(Kind::Text(Text::new(Vec2::ZERO, 3.0, "復元 😀")));
    d
}

fn meta(number: usize) -> Meta {
    let now = SystemTime::now();
    Meta { path: Some("/somewhere/図面.jww".into()), stamp: Some(now), r12: false, number, at: now }
}

#[test]
fn copies_outlive_the_program() {
    let root = Dir::new("outlive");
    let a = Recovery::start(&root.0).unwrap();
    assert!(a.found().is_empty());
    a.write(1, &drawing(2), meta(1));
    a.write(1, &drawing(5), meta(1));
    a.write(2, &drawing(1), meta(2));
    a.write(3, &drawing(1), meta(3));
    a.remove(3);

    // While the first program runs, a second one leaves its folder alone.
    let b = Recovery::start(&root.0).unwrap();
    assert!(b.found().is_empty());
    drop(b);
    assert_eq!(root.folders(), 1);
    drop(a);

    let mut c = Recovery::start(&root.0).unwrap();
    let found = c.found();
    let m: Vec<Meta> = found.iter().map(|f| f.meta.clone().unwrap()).collect();
    assert_eq!(m.iter().map(|m| m.number).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(m[0].path, meta(1).path);
    let (doc, report) = files::open(&found[0].file).unwrap();
    assert!(report.is_clean());
    assert_eq!(doc.len(), 6);
    assert!(doc.iter().map(|x| x.1).eq(drawing(5).iter().map(|x| x.1)));

    // A third program is not offered what the second one is asking about.
    assert!(Recovery::start(&root.0).unwrap().found().is_empty());

    // One is taken over, then this program is gone as well: both are still there.
    c.adopt(&found[0], 9).unwrap();
    assert_eq!(c.found().len(), 1);
    drop(c);
    let mut d = Recovery::start(&root.0).unwrap();
    assert_eq!(d.found().len(), 2);
    d.discard();
    assert!(d.found().is_empty());
    drop(d);
    assert_eq!(root.folders(), 0);
}

#[test]
fn damaged_copies_are_kept_and_named() {
    let root = Dir::new("damaged");
    let a = Recovery::start(&root.0).unwrap();
    a.write(1, &drawing(1), meta(1));
    drop(a);
    let file = Recovery::start(&root.0).unwrap().found()[0].file.clone();
    let half = std::fs::read(&file).unwrap();
    std::fs::write(&file, &half[..half.len() / 2]).unwrap();
    let b = Recovery::start(&root.0).unwrap();
    assert!(b.found()[0].meta.is_none());
    drop(b);
    assert!(file.exists());
}

#[test]
fn failures_are_reported() {
    let root = Dir::new("failures");
    let a = Recovery::start(&root.0).unwrap();
    std::fs::remove_dir_all(&root.0).unwrap();
    a.write(1, &drawing(1), meta(1));
    a.remove(1);
    let mut r = vec![];
    for _ in 0..200 {
        r.extend(a.results());
        std::thread::sleep(std::time::Duration::from_millis(10));
        if r.len() == 2 {
            break;
        }
    }
    assert!(r[0].is_err() && r[1].is_ok(), "{r:?}");
}
