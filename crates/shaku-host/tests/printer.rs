//! The whole way to the printer, with a script in place of `lp`.
#![cfg(unix)]
use shaku_core::*;
use shaku_host::printer::send_with;
use shaku_render::print::Setup;
use std::os::unix::fs::PermissionsExt;

#[test]
fn a_sheet_is_sent() {
    let dir = std::env::temp_dir().join(format!("shaku-lp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = |name: &str, text: &str| {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let good = script("good", "#!/bin/sh\ncd \"$(dirname \"$0\")\"\nprintf '%s\\n' \"$@\" > args\ncat > job.pdf\necho request id is P-1\n");
    let bad = script("bad", "#!/bin/sh\necho 'lp: no such printer' >&2\nexit 1\n");

    let mut d = Document::new();
    for i in 0..20_000 {
        d.add(Kind::Line { a: vec2(0., i as f64 / 100.0), b: vec2(400., 280.) });
    }
    let run = |p: &std::path::Path| send_with(p.as_os_str(), &d, &Setup::default(), "Office", "-図面 1", 2);
    assert_eq!(run(&good), Ok("request id is P-1".into()));
    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    assert_eq!(args.lines().take(6).collect::<Vec<_>>(), ["-d", "Office", "-n", "2", "-t", "-図面 1"]);
    let pdf = std::fs::read(dir.join("job.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF") && pdf.ends_with(b"%%EOF\n"));
    // Upright, although the drawing is wide.
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/MediaBox [0 0 841.890 1190.551]"), "{}", &text[..400]);
    // It does not even read the drawing, which must not matter.
    assert_eq!(run(&bad), Err("lp: no such printer".into()));
    assert!(run(&dir.join("missing")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
