//! The drawing area: view, geometry cache, mouse handling and overlays.
use crate::gpu::{Builder, Draw, Mesh, Paint};
use crate::compare::Against;
use crate::places::Place;
use crate::scene::{Scene, bucket, options};
use crate::theme::{Hex, Theme};
use eframe::egui::{self, Align2, Color32, FontId, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, pos2};
use eframe::egui_wgpu;
use shaku_core::snap::{Snap, SnapKind};
use shaku_core::*;
use shaku_engine::filter::{KINDS, kind_of};
use shaku_engine::i18n::tr;
use shaku_engine::{Aim, Rubber, Session, Want, find, input};
use shaku_render::raster::Raster;
use shaku_render::{Look, Options, draw_entity};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: Vec2,
    /// Points (not pixels) per drawing unit.
    pub zoom: f64,
}

impl View {
    pub fn fit(b: BBox, size: egui::Vec2) -> View {
        let d = b.size();
        let k = (size.x as f64 / d.x.max(1e-9)).min(size.y as f64 / d.y.max(1e-9)) * 0.94;
        View { center: b.center(), zoom: k.clamp(1e-7, 1e6) }
    }
    pub fn to_screen(self, r: Rect, p: Vec2) -> Pos2 {
        let q = (p - self.center) * self.zoom;
        pos2(r.center().x + q.x as f32, r.center().y - q.y as f32)
    }
    pub fn to_world(self, r: Rect, p: Pos2) -> Vec2 {
        let d = p - r.center();
        self.center + vec2(d.x as f64, -d.y as f64) * (1.0 / self.zoom)
    }
    pub fn zoom_at(&mut self, r: Rect, p: Pos2, k: f64) {
        let w = self.to_world(r, p);
        self.zoom = (self.zoom * k).clamp(1e-7, 1e6);
        self.center += w - self.to_world(r, p);
    }
}

/// What the geometry of marked objects was made for.
#[derive(Clone, PartialEq)]
struct Key {
    revision: u64,
    space: Space,
    bucket: i32,
    look: Look,
}

/// The drawing, and the objects shown in another color.
type Marked = (Key, BTreeSet<Id>);
/// The geometry of many objects, made by several threads.
fn mesh(doc: &Document, all: &[(Id, &Entity)], o: &Options, new: impl Fn() -> Builder + Sync) -> Mesh {
    // A few objects are done before other threads would have started.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(all.len() / 500 + 1);
    let part = |all: &[(Id, &Entity)]| {
        let mut b = new();
        all.iter().for_each(|(_, e)| draw_entity(doc, e, o, &mut b));
        b.mesh
    };
    let part = &part;
    let mut chunks = all.chunks(all.len().div_ceil(threads).max(1));
    let first = chunks.next().unwrap_or_default();
    std::thread::scope(|s| {
        let rest: Vec<_> = chunks.map(|c| s.spawn(move || part(c))).collect();
        let mut mesh = part(first);
        rest.into_iter().for_each(|t| mesh.append(t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))));
        mesh
    })
}

/// Of a viewport only the frame: that is what is selected, not the model behind it.
fn framed(e: &Entity) -> Cow<'_, Entity> {
    let Kind::Viewport(v) = &e.kind else { return Cow::Borrowed(e) };
    Cow::Owned(Entity { props: e.props.clone(), kind: Kind::Polyline(Polyline::new(v.frame().corners(), true)) })
}

/// How long changes by an AI are highlighted.
const GLOW: Duration = Duration::from_millis(800);

struct Grip {
    /// (object, grip number) of all grips at the same place.
    parts: Vec<(Id, usize)>,
    from: Vec2,
    moved: bool,
}

pub struct Canvas {
    pub view: View,
    previous: Vec<View>,
    /// Zoom to the whole drawing as soon as the size is known.
    pub fit: bool,
    /// What showing everything last gave; kept up while the window changes size.
    fitted: Option<View>,
    /// What `view` shows, and how the model and the other layouts were left.
    space: Space,
    left: BTreeMap<Space, (View, Vec<View>, Option<View>)>,
    scene: Scene,
    /// The selection, and what lights up on top of it.
    marked: [(Option<Marked>, Arc<Mesh>); 2],
    /// What was, and what is instead, when comparing.
    sides: Option<(Key, Instant, [Arc<Mesh>; 2])>,
    /// First corner of a selection box, and where the button went down.
    corner: Option<(Vec2, Pos2)>,
    grip: Option<Grip>,
    pub cursor: Option<Vec2>,
    /// The same without snaps, which is where objects are picked.
    pub pointer: Option<Vec2>,
    size: egui::Vec2,
    /// What an AI has just drawn or changed, highlighted from the moment somebody sees it.
    glow: BTreeSet<Id>,
    lit: Option<Instant>,
    /// Snap point under the cursor, since when, and whether that has been long enough.
    resting: Option<(Vec2, Instant, bool)>,
    /// What is written on the arrow of the AI.
    pub who: String,
    textures: Vec<Texture>,
}

/// A picture on the graphics card, made smaller by halves as often as the number says.
struct Texture {
    of: Arc<Raster>,
    halves: u32,
    on_card: egui::TextureHandle,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            view: View { center: vec2(210.0, 148.5), zoom: 1.0 },
            previous: vec![],
            fit: true,
            fitted: None,
            space: MODEL,
            left: BTreeMap::new(),
            scene: Scene::default(),
            marked: Default::default(),
            sides: None,
            corner: None,
            grip: None,
            cursor: None,
            pointer: None,
            size: egui::vec2(800.0, 600.0),
            glow: BTreeSet::new(),
            lit: None,
            resting: None,
            who: "AI".into(),
            textures: vec![],
        }
    }
}

/// Settings the canvas needs.
pub struct Setup<'a> {
    pub theme: &'a Theme,
    pub weights: bool,
    pub cross: bool,
    pub wheel_pans: bool,
    pub gpu: bool,
    /// The place looked at, and its color.
    pub mark: Option<(&'a Place, Color32)>,
    pub against: Option<&'a Against>,
}

const APERTURE: f64 = 9.0;
/// Time on a snap point until it is remembered.
const REST: Duration = Duration::from_millis(350);

impl Canvas {
    /// For the next state of the drawing. The view stays, or goes on showing everything.
    /// `glow` is what has changed.
    pub fn follow(&self, glow: BTreeSet<Id>) -> Canvas {
        // Where everything is new, nothing stands out.
        let glow = if glow.len() < 5000 { glow } else { BTreeSet::new() };
        let all = self.fit || self.fitted == Some(self.view);
        Canvas { view: self.view, previous: self.previous.clone(), fit: all, fitted: self.fitted, space: self.space, left: self.left.clone(), size: self.size, glow, ..Canvas::default() }
    }
    pub fn extents(&self, doc: &Document) -> BBox {
        let s = doc.settings();
        let e = doc.extents();
        if doc.space() != MODEL {
            return s.sheet().union(&e);
        }
        if !e.is_empty() && e.size().len() > 0.0 {
            return e;
        }
        let d = vec2(s.paper.0, s.paper.1) * s.scale;
        let min = if s.groups.is_empty() { Vec2::ZERO } else { d * -0.5 };
        BBox { min, max: min + d }
    }
    /// Each layout keeps its own view, however one got there.
    fn turn_to(&mut self, space: Space) {
        if space == self.space {
            return;
        }
        self.cancel();
        self.left.insert(self.space, (self.view, std::mem::take(&mut self.previous), self.fitted));
        match self.left.remove(&space) {
            Some(v) => (self.view, self.previous, self.fitted) = v,
            None => self.fit = true,
        }
        self.space = space;
    }
    pub fn go(&mut self, v: View) {
        if self.previous.last() != Some(&self.view) {
            self.previous.push(self.view);
            if self.previous.len() > 50 {
                self.previous.remove(0);
            }
        }
        self.view = v;
    }
    pub fn zoom_extents(&mut self, doc: &Document) {
        self.go(View::fit(self.extents(doc), self.size));
        self.fitted = Some(self.view);
    }
    /// The part of the drawing on the screen.
    pub fn visible(&self) -> BBox {
        let d = shaku_core::vec2(self.size.x as f64, self.size.y as f64) * (0.5 / self.view.zoom);
        BBox { min: self.view.center - d, max: self.view.center + d }
    }
    /// Bring a place into view with something around it: 15 mm on paper, or half its size. A
    /// zoom that is about right stays, so that going from one place to the next is calm.
    pub fn look_at(&mut self, doc: &Document, b: BBox) {
        self.turn_to(doc.space());
        // Not over again when the canvas appears.
        self.fit = false;
        let (s, k) = (b.size(), doc.settings().scale);
        let fit = View::fit(b.grow((s.x.max(s.y) / 2.0).max(15.0 * k)), self.size).zoom;
        self.go(View { center: b.center(), zoom: self.view.zoom.clamp(fit / 2.0, fit) });
    }
    pub fn zoom_window(&mut self, b: BBox) {
        if b.size().x > 0.0 && b.size().y > 0.0 {
            self.go(View::fit(b, self.size));
        }
    }
    pub fn zoom_by(&mut self, k: f64) {
        let v = View { zoom: (self.view.zoom * k).clamp(1e-7, 1e6), ..self.view };
        self.go(v);
    }
    pub fn zoom_previous(&mut self) {
        if let Some(v) = self.previous.pop() {
            self.view = v;
        }
    }
    /// Forget half-done mouse actions. Returns whether there was one.
    pub fn cancel(&mut self) -> bool {
        self.corner.take().is_some() | self.grip.take().is_some()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, s: &mut Session, set: &Setup) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.turn_to(s.doc.space());
        let resized = self.size != rect.size() && self.fitted == Some(self.view);
        self.size = rect.size();
        if (self.fit || resized) && rect.width() > 50.0 {
            self.view = View::fit(self.extents(&s.doc), rect.size());
            (self.fit, self.fitted) = (false, Some(self.view));
        }
        self.navigate(ui, &resp, rect, s, set);
        s.aperture = Some(APERTURE / self.view.zoom);

        let t = set.theme;
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.canvas.0);
        self.grid(&p, rect, s, t);

        let pointer = resp.hover_pos().filter(|_| resp.contains_pointer());
        let world = pointer.map(|q| self.view.to_world(rect, q));
        let p1 = prof::span("snap");
        let aim = match (world, &self.grip) {
            (Some(w), Some(g)) => {
                let (p, snap) = self.grip_target(s, w, g);
                Aim { p, snap, along: vec![] }
            }
            (Some(w), None) => s.aim(w),
            _ => Aim::default(),
        };
        self.rest(ui.ctx(), s, aim.snap);
        let (point, snap) = (aim.p, aim.snap);
        drop(p1);
        let point = world.map(|_| point);
        (self.cursor, self.pointer) = (point, world);
        if s.command().is_some() {
            s.cursor = point.or(s.cursor);
        }

        self.press(ui, &resp, s, rect, world, point);

        // What would happen now.
        let p1 = prof::span("preview");
        let preview = match (point, &self.grip) {
            (Some(q), Some(g)) => g.preview(&s.doc, q),
            (Some(q), None) if s.command().is_some() => s.preview(q),
            _ => Default::default(),
        };

        drop(p1);
        if !self.glow.is_empty() {
            let left = GLOW.saturating_sub(self.lit.get_or_insert_with(Instant::now).elapsed());
            if left.is_zero() {
                self.glow.clear();
            }
            ui.ctx().request_repaint_after(left);
        }

        let look = t.look();
        let p1 = prof::span("scene");
        let ctx = ui.ctx().clone();
        // What both drawings have steps back behind the differences.
        let ground = if set.against.is_some() { Look { foreground: Rgb(t.dim.r(), t.dim.g(), t.dim.b()), mono: true, ..look } } else { look };
        self.scene.refresh(&s.doc, self.view.zoom, ground, set.weights, move || ctx.request_repaint());
        let mut draws = self.scene.draws(1, &s.doc, &preview.hidden);
        drop(p1);
        self.pictures(&p, rect);
        match set.against {
            Some(a) => draws.extend(self.side_meshes(&s.doc, a, t, look).map(|m| Draw::all(2, m))),
            None => self.sides = None,
        }
        let p1 = prof::span("highlight");
        let selected = match preview.hidden.is_empty() {
            true => Cow::Borrowed(&s.selection),
            false => Cow::Owned(s.selection.difference(&preview.hidden).copied().collect()),
        };
        let mut lit = self.glow.clone();
        lit.extend(self.under(s, world));
        lit.retain(|i| !selected.contains(i) && !preview.hidden.contains(i));
        for (n, ids) in [&*selected, &lit].into_iter().enumerate().filter(|x| !x.1.is_empty()) {
            draws.push(Draw::all(2 + n, self.marked_mesh(n, &s.doc, ids, t, look)));
        }
        let rays = s.doc.rays();
        if !rays.is_empty() {
            // As long as the window is wide, so they are made for every picture.
            let mut b = Builder::new(self.view.center, look);
            let o = Options { area: Some(self.visible()), ..options(bucket(self.view.zoom)) };
            for i in rays.into_iter().filter(|i| !preview.hidden.contains(i)) {
                let Some(e) = s.doc.get(i).filter(|e| s.doc.is_drawn(i, e)) else { continue };
                let marked = selected.contains(&i) || lit.contains(&i);
                (b.weights, b.extra) = if marked { (false, 1.0) } else { (set.weights, 0.0) };
                b.paint = marked.then(|| Rgb(t.selection.r(), t.selection.g(), t.selection.b()));
                draw_entity(&s.doc, e, &o, &mut b);
            }
            draws.insert(0, Draw::all(0, Arc::new(b.mesh)));
        }
        drop(p1);
        if !preview.shown.is_empty() {
            let mut b = Builder::new(self.view.center, look);
            b.weights = set.weights;
            let o = Options { area: Some(self.visible()), ..options(bucket(self.view.zoom)) };
            // A large model could not keep up with the pointer.
            let whole = s.doc.count_in(MODEL) < 5000;
            for e in &preview.shown {
                let e = if whole { Cow::Borrowed(e) } else { framed(e) };
                draw_entity(&s.doc, &e, &o, &mut b);
            }
            draws.push(Draw::all(4, Arc::new(b.mesh)));
        }
        if set.gpu {
            let ppp = ui.ctx().pixels_per_point();
            let paint = Paint {
                draws,
                center: self.view.center,
                zoom: self.view.zoom * ppp as f64,
                size: [rect.width() * ppp, rect.height() * ppp],
                pixels_per_point: ppp,
            };
            p.add(egui_wgpu::Callback::new_paint_callback(rect, paint));
        }

        let _p = prof::span("overlays");
        self.guides(&p, rect, s, t, &aim, pointer.is_some());
        self.ai_cursor(&p, rect, s, t);
        self.overlays(&p, rect, s, t, set, point, snap, pointer);
        resp
    }

    /// Pictures lie behind the drawing.
    fn pictures(&mut self, p: &egui::Painter, rect: Rect) {
        let all = &self.scene.pictures;
        self.textures.retain(|t| all.iter().any(|x| Arc::ptr_eq(&x.raster, &t.of)));
        for x in all {
            let [a, b, d] = x.at.map(|q| self.view.to_screen(rect, q));
            let c = b + (d - a);
            if !Rect::from_points(&[a, b, c, d]).intersects(rect) {
                continue;
            }
            // Leaving out most of the pixels would give noise.
            let wide = (a.distance(b) * p.ctx().pixels_per_point()).max(1.0);
            let halves = (x.raster.width as f32 / wide).log2().floor().clamp(0.0, 8.0) as u32;
            let i = self.textures.iter().position(|t| Arc::ptr_eq(&t.of, &x.raster));
            if i.is_none_or(|i| self.textures[i].halves != halves) {
                i.map(|i| self.textures.swap_remove(i));
                let mut r = x.raster.clone();
                (0..halves).for_each(|_| r = r.half().into());
                let img = egui::ColorImage::from_rgba_unmultiplied([r.width as usize, r.height as usize], &r.rgba);
                let on_card = p.ctx().load_texture("picture", img, egui::TextureOptions::LINEAR);
                self.textures.push(Texture { of: x.raster.clone(), halves, on_card });
            }
            let Some(t) = self.textures.iter().find(|t| Arc::ptr_eq(&t.of, &x.raster)) else { continue };
            let mut m = egui::Mesh::with_texture(t.on_card.id());
            for (at, uv) in [(a, pos2(0.0, 0.0)), (b, pos2(1.0, 0.0)), (c, pos2(1.0, 1.0)), (d, pos2(0.0, 1.0))] {
                m.vertices.push(egui::epaint::Vertex { pos: at, uv, color: Color32::WHITE });
            }
            m.indices.extend([0, 1, 2, 0, 2, 3]);
            let clip = x.clip.map_or(rect, |c| Rect::from_two_pos(self.view.to_screen(rect, c.min), self.view.to_screen(rect, c.max)).intersect(rect));
            p.with_clip_rect(clip).add(Shape::mesh(m));
        }
    }

    /// The arrow of the AI, where it has stopped.
    fn ai_cursor(&self, p: &egui::Painter, rect: Rect, s: &Session, t: &Theme) {
        let Some(c) = s.env.cursor else { return };
        let shape = c.arrow(20.0 / self.view.zoom).map(|q| self.view.to_screen(rect, q));
        // Two halves, as the whole is not convex.
        for half in [[shape[0], shape[1], shape[2]], [shape[0], shape[2], shape[3]]] {
            p.add(Shape::convex_polygon(half.to_vec(), t.accent.0, Stroke::NONE));
        }
        p.add(Shape::closed_line(shape.to_vec(), Stroke::new(1.0, t.accent_ink.0)));
        let tip = shape[0];
        if rect.contains(tip) {
            label(p, rect, tip + egui::vec2(10.0, 8.0), &self.who, t.accent.0, t);
        }
    }

    /// A short stop on a snap point puts guides through it.
    fn rest(&mut self, ctx: &egui::Context, s: &mut Session, snap: Option<Snap>) {
        let wanted = s.env.tracking && s.ask().is_some_and(|a| a.want == Want::Point);
        // Points that move along with the cursor are no use.
        let loose = |k: SnapKind| matches!(k, SnapKind::Nearest | SnapKind::Perpendicular | SnapKind::Tangent);
        let Some(p) = snap.filter(|n| wanted && !loose(n.kind)).map(|n| n.p) else {
            self.resting = None;
            return;
        };
        match &mut self.resting {
            Some((q, since, done)) if q.near(p, 0.0) => {
                if *done {
                    return;
                }
                match REST.checked_sub(since.elapsed()) {
                    Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                    _ => {
                        *done = true;
                        s.rest(p);
                    }
                }
            }
            r => {
                *r = Some((p, Instant::now(), false));
                ctx.request_repaint_after(REST);
            }
        }
    }

    fn guides(&self, p: &egui::Painter, rect: Rect, s: &Session, t: &Theme, aim: &Aim, over: bool) {
        let at = |w: Vec2| self.view.to_screen(rect, w);
        let line = Stroke::new(1.0, t.snap.0);
        for g in &s.guides {
            let c = at(*g);
            p.line_segment([c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)], line);
            p.line_segment([c - egui::vec2(0.0, 5.0), c + egui::vec2(0.0, 5.0)], line);
        }
        for (o, _) in aim.along.iter().filter(|_| over) {
            p.extend(Shape::dashed_line(&[at(*o), at(aim.p)], line, 2.0, 4.0));
        }
    }

    // ---- moving about ---------------------------------------------------------

    fn navigate(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: Rect, s: &Session, set: &Setup) {
        if resp.dragged_by(PointerButton::Middle) {
            let d = resp.drag_delta();
            self.view.center = self.view.center - vec2(d.x as f64, -d.y as f64) * (1.0 / self.view.zoom);
        }
        if resp.double_clicked_by(PointerButton::Middle) {
            self.zoom_extents(&s.doc);
        }
        let Some(at) = resp.hover_pos().filter(|_| resp.contains_pointer()) else { return };
        let events = ui.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Zoom(k) => self.view.zoom_at(rect, at, k as f64),
                egui::Event::MouseWheel { unit, delta, source, modifiers, .. } => {
                    use egui::{MouseWheelSource as S, MouseWheelUnit as U};
                    let finger = matches!(source, S::Trackpad | S::Momentum) || (source == S::Unknown && unit == U::Point);
                    let zoom = modifiers.command || modifiers.ctrl;
                    if (finger || set.wheel_pans) && !zoom {
                        let k = if unit == U::Point { 1.0 } else { 40.0 };
                        self.view.center = self.view.center - vec2(delta.x as f64, -delta.y as f64) * (k / self.view.zoom);
                    } else if source != S::Momentum {
                        let n = if unit == U::Point { delta.y as f64 / 50.0 } else { delta.y as f64 };
                        self.view.zoom_at(rect, at, 1.2f64.powf(n.clamp(-5.0, 5.0)));
                    }
                }
                _ => {}
            }
        }
    }

    // ---- clicks -----------------------------------------------------------------

    fn press(&mut self, ui: &egui::Ui, resp: &egui::Response, s: &mut Session, rect: Rect, world: Option<Vec2>, point: Option<Vec2>) {
        let (pressed, released, shift, pos) =
            ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released(), i.modifiers.shift, i.pointer.interact_pos()));
        let selecting = match s.ask() {
            None => true,
            Some(a) => a.want == Want::Select,
        };
        if s.command().is_some() {
            self.grip = None;
            if resp.secondary_clicked() {
                self.corner = None;
                return s.enter();
            }
        }
        let far = |from: Pos2| pos.is_some_and(|p| p.distance(from) > 6.0);
        if released {
            if let (Some(g), Some(p)) = (&self.grip, point)
                && g.moved
            {
                self.drop_grip(s, p);
                return;
            }
            if let (Some((_, from)), Some(p)) = (self.corner, pos)
                && far(from)
            {
                let w = self.view.to_world(rect, p);
                return self.finish_box(s, w, shift);
            }
        }
        if let (Some(g), Some(w)) = (&mut self.grip, world)
            && ui.input(|i| i.pointer.primary_down())
            && w.dist(g.from) * self.view.zoom > 6.0
        {
            g.moved = true;
        }
        if !pressed || !resp.contains_pointer() {
            return;
        }
        let (Some(w), Some(p), Some(at)) = (world, point, pos) else { return };
        if !selecting {
            self.corner = None;
            return s.click(p);
        }
        if self.grip.is_some() {
            return self.drop_grip(s, p);
        }
        if self.corner.is_some() {
            return self.finish_box(s, w, shift);
        }
        if s.command().is_none()
            && let Some(g) = self.grip_at(s, w)
        {
            self.grip = Some(g);
            return;
        }
        match s.under(w) {
            Some(id) => s.toggle(&[id], !shift),
            None => self.corner = Some((w, at)),
        }
    }

    /// Edit the text under a double click.
    pub fn double_click(&mut self, s: &mut Session) {
        let Some(w) = self.cursor.filter(|_| s.command().is_none()) else { return };
        let hit = s.doc.pick(w, s.radius(), |i, e| s.doc.is_editable(i, e) && matches!(e.kind, Kind::Text(_) | Kind::Dimension(_) | Kind::Insert(_)));
        if let (Some(_), Some(c)) = (hit, find("TEXTEDIT")) {
            self.cancel();
            s.selection.clear();
            s.start(c);
            s.click(w);
        }
    }

    fn finish_box(&mut self, s: &mut Session, to: Vec2, shift: bool) {
        let Some((from, _)) = self.corner.take() else { return };
        // Dragged to the left, everything touched counts.
        let ids = s.doc.pick_box(BBox::new(from, to), to.x < from.x);
        let all = s.command().is_none();
        let ids: Vec<Id> = ids.into_iter().filter(|i| all || s.doc.get(*i).is_some_and(|e| s.doc.is_editable(*i, e))).collect();
        s.toggle(&ids, !shift);
    }

    // ---- grips --------------------------------------------------------------------

    fn grips(&self, s: &Session) -> Vec<(Id, usize, Vec2)> {
        // Too many would hide the drawing.
        if s.command().is_some() || s.selection.len() > 100 {
            return vec![];
        }
        let ids = s.selection.iter().filter_map(|i| Some((*i, s.doc.get(*i)?))).filter(|(i, e)| s.doc.is_editable(*i, e));
        ids.flat_map(|(i, e)| e.kind.grips().into_iter().enumerate().map(move |(n, p)| (i, n, p))).take(2000).collect()
    }
    fn grip_at(&self, s: &Session, w: Vec2) -> Option<Grip> {
        let g = self.grips(s);
        let r = 7.0 / self.view.zoom;
        let near = g.iter().min_by(|a, b| a.2.dist(w).total_cmp(&b.2.dist(w))).filter(|n| n.2.dist(w) <= r)?.2;
        let parts = g.iter().filter(|x| x.2.near(near, 1e-6 * (1.0 + near.len()))).map(|x| (x.0, x.1)).collect();
        Some(Grip { parts, from: near, moved: false })
    }
    fn grip_target(&self, s: &Session, w: Vec2, g: &Grip) -> (Vec2, Option<Snap>) {
        let r = s.radius();
        if s.env.osnap
            && w.dist(g.from) > r
            && let Some(n) = snap::find(&s.doc, w, r, s.env.snaps, Some(g.from), &[])
        {
            return (n.p, Some(n));
        }
        let d = w - g.from;
        if s.env.ortho {
            return (g.from + if d.x.abs() >= d.y.abs() { vec2(d.x, 0.0) } else { vec2(0.0, d.y) }, None);
        }
        if s.env.grid_snap {
            let k = s.env.grid_step * s.doc.settings().scale;
            return (vec2((w.x / k).round() * k, (w.y / k).round() * k), None);
        }
        (w, None)
    }
    fn drop_grip(&mut self, s: &mut Session, p: Vec2) {
        let Some(g) = self.grip.take() else { return };
        let new = g.preview(&s.doc, p);
        let keep = s.selection.clone();
        if new.shown.iter().all(|e| e.kind.is_valid()) && !p.near(g.from, 0.0) {
            s.edit("Grip", |d| new.hidden.iter().zip(new.shown).for_each(|(i, e)| d.replace(*i, e)));
        }
        s.selection = keep;
    }

    // ---- highlighting ---------------------------------------------------------------

    /// What a click would pick.
    fn under(&self, s: &Session, w: Option<Vec2>) -> Option<Id> {
        s.under(w.filter(|_| self.corner.is_none() && self.grip.is_none())?)
    }

    fn marked_mesh(&mut self, n: usize, doc: &Document, ids: &BTreeSet<Id>, t: &Theme, look: Look) -> Arc<Mesh> {
        let key = Key { revision: doc.revision(), space: doc.space(), bucket: bucket(self.view.zoom), look };
        let m = &mut self.marked[n];
        if m.0.as_ref().is_none_or(|(k, i)| *k != key || i != ids) {
            let all: Vec<(Id, Cow<Entity>)> = ids.iter().filter_map(|i| Some((*i, &**doc.get(*i)?))).filter(|(i, e)| doc.is_visible(*i, e)).map(|(i, e)| (i, framed(e))).collect();
            let all: Vec<(Id, &Entity)> = all.iter().map(|(i, e)| (*i, &**e)).collect();
            let center = self.view.center;
            let new = mesh(doc, &all, &options(bucket(self.view.zoom)), || {
                let mut b = Builder::new(center, look);
                (b.weights, b.extra) = (false, 1.0);
                b.paint = Some(Rgb(t.selection.r(), t.selection.g(), t.selection.b()));
                b
            });
            *m = (Some((key, ids.clone())), Arc::new(new));
        }
        m.1.clone()
    }

    /// The older objects under the newer ones, each in one color.
    fn side_meshes(&mut self, doc: &Document, a: &Against, t: &Theme, look: Look) -> [Arc<Mesh>; 2] {
        let key = Key { revision: doc.revision(), space: doc.space(), bucket: bucket(self.view.zoom), look };
        if let Some((k, at, m)) = &self.sides
            && *k == key && *at == a.at
        {
            return m.clone();
        }
        let [old, new] = a.sides(doc.space());
        let center = self.view.center;
        let make = |d: &Document, ids: &BTreeSet<Id>, c: Hex| {
            let all: Vec<(Id, &Entity)> = ids.iter().filter_map(|i| Some((*i, &**d.lookup(*i)?.1))).collect();
            Arc::new(mesh(d, &all, &options(key.bucket), || {
                let mut b = Builder::new(center, look);
                (b.weights, b.extra) = (false, 1.0);
                b.paint = Some(Rgb(c.r(), c.g(), c.b()));
                b
            }))
        };
        let m = [make(&a.with.old, &old, t.error), make(&a.with.new, &new, t.ok)];
        self.sides = Some((key, a.at, m.clone()));
        m
    }

    // ---- painting -----------------------------------------------------------------------

    fn grid(&self, p: &egui::Painter, rect: Rect, s: &Session, t: &Theme) {
        let v = self.view;
        let (a, b) = (v.to_world(rect, rect.left_bottom()), v.to_world(rect, rect.right_top()));
        if s.env.grid {
            let mut step = s.env.grid_step.max(1e-6) * s.doc.settings().scale;
            let mut k = [2.0, 5.0].into_iter().cycle();
            while step * v.zoom < 8.0 {
                step *= k.next().unwrap_or(10.0);
            }
            let lines = |step: f64, skip: Option<i64>, c: Hex| {
                let range = |lo: f64, hi: f64| (lo / step).ceil() as i64..=(hi / step).floor() as i64;
                for i in range(a.x, b.x).filter(|i| skip.is_none_or(|s| i % s != 0)) {
                    let x = v.to_screen(rect, vec2(i as f64 * step, 0.0)).x;
                    p.vline(x, rect.y_range(), Stroke::new(1.0, c.0));
                }
                for i in range(a.y, b.y).filter(|i| skip.is_none_or(|s| i % s != 0)) {
                    let y = v.to_screen(rect, vec2(0.0, i as f64 * step)).y;
                    p.hline(rect.x_range(), y, Stroke::new(1.0, c.0));
                }
            };
            lines(step, Some(10), t.grid_minor);
            lines(step * 10.0, None, t.grid_major);
            let o = v.to_screen(rect, Vec2::ZERO);
            if rect.y_range().contains(o.y) {
                p.hline(rect.x_range(), o.y, Stroke::new(1.0, t.axis_x.0));
            }
            if rect.x_range().contains(o.x) {
                p.vline(o.x, rect.y_range(), Stroke::new(1.0, t.axis_y.0));
            }
        }
        let set = s.doc.settings();
        let d = vec2(set.paper.0, set.paper.1) * set.scale;
        let min = if set.groups.is_empty() { Vec2::ZERO } else { d * -0.5 };
        let sheet = Rect::from_two_pos(v.to_screen(rect, min), v.to_screen(rect, min + d));
        // Far beyond the canvas egui would lose precision.
        if sheet.width() < 1e5 {
            p.rect_stroke(sheet, 0.0, Stroke::new(1.0, t.sheet.0), StrokeKind::Middle);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn overlays(&self, p: &egui::Painter, rect: Rect, s: &Session, t: &Theme, set: &Setup, point: Option<Vec2>, snap: Option<Snap>, pointer: Option<Pos2>) {
        let at = |w: Vec2| self.view.to_screen(rect, w);
        for (_, _, g) in self.grips(s) {
            let r = Rect::from_center_size(at(g), egui::vec2(8.0, 8.0));
            if rect.intersects(r) {
                p.rect(r, 0.0, t.grip.0, Stroke::new(1.0, t.canvas.0), StrokeKind::Inside);
            }
        }
        origin(p, rect, t);
        if let Some((m, c)) = set.mark.filter(|m| m.0.space == s.doc.space()) {
            let r = Rect::from_two_pos(at(m.at.min), at(m.at.max)).expand(8.0);
            let r = Rect::from_center_size(r.center(), r.size().max(egui::vec2(28.0, 28.0)));
            if r.intersects(rect) {
                p.rect_stroke(r, 6.0, Stroke::new(2.0, c), StrokeKind::Middle);
                label(p, rect, r.left_bottom() + egui::vec2(0.0, 6.0), &m.text, c, t);
            }
        }
        let (Some(w), Some(q)) = (point, pointer) else { return };
        let ask = s.ask();
        if let Some((from, _)) = self.corner {
            let (a, b) = (at(from), q);
            let crossing = b.x < a.x;
            selection_box(p, Rect::from_two_pos(a, b), if crossing { t.crossing_box.0 } else { t.window_box.0 }, crossing);
        }
        if let Some(b) = ask.and_then(|a| a.base).or(self.grip.as_ref().map(|g| g.from)) {
            match ask.map_or(Rubber::Line, |a| a.rubber) {
                Rubber::Line => p.extend(Shape::dashed_line(&[at(b), at(w)], Stroke::new(1.0, t.rubber.0), 5.0, 4.0)),
                Rubber::Rect => selection_box(p, Rect::from_two_pos(at(b), at(w)), t.crossing_box.0, true),
                Rubber::None => {}
            }
        }
        if let Some(n) = snap {
            marker(p, at(n.p), n.kind, t.snap.0);
            label(p, rect, at(n.p) + egui::vec2(12.0, -24.0), tr(n.kind.key()), t.snap.0, t);
        }
        // Crosshair with the pick box in its middle.
        let c = if snap.is_some() || matches!(ask.map(|a| a.want), Some(Want::Point | Want::Num | Want::Angle)) { at(w) } else { q };
        let line = Stroke::new(1.0, t.crosshair.0);
        let arm = if set.cross { rect.width() + rect.height() } else { 36.0 };
        let picks = ask.is_none_or(|a| matches!(a.want, Want::Pick | Want::Select));
        let gap = if picks { 5.0 } else { 0.0 };
        for d in [egui::vec2(1.0, 0.0), egui::vec2(-1.0, 0.0), egui::vec2(0.0, 1.0), egui::vec2(0.0, -1.0)] {
            if !(ask.is_some_and(|a| matches!(a.want, Want::Pick | Want::Select))) {
                p.line_segment([c + d * gap, c + d * arm], line);
            }
        }
        if picks {
            p.rect_stroke(Rect::from_center_size(c, egui::vec2(10.0, 10.0)), 0.0, line, StrokeKind::Middle);
        }
        // Several lie there: which one a click takes, and how to get at the others.
        if picks && self.corner.is_none() && self.grip.is_none()
            && let Some((n, of)) = s.stacked(self.view.to_world(rect, q))
        {
            let kind = s.under(self.view.to_world(rect, q)).and_then(|i| s.doc.get(i)).map_or("", |e| tr(KINDS[kind_of(&e.kind)].1));
            label(p, rect, c + egui::vec2(16.0, 14.0), &format!("{n}/{of} {kind}  {}", t!("Shift+Space: next")), t.text.0, t);
        }
        // Length and angle next to the cursor.
        if let Some(b) = ask.and_then(|a| a.base).or(self.grip.as_ref().map(|g| g.from)) {
            let d = w - b;
            let txt = if ask.is_some_and(|a| a.rubber == Rubber::Rect) {
                format!("{} × {}", input::fmt(round(d.x.abs())), input::fmt(round(d.y.abs())))
            } else {
                format!("{}  < {}°", input::fmt(round(d.len())), input::fmt(round(geom::norm_angle(d.angle()).to_degrees())))
            };
            label(p, rect, c + egui::vec2(16.0, 14.0), &txt, t.text.0, t);
        }
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Grip {
    fn preview(&self, doc: &Document, to: Vec2) -> shaku_engine::Preview {
        let mut out = shaku_engine::Preview::default();
        let ids: BTreeSet<Id> = self.parts.iter().map(|p| p.0).collect();
        for id in ids {
            let Some(e) = doc.get(id) else { continue };
            let mut kind = e.kind.clone();
            for (_, n) in self.parts.iter().filter(|p| p.0 == id) {
                kind = kind.move_grip(*n, to);
            }
            out.hidden.insert(id);
            out.shown.push(Entity { props: e.props.clone(), kind });
        }
        out
    }
}

fn origin(p: &egui::Painter, rect: Rect, t: &Theme) {
    let o = rect.left_bottom() + egui::vec2(18.0, -18.0);
    let f = FontId::monospace(11.0);
    for (d, c, n) in [(egui::vec2(34.0, 0.0), t.axis_x.0, "X"), (egui::vec2(0.0, -34.0), t.axis_y.0, "Y")] {
        p.line_segment([o, o + d], Stroke::new(1.5, c));
        p.text(o + d * 1.25, Align2::CENTER_CENTER, n, f.clone(), t.crosshair.0);
    }
}

fn selection_box(p: &egui::Painter, r: Rect, c: Color32, dashed: bool) {
    p.rect_filled(r, 0.0, c.gamma_multiply(0.18));
    let line = Stroke::new(1.0, c);
    if dashed {
        let q = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        p.extend(Shape::dashed_line(&q, line, 5.0, 4.0));
    } else {
        p.rect_stroke(r, 0.0, line, StrokeKind::Middle);
    }
}

/// Small text on a plate, kept inside the canvas.
fn label(p: &egui::Painter, rect: Rect, at: Pos2, s: &str, c: Color32, t: &Theme) {
    let g = p.layout_no_wrap(s.to_string(), FontId::monospace(12.0), c);
    let size = g.size() + egui::vec2(10.0, 4.0);
    let at = pos2(at.x.min(rect.right() - size.x - 4.0).max(rect.left()), at.y.min(rect.bottom() - size.y - 4.0).max(rect.top()));
    let r = Rect::from_min_size(at, size);
    p.rect(r, 3.0, t.tooltip.0, Stroke::new(1.0, t.border.0), StrokeKind::Inside);
    p.galley(at + egui::vec2(5.0, 2.0), g, c);
}

fn marker(p: &egui::Painter, c: Pos2, k: SnapKind, col: Color32) {
    let s = Stroke::new(2.0, col);
    let v = |x: f32, y: f32| c + egui::vec2(x, y) * 6.0;
    let shape = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|q| v(q.0, q.1)).collect(), s));
    };
    match k {
        SnapKind::End => shape(&[(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]),
        SnapKind::Mid => shape(&[(0., -1.1), (1.1, 0.9), (-1.1, 0.9)]),
        SnapKind::Center => {
            p.circle_stroke(c, 6.5, s);
        }
        SnapKind::Quadrant => shape(&[(0., -1.2), (1.2, 0.), (0., 1.2), (-1.2, 0.)]),
        SnapKind::Nearest => shape(&[(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)]),
        SnapKind::Intersection | SnapKind::Node => {
            p.line_segment([v(-1., -1.), v(1., 1.)], s);
            p.line_segment([v(-1., 1.), v(1., -1.)], s);
            if k == SnapKind::Node {
                p.circle_stroke(c, 6.5, s);
            }
        }
        SnapKind::Insertion => {
            shape(&[(-1.2, -1.2), (0.3, -1.2), (0.3, 0.3), (-1.2, 0.3)]);
            shape(&[(-0.3, -0.3), (1.2, -0.3), (1.2, 1.2), (-0.3, 1.2)]);
        }
        SnapKind::Perpendicular => {
            p.line(vec![v(-1.1, -1.2), v(-1.1, 1.1), v(1.2, 1.1)], s);
            p.line(vec![v(-1.1, 0.), v(0., 0.), v(0., 1.1)], s);
        }
        SnapKind::Tangent => {
            p.circle_stroke(c + egui::vec2(0.0, 1.5), 5.0, s);
            p.line_segment([v(-1.2, -0.7), v(1.2, -0.7)], s);
        }
    }
}
