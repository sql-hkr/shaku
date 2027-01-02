//! Turns a drawing into plain strokes and fills, for the screen and for files.
pub mod font;
pub mod page;
pub mod pdf;
pub mod png;
pub mod print;
pub mod raster;
pub mod scene;
pub mod svg;

pub use page::Page;
pub use scene::{Fill, Ink, Options, Pen, Sink, Width, draw, draw_entity, draw_page, triangulate};

use shaku_core::Rgb;

/// How colours come out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub background: Rgb,
    pub foreground: Rgb,
    /// Everything in the foreground colour.
    pub mono: bool,
}

/// A number for SVG and PDF: three decimals at most, much faster than `{:.3}`.
fn number(s: &mut String, v: f64) {
    let n = (v * 1000.0).round();
    if n.abs() >= 1e15 || n.is_nan() {
        s.push_str(&format!("{v:.0}"));
        return;
    }
    let mut n = n as i64;
    if n < 0 {
        s.push('-');
        n = -n;
    }
    let mut digits = [b'0'; 20];
    let mut i = digits.len();
    // The last three are decimals; zeros at the end say nothing.
    let mut place = 0;
    let mut wanted = false;
    while n > 0 || place <= 3 {
        if place == 3 && wanted {
            i -= 1;
            digits[i] = b'.';
        }
        let d = (n % 10) as u8;
        wanted |= d != 0 || place >= 3;
        if wanted {
            i -= 1;
            digits[i] = b'0' + d;
        }
        n /= 10;
        place += 1;
    }
    s.extend(digits[i..].iter().map(|b| *b as char));
}

impl Look {
    pub const PAPER: Look = Look { background: Rgb(255, 255, 255), foreground: Rgb(0, 0, 0), mono: false };
    pub const SCREEN: Look = Look { background: Rgb(0, 0, 0), foreground: Rgb(255, 255, 255), mono: false };

    /// Colours that would vanish into the background use the foreground instead.
    pub fn resolve(&self, ink: Ink) -> Rgb {
        match ink {
            Ink::Rgb(c) if !self.mono => {
                let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
                let b = self.background;
                if d(c.0, b.0) + d(c.1, b.1) + d(c.2, b.2) < 60 { self.foreground } else { c }
            }
            Ink::Paper => self.background,
            _ => self.foreground,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers() {
        let f = |v: f64| {
            let mut s = String::new();
            super::number(&mut s, v);
            s
        };
        for (v, s) in [(0.0, "0"), (-0.0001, "0"), (1.0, "1"), (0.05, "0.05"), (-0.5, "-0.5"), (12.3456, "12.346"), (100.0, "100"), (-1020.03, "-1020.03"), (0.9999, "1")] {
            assert_eq!(f(v), s);
        }
        assert_eq!(f(123456789012.125).parse::<f64>().unwrap(), 123456789012.125);
    }
}
