//! Flattening: entities become polylines and filled areas.
use crate::Page;
use crate::font;
use crate::raster::{self, Placed};
pub use lyon_tessellation::FillRule;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillTessellator, FillVertex, VertexBuffers, math::point, path::Path};
use shaku_core::entity::loop_points;
use shaku_core::style::{AUXILIARY, aci_rgb};
use shaku_core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    /// White on a dark background, black on paper.
    Foreground,
    /// What is behind the drawing, to cover something with.
    Paper,
    Rgb(Rgb),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    /// Line weight in paper millimetres.
    Paper(f64),
    /// Real width in drawing units.
    World(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub ink: Ink,
    pub width: Width,
}

/// A filled area. Letters come with `tris`, the same area as triangles; their shapes stay
/// where they are as long as the program runs, so an address is enough to know one again.
pub struct Fill<'a> {
    pub loops: &'a [Vec<Vec2>],
    pub rule: FillRule,
    pub tris: Option<&'a [Vec2]>,
    pub m: Transform,
}

pub trait Sink {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen);
    fn fill(&mut self, area: &Fill, ink: Ink);
    /// The window paints pictures itself.
    fn picture(&mut self, _: &Placed) {}
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Largest distance between a curve and its polyline.
    pub tol: f64,
    /// Smallest visible detail; finer dashes become solid. 0 = keep everything.
    pub detail: f64,
    /// For output: leaves out construction lines and layers that do not print.
    pub plot: bool,
    /// What will be seen, which is as far as lines without end are drawn. `None` leaves them out.
    pub area: Option<BBox>,
}

/// Line weight of layers without one, in 1/100 mm.
pub const DEFAULT_WEIGHT: u16 = 25;
const MAX_DASHES: f64 = 20_000.0;

pub fn draw(doc: &Document, o: &Options, sink: &mut dyn Sink) {
    raster::placed(doc).iter().for_each(|p| sink.picture(p));
    for (_, e) in doc.iter().filter(|(i, e)| doc.is_drawn(*i, e)) {
        draw_entity(doc, e, o, sink);
    }
}

pub fn draw_entity(doc: &Document, e: &Entity, o: &Options, sink: &mut dyn Sink) {
    match &e.kind {
        Kind::Insert(_) | Kind::Dimension(_) | Kind::Image(_) => {
            for c in doc.expand(e) {
                let shown = c.props.layer == e.props.layer || doc.tables().layer(c.props.layer).is_shown();
                if shown {
                    simple(doc, &c, o, sink);
                }
            }
        }
        Kind::Viewport(v) => {
            if doc.space() != MODEL {
                view(doc, v, o, sink);
            }
            if doc.tables().layer(e.props.layer).is_shown() {
                simple(doc, e, o, sink);
            }
        }
        _ => simple(doc, e, o, sink),
    }
}

/// What shows in a viewport. The model is drawn as always, at the scale of the viewport so that
/// dashes and points have the size they have elsewhere on the sheet, and everything is moved to
/// its place and cut off at the frame on the way. No sink has to know.
fn view(doc: &Document, v: &Viewport, o: &Options, sink: &mut dyn Sink) {
    let mut model = doc.view(MODEL);
    model.tables_mut().settings.scale = v.scale;
    let o = Options { tol: o.tol * v.scale, detail: o.detail * v.scale, area: Some(v.seen()), ..*o };
    let mut w = Window { sink, m: v.map(), clip: v.frame(), k: 1.0 / v.scale };
    for (_, e) in doc.seen_in(v) {
        draw_entity(&model, e, &o, &mut w);
    }
}

struct Window<'a> {
    sink: &'a mut dyn Sink,
    m: Transform,
    clip: BBox,
    k: f64,
}

impl Sink for Window<'_> {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        let mut pts: Vec<Vec2> = pts.iter().map(|p| self.m.apply(*p)).collect();
        let wide = if let Width::World(w) = pen.width { w * self.k } else { 0.0 };
        let pen = Pen { width: if wide > 0.0 { Width::World(wide) } else { pen.width }, ..pen };
        let all = BBox::of(pts.iter().copied()).grow(wide / 2.0);
        if self.clip.contains_box(&all) {
            return self.sink.stroke(&pts, closed, pen);
        }
        if !self.clip.intersects(&all) {
            return;
        }
        if wide > 0.0 {
            if closed {
                pts.push(pts[0]);
            }
            // The edge of the frame cuts through its width as well.
            let loops: Vec<Vec<Vec2>> = pts.windows(2).filter_map(|w| cut(&bar(w[0], w[1], wide / 2.0), &self.clip)).collect();
            if !loops.is_empty() {
                self.sink.fill(&Fill { loops: &loops, rule: FillRule::NonZero, tris: None, m: Transform::IDENTITY }, pen.ink);
            }
            return;
        }
        stroke_in(&self.clip, &pts, closed, pen, self.sink);
    }

    fn fill(&mut self, a: &Fill, ink: Ink) {
        fill_in(&self.clip, &Fill { m: a.m.then(self.m), ..*a }, ink, self.sink);
    }
}

fn stroke_in(clip: &BBox, pts: &[Vec2], closed: bool, pen: Pen, sink: &mut dyn Sink) {
    let mut run: Vec<Vec2> = vec![];
    let back = closed.then(|| [pts[pts.len() - 1], pts[0]]);
    for w in pts.windows(2).chain(back.as_ref().map(|w| &w[..])) {
        let Some((a, b)) = clip.clip(w[0], w[1]) else { continue };
        if run.last() != Some(&a) {
            if run.len() > 1 {
                sink.stroke(&run, false, pen);
            }
            run = vec![a];
        }
        run.push(b);
    }
    if run.len() > 1 {
        sink.stroke(&run, false, pen);
    }
}

fn fill_in(clip: &BBox, a: &Fill, ink: Ink, sink: &mut dyn Sink) {
    let all = BBox::of(a.loops.iter().flatten().map(|p| a.m.apply(*p)));
    if clip.contains_box(&all) {
        return sink.fill(a, ink);
    }
    if !clip.intersects(&all) {
        return;
    }
    let loops: Vec<Vec<Vec2>> = a.loops.iter().filter_map(|l| cut(&l.iter().map(|p| a.m.apply(*p)).collect::<Vec<_>>(), clip)).collect();
    if !loops.is_empty() {
        sink.fill(&Fill { loops: &loops, rule: a.rule, tris: None, m: Transform::IDENTITY }, ink);
    }
}

/// For files: whoever gets a part of a drawing must not find the rest behind it. What is cut ends
/// a little outside, where the file itself cuts it off, so that no round end of a line shows.
pub fn draw_page(doc: &Document, page: &Page, sink: &mut dyn Sink) {
    draw(doc, &page.options(), &mut Sheet { sink, page, area: page.area().grow(0.1 * page.scale) });
}

struct Sheet<'a> {
    sink: &'a mut dyn Sink,
    page: &'a Page,
    area: BBox,
}

impl Sink for Sheet<'_> {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        let clip = self.area.grow(self.page.width(pen.width) * self.page.scale / 2.0);
        if clip.contains_box(&BBox::of(pts.iter().copied())) {
            return self.sink.stroke(pts, closed, pen);
        }
        stroke_in(&clip, pts, closed, pen, self.sink);
    }
    fn fill(&mut self, a: &Fill, ink: Ink) {
        fill_in(&self.area, a, ink, self.sink);
    }
    fn picture(&mut self, p: &Placed) {
        if let Some(p) = p.within(&self.area) {
            self.sink.picture(&p);
        }
    }
}

/// The part of an area inside a box, side by side. Pieces that come apart stay joined along the
/// side, where they have no width.
fn cut(l: &[Vec2], c: &BBox) -> Option<Vec<Vec2>> {
    let mut l = l.to_vec();
    let sides: [(Vec2, f64); 4] =
        [(vec2(1., 0.), c.min.x), (vec2(-1., 0.), -c.max.x), (vec2(0., 1.), c.min.y), (vec2(0., -1.), -c.max.y)];
    for (n, d) in sides {
        let mut out = Vec::with_capacity(l.len() + 4);
        for (i, b) in l.iter().enumerate() {
            let a = l[(i + l.len() - 1) % l.len()];
            let (da, db) = (a.dot(n) - d, b.dot(n) - d);
            if (da < 0.0) != (db < 0.0) {
                out.push(a.lerp(*b, da / (da - db)));
            }
            if db >= 0.0 {
                out.push(*b);
            }
        }
        l = out;
    }
    (l.len() > 2).then_some(l)
}

/// Outline of a thick line with round ends.
fn bar(a: Vec2, b: Vec2, r: f64) -> Vec<Vec2> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let t = (b - a).angle();
    let end = |c: Vec2, from: f64| (0..=12).map(move |i| c + Vec2::polar(from + PI * i as f64 / 12.0, r));
    end(b, t - FRAC_PI_2).chain(end(a, t + FRAC_PI_2)).collect()
}

/// Line weight in millimetres: its own, that of the layer, or that of the colour.
fn weight(doc: &Document, p: &Props, layer: &Layer) -> f64 {
    let color = if p.color == Color::ByLayer { layer.color } else { p.color };
    match (p.weight.or(layer.weight), color) {
        (Some(w), _) => w as f64 / 100.0,
        (None, Color::Aci(i)) if doc.settings().pens.contains_key(&i) => doc.settings().pens[&i],
        _ => DEFAULT_WEIGHT as f64 / 100.0,
    }
}

/// Final colour of an entity.
pub fn ink_of(doc: &Document, p: &Props) -> Ink {
    let c = match p.color {
        Color::ByLayer => doc.tables().layer(p.layer).color,
        c => c,
    };
    match c {
        Color::True(c) => Ink::Rgb(c),
        Color::Aci(i) if i != 7 && i != 0 => Ink::Rgb(aci_rgb(i)),
        _ => Ink::Foreground,
    }
}

fn simple(doc: &Document, e: &Entity, o: &Options, sink: &mut dyn Sink) {
    let t = doc.tables();
    let layer = t.layer(e.props.layer);
    let ink = ink_of(doc, &e.props);
    let name = match &e.props.linetype {
        LinetypeRef::Named(n) => n,
        LinetypeRef::ByBlock => return stroke_all(doc, e, o, sink, ink, layer, &[]),
        LinetypeRef::ByLayer => &layer.linetype,
    };
    if o.plot && (!layer.plot || name.eq_ignore_ascii_case(AUXILIARY)) {
        return;
    }
    let pattern = t.linetype(name).map(|l| l.pattern.as_slice()).unwrap_or(&[]);
    stroke_all(doc, e, o, sink, ink, layer, pattern)
}

fn stroke_all(doc: &Document, e: &Entity, o: &Options, sink: &mut dyn Sink, ink: Ink, layer: &Layer, pattern: &[f64]) {
    let s = doc.settings();
    let mut pen = Pen { ink, width: Width::Paper(weight(doc, &e.props, layer)) };
    let k = s.scale * s.ltscale * e.props.ltscale;
    match &e.kind {
        Kind::Text(x) => {
            if o.detail > 0.0 && x.em() < o.detail * 3.0 {
                // Too small to read: a line keeps its place.
                for l in x.split_lines(x.cell) {
                    let up = Vec2::polar(l.rotation + std::f64::consts::FRAC_PI_2, l.em() * 0.35);
                    let a = l.pos + up;
                    sink.stroke(&[a, a + Vec2::polar(l.rotation, l.line_width(&l.content))], false, pen);
                }
                return;
            }
            font::layout(x, |g, m| {
                if !g.contours.is_empty() {
                    sink.fill(&Fill { loops: &g.contours, rule: FillRule::NonZero, tris: Some(&g.tris), m }, ink);
                }
            });
        }
        Kind::Hatch(h) => match hatch::pattern_lines(h, o.tol) {
            Some(lines) if matches!(h.fill, HatchFill::Pattern { .. }) => {
                pen.width = Width::Paper(pen_mm(pen).min(0.13));
                for (a, b) in lines {
                    sink.stroke(&[a, b], false, pen);
                }
            }
            _ => {
                let ink = if h.fill == HatchFill::Mask { Ink::Paper } else { ink };
                let loops: Vec<Vec<Vec2>> = h.loops.iter().map(|l| loop_points(l, o.tol)).collect();
                sink.fill(&Fill { loops: &loops, rule: FillRule::EvenOdd, tris: None, m: Transform::IDENTITY }, ink);
            }
        },
        Kind::Point { p } => {
            // Drawn as a small cross, 1 mm on paper.
            let d = 0.5 * s.scale;
            sink.stroke(&[*p - vec2(d, 0.0), *p + vec2(d, 0.0)], false, pen);
            sink.stroke(&[*p - vec2(0.0, d), *p + vec2(0.0, d)], false, pen);
        }
        Kind::Polyline(p) => {
            if p.width > 0.0 {
                pen.width = Width::World(p.width);
            }
            let mut pts = loop_points_open(p, o.tol);
            pts.dedup_by(|a, b| a.near(*b, 1e-12));
            dashed(&pts, p.closed, pattern, k, o, |q, c| sink.stroke(q, c, pen));
        }
        Kind::Ray { .. } => {
            let Some(Curve::Line { a, b }) = e.kind.curves().pop() else { return };
            if let Some((a, b)) = o.area.and_then(|r| r.clip(a, b)) {
                dashed(&[a, b], false, pattern, k, o, |q, c| sink.stroke(q, c, pen));
            }
        }
        k_ => {
            for c in k_.curves() {
                let mut pts = c.flatten(o.tol);
                let closed = c.is_closed();
                if closed {
                    pts.pop();
                }
                dashed(&pts, closed, pattern, k, o, |q, c| sink.stroke(q, c, pen));
            }
        }
    }
}

fn pen_mm(p: Pen) -> f64 {
    match p.width {
        Width::Paper(w) => w,
        Width::World(_) => 0.13,
    }
}

fn loop_points_open(p: &Polyline, tol: f64) -> Vec<Vec2> {
    if p.closed {
        return loop_points(&p.verts, tol);
    }
    let mut out: Vec<Vec2> = p.verts.first().map(|v| v.p).into_iter().collect();
    for c in p.segments() {
        out.extend(c.flatten(tol).into_iter().skip(1));
    }
    out
}

/// Cuts a polyline into dashes. Positive lengths are drawn, negative ones skipped.
fn dashed(pts: &[Vec2], closed: bool, pattern: &[f64], scale: f64, o: &Options, mut out: impl FnMut(&[Vec2], bool)) {
    if pts.len() < 2 {
        return;
    }
    let period: f64 = pattern.iter().map(|d| d.abs()).sum::<f64>() * scale;
    let mut path = pts.to_vec();
    if closed {
        path.push(pts[0]);
    }
    let total: f64 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
    let fine = period < o.detail * 4.0 || total / period.max(1e-300) * pattern.len() as f64 > MAX_DASHES;
    if pattern.len() < 2 || period <= 0.0 || fine || total < period * 0.5 {
        return out(pts, closed);
    }
    // Centre the pattern so that both ends show a dash.
    let first = pattern[0].abs() * scale;
    let mut i = 0;
    let mut left = if closed {
        first
    } else {
        let rest = (total - first).rem_euclid(period);
        let start = (first + rest) / 2.0;
        if start <= first { start } else { first }
    };
    let mut on = pattern[0] >= 0.0;
    let mut cur = vec![path[0]];
    for w in path.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut d = a.dist(b);
        while d > left {
            a = a.lerp(b, left / d);
            d = a.dist(b);
            if on {
                cur.push(a);
                out(&cur, false);
            }
            i = (i + 1) % pattern.len();
            on = pattern[i] >= 0.0;
            // A dot is a very short dash.
            left = (pattern[i].abs() * scale).max(period * 0.01);
            cur = vec![a];
        }
        left -= d;
        if on {
            cur.push(b);
        }
    }
    if on && cur.len() > 1 {
        out(&cur, false);
    }
}

/// Triangles covering an area. Works in a local frame to keep precision.
pub fn triangulate(loops: &[Vec<Vec2>], rule: FillRule) -> Vec<Vec2> {
    let b = BBox::of(loops.iter().flatten().copied());
    let size = b.size().x.max(b.size().y);
    if b.is_empty() || size.is_nan() || size <= 0.0 {
        return vec![];
    }
    let k = 1000.0 / size;
    let mut path = Path::builder();
    for l in loops.iter().filter(|l| l.len() > 2) {
        let f = |p: Vec2| point(((p.x - b.min.x) * k) as f32, ((p.y - b.min.y) * k) as f32);
        path.begin(f(l[0]));
        l[1..].iter().for_each(|p| {
            path.line_to(f(*p));
        });
        path.close();
    }
    let mut buf: VertexBuffers<Vec2, u32> = VertexBuffers::new();
    let opt = FillOptions::default().with_fill_rule(rule).with_tolerance(0.05);
    let back = |v: FillVertex| b.min + vec2(v.position().x as f64, v.position().y as f64) * (1.0 / k);
    let ok = FillTessellator::new().tessellate_path(&path.build(), &opt, &mut BuffersBuilder::new(&mut buf, back));
    if ok.is_err() {
        return vec![];
    }
    buf.indices.iter().map(|i| buf.vertices[*i as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rec(Vec<Vec<Vec2>>, f64);
    impl Sink for Rec {
        fn stroke(&mut self, pts: &[Vec2], _: bool, _: Pen) {
            self.0.push(pts.to_vec());
        }
        fn fill(&mut self, a: &Fill, _: Ink) {
            let own;
            let t = match a.tris {
                Some(t) => t,
                None => {
                    own = triangulate(a.loops, a.rule);
                    &own
                }
            };
            self.1 += t.chunks(3).map(|t| geom::signed_area(t).abs()).sum::<f64>() * a.m.det().abs();
        }
    }
    const O: Options = Options { tol: 0.01, detail: 0.0, plot: true, area: None };

    #[test]
    fn dashes_show_at_both_ends() {
        let mut d = Document::new();
        d.insert(Entity {
            props: Props { linetype: LinetypeRef::Named("CENTER".into()), ..Props::default() },
            kind: Kind::Line { a: vec2(0., 0.), b: vec2(100., 0.) },
        });
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!(r.0.len() > 10);
        assert!(r.0[0][0].near(vec2(0., 0.), 1e-9));
        assert!(r.0.last().unwrap().last().unwrap().near(vec2(100., 0.), 1e-6));
    }

    #[test]
    fn construction_lines_do_not_print() {
        let mut d = Document::new();
        d.insert(Entity {
            props: Props { linetype: LinetypeRef::Named(AUXILIARY.into()), ..Props::default() },
            kind: Kind::Line { a: vec2(0., 0.), b: vec2(100., 0.) },
        });
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!(r.0.is_empty());
        draw(&d, &Options { plot: false, ..O }, &mut r);
        assert!(!r.0.is_empty());
    }

    #[test]
    fn weights_come_from_the_object_the_layer_or_the_colour() {
        let mut d = Document::new();
        d.tables_mut().settings.pens.insert(1, 0.7);
        let layer = d.tables().current_layer;
        let red = Props { color: Color::Aci(1), layer, ..Props::default() };
        let w = |d: &Document, p: &Props| weight(d, p, d.tables().layer(layer));
        assert_eq!((w(&d, &red), w(&d, &Props { color: Color::Aci(2), ..red.clone() })), (0.7, 0.25));
        d.tables_mut().layers.get_mut(&layer).unwrap().weight = Some(50);
        assert_eq!((w(&d, &red), w(&d, &Props { weight: Some(13), ..red.clone() })), (0.5, 0.13));
    }

    #[test]
    fn viewports_scale_and_cut_off() {
        let mut d = Document::new();
        // Beyond the frame, wholly outside, dashed, and an area half inside.
        d.add(Kind::Line { a: vec2(-9000., 0.), b: vec2(9000., 0.) });
        d.add(Kind::Line { a: vec2(-9000., 9000.), b: vec2(9000., 9000.) });
        let center = d.insert(Entity {
            props: Props { linetype: LinetypeRef::Named("CENTER".into()), ..Props::default() },
            kind: Kind::Line { a: vec2(-1000., 500.), b: vec2(1000., 500.) },
        });
        let sq: Vec<PVertex> = [vec2(0., 0.), vec2(9000., 0.), vec2(9000., 1000.), vec2(0., 1000.)].map(PVertex::from).to_vec();
        d.add(Kind::Hatch(Hatch { loops: vec![sq], fill: HatchFill::Solid }));
        let sheet = d.add_layout("A1", (841.0, 594.0));
        d.switch(sheet);
        // 100 x 60 mm at 1:50 shows 5000 x 3000 around the origin.
        let frame = BBox::new(vec2(100., 100.), vec2(200., 160.));
        let v = Viewport { scale: 50.0, target: Vec2::ZERO, ..Viewport::fit(frame, &BBox::EMPTY) };
        d.add(Kind::Viewport(v.clone().into()));
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!(r.0[0][0].near(vec2(100., 130.), 1e-9) && r.0[0][1].near(vec2(200., 130.), 1e-9), "{:?}", r.0[0]);
        // 50 mm wide and 20 mm high.
        assert!((r.1 - 1000.0).abs() < 1e-6, "{}", r.1);
        // Dashes as long as the same line drawn on the sheet has them.
        let dash = r.0[1][0].dist(r.0[1][1]);
        d.switch(MODEL);
        let e = d.get(center).unwrap().as_ref().clone();
        d.switch(sheet);
        let mut own = Rec(vec![], 0.0);
        draw_entity(&d, &Entity { kind: e.kind.transform(&v.map()), ..e }, &O, &mut own);
        assert!((own.0[0][0].dist(own.0[0][1]) - dash).abs() < 1e-9);
        assert_eq!(own.0.len() + 5, r.0.len(), "the line, its dashes and the sides of the frame");
        // Thick lines end at the frame too.
        d.switch(MODEL);
        let all: Vec<Id> = d.ids().collect();
        all.into_iter().for_each(|i| d.remove(i));
        d.add(Kind::Polyline(Polyline { width: 200.0, ..Polyline::new([vec2(-9000., 0.), vec2(9000., 0.)], false) }));
        d.switch(sheet);
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!((r.1 - 400.0).abs() < 1e-3, "{}", r.1);
    }

    #[test]
    fn holes_stay_empty() {
        let sq = |a: f64, b: f64| vec![vec2(a, a).into(), vec2(b, a).into(), vec2(b, b).into(), vec2(a, b).into()];
        let mut d = Document::new();
        // Far from the origin, as survey drawings are.
        let far = Transform::translate(vec2(1e7, -3e7));
        d.add(Kind::Hatch(Hatch { loops: vec![sq(0., 10.), sq(2., 4.)], fill: HatchFill::Solid }).transform(&far));
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!((r.1 - 96.0).abs() < 0.01, "{}", r.1);
    }

    #[test]
    fn text_fills_its_box() {
        if font::font().japanese().is_none() {
            return;
        }
        let mut d = Document::new();
        d.add(Kind::Text(Text::new(vec2(0., 0.), 10.0, "寸法ABC")));
        let mut r = Rec(vec![], 0.0);
        draw(&d, &O, &mut r);
        assert!(r.1 > 50.0);
    }
}
