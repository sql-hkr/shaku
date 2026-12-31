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
    /// Characters that became `〓`, each once.
    pub lost: String,
    classes: HashMap<&'static str, u32>,
    next: u32,
}

impl Writer {
    pub fn new() -> Self {
        Writer { next: 1, ..Default::default() }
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
    /// Shift_JIS; characters outside it become `〓`, the printers' placeholder.
    pub fn string(&mut self, s: &str) {
        let mut b = vec![];
        for c in s.chars() {
            let mut buf = [0; 4];
            let (e, _, bad) = SHIFT_JIS.encode(c.encode_utf8(&mut buf));
            if !bad {
                b.extend(e.iter());
                continue;
            }
            b.extend([0x81, 0xAC]);
            if !self.lost.contains(c) {
                self.lost.push(c);
            }
        }
        match b.len() {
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
        let mut w = Writer::new();
        let long = "あ".repeat(200);
        w.string("寸法");
        w.string(&long);
        w.string("a😀b");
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
        assert_eq!(r.string().unwrap(), "a〓b");
        for _ in 0..39_999 {
            assert_eq!(r.object().unwrap(), "CDataSen");
        }
        assert_eq!(r.object().unwrap(), "CDataEnko");
        assert_eq!(r.object().unwrap(), "CDataSen");
        assert_eq!(r.object().unwrap(), "CDataEnko");
        assert!(r.u8().is_err());
    }
}
