//! DXF, written from Autodesk's published DXF reference.
mod read;
mod write;
mod write_r12;

use shaku_core::style::CONTINUOUS;
use shaku_core::*;
use std::collections::{BTreeMap, HashSet};

pub use read::read;
pub(crate) use read::{DIM_VARS, Obj, Pair, Raw, build, mtext};
pub use write::write;
pub use write_r12::write_r12;

/// Line widths DXF knows, in 1/100 mm.
pub(crate) const WEIGHTS: [u16; 24] =
    [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];

fn dxf_weight(w: u16) -> i32 {
    WEIGHTS.iter().copied().min_by_key(|x| x.abs_diff(w)).unwrap_or(25) as i32
}

/// Bits of a viewport: turned off, and cut to a shape of its own.
const OFF: i64 = 0x20000;
const SHAPED: i64 = 0x10000;

/// The drawing in the unit of the file it came from, for which DXF has a number.
fn in_its_unit(doc: &Document) -> Option<Document> {
    let mut d = doc.snapshot();
    d.resize(1.0 / style::unit(doc.settings().unit)?, |_| false);
    Some(d)
}

/// Names may not contain these characters, nor blanks in R12.
fn clean_name(s: &str, r12: bool) -> String {
    let s = s.trim();
    let bad = |c: char| "<>/\\\":;?*|=`,".contains(c) || c.is_control() || (r12 && c == ' ');
    if s.is_empty() { "_".into() } else { s.chars().map(|c| if bad(c) { '_' } else { c }).collect() }
}

/// The name for each of `all` in a table, where none may come twice and case does not count.
/// Those that can stay as they are go first, so they never give way to one that had to be changed.
fn distinct(all: &[&str], reserved: &[&str], r12: bool) -> Vec<String> {
    let mut out: Vec<String> = all.iter().map(|n| clean_name(n, r12)).collect();
    let mut taken: HashSet<String> = reserved.iter().map(|n| n.to_uppercase()).collect();
    let rest: Vec<usize> = (0..all.len()).filter(|i| out[*i] != all[*i] || !taken.insert(out[*i].to_uppercase())).collect();
    for i in rest {
        let stem = out[i].clone();
        let mut n = 1;
        while !taken.insert(out[i].to_uppercase()) {
            n += 1;
            out[i] = format!("{stem}_{n}");
        }
    }
    out
}

/// What everything with a name is called in the file. Two that became one would be a lost block or a wrong layer.
pub(crate) struct Names {
    layers: BTreeMap<LayerId, String>,
    blocks: BTreeMap<String, String>,
    linetypes: BTreeMap<String, String>,
    layouts: Vec<String>,
    /// Before and after, where that is not the same.
    pub changed: Vec<(String, String)>,
}

impl Names {
    pub fn of(doc: &Document, r12: bool) -> Names {
        let t = doc.tables();
        let mut changed = vec![];
        let mut table = |all: Vec<&str>, reserved: &[&str]| {
            let new = distinct(&all, reserved, r12);
            changed.extend(all.iter().zip(&new).filter(|(a, b)| *a != b).map(|(a, b)| (a.to_string(), b.clone())));
            new
        };
        let layers = t.layers.keys().copied().zip(table(t.layers.values().map(|l| l.name.as_str()).collect(), &[])).collect();
        let blocks = t.blocks.keys().map(|n| n.to_string()).zip(table(t.blocks.keys().map(|n| &**n).collect(), &[])).collect();
        // One without a pattern is a solid line, which every file has.
        let lts: Vec<&str> = t.linetypes.iter().filter(|l| !l.pattern.is_empty()).map(|l| &*l.name).collect();
        let linetypes = lts.iter().map(|n| n.to_uppercase()).zip(table(lts.clone(), &["BYBLOCK", "BYLAYER", CONTINUOUS])).collect();
        let layouts = if r12 { vec![] } else { table(t.layouts.iter().map(|l| l.name.as_str()).collect(), &["MODEL"]) };
        Names { layers, blocks, linetypes, layouts, changed }
    }
    fn layer(&self, id: LayerId) -> &str {
        self.layers.get(&id).or(self.layers.values().next()).map_or("0", |n| n)
    }
    fn block(&self, name: &str) -> &str {
        self.blocks.get(name).map_or("_", |n| n)
    }
    fn linetype(&self, name: &str) -> &str {
        self.linetypes.get(&name.to_uppercase()).map_or(CONTINUOUS, |n| n)
    }
}
