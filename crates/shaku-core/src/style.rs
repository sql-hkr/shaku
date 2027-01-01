//! Colours and linetypes.
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Color {
    #[default]
    ByLayer,
    ByBlock,
    /// AutoCAD Color Index 1..=255. 7 is the foreground (white on black, black on paper).
    Aci(u8),
    True(Rgb),
}

/// RGB value of a colour index. Entry 7 is returned as white.
pub fn aci_rgb(i: u8) -> Rgb {
    match i {
        0 | 7 => Rgb(255, 255, 255),
        1 => Rgb(255, 0, 0),
        2 => Rgb(255, 255, 0),
        3 => Rgb(0, 255, 0),
        4 => Rgb(0, 255, 255),
        5 => Rgb(0, 0, 255),
        6 => Rgb(255, 0, 255),
        8 => Rgb(128, 128, 128),
        9 => Rgb(192, 192, 192),
        250..=255 => {
            let v = [51, 91, 132, 173, 214, 255][(i - 250) as usize];
            Rgb(v, v, v)
        }
        _ => {
            // 24 hues of 15°, five brightness steps, full and half saturation.
            let hue = (i / 10 - 1) as f64 * 15.0 / 60.0;
            let val = [1.0, 0.65, 0.5, 0.3, 0.15][(i % 10 / 2) as usize];
            let sat = if i.is_multiple_of(2) { 1.0 } else { 0.5 };
            let x = 1.0 - (hue % 2.0 - 1.0).abs();
            let (r, g, b) = match hue as u32 {
                0 => (1.0, x, 0.0),
                1 => (x, 1.0, 0.0),
                2 => (0.0, 1.0, x),
                3 => (0.0, x, 1.0),
                4 => (x, 0.0, 1.0),
                _ => (1.0, 0.0, x),
            };
            let f = |c: f64| ((1.0 - sat + c * sat) * val * 255.0) as u8;
            Rgb(f(r), f(g), f(b))
        }
    }
}

/// Closest colour index, used when writing formats without true colour.
pub fn nearest_aci(c: Rgb) -> u8 {
    let d = |a: Rgb| {
        let f = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
        f(a.0, c.0) + f(a.1, c.1) + f(a.2, c.2)
    };
    if c == Rgb(0, 0, 0) {
        return 7;
    }
    (1..=255u8).min_by_key(|&i| d(aci_rgb(i))).unwrap_or(7)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinetypeRef {
    #[default]
    ByLayer,
    ByBlock,
    Named(Arc<str>),
}

/// Dash pattern in paper millimetres: positive = pen down, negative = gap, zero = dot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Linetype {
    pub name: Arc<str>,
    pub description: String,
    pub pattern: Vec<f64>,
}

pub const CONTINUOUS: &str = "Continuous";

/// Units of length other than millimetres: the number DXF gives them (`$INSUNITS`) and millimetres in one.
pub const UNITS: [(u8, f64); 8] = [(1, 25.4), (2, 304.8), (5, 10.0), (6, 1e3), (7, 1e6), (10, 914.4), (14, 100.0), (21, 1.2e6 / 3937.0)];

/// Millimetres in one, if it is not the millimetre itself.
pub fn unit(number: u8) -> Option<f64> {
    UNITS.iter().find(|u| u.0 == number).map(|u| u.1)
}

pub fn default_linetypes() -> Vec<Linetype> {
    [
        (CONTINUOUS, "Solid line", &[][..]),
        ("DASHED", "Dashed __ __ __", &[3.0, -1.5]),
        ("DASHED2", "Dashed (short) _ _ _", &[1.5, -1.0]),
        ("DOT", "Dotted . . . .", &[0.4, -0.8]),
        ("CENTER", "Center ____ _ ____", &[10.0, -1.5, 1.5, -1.5]),
        ("CENTER2", "Center (short) ___ _ ___", &[6.0, -1.0, 1.0, -1.0]),
        ("PHANTOM", "Phantom ____ _ _ ____", &[10.0, -1.5, 1.5, -1.5, 1.5, -1.5]),
        ("PHANTOM2", "Phantom (short) ___ _ _ ___", &[6.0, -1.0, 1.0, -1.0, 1.0, -1.0]),
        ("AUXILIARY", "Construction, not printed . . .", &[0.3, -1.7]),
    ]
    .into_iter()
    .map(|(n, d, p)| Linetype { name: n.into(), description: d.into(), pattern: p.to_vec() })
    .collect()
}

/// Construction linetype: shown on screen, skipped when plotting (Jw_cad "補助線種").
pub const AUXILIARY: &str = "AUXILIARY";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette() {
        assert_eq!(aci_rgb(10), Rgb(255, 0, 0));
        assert_eq!(aci_rgb(11), Rgb(255, 127, 127));
        assert_eq!(aci_rgb(170), Rgb(0, 0, 255));
        for i in [1u8, 3, 5, 30, 142, 252] {
            assert_eq!(aci_rgb(nearest_aci(aci_rgb(i))), aci_rgb(i));
        }
    }
}
