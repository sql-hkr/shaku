//! The subset of MFC `CArchive` that JWW uses. Little-endian throughout.
use crate::Error;
use encoding_rs::{SHIFT_JIS, UTF_16LE};
use std::collections::HashMap;

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    /// Classes by map index. Objects take an index too.
    classes: HashMap<u32, String>,
    next: u32,
}

type R<T> = Result<T, Error>;

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0, classes: HashMap::new(), next: 1 }
    }
    pub fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.data.len());
        let end = end.ok_or_else(|| Error::Format(format!("JWW: file ends early at byte {}", self.pos)))?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    /// Everything not read yet.
    pub fn rest(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }
    pub fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn f64(&mut self) -> R<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn skip(&mut self, n: usize) -> R<()> {
        self.take(n).map(|_| ())
    }

    pub fn string(&mut self) -> R<String> {
        let mut wide = false;
        let mut n = self.u8()? as usize;
        if n == 0xFF {
            n = self.u16()? as usize;
            if n == 0xFFFE {
                wide = true;
                n = self.u8()? as usize;
                if n == 0xFF {
                    n = self.u16()? as usize;
                }
            }
            if n == 0xFFFF {
                n = self.u32()? as usize;
            }
        }
        let bytes = self.take(if wide { n.saturating_mul(2) } else { n })?;
        Ok(if wide { UTF_16LE.decode(bytes).0 } else { SHIFT_JIS.decode(bytes).0 }.into_owned())
    }

    /// Number of elements of a `CObList`.
    pub fn count(&mut self) -> R<u32> {
        match self.u16()? {
            0xFFFF => self.u32(),
            n => Ok(n as u32),
        }
    }

    /// Class name of the next object.
    pub fn object(&mut self) -> R<String> {
        let at = self.pos;
        let tag = self.u16()?;
        let name = if tag == 0xFFFF {
            let _schema = self.u16()?;
            let n = self.u16()? as usize;
            let name = String::from_utf8_lossy(self.take(n)?).into_owned();
            self.classes.insert(self.next, name.clone());
            self.next += 1;
            name
        } else {
            let (is_class, idx) = if tag == 0x7FFF {
                let t = self.u32()?;
                (t & 0x8000_0000 != 0, t & 0x7FFF_FFFF)
            } else {
                (tag & 0x8000 != 0, (tag & 0x7FFF) as u32)
            };
            match self.classes.get(&idx) {
                Some(n) if is_class => n.clone(),
                _ => return Err(Error::Format(format!("JWW: unexpected object tag at byte {at}"))),
            }
        };
        self.next += 1;
        Ok(name)
    }
}

#[derive(Default)]
pub struct Writer {
    pub out: Vec<u8>,
    /// UTF-16 as Jw_cad 10 writes it, instead of Shift_JIS.
    pub wide: bool,
    /// Characters outside Shift_JIS, each once.
    pub beyond: String,
    classes: HashMap<&'static str, u32>,
    next: u32,
}

impl Writer {
    pub fn new(wide: bool) -> Self {
        Writer { next: 1, wide, ..Default::default() }
    }
    pub fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    pub fn u16(&mut self, v: u16) {
        self.out.extend(v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.out.extend(v.to_le_bytes());
    }
    pub fn u32s(&mut self, v: &[u32]) {
        v.iter().for_each(|x| self.u32(*x));
    }
    pub fn f64(&mut self, v: f64) {
        self.out.extend(v.to_le_bytes());
    }
    pub fn f64s(&mut self, v: &[f64]) {
        v.iter().for_each(|x| self.f64(*x));
    }
    /// Characters without a code become `〓` in Shift_JIS, the printers' placeholder.
    pub fn string(&mut self, s: &str) {
        let (mut b, mut n) = (vec![], 0);
        for c in s.chars() {
            let mut buf = [0; 4];
            let (e, _, bad) = SHIFT_JIS.encode(c.encode_utf8(&mut buf));
            if bad && !self.beyond.contains(c) {
                self.beyond.push(c);
            }
            if self.wide {
                b.extend(c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_le_bytes()));
                n += c.len_utf16();
            } else {
                b.extend(if bad { &[0x81, 0xAC] } else { &*e });
                n = b.len();
            }
        }
        if self.wide {
            self.out.extend([0xFF, 0xFE, 0xFF]);
        }
        match n {
            n if n < 0xFF => self.u8(n as u8),
            n if n < 0xFFFE => {
                self.u8(0xFF);
                self.u16(n as u16);
            }
            n => {
                self.u8(0xFF);
                self.u16(0xFFFF);
                self.u32(n as u32);
            }
        }
        self.out.extend(b);
    }
    pub fn count(&mut self, n: usize) {
        if n < 0xFFFF {
            self.u16(n as u16);
        } else {
            self.u16(0xFFFF);
            self.u32(n as u32);
        }
    }
    pub fn object(&mut self, class: &'static str, schema: u16) {
        match self.classes.get(class) {
            Some(&i) if i < 0x7FFF => self.u16(0x8000 | i as u16),
            Some(&i) => {
                self.u16(0x7FFF);
                self.u32(0x8000_0000 | i);
            }
            None => {
                self.u16(0xFFFF);
                self.u16(schema);
                self.u16(class.len() as u16);
                self.out.extend(class.as_bytes());
                self.classes.insert(class, self.next);
                self.next += 1;
            }
        }
        self.next += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_tags() {
        let mut w = Writer::new(false);
        let long = "あ".repeat(200);
        w.string("寸法");
        w.string(&long);
        for i in 0..40_000 {
            w.object("CDataSen", 600);
            if i == 39_998 {
                w.object("CDataEnko", 600);
            }
        }
        w.object("CDataEnko", 600);
        let mut r = Reader::new(&w.out);
        assert_eq!(r.string().unwrap(), "寸法");
        assert_eq!(r.string().unwrap(), long);
        for _ in 0..39_999 {
            assert_eq!(r.object().unwrap(), "CDataSen");
        }
        assert_eq!(r.object().unwrap(), "CDataEnko");
        assert_eq!(r.object().unwrap(), "CDataSen");
        assert_eq!(r.object().unwrap(), "CDataEnko");
        assert!(r.u8().is_err());
    }

    #[test]
    fn wide_strings() {
        let mut w = Writer::new(true);
        // As Jw_cad 10.04 writes an empty string and a layer name.
        w.string("");
        w.string("改修");
        assert_eq!(w.out, [0xFF, 0xFE, 0xFF, 0, 0xFF, 0xFE, 0xFF, 2, 0x39, 0x65, 0xEE, 0x4F]);
        // The length counts units, of which an emoji has two.
        let all = ["é😀".to_string(), "あ".repeat(254), "あ".repeat(255), "😀".repeat(40_000)];
        all.iter().for_each(|s| w.string(s));
        assert_eq!(w.out[12..16], [0xFF, 0xFE, 0xFF, 3]);
        let mut r = Reader::new(&w.out[12..]);
        for s in all {
            assert_eq!(r.string().unwrap(), s);
        }
        assert_eq!(w.beyond, "é😀");
    }
}
