//! Sending sheets to a printer. macOS and Linux share CUPS and its programs; elsewhere, and
//! without a printer, the sheet opens in the PDF viewer, which can print it.
use shaku_core::Document;
use shaku_render::{pdf, print};
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printers {
    pub names: Vec<String>,
    /// That of the system.
    pub default: Option<String>,
}

/// May take a while when a print server does not answer.
pub fn find() -> Printers {
    if !cfg!(unix) {
        return Printers::default();
    }
    let run = |flag: &str| {
        let out = Command::new("lpstat").arg(flag).env("LC_ALL", "C").stdin(Stdio::null()).output();
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    parse(&run("-e"), &run("-d"))
}

fn parse(all: &str, default: &str) -> Printers {
    let names: Vec<String> = all.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    let default = default.split_once("destination:").map(|d| d.1.trim().to_string()).filter(|d| names.contains(d));
    Printers { names, default }
}

/// What `lp` is asked for. The sheet is upright and already has its size.
fn arguments(printer: &str, title: &str, size: (f64, f64), copies: u32) -> Vec<String> {
    let (w, h) = (size.0.min(size.1), size.0.max(size.1));
    let name = print::SHEETS.iter().find(|s| (s.1 - w).abs() < 1.0 && (s.2 - h).abs() < 1.0);
    let media = match name {
        Some((n, w, h)) if n.starts_with('B') => format!("jis_{}_{w}x{h}mm", n.to_lowercase()),
        Some((n, w, h)) => format!("iso_{}_{w}x{h}mm", n.to_lowercase()),
        None => format!("Custom.{w}x{h}mm"),
    };
    let mut v: Vec<String> = ["-d", printer, "-n", &copies.clamp(1, 999).to_string(), "-t", title].map(String::from).to_vec();
    for o in [format!("media={media}"), "print-scaling=none".into()] {
        v.extend(["-o".to_string(), o]);
    }
    v
}

/// Returns what the print system says, usually the number of the job.
pub fn send(doc: &Document, setup: &print::Setup, printer: &str, title: &str, copies: u32) -> Result<String, String> {
    send_with("lp".as_ref(), doc, setup, printer, title, copies)
}

/// `send` with another program in place of `lp`.
pub fn send_with(lp: &OsStr, doc: &Document, setup: &print::Setup, printer: &str, title: &str, copies: u32) -> Result<String, String> {
    let page = setup.layout(doc).page;
    let data = pdf::upright(doc, &page, setup.look());
    let mut p = Command::new(lp)
        .args(arguments(printer, title, page.size, copies))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("lp: {e}"))?;
    // When this fails, the program has given up and says why.
    let sent = p.stdin.take().map(|mut i| i.write_all(&data));
    let out = p.wait_with_output().map_err(|e| format!("lp: {e}"))?;
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    match (out.status.success(), sent) {
        (true, Some(Ok(()))) => Ok(said(&out.stdout)),
        (_, Some(Err(e))) if out.stderr.is_empty() => Err(format!("lp: {e}")),
        _ => Err(said(&out.stderr)),
    }
}

/// Write the sheet to a file of its own and open it in the viewer of the system.
pub fn view(doc: &Document, setup: &print::Setup, title: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("shaku-print-{}", std::process::id()));
    crate::recovery::private_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem: String = title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let p = dir.join(format!("{stem}.pdf"));
    let page = setup.layout(doc).page;
    shaku_io::write_file(&p, &pdf::write(doc, &page, setup.look())).map_err(|e| format!("{}: {e}", p.display()))?;
    open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(p)
}

/// Shows a file in the program the system has for it.
pub fn open(p: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut c = Command::new(program).arg(p).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // Collected when it ends, without waiting here.
    std::thread::spawn(move || c.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let p = parse("Office_A3\nPDF\n\n", "system default destination: PDF\n");
        assert_eq!((p.names.len(), p.default.as_deref()), (2, Some("PDF")));
        assert_eq!(parse("", "no system default destination\n"), Printers::default());
        assert_eq!(parse("A\n", "lpstat: error\n").default, None);
    }

    #[test]
    fn paper_names() {
        let media = |w, h| arguments("p", "t", (w, h), 1)[7].clone();
        assert_eq!(media(420.0, 297.0), "media=iso_a3_297x420mm");
        assert_eq!(media(257.0, 364.0), "media=jis_b4_257x364mm");
        assert_eq!(media(1000.0, 297.0), "media=Custom.297x1000mm");
    }
}
