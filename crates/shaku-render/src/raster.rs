//! Pictures placed in a drawing: decoding, and where each of them is.
use flate2::read::GzDecoder;
use shaku_core::*;
use std::io::{Cursor, Read};
use std::sync::{Arc, LazyLock, Mutex, Weak};

/// Four bytes for each pixel, rows from the top.
#[derive(Debug, PartialEq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Longer side of what is kept: enough for A3 at 250 dpi, and textures of any graphics chip.
const LARGEST: u32 = 4096;
/// Memory a file may ask for while it is read.
const MEMORY: u64 = 1 << 29;

/// A picture and three corners of it: upper left, upper right, lower left.
#[derive(Clone, Debug)]
pub struct Placed {
    pub raster: Arc<Raster>,
    pub at: [Vec2; 3],
    /// Nothing of it shows outside, in the units of the drawing.
    pub clip: Option<BBox>,
}

impl Raster {
    pub fn read(data: &[u8]) -> Option<Raster> {
        let mut plain = vec![];
        let data = if data.starts_with(&[0x1F, 0x8B]) {
            GzDecoder::new(data).take(MEMORY).read_to_end(&mut plain).ok()?;
            &plain
        } else {
            data
        };
        let mut r = image::ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MEMORY);
        r.limits(limits);
        let img = r.decode().ok()?.into_rgba8();
        let mut out = Raster { width: img.width(), height: img.height(), rgba: img.into_raw() };
        while out.width.max(out.height) > LARGEST {
            out = out.half();
        }
        (out.width > 0 && out.height > 0).then_some(out)
    }

    /// Two by two pixels become one.
    pub fn half(&self) -> Raster {
        let (w, h) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let at = |x: u32, y: u32, c: usize| self.rgba[(y.min(self.height - 1) as usize * self.width as usize + x.min(self.width - 1) as usize) * 4 + c] as u32;
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let (x, y) = (x * 2, y * 2);
                    rgba.push(((at(x, y, c) + at(x + 1, y, c) + at(x, y + 1, c) + at(x + 1, y + 1, c) + 2) / 4) as u8);
                }
            }
        }
        Raster { width: w, height: h, rgba }
    }

    /// Without transparency, on a colour.
    pub fn on(&self, back: Rgb) -> Vec<u8> {
        let mix = |c: u8, b: u8, a: u8| ((c as u32 * a as u32 + b as u32 * (255 - a as u32) + 127) / 255) as u8;
        self.rgba.chunks(4).flat_map(|p| [mix(p[0], back.0, p[3]), mix(p[1], back.1, p[3]), mix(p[2], back.2, p[3])]).collect()
    }
}

type Cache = Mutex<Vec<(Weak<Blob>, Option<Arc<Raster>>)>>;
static READ: LazyLock<Cache> = LazyLock::new(Default::default);

/// Read once, and kept as long as a drawing has the file.
pub fn decoded(data: &Arc<Blob>) -> Option<Arc<Raster>> {
    let mut all = READ.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|x| x.0.strong_count() > 0);
    if let Some(x) = all.iter().find(|x| std::ptr::eq(x.0.as_ptr(), Arc::as_ptr(data))) {
        return x.1.clone();
    }
    let new = Raster::read(&data.0).map(Arc::new);
    all.push((Arc::downgrade(data), new.clone()));
    new
}

/// All that show, from the back to the front. They lie behind everything else.
pub fn placed(doc: &Document) -> Vec<Placed> {
    let mut out = vec![];
    // Most drawings have none.
    if doc.tables().pictures.files.is_empty() {
        return out;
    }
    for (_, e) in doc.iter().filter(|(i, e)| doc.is_drawn(*i, e)) {
        if let Kind::Viewport(v) = &e.kind {
            let m = v.map();
            let model = doc.view(MODEL);
            for (_, e) in doc.seen_in(v) {
                out.extend(of(&model, e).into_iter().map(|p| Placed { at: p.at.map(|q| m.apply(q)), clip: Some(v.frame()), ..p }));
            }
        } else {
            out.extend(of(doc, e));
        }
    }
    out
}

fn of(doc: &Document, e: &Entity) -> Vec<Placed> {
    let one = |i: picture::Image| {
        let raster = decoded(&doc.tables().pictures.get(&i.file)?.data)?;
        let c = i.corners();
        Some(Placed { raster, at: [c[3], c[2], c[0]], clip: None })
    };
    doc.images_of(e).into_iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Look, Page, pdf, png, svg};

    /// Red on the left, blue on the right, 20 × 10 at the origin.
    fn drawing() -> Document {
        let mut d = Document::new();
        let data = png::encode_rgba(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        d.tables_mut().pictures.files.push(Picture::new("a.png", data));
        d.add(Kind::Image(picture::Image { pos: Vec2::ZERO, width: 20., height: 10., rotation: 0., file: "a.png".into(), extra: String::new(), label: 1., tilt: 0. }));
        d
    }
    fn at(d: &Document, x: f64, y: f64) -> [u8; 3] {
        let page = Page::window(BBox::new(vec2(-10., -10.), vec2(30., 30.)), 40.);
        let (w, h, p) = png::pixels(d, &page, Look::PAPER, 400).unwrap();
        let i = (((30. - y) * 10.) as u32 * w + ((x + 10.) * 10.) as u32) as usize * 4;
        assert_eq!((w, h), (400, 400));
        [p[i], p[i + 1], p[i + 2]]
    }

    #[test]
    fn pictures_show_the_right_way_round() {
        let mut d = drawing();
        assert_eq!((at(&d, 2., 5.), at(&d, 18., 5.), at(&d, 10., 15.)), ([255, 0, 0], [0, 0, 255], [255, 255, 255]));
        // The name is not written over a picture that shows.
        assert_eq!(d.expand(d.get(1).unwrap()).len(), 1);
        // What is drawn lies in front, and a wipeout hides it.
        d.add(Kind::Hatch(Hatch { loops: vec![[vec2(0., 0.), vec2(5., 0.), vec2(5., 10.), vec2(0., 10.)].map(PVertex::from).to_vec()], fill: HatchFill::Mask }));
        assert_eq!(at(&d, 2., 5.), [255, 255, 255]);
        // A quarter turn puts the red end below.
        let mut d = drawing();
        d.set_kind(1, d.get(1).unwrap().kind.transform(&Transform::rotate(std::f64::consts::FRAC_PI_2)));
        assert_eq!((at(&d, -5., 2.), at(&d, -5., 18.)), ([255, 0, 0], [0, 0, 255]));
    }

    #[test]
    fn viewports_cut_them_off() {
        let mut d = drawing();
        let s = d.add_layout("a", (40., 40.));
        d.switch(s);
        // The left half at 1:1, from 0 to 10.
        d.add(Kind::Viewport(Viewport { target: vec2(5., 5.), center: vec2(5., 5.), width: 10., height: 10., scale: 1., ..Viewport::fit(BBox::new(Vec2::ZERO, vec2(10., 10.)), &BBox::new(Vec2::ZERO, vec2(10., 10.))) }.into()));
        assert_eq!((at(&d, 2., 5.), at(&d, 18., 5.)), ([255, 0, 0], [255, 255, 255]));
    }

    #[test]
    fn once_in_a_file() {
        let mut d = drawing();
        d.add(d.get(1).unwrap().kind.transform(&Transform::translate(vec2(50., 0.))));
        let s = String::from_utf8_lossy(&pdf::write(&d, &Page::of(&d), Look::PAPER)).into_owned();
        assert_eq!(s.matches("/Subtype /Image").count(), 1);
        let s = String::from_utf8(svg::write(&d, &Page::of(&d), Look::PAPER)).unwrap();
        assert_eq!(s.matches("data:image/png").count(), 2);
        assert!(Raster::read(b"BM nonsense").is_none() && Raster::read(b"").is_none());
    }

    #[test]
    fn damaged_files_are_no_pictures() {
        let img = image::RgbImage::from_fn(12, 9, |x, y| image::Rgb([x as u8 * 20, y as u8 * 25, 90]));
        for f in [image::ImageFormat::Png, image::ImageFormat::Jpeg, image::ImageFormat::Bmp] {
            let mut data = Cursor::new(vec![]);
            img.write_to(&mut data, f).unwrap();
            let data = data.into_inner();
            assert_eq!(Raster::read(&data).map(|r| (r.width, r.height)), Some((12, 9)), "{f:?}");
            for i in 0..data.len() {
                Raster::read(&data[..i]);
                for v in [0, 0x7F, 0xFF] {
                    let mut d = data.clone();
                    d[i] = v;
                    // Whatever comes out, nothing falls over and nothing is larger than allowed.
                    assert!(Raster::read(&d).is_none_or(|r| r.width.max(r.height) <= LARGEST && r.rgba.len() == (r.width * r.height * 4) as usize));
                }
            }
        }
    }

    #[test]
    fn halves() {
        let r = Raster { width: 3, height: 1, rgba: [[0u8; 4], [100; 4], [50; 4]].concat() };
        assert_eq!(r.half(), Raster { width: 2, height: 1, rgba: [[50u8; 4], [50; 4]].concat() });
    }
}
