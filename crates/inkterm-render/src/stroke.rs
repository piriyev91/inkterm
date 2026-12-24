//! The GPU stroke layer (M9, FR-MARK-5, D201, D230, D238): a reusable primitive that draws figures
//! made of round-capped stroke segments (capsule SDF, 1 px analytic AA, 4x MSAA scratch with a
//! depth/stencil attachment, resolve, a 3-pass separable box-blur glow) into the regions of a
//! per-window figure atlas, which pass B composites between the lit paper and the ink
//! (`shaders/pass_b.wgsl`, `@binding(6) figure_tex`, `Post.fig`).
//!
//! Three kinds of draws share one coverage pass per region (`WP1b`, `WP1c`):
//! - the wanderer's `Max`-blended white capsule run (`Job::segs`, no glow without a blur radius);
//! - source-over strokes: one instanced capsule draw per stroke shape with its own colour
//!   ([`Draw::Stroke`], Lottie figures, D230);
//! - stencil-fan fills, non-zero rule, bits 0..6 winding and bit 7 left to a clip: a stencil draw
//!   of the fan and a cover draw of its bounding box with the fill's colour ([`Draw::Fill`]).
//!
//! Region 0 of the atlas is the wanderer's box (still filled by the M8 CPU upload until WP2; a
//! corner actor would also use it); regions 1..7 are mark slots. Every region owns a fixed
//! sub-range of the persistent instance and fan buffers ([`slot_caps`]). All passes go into the
//! frame's own encoder before pass B.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use std::sync::Arc;

use crate::wanderer::raster;
use crate::window::PaneId;

const STROKE_WGSL: &str = include_str!("../../../shaders/stroke.wgsl");

/// The figure atlas and the stand-in are premultiplied linear white, 8 bit (no sRGB decode).
pub const FIGURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const GLOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const MSAA: u32 = 4;

/// Stroke segments in the persistent per-window instance buffer.
pub const INSTANCE_CAP: usize = 6144;
/// Region 0's range of the instance buffer (the wanderer or one corner actor, D238).
pub const WANDERER_RANGE: Range<usize> = 0..4096;
/// The marks' range of the instance buffer: 7 fixed sub-ranges of [`MARK_SLOT_INSTANCES`].
pub const MARK_RANGE: Range<usize> = 4096..6144;
/// Fan vertices (8 B each) of the fan buffer.
pub const FAN_CAP: usize = 8192;
/// Region 0's range of the fan buffer.
pub const WANDERER_FAN_RANGE: Range<usize> = 0..4096;
/// The marks' range of the fan buffer: 7 fixed sub-ranges of [`MARK_SLOT_FAN`].
pub const MARK_FAN_RANGE: Range<usize> = 4096..8192;
/// Instances of one mark slot's sub-range (D238).
pub const MARK_SLOT_INSTANCES: usize = 292;
/// Fan vertices of one mark slot's sub-range (D238).
pub const MARK_SLOT_FAN: usize = 585;
/// Draws per mark slot (a fill is two, a stroke shape one, the `Max` run one).
pub const MARK_SLOT_DRAWS: usize = 64;
/// Draws of region 0 for a Lottie figure (a corner actor, D230).
pub const REGION0_DRAWS: usize = 384;
/// Bytes of one fan vertex.
pub const FAN_VERTEX_BYTES: usize = 8;
/// Mark slots.
pub const MARK_SLOTS: usize = 7;
/// Slots of the AI status actors (docs/specs/ai-motion.md section 4, D358).
pub const ACTOR_SLOTS: usize = 4;
/// Regions of the figure atlas the stroke layer draws in: 0 the wanderer, 1..=7 the marks.
const DRAWN_REGIONS: usize = 1 + MARK_SLOTS;
/// Regions of the figure atlas: 0 the wanderer, 1..=7 the marks, 8..=11 the actors.
pub const FIGURES: usize = DRAWN_REGIONS + ACTOR_SLOTS;

/// Bytes of one [`Seg`].
pub const SEG_BYTES: usize = 24;
/// Word offsets of `colour`, `bbox` and `fan` in a `Params` block (the field index x 4).
const P_COLOUR: usize = 16;
const P_BBOX: usize = 20;
const P_FAN: usize = 24;
/// Floats of one `Params` block of `shaders/stroke.wgsl` (seven `vec4<f32>`).
const PARAM_WORDS: usize = 28;
const PARAM_BYTES: u64 = (PARAM_WORDS * 4) as u64;
const PARAM_STRIDE: u64 = 256;
/// Parameter slots of the buffer, allocated once at the fixed worst case (D247): per region the
/// coverage, six blur and combine passes (8) plus one slot per draw; region 0 may use
/// [`REGION0_DRAWS`], each of the seven mark slots [`MARK_SLOT_DRAWS`].
pub const PARAM_SLOTS: usize = (REGION0_DRAWS + 8) + MARK_SLOTS * (MARK_SLOT_DRAWS + 8);
/// Size of the parameter buffer in bytes (896 x 256 = 224 KiB).
pub const PARAM_BUFFER_BYTES: u64 = PARAM_SLOTS as u64 * PARAM_STRIDE;
const _: () = assert!(PARAM_SLOTS == 896 && PARAM_BUFFER_BYTES == 224 * 1024);
/// Separable blur passes of the glow (3 box passes, horizontal and vertical).
const BLUR_PASSES: usize = 6;

/// One stroke segment in the pixels of its figure region: round caps, half width `hw`, `alpha`
/// the coverage maximum.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Seg {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub hw: f32,
    pub alpha: f32,
}

impl Seg {
    fn bytes(&self) -> [u8; SEG_BYTES] {
        let mut out = [0u8; SEG_BYTES];
        for (i, v) in [
            self.a[0], self.a[1], self.b[0], self.b[1], self.hw, self.alpha,
        ]
        .iter()
        .enumerate()
        {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
        out
    }
}

/// The fixed caps of one atlas region's sub-ranges of the buffers (D238).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub instances: usize,
    pub fan_vertices: usize,
    pub draws: usize,
}

impl Counts {
    /// Every count is within `caps`.
    #[must_use]
    pub fn fits(&self, caps: Counts) -> bool {
        self.instances <= caps.instances
            && self.fan_vertices <= caps.fan_vertices
            && self.draws <= caps.draws
    }
}

/// The caps of region `k` (0..8): region 0 has 4096 instances, 4096 fan vertices and
/// [`REGION0_DRAWS`] draws, a mark slot 292, 585 and [`MARK_SLOT_DRAWS`].
#[must_use]
pub fn slot_caps(k: usize) -> Counts {
    if k == 0 {
        Counts {
            instances: WANDERER_RANGE.len(),
            fan_vertices: WANDERER_FAN_RANGE.len(),
            draws: REGION0_DRAWS,
        }
    } else {
        Counts {
            instances: MARK_SLOT_INSTANCES,
            fan_vertices: MARK_SLOT_FAN,
            draws: MARK_SLOT_DRAWS,
        }
    }
}

/// Region `k`'s sub-range of the instance buffer: `0..4096` for region 0, else
/// `4096 + (k - 1) x 292` for 292.
#[must_use]
pub fn slot_instance_range(k: usize) -> Range<usize> {
    if k == 0 {
        WANDERER_RANGE
    } else {
        let a = MARK_RANGE.start + (k - 1) * MARK_SLOT_INSTANCES;
        a..a + MARK_SLOT_INSTANCES
    }
}

/// Region `k`'s sub-range of the fan buffer: `0..4096` for region 0, else
/// `4096 + (k - 1) x 585` for 585.
#[must_use]
pub fn slot_fan_range(k: usize) -> Range<usize> {
    if k == 0 {
        WANDERER_FAN_RANGE
    } else {
        let a = MARK_FAN_RANGE.start + (k - 1) * MARK_SLOT_FAN;
        a..a + MARK_SLOT_FAN
    }
}

/// The colour of one draw: linear RGB and an opacity (the brush opacity of the layer and shape
/// folded together by the caller). Drawn source-over; the atlas holds it premultiplied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint {
    /// Straight linear RGB, 0..1.
    pub rgb: [f32; 3],
    /// 0..1.
    pub opacity: f32,
}

impl Paint {
    /// The premultiplied linear RGBA that the shader multiplies by coverage.
    #[must_use]
    pub fn premultiplied(&self) -> [f32; 4] {
        let o = self.opacity.clamp(0.0, 1.0);
        [
            self.rgb[0].clamp(0.0, 1.0) * o,
            self.rgb[1].clamp(0.0, 1.0) * o,
            self.rgb[2].clamp(0.0, 1.0) * o,
            o,
        ]
    }
}

/// One source-over draw of a Lottie figure, in region px, in draw order.
#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    /// A filled path, non-zero rule: the vertices of a fan (build them with [`FanBuilder`]);
    /// two draws (stencil, cover). Fewer than three vertices draw nothing.
    Fill { points: Vec<[f32; 2]>, paint: Paint },
    /// One stroke shape: its capsules, one instanced draw (round caps and joins). `Seg::alpha`
    /// multiplies the paint (use 1.0).
    Stroke { segs: Vec<Seg>, paint: Paint },
}

impl Draw {
    /// What this draw takes from the buffers and the draw cap.
    #[must_use]
    pub fn counts(&self) -> Counts {
        match self {
            Draw::Fill { points, .. } if points.len() >= 3 => Counts {
                instances: 0,
                fan_vertices: points.len(),
                draws: 2,
            },
            Draw::Stroke { segs, .. } if !segs.is_empty() => Counts {
                instances: segs.len(),
                fan_vertices: 0,
                draws: 1,
            },
            _ => Counts {
                instances: 0,
                fan_vertices: 0,
                draws: 0,
            },
        }
    }
}

/// The counts of a region: the `Max` run `segs` (one draw when not empty) plus `draws`.
#[must_use]
pub fn count_all(segs: &[Seg], draws: &[Draw]) -> Counts {
    let mut c = Counts {
        instances: segs.len(),
        fan_vertices: 0,
        draws: usize::from(!segs.is_empty()),
    };
    for d in draws {
        let n = d.counts();
        c.instances += n.instances;
        c.fan_vertices += n.fan_vertices;
        c.draws += n.draws;
    }
    c
}

/// Builds the vertex list of one fill: any number of closed subpaths (a compound path, non-zero
/// over all of them) in one fan around the fill's first point. Each subpath is closed by
/// repeating its first point; before a new subpath the apex is repeated, so the connecting
/// triangles have zero area and the winding of each subpath is its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FanBuilder {
    pts: Vec<[f32; 2]>,
    start: Option<[f32; 2]>,
    open: bool,
}

impl FanBuilder {
    /// An empty fill.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a subpath at `p` (an open subpath is closed first).
    pub fn move_to(&mut self, p: [f32; 2]) {
        self.close();
        if let Some(apex) = self.pts.first().copied()
            && self.pts.last() != Some(&apex)
        {
            self.pts.push(apex);
        }
        self.pts.push(p);
        self.start = Some(p);
        self.open = true;
    }

    /// Adds a vertex to the open subpath; after `close` a new subpath starts at the closed one's
    /// start, and with no subpath at all one starts at `p`.
    pub fn line_to(&mut self, p: [f32; 2]) {
        if !self.open {
            // After a close the subpath continues from its start.
            if let Some(s) = self.start {
                self.move_to(s);
            } else {
                self.move_to(p);
                return;
            }
        }
        self.pts.push(p);
    }

    /// Closes the open subpath back to its first point.
    pub fn close(&mut self) {
        if self.open
            && let Some(s) = self.start
            && self.pts.last() != Some(&s)
        {
            self.pts.push(s);
        }
        self.open = false;
    }

    /// The vertices (the last subpath closed).
    #[must_use]
    pub fn finish(mut self) -> Vec<[f32; 2]> {
        self.close();
        self.pts
    }
}

/// One figure of the pass B composite: mirrors `struct FigBox` of `shaders/pass_b.wgsl` (four
/// `vec4<f32>`, 64 B).
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct FigBox {
    /// Box origin and size in window device px.
    pub dst: [f32; 4],
    /// Atlas region origin and size in px (the same size as `dst`).
    pub src: [f32; 4],
    /// Linear RGB and the alpha factor.
    pub colour: [f32; 4],
    /// Pane slot (-1: none), the soft right edge (whole left of the first window px x, gone at the
    /// second; both 0: none), unused.
    pub params: [f32; 4],
}

/// Size of a [`FigBox`] and of its WGSL twin.
pub const FIGBOX_BYTES: usize = 64;
const _: () = assert!(size_of::<FigBox>() == FIGBOX_BYTES);
const _: () = assert!(size_of::<Seg>() == SEG_BYTES);
const _: () = assert!(std::mem::offset_of!(FigBox, dst) == 0);
const _: () = assert!(std::mem::offset_of!(FigBox, src) == 16);
const _: () = assert!(std::mem::offset_of!(FigBox, colour) == 32);
const _: () = assert!(std::mem::offset_of!(FigBox, params) == 48);

impl FigBox {
    /// An unused entry.
    pub const NONE: Self = Self {
        dst: [0.0; 4],
        src: [0.0; 4],
        colour: [0.0; 4],
        params: [-1.0, 0.0, 0.0, 0.0],
    };

    /// The 16 floats of the uniform block.
    #[must_use]
    pub fn words(&self) -> [f32; 16] {
        let mut w = [0.0; 16];
        for (i, v) in self
            .dst
            .iter()
            .chain(&self.src)
            .chain(&self.colour)
            .chain(&self.params)
            .enumerate()
        {
            w[i] = *v;
        }
        w
    }
}

/// Side of a mark slot in points (D238): `S = ceil(36 pt x scale)` px.
pub const MARK_SLOT_PT: f32 = 36.0;

/// Side of a mark slot in px (D238): `ceil(36 pt x scale)`.
#[must_use]
pub fn slot_side_px(scale: f32) -> u32 {
    (MARK_SLOT_PT * scale).ceil() as u32
}

/// Side of an actor slot in points (D352).
pub const ACTOR_PT: f32 = 48.0;

/// Layout of the figure atlas (FR-MARK-5): region 0 (`w0 x h0`) at (0, 0), the seven mark slots of
/// side `s` in one row below it, the four actor slots of side `a` in the next row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasLayout {
    pub w0: u32,
    pub h0: u32,
    pub s: u32,
    pub a: u32,
}

impl AtlasLayout {
    /// The layout for a device `scale`: region 0 is the wanderer's fixed box.
    #[must_use]
    pub fn for_scale(scale: f32) -> Self {
        Self::with_region0(scale, raster::box_size_px(f64::from(scale)))
    }

    /// The layout for a device `scale` with a region 0 of `[w0, h0]` px (a visitor's own size,
    /// D390).
    #[must_use]
    pub fn with_region0(scale: f32, [w0, h0]: [u32; 2]) -> Self {
        Self {
            w0,
            h0,
            s: slot_side_px(scale),
            a: ((ACTOR_PT * scale).ceil() as u32).min(crate::actor::CLIP_PX),
        }
    }

    /// Atlas size in px.
    #[must_use]
    pub fn size(&self) -> [u32; 2] {
        [
            self.w0
                .max(MARK_SLOTS as u32 * self.s)
                .max(ACTOR_SLOTS as u32 * self.a),
            self.h0 + self.s + self.a,
        ]
    }

    /// Region `k` (below [`FIGURES`]) as `[x, y, w, h]` px.
    #[must_use]
    pub fn region(&self, k: usize) -> [u32; 4] {
        if k == 0 {
            [0, 0, self.w0, self.h0]
        } else if k < DRAWN_REGIONS {
            [(k as u32 - 1) * self.s, self.h0, self.s, self.s]
        } else {
            let x = (k - DRAWN_REGIONS) as u32 * self.a;
            [x, self.h0 + self.s, self.a, self.a]
        }
    }
}

/// The figure atlas texture.
pub struct Atlas {
    pub layout: AtlasLayout,
    pub tex: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl Atlas {
    /// An empty atlas of `layout`.
    #[must_use]
    pub fn new(device: &wgpu::Device, layout: AtlasLayout) -> Self {
        let [w, h] = layout.size();
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("figure_atlas"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FIGURE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self { layout, tex, view }
    }
}

/// The 1 x 1 transparent texture bound while no figure exists.
#[must_use]
pub fn stand_in(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("figure_none"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FIGURE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// One region to render: its atlas rectangle, the `Max` run, the source-over draws (region px),
/// the glow. The region must be one of the atlas layout's regions; its index decides the
/// sub-ranges of the buffers and the caps ([`slot_caps`]).
#[derive(Debug, Clone, Copy)]
pub struct Job<'a> {
    /// `[x, y, w, h]` in the atlas; the work area is `w x h`.
    pub region: [u32; 4],
    /// The wanderer's white capsule run, drawn first with `Max` blending.
    pub segs: &'a [Seg],
    /// Source-over fills and strokes, drawn after the run in this order.
    pub draws: &'a [Draw],
    /// Glow strength (0: none, the blur passes are skipped) and box radius in px. The glow blurs
    /// the red channel, so it is meant for the white `Max` run only.
    pub glow: f32,
    pub radius_px: f32,
}

impl Job<'_> {
    /// The buffer and draw counts of this job.
    #[must_use]
    pub fn counts(&self) -> Counts {
        count_all(self.segs, self.draws)
    }
}

/// GPU timing of the stroke passes of the last frame that drew (opt-in, `TIMESTAMP_QUERY`).
struct Timing {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    period_ns: f32,
}

struct Scratch {
    w: u32,
    h: u32,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    cov: wgpu::TextureView,
    ping: [wgpu::TextureView; 2],
    bg_blur_cov: wgpu::BindGroup,
    bg_blur: [wgpu::BindGroup; 2],
    bg_combine: wgpu::BindGroup,
}

/// Pipelines, persistent buffers and scratch targets of the stroke layer.
pub struct StrokeLayer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    inst: wgpu::Buffer,
    /// Fan vertices of the fills (and, in WP2, the wanderer's clip); allocated with the
    /// instances.
    fan: wgpu::Buffer,
    params: wgpu::Buffer,
    bgl_blur: wgpu::BindGroupLayout,
    bgl_combine: wgpu::BindGroupLayout,
    bg_cov: wgpu::BindGroup,
    pipe_cov: wgpu::RenderPipeline,
    pipe_over: wgpu::RenderPipeline,
    pipe_fan: wgpu::RenderPipeline,
    pipe_cover: wgpu::RenderPipeline,
    pipe_blur: wgpu::RenderPipeline,
    pipe_combine: wgpu::RenderPipeline,
    scratch: Option<Scratch>,
    /// Passes encoded since creation (for tests).
    passes: u64,
    timing: Option<Timing>,
}

static CAP_LOGGED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Whether [`cap_exceeded`] asserts in debug builds (on by default, per thread).
    static CAP_ASSERT: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Test hook: turns the cap debug assertion off (or back on) for the calling thread only, so the
/// release path of the caps can be exercised in a debug build.
#[doc(hidden)]
pub fn set_cap_assert(on: bool) {
    CAP_ASSERT.with(|c| c.set(on));
}

fn cap_exceeded(what: &str) {
    if CAP_ASSERT.with(std::cell::Cell::get) {
        debug_assert!(false, "stroke layer: {what} exceeds its cap");
    }
    if !CAP_LOGGED.swap(true, Ordering::Relaxed) {
        #[allow(
            clippy::print_stderr,
            reason = "the renderer has no logger; once per process"
        )]
        {
            eprintln!("inkterm-render: stroke layer: {what} exceeds its cap, nothing new is drawn");
        }
    }
}

fn param_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: wgpu::BufferSize::new(PARAM_BYTES),
        },
        count: None,
    }
}

fn buf_binding(buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding: 0,
        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer,
            offset: 0,
            size: wgpu::BufferSize::new(PARAM_BYTES),
        }),
    }
}

fn tex_binding(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

impl StrokeLayer {
    /// Creates the pipelines and the persistent buffers (one instance buffer of
    /// [`INSTANCE_CAP`] segments, one fan buffer of [`FAN_CAP`] vertices).
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "flat wgpu setup")]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stroke"),
            source: wgpu::ShaderSource::Wgsl(STROKE_WGSL.into()),
        });
        let inst = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke_instances"),
            size: (INSTANCE_CAP * SEG_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let fan = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke_fans"),
            size: (FAN_CAP * FAN_VERTEX_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = Self::make_params(device);
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let bgl_cov = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke_cov"),
            entries: &[param_entry(0, both)],
        });
        let bgl_blur = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke_blur"),
            entries: &[param_entry(0, both), tex_entry(1)],
        });
        let bgl_combine = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stroke_combine"),
            entries: &[param_entry(0, both), tex_entry(1), tex_entry(2)],
        });
        let layout = |label, bgl: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            })
        };
        let max = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 16,
                shader_location: 2,
            },
        ];
        let pl_cov = layout("stroke_cov", &bgl_cov);
        let inst_buffers = [wgpu::VertexBufferLayout {
            array_stride: SEG_BYTES as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attrs,
        }];
        // The fan: two instance-stepped views of the fan buffer, one vertex apart.
        let fan_attr = |location| {
            [wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: location,
            }]
        };
        let (fan_a0, fan_a1) = (fan_attr(0), fan_attr(1));
        let fan_buffers = [
            wgpu::VertexBufferLayout {
                array_stride: FAN_VERTEX_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &fan_a0,
            },
            wgpu::VertexBufferLayout {
                array_stride: FAN_VERTEX_BYTES as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &fan_a1,
            },
        ];
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let keep = wgpu::StencilFaceState::IGNORE;
        let face = |compare, pass_op| wgpu::StencilFaceState {
            compare,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op,
        };
        // Stencil: bits 0..6 winding, bit 7 reserved for a clip (FR-WGPU-2), so every mask is 0x7F.
        let stencil =
            |front: wgpu::StencilFaceState, back: wgpu::StencilFaceState| wgpu::StencilState {
                front,
                back,
                read_mask: 0x7F,
                write_mask: 0x7F,
            };
        let cov_pipe = |label,
                        vs,
                        buffers: &[wgpu::VertexBufferLayout<'_>],
                        topology,
                        fs,
                        blend: Option<wgpu::BlendState>,
                        write_mask,
                        stencil: wgpu::StencilState| {
            let buffers: Vec<Option<wgpu::VertexBufferLayout<'_>>> =
                buffers.iter().cloned().map(Some).collect();
            #[cfg(feature = "e2e-hooks")]
            crate::perf::note_creation();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl_cov),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil,
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FIGURE_FORMAT,
                        blend,
                        write_mask,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        let plain = stencil(keep, keep);
        let pipe_cov = cov_pipe(
            "stroke_cov",
            "vs_cov",
            &inst_buffers,
            strip,
            "fs_cov",
            Some(wgpu::BlendState {
                color: max,
                alpha: max,
            }),
            wgpu::ColorWrites::ALL,
            plain.clone(),
        );
        let over_state = Some(wgpu::BlendState {
            color: over,
            alpha: over,
        });
        let pipe_over = cov_pipe(
            "stroke_over",
            "vs_cov",
            &inst_buffers,
            strip,
            "fs_over",
            over_state,
            wgpu::ColorWrites::ALL,
            plain,
        );
        // Non-zero fill: front faces increment, back faces decrement, no colour.
        let pipe_fan = cov_pipe(
            "stroke_fan",
            "vs_fan",
            &fan_buffers,
            wgpu::PrimitiveTopology::TriangleList,
            "fs_none",
            None,
            wgpu::ColorWrites::empty(),
            stencil(
                face(
                    wgpu::CompareFunction::Always,
                    wgpu::StencilOperation::IncrementWrap,
                ),
                face(
                    wgpu::CompareFunction::Always,
                    wgpu::StencilOperation::DecrementWrap,
                ),
            ),
        );
        // Cover: where the winding is not zero, write the colour and clear the winding.
        let cover = face(
            wgpu::CompareFunction::NotEqual,
            wgpu::StencilOperation::Zero,
        );
        let pipe_cover = cov_pipe(
            "stroke_cover",
            "vs_box",
            &[],
            strip,
            "fs_fill",
            over_state,
            wgpu::ColorWrites::ALL,
            stencil(cover, cover),
        );
        let full = |label, bgl: &wgpu::BindGroupLayout, fs, format| {
            #[cfg(feature = "e2e-hooks")]
            crate::perf::note_creation();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout(label, bgl)),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_full"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipe_blur = full("stroke_blur", &bgl_blur, "fs_blur", GLOW_FORMAT);
        let pipe_combine = full("stroke_combine", &bgl_combine, "fs_combine", FIGURE_FORMAT);
        let bg_cov = Self::make_cov_group(device, &bgl_cov, &params);
        Self {
            device: device.clone(),
            queue: queue.clone(),
            inst,
            fan,
            params,
            bgl_blur,
            bgl_combine,
            bg_cov,
            pipe_cov,
            pipe_over,
            pipe_fan,
            pipe_cover,
            pipe_blur,
            pipe_combine,
            scratch: None,
            passes: 0,
            timing: None,
        }
    }

    fn make_params(device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stroke_params"),
            size: PARAM_BUFFER_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn make_cov_group(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        params: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke_cov"),
            layout: bgl,
            entries: &[buf_binding(params)],
        })
    }

    /// Size of the parameter buffer in bytes; fixed for the layer's life (tests).
    #[must_use]
    pub fn param_buffer_bytes(&self) -> u64 {
        self.params.size()
    }

    /// Starts timing the stroke passes (first begin to last end of each [`StrokeLayer::encode`]);
    /// `false` without `TIMESTAMP_QUERY`.
    pub fn enable_timing(&mut self) -> bool {
        if !self
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            return false;
        }
        let buf = |label, usage| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        self.timing = Some(Timing {
            set: self.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("stroke_timing"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buf(
                "stroke_timing_resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buf(
                "stroke_timing_read",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            period_ns: self.queue.get_timestamp_period(),
        });
        true
    }

    /// Blocks until the GPU is idle and returns the nanoseconds the stroke passes of the last
    /// submitted frame took; `None` without timing or when the samples are unusable.
    #[must_use]
    pub fn read_gpu_ns(&self) -> Option<f64> {
        let t = self.timing.as_ref()?;
        let words = crate::gpu::read_buffer(&self.device, &t.read).ok()?;
        let (chunks, _) = words.as_chunks::<8>();
        let ticks: Vec<u64> = chunks.iter().map(|c| u64::from_ne_bytes(*c)).collect();
        (ticks.len() >= 2 && ticks[1] > ticks[0])
            .then(|| (ticks[1] - ticks[0]) as f64 * f64::from(t.period_ns))
    }

    /// Render passes encoded so far.
    #[must_use]
    pub fn passes(&self) -> u64 {
        self.passes
    }

    /// Drops the scratch targets (the last figure ended).
    pub fn release_targets(&mut self) {
        self.scratch = None;
    }

    fn ensure_scratch(&mut self, w: u32, h: u32) {
        if self.scratch.as_ref().is_some_and(|s| s.w >= w && s.h >= h) {
            return;
        }
        let (w, h) = self
            .scratch
            .as_ref()
            .map_or((w, h), |s| (s.w.max(w), s.h.max(h)));
        let make = |label, format, samples, usage| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let ra = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let rb = ra | wgpu::TextureUsages::TEXTURE_BINDING;
        // Cleared and discarded by every pass: no memory behind them on Apple GPUs (D390).
        let tile = ra | wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        let msaa = make("stroke_msaa", FIGURE_FORMAT, MSAA, tile);
        let depth = make("stroke_depth", DEPTH_FORMAT, MSAA, tile);
        let cov = make("stroke_cov", FIGURE_FORMAT, 1, rb);
        let ping = [
            make("stroke_ping0", GLOW_FORMAT, 1, rb),
            make("stroke_ping1", GLOW_FORMAT, 1, rb),
        ];
        let blur_group = |view: &wgpu::TextureView| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("stroke_blur"),
                layout: &self.bgl_blur,
                entries: &[buf_binding(&self.params), tex_binding(1, view)],
            })
        };
        let bg_combine = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stroke_combine"),
            layout: &self.bgl_combine,
            entries: &[
                buf_binding(&self.params),
                tex_binding(1, &cov),
                tex_binding(2, &ping[1]),
            ],
        });
        self.scratch = Some(Scratch {
            w,
            h,
            bg_blur_cov: blur_group(&cov),
            bg_blur: [blur_group(&ping[0]), blur_group(&ping[1])],
            bg_combine,
            msaa,
            depth,
            cov,
            ping,
        });
    }

    /// Renders every job into its atlas region, all in `encoder` (no submit, no wait): one
    /// coverage pass, six blur passes (none without glow) and a combine pass per job. Each job
    /// owns the sub-ranges of the instance and fan buffers of its region (D238, [`slot_caps`]);
    /// the used part of them goes out with one `write_buffer` per buffer, the pass and draw
    /// parameters with another. A job without draws still clears its region. A job over a cap of
    /// its region (instances, fan vertices or draws), on a region that is not in the atlas layout
    /// or that another job of the call already owns, is dropped and the rest is drawn (debug
    /// assertion); the result says per job whether it was encoded.
    #[allow(
        clippy::too_many_lines,
        reason = "one flat pass sequence: coverage, blur ping-pong, combine"
    )]
    pub fn encode(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        atlas: &Atlas,
        jobs: &[Job<'_>],
    ) -> Vec<bool> {
        let mut done = vec![false; jobs.len()];
        // Keep the jobs that fit their region's caps, in order, with the region index.
        let mut taken = [false; DRAWN_REGIONS];
        let mut dropped = false;
        let mut kept: Vec<(usize, Job<'_>)> = Vec::new();
        for (i, j) in jobs.iter().enumerate() {
            // A visitor's frame uses the top-left part of region 0 that it needs (D390).
            let [x, y, w, h] = j.region;
            let part_of_0 =
                (x, y) == (0, 0) && w <= atlas.layout.w0 && h <= atlas.layout.h0 && w * h > 0;
            let k = if part_of_0 {
                Some(0)
            } else {
                (1..DRAWN_REGIONS).find(|&k| atlas.layout.region(k) == j.region)
            };
            if j.glow > 0.0 && !j.draws.is_empty() {
                // The glow blurs the red channel only: valid for the white `Max` run alone.
                cap_exceeded("a figure with both glow and source-over draws");
                dropped = true;
                continue;
            }
            match k {
                Some(k) if !taken[k] && j.counts().fits(slot_caps(k)) => {
                    taken[k] = true;
                    done[i] = true;
                    kept.push((k, *j));
                }
                _ => dropped = true,
            }
        }
        if dropped {
            cap_exceeded("a figure's instances, fan vertices or draws");
        }
        if kept.is_empty() {
            return done;
        }
        // Whole regions, so the targets of a visitor are made once and not for every frame's size.
        let (mw, mh) = kept.iter().fold((1, 1), |m, (k, _)| {
            let [_, _, w, h] = atlas.layout.region(*k);
            (m.0.max(w), m.1.max(h))
        });
        self.ensure_scratch(mw, mh);
        let Some(sc) = &self.scratch else {
            done.fill(false);
            return done;
        };

        // The used spans of the two buffers; the gaps between slots are zero-filled and never read.
        let span = |ranges: &mut dyn Iterator<Item = Range<usize>>| {
            ranges.fold(None::<Range<usize>>, |m, r| {
                Some(m.map_or(r.clone(), |m| m.start.min(r.start)..m.end.max(r.end)))
            })
        };
        let mut inst_used = Vec::new();
        let mut fan_used = Vec::new();
        let mut slots: Vec<[f32; PARAM_WORDS]> = Vec::new();
        let mut plan: Vec<Plan> = Vec::new();
        for (k, j) in &kept {
            let (w, h) = (j.region[2] as f32, j.region[3] as f32);
            let r = j.region.map(|v| v as f32);
            let mut inst_at = slot_instance_range(*k).start;
            let mut fan_at = slot_fan_range(*k).start;
            let mut push = |p: [f32; PARAM_WORDS]| {
                slots.push(p);
                slots.len() - 1
            };
            let blank = |region: [f32; 4], dir: [f32; 2], g: f32| {
                let mut p = [0.0f32; PARAM_WORDS];
                p[..4].copy_from_slice(&region);
                p[4] = w;
                p[5] = h;
                p[8] = dir[0];
                p[9] = dir[1];
                p[10] = j.radius_px;
                p[12] = g;
                p
            };
            let cov = push(blank(r, [0.0, 0.0], 0.0));
            let mut cmds = Vec::new();
            if !j.segs.is_empty() {
                let range = inst_at as u32..(inst_at + j.segs.len()) as u32;
                inst_at += j.segs.len();
                cmds.push(Cmd::Max(range));
            }
            let mut inst_bytes: Vec<u8> = j.segs.iter().flat_map(Seg::bytes).collect();
            let mut fan_bytes: Vec<u8> = Vec::new();
            for d in j.draws {
                if d.counts().draws == 0 {
                    continue;
                }
                match d {
                    Draw::Stroke { segs, paint } => {
                        let mut p = blank(r, [0.0, 0.0], 0.0);
                        p[P_COLOUR..P_COLOUR + 4].copy_from_slice(&paint.premultiplied());
                        let slot = push(p);
                        let range = inst_at as u32..(inst_at + segs.len()) as u32;
                        inst_at += segs.len();
                        inst_bytes.extend(segs.iter().flat_map(Seg::bytes));
                        cmds.push(Cmd::Over { slot, range });
                    }
                    Draw::Fill { points, paint } => {
                        let (mut x0, mut y0) = (f32::MAX, f32::MAX);
                        let (mut x1, mut y1) = (f32::MIN, f32::MIN);
                        for q in points {
                            x0 = x0.min(q[0]);
                            y0 = y0.min(q[1]);
                            x1 = x1.max(q[0]);
                            y1 = y1.max(q[1]);
                        }
                        // The cover box: the outline's bounds, a pixel out, inside the work area.
                        let (x0, y0) = ((x0 - 1.0).max(0.0), (y0 - 1.0).max(0.0));
                        let (x1, y1) = ((x1 + 1.0).min(w), (y1 + 1.0).min(h));
                        let mut p = blank(r, [0.0, 0.0], 0.0);
                        p[P_COLOUR..P_COLOUR + 4].copy_from_slice(&paint.premultiplied());
                        p[P_BBOX..P_BBOX + 4].copy_from_slice(&[x0, y0, x1, y1]);
                        p[P_FAN] = points[0][0];
                        p[P_FAN + 1] = points[0][1];
                        let slot = push(p);
                        // Triangle i = (apex, p_i, p_i+1), one instance each.
                        let tris = (fan_at + 1) as u32..(fan_at + points.len() - 1) as u32;
                        fan_at += points.len();
                        fan_bytes.extend(
                            points
                                .iter()
                                .flat_map(|q| q.iter().flat_map(|v| v.to_ne_bytes())),
                        );
                        cmds.push(Cmd::Fill {
                            slot,
                            tris,
                            visible: x1 > x0 && y1 > y0,
                        });
                    }
                }
            }
            let mut blurs = Vec::new();
            if j.glow > 0.0 {
                for n in 0..BLUR_PASSES {
                    let dir = if n % 2 == 0 { [1.0, 0.0] } else { [0.0, 1.0] };
                    blurs.push(push(blank(r, dir, 0.0)));
                }
            }
            let combine = push(blank(r, [0.0, 0.0], j.glow));
            if !inst_bytes.is_empty() {
                let a = slot_instance_range(*k).start;
                inst_used.push((a..a + inst_bytes.len() / SEG_BYTES, inst_bytes));
            }
            if !fan_bytes.is_empty() {
                let a = slot_fan_range(*k).start;
                fan_used.push((a..a + fan_bytes.len() / FAN_VERTEX_BYTES, fan_bytes));
            }
            plan.push(Plan {
                cov,
                cmds,
                blurs,
                combine,
            });
        }
        for (used, buffer, stride) in [
            (&inst_used, &self.inst, SEG_BYTES),
            (&fan_used, &self.fan, FAN_VERTEX_BYTES),
        ] {
            let Some(sp) = span(&mut used.iter().map(|(r, _)| r.clone())) else {
                continue;
            };
            let mut bytes = vec![0u8; sp.len() * stride];
            for (r, b) in used {
                let o = (r.start - sp.start) * stride;
                bytes[o..o + b.len()].copy_from_slice(b);
            }
            self.queue
                .write_buffer(buffer, (sp.start * stride) as u64, &bytes);
        }
        let mut pbytes = vec![0u8; slots.len() * PARAM_STRIDE as usize];
        for (i, p) in slots.iter().enumerate() {
            for (k, v) in p.iter().enumerate() {
                let o = i * PARAM_STRIDE as usize + k * 4;
                pbytes[o..o + 4].copy_from_slice(&v.to_ne_bytes());
            }
        }
        self.queue.write_buffer(&self.params, 0, &pbytes);

        let off = |slot: usize| (slot as u64 * PARAM_STRIDE) as u32;
        let n_passes: usize = plan.iter().map(|p| 2 + p.blurs.len()).sum();
        let mut pass_i = 0usize;
        // Begin of the first pass, end of the last one.
        let stamps = |i: usize| {
            let (first, last) = (i == 0, i + 1 == n_passes);
            self.timing.as_ref().filter(|_| first || last).map(|t| {
                wgpu::RenderPassTimestampWrites {
                    query_set: &t.set,
                    beginning_of_pass_write_index: first.then_some(0),
                    end_of_pass_write_index: last.then_some(1),
                }
            })
        };
        for ((_, j), p) in kept.iter().zip(&plan) {
            let [rx, ry, rw, rh] = j.region;
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("stroke_coverage"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &sc.msaa,
                        depth_slice: None,
                        resolve_target: Some(&sc.cov),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Discard,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &sc.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    timestamp_writes: stamps(pass_i),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(0.0, 0.0, rw as f32, rh as f32, 0.0, 1.0);
                pass.set_scissor_rect(0, 0, rw, rh);
                pass.set_stencil_reference(0);
                for c in &p.cmds {
                    match c {
                        Cmd::Max(range) => {
                            pass.set_pipeline(&self.pipe_cov);
                            pass.set_bind_group(0, &self.bg_cov, &[off(p.cov)]);
                            pass.set_vertex_buffer(0, self.inst.slice(..));
                            pass.draw(0..4, range.clone());
                        }
                        Cmd::Over { slot, range } => {
                            pass.set_pipeline(&self.pipe_over);
                            pass.set_bind_group(0, &self.bg_cov, &[off(*slot)]);
                            pass.set_vertex_buffer(0, self.inst.slice(..));
                            pass.draw(0..4, range.clone());
                        }
                        Cmd::Fill {
                            slot,
                            tris,
                            visible,
                        } => {
                            if !*visible {
                                continue;
                            }
                            pass.set_pipeline(&self.pipe_fan);
                            pass.set_bind_group(0, &self.bg_cov, &[off(*slot)]);
                            pass.set_vertex_buffer(0, self.fan.slice(..));
                            pass.set_vertex_buffer(1, self.fan.slice(FAN_VERTEX_BYTES as u64..));
                            pass.draw(0..3, tris.clone());
                            pass.set_pipeline(&self.pipe_cover);
                            pass.draw(0..4, 0..1);
                        }
                    }
                }
            }
            self.passes += 1;
            pass_i += 1;
            // Ping-pong: cov -> ping0 -> ping1 -> ping0 -> ping1 -> ping0 -> ping1.
            for (k, slot) in p.blurs.iter().enumerate() {
                let (src, dst) = match k {
                    0 => (&sc.bg_blur_cov, &sc.ping[0]),
                    k if k % 2 == 1 => (&sc.bg_blur[0], &sc.ping[1]),
                    _ => (&sc.bg_blur[1], &sc.ping[0]),
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("stroke_blur"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dst,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: stamps(pass_i),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(0.0, 0.0, rw as f32, rh as f32, 0.0, 1.0);
                pass.set_scissor_rect(0, 0, rw, rh);
                pass.set_pipeline(&self.pipe_blur);
                pass.set_bind_group(0, src, &[off(*slot)]);
                pass.draw(0..3, 0..1);
                self.passes += 1;
                pass_i += 1;
            }
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("stroke_combine"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &atlas.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: stamps(pass_i),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_viewport(rx as f32, ry as f32, rw as f32, rh as f32, 0.0, 1.0);
                pass.set_scissor_rect(rx, ry, rw, rh);
                pass.set_pipeline(&self.pipe_combine);
                pass.set_bind_group(0, &sc.bg_combine, &[off(p.combine)]);
                pass.draw(0..3, 0..1);
                self.passes += 1;
                pass_i += 1;
            }
        }
        if let Some(t) = &self.timing {
            encoder.resolve_query_set(&t.set, 0..2, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
        }
        done
    }
}

/// One coverage-pass command of a job.
enum Cmd {
    /// The wanderer's `Max` run, instances `range`.
    Max(Range<u32>),
    /// A source-over stroke shape.
    Over { slot: usize, range: Range<u32> },
    /// A fill: the fan's triangle instances and whether its cover box has any area.
    Fill {
        slot: usize,
        tris: Range<u32>,
        visible: bool,
    },
}

/// The parameter slots and commands of one job.
struct Plan {
    cov: usize,
    cmds: Vec<Cmd>,
    blurs: Vec<usize>,
    combine: usize,
}

// ---- the window's figures ---------------------------------------------------------------

/// The geometry of one figure in region px (the top-left of its slot square): the wanderer-style
/// `Max` run with its glow, then the source-over draws of a Lottie figure.
#[derive(Debug, Clone, PartialEq)]
pub struct FigureGeometry {
    /// Stroke capsules; one `Max`-blended run per figure.
    pub capsules: Vec<Seg>,
    /// Source-over fills and strokes in draw order, each with its own colour (`WP1c`); drawn after
    /// the run.
    pub draws: Vec<Draw>,
    /// Glow strength (0: none, no blur passes) and box-blur radius in px.
    pub glow: f32,
    pub radius_px: f32,
}

impl FigureGeometry {
    /// The instances, fan vertices and draws this geometry takes from its slot's sub-ranges
    /// ([`slot_caps`]).
    #[must_use]
    pub fn counts(&self) -> Counts {
        count_all(&self.capsules, &self.draws)
    }
}

/// One figure to composite this frame ([`Figures::set_figures`]): a slot square of
/// [`AtlasLayout::s`] px placed at `origin`, drawn in `pane`'s sheet.
#[derive(Debug, Clone)]
pub struct FigureDraw {
    /// The pane whose sheet the figure is drawn in (it keeps its slot while it keeps one).
    pub pane: PaneId,
    /// Top-left of the slot square in window px (whole pixels).
    pub origin: [i32; 2],
    /// The rectangle the figure's pixels are clipped to, window px (e.g. a pane's band).
    pub clip: [f32; 4],
    /// Linear RGB of the figure and the alpha factor (fade); only these change the composite.
    pub colour: [f32; 3],
    pub fade: f32,
    pub geometry: Arc<FigureGeometry>,
    /// Bumped by the caller whenever `geometry` changes: the slot is rendered again then, and
    /// never otherwise (nor after a pure `fade` or `colour` change).
    pub version: u64,
}

/// One AI status actor to composite this frame ([`Figures::set_actors`]): a square of
/// [`AtlasLayout::a`] px whose pixels the application chose.
#[derive(Debug, Clone)]
pub struct ActorDraw {
    /// The pane whose sheet it is drawn in; one actor per pane.
    pub pane: PaneId,
    /// Top-left in window px.
    pub origin: [i32; 2],
    pub fade: f32,
    /// Premultiplied linear RGBA8 of the square, row-major.
    pub rgba: Arc<Vec<u8>>,
    /// Bumped by the caller whenever `rgba` changes: the slot is uploaded again then.
    pub version: u64,
}

/// What decides a slot's pixels; the slot is re-rendered only when it changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RegionKey {
    version: u64,
    scale_bits: u32,
}

#[derive(Debug, Clone, Copy)]
struct Slot {
    pane: PaneId,
    key: Option<RegionKey>,
}

/// What a slot's atlas region holds after a pane gave it up: stale pixels to clear.
type Dirty = [bool; MARK_SLOTS];

/// The wanderer's place in region 0 (its pixels arrive by the M8 CPU upload).
#[derive(Debug, Clone, Copy)]
struct Wan {
    pane: PaneId,
    origin: [i32; 2],
    size: [u32; 2],
    /// Opacity of the whole box.
    fade: f32,
    /// The soft right edge ([`VisitorDraw::soft`]; both 0: none).
    soft: [f32; 2],
}

/// One frame of a visitor drawn by the stroke layer (FR-VIS-7, [`Figures::set_visitor`]).
#[derive(Debug, Clone, PartialEq)]
pub struct VisitorDraw {
    /// The pane whose sheet it is drawn in.
    pub pane: PaneId,
    /// The size of region 0 for the whole appearance, px.
    pub region: [u32; 2],
    /// The rectangle this frame uses: its origin in window px and its size, at most `region`.
    pub origin: [i32; 2],
    pub size: [u32; 2],
    /// The shapes in paint order, px of that rectangle.
    pub draws: Vec<Draw>,
    /// Opacity of the whole frame.
    pub fade: f32,
    /// Its soft right edge in window px: whole left of the first x, gone at the second.
    pub soft: [f32; 2],
}

/// The window's figure state: atlas, stroke layer, the wanderer's box, the mark slots.
pub struct Figures {
    device: wgpu::Device,
    queue: wgpu::Queue,
    atlas: Option<Atlas>,
    layer: Option<StrokeLayer>,
    wan: Option<Wan>,
    /// Region 0 of the visitor that is alive (px); `None`: Father Frost's box.
    region0: Option<[u32; 2]>,
    /// A visitor's frame that is not in region 0 yet.
    visitor: Option<Vec<Draw>>,
    draws: Vec<FigureDraw>,
    slots: [Option<Slot>; MARK_SLOTS],
    /// Slots whose region still holds a former figure's pixels; cleared by the next `prepare`.
    stale: Dirty,
    actors: Vec<ActorDraw>,
    actor_slots: [Option<Slot>; ACTOR_SLOTS],
    boxes: [FigBox; FIGURES],
    count: u32,
    timing: bool,
    /// Bumped whenever the atlas view changes (the pass B bind group must be rebuilt).
    generation: u64,
}

impl Figures {
    /// No figure yet: nothing allocated.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            device: device.clone(),
            queue: queue.clone(),
            atlas: None,
            layer: None,
            wan: None,
            region0: None,
            visitor: None,
            draws: Vec::new(),
            slots: [None; MARK_SLOTS],
            stale: [false; MARK_SLOTS],
            actors: Vec::new(),
            actor_slots: [None; ACTOR_SLOTS],
            boxes: [FigBox::NONE; FIGURES],
            count: 0,
            timing: false,
            generation: 0,
        }
    }

    /// The atlas view, if any figure is alive.
    #[must_use]
    pub fn view(&self) -> Option<&wgpu::TextureView> {
        self.atlas.as_ref().map(|a| &a.view)
    }

    /// The atlas texture and layout (tests, readback).
    #[must_use]
    pub fn atlas(&self) -> Option<&Atlas> {
        self.atlas.as_ref()
    }

    /// Changes whenever [`Figures::view`] does.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Times the stroke passes of every frame that draws a mark (needs `TIMESTAMP_QUERY`).
    pub fn time_stroke_passes(&mut self) {
        self.timing = true;
        if let Some(l) = &mut self.layer {
            l.enable_timing();
        }
    }

    /// The stroke layer, once a mark was drawn (tests).
    #[must_use]
    pub fn layer(&self) -> Option<&StrokeLayer> {
        self.layer.as_ref()
    }

    /// The composite entries of the last [`Figures::prepare`] and how many are in use.
    #[must_use]
    pub fn boxes(&self) -> (&[FigBox; FIGURES], u32) {
        (&self.boxes, self.count)
    }

    /// The wanderer's texture region is in use.
    #[must_use]
    pub fn wanderer_live(&self) -> bool {
        self.wan.is_some()
    }

    fn ensure_atlas(&mut self, scale: f32) {
        let layout = self.region0.map_or_else(
            || AtlasLayout::for_scale(scale),
            |r| AtlasLayout::with_region0(scale, r),
        );
        if self.atlas.as_ref().is_some_and(|a| a.layout == layout) {
            return;
        }
        // A new atlas starts empty: the wanderer's bitmap and the marks are drawn again.
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        self.atlas = Some(Atlas::new(&self.device, layout));
        self.generation += 1;
        self.wan = None;
        for s in self.slots.iter_mut().chain(&mut self.actor_slots).flatten() {
            s.key = None;
        }
        self.stale = [false; MARK_SLOTS];
    }

    fn release_if_idle(&mut self) {
        if self.wan.is_none() && self.draws.is_empty() && self.actors.is_empty() {
            if self.atlas.take().is_some() {
                self.generation += 1;
            }
            if let Some(l) = &mut self.layer {
                l.release_targets();
            }
            self.boxes = [FigBox::NONE; FIGURES];
            self.count = 0;
        }
    }

    /// The M8 CPU upload into region 0: `rgba` is premultiplied RGBA8 of `size` px for `pane`,
    /// `origin` its box origin in window px; only `dirty` (`[x0, y0, x1, y1)`) is copied.
    pub fn set_wanderer(
        &mut self,
        scale: f32,
        pane: PaneId,
        origin: [i32; 2],
        size: [u32; 2],
        rgba: &[u8],
        dirty: Option<[u32; 4]>,
    ) {
        if size[0] == 0 || size[1] == 0 || rgba.len() != (size[0] * size[1] * 4) as usize {
            return;
        }
        self.region0 = None;
        self.visitor = None;
        self.ensure_atlas(scale);
        let Some(atlas) = &self.atlas else { return };
        let [_, _, w0, h0] = atlas.layout.region(0);
        if size[0] > w0 || size[1] > h0 {
            return;
        }
        let mut dirty = dirty;
        if self.wan.is_none_or(|w| w.size != size) {
            dirty = Some([0, 0, size[0], size[1]]);
        }
        self.wan = Some(Wan {
            pane,
            origin,
            size,
            fade: 1.0,
            soft: [0.0; 2],
        });
        let Some([x0, y0, x1, y1]) = dirty else {
            return;
        };
        let (x1, y1) = (x1.min(size[0]), y1.min(size[1]));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: u64::from((y0 * size[0] + x0) * 4),
                bytes_per_row: Some(size[0] * 4),
                rows_per_image: Some(y1 - y0),
            },
            wgpu::Extent3d {
                width: x1 - x0,
                height: y1 - y0,
                depth_or_array_layers: 1,
            },
        );
    }

    /// A frame of a visitor (FR-VIS-7): the next [`Figures::prepare`] draws it into region 0,
    /// which has the size `v.region` until the visitor is released. A frame larger than its
    /// region is not drawn.
    pub fn set_visitor(&mut self, scale: f32, v: VisitorDraw) {
        if v.size[0] > v.region[0] || v.size[1] > v.region[1] || v.size.contains(&0) {
            return;
        }
        self.region0 = Some(v.region);
        self.ensure_atlas(scale);
        self.wan = Some(Wan {
            pane: v.pane,
            origin: v.origin,
            size: v.size,
            fade: v.fade.clamp(0.0, 1.0),
            soft: v.soft,
        });
        self.visitor = Some(v.draws);
    }

    /// The appearance ended: region 0 is no longer composited.
    pub fn release_wanderer(&mut self) {
        self.wan = None;
        self.region0 = None;
        self.visitor = None;
        self.release_if_idle();
    }

    /// Sets the figures to draw (the full list of this frame; an empty list ends them all). A
    /// figure keeps its atlas slot while its pane keeps showing one; when a pane lists several
    /// draws the last one counts. Contract: the caller passes at most [`MARK_SLOTS`] (7) figures
    /// besides the wanderer; the extra ones draw nothing (debug assertion). A slot that is freed
    /// or handed to another pane is cleared by the next [`Figures::prepare`].
    pub fn set_figures(&mut self, marks: &[FigureDraw]) {
        // One draw per pane: the last one wins.
        let marks: Vec<&FigureDraw> = marks
            .iter()
            .enumerate()
            .filter(|(i, m)| !marks[i + 1..].iter().any(|n| n.pane == m.pane))
            .map(|(_, m)| m)
            .collect();
        for (k, s) in self.slots.iter_mut().enumerate() {
            if s.is_some_and(|s| !marks.iter().any(|m| m.pane == s.pane)) {
                *s = None;
                self.stale[k] = true;
            }
        }
        for m in &marks {
            if self.slots.iter().flatten().any(|s| s.pane == m.pane) {
                continue;
            }
            match self.slots.iter().position(Option::is_none) {
                Some(k) => {
                    self.slots[k] = Some(Slot {
                        pane: m.pane,
                        key: None,
                    });
                    // Whatever the previous owner left must not show through.
                    self.stale[k] = true;
                }
                None => cap_exceeded("the mark slots"),
            }
        }
        self.draws.clear();
        self.draws.extend(marks.into_iter().cloned());
        self.release_if_idle();
    }

    /// Sets the actors to draw (the full list of this frame; an empty list ends them all): at
    /// most [`ACTOR_SLOTS`], one per pane. An actor keeps its atlas slot while its pane lists one.
    pub fn set_actors(&mut self, actors: &[ActorDraw]) {
        for s in &mut self.actor_slots {
            if s.is_some_and(|s| !actors.iter().any(|a| a.pane == s.pane)) {
                *s = None;
            }
        }
        self.actors.clear();
        for a in actors {
            if !self.actor_slots.iter().flatten().any(|s| s.pane == a.pane) {
                let Some(free) = self.actor_slots.iter_mut().find(|s| s.is_none()) else {
                    cap_exceeded("the actor slots");
                    continue;
                };
                *free = Some(Slot {
                    pane: a.pane,
                    key: None,
                });
            }
            self.actors.push(a.clone());
        }
        self.release_if_idle();
    }

    /// Prepares every figure of a frame: [`Figures::prepare_marks`], then the actors, whose
    /// composite entries follow the marks'.
    pub fn prepare(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scale: f32,
        win: (u32, u32),
        slot_of: &dyn Fn(PaneId) -> Option<usize>,
    ) {
        self.prepare_marks(encoder, scale, win, slot_of);
        if !self.actors.is_empty() {
            self.ensure_atlas(scale);
            self.prepare_actors(scale, win, slot_of);
        }
    }

    /// Uploads the actors whose pixels changed and adds their composite entries.
    fn prepare_actors(
        &mut self,
        scale: f32,
        win: (u32, u32),
        slot_of: &dyn Fn(PaneId) -> Option<usize>,
    ) {
        let Some(atlas) = &self.atlas else { return };
        let side = atlas.layout.a;
        for a in &self.actors {
            let slot = self
                .actor_slots
                .iter_mut()
                .enumerate()
                .find_map(|(k, s)| s.as_mut().filter(|s| s.pane == a.pane).map(|s| (k, s)));
            let (Some((k, slot)), Some(pane)) = (slot, slot_of(a.pane)) else {
                continue;
            };
            // A bitmap made for another scale (the window just changed displays) waits for the
            // application's next frame.
            if a.rgba.len() != (side * side * 4) as usize {
                continue;
            }
            let [x, y, w, h] = atlas.layout.region(DRAWN_REGIONS + k);
            let key = RegionKey {
                version: a.version,
                scale_bits: scale.to_bits(),
            };
            if slot.key != Some(key) {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &atlas.tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &a.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(w * 4),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
                slot.key = Some(key);
            }
            let [ox, oy] = a.origin.map(|v| v as f32);
            let (x0, y0) = (ox.max(0.0), oy.max(0.0));
            let x1 = (ox + side as f32).min(win.0 as f32);
            let y1 = (oy + side as f32).min(win.1 as f32);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            self.boxes[self.count as usize] = FigBox {
                dst: [x0, y0, x1 - x0, y1 - y0],
                src: [x as f32 + x0 - ox, y as f32 + y0 - oy, x1 - x0, y1 - y0],
                colour: [1.0, 1.0, 1.0, a.fade],
                params: [pane as f32, 0.0, 0.0, 0.0],
            };
            self.count += 1;
        }
    }

    /// Renders the figures whose geometry changed into the atlas (inside `encoder`, before pass B)
    /// and computes the pass B composite entries. `slot_of` maps a pane to its slot in this
    /// frame's pane table; `win` is the window size in px.
    #[allow(
        clippy::too_many_lines,
        reason = "one flat walk over the figures: slot, cache key, composite entry"
    )]
    fn prepare_marks(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scale: f32,
        win: (u32, u32),
        slot_of: &dyn Fn(PaneId) -> Option<usize>,
    ) {
        if !self.draws.is_empty() || self.visitor.is_some() {
            self.ensure_atlas(scale);
            if self.layer.is_none() {
                let mut l = StrokeLayer::new(&self.device, &self.queue);
                if self.timing {
                    l.enable_timing();
                }
                self.layer = Some(l);
            }
        }
        self.boxes = [FigBox::NONE; FIGURES];
        self.count = 0;
        let Some(atlas) = &self.atlas else { return };
        let layout = atlas.layout;
        if let Some(w) = self.wan
            && let Some(slot) = slot_of(w.pane)
        {
            self.boxes[0] = FigBox {
                dst: [
                    w.origin[0] as f32,
                    w.origin[1] as f32,
                    w.size[0] as f32,
                    w.size[1] as f32,
                ],
                src: [0.0, 0.0, w.size[0] as f32, w.size[1] as f32],
                colour: [1.0, 1.0, 1.0, w.fade],
                params: [slot as f32, w.soft[0], w.soft[1], 0.0],
            };
            self.count = 1;
        }
        let s = layout.s as f32;
        // (slot, geometry, key to record once encoded); no geometry: clear only.
        let mut pending: Vec<(usize, Option<Arc<FigureGeometry>>, Option<RegionKey>)> = Vec::new();
        let mut shown = [false; MARK_SLOTS];
        for m in &self.draws {
            let Some(k) = self
                .slots
                .iter()
                .position(|sl| sl.is_some_and(|sl| sl.pane == m.pane))
            else {
                continue;
            };
            let Some(pane_slot) = slot_of(m.pane) else {
                continue;
            };
            let key = RegionKey {
                version: m.version,
                scale_bits: scale.to_bits(),
            };
            let region_px = [m.origin[0] as f32, m.origin[1] as f32];
            // The key is recorded only once the job is encoded (below).
            if self.slots[k].and_then(|sl| sl.key) != Some(key) {
                pending.push((k, Some(m.geometry.clone()), Some(key)));
            }
            // Composite rectangle: the slot inside the clip and the window.
            let c = m.clip;
            let x0 = region_px[0].max(c[0].ceil()).max(0.0);
            let y0 = region_px[1].max(c[1].ceil()).max(0.0);
            let x1 = (region_px[0] + s).min(c[2].floor()).min(win.0 as f32);
            let y1 = (region_px[1] + s).min(c[3].floor()).min(win.1 as f32);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let r = layout.region(k + 1);
            self.boxes[k + 1] = FigBox {
                dst: [x0, y0, x1 - x0, y1 - y0],
                src: [
                    r[0] as f32 + (x0 - region_px[0]),
                    r[1] as f32 + (y0 - region_px[1]),
                    x1 - x0,
                    y1 - y0,
                ],
                colour: [m.colour[0], m.colour[1], m.colour[2], m.fade],
                params: [pane_slot as f32, 0.0, 0.0, 0.0],
            };
            shown[k] = true;
            self.count = self.count.max(k as u32 + 2);
        }
        // Slots a pane gave up (or took over) are cleared unless they are redrawn anyway.
        for k in 0..MARK_SLOTS {
            if self.stale[k] && !pending.iter().any(|p| p.0 == k) {
                pending.push((k, None, None));
            }
        }
        let visitor = self.wan.and_then(|w| Some((w, self.visitor.take()?)));
        if pending.is_empty() && visitor.is_none() {
            return;
        }
        let mut jobs: Vec<Job<'_>> = pending
            .iter()
            .map(|(k, g, _)| Job {
                region: layout.region(k + 1),
                segs: g.as_ref().map_or(&[][..], |g| &g.capsules),
                draws: g.as_ref().map_or(&[][..], |g| &g.draws),
                glow: g.as_ref().map_or(0.0, |g| g.glow),
                radius_px: g.as_ref().map_or(0.0, |g| g.radius_px),
            })
            .collect();
        // Last, so the marks keep the indices of `pending`.
        if let Some((w, draws)) = &visitor {
            jobs.push(Job {
                region: [0, 0, w.size[0], w.size[1]],
                segs: &[],
                draws,
                glow: 0.0,
                radius_px: 0.0,
            });
        }
        let done = match (&mut self.layer, &self.atlas) {
            (Some(layer), Some(atlas)) => layer.encode(encoder, atlas, &jobs),
            _ => vec![false; jobs.len()],
        };
        drop(jobs);
        let mut hidden = false;
        if visitor.is_some() && done.last() != Some(&true) {
            // Over a cap: region 0 holds another frame's pixels.
            self.boxes[0] = FigBox::NONE;
            hidden = true;
        }
        for ((k, _, key), ok) in pending.iter().zip(done) {
            if ok {
                self.stale[*k] = false;
                if let (Some(sl), Some(key)) = (&mut self.slots[*k], key) {
                    sl.key = Some(*key);
                }
            } else if shown[*k]
                && (self.stale[*k] || self.slots[*k].is_none_or(|sl| sl.key.is_none()))
            {
                // Not drawn and the region holds no frame of this figure (a former figure's
                // pixels, or nothing yet): hide it. Otherwise the region still holds this
                // figure's previous frame, which stays (FR-MARK-5: a figure over its cap keeps
                // its previous frame).
                self.boxes[k + 1] = FigBox::NONE;
                hidden = true;
            }
        }
        if hidden {
            let last = (0..MARK_SLOTS)
                .rev()
                .find(|&k| self.boxes[k + 1] != FigBox::NONE);
            self.count = last.map_or(u32::from(self.boxes[0] != FigBox::NONE), |k| k as u32 + 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_layout_at_2x() {
        let l = AtlasLayout::for_scale(2.0);
        // D238: S = ceil(36 pt x 2) = 72 px.
        // Region 0: the wanderer's box of 218 x 168 pt.
        assert_eq!((l.w0, l.h0, l.s), (436, 336, 72));
        assert_eq!(l.a, 96);
        assert_eq!(l.size(), [7 * 72, 336 + 72 + 96]);
        assert_eq!(l.region(0), [0, 0, 436, 336]);
        assert_eq!(l.region(1), [0, 336, 72, 72]);
        assert_eq!(l.region(7), [6 * 72, 336, 72, 72]);
        assert_eq!(l.region(8), [0, 408, 96, 96]);
        assert_eq!(l.region(11), [288, 408, 96, 96]);
        assert_eq!(AtlasLayout::for_scale(1.0).a, 48);
    }

    #[test]
    fn caps_and_ranges() {
        assert_eq!(WANDERER_RANGE.end, MARK_RANGE.start);
        assert_eq!(MARK_RANGE.end, INSTANCE_CAP);
        assert_eq!(INSTANCE_CAP * SEG_BYTES, 144 * 1024);
        assert_eq!(FAN_CAP * FAN_VERTEX_BYTES, 64 * 1024);
        assert!(MARK_SLOTS * MARK_SLOT_INSTANCES <= MARK_RANGE.len());
        assert!(MARK_SLOTS * MARK_SLOT_FAN <= MARK_FAN_RANGE.len());
    }

    /// `struct Params` of `shaders/stroke.wgsl` is seven `vec4<f32>` in the order the Rust side
    /// indexes them (112 B, inside the 256 B dynamic-offset stride).
    #[test]
    fn params_match_wgsl() {
        let start = STROKE_WGSL.find("struct Params").expect("Params");
        let body = &STROKE_WGSL[start..start + STROKE_WGSL[start..].find("};").expect("end")];
        let fields: Vec<(&str, &str)> = body
            .lines()
            .skip(1)
            .filter_map(|l| l.split("//").next())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .filter_map(|l| l.trim_end_matches(',').split_once(": "))
            .collect();
        let names: Vec<&str> = fields.iter().map(|f| f.0).collect();
        assert_eq!(
            names,
            ["region", "work", "blur", "glow", "colour", "bbox", "fan"]
        );
        assert!(fields.iter().all(|f| f.1 == "vec4<f32>"));
        assert_eq!(fields.len() * 16, PARAM_BYTES as usize);
        assert_eq!(PARAM_WORDS, fields.len() * 4);
        let at = |n: &str| names.iter().position(|x| *x == n).expect("field") * 4;
        assert_eq!(at("colour"), P_COLOUR);
        assert_eq!(at("bbox"), P_BBOX);
        assert_eq!(at("fan"), P_FAN);
        const { assert!(PARAM_BYTES <= PARAM_STRIDE) };
    }

    /// D238: region 0 owns instances 0..4096 and fan vertices 0..4096; mark slot k owns 292
    /// instances from `4096 + (k - 1) x 292` and 585 fan vertices from `4096 + (k - 1) x 585`;
    /// the ranges are disjoint, in order, and inside the buffers.
    #[test]
    fn slot_ranges_match_d238() {
        assert_eq!(slot_instance_range(0), 0..4096);
        assert_eq!(slot_fan_range(0), 0..4096);
        assert_eq!(slot_instance_range(1), 4096..4388);
        assert_eq!(slot_instance_range(7), 5848..6140);
        assert_eq!(slot_fan_range(1), 4096..4681);
        assert_eq!(slot_fan_range(7), 7606..8191);
        for k in 0..DRAWN_REGIONS {
            let (i, f) = (slot_instance_range(k), slot_fan_range(k));
            assert_eq!(i.len(), slot_caps(k).instances);
            assert_eq!(f.len(), slot_caps(k).fan_vertices);
            assert!(i.end <= INSTANCE_CAP && f.end <= FAN_CAP);
            if k > 0 {
                assert!(slot_instance_range(k - 1).end <= i.start);
                assert!(slot_fan_range(k - 1).end <= f.start);
            }
        }
        assert_eq!(slot_caps(0).draws, 384);
        assert_eq!(slot_caps(3).draws, 64);
    }

    #[test]
    fn draw_counts_and_paint() {
        let paint = Paint {
            rgb: [1.0, 0.5, 0.0],
            opacity: 0.5,
        };
        let q = paint.premultiplied();
        assert!(
            q.iter()
                .zip([0.5, 0.25, 0.0, 0.5])
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        let tri = vec![[0.0, 0.0], [4.0, 0.0], [0.0, 4.0]];
        let fill = Draw::Fill {
            points: tri.clone(),
            paint,
        };
        assert_eq!(
            fill.counts(),
            Counts {
                instances: 0,
                fan_vertices: 3,
                draws: 2
            }
        );
        let seg = Seg {
            a: [0.0; 2],
            b: [1.0; 2],
            hw: 1.0,
            alpha: 1.0,
        };
        let stroke = Draw::Stroke {
            segs: vec![seg; 5],
            paint,
        };
        assert_eq!(
            stroke.counts(),
            Counts {
                instances: 5,
                fan_vertices: 0,
                draws: 1
            }
        );
        // Degenerate draws cost nothing.
        let none = [
            Draw::Fill {
                points: tri[..2].to_vec(),
                paint,
            },
            Draw::Stroke {
                segs: Vec::new(),
                paint,
            },
        ];
        assert!(none.iter().all(|d| d.counts().draws == 0));
        // The Max run is one draw; everything adds up.
        let all = count_all(&[seg; 3], &[fill, stroke]);
        assert_eq!(
            all,
            Counts {
                instances: 8,
                fan_vertices: 3,
                draws: 4
            }
        );
    }

    /// A compound fill is one fan around its first point: each subpath is closed, and the apex
    /// is repeated before the next subpath so the connecting triangles have zero area.
    #[test]
    fn fan_builder_compound_paths() {
        let mut b = FanBuilder::new();
        b.move_to([0.0, 0.0]);
        b.line_to([4.0, 0.0]);
        b.line_to([4.0, 4.0]);
        b.close();
        b.move_to([10.0, 10.0]);
        b.line_to([14.0, 10.0]);
        b.line_to([14.0, 14.0]);
        b.move_to([20.0, 20.0]);
        b.line_to([24.0, 20.0]);
        b.line_to([24.0, 24.0]);
        let p = b.finish();
        let a = [0.0, 0.0];
        assert_eq!(
            p,
            vec![
                a,
                [4.0, 0.0],
                [4.0, 4.0],
                a,
                [10.0, 10.0],
                [14.0, 10.0],
                [14.0, 14.0],
                [10.0, 10.0],
                a,
                [20.0, 20.0],
                [24.0, 20.0],
                [24.0, 24.0],
                [20.0, 20.0],
            ]
        );
        // The apex is the origin, so triangle i has the signed area of (p_i, p_i+1) alone: the
        // three right triangles (legs 4) give 8 each and the connecting triangles add nothing.
        let area = |q: [f32; 2], r: [f32; 2]| (q[0] * r[1] - q[1] * r[0]) / 2.0;
        let sum: f32 = p.windows(2).map(|w| area(w[0], w[1])).sum();
        assert!((sum - 24.0).abs() < 1e-3, "{sum}");
        // A lone subpath is just closed; line_to opens one.
        let mut c = FanBuilder::new();
        c.line_to([1.0, 1.0]);
        c.line_to([3.0, 1.0]);
        c.line_to([3.0, 3.0]);
        assert_eq!(c.finish().len(), 4);
        assert!(FanBuilder::new().finish().is_empty());
        // line_to after close continues from the closed subpath's start.
        let mut d = FanBuilder::new();
        d.move_to([0.0, 0.0]);
        d.line_to([4.0, 0.0]);
        d.line_to([4.0, 4.0]);
        d.close();
        d.line_to([0.0, 4.0]);
        assert_eq!(
            d.finish(),
            vec![
                [0.0, 0.0],
                [4.0, 0.0],
                [4.0, 4.0],
                [0.0, 0.0],
                [0.0, 0.0],
                [0.0, 4.0],
                [0.0, 0.0]
            ]
        );
    }

    /// The WGSL `struct FigBox` has four `vec4<f32>` fields in the order of the Rust twin.
    #[test]
    #[allow(clippy::float_cmp, reason = "exact small integers")]
    fn figbox_matches_wgsl() {
        let src = include_str!("../../../shaders/lamp_common.wgsl");
        let start = src
            .find("struct FigBox")
            .expect("FigBox in lamp_common.wgsl");
        let body = &src[start..start + src[start..].find("};").expect("end")];
        let fields: Vec<&str> = body
            .lines()
            .skip(1)
            .filter_map(|l| l.split("//").next())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let want = [
            "dst: vec4<f32>,",
            "src: vec4<f32>,",
            "colour: vec4<f32>,",
            "params: vec4<f32>,",
        ];
        assert_eq!(fields, want);
        assert_eq!(size_of::<FigBox>(), 64);
        let w = FigBox {
            dst: [1.0, 2.0, 3.0, 4.0],
            src: [5.0, 6.0, 7.0, 8.0],
            colour: [9.0, 10.0, 11.0, 12.0],
            params: [13.0, 14.0, 15.0, 16.0],
        }
        .words();
        assert_eq!(w, std::array::from_fn(|i| (i + 1) as f32));
    }
}
