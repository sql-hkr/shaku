//! Symbol definitions, drawn for this project in a tiny line language.
//!
//! Units are paper millimetres, the origin is the centre, connections lie on a
//! 2.5 mm grid and two-pin symbols run along the x axis. Statements are
//! separated by `;`:
//!
//! | code | meaning |
//! |---|---|
//! | `L x y …` / `Z x y …` / `F x y …` | open line, closed line, filled polygon |
//! | `H x y …` | dashed line (mechanical link) |
//! | `R x0 y0 x1 y1` | rectangle |
//! | `C x y r` / `D x y r` | circle, filled dot |
//! | `A x y r a0 a1` | arc, degrees, counter-clockwise |
//! | `T x y h text` | centred text |
//! | `E x y rx ry` | ellipse |
//! | `S x0 y0 x1 y1 r` | rectangle with round corners |
//! | `N x y h` / `V x y h` | where the tag / the value is written, instead of above / below |
//! | `P x y` | connection |
//!
//! Furniture is drawn in units of 100 mm at real size, with the origin in the
//! middle of its back or, when it stands free, of the whole.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Sequence,
    Power,
    Ladder,
    Circuit,
    Logic,
    Piping,
    Service,
    Instrument,
    Wiring,
    Fluid,
    Building,
    Interior,
    Mechanical,
}

impl Category {
    pub const ALL: [Category; 13] = [
        Category::Sequence,
        Category::Power,
        Category::Ladder,
        Category::Circuit,
        Category::Logic,
        Category::Piping,
        Category::Service,
        Category::Instrument,
        Category::Wiring,
        Category::Fluid,
        Category::Building,
        Category::Interior,
        Category::Mechanical,
    ];
    /// Translation key.
    pub fn key(self) -> &'static str {
        match self {
            Category::Sequence => "Sequence circuit",
            Category::Power => "Power distribution",
            Category::Ladder => "Ladder",
            Category::Circuit => "Electronic circuit",
            Category::Logic => "Logic",
            Category::Piping => "Piping",
            Category::Service => "HVAC and plumbing",
            Category::Instrument => "Instrumentation",
            Category::Wiring => "Building wiring",
            Category::Fluid => "Hydraulic / pneumatic",
            Category::Building => "Architecture",
            Category::Interior => "Furniture and fixtures",
            Category::Mechanical => "Mechanical",
        }
    }
    /// What the names of its symbols begin with.
    pub fn start(self) -> &'static str {
        match self {
            Category::Sequence => "SEQ_",
            Category::Power => "PW_",
            Category::Ladder => "LD_",
            Category::Circuit => "EL_",
            Category::Logic => "LG_",
            Category::Piping => "PI_",
            Category::Service => "HV_",
            Category::Instrument => "IN_",
            Category::Wiring => "WR_",
            Category::Fluid => "FL_",
            Category::Building => "AR_",
            Category::Interior => "FU_",
            Category::Mechanical => "ME_",
        }
    }
    /// Has ends that belong on wires or pipes.
    pub fn on_lines(self) -> bool {
        !matches!(self, Category::Building | Category::Interior | Category::Mechanical)
    }
}

/// Role in the coil / contact cross reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Other,
    Coil,
    /// Normally open.
    ContactA,
    /// Normally closed.
    ContactB,
}

#[derive(Clone, Copy, Debug)]
pub struct Symbol {
    /// Block name, also the name typed at the command line.
    pub id: &'static str,
    pub category: Category,
    pub en: &'static str,
    pub ja: &'static str,
    /// Device letters for automatic tags; empty = no tag.
    pub prefix: &'static str,
    pub role: Role,
    pub body: &'static str,
}

const fn s(
    id: &'static str,
    category: Category,
    en: &'static str,
    ja: &'static str,
    prefix: &'static str,
    role: Role,
    body: &'static str,
) -> Symbol {
    Symbol { id, category, en, ja, prefix, role, body }
}

use Category::*;
use Role::*;

macro_rules! a_contact {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -2.5 0;L 5 0 2.5 0 -2.5 -2;", $($x)?) };
}
macro_rules! b_contact {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -2.5 0 -2.5 2;L 5 0 2.5 0 -3.2 1.7;", $($x)?) };
}
macro_rules! coil {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -2 0;L 2 0 5 0;R -2 -3.5 2 3.5;", $($x)?) };
}
macro_rules! lamp {
    ($x:literal) => { concat!("P -5 0;P 5 0;L -5 0 -2.5 0;L 2.5 0 5 0;C 0 0 2.5;L -1.77 -1.77 1.77 1.77;L -1.77 1.77 1.77 -1.77;T 0 -4.5 2 ", $x) };
}
macro_rules! two_box {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;", $($x)?) };
}
macro_rules! valve {
    ($($x:literal)?) => { concat!("P -5 0;P 5 0;L -5 0 -3 0;L 3 0 5 0;Z -3 1.75 3 -1.75 3 1.75 -3 -1.75;", $($x)?) };
}
macro_rules! gate {
    ($($x:literal)?) => { concat!("P -10 2.5;P -10 -2.5;P 10 0;L -10 2.5 -5 2.5;L -10 -2.5 -5 -2.5;", $($x)?) };
}
macro_rules! balloon {
    ($x:literal) => { concat!("P 0 -7.5;L 0 -7.5 0 -4;C 0 0 4;T 0 0 2.5 ", $x) };
}
macro_rules! outlet {
    ($($x:literal)?) => { concat!("P 0 2.5;C 0 0 2.5;L -0.9 -2.33 -0.9 2.33;L 0.9 -2.33 0.9 2.33;", $($x)?) };
}

mod building;
mod electronics;
mod fluid;
mod instrument;
mod interior;
mod ladder;
mod logic;
mod mechanical;
mod piping;
mod power;
mod sequence;
mod service;
mod wiring;

/// One table for each [`Category`], in the same order.
const TABLES: [&[Symbol]; 13] = [
    sequence::SYMBOLS,
    power::SYMBOLS,
    ladder::SYMBOLS,
    electronics::SYMBOLS,
    logic::SYMBOLS,
    piping::SYMBOLS,
    service::SYMBOLS,
    instrument::SYMBOLS,
    wiring::SYMBOLS,
    fluid::SYMBOLS,
    building::SYMBOLS,
    interior::SYMBOLS,
    mechanical::SYMBOLS,
];

const COUNT: usize = {
    let (mut n, mut t) = (0, 0);
    while t < TABLES.len() {
        n += TABLES[t].len();
        t += 1;
    }
    n
};

static ALL: [Symbol; COUNT] = {
    let mut all = [TABLES[0][0]; COUNT];
    let (mut n, mut t) = (0, 0);
    while t < TABLES.len() {
        let mut i = 0;
        while i < TABLES[t].len() {
            all[n] = TABLES[t][i];
            n += 1;
            i += 1;
        }
        t += 1;
    }
    all
};

pub static LIBRARY: &[Symbol] = &ALL;

pub fn get(id: &str) -> Option<&'static Symbol> {
    LIBRARY.iter().find(|s| s.id.eq_ignore_ascii_case(id))
}

impl Symbol {
    /// Size in the drawing: symbols follow the scale of the sheet, furniture has its real size.
    pub fn size(&self, sheet: f64) -> f64 {
        if self.category == Interior { 100.0 } else { sheet }
    }
}
