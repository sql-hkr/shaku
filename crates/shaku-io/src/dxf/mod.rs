//! DXF, written from Autodesk's published DXF reference.
mod read;
mod write;
mod write_r12;

pub use read::read;
pub(crate) use read::{Obj, Pair, Raw, build, mtext};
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

/// Names may not contain these characters.
fn clean_name(s: &str) -> String {
    s.chars().map(|c| if "<>/\\\":;?*|=`,".contains(c) || c.is_control() { '_' } else { c }).collect()
}
