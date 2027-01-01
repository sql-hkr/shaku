//! `shaku convert | render | info | run | parts | history | mcp`.
use crate::versions::{self, Versions};
use crate::compare::{self, Compared};
use crate::files::Loss;
use crate::{files, live, mcp, printer};
use serde_json::{Value, json};
use shaku_core::*;
use shaku_engine::{Line, Session, input, m};
use shaku_render::Look;
use shaku_render::print::{Area, Setup, Zoom, sheet};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const HELP: &str = "\
Shaku - 2D CAD

  shaku [FILE...]                     open the window
  shaku convert IN OUT [--r12]        convert between .shaku, .jww, .dxf (also from .dwg, and to .pdf, .svg, .png)
  shaku render IN OUT [--dark|--mono] write a .pdf, .svg or .png
  shaku print IN [OPTIONS]            print; without --printer on the standard one
      --printer NAME  --copies N  --paper A0..A5|B2..B5  --scale N  --margin MM  --extents  --mono
  shaku info IN                       show what is in a drawing
  shaku run SCRIPT [IN] [-o OUT]      run commands, one per line (\"-\" reads standard input)
  shaku parts IN [-o OUT.csv]         parts list of a schematic
  shaku compare OLD NEW [-o OUT.csv]  what was added, removed, moved or changed, and where
  shaku history FILE                  what was in a drawing before it was saved over: date, size and file
  shaku mcp [--root DIR] [--show]     MCP server on standard input and output
                                      an open window shows what it draws; --show opens
                                      one for the first drawing

  --lang en|ja                        language of messages
  --profile OUT.json                  for debugging: measure, print a table and write a trace
";

/// Take `--profile FILE` out of the arguments and start measuring.
pub fn profile(args: &mut Vec<String>) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == "--profile").filter(|i| i + 1 < args.len())?;
    let p = args.drain(i..i + 2).nth(1)?;
    prof::set(true);
    Some(p.into())
}

/// The end of `--profile`. Standard output may carry data, so the table goes elsewhere.
pub fn save_trace(p: &Path) {
    prof::set(false);
    eprint!("{}", prof::table());
    if let Err(e) = shaku_io::write_file(p, prof::trace().as_bytes()) {
        eprintln!("shaku: {}: {e}", p.display());
    }
}

/// Run a subcommand. `None` means the arguments ask for the window.
pub fn main(args: &[String]) -> Option<i32> {
    let mut a: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Some(i) = a.iter().position(|x| *x == "--lang")
        && i + 1 < a.len()
    {
        shaku_engine::i18n::set_lang(a[i + 1]);
        a.drain(i..i + 2);
    }
    let r = match a.first().copied() {
        Some("convert") => convert(&a[1..]),
        Some("render") => convert(&a[1..]),
        Some("print") => print(&a[1..]),
        Some("info") => info(&a[1..]),
        Some("run") => run(&a[1..]),
        Some("parts") => parts(&a[1..]),
        Some("compare") => compare(&a[1..]),
        Some("history") => history(&a[1..]),
        Some("mcp") => serve(&a[1..]),
        Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("shaku {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => return None,
    };
    Some(match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("shaku: {e}");
            1
        }
    })
}

type Res = Result<(), String>;

/// Positional arguments, checking that every option is known.
#[allow(clippy::type_complexity)]
fn split<'a>(a: &[&'a str], flags: &[&str], valued: &[&str]) -> Result<(Vec<&'a str>, Vec<(&'a str, &'a str)>), String> {
    let (mut pos, mut opt) = (vec![], vec![]);
    let mut it = a.iter();
    while let Some(x) = it.next() {
        if flags.contains(x) {
            opt.push((*x, ""));
        } else if valued.contains(x) {
            opt.push((*x, it.next().ok_or(format!("{x} needs a value"))?));
        } else if x.starts_with('-') && *x != "-" {
            return Err(format!("unknown option {x}\n\n{HELP}"));
        } else {
            pos.push(*x);
        }
    }
    Ok((pos, opt))
}

fn load(p: &str) -> Result<shaku_core::Document, String> {
    Ok(load_to_save(p)?.0)
}

fn load_to_save(p: &str) -> Result<(shaku_core::Document, Option<Loss>), String> {
    let (mut d, r) = files::open(Path::new(p)).map_err(|e| format!("{p}: {e}"))?;
    let lost = files::refresh(&mut d, Path::new(p), None);
    if !lost.is_empty() {
        eprintln!("{p}: attached drawings not found, shown as they were: {}", lost.join(", "));
    }
    if let Some(k) = r.unit_scale {
        eprintln!("{p}: {}", m!("Converted to millimetres (factor {})", k));
    }
    if !r.is_clean() {
        eprintln!("{p}: {}", m!("Not carried over: {}", files::skipped(&r)));
    }
    Ok((d, Loss::of(Path::new(p), &r)))
}

fn write(doc: &shaku_core::Document, loss: Option<Loss>, out: &str, r12: bool, look: Look) -> Res {
    let p = Path::new(out);
    let gone = loss.and_then(|l| l.by(p));
    let data = files::encode(doc, p, r12, look).map_err(|e| format!("{out}: {e}"))?;
    if let Some(m) = files::write(p, &data, Versions::standard().as_ref()).map_err(|e| format!("{out}: {e}"))? {
        eprintln!("{m}");
    }
    if let Some(g) = gone {
        eprintln!("{out}: {}", m!("No longer in the file, because Shaku could not read it: {}", g));
    }
    for (_, m) in files::changes(doc, p, r12) {
        eprintln!("{out}: {m}");
    }
    Ok(())
}

fn convert(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &["--r12", "--dark", "--mono"], &[])?;
    let [i, o] = pos[..] else { return Err(HELP.into()) };
    let has = |f| opt.iter().any(|x| x.0 == f);
    let look = if has("--dark") { Look::SCREEN } else { Look { mono: has("--mono"), ..Look::PAPER } };
    let (doc, loss) = load_to_save(i)?;
    write(&doc, loss, o, has("--r12"), look)
}

fn print(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &["--extents", "--mono"], &["--printer", "--copies", "--paper", "--scale", "--margin"])?;
    let [i] = pos[..] else { return Err(HELP.into()) };
    let get = |n: &str| opt.iter().find(|x| x.0 == n).map(|x| x.1);
    let num = |n: &str| get(n).map(|v| v.parse::<f64>().ok().filter(|v| *v > 0.0 && v.is_finite()).ok_or(format!("{n}: {v} is not a size"))).transpose();
    let mut s = Setup { mono: get("--mono").is_some(), ..Setup::default() };
    if get("--extents").is_some() {
        s.area = Area::Extents;
    }
    if let Some(p) = get("--paper") {
        sheet(p).ok_or(format!("--paper: {p} is unknown"))?;
        s.paper = p.into();
    }
    if let Some(n) = num("--scale")? {
        s.zoom = Zoom::Ratio(n);
    }
    s.margin = num("--margin")?.unwrap_or(s.margin);
    let copies = num("--copies")?.unwrap_or(1.0) as u32;
    let to = match get("--printer") {
        Some(p) => p.to_string(),
        None => printer::find().default.ok_or("there is no standard printer; name one with --printer")?,
    };
    let doc = load(i)?;
    if s.layout(&doc).cut {
        eprintln!("{i}: larger than the paper at this scale");
    }
    let title = Path::new(i).file_stem().unwrap_or_default().to_string_lossy();
    println!("{}", printer::send(&doc, &s, &to, &title, copies)?);
    Ok(())
}

fn info(a: &[&str]) -> Res {
    let [p] = a else { return Err(HELP.into()) };
    let v = info_of(&load(p)?);
    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    Ok(())
}

fn run(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &["--r12"], &["-o"])?;
    let (script, input) = match pos[..] {
        [s] => (s, None),
        [s, i] => (s, Some(i)),
        _ => return Err(HELP.into()),
    };
    let text = if script == "-" { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(script) };
    let text = text.map_err(|e| format!("{script}: {e}"))?;
    let (doc, loss) = match input {
        Some(i) => load_to_save(i)?,
        None => (shaku_core::Document::new(), None),
    };
    let mut s = Session::new(doc);
    let r = s.script(&text);
    for l in &s.log {
        if let Line::Info(t) = l {
            println!("{t}");
        }
    }
    r?;
    for r in files::fulfil(&mut s, None, None, |p| Ok(p.into())) {
        println!("{}", r?);
    }
    for r in compare::asked(&mut s, input.map(Path::new), |p| Ok(p.into())) {
        println!("{}", r?);
    }
    match opt.iter().find(|o| o.0 == "-o") {
        Some((_, out)) => write(&s.doc, loss, out, opt.iter().any(|o| o.0 == "--r12"), Look::PAPER),
        None => Ok(()),
    }
}

fn parts(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &[], &["-o"])?;
    let [i] = pos[..] else { return Err(HELP.into()) };
    let csv = files::parts_csv(&load(i)?);
    match opt.first() {
        Some((_, out)) => shaku_io::write_file(Path::new(out), csv.as_bytes()).map_err(|e| format!("{out}: {e}")),
        None => {
            print!("{}", csv.trim_start_matches('\u{feff}'));
            Ok(())
        }
    }
}

fn compare(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &[], &["-o"])?;
    let [old, new] = pos[..] else { return Err(HELP.into()) };
    let doc = load(new)?;
    let c = Compared::open(&doc, Some(Path::new(new)), Path::new(old))?;
    match opt.first() {
        Some((_, out)) => shaku_io::write_file(Path::new(out), c.csv().as_bytes()).map_err(|e| format!("{out}: {e}")),
        None => {
            println!("{}", c.text());
            Ok(())
        }
    }
}

fn history(a: &[&str]) -> Res {
    let [p] = a else { return Err(HELP.into()) };
    for v in Versions::standard().map(|v| v.list(Path::new(p))).unwrap_or_default() {
        println!("{}  {:>8}  {}", versions::date(v.at), versions::size(v.size), v.file.display());
    }
    Ok(())
}

fn serve(a: &[&str]) -> Res {
    let (pos, opt) = split(a, &["--show"], &["--root"])?;
    if !pos.is_empty() {
        return Err(HELP.into());
    }
    let root = match opt.iter().find(|o| o.0 == "--root") {
        Some((_, d)) => PathBuf::from(d),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let mut s = mcp::Server::new(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    s.versions = Versions::standard();
    // Drawing works without a window to show it in.
    if let Some(folder) = live::folder() {
        if let Err(e) = s.show_in_windows(&folder) {
            eprintln!("shaku: {}: {e}", folder.display());
        } else if opt.iter().any(|o| o.0 == "--show") {
            s.at_first_drawing(move || {
                if live::watched(&folder) {
                    return;
                }
                let null = std::process::Stdio::null;
                let window = std::env::current_exe().and_then(|p| std::process::Command::new(p).stdin(null()).stdout(null()).stderr(null()).spawn());
                if let Err(e) = window {
                    eprintln!("shaku: the window did not open: {e}");
                }
            });
        }
    }
    s.serve(std::io::BufReader::new(std::io::stdin()), std::io::stdout().lock()).map_err(|e| e.to_string())
}

fn point(p: Vec2) -> Value {
    json!([round(p.x), round(p.y)])
}
fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

/// Summary of a drawing.
fn info_of(d: &Document) -> Value {
    let t = d.tables();
    let mut types: BTreeMap<&str, usize> = BTreeMap::new();
    let mut per: BTreeMap<LayerId, usize> = BTreeMap::new();
    for (_, _, e) in d.everywhere() {
        *types.entry(e.kind.type_name()).or_default() += 1;
        *per.entry(e.props.layer).or_default() += 1;
    }
    let e = d.extents();
    let layers: Vec<Value> = t
        .layers
        .iter()
        .map(|(i, l)| {
            json!({
                "name": l.name, "color": input::color_name(l.color), "linetype": &*l.linetype, "visible": l.visible,
                "frozen": l.frozen, "locked": l.locked, "objects": per.get(i).copied().unwrap_or(0),
            })
        })
        .collect();
    json!({
        "unit": "mm",
        "scale": format!("1:{}", input::fmt(t.settings.scale)),
        "paper_mm": [t.settings.paper.0, t.settings.paper.1],
        "extents": if e.is_empty() { Value::Null } else { json!({"min": point(e.min), "max": point(e.max)}) },
        "objects": types,
        "layouts": t.layouts.iter().map(|l| json!({"name": l.name, "paper_mm": d.paper_of(l.id), "objects": d.count_in(l.id)})).collect::<Vec<_>>(),
        "current_layer": t.layer(t.current_layer).name,
        "layers": layers,
        "blocks": t.blocks.keys().map(|k| k.to_string()).collect::<Vec<_>>(),
    })
}
