//! The file around the objects. AutoCAD 2000 has the parts one after the other; from 2004 on they are
//! cut into packed pages, and two lists tell where these are.
use super::Version;
use crate::Error;
use std::collections::HashMap;
use std::ops::Range;

type R<T> = Result<T, Error>;

pub struct Parts {
    pub header: Vec<u8>,
    pub classes: Vec<u8>,
    pub handles: Vec<u8>,
    pub objects: Vec<u8>,
}

fn bad(what: &str) -> Error {
    Error::Format(format!("DWG: {what}"))
}

fn cut(d: &[u8], r: Range<usize>) -> R<&[u8]> {
    d.get(r).ok_or_else(|| bad("the file ends early"))
}
fn u32_at(d: &[u8], at: usize) -> R<usize> {
    Ok(u32::from_le_bytes(cut(d, at..at.saturating_add(4))?.try_into().unwrap()) as usize)
}

pub fn parts(d: &[u8], v: Version) -> R<Parts> {
    if v == Version::V2000 { plain(d) } else { paged(d) }
}

fn plain(d: &[u8]) -> R<Parts> {
    let mut found: [&[u8]; 3] = [&[]; 3];
    for i in 0..u32_at(d, 0x15)?.min(10) {
        let at = 0x19 + 9 * i;
        let n = cut(d, at..at + 1)?[0] as usize;
        let from = u32_at(d, at + 1)?;
        if let Some(f) = found.get_mut(n) {
            *f = cut(d, from..from.saturating_add(u32_at(d, at + 5)?))?;
        }
    }
    let [header, classes, handles] = found.map(<[u8]>::to_vec);
    Ok(Parts { header, classes, handles, objects: d.to_vec() })
}

/// No drawing unpacks to more than this.
const MOST: usize = 1 << 31;

fn paged(d: &[u8]) -> R<Parts> {
    if u32_at(d, 0x18)? & 1 != 0 {
        return Err(bad("the drawing is protected by a password"));
    }
    // The second part of the file header is covered by a row of numbers.
    let mut seed = 1u32;
    let head: Vec<u8> = cut(d, 0x80..0x80 + 0x6C)?
        .iter()
        .map(|b| {
            seed = seed.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
            b ^ (seed >> 16) as u8
        })
        .collect();
    if !head.starts_with(b"AcFssFcAJMB") {
        return Err(bad("the file header is damaged"));
    }
    let system = |at: usize| -> R<Vec<u8>> {
        let (size, packed) = (u32_at(d, at + 4)?, u32_at(d, at + 8)?);
        unpack(cut(d, at + 20..(at + 20).saturating_add(packed))?, size)
    };
    let list = system(u32_at(&head, 0x54)?.saturating_add(0x100))?;
    // Number of a page → where it is. Negative numbers are holes, with four values more.
    let (mut pages, mut i, mut at) = (HashMap::new(), 0, 0x100usize);
    while i + 8 <= list.len() {
        let (n, size) = (u32_at(&list, i)? as u32 as i32, u32_at(&list, i + 4)?);
        pages.insert(n, at);
        at = at.saturating_add(size);
        i += if n < 0 { 24 } else { 8 };
    }
    let page = |n: usize| pages.get(&(n as i32)).copied().ok_or_else(|| bad("a page is missing"));
    let map = system(page(u32_at(&head, 0x5C)?)?)?;
    let mut found: HashMap<String, Vec<u8>> = HashMap::new();
    let mut at = 0x14;
    for _ in 0..u32_at(&map, 0)? {
        let (size, count, most) = (u32_at(&map, at)?, u32_at(&map, at + 8)?, u32_at(&map, at + 12)?);
        let (packed, secret) = (u32_at(&map, at + 20)? == 2, u32_at(&map, at + 28)?);
        let name = cut(&map, at + 32..at + 96)?;
        let name = String::from_utf8_lossy(name.split(|b| *b == 0).next().unwrap_or(name)).into_owned();
        at += 96;
        let wanted = matches!(name.as_str(), "AcDb:Header" | "AcDb:Classes" | "AcDb:Handles" | "AcDb:AcDbObjects");
        if wanted && secret == 1 {
            return Err(bad("the drawing is protected by a password"));
        }
        if wanted && size > d.len().saturating_mul(300).min(MOST) {
            return Err(bad("a part has an impossible size"));
        }
        let mut out = vec![0; if wanted { size } else { 0 }];
        for _ in 0..count {
            let (n, start) = (u32_at(&map, at)?, u32_at(&map, at + 8)?);
            at += 16;
            if !wanted {
                continue;
            }
            let from = page(n)?;
            // The head of a page is covered with its address.
            let mask = 0x4164_536B ^ from;
            let len = u32_at(d, from + 8)? ^ mask;
            let full = most.min(size.saturating_sub(start));
            let body = cut(d, from + 32..(from + 32).saturating_add(len))?;
            let body = if packed { unpack(body, full)? } else { body[..full.min(len)].to_vec() };
            out[start.min(size)..][..body.len()].copy_from_slice(&body);
        }
        found.insert(name, out);
    }
    let mut take = |n: &str| found.remove(n).ok_or_else(|| bad(&format!("{n} is missing")));
    Ok(Parts { header: take("AcDb:Header")?, classes: take("AcDb:Classes")?, handles: take("AcDb:Handles")?, objects: take("AcDb:AcDbObjects")? })
}

/// Undoes the packing: runs of plain bytes, and copies of what came before.
/// Gives `size` bytes at the most, as pages are filled up behind the end of a part.
fn unpack(d: &[u8], size: usize) -> R<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(size.min(d.len().saturating_mul(300)));
    let mut it = d.iter().copied();
    let mut next = || it.next().ok_or_else(|| bad("packed data ends early"));
    // Zeros add 255 each, up to a byte that is not zero.
    fn long(next: &mut impl FnMut() -> R<u8>, mut n: usize) -> R<usize> {
        loop {
            match next()? {
                0 => n += 255,
                b => return Ok(n + b as usize),
            }
        }
    }
    // How many plain bytes there are, or the code of the next copy.
    let run = |next: &mut dyn FnMut() -> R<u8>| -> R<(usize, u8)> {
        Ok(match next()? {
            0 => (long(&mut || next(), 15)? + 3, 0),
            b @ 1..=15 => (b as usize + 3, 0),
            b => (0, b),
        })
    };
    let (mut plain, mut code) = run(&mut next)?;
    loop {
        for _ in 0..plain {
            out.push(next()?);
        }
        if code == 0 {
            code = next()?;
        }
        if code == 0x11 || out.len() >= size {
            break;
        }
        let low = |b: u8| (b >> 2) as usize;
        let (len, back, rest) = if code >= 0x40 {
            ((code >> 4) as usize - 1, (next()? as usize) << 2 | (code as usize & 12) >> 2, code & 3)
        } else if code >= 0x20 {
            let len = if code == 0x20 { long(&mut next, 31)? } else { (code & 31) as usize } + 2;
            let b = next()?;
            (len, low(b) | (next()? as usize) << 6, b & 3)
        } else if code >= 0x10 {
            let len = if code & 7 == 0 { long(&mut next, 7)? } else { (code & 7) as usize } + 2;
            let b = next()?;
            (len, (low(b) | (next()? as usize) << 6 | (code as usize & 8) << 11) + 0x3FFF, b & 3)
        } else {
            return Err(bad("packed data is damaged"));
        };
        let from = out.len().checked_sub(back + 1).ok_or_else(|| bad("packed data is damaged"))?;
        for i in from..from + len.min(size.saturating_sub(out.len())) {
            out.push(out[i]);
        }
        (plain, code) = if rest == 0 { run(&mut next)? } else { (rest as usize, 0) };
    }
    out.truncate(size);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacking() {
        // Four plain bytes; three copied from four back, and one plain; six ones from one back; end.
        let d = [0x01, b'a', b'b', b'c', b'd', 0x4D, 0x00, b'1', 0x70, 0x00, 0x11, 0, 0];
        assert_eq!(unpack(&d, 100).unwrap(), b"abcdabc1111111");
        assert_eq!(unpack(&d, 6).unwrap(), b"abcdab");
        (0..d.len() - 3).for_each(|n| assert!(unpack(&d[..n], 100).is_err(), "{n}"));
        assert!(unpack(&[0x01, 1, 2, 3, 4, 0x4C, 0xFF], 100).is_err());
    }
}
