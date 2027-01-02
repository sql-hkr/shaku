use serde_json::{Value, json};
use shaku_core::{Document, MODEL};
use shaku_host::mcp::Server;
use std::path::PathBuf;

struct T {
    s: Server,
    dir: PathBuf,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl T {
    fn new(name: &str) -> T {
        let dir = std::env::temp_dir().join(format!("shaku-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("root")).unwrap();
        T { s: Server::new(&dir.join("root")).unwrap(), dir }
    }
    fn send(&mut self, method: &str, params: Value) -> Value {
        let r = self.s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string()).unwrap();
        assert!(!r.contains('\n'));
        serde_json::from_str(&r).unwrap()
    }
    /// (is an error, first text)
    fn call(&mut self, tool: &str, args: Value) -> (bool, String) {
        let r = self.send("tools/call", json!({"name": tool, "arguments": args}));
        let r = &r["result"];
        (r["isError"] == true, r["content"][0]["text"].as_str().or(r["content"][0]["data"].as_str()).unwrap().to_string())
    }
    fn ok(&mut self, tool: &str, args: Value) -> String {
        let (e, t) = self.call(tool, args);
        assert!(!e, "{tool}: {t}");
        t
    }
    fn err(&mut self, tool: &str, args: Value) -> String {
        let (e, t) = self.call(tool, args);
        assert!(e, "{tool}: {t}");
        t
    }
}

#[test]
fn handshake() {
    let mut t = T::new("hello");
    let r = t.send("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "x", "version": "1"}}));
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert!(t.s.handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let tools = t.send("tools/list", json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(t.send("nope", json!({}))["error"]["code"], -32601);
    assert_eq!(t.send("tools/call", json!({"name": "nope"}))["error"]["code"], -32602);
    assert!(t.s.handle("{bad").unwrap().contains("-32700"));
    assert!(t.s.handle("[]").unwrap().contains("-32600"));
}

#[test]
fn draw_look_and_save() {
    let mut t = T::new("draw");
    let s = t.ok("draw", json!({"commands": "room: RECTANG 10,10 110,60\nCIRCLE room.c 10"}));
    assert!(s.contains("Added circle #2, polyline #1 (10,10 to 110,60)"), "{s}");
    assert!(s.contains("no problems"), "{s}");
    // Labels stay for the next call.
    assert!(t.ok("draw", json!({"commands": "MOVE room _ 0,0 5,0\nTEXT J MC room.c@0,20 3 0 \"A B\""})).contains("Changed #1"));
    let r = t.send("tools/call", json!({"name": "draw", "arguments": {"commands": "ERASE #3 _", "look": "all"}}));
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("Removed #3"));
    assert_eq!(r["result"]["content"][1]["type"], "image");
    for w in ["#1", "room", "sheet", "0,0 50,50", "#1-2"] {
        assert!(t.ok("look", json!({"what": w, "size": 300, "ids": true})).starts_with("iVBOR"), "{w}");
    }
    assert!(t.err("look", json!({"what": "nobody"})).contains("nobody"));
    let l = t.ok("list", json!({}));
    assert!(l.contains("unsaved") && l.contains("2 objects") && l.contains("#2 circle 60,35 r10") && l.contains("#1 pline 15,10 115,10 115,60 15,60 closed"), "{l}");
    assert!(!t.ok("list", json!({"type": "circle"})).contains("#1"));
    assert!(t.ok("list", json!({"limit": 1})).contains("more with offset 1"));
    t.err("open", json!({}));
    t.ok("save", json!({"path": "a.shaku, a.jww,a.dxf,a.pdf,a.svg,a.png"}));
    t.err("save", json!({"path": "a.dwg"}));
    t.ok("open", json!({}));
    assert!(t.err("save", json!({"path": "a.dxf"})).contains("overwrite"));
    t.ok("save", json!({"path": "b.dxf", "r12": true}));
    // What was written here is replaced without asking, what was found is not.
    t.ok("save", json!({}));
    t.ok("open", json!({"path": "a.jww"}));
    assert!(t.err("save", json!({})).contains("overwrite"));
    for f in ["a.shaku", "a.jww", "a.dxf"] {
        assert!(t.ok("open", json!({"path": f})).contains(" objects, "));
    }
    t.ok("draw", json!({"commands": "ERASE ALL _"}));
    assert!(t.ok("undo", json!({})).contains("Added"));
    assert!(t.ok("undo", json!({"redo": true})).contains("Removed #1-2"));
    assert!(t.err("undo", json!({"redo": true})).contains("nothing"));
}

#[test]
fn saving_again_keeps_the_version_before() {
    let mut t = T::new("again");
    let v = shaku_host::versions::Versions::at(&t.dir.join("versions"));
    t.s.versions = Some(v.clone());
    for n in 1..=3 {
        t.ok("draw", json!({"commands": format!("LINE 0,{n}0 50,{n}0")}));
        t.ok("save", json!({"path": "a.shaku", "overwrite": true}));
    }
    let list = v.list(&t.dir.join("root/a.shaku"));
    let lines: Vec<usize> = list.iter().map(|v| shaku_host::files::open(&v.file).unwrap().0.total()).collect();
    assert_eq!(lines, [2, 1]);
}

/// Somebody corrects the file in another program between two saves of the AI.
#[test]
fn what_others_have_saved_is_not_written_over() {
    let mut t = T::new("others");
    let p = t.dir.join("root/a.shaku");
    let change = |secs| std::fs::File::options().write(true).open(&p).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(secs)).unwrap();
    t.ok("draw", json!({"commands": "LINE 0,0 50,0"}));
    t.ok("save", json!({"path": "a.shaku"}));
    t.ok("save", json!({}));
    change(5);
    // Programs like to pass overwrite without having been asked to, so the first time it does not count.
    let s = t.err("save", json!({"path": "a.shaku", "overwrite": true}));
    assert!(s.contains("a.shaku has been saved by somebody else since"), "{s}");
    assert!(t.err("save", json!({})).contains("exists"));
    t.ok("save", json!({"overwrite": true}));
    t.ok("save", json!({}));
    // The same for a file that was opened. One that is gone can be written again.
    t.ok("open", json!({"path": "a.shaku"}));
    change(9);
    assert!(t.err("save", json!({"overwrite": true})).contains("somebody else"));
    std::fs::remove_file(&p).unwrap();
    t.ok("save", json!({}));
}

#[test]
fn what_differs_from_a_file() {
    let mut t = T::new("compare");
    t.ok("draw", json!({"commands": "LINE 0,0 50,0\nTEXT 20,20 3 0 50A"}));
    t.ok("save", json!({"path": "a.jww"}));
    let s = t.ok("draw", json!({"commands": "COMPARE a.jww"}));
    assert!(s.contains("The drawing is the same as a.jww"), "{s}");
    let s = t.ok("draw", json!({"commands": "ERASE #1\nCIRCLE 80,80 5\nCOMPARE a.jww"}));
    assert!(s.contains("Compared with a.jww as the older one: 1 added, 1 removed, 0 moved, 0 changed\n- 80,80 Added: Circle\n- 25,0 Removed: Line"), "{s}");
    // Only within its folder, and nothing that is not there.
    assert!(t.ok("draw", json!({"commands": "COMPARE ../../a.jww"})).contains("outside"));
    assert!(t.ok("draw", json!({"commands": "COMPARE b.jww"})).contains("Cannot open"));
}

#[test]
fn mistakes_keep_what_was_right() {
    let mut t = T::new("mistakes");
    let e = t.err("draw", json!({"commands": "LINE 20,20 50,20\n\nCIRCEL 5,5 3\nLINE 0,0 1,1"}));
    assert!(e.starts_with("Line 3 failed: CIRCEL 5,5 3") && e.contains("CIRCLE center radius") && e.contains("(1 command)") && e.contains("Added line #1"), "{e}");
    let e = t.err("draw", json!({"commands": "TEXT J XX 0,0 3 0 a"}));
    assert!(e.contains("Middle") && e.contains("Usage: TEXT"), "{e}");
    assert!(t.err("draw", json!({"commands": "SYMBOL MCCB 9,9"})).contains("SEQ_MCCB3"));
    assert!(t.err("draw", json!({"commands": "CIRCUIT 20,200 150 1 \"PBB:PB1 COIL:MC1\""})).contains("SEQ_PB_B"));
    assert!(t.err("draw", json!({"commands": "DOOR 30,20 10 N W"})).contains("No wall"));
    let s = t.ok("draw", json!({"commands": "MOVE #1 _ 5,5 5,5"}));
    assert!(s.contains("No objects changed"), "{s}");
    assert!(t.ok("draw", json!({"commands": "COILREF"})).contains("Line 1 changed nothing: COILREF"));
    assert!(t.ok("list", json!({})).contains("1 objects"));
}

#[test]
fn a_plan_in_one_call() {
    let mut t = T::new("plan");
    let s = t.ok("draw", json!({"commands": "DWGSCALE 100\nPAPER A3\nFRAME Plan A-1 \"\"\nDLINE W 150 10000,10000 19100,10000 19100,15460 10000,15460 C\n\
        MLINE W 120 15460,10000 15460,15460\nWALLJOIN 15000,9500 16000,10500\nWALLJOIN 15000,15000 16000,16000\n\
        DOOR 15460,12000 800 E S\nWINDOW 12700,10000 1600\nDOOR 10000,13000 900 E N\nDIMLINEAR 10000,10000 15460,10000 12000,9000\nDIMCONTINUE 19100,10000"}));
    assert!(s.contains("arc") && s.ends_with("Check: no problems."), "{s}");
}

#[test]
fn stays_inside_the_root() {
    let mut t = T::new("root");
    std::fs::write(t.dir.join("secret.dxf"), "0\nSECTION\n").unwrap();
    let abs = t.dir.join("secret.dxf");
    for p in ["../secret.dxf", abs.to_str().unwrap(), "sub/../../secret.dxf"] {
        t.err("open", json!({"path": p}));
        t.err("save", json!({"path": p, "overwrite": true}));
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&abs, t.dir.join("root/link.dxf")).unwrap();
        std::os::unix::fs::symlink(t.dir.join("new.dxf"), t.dir.join("root/dangling.dxf")).unwrap();
        std::os::unix::fs::symlink(&t.dir, t.dir.join("root/up")).unwrap();
        for p in ["link.dxf", "dangling.dxf", "up/new.dxf"] {
            assert!(t.err("save", json!({"path": p, "overwrite": true})).contains("outside"), "{p}");
        }
    }
    assert!(!t.dir.join("new.dxf").exists());
    assert_eq!(std::fs::read_to_string(abs).unwrap(), "0\nSECTION\n");
}

#[test]
fn schematic_check() {
    let mut t = T::new("check");
    let s = t.ok("draw", json!({"commands": "LADDER 20,200 100 20 2 1\nSYMBOL A T MC9 40,180\nSYMBOL SEQ_COIL T MC1 100,180\nSYMBOL SEQ_COIL T MC1 100,160\nSYMBOL SEQ_PL T PL1 320,200"}));
    for x in ["Contact MC9 (", "2 coils are called MC1", "Pin 1 of PL1", "Pin 2 of PL1"] {
        assert!(s.contains(x), "{x}: {s}");
    }
    // Only what is new is told, but `check` tells everything.
    let s = t.ok("draw", json!({"commands": "LINE 200,50 220,50\nLINE 220.1,50 240,50"}));
    assert!(s.contains("should meet") && !s.contains("MC9"), "{s}");
    assert!(t.ok("check", json!({})).contains("MC9"));
    // Contacts of a thermal relay have no coil to look for.
    t.ok("draw", json!({"commands": "SYMBOL THR_B T THR1 60,140\nSYMBOL SEQ_B T THR2 90,140"}));
    assert_eq!(t.ok("check", json!({})).matches("has no coil").count(), 1);
}

#[test]
fn a_file_that_is_cut_off_says_so() {
    let mut t = T::new("cut");
    t.ok("draw", json!({"commands": "LINE 0,0 50,0\nTEXT 0,20 5 0 \"階段　上\""}));
    assert!(t.ok("list", json!({})).contains("階段　上"));
    t.ok("save", json!({"path": "part.dxf"}));
    let file = t.dir.join("root/part.dxf");
    let whole = std::fs::read(&file).unwrap();
    t.ok("draw", json!({"commands": "XATTACH \"part.dxf\" 200,0 1"}));
    t.ok("save", json!({"path": "whole.shaku"}));
    std::fs::write(&file, &whole[..whole.len() - 60]).unwrap();
    // The copy in the drawing is better than what is left of the file.
    let s = t.ok("open", json!({"path": "whole.shaku"}));
    assert!(s.contains("part.dxf"), "{s}");
    let s = t.ok("draw", json!({"commands": "ERASE ALL _\nXATTACH \"part.dxf\" 0,0 1"}));
    assert!(s.contains("Not carried over: the end of the file"), "{s}");
    let s = t.ok("open", json!({"path": "part.dxf", "discard": true}));
    assert!(s.contains("Not carried over: the end of the file"), "{s}");
}

#[test]
fn a_jww_version_nobody_tried_says_so() {
    let mut t = T::new("version");
    t.ok("draw", json!({"commands": "LINE 0,0 50,0"}));
    t.ok("save", json!({"path": "a.jww"}));
    let file = t.dir.join("root/a.jww");
    let mut b = std::fs::read(&file).unwrap();
    assert!(!t.ok("open", json!({"path": "a.jww"})).contains("tried"));
    b[8..12].copy_from_slice(&1999u32.to_le_bytes());
    std::fs::write(&file, b).unwrap();
    let s = t.ok("open", json!({"path": "a.jww"}));
    assert!(s.contains("version 19.99") && s.contains("1 object"), "{s}");
    let s = t.ok("draw", json!({"commands": "XATTACH \"a.jww\" 0,0 1"}));
    assert!(s.contains("version 19.99"), "{s}");
}

/// What could not be read is in the file until it is saved over.
#[test]
fn saving_over_says_what_goes() {
    let mut t = T::new("lossy");
    let file = t.dir.join("root/plan.dxf");
    let leader = "0\nMULTILEADER\n8\n0\n";
    let whole = format!("0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n9\n21\n0\n{}0\nENDSEC\n0\nEOF\n", leader.repeat(12));
    std::fs::write(&file, &whole).unwrap();
    t.ok("open", json!({"path": "plan.dxf"}));
    // Nothing goes from a new file.
    let s = t.ok("save", json!({"path": "copy.dxf"}));
    assert!(!s.contains("MULTILEADER"), "{s}");
    // Going back to the first one still does, also when the AI says overwrite at once.
    let s = t.err("save", json!({"path": "plan.dxf", "overwrite": true}));
    assert!(s.contains("removes what Shaku could not read: MULTILEADER × 12") && !s.contains('\n'), "{s}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), whole);
    t.ok("save", json!({"path": "plan.dxf", "overwrite": true}));
    assert!(!std::fs::read_to_string(&file).unwrap().contains("MULTILEADER"));
    // Said once, and never where all was read.
    t.ok("save", json!({}));
    t.ok("open", json!({"path": "plan.dxf"}));
    t.ok("save", json!({"overwrite": true}));
}

#[test]
fn check_finds_and_helps() {
    let mut t = T::new("finds");
    let mut new = |c: &str| {
        t.ok("open", json!({"discard": true}));
        t.ok("draw", json!({"commands": c}))
    };
    assert!(new("LINE 50,50 80,50\nLINE 50,50 80,50").contains("ERASE #2"));
    assert!(new("TEXT 50,50 5 0 Hello\nTEXT 52,51 5 0 World").contains("overlap"));
    assert!(new("TEXT 50,50 5 0 Hello\nLINE 40,52 90,52").contains("is crossed by #2"));
    assert!(new("TEXT 50,50 1 0 Hello").contains("too small"));
    assert!(new("LINE -50,0 50,0").contains("MOVE ALL _ all.c sheet.c"));
    assert!(new("LINE 0,0 9000,0").contains("1:30"));
    assert!(new("FRAME A B C\nLINE 5,50 50,50").contains("Beyond the frame"));
    assert!(new("FRAME A B C\nLINE 300,20 350,20").contains("Over the title block"));
    let s = new("SYMBOL PB_A T PB1 50,50\nSYMBOL COIL T MC1 90,50\nWIRE PB1.2 83,50");
    assert!(s.contains("2 short of pin 1 of MC1 (#2) at 85,50"), "{s}");
    let s = new("SYMBOL PB_A T PB1 50,50\nSYMBOL COIL T MC1 90,80\nWIRE PB1.2 MC1.1\nWIRE PB1.1 MC1.2");
    assert!(!s.contains("Pin") && !s.contains("Wire #"), "{s}");
    // The rails of a circuit with one rung are not loose, a branch to nowhere is.
    let s = new("CIRCUIT 40,250 150 1 \"PB_A:PB1 COIL:MC1\"");
    assert!(s.contains("no problems"), "{s}");
    assert!(new("CIRCUIT 40,250 150 1 \"PB_A:PB1 COIL:MC1\"\nWIRE 100,235 100,215").contains("ends at 100,215 without a connection"));
}

#[test]
fn pins_on_pipes_are_connected() {
    let mut t = T::new("pipes");
    let mut new = |c: &str| {
        t.ok("open", json!({"discard": true}));
        t.ok("draw", json!({"commands": c}))
    };
    let s = new("PIPE 50,50 150,50\nSYMBOL PI_GATE 100,50\nLINE 60,100 95,100\nSYMBOL PI_BALL 100,100\nLINE 105,100 140,100");
    assert!(s.ends_with("Check: no problems."), "{s}");
    // Lamps and outlets need no wires in a plan, nor all nozzles of a tank a pipe.
    let s = new("DWGSCALE 50\nSYMBOL WR_LIGHT 5000,5000\nSYMBOL PI_TANKC 9000,5000\nSYMBOL FU_TABLE4 5000,5000");
    assert!(s.ends_with("Check: no problems."), "{s}");
    let s = new("PIPE 50,50 150,50\nSYMBOL PI_GATE 100,80");
    assert!(s.contains("not connected"), "{s}");
}

#[test]
fn help_is_short() {
    let mut t = T::new("help");
    assert!(t.ok("help", json!({"topic": "コイル"})).contains("COIL"));
    assert!(t.ok("help", json!({"topic": "fillet"})).starts_with("FILLET [R radius]"));
    assert!(t.ok("help", json!({"topic": "valve, nonsense"})).contains("Nothing about"));
    assert!(t.ok("help", json!({"topic": "symbols, PARTS"})).contains("PB_A") );
    assert!(t.ok("help", json!({"topic": "cursor"})).contains("^ahead,left"));
    let n = t.ok("help", json!({})).len();
    assert!(n < 4000, "{n}");
    assert!(t.ok("help", json!({"topic": "symbols"})).len() < 4600);
    let one = t.ok("help", json!({"topic": "symbols piping"}));
    assert!(one.contains("PI_…: VALVE") && one.lines().count() == 1, "{one}");
    // Every client carries this along all the time.
    let n = t.send("tools/list", json!({})).to_string().len();
    assert!(n < 7200, "{n}");
}

#[test]
fn window_follows_and_points() {
    use shaku_host::live::{Change, Watcher};
    let mut t = T::new("live");
    let folder = t.dir.join("live");
    t.s.show_in_windows(&folder).unwrap();
    t.ok("draw", json!({"commands": "LINE 20,20 50,20\nCIRCLE 50,50 5\nERASE #1 _"}));
    let mut w = Watcher::start(&folder).unwrap();
    let next = |w: &mut Watcher| {
        for _ in 0..200 {
            if let Some(c) = w.poll().pop() {
                return c;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("nothing came");
    };
    let Change::Drawing(dir, doc, news) = next(&mut w) else { panic!() };
    assert_eq!((doc.len(), &news.ids[..], news.was.len()), (1, &[2][..], 1));
    assert!(doc.get(2).is_some() && news.was[0].id == 2 && news.was[0].before.is_none() && (news.from, news.step) == (0, 1));
    assert!(news.said.contains("CIRCLE 50,50 5"));
    shaku_host::live::select(&dir, &[2]);
    assert!(t.send("tools/call", json!({"name": "check"}))["result"]["content"][1]["text"].as_str().unwrap().contains("selected #2"));
    assert!(t.ok("list", json!({"what": "selected"})).contains("#2 circle"));
    // The last state arrives even when the server has gone.
    t.ok("draw", json!({"commands": "LINE 20,20 50,20"}));
    t.s = Server::new(&t.dir.join("root")).unwrap();
    let Change::Ended(d) = next(&mut w) else { panic!() };
    assert!(d == dir && !dir.exists());
}

/// Twelve changes in four calls. Three are taken back in the window while the AI waits.
#[test]
fn changes_are_taken_back_while_the_ai_waits() {
    use shaku_host::live::{Ask, Change, Watcher, ask};
    use std::io::{BufRead, BufReader, Write};
    let t = T::new("back");
    let (root, folder) = (t.dir.join("root"), t.dir.join("live"));
    let mut w = Watcher::start(&folder).unwrap();
    let mut next = move || {
        for _ in 0..300 {
            if let Some(Change::Drawing(dir, doc, news)) = w.poll().pop() {
                return (dir, doc, news);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("nothing came");
    };
    // The server at work, with pipes in place of an app.
    let ((from_ai, mut ai), (from_server, server)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
    let mut answers = BufReader::new(from_server).lines();
    std::thread::scope(|scope| {
        let at_work = scope.spawn(move || {
            let mut s = Server::new(&root).unwrap();
            s.show_in_windows(&folder).unwrap();
            s.serve(BufReader::new(from_ai), server).unwrap();
        });
        let mut call = |tool: &str, args: Value| {
            writeln!(ai, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}})).unwrap();
            answers.next().unwrap().unwrap()
        };
        let mut steps = vec![];
        for n in 0..4 {
            let lines: Vec<String> = (0..3).map(|i| format!("LINE {0},{1} {0},{2}", i * 100, n * 100, n * 100 + 50)).collect();
            call("draw", json!({"commands": lines.join("\n")}));
            let (dir, doc, news) = next();
            assert_eq!(doc.total(), 3 * (n + 1));
            steps.push((dir, news.from, news.step, news.ids.clone()));
        }
        let take = |call: usize, id: u64, back: bool| {
            let (dir, from, to, _) = &steps[call];
            ask(dir, &if back { Ask { ids: vec![id], from: *to, to: *from } } else { Ask { ids: vec![id], from: *from, to: *to } });
        };
        // Nobody calls the server now.
        for (n, (call, id)) in [(0, 2), (1, 5), (3, 12)].into_iter().enumerate() {
            take(call, id, true);
            let (_, doc, news) = next();
            assert!(doc.total() == 11 - n && doc.get(id).is_none() && news.said.is_empty() && !news.saved);
        }
        take(1, 5, false);
        assert_eq!(next().1.all_ids(), [1, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
        // Asking twice, or for what is not so any longer, does nothing.
        take(1, 5, false);
        // Undoing would bring them back behind the back of the user.
        let r = call("undo", json!({}));
        assert!(r.contains("Nothing was undone.") && r.contains("The user has taken back changes of yours in the window; leave it at that. Removed #2,#12."), "{r}");
        // It is told once.
        let r = call("list", json!({"limit": 0}));
        assert!(r.contains("10 objects") && !r.contains("taken back"), "{r}");
        assert!(call("undo", json!({})).contains("The last step was the user's"));
        call("draw", json!({"commands": "ERASE #1 _"}));
        next();
        // An object that has been changed again stays as it is.
        take(0, 1, true);
        take(0, 3, true);
        assert_eq!(next().1.all_ids(), [4, 5, 6, 7, 8, 9, 10, 11]);
        drop(ai);
        at_work.join().unwrap();
    });
}

#[test]
fn check_looks_through_viewports() {
    let mut t = T::new("views");
    let mut new = |c: &str| {
        t.ok("open", json!({"discard": true}));
        t.ok("draw", json!({"commands": c}))
    };
    // 25 at 1:100 is 0.25 mm, though it was drawn for 1:10. The model and the sheet have their own ranges.
    let s = new("DWGSCALE 10\nRECTANG 0,0 9000,6000\nTEXT 100,100 25 0 tiny\nLAYOUT N A\nLAYOUT S A\nMVIEW S 100 20,20 200,200");
    assert!(s.contains("A: Less than 1.5 mm high on paper, too small to read in viewport #3 (1:100): #2"), "{s}");
    assert!(s.starts_with("Added polyline #1, text #2 (0,0 to 9000,6000). Added on A: viewport #3 (20,20 to 200,200)."), "{s}");
    // The other way round, letters for 1:100 are fine at 1:10 even where the model is set to 1:200.
    let s = new("DWGSCALE 200\nTEXT 0,0 250 0 a\nLAYOUT N A\nLAYOUT S A\nMVIEW S 100 20,20 200,200");
    assert!(s.contains("Check: no problems"), "{s}");
    // 180 mm at 1:10 are 1800 of 9000; 9000 / 180 asks for 1:50.
    let s = new("RECTANG 0,0 9000,6000\nCIRCLE 4500,3000 100\nLAYOUT N A\nLAYOUT S A\nMVIEW S 10 20,20 200,200");
    assert!(s.contains("- Cut off or missing in every viewport: #1; #3 on A (1:10) would need 1:50"), "{s}");
    // With the whole next to it, a detail may cut off what it likes, and what is frozen is not missing.
    let whole = "RECTANG 0,0 9000,6000\nLAYOUT N A\nLAYOUT S A\nMVIEW S 50 20,20 210,200\n";
    let s = new(&format!("{whole}MVIEW NE 0,0 1000,1000 S 10 220,20"));
    assert!(s.contains("Check: no problems"), "{s}");
    let s = new(&format!("{whole}VPLAYER F 0 L _"));
    assert!(s.contains("Check: no problems"), "{s}");
    // The plan is at 25 to 205 by 50 to 170. A detail over its corner is a mistake, one in its empty middle is not.
    let s = new(&format!("{whole}MVIEW NE 0,0 1000,1000 S 10 150,100"));
    assert!(s.contains("A: Viewports #2 and #3 are on top of each other (150,100 to 210,200)"), "{s}");
    let s = new(&format!("{whole}MVIEW NE 0,0 300,300 S 10 100,100"));
    assert!(s.contains("Check: no problems"), "{s}");
    assert!(new(&format!("{whole}MVIEW NE 0,0 1000,1000 S 10 150,100\nMVIEW OFF L _")).contains("Check: no problems"));
}

#[test]
fn a_window_can_tell_two_quick_changes_apart() {
    use shaku_host::live::{Feed, News, Watcher};
    let root = T::new("quick").dir.join("live");
    let feed = Feed::start(&root).unwrap();
    let _w = Watcher::start(&root).unwrap();
    let file = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).find(|p| p.is_dir()).unwrap().join("drawing.shaku");
    let time = || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    let mut times = vec![];
    for _ in 0..5 {
        feed.publish(&Document::new(), News::default());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while time().is_none() || time() == times.last().copied() {
            assert!(std::time::Instant::now() < end, "{times:?}");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        times.extend(time());
    }
    // Times of files move in steps of up to 16 ms.
    assert!(times.windows(2).all(|t| t[1].duration_since(t[0]).unwrap().as_millis() >= 16), "{times:?}");
}

#[test]
fn layouts_are_told_shown_and_followed() {
    use shaku_host::live::{Change, Watcher};
    let mut t = T::new("layouts");
    let folder = t.dir.join("live");
    t.s.show_in_windows(&folder).unwrap();
    let mut w = Watcher::start(&folder).unwrap();
    let s = t.ok("draw", json!({"commands": "RECTANG 0,0 9000,6000\nLAYOUT N A1\nLAYOUT S A1\nPAPER A1\nMVIEW F\nFRAME t n a"}));
    // 9000 x 6000 on 821 x 574 is 1:10.96 and 1:10.45, so 1:20 in usual scales.
    assert!(s.contains("Added polyline") || s.contains("polyline #1"), "{s}");
    assert!(s.contains("You are on the layout A1.") && s.contains("Check: no problems"), "{s}");
    assert!(t.ok("list", json!({})).contains("viewport 10,10 831,584 1:20 shows"));
    let s = t.ok("list", json!({"what": "model", "limit": 0}));
    assert!(!s.contains("viewport"), "{s}");
    assert!(t.ok("list", json!({"limit": 0})).contains("Layouts: A1 (841x594 mm, "));
    // Only going back: nothing has changed, but the window follows.
    let s = t.ok("draw", json!({"commands": "MODEL"}));
    assert_eq!(s, "No objects changed.\nYou are in the model.");
    let mut last = None;
    for _ in 0..200 {
        for c in w.poll() {
            if let Change::Drawing(_, d, news) = c {
                assert_eq!(d.total(), news.ids.len());
                last = Some(d.space());
            }
        }
        if last == Some(MODEL) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(last, Some(MODEL));
    // A sheet can be seen from the model by its name, and is checked from there too.
    let r = t.send("tools/call", json!({"name": "look", "arguments": {"what": "a1", "size": 300}}));
    assert!(r["result"]["content"][1]["text"].as_str().unwrap().starts_with("Picture of 0,0 to 841,594"), "{r}");
    let s = t.ok("draw", json!({"commands": "LAYOUT S A1\nLINE 0,0 -50,-50\nMODEL"}));
    assert!(s.contains("A1: Beyond the sheet"), "{s}");
    t.ok("undo", json!({}));
    t.ok("save", json!({"path": "a.pdf,a.dxf,a.shaku"}));
    assert!(t.ok("save", json!({"path": "a.jww"})).contains("Only the model was written, not the 1 layouts"));
    assert!(t.ok("open", json!({"path": "a.dxf", "discard": true})).contains("Layouts: A1 (841x594 mm"));
}

#[test]
fn a_window_shows_what_a_short_connection_drew() {
    use shaku_host::live::{Change, Watcher};
    let mut t = T::new("live-short");
    let folder = t.dir.join("live");
    let start = std::time::SystemTime::now();
    let mut w = Watcher::start(&folder).unwrap();
    t.s.show_in_windows(&folder).unwrap();
    t.ok("draw", json!({"commands": "CIRCLE 50,50 5"}));
    t.s = Server::new(&t.dir.join("root")).unwrap();
    // As if it had been written at once on Windows, where the times of files are behind the clock.
    let dir = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).find(|p| p.is_dir()).unwrap();
    let f = std::fs::File::options().write(true).open(dir.join("drawing.shaku")).unwrap();
    f.set_modified(start - std::time::Duration::from_millis(16)).unwrap();
    drop(f);
    // The server came and went between two looks.
    let c = w.poll();
    assert!(matches!(&c[..], [Change::Drawing(a, doc, _), Change::Ended(b)] if a == b && doc.len() == 1 && !a.exists()));
    assert!(w.poll().is_empty());
}

#[test]
fn a_window_opens_for_the_first_drawing_only() {
    let n = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut s = Server::new(&std::env::temp_dir()).unwrap();
    let m = n.clone();
    s.at_first_drawing(move || m.set(m.get() + 1));
    let mut call = |name: &str, args: &str| s.handle(&format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#)).unwrap();
    call("help", "{}");
    call("draw", r#"{"commands":"LAYER M walls"}"#);
    assert_eq!(n.get(), 0);
    call("draw", r#"{"commands":"LINE 0,0 100,0"}"#);
    call("draw", r#"{"commands":"LINE 0,0 0,100"}"#);
    assert_eq!(n.get(), 1);
}

#[test]
fn a_cursor_of_its_own() {
    use shaku_host::live::{Change, Watcher};
    let mut t = T::new("cursor");
    let folder = t.dir.join("live");
    let mut w = Watcher::start(&folder).unwrap();
    t.s.show_in_windows(&folder).unwrap();
    let mut next = || {
        for _ in 0..200 {
            if let Some(Change::Drawing(_, _, n)) = w.poll().pop() {
                return n;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("nothing came");
    };
    // Without one the window shows where the last point was, and who draws.
    t.send("initialize", json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "claude-code", "version": "2"}}));
    t.ok("draw", json!({"commands": "RECTANG 20,20 120,80"}));
    let n = next();
    assert_eq!((n.cursor.unwrap().at, &*n.who), (shaku_core::vec2(120., 80.), "Claude"));
    assert!(t.err("look", json!({"what": "cursor"})).contains("CURSOR x,y"));
    // It stays between calls, and a move alone is told as well.
    let s = t.ok("draw", json!({"commands": "CURSOR 20,50"}));
    assert!(s.contains("on #1; ahead 100 #1"), "{s}");
    let n = next();
    assert!(n.was.is_empty() && n.cursor.unwrap().at == shaku_core::vec2(20., 50.));
    t.ok("draw", json!({"commands": "LINE ^ ^F"}));
    assert!(t.ok("list", json!({"what": "cursor"})).contains("line 20,50 120,50"));
    assert!(!t.ok("look", json!({"what": "cursor"})).is_empty());
    // Of several places only the last is told, with what was drawn after it.
    let s = t.ok("draw", json!({"commands": "CURSOR 40,60\nCURSOR 20,60\nLINE 60,55 60,65\nFOR i IN 1..3: CURSOR ^0,0"}));
    assert!(s.matches("heading").count() == 1 && s.contains("on #1; ahead 40 #3"), "{s}");
    assert!(!t.ok("draw", json!({"commands": "CURSOR 30,50\nCURSOR OFF"})).contains("heading"));
}

#[test]
fn files_within_drawings() {
    let mut t = T::new("within");
    let root = t.dir.join("root");
    // Two by one pixels: red and blue.
    std::fs::write(root.join("a.png"), shaku_render::png::encode_rgba(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap()).unwrap();
    std::fs::write(root.join("not.png"), "text").unwrap();
    std::fs::write(t.dir.join("secret.png"), std::fs::read(root.join("a.png")).unwrap()).unwrap();
    let s = t.ok("draw", json!({"commands": "RECTANG 0,0 100,50\nIMAGEATTACH \"a.png\" 10,10 40"}));
    assert!(s.contains("Placed a.png at 40 × 20") && s.contains("Added"), "{s}");
    // One call is one step.
    t.ok("undo", json!({}));
    assert!(t.ok("list", json!({})).contains("empty") || !t.ok("list", json!({})).contains("pline"));
    t.ok("undo", json!({"redo": true}));
    let l = t.ok("list", json!({}));
    assert!(l.contains("pline") && l.contains("image"), "{l}");
    assert!(t.ok("draw", json!({"commands": "IMAGEATTACH \"not.png\" 0,0 10"})).contains("not a PNG"));
    assert!(t.ok("draw", json!({"commands": "IMAGEATTACH \"../secret.png\" 0,0 10"})).contains("outside"));

    // A part as a file of its own, which is not written over.
    let s = t.ok("draw", json!({"commands": "WBLOCK \"part.shaku\" O 0,0 #1 _"}));
    assert!(s.contains("Wrote") && root.join("part.shaku").exists(), "{s}");
    assert!(t.ok("draw", json!({"commands": "WBLOCK \"part.shaku\" O 0,0 #1 _"})).contains("exists already"));
    let s = t.ok("draw", json!({"commands": "XATTACH \"part.shaku\" 200,0 2"}));
    assert!(s.contains("Attached part (1 objects)") && s.contains("200,0 to 400,100"), "{s}");
    t.ok("save", json!({"path": "whole.shaku"}));
    // What is attached follows its file.
    t.ok("open", json!({"path": "part.shaku"}));
    t.ok("draw", json!({"commands": "LINE 0,0 0,90"}));
    t.ok("save", json!({"path": "part.shaku", "overwrite": true}));
    t.ok("open", json!({"path": "whole.shaku"}));
    assert!(t.ok("list", json!({})).contains("400,180"), "{}", t.ok("list", json!({})));
    // Two drawings that have each other come to an end.
    t.ok("open", json!({"path": "part.shaku"}));
    t.ok("draw", json!({"commands": "XATTACH \"whole.shaku\" 0,500 1"}));
    t.ok("save", json!({"path": "part.shaku", "overwrite": true}));
    for _ in 0..6 {
        t.ok("open", json!({"path": "whole.shaku"}));
        t.ok("save", json!({"path": "whole.shaku", "overwrite": true}));
        t.ok("open", json!({"path": "part.shaku"}));
        t.ok("save", json!({"path": "part.shaku", "overwrite": true}));
    }
    assert!(std::fs::metadata(root.join("whole.shaku")).unwrap().len() < 100_000);
    // One outside of the folder is not read, not even if the drawing says so, but the one beside it is.
    let outside = root.parent().unwrap().join(format!("outside-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    let mut d = shaku_host::files::open(&root.join("whole.shaku")).unwrap().0;
    std::fs::copy(root.join("whole.shaku"), outside.join("part.shaku")).unwrap();
    std::sync::Arc::make_mut(d.tables_mut().blocks.get_mut("part").unwrap()).source = Some(outside.join("part.shaku").display().to_string());
    shaku_io::save(&d, &root.join("led.shaku"), shaku_io::Format::Shaku).unwrap();
    assert!(!t.ok("open", json!({"path": "led.shaku"})).contains("not found"));
    std::fs::rename(root.join("part.shaku"), root.join("other.shaku")).unwrap();
    assert!(t.ok("open", json!({"path": "led.shaku"})).contains("not found"));
    std::fs::rename(root.join("other.shaku"), root.join("part.shaku")).unwrap();
    std::fs::remove_dir_all(&outside).unwrap();
    for p in [r"\\server\share\x.shaku", "//server/share/x.shaku"] {
        assert!(t.err("open", json!({"path": p})).contains("outside"), "{p}");
    }
    // Without the file it stays as it was saved.
    std::fs::remove_file(root.join("part.shaku")).unwrap();
    let s = t.ok("open", json!({"path": "whole.shaku", "discard": true}));
    assert!(s.contains("not found") && s.contains("3 objects"), "{s}");
}

/// The picture at the top of the README shows the version and an example. `scripts/icon-macos.sh` renews it.
#[test]
fn the_banner_is_up_to_date() {
    let banner = include_str!("../../../docs/banner.svg").replace("<tspan class=\"c\">", "").replace("</tspan>", "");
    assert!(banner.contains(concat!("v", env!("CARGO_PKG_VERSION"), "<")));
    for l in include_str!("../../../examples/motor-starter.txt").lines().filter(|l| !l.starts_with(';')) {
        assert!(banner.contains(&format!(">{l}")), "{l}");
    }
}
