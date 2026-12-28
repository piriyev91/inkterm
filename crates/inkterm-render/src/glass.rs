//! The broken window (`docs/specs/break-glass.md`): the finished window is drawn into a texture, and
//! this module draws its pieces, the room behind them and the splinters to the screen instead.
//! What moves and how is the application's (`inkterm-app/src/glass.rs`); it hands over the [`Mesh`]
//! once and a [`Frame`] whenever something moved.
//!
//! The room's units: the origin is the middle of the window, x right, y up, z towards the viewer;
//! the window is the plane z = 0 and has the area of the design window (928 x 626).

use crate::model::color::{Rgb, luminance, mul};
use crate::model::look::EffectiveLook;
use std::sync::Arc;

/// Thickness of the glass.
pub const THICK: f32 = 3.4;
/// The wall behind the window.
pub const WALL: f32 = -430.0;
/// `f32`s of a [`Pose`] and of a [`Dust`].
pub const POSE_WORDS: usize = 12;
pub const DUST_WORDS: usize = 7;
/// Distance of the eye from the window.
const EYE: f32 = 1150.0;
/// The lamp over the top of the window, and where it points.
const LAMP_X: f32 = -260.0;
const LAMP_UP: f32 = 157.0;
const LAMP_Z: f32 = 620.0;
const AIM: [f32; 3] = [30.0, -150.0, -190.0];
/// Side of the shadow map (px); `SUN_PX` in the shader.
const SUN_PX: u32 = 2048;
const SAMPLES: u32 = 4;
/// Copies of the page, each half the size of the one before.
const MIPS: u32 = 5;
const VERTEX_WORDS: usize = 9;
const ROOM_WORDS: usize = 32 + 9 * 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Luminance of the room's walls behind a sheet of light and of dark paper.
const WALL_LIGHT: f32 = 0.050;
const WALL_DARK: f32 = 0.014;

/// Half the width of the room for a window of width `w`.
#[must_use]
pub fn side(w: f32) -> f32 {
    w / 2.0 + 60.0
}

/// Where a part is: middle x, y, z, how loose it is (0 = in the frame, 1 = a body in the room), its
/// turn (quaternion x, y, z, w), its middle on the page x, y, whether it is one with its neighbours,
/// a number of its own.
pub type Pose = [f32; POSE_WORDS];
/// A splinter: x, y, z, size, turns around x, y, z.
pub type Dust = [f32; DUST_WORDS];

/// The shapes of all parts: position, normal, `[distance to the rim, flaw, part]` per vertex.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    words: Vec<f32>,
    /// First vertex and edges of every part. A part is its back, its edges and its page side, three
    /// vertices, six and three for each edge: from behind to the front.
    parts: Vec<[u32; 2]>,
}

impl Mesh {
    /// Vertices.
    #[must_use]
    pub fn vertices(&self) -> usize {
        self.words.len() / VERTEX_WORDS
    }

    /// Adds the next part with the outline `rim` around its middle; `true` marks an edge (from its
    /// point to the next one) inside a piece that is still whole.
    pub fn piece(&mut self, rim: &[([f32; 2], bool)]) {
        let id = self.parts.len() as f32;
        self.parts.push([self.vertices() as u32, rim.len() as u32]);
        let groups: [&[(usize, f32)]; 3] = [
            &[(2, -THICK), (0, -THICK), (1, -THICK)],
            &[
                (0, 0.0),
                (1, 0.0),
                (1, -THICK),
                (0, 0.0),
                (1, -THICK),
                (0, -THICK),
            ],
            &[(2, 0.0), (0, 0.0), (1, 0.0)],
        ];
        for (group, up) in groups.into_iter().zip([-1.0, 0.0, 1.0]) {
            for (i, &(a, flaw)) in rim.iter().enumerate() {
                let b = rim[(i + 1) % rim.len()].0;
                let e = [b[0] - a[0], b[1] - a[1]];
                let l = e[0].hypot(e[1]).max(1e-6);
                // From the middle to the edge: the distance to the rim there.
                let h = (a[0] * e[1] - a[1] * e[0]).abs() / l;
                let mut n = [e[1] / l, -e[0] / l];
                if n[0] * (a[0] + b[0]) + n[1] * (a[1] + b[1]) < 0.0 {
                    n = [-n[0], -n[1]];
                }
                let edge = up == 0.0;
                let n = if edge {
                    [n[0], n[1], 0.0]
                } else {
                    [0.0, 0.0, up]
                };
                let f = f32::from(u8::from(flaw));
                for &(corner, z) in group {
                    let p = [a, b, [0.0; 2]][corner];
                    let d = match corner {
                        _ if edge => -z,
                        2 => h,
                        _ => 0.0,
                    };
                    self.words
                        .extend_from_slice(&[p[0], p[1], z, n[0], n[1], n[2], d, f, id]);
                }
            }
        }
    }

    /// The vertices to draw, far parts first and in each part what is behind first, so that glass
    /// shows through glass.
    fn order(&self, poses: &[Pose], eye: [f32; 3]) -> Vec<std::ops::Range<u32>> {
        let mut far: Vec<(f32, usize, bool)> = poses
            .iter()
            .take(self.parts.len())
            .enumerate()
            .map(|(i, p)| {
                let to = [eye[0] - p[0], eye[1] - p[1], eye[2] - p[2]];
                let [x, y, z, w] = [p[4], p[5], p[6], p[7]];
                // The page side's normal: z turned by the part.
                let n = [
                    2.0 * (x * z + w * y),
                    2.0 * (y * z - w * x),
                    1.0 - 2.0 * (x * x + y * y),
                ];
                let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                (dot(to, to), i, dot(to, n) > 0.0)
            })
            .collect();
        far.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = Vec::with_capacity(far.len());
        for (_, i, page) in far {
            let [at, n] = self.parts[i];
            if page {
                out.push(at..at + 12 * n);
            } else {
                out.push(at + 9 * n..at + 12 * n);
                out.push(at + 3 * n..at + 9 * n);
                out.push(at..at + 3 * n);
            }
        }
        out
    }
}

/// The broken window of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The shapes; a new break is a new `Arc`.
    pub mesh: Arc<Mesh>,
    /// One per part.
    pub poses: Vec<Pose>,
    /// The splinters.
    pub dust: Vec<Dust>,
    /// The window's size.
    pub size: [f32; 2],
    /// The hit on the page (from its top left).
    pub hit: [f32; 2],
    /// How far from the hit the cracks show.
    pub front: f32,
    /// The eye off its place.
    pub shake: [f32; 2],
    /// Points per unit.
    pub unit: f32,
}

/// The room's colours, from the look: walls on the left and right, lamp on the left and right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomColours {
    /// Walls (linear RGB).
    pub walls: [Rgb; 2],
    /// The lamp's light, its largest part 1.
    pub lights: [Rgb; 2],
}

fn largest(c: Rgb) -> f32 {
    c[0].max(c[1]).max(c[2]).max(1e-4)
}

/// The dark wall that goes with paper seen as `lit`: its hue, stronger where it is weak, at a low
/// brightness.
fn wall(lit: Rgb) -> Rgb {
    let top = largest(lit);
    let pure = 1.0 - lit[0].min(lit[1]).min(lit[2]) / top;
    let power = 2.4 - 1.4 * (pure / 0.6).min(1.0);
    let hue = lit.map(|x| (x.max(0.0) / top).powf(power));
    let bright = (luminance(lit) / 0.35).min(1.0);
    let goal = WALL_DARK + (WALL_LIGHT - WALL_DARK) * bright;
    // A deep blue needs a lot of itself to reach the brightness; it stays a dark wall.
    let k = (goal / luminance(hue).max(1e-4)).min(0.16);
    hue.map(|x| x * k)
}

/// The room for a look (FR-BG-6).
#[must_use]
pub fn room_colours(eff: &EffectiveLook) -> RoomColours {
    let left = eff.light_colour;
    let right = eff.light_right.unwrap_or(left);
    let both = [left, right];
    RoomColours {
        walls: both.map(|l| wall(mul(eff.theme.paper, l))),
        lights: both.map(|l| {
            let top = largest(l);
            // The lamp's own light is close to white; in the glass it shows its colour.
            l.map(|x| (x / top).powf(1.6))
        }),
    }
}

type Mat = [f32; 16];

/// `a * b`, column by column.
fn matmul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|i| {
        let (c, r) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum()
    })
}

/// Perspective with the depth 0..1 between `near` and `far`.
fn perspective(sx: f32, sy: f32, near: f32, far: f32) -> Mat {
    let z = far / (near - far);
    let mut m = [0.0; 16];
    (m[0], m[5], m[10], m[11], m[14]) = (sx, sy, z, -1.0, near * z);
    m
}

fn look_at(eye: [f32; 3], at: [f32; 3]) -> Mat {
    let unit = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|x| x / l)
    };
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let z = unit([eye[0] - at[0], eye[1] - at[1], eye[2] - at[2]]);
    let x = unit(cross([0.0, 1.0, 0.0], z));
    let y = cross(z, x);
    let off = |v: [f32; 3]| -(v[0] * eye[0] + v[1] * eye[1] + v[2] * eye[2]);
    [
        x[0],
        y[0],
        z[0],
        0.0,
        x[1],
        y[1],
        z[1],
        0.0,
        x[2],
        y[2],
        z[2],
        0.0,
        off(x),
        off(y),
        off(z),
        1.0,
    ]
}

/// The uniform block (`Room` in the shader).
fn room_words(f: &Frame, c: &RoomColours, encode: bool) -> [f32; ROOM_WORDS] {
    let [w, h] = f.size;
    let eye = [f.shake[0], f.shake[1], EYE];
    let mut stand = [0.0; 16];
    (stand[0], stand[5], stand[10], stand[15]) = (1.0, 1.0, 1.0, 1.0);
    (stand[12], stand[13], stand[14]) = (-eye[0], -eye[1], -eye[2]);
    let cam = matmul(
        &perspective(2.0 * EYE / w, 2.0 * EYE / h, 60.0, 2200.0),
        &stand,
    );
    let lamp = [LAMP_X, h / 2.0 + LAMP_UP, LAMP_Z];
    let sun = matmul(&perspective(1.25, 1.25, 150.0, 1900.0), &look_at(lamp, AIM));
    let mut out = [0.0; ROOM_WORDS];
    out[..16].copy_from_slice(&cam);
    out[16..32].copy_from_slice(&sun);
    let four = |v: Rgb, a: f32| [v[0], v[1], v[2], a];
    let rows = [
        four(eye, f.front),
        [w, h, side(w), -h / 2.0],
        [f.hit[0], f.hit[1], f.unit, f32::from(u8::from(encode))],
        four(lamp, THICK),
        four(AIM, WALL),
        four(c.walls[0], 0.0),
        four(c.walls[1], 0.0),
        four(c.lights[0], 0.0),
        four(c.lights[1], 0.0),
    ];
    for (o, r) in out[32..].as_chunks_mut::<4>().0.iter_mut().zip(rows) {
        *o = r;
    }
    out
}

fn bytes(words: &[f32]) -> Vec<u8> {
    words.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// The pipelines and what does not depend on the window's size.
struct Pipes {
    room: wgpu::RenderPipeline,
    piece: wgpu::RenderPipeline,
    dust: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    mip: wgpu::RenderPipeline,
    bgl_room: wgpu::BindGroupLayout,
    bgl_page: wgpu::BindGroupLayout,
    bgl_mip: wgpu::BindGroupLayout,
    page_s: wgpu::Sampler,
    mip_s: wgpu::Sampler,
    sun_s: wgpu::Sampler,
    sun: wgpu::TextureView,
    uniform: wgpu::Buffer,
}

/// The textures of a window size.
struct Page {
    w: u32,
    h: u32,
    /// The first copy, where the window is drawn.
    top: wgpu::TextureView,
    mips: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    bind: wgpu::BindGroup,
    colour: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// Buffers of a break.
struct Buffers {
    mesh: Arc<Mesh>,
    vertices: wgpu::Buffer,
    poses: wgpu::Buffer,
    bind: wgpu::BindGroup,
    dust: wgpu::Buffer,
    dust_cap: usize,
}

/// The broken window on the GPU; everything is made when a window breaks and dropped when it is
/// whole again (FR-BG-11).
#[derive(Default)]
pub(crate) struct Glass {
    frame: Option<Frame>,
    pipes: Option<Pipes>,
    page: Option<Page>,
    buffers: Option<Buffers>,
}

impl std::fmt::Debug for Glass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Glass")
            .field("broken", &self.frame.is_some())
            .finish_non_exhaustive()
    }
}

impl Glass {
    pub(crate) fn set(&mut self, frame: Option<Frame>) {
        if frame.is_none() {
            *self = Self::default();
        }
        self.frame = frame;
    }

    /// Where the window is drawn while it is broken.
    pub(crate) fn target(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        (w, h): (u32, u32),
    ) -> Option<wgpu::TextureView> {
        self.frame.as_ref()?;
        let pipes = self.pipes.get_or_insert_with(|| Pipes::new(device, format));
        if self.page.as_ref().is_none_or(|p| (p.w, p.h) != (w, h)) {
            self.page = Some(Page::new(device, format, pipes, w, h));
        }
        self.page.as_ref().map(|p| p.top.clone())
    }

    /// Draws the room and the pieces with the window of [`Glass::target`] into `view`.
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        eff: &EffectiveLook,
        encode: bool,
    ) {
        let (Some(f), Some(pipes), Some(page)) = (&self.frame, &self.pipes, &self.page) else {
            return;
        };
        let room = room_words(f, &room_colours(eff), encode);
        queue.write_buffer(&pipes.uniform, 0, &bytes(&room));
        let same = |b: &Buffers| Arc::ptr_eq(&b.mesh, &f.mesh) && b.dust_cap >= f.dust.len();
        if !self.buffers.as_ref().is_some_and(same) {
            self.buffers = Some(Buffers::new(device, queue, pipes, f));
        }
        let Some(b) = &self.buffers else { return };
        queue.write_buffer(&b.poses, 0, &bytes(f.poses.as_flattened()));
        if !f.dust.is_empty() {
            queue.write_buffer(&b.dust, 0, &bytes(f.dust.as_flattened()));
        }
        let pass_to = |view, resolve, load, store| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations { load, store },
            })
        };
        let depth_to = |view, store| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store,
            }),
            stencil_ops: None,
        };
        let black = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        for (view, bind) in &page.mips {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass_mip"),
                color_attachments: &[pass_to(view, None, black, wgpu::StoreOp::Store)],
                ..Default::default()
            });
            pass.set_pipeline(&pipes.mip);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        let n = f.mesh.vertices() as u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass_shadow"),
                depth_stencil_attachment: Some(depth_to(&pipes.sun, wgpu::StoreOp::Store)),
                ..Default::default()
            });
            pass.set_pipeline(&pipes.shadow);
            pass.set_bind_group(0, &b.bind, &[]);
            pass.set_vertex_buffer(0, b.vertices.slice(..));
            pass.draw(0..n, 0..1);
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glass"),
            color_attachments: &[pass_to(
                &page.colour,
                Some(view),
                black,
                wgpu::StoreOp::Discard,
            )],
            depth_stencil_attachment: Some(depth_to(&page.depth, wgpu::StoreOp::Discard)),
            ..Default::default()
        });
        pass.set_bind_group(0, &b.bind, &[]);
        pass.set_bind_group(1, &page.bind, &[]);
        // The room first: it shows through the pieces.
        pass.set_pipeline(&pipes.room);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&pipes.piece);
        pass.set_vertex_buffer(0, b.vertices.slice(..));
        for part in f.mesh.order(&f.poses, [f.shake[0], f.shake[1], EYE]) {
            pass.draw(part, 0..1);
        }
        if !f.dust.is_empty() {
            pass.set_pipeline(&pipes.dust);
            pass.set_vertex_buffer(0, b.dust.slice(..));
            pass.draw(0..3, 0..f.dust.len() as u32);
        }
    }
}

impl Buffers {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, pipes: &Pipes, f: &Frame) -> Self {
        let buffer = |label, words: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (words.max(1) * 4) as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let vertices = buffer("glass_mesh", f.mesh.words.len(), wgpu::BufferUsages::VERTEX);
        queue.write_buffer(&vertices, 0, &bytes(&f.mesh.words));
        let poses = buffer(
            "glass_poses",
            f.poses.len() * POSE_WORDS,
            wgpu::BufferUsages::STORAGE,
        );
        let dust_cap = f.dust.len().next_power_of_two().max(256);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_room"),
            layout: &pipes.bgl_room,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: pipes.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: poses.as_entire_binding(),
                },
            ],
        });
        Self {
            mesh: Arc::clone(&f.mesh),
            vertices,
            poses,
            bind,
            dust: buffer(
                "glass_dust",
                dust_cap * DUST_WORDS,
                wgpu::BufferUsages::VERTEX,
            ),
            dust_cap,
        }
    }
}

impl Page {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        pipes: &Pipes,
        w: u32,
        h: u32,
    ) -> Self {
        let texture = |label, format, mips, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: mips,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let levels = MIPS.min(w.min(h).max(1).ilog2() + 1);
        let page = texture(
            "glass_page",
            format,
            levels,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let level = |i| {
            page.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mips = (1..levels)
            .map(|i| {
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glass_mip"),
                    layout: &pipes.bgl_mip,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&level(i - 1)),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&pipes.mip_s),
                        },
                    ],
                });
                (level(i), bind)
            })
            .collect();
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass_page"),
            layout: &pipes.bgl_page,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &page.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipes.page_s),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&pipes.sun),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&pipes.sun_s),
                },
            ],
        });
        // Never stored: on Apple's GPUs they take no memory.
        let within = wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        let view = |t: wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            w,
            h,
            top: level(0),
            mips,
            bind,
            colour: view(texture("glass_colour", format, 1, SAMPLES, within)),
            depth: view(texture("glass_depth", DEPTH, 1, SAMPLES, within)),
        }
    }
}

impl Pipes {
    #[allow(
        clippy::too_many_lines,
        reason = "one table of layouts and five pipelines"
    )]
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = |label, source| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source),
            })
        };
        let glass = module("glass", include_str!("../../../shaders/glass.wgsl").into());
        let mip = module(
            "glass_mip",
            include_str!("../../../shaders/glass_mip.wgsl").into(),
        );
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let picture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let float = picture(wgpu::TextureSampleType::Float { filterable: true });
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let bgl_room = layout(
            "glass_room",
            &[
                entry(0, both, buffer(wgpu::BufferBindingType::Uniform)),
                entry(
                    1,
                    wgpu::ShaderStages::VERTEX,
                    buffer(wgpu::BufferBindingType::Storage { read_only: true }),
                ),
            ],
        );
        let bgl_page = layout(
            "glass_page",
            &[
                entry(0, fragment, float),
                entry(1, fragment, filtering),
                entry(2, fragment, picture(wgpu::TextureSampleType::Depth)),
                entry(
                    3,
                    fragment,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                ),
            ],
        );
        let bgl_mip = layout(
            "glass_mip",
            &[entry(0, fragment, float), entry(1, fragment, filtering)],
        );
        let pipe_layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glass"),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let scene = pipe_layout(&[Some(&bgl_room), Some(&bgl_page)]);
        let depth_only = pipe_layout(&[Some(&bgl_room)]);
        let mips = pipe_layout(&[Some(&bgl_mip)]);
        let vertex = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
        let mesh = wgpu::VertexBufferLayout {
            array_stride: (VERTEX_WORDS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex,
        };
        let splinter = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x3];
        let dust = wgpu::VertexBufferLayout {
            array_stride: (DUST_WORDS * 4) as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &splinter,
        };
        let depth = |write| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let pipe = |label,
                    (module, vs, fs): (&wgpu::ShaderModule, &str, Option<&str>),
                    layout,
                    buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
                    blend,
                    depth_stencil,
                    count| {
            let target = [Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil,
                multisample: wgpu::MultisampleState {
                    count,
                    ..Default::default()
                },
                fragment: fs.map(|fs| wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &target,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = |label, clamp, compare| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: clamp,
                compare,
                ..Default::default()
            })
        };
        let sun = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glass_sun"),
            size: wgpu::Extent3d {
                width: SUN_PX,
                height: SUN_PX,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let over = Some(wgpu::BlendState::ALPHA_BLENDING);
        Self {
            room: pipe(
                "glass_room",
                (&glass, "vs_room", Some("fs_room")),
                &scene,
                &[],
                None,
                Some(depth(true)),
                SAMPLES,
            ),
            piece: pipe(
                "glass_piece",
                (&glass, "vs_piece", Some("fs_piece")),
                &scene,
                &[Some(mesh.clone())],
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                Some(depth(true)),
                SAMPLES,
            ),
            dust: pipe(
                "glass_dust",
                (&glass, "vs_dust", Some("fs_dust")),
                &scene,
                &[Some(dust)],
                over,
                Some(depth(false)),
                SAMPLES,
            ),
            shadow: pipe(
                "glass_shadow",
                (&glass, "vs_shadow", None),
                &depth_only,
                &[Some(mesh)],
                None,
                Some(depth(true)),
                1,
            ),
            mip: pipe(
                "glass_mip",
                (&mip, "vs_mip", Some("fs_mip")),
                &mips,
                &[],
                None,
                None,
                1,
            ),
            page_s: sampler("glass_page", 8, None),
            mip_s: sampler("glass_mip", 1, None),
            sun_s: sampler("glass_sun", 1, Some(wgpu::CompareFunction::LessEqual)),
            sun: sun.create_view(&wgpu::TextureViewDescriptor::default()),
            uniform: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass_room"),
                size: (ROOM_WORDS * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            bgl_room,
            bgl_page,
            bgl_mip,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::look::Look;
    use crate::model::ready::READY;

    /// Every theme gets a dark room of its own hue, darker than its lit page (FR-BG-6).
    #[test]
    fn the_room_is_dark_in_every_theme() {
        for ready in std::iter::once(None).chain(READY.iter().map(Some)) {
            let eff = Look {
                ready,
                ..Look::default()
            }
            .effective();
            let c = room_colours(&eff);
            let name = ready.map_or("paper", |t| t.name);
            for (w, l) in c.walls.iter().zip(&c.lights) {
                let y = luminance(*w);
                assert!((0.002..=WALL_LIGHT + 1e-3).contains(&y), "{name}: {y}");
                assert!((largest(*l) - 1.0).abs() < 1e-3, "{name}");
            }
            let apart = c.walls[0]
                .iter()
                .zip(&c.walls[1])
                .any(|(a, b)| (a - b).abs() > 1e-6);
            assert_eq!(apart, eff.light_right.is_some(), "{name}");
        }
    }

    /// Far parts come first; a part seen from behind starts with its page side (FR-BG-5).
    #[test]
    fn glass_is_drawn_from_behind_to_the_front() {
        let mut mesh = Mesh::default();
        let rim = [[-1.0, -1.0], [1.0, -1.0], [0.0, 1.0]].map(|p| (p, false));
        let pose = |z: f32, q: [f32; 4]| -> Pose {
            [0.0, 0.0, z, 1.0, q[0], q[1], q[2], q[3], 0.0, 0.0, 0.0, 0.0]
        };
        mesh.piece(&rim);
        mesh.piece(&rim);
        let whole = [0.0, 0.0, 0.0, 1.0];
        let eye = [0.0, 0.0, EYE];
        let poses = [pose(10.0, whole), pose(-10.0, whole)];
        assert_eq!(mesh.order(&poses, eye), [36..72, 0..36]);
        // Half a turn around y.
        let poses = [pose(10.0, whole), pose(-10.0, [0.0, 1.0, 0.0, 0.0])];
        assert_eq!(mesh.order(&poses, eye), [63..72, 45..63, 36..45, 0..36]);
    }

    /// The eye sees the plane of the window exactly as the page.
    #[test]
    fn the_window_fills_the_view() {
        let f = Frame {
            mesh: Arc::default(),
            poses: Vec::new(),
            dust: Vec::new(),
            size: [900.0, 600.0],
            hit: [0.0; 2],
            front: 0.0,
            shake: [0.0; 2],
            unit: 1.0,
        };
        let c = RoomColours {
            walls: [[0.0; 3]; 2],
            lights: [[1.0; 3]; 2],
        };
        let m = room_words(&f, &c, true);
        let clip = |p: [f32; 3]| -> [f32; 3] {
            let at = |r: usize| p[0] * m[r] + p[1] * m[4 + r] + p[2] * m[8 + r] + m[12 + r];
            [at(0) / at(3), at(1) / at(3), at(2) / at(3)]
        };
        let a = clip([450.0, 300.0, 0.0]);
        assert!((a[0] - 1.0).abs() < 1e-5 && (a[1] - 1.0).abs() < 1e-5);
        assert!((0.0..1.0).contains(&a[2]));
        assert!(clip([0.0, 0.0, WALL])[2] > a[2]);
    }
}
