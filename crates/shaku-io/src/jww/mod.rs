//! Jw_cad drawings (JWW).
//!
//! Written from the data format published at <https://www.jwcad.net/jwdatafmt.txt>
//! and checked against files made by Jw_cad.
mod archive;
mod read;
mod write;

pub use read::read;
pub(crate) use write::quads;
pub use write::write;

use shaku_core::TextFont;
use shaku_core::document::JwLook;
use std::sync::Arc;

/// The font Jw_cad gives a text unless told otherwise.
const FONT: &str = "ＭＳ ゴシック";

/// What is remembered of the font: nothing where it is the usual one. The number of the kind of
/// text holds the style too, 10000 for italic and 20000 for bold.
fn font(name: &str, kind: u32) -> Option<Arc<TextFont>> {
    let name = name.trim();
    let (italic, bold) = ((kind / 10_000) & 1 == 1, (kind / 10_000) & 2 == 2);
    let name = if name.is_empty() { FONT } else { name };
    (italic || bold || name != FONT).then(|| Arc::new(TextFont { name: name.into(), italic, bold }))
}

/// The name, and the kind for a text whose size is its own.
fn font_out(f: Option<&TextFont>) -> (&str, u32) {
    f.map_or((FONT, 0), |f| (&*f.name, f.italic as u32 * 10_000 + f.bold as u32 * 20_000))
}

/// Pens 1–9 as colour indices. Pen 2 is black on Jw_cad's white screen.
const PEN_ACI: [u8; 10] = [7, 4, 7, 3, 2, 6, 5, 134, 1, 9];

/// Line styles 1–9 and the double-length ones 16–19.
const STYLES: [(u8, &str); 13] = [
    (1, "Continuous"),
    (2, "DASHED2"),
    (3, "DASHED"),
    (4, "DOT"),
    (5, "CENTER2"),
    (6, "CENTER"),
    (7, "PHANTOM2"),
    (8, "PHANTOM"),
    (AUXILIARY, "AUXILIARY"),
    (16, "CENTER2"),
    (17, "CENTER"),
    (18, "PHANTOM2"),
    (19, "PHANTOM"),
];

/// For drawings that did not come from Jw_cad: the line types its own files have.
const LOOK: JwLook = JwLook {
    lines: [
        [0x9999_9999, 4, 1, 10],
        [0xC3C3_C3C3, 8, 1, 10],
        [0xE7E7_E7E7, 8, 1, 10],
        [0xF99F_F99F, 16, 1, 10],
        [0xFFF9_9FFF, 32, 1, 10],
        [0xF24F_F24F, 16, 1, 10],
        [0xFFF2_4FFF, 32, 1, 10],
        [0x2222_2222, 4, 1, 10],
    ],
    rough: [
        [0xCCB2_B32A, 1, 3, 1, 5],
        [0xCCB2_B32A, 1, 4, 1, 10],
        [0xCCB2_B32A, 2, 5, 2, 15],
        [0xCCB2_B32A, 2, 6, 2, 20],
        [0xCCB2_B32A, 2, 7, 2, 25],
    ],
    long: [
        [0xFFF9_9FFF, 32, 2, 20],
        [0xFFF2_4FFF, 32, 2, 20],
        [0xFFFE_7FFF, 32, 2, 20],
        [0xFFFE_7FFF, 32, 4, 40],
    ],
    discs: [0, 1],
    // As large as the dots of dimensions in Shaku.
    radii: [0.4; 10],
};

/// The style that is never printed, as temporary points are not either.
const AUXILIARY: u8 = 9;

/// Sheet codes and sizes in millimetres.
const PAPERS: [(u32, f64, f64); 13] = [
    (0, 1189.0, 841.0),
    (1, 841.0, 594.0),
    (2, 594.0, 420.0),
    (3, 420.0, 297.0),
    (4, 297.0, 210.0),
    (8, 1682.0, 1189.0),
    (9, 2378.0, 1682.0),
    (10, 3364.0, 2378.0),
    (11, 4756.0, 3364.0),
    (12, 10_000.0, 7_071.0),
    (13, 50_000.0, 35_355.0),
    (14, 100_000.0, 70_711.0),
    (3, 0.0, 0.0),
];

/// Behind a block name, followed by the kind of SXF group.
const SXF_MARK: &str = "@@SfigorgFlag@@";

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// `G-L` prefix of a layer name.
fn slot_of(name: &str) -> Option<(usize, usize, &str)> {
    let b = name.as_bytes();
    let h = |c: u8| HEX.iter().position(|x| *x == c.to_ascii_uppercase());
    if b.len() >= 3 && b[1] == b'-' && (b.len() == 3 || b[3] == b' ') {
        Some((h(b[0])?, h(b[2])?, name.get(4..).unwrap_or("")))
    } else {
        None
    }
}
