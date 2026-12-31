//! Pictures placed in a drawing. The bytes are kept as they came. Where the file is missing or
//! cannot be read, the frame and the file name are shown.
use crate::entity::*;
use crate::geom::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::f64::consts::PI;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    /// Lower left corner.
    pub pos: Vec2,
    pub width: f64,
    pub height: f64,
    #[serde(default)]
    pub rotation: f64,
    /// File name as the drawing gives it, folders included.
    pub file: String,
    /// What Jw_cad wrote after the size: trimming, rotation, transparent colour.
    #[serde(default)]
    pub extra: String,
    /// Character height of the caption.
    pub label: f64,
    /// Angle of the JWW text record minus `rotation`.
    #[serde(default)]
    pub tilt: f64,
}

/// File name without folders and without the `.gz` of compressed pictures.
pub fn base_name(file: &str) -> &str {
    let n = file.rsplit(['\\', '/']).next().unwrap_or(file);
    match n.len().checked_sub(3).filter(|i| n.is_char_boundary(*i)) {
        Some(i) if n[i..].eq_ignore_ascii_case(".gz") => &n[..i],
        _ => n,
    }
}

impl Image {
    pub fn corners(&self) -> [Vec2; 4] {
        let (u, v) = (Vec2::polar(self.rotation, self.width), Vec2::polar(self.rotation + PI / 2.0, self.height));
        [self.pos, self.pos + u, self.pos + u + v, self.pos + v]
    }

    /// Frame and file name.
    pub fn parts(&self) -> Vec<Kind> {
        let h = self.label.min(self.height * 0.3);
        let mut t = Text::new(self.pos + vec2(h * 0.5, h * 0.5).rotate(self.rotation), h, base_name(&self.file));
        t.rotation = self.rotation;
        let (w, room) = (t.line_width(&t.content), self.width - h);
        if w > room {
            t.width = (room / w).max(0.05);
        }
        vec![Kind::Polyline(Polyline::new(self.corners(), true)), Kind::Text(t)]
    }

    /// Whether Jw_cad was told to show the whole picture. What the numbers for a part of it mean
    /// is not known, so such pictures are not drawn.
    pub fn is_whole(&self) -> bool {
        let f: Vec<f64> = self.extra.split(',').take(3).filter_map(|s| s.trim().parse().ok()).collect();
        self.extra.is_empty() || f == [0.0, 0.0, 1.0]
    }

    /// The frame follows the map; the picture itself is never mirrored.
    pub fn transform(&self, m: &Transform) -> Image {
        let u = m.dir(Vec2::polar(self.rotation, 1.0));
        let v = m.dir(Vec2::polar(self.rotation + PI / 2.0, 1.0));
        let c = self.corners().map(|p| m.apply(p));
        let mut out = Image { pos: c[0], width: self.width * u.len(), height: self.height * v.len(), label: self.label * v.len(), ..self.clone() };
        out.rotation = u.angle();
        if m.det() < 0.0 {
            // Of the two ways to turn the frame, take the more readable one.
            if readable_angle(u.angle()) == signed_angle(u.angle()) {
                out.pos = c[3];
            } else {
                (out.pos, out.rotation) = (c[1], signed_angle(u.angle() + PI));
            }
        }
        out
    }
}

/// Bytes; base64 text in the native format.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blob(pub Vec<u8>);

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

impl Blob {
    pub fn base64(&self) -> String {
        let mut out = String::with_capacity(self.0.len().div_ceil(3) * 4);
        for c in self.0.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                out.push(if i <= c.len() { DIGITS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }
}

impl Serialize for Blob {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.base64())
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Blob, D::Error> {
        let s = String::deserialize(d)?;
        let s = s.trim_end_matches('=').as_bytes();
        let mut out = Vec::with_capacity(s.len() / 4 * 3 + 2);
        for c in s.chunks(4) {
            let mut n = 0u32;
            for i in 0..4 {
                let v = match c.get(i) {
                    None => 0,
                    Some(b) => DIGITS.iter().position(|d| d == b).ok_or_else(|| serde::de::Error::custom("bad base64"))?,
                };
                n = n << 6 | v as u32;
            }
            out.extend(&n.to_be_bytes()[1..(1 + c.len() * 3 / 4).min(4)]);
        }
        Ok(Blob(out))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub name: String,
    pub data: Arc<Blob>,
}

impl Picture {
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Picture {
        Picture { name: name.into(), data: Arc::new(Blob(data)) }
    }
    /// PNG, JPEG, BMP, or one of them compressed.
    pub fn is_known(&self) -> bool {
        [&b"\x89PNG"[..], b"\xFF\xD8\xFF", b"BM", b"\x1F\x8B"].iter().any(|m| self.data.0.starts_with(m))
    }
}

/// Picture files that travel inside the drawing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pictures {
    pub files: Vec<Picture>,
    /// The JWW file gave the sizes in eight bytes instead of four.
    #[serde(default)]
    pub wide: bool,
    /// End of a JWW file that could not be taken apart, kept as it was.
    #[serde(default)]
    pub rest: Option<Arc<Blob>>,
}

impl Pictures {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.rest.is_none()
    }
    pub fn get(&self, file: &str) -> Option<&Picture> {
        self.files.iter().find(|p| base_name(&p.name).eq_ignore_ascii_case(base_name(file)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        for n in 0..9u8 {
            let b = Blob((0..n).map(|i| i.wrapping_mul(77) ^ 0xF1).collect());
            let s = serde_json::to_string(&b).unwrap();
            assert_eq!(serde_json::from_str::<Blob>(&s).unwrap(), b);
        }
        assert_eq!(serde_json::to_string(&Blob(b"Man, M".to_vec())).unwrap(), "\"TWFuLCBN\"");
        assert_eq!(serde_json::to_string(&Blob(b"Ma".to_vec())).unwrap(), "\"TWE=\"");
        assert!(serde_json::from_str::<Blob>("\"a?b=\"").is_err());
    }

    #[test]
    fn names() {
        assert_eq!(base_name("C:\\JWW\\写真.bmp.gz"), "写真.bmp");
        assert_eq!(base_name("a/b.BMP"), "b.BMP");
        assert_eq!((base_name("図"), base_name(".gz")), ("図", ""));
    }

    #[test]
    fn mirrored_image_covers_the_mirrored_frame() {
        let i = Image { pos: vec2(5., 2.), width: 10., height: 4., rotation: 0.3, file: "a.bmp".into(), extra: String::new(), label: 1., tilt: 0. };
        for m in [Transform::mirror(Vec2::ZERO, vec2(0., 1.)), Transform::mirror(Vec2::ZERO, vec2(3., 1.)), Transform::rotate(2.0)] {
            let want = BBox::of(i.corners().map(|p| m.apply(p)));
            let got = BBox::of(i.transform(&m).corners());
            assert!(want.min.near(got.min, 1e-9) && want.max.near(got.max, 1e-9));
        }
    }
}
