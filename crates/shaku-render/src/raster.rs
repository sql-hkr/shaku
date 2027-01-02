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

impl Placed {
    /// Without the pixels that do not show in `b`, except two more at the edge, with which programs
    /// mix the colours there.
    pub fn within(&self, b: &BBox) -> Option<Placed> {
        let (r, [o, x, y]) = (&self.raster, self.at);
        let (w, h) = (r.width as f64, r.height as f64);
        let (u, v) = ((x - o) * (1.0 / w), (y - o) * (1.0 / h));
        let b = self.clip.map_or(*b, |c| c.common(b));
        let det = u.cross(v);
        if b.is_empty() || det == 0.0 || !b.intersects(&BBox::of([o, x, y, x + y - o])) {
            return None;
        }
        let b = b.grow(2.0 * u.len().max(v.len()));
        if b.contains_box(&BBox::of([o, x, y, x + y - o])) {
            return Some(self.clone());
        }
        // The box as pixels, which a turned picture has more of than it shows.
        let p = BBox::of(b.corners().map(|p| vec2((p - o).cross(v) / det, u.cross(p - o) / det)));
        let (x0, x1, y0, y1) = (p.min.x.floor().clamp(0.0, w) as u32, p.max.x.ceil().clamp(0.0, w) as u32, p.min.y.floor().clamp(0.0, h) as u32, p.max.y.ceil().clamp(0.0, h) as u32);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        let mut rgba = Vec::with_capacity((x1 - x0) as usize * (y1 - y0) as usize * 4);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y as usize * r.width as usize + x as usize) * 4;
                let seen = b.contains(o + u * (x as f64 + 0.5) + v * (y as f64 + 0.5));
                rgba.extend(if seen { &r.rgba[i..i + 4] } else { &[0; 4] });
            }
        }
        let at = |x: u32, y: u32| o + u * x as f64 + v * y as f64;
        Some(Placed { raster: Raster { width: x1 - x0, height: y1 - y0, rgba }.into(), at: [at(x0, y0), at(x1, y0), at(x0, y1)], clip: self.clip })
    }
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
    fn what_does_not_show_is_left_out() {
        // 20 by 10 pixels of 1 by 1 at the origin. The number of each is its red and green.
        let rgba = (0..10u8).flat_map(|y| (0..20u8).flat_map(move |x| [x, y, 9, 255])).collect();
        let p = Placed { raster: Raster { width: 20, height: 10, rgba }.into(), at: [vec2(0., 10.), vec2(20., 10.), vec2(0., 0.)], clip: None };
        let b = |x0: f64, y0: f64, x1: f64, y1: f64| BBox::new(vec2(x0, y0), vec2(x1, y1));
        let all = p.within(&b(-5., -5., 25., 15.)).unwrap();
        assert!(Arc::ptr_eq(&all.raster, &p.raster) && p.within(&b(21., 0., 30., 10.)).is_none());
        // Columns 5 to 7 and rows 2 to 3 from the top, and two more on every side.
        let q = p.within(&b(5., 6., 8., 8.)).unwrap();
        assert_eq!((q.raster.width, q.raster.height, &q.raster.rgba[..4]), (7, 6, &[3, 0, 9, 255][..]));
        assert!(q.at[0].near(vec2(3., 10.), 1e-9) && q.at[1].near(vec2(10., 10.), 1e-9) && q.at[2].near(vec2(3., 4.), 1e-9), "{q:?}");
        // So does a viewport, and of a turned one the corners are emptied.
        assert_eq!(Placed { clip: Some(b(5., 6., 8., 8.)), ..p.clone() }.within(&b(-5., -5., 25., 15.)).unwrap().raster, q.raster);
        let t = Transform::rotate(std::f64::consts::FRAC_PI_4);
        let q = Placed { at: p.at.map(|c| t.apply(c)), ..p.clone() }.within(&BBox::of([t.apply(vec2(10., 5.))]).grow(1.0)).unwrap();
        let seen = q.raster.rgba.chunks(4).filter(|c| c[3] > 0).count();
        // A square of 6 by 6 around the middle has 36 pixels; on its corner it needs 8.49 both ways.
        assert!((30..=42).contains(&seen) && q.raster.width >= 9 && q.raster.rgba[3] == 0, "{seen} {:?}", q.raster);
        assert!(q.at[0].mid(q.at[2] + (q.at[1] - q.at[0])).near(t.apply(vec2(10., 5.)), 1e-9));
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
