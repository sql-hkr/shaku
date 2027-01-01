use shaku_core::*;
use shaku_host::files::{self, Loss};
use shaku_host::recovery::{Meta, Recovery};
use shaku_host::versions::{NUMBER, Versions};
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
    Meta { path: Some("/somewhere/図面.jww".into()), stamp: Some(now), r12: false, number, at: now, loss: None }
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

#[test]
fn saving_over_a_file_keeps_what_was_there() {
    let root = Dir::new("versions");
    let (work, v) = (root.0.join("現場"), Versions::at(&root.0.join("versions")));
    std::fs::create_dir_all(&work).unwrap();
    let p = work.join("図面.jww");
    let save = |lines: usize| {
        let b = files::encode(&drawing(lines), &p, false, shaku_render::Look::PAPER).unwrap();
        assert!(files::write(&p, &b, Some(&v)).unwrap().is_none());
        b
    };
    let first = save(1);
    assert!(v.list(&p).is_empty());
    let saved = std::fs::metadata(&p).unwrap().modified().unwrap();
    save(2);
    // Nothing new, nothing kept.
    save(2);
    save(3);
    // Another program finds them, the newest first, byte for byte and with the time they were saved.
    let v = Versions::at(&root.0.join("versions"));
    let list = v.list(&p);
    assert_eq!(list.len(), 2);
    assert_eq!(std::fs::read(&list[1].file).unwrap(), first);
    assert!(saved.duration_since(list[1].at).unwrap().as_millis() < 1);
    let lines: Vec<usize> = list.iter().map(|v| files::open_of(&v.file, &p).unwrap().0.total() - 1).collect();
    assert_eq!(lines, [2, 1]);
    // Nothing lies about beside the drawing, and a drawing of that name elsewhere has none.
    assert_eq!(std::fs::read_dir(&work).unwrap().count(), 1);
    assert!(v.list(&root.0.join("図面.jww")).is_empty());
    // They are there when the file is gone.
    std::fs::remove_file(&p).unwrap();
    assert_eq!(v.list(&p), list);
}

#[test]
fn as_many_versions_as_chosen() {
    let root = Dir::new("number");
    let (v, p) = (Versions::at(&root.0.join("versions")), root.0.join("a.dxf"));
    std::fs::create_dir_all(&root.0).unwrap();
    assert_eq!(v.number(), NUMBER);
    v.choose(3).unwrap();
    let save = |n: usize| assert!(files::write(&p, n.to_string().as_bytes(), Some(&v)).unwrap().is_none());
    let kept = || v.list(&p).iter().map(|v| std::fs::read_to_string(&v.file).unwrap()).collect::<Vec<_>>();
    (0..6).for_each(save);
    assert_eq!(kept(), ["4", "3", "2"]);
    // With none, those there stay as they are.
    v.choose(0).unwrap();
    save(6);
    assert_eq!(kept(), ["4", "3", "2"]);
    v.choose(2).unwrap();
    save(7);
    assert_eq!(kept(), ["6", "4"]);
    // Exports can be made again.
    let pdf = root.0.join("a.pdf");
    (0..2).for_each(|n: u8| assert!(files::write(&pdf, &[n], Some(&v)).unwrap().is_none()));
    assert!(v.list(&pdf).is_empty());
}

#[test]
fn a_version_that_cannot_be_kept_does_not_stop_saving() {
    let root = Dir::new("unkept");
    std::fs::create_dir_all(&root.0).unwrap();
    let (p, file) = (root.0.join("a.jww"), root.0.join("versions"));
    std::fs::write(&file, "in the way").unwrap();
    std::fs::write(&p, "old").unwrap();
    let said = files::write(&p, b"new", Some(&Versions::at(&file))).unwrap().unwrap().to_string();
    assert!(said.contains("could not be kept"), "{said}");
    assert_eq!(std::fs::read(&p).unwrap(), b"new");
}

#[test]
fn what_a_file_would_lose_is_remembered() {
    let root = Dir::new("loss");
    std::fs::create_dir_all(&root.0).unwrap();
    let (file, other) = (root.0.join("a.dxf"), root.0.join("b.dxf"));
    std::fs::write(&file, "x").unwrap();
    std::fs::write(&other, "x").unwrap();
    let mut r = shaku_io::Report::default();
    assert!(Loss::of(&file, &r).is_none());
    // These are written again as they were.
    r.skip("picture data");
    assert!(Loss::of(&file, &r).is_none());
    r.skip("MULTILEADER");
    let loss = Loss::of(&file, &r).unwrap();
    assert_eq!(loss.by(&file).unwrap(), "MULTILEADER × 1");
    assert_eq!(loss.by(&root.0.join("../").join(root.0.file_name().unwrap()).join("a.dxf")).unwrap(), "MULTILEADER × 1");
    assert!(loss.by(&other).is_none() && loss.by(&root.0.join("new.dxf")).is_none());

    // Also over a restart, and a copy of an older version has none.
    let copies = root.0.join("copies");
    let a = Recovery::start(&copies).unwrap();
    a.write(1, &drawing(1), Meta { loss: Some(loss.clone()), ..meta(1) });
    a.write(2, &drawing(1), meta(2));
    drop(a);
    let b = Recovery::start(&copies).unwrap();
    let found: Vec<Option<Loss>> = b.found().iter().map(|f| f.meta.clone().unwrap().loss).collect();
    assert_eq!(found, [Some(loss), None]);
}
