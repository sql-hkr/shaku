//! Drawing lines and triangles on the graphics card. The geometry stays there
//! while the view moves; widths are in pixels and never scale. Areas and lines
//! go to the card in two calls each; the depth buffer puts them in drawing order.
use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::{self, wgpu};
use shaku_core::*;
use shaku_render::{Fill, Look, Pen, Sink, Width, triangulate};
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Seg {
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    color: [u8; 4],
    /// Place in the drawing order.
    rank: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Corner {
    p: [f32; 2],
    color: [u8; 4],
    rank: u32,
}

/// Geometry relative to `origin`, so that far away drawings keep their precision.
#[derive(Debug, Default)]
pub struct Mesh {
    pub id: u64,
    pub origin: Vec2,
    pub segs: Vec<Seg>,
    pub tris: Vec<Corner>,
    /// Number of ranks given out.
    ranks: u32,
}

impl Mesh {
    /// Number of lines and of corners.
    pub fn sizes(&self) -> (u32, u32) {
        (self.segs.len() as u32, self.tris.len() as u32)
    }
    /// What another thread made of the objects that come after these.
    pub fn append(&mut self, mut o: Mesh) {
        o.segs.iter_mut().for_each(|s| s.rank += self.ranks);
        o.tris.iter_mut().for_each(|c| c.rank += self.ranks);
        self.segs.append(&mut o.segs);
        self.tris.append(&mut o.tris);
        self.ranks += o.ranks;
    }
}

/// Turns the output of the renderer into a mesh.
pub struct Builder {
    pub mesh: Mesh,
    pub look: Look,
    /// Show line weights; hairlines otherwise.
    pub weights: bool,
    /// Everything in this colour.
    pub paint: Option<Rgb>,
    /// Added to every line width.
    pub extra: f32,
}

/// Pixels per millimetre of line weight.
const WEIGHT: f64 = 4.0;

impl Builder {
    pub fn new(origin: Vec2, look: Look) -> Builder {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mesh = Mesh { id: NEXT.fetch_add(1, Ordering::Relaxed), origin, ..Mesh::default() };
        Builder { mesh, look, weights: true, paint: None, extra: 0.0 }
    }
    fn at(&self, p: Vec2) -> [f32; 2] {
        let q = p - self.mesh.origin;
        [q.x as f32, q.y as f32]
    }
    fn color(&self, ink: shaku_render::Ink) -> [u8; 4] {
        let Rgb(r, g, b) = self.paint.unwrap_or_else(|| self.look.resolve(ink));
        [r, g, b, 255]
    }
}

impl Sink for Builder {
    fn stroke(&mut self, pts: &[Vec2], closed: bool, pen: Pen) {
        let color = self.color(pen.ink);
        self.mesh.ranks += 1;
        let rank = self.mesh.ranks;
        let width = match pen.width {
            Width::Paper(mm) if self.weights => (mm * WEIGHT).max(1.0) as f32,
            _ => 1.0,
        } + self.extra;
        let mut seg = |a: Vec2, b: Vec2| {
            let (a, b) = (self.at(a), self.at(b));
            self.mesh.segs.push(Seg { a, b, width, color, rank });
        };
        if let [p] = pts {
            return seg(*p, *p);
        }
        for w in pts.windows(2) {
            seg(w[0], w[1]);
        }
        if closed && pts.len() > 2 {
            seg(pts[pts.len() - 1], pts[0]);
        }
        // A real width scales with the drawing: a band under the hairline.
        if let Width::World(w) = pen.width {
            let next = pts.iter().skip(1).chain(pts.first().filter(|_| closed));
            for (a, b) in pts.iter().zip(next) {
                let (u, n) = ((*b - *a).unit() * (w / 2.0), (*b - *a).unit().perp() * (w / 2.0));
                let (a, b) = (*a - u, *b + u);
                for p in [a + n, a - n, b - n, a + n, b - n, b + n] {
                    let p = self.at(p);
                    self.mesh.tris.push(Corner { p, color, rank });
                }
            }
        }
    }
    fn fill(&mut self, f: &Fill, ink: shaku_render::Ink) {
        let color = self.color(ink);
        self.mesh.ranks += 1;
        let rank = self.mesh.ranks;
        let own;
        let t = match f.tris {
            Some(t) => t,
            None => {
                own = triangulate(f.loops, f.rule);
                &own
            }
        };
        for p in t {
            let p = self.at(f.m.apply(*p));
            self.mesh.tris.push(Corner { p, color, rank });
        }
    }
}

/// Position of a mesh on the canvas: pixels = p · scale + offset, y down.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Uniform {
    scale: [f32; 2],
    offset: [f32; 2],
    size: [f32; 2],
    linear: f32,
    unit: f32,
    /// Depth of rank 0, and what each rank comes nearer.
    far: f32,
    step: f32,
}

/// One mesh to draw; `lines` and `tris` leave out hidden objects.
pub struct Draw {
    /// Higher ones lie in front. In the same layer, later ones do.
    pub layer: usize,
    pub mesh: Arc<Mesh>,
    pub lines: Vec<Range<u32>>,
    pub tris: Vec<Range<u32>>,
}

impl Draw {
    pub fn all(layer: usize, mesh: Arc<Mesh>) -> Draw {
        let (l, t) = mesh.sizes();
        #[allow(clippy::single_range_in_vec_init)]
        Draw { layer, mesh, lines: vec![0..l], tris: vec![0..t] }
    }
}

pub struct Paint {
    pub draws: Vec<Draw>,
    /// Drawing point in the middle of the canvas, and pixels per drawing unit.
    pub center: Vec2,
    pub zoom: f64,
    /// Canvas in physical pixels.
    pub size: [f32; 2],
    pub pixels_per_point: f32,
}

pub const LAYERS: usize = 5;
/// Bits of the depth buffer the window has to provide.
pub const DEPTH: u8 = 32;

/// A mesh on the card.
struct Held {
    segs: Option<wgpu::Buffer>,
    tris: Option<wgpu::Buffer>,
}

/// The drawing in a picture of its own with several samples, for a window that has one: text has parts thinner than a
/// pixel, which would be missing.
struct Aside {
    copy: wgpu::RenderPipeline,
    group: wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    /// Its size, the samples, the depth, the picture made of them, and that as the input of `copy`.
    views: Option<([u32; 2], wgpu::TextureView, wgpu::TextureView, wgpu::TextureView, wgpu::BindGroup)>,
}

pub struct Gpu {
    aside: Option<Aside>,
    lines: wgpu::RenderPipeline,
    fills: wgpu::RenderPipeline,
    group: wgpu::BindGroupLayout,
    /// A `Uniform` for each mesh drawn, `stride` bytes apart, and how many there is room for.
    views: Option<(wgpu::BindGroup, wgpu::Buffer, usize)>,
    stride: usize,
    /// By the number of the mesh.
    held: HashMap<u64, Held>,
    linear: bool,
}

const COPY: &str = "
@group(0) @binding(0) var t: texture_2d<f32>;
struct V { @builtin(position) p: vec4f, @location(0) uv: vec2f }
@vertex fn all(@builtin(vertex_index) i: u32) -> V {
    var v: V;
    v.uv = vec2f(f32(i & 1u), f32(i >> 1u)) * 2.0;
    v.p = vec4f(v.uv.x * 2.0 - 1.0, 1.0 - v.uv.y * 2.0, 0.0, 1.0);
    return v;
}
@fragment fn copy(v: V) -> @location(0) vec4f {
    return textureLoad(t, vec2i(v.uv * vec2f(textureDimensions(t))), 0);
}
";

const SHADER: &str = "
struct U { scale: vec2f, offset: vec2f, size: vec2f, linear: f32, unit: f32, far: f32, step: f32 }
@group(0) @binding(0) var<uniform> u: U;
struct V { @builtin(position) p: vec4f, @location(0) c: vec4f }

fn out(px: vec2f, c: vec4f, rank: u32) -> V {
    var v: V;
    v.p = vec4f(px.x / u.size.x * 2.0 - 1.0, 1.0 - px.y / u.size.y * 2.0, u.far - f32(rank) * u.step, 1.0);
    v.c = c;
    return v;
}
@vertex fn line(@builtin(vertex_index) i: u32, @location(0) a: vec2f, @location(1) b: vec2f, @location(2) w: f32, @location(3) c: vec4f, @location(4) rank: u32) -> V {
    let p = a * u.scale + u.offset;
    let q = b * u.scale + u.offset;
    var d = q - p;
    let l = length(d);
    if (l > 1e-4) { d = d / l; } else { d = vec2f(1.0, 0.0); }
    let h = w * u.unit * 0.5;
    let n = vec2f(-d.y, d.x) * h;
    let end = i == 2u || i == 4u || i == 5u;
    let up = i == 1u || i == 3u || i == 5u;
    var s = p - d * h;
    if (end) { s = q + d * h; }
    return out(select(s - n, s + n, up), c, rank);
}
@vertex fn fill(@location(0) p: vec2f, @location(1) c: vec4f, @location(2) rank: u32) -> V {
    return out(p * u.scale + u.offset, c, rank);
}
@fragment fn color(v: V) -> @location(0) vec4f {
    if (u.linear > 0.5) { return vec4f(pow(v.c.rgb, vec3f(2.2)), v.c.a); }
    return v.c;
}
";

impl Aside {
    fn new(d: &wgpu::Device, format: wgpu::TextureFormat) -> Aside {
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("shaku copy"), source: wgpu::ShaderSource::Wgsl(COPY.into()) });
        let group = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shaku copy"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("shaku copy"), bind_group_layouts: &[Some(&group)], immediate_size: 0 });
        let copy = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shaku copy"),
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("all"), buffers: &[], compilation_options: Default::default() },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("copy"),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Aside { copy, group, format, views: None }
    }

    fn fit(&mut self, d: &wgpu::Device, size: [f32; 2]) {
        let size = size.map(|x| (x.round() as u32).clamp(1, d.limits().max_texture_dimension_2d));
        if self.views.as_ref().is_some_and(|v| v.0 == size) {
            return;
        }
        let view = |format, sample_count, more| {
            let t = d.create_texture(&wgpu::TextureDescriptor {
                label: Some("shaku aside"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | more,
                view_formats: &[],
            });
            t.create_view(&Default::default())
        };
        // Only the picture may be read: the samples and the depth are what OpenGL refuses otherwise.
        let none = wgpu::TextureUsages::empty();
        let picture = view(self.format, 1, wgpu::TextureUsages::TEXTURE_BINDING);
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shaku copy"),
            layout: &self.group,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&picture) }],
        });
        let many = crate::SAMPLES as u32;
        self.views = Some((size, view(self.format, many, none), view(wgpu::TextureFormat::Depth32Float, many, none), picture, bind));
    }
}

impl Gpu {
    /// `samples` is what the window has.
    pub fn new(state: &egui_wgpu::RenderState, samples: u32) -> Gpu {
        let d = &state.device;
        let aside = (samples == 1).then(|| Aside::new(d, state.target_format));
        let samples = crate::SAMPLES as u32;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("shaku"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let group = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shaku"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: NonZeroU64::new(size_of::<Uniform>() as u64) },
                count: None,
            }],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("shaku"), bind_group_layouts: &[Some(&group)], immediate_size: 0 });
        let pipeline = |entry: &str, buffer: wgpu::VertexBufferLayout| {
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(entry), buffers: &[Some(buffer)], compilation_options: Default::default() },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("color"),
                    targets: &[Some(wgpu::ColorTargetState { format: state.target_format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let lines = pipeline(
            "line",
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Seg>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Unorm8x4, 4 => Uint32],
            },
        );
        let fills = pipeline(
            "fill",
            wgpu::VertexBufferLayout {
                array_stride: size_of::<Corner>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4, 2 => Uint32],
            },
        );
        let stride = size_of::<Uniform>().next_multiple_of(d.limits().min_uniform_buffer_offset_alignment as usize);
        Gpu { aside, lines, fills, group, views: None, stride, held: HashMap::new(), linear: state.target_format.is_srgb() }
    }

    /// Hand over what each mesh needs to know about the view.
    fn show(&mut self, d: &wgpu::Device, q: &wgpu::Queue, all: &[Uniform]) {
        if self.views.as_ref().is_none_or(|v| v.2 < all.len()) {
            let room = all.len().next_power_of_two().max(16);
            let buffer = d.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shaku views"),
                size: (room * self.stride) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let part = wgpu::BufferBinding { buffer: &buffer, offset: 0, size: NonZeroU64::new(size_of::<Uniform>() as u64) };
            let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shaku"),
                layout: &self.group,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(part) }],
            });
            self.views = Some((bind, buffer, room));
        }
        let mut bytes = vec![0; all.len() * self.stride];
        for (to, u) in bytes.chunks_mut(self.stride).zip(all) {
            to[..size_of::<Uniform>()].copy_from_slice(bytemuck::bytes_of(u));
        }
        if let Some((_, b, _)) = self.views.as_ref().filter(|_| !bytes.is_empty()) {
            q.write_buffer(b, 0, &bytes);
        }
    }
}

fn upload<T: Pod>(d: &wgpu::Device, q: &wgpu::Queue, data: &[T]) -> Option<wgpu::Buffer> {
    // More than the card can hold in one piece is cut off rather than failing.
    let max = (d.limits().max_buffer_size as usize / size_of::<T>()).min(data.len());
    let bytes: &[u8] = bytemuck::cast_slice(&data[..max / 3 * 3 + if size_of::<T>() == size_of::<Seg>() { max % 3 } else { 0 }]);
    if bytes.is_empty() {
        return None;
    }
    let b = d.create_buffer(&wgpu::BufferDescriptor {
        label: Some("shaku mesh"),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    q.write_buffer(&b, 0, bytes);
    Some(b)
}

impl egui_wgpu::CallbackTrait for Paint {
    fn prepare(
        &self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        _: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        r: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let _p = prof::span("upload");
        let Some(g) = r.get_mut::<Gpu>() else { return vec![] };
        let shown: HashSet<u64> = self.draws.iter().map(|x| x.mesh.id).collect();
        g.held.retain(|i, _| shown.contains(i));
        // Each layer has its own part of the depth, and in it each mesh, later ones in front.
        let part = 1.0 / LAYERS as f64;
        let (mut total, mut before) = ([1u64; LAYERS], [0u64; LAYERS]);
        self.draws.iter().for_each(|x| total[x.layer] += x.mesh.ranks as u64);
        let mut views = Vec::with_capacity(self.draws.len());
        for x in &self.draws {
            let m = &x.mesh;
            g.held.entry(m.id).or_insert_with(|| Held { segs: upload(d, q, &m.segs), tris: upload(d, q, &m.tris) });
            let o = m.origin - self.center;
            let step = part / total[x.layer] as f64;
            views.push(Uniform {
                scale: [self.zoom as f32, -self.zoom as f32],
                offset: [(o.x * self.zoom) as f32 + self.size[0] / 2.0, (-o.y * self.zoom) as f32 + self.size[1] / 2.0],
                size: self.size,
                linear: if g.linear { 1.0 } else { 0.0 },
                unit: self.pixels_per_point,
                far: (1.0 - x.layer as f64 * part - before[x.layer] as f64 * step) as f32,
                step: step as f32,
            });
            before[x.layer] += m.ranks as u64;
        }
        g.show(d, q, &views);
        if let Some(a) = &mut g.aside {
            a.fit(d, self.size);
        }
        if let Some((_, samples, depth, picture, _)) = g.aside.as_ref().and_then(|a| a.views.as_ref()) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shaku aside"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: samples,
                    depth_slice: None,
                    resolve_target: Some(picture),
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.draw(g, &mut pass);
        }
        vec![]
    }

    fn paint(&self, _: eframe::egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, r: &egui_wgpu::CallbackResources) {
        let _p = prof::span("draw calls");
        let Some(g) = r.get::<Gpu>() else { return };
        match &g.aside {
            None => self.draw(g, pass),
            Some(Aside { copy, views: Some((.., bind)), .. }) => {
                pass.set_pipeline(copy);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
            Some(_) => {}
        }
    }
}

impl Paint {
    fn draw(&self, g: &Gpu, pass: &mut wgpu::RenderPass) {
        let Some((bind, ..)) = &g.views else { return };
        for (i, x) in self.draws.iter().enumerate() {
            let Some(s) = g.held.get(&x.mesh.id) else { continue };
            pass.set_bind_group(0, bind, &[(i * g.stride) as u32]);
            if let Some(b) = &s.tris {
                pass.set_pipeline(&g.fills);
                pass.set_vertex_buffer(0, b.slice(..));
                let n = (b.size() / size_of::<Corner>() as u64) as u32;
                for t in x.tris.iter().filter(|t| t.end <= n && !t.is_empty()) {
                    pass.draw(t.clone(), 0..1);
                }
            }
            if let Some(b) = &s.segs {
                pass.set_pipeline(&g.lines);
                pass.set_vertex_buffer(0, b.slice(..));
                let n = (b.size() / size_of::<Seg>() as u64) as u32;
                for t in x.lines.iter().filter(|t| t.end <= n && !t.is_empty()) {
                    pass.draw(0..6, t.clone());
                }
            }
        }
    }
}
