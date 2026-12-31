//! Values as DWG packs them: they begin at any bit, and usual ones take only two.
use shaku_core::{Vec2, vec2};

/// Reading past the end gives zeros and sets `bad`, so that callers need to ask only once per object.
#[derive(Clone)]
pub struct Bits<'a> {
    d: &'a [u8],
    pub at: usize,
    pub end: usize,
    pub bad: bool,
}

pub type V3 = [f64; 3];

pub fn flat(v: V3) -> Vec2 {
    vec2(v[0], v[1])
}

impl<'a> Bits<'a> {
    pub fn new(d: &'a [u8]) -> Bits<'a> {
        Bits { d, at: 0, end: d.len() * 8, bad: false }
    }
    /// The same data between two bits.
    pub fn part(&self, from: usize, to: usize) -> Bits<'a> {
        let end = to.min(self.d.len() * 8);
        Bits { d: self.d, at: from.min(end), end, bad: from > to || to > self.d.len() * 8 }
    }
    pub fn left(&self) -> usize {
        self.end.saturating_sub(self.at)
    }
    /// A number of things that take at least a bit each: a damaged one must not cost all the memory.
    fn few(&mut self, n: usize) -> usize {
        if n > self.left() {
            self.bad = true;
            return 0;
        }
        n
    }

    pub fn b(&mut self) -> bool {
        if self.at >= self.end {
            self.bad = true;
            return false;
        }
        let x = self.d[self.at / 8] >> (7 - self.at % 8) & 1;
        self.at += 1;
        x == 1
    }
    pub fn bb(&mut self) -> u8 {
        (self.b() as u8) << 1 | self.b() as u8
    }
    pub fn rc(&mut self) -> u8 {
        if self.left() < 8 {
            self.bad = true;
            self.at = self.end;
            return 0;
        }
        let (i, k) = (self.at / 8, self.at % 8);
        self.at += 8;
        if k == 0 { self.d[i] } else { self.d[i] << k | self.d[i + 1] >> (8 - k) }
    }
    fn raw<const N: usize>(&mut self) -> [u8; N] {
        std::array::from_fn(|_| self.rc())
    }
    pub fn rs(&mut self) -> u16 {
        u16::from_le_bytes(self.raw())
    }
    pub fn rl(&mut self) -> u32 {
        u32::from_le_bytes(self.raw())
    }
    pub fn rd(&mut self) -> f64 {
        f64::from_le_bytes(self.raw())
    }
    pub fn rd2(&mut self) -> Vec2 {
        vec2(self.rd(), self.rd())
    }

    pub fn bs(&mut self) -> i32 {
        match self.bb() {
            0 => self.rs() as i16 as i32,
            1 => self.rc() as i32,
            2 => 0,
            _ => 256,
        }
    }
    pub fn bl(&mut self) -> u32 {
        match self.bb() {
            0 => self.rl(),
            1 => self.rc() as u32,
            2 => 0,
            _ => {
                self.bad = true;
                0
            }
        }
    }
    pub fn count(&mut self) -> usize {
        let n = self.bl() as usize;
        self.few(n)
    }
    pub fn count_short(&mut self) -> usize {
        let n = self.bs().max(0) as usize;
        self.few(n)
    }
    /// Up to eight bytes, their number first.
    pub fn bll(&mut self) -> u64 {
        let n = (self.b() as u8) << 2 | self.bb();
        (0..n).fold(0, |v, i| v | (self.rc() as u64) << (8 * i))
    }
    pub fn bd(&mut self) -> f64 {
        match self.bb() {
            0 => self.rd(),
            1 => 1.0,
            2 => 0.0,
            _ => {
                self.bad = true;
                0.0
            }
        }
    }
    pub fn bd2(&mut self) -> Vec2 {
        vec2(self.bd(), self.bd())
    }
    pub fn bd3(&mut self) -> V3 {
        [self.bd(), self.bd(), self.bd()]
    }
    /// Only the bytes that differ from `old`.
    pub fn dd(&mut self, old: f64) -> f64 {
        let mut b = old.to_le_bytes();
        match self.bb() {
            0 => {}
            1 => b[..4].copy_from_slice(&self.raw::<4>()),
            2 => {
                b[4..6].copy_from_slice(&self.raw::<2>());
                b[..4].copy_from_slice(&self.raw::<4>());
            }
            _ => return self.rd(),
        }
        f64::from_le_bytes(b)
    }
    pub fn dd2(&mut self, old: Vec2) -> Vec2 {
        vec2(self.dd(old.x), self.dd(old.y))
    }
    /// Direction a flat object is seen from; nearly always from above.
    pub fn extrusion(&mut self) -> V3 {
        if self.b() { [0.0, 0.0, 1.0] } else { self.bd3() }
    }
    pub fn thickness(&mut self) -> f64 {
        if self.b() { 0.0 } else { self.bd() }
    }

    /// Code and number of a reference to another object.
    pub fn handle(&mut self) -> (u8, u64) {
        let x = self.rc();
        let n = x & 15;
        if n > 8 {
            self.bad = true;
            return (0, 0);
        }
        (x >> 4, (0..n).fold(0, |v, _| v << 8 | self.rc() as u64))
    }

    /// Seven bits a byte, the lowest first.
    pub fn modular(&mut self) -> u64 {
        let (mut v, mut shift) = (0, 0);
        loop {
            let b = self.rc();
            v |= ((b & 0x7F) as u64) << shift;
            shift += 7;
            if b & 0x80 == 0 || shift > 56 {
                return v;
            }
        }
    }
    /// The same with a sign, in the last byte.
    pub fn modular_signed(&mut self) -> i64 {
        let (mut v, mut shift) = (0i64, 0);
        loop {
            let b = self.rc();
            if b & 0x80 == 0 || shift > 49 {
                v |= ((b & 0x3F) as i64) << shift;
                return if b & 0x40 != 0 { -v } else { v };
            }
            v |= ((b & 0x7F) as i64) << shift;
            shift += 7;
        }
    }
    pub fn modular_short(&mut self) -> usize {
        let (mut v, mut shift) = (0, 0);
        loop {
            let s = self.rs() as usize;
            v |= (s & 0x7FFF) << shift;
            shift += 15;
            if s & 0x8000 == 0 || shift > 30 {
                return v;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_values() {
        // 10 = 0, 01 + byte, 11 = 256, 00 + two bytes; then doubles 01 = 1 and 10 = 0.
        let d = [0b1001_0000, 0b0111_1100, 1, 1, 0b0110_0000];
        let mut b = Bits::new(&d);
        assert_eq!((b.bs(), b.bs(), b.bs(), b.bs(), b.bd(), b.bd(), b.bad), (0, 7, 256, 0x0101, 1.0, 0.0, false));
        assert_eq!((b.bl(), b.bad), (0, true));
        let mut b = Bits::new(&[0x82, 0x24, 0x4B, 0x0B, 0x51, 0x05]);
        assert_eq!((b.modular(), b.modular_signed(), b.modular_signed()), (4610, -11, 11));
        assert_eq!(b.handle(), (5, 5));
    }
}
