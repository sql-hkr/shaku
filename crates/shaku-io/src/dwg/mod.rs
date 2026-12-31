//! AutoCAD drawings (DWG), reading only.
//!
//! Written from what the Open Design Alliance publishes about the format, and checked against real
//! files with a DXF of the same drawing. Objects are turned into the group codes of DXF, which has
//! the same ones, so that what they mean is known in one place only.
mod bits;
mod file;
mod objects;

use crate::{Error, Report, dxf};
use shaku_core::Document;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub(crate) enum Version {
    V2000,
    V2004,
    V2010,
    V2013,
    V2018,
}

pub fn read(d: &[u8]) -> Result<(Document, Report), Error> {
    let v = match d.get(..6) {
        Some(b"AC1015") => Version::V2000,
        Some(b"AC1018") => Version::V2004,
        Some(b"AC1024") => Version::V2010,
        Some(b"AC1027") => Version::V2013,
        Some(b"AC1032") => Version::V2018,
        Some(b"AC1021") => return Err(Error::Format("DWG of AutoCAD 2007 to 2009 cannot be read; save it as DXF, or as another version of DWG".into())),
        _ => return Err(Error::Format("this version of DWG cannot be read; save the drawing as DXF, or as DWG 2000 or later".into())),
    };
    let page = d.get(0x13..0x15).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    Ok(dxf::build(objects::read(&file::parts(d, v)?, v, page)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shaku_core::*;

    /// Real files are not in the repository. `SHAKU_DWG_SAMPLES` names a folder of them; where there is
    /// a DXF of the same name, both have to give the same drawing.
    #[test]
    fn real_files() {
        let Ok(dir) = std::env::var("SHAKU_DWG_SAMPLES") else { return };
        for p in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "dwg")) {
            let data = std::fs::read(&p).unwrap();
            let (d, r) = read(&data).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            println!("{:?}: {} objects, {:?}", p.file_name().unwrap(), d.total(), r.skipped);
            assert!(!d.is_empty() && !r.skipped.keys().any(|k| k == "invalid" || k.contains("DWG")), "{p:?}: {r:?}");
            if let Ok(x) = std::fs::read(p.with_extension("dxf")) {
                println!("compared with its DXF");
                same(&d, &dxf::read(&x).unwrap().0);
            }
            damage(&data, (data.len() / 400).max(1));
        }
    }

    /// Damaged files may give an error or less, but never a panic.
    fn damage(data: &[u8], step: usize) {
        for at in (0..data.len()).step_by(step) {
            for flip in [0x55, 0xFF] {
                let mut broken = data.to_vec();
                broken[at] ^= flip;
                _ = read(&broken);
            }
            _ = read(&data[..at]);
        }
    }

    /// Writes bits, always in the longest form.
    #[derive(Default)]
    struct Pen(Vec<bool>);

    impl Pen {
        fn bits(mut self, v: u64, n: usize) -> Self {
            self.0.extend((0..n).rev().map(|i| v >> i & 1 == 1));
            self
        }
        fn raw(self, b: &[u8]) -> Self {
            b.iter().fold(self, |p, b| p.bits(*b as u64, 8))
        }
        fn b(self, v: &[u8]) -> Self {
            v.iter().fold(self, |p, v| p.bits(*v as u64, 1))
        }
        fn bs(self, v: &[u16]) -> Self {
            v.iter().fold(self, |p, v| p.bits(0, 2).raw(&v.to_le_bytes()))
        }
        fn bl(self, v: u32) -> Self {
            self.bits(0, 2).raw(&v.to_le_bytes())
        }
        fn bd(self, v: &[f64]) -> Self {
            v.iter().fold(self, |p, v| p.bits(0, 2).raw(&v.to_le_bytes()))
        }
        fn rd(self, v: &[f64]) -> Self {
            v.iter().fold(self, |p, v| p.raw(&v.to_le_bytes()))
        }
        fn text(self, s: &str) -> Self {
            self.bs(&[s.len() as u16]).raw(s.as_bytes())
        }
        fn bytes(&self) -> Vec<u8> {
            self.0.chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (i, b)| v | (*b as u8) << (7 - i))).collect()
        }
    }

    /// A file of AutoCAD 2000 with a layer and these objects (kind, colour, numbers) in the model.
    fn small(objects: Vec<(u16, u16, Pen)>) -> Vec<u8> {
        let entry = || Pen::default().bl(0);
        let (first, last) = (10u8, 9 + objects.len() as u8);
        let mut all = vec![
            (1u8, 0x30, entry().bl(1), vec![0, 0, 2, 2, 0]),
            (2, 0x31, entry().text("*Model_Space").b(&[0]).bs(&[0]).b(&[0; 6]).bd(&[0.0; 3]).text("").raw(&[0]).text("").bl(0), vec![1, 0, 0, 0, first, last]),
            // Locked, with the weight 0.25.
            (3, 0x33, entry().text("Walls").b(&[0]).bs(&[0]).b(&[0]).bs(&[0x18 | 7 << 5, 3]), vec![0, 0, 0, 0, 0]),
        ];
        for (i, (kind, color, own)) in objects.into_iter().enumerate() {
            let mut p = Pen::default().b(&[0]).bits(2, 2).bl(0).b(&[0]).bs(&[color]).bd(&[1.0]).bits(0, 4).bs(&[0]).raw(&[29]);
            p.0.extend(own.0);
            all.push((first + i as u8, kind, p, vec![0, 0, if first + i as u8 == last { 0 } else { first + i as u8 + 1 }, 3]));
        }
        let mut d = b"AC1015".to_vec();
        d.resize(0x100, 0);
        d[0x13] = 30;
        let mut map = vec![];
        let (mut before, mut place) = (0, 0);
        for (id, kind, own, refs) in all {
            let head = |n: u32| Pen::default().bs(&[kind]).raw(&n.to_le_bytes()).raw(&[1, id]).bs(&[0]);
            let mut p = head((head(0).0.len() + own.0.len()) as u32);
            p.0.extend(own.0);
            let body = refs.iter().fold(p, |p, r| p.raw(&[0x51, *r])).bytes();
            // Seven bits, and six with the sign.
            let step = d.len() - place;
            map.extend([id - before, (step & 127) as u8 | 128, (step >> 7) as u8]);
            (before, place) = (id, d.len());
            d.extend((body.len() as u16).to_le_bytes());
            d.extend(body);
        }
        let mut header = vec![0; 6000];
        header[16..20].copy_from_slice(&5900u32.to_le_bytes());
        let places = [&(map.len() as u16 + 2).to_be_bytes()[..], &map, &[0, 0, 0, 2]].concat();
        d[0x15] = 3;
        for (i, part) in [header, vec![0; 40], places].into_iter().enumerate() {
            let at = 0x19 + 9 * i;
            d[at] = i as u8;
            let from = d.len() as u32;
            d[at + 1..at + 5].copy_from_slice(&from.to_le_bytes());
            d[at + 5..at + 9].copy_from_slice(&(part.len() as u32).to_le_bytes());
            d.extend(part);
        }
        d
    }

    #[test]
    fn a_small_file() {
        let p = Pen::default;
        let d = small(vec![
            (0x13, 256, p().b(&[1]).rd(&[1.0]).bits(3, 2).rd(&[4.0, 2.0]).bits(3, 2).rd(&[6.0]).b(&[1, 1])),
            (0x11, 1, p().bd(&[5.0, 5.0, 0.0, 2.0]).b(&[1, 1]).bd(&[0.0, std::f64::consts::FRAC_PI_2])),
            (0x23, 0, p().bd(&[0.0, 0.0, 0.0, 8.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, std::f64::consts::TAU])),
            (0x4D, 5, p().bs(&[512]).bl(3).rd(&[0.0, 0.0]).bits(3, 2).rd(&[9.0]).bits(0, 4).bits(3, 2).rd(&[7.0])),
        ]);
        let (doc, r) = read(&d).unwrap();
        assert!(r.is_clean(), "{r:?}");
        let t = doc.tables();
        let l = t.layers.values().find(|l| l.name == "Walls").unwrap();
        assert!(l.locked && l.visible && l.color == Color::Aci(3) && l.weight == Some(25), "{l:?}");
        let e: Vec<_> = doc.iter().map(|(_, e)| e).collect();
        assert!(e.iter().all(|e| t.layers[&e.props.layer].name == "Walls"));
        assert_eq!(e.iter().map(|e| e.props.color).collect::<Vec<_>>(), [Color::ByLayer, Color::Aci(1), Color::ByBlock, Color::Aci(5)]);
        assert_eq!(e[0].kind, Kind::Line { a: vec2(1.0, 2.0), b: vec2(4.0, 6.0) });
        assert_eq!(e[1].kind, Kind::Arc { c: vec2(5.0, 5.0), r: 2.0, start: 0.0, sweep: std::f64::consts::FRAC_PI_2 });
        assert!(matches!(e[2].kind, Kind::Ellipse { major: Vec2 { x: 8.0, y: 0.0 }, ratio: 0.5, .. }));
        let Kind::Polyline(line) = &e[3].kind else { panic!("{:?}", e[3]) };
        assert!(line.closed && line.verts.iter().map(|v| v.p).eq([vec2(0.0, 0.0), vec2(9.0, 0.0), vec2(9.0, 7.0)]));
        damage(&d, 7);
        // The kind says more numbers than there are.
        let d = small(vec![(0x12, 256, p().bd(&[5.0, 5.0, 0.0]))]);
        assert!(!read(&d).unwrap().1.is_clean());
    }

    #[test]
    fn versions_that_cannot_be_read_say_so() {
        for v in ["AC1021", "AC1009", "AC1014"] {
            assert!(read(v.as_bytes()).err().unwrap().to_string().contains("save"), "{v}");
        }
        assert!(read(b"AC1032").is_err());
    }

    fn same(a: &Document, b: &Document) {
        let list = |d: &Document| {
            let layer = |e: &shaku_core::Entity| d.tables().layers[&e.props.layer].name.clone();
            d.everywhere().map(|(s, _, e)| (s, layer(e), e.props.color, e.props.linetype.clone(), e.props.weight, e.kind.clone())).collect::<Vec<_>>()
        };
        let (x, y) = (list(a), list(b));
        assert_eq!(x.len(), y.len());
        x.iter().zip(&y).for_each(|(x, y)| assert_eq!(format!("{x:.6?}"), format!("{y:.6?}")));
        let (s, t) = (a.tables(), b.tables());
        assert_eq!(format!("{:.6?}", s.layers), format!("{:.6?}", t.layers));
        assert_eq!(format!("{:.6?}", s.linetypes), format!("{:.6?}", t.linetypes));
        assert_eq!(format!("{:.6?}", s.layouts), format!("{:.6?}", t.layouts));
        assert_eq!(format!("{:.6?}", s.settings), format!("{:.6?}", t.settings));
        let named = |d: &Document| d.tables().blocks.iter().filter(|b| !b.0.starts_with('*')).map(|b| format!("{b:.6?}")).collect::<Vec<_>>();
        assert_eq!(named(a), named(b));
    }
}
