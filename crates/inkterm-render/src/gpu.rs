//! wgpu (Metal) renderer: pass A (washes + ink glyph instances) and pass B (post-process).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use wgpu::util::DeviceExt as _;

use crate::atlas::{ATLAS_SIZE, Atlas};
use crate::boxdraw;
use crate::content::{Content, INSTANCE_WORDS, PrepareStats};
use crate::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use crate::model::color::{Rgb, hex};
use crate::model::geometry::{CORNER_RADIUS_PT, Geometry};
use crate::model::ink::InkStateMap;
use crate::model::lamp::{LampField, LampPose, LightState};
use crate::model::look::EffectiveLook;
use crate::model::palette::ColorMode;
use crate::scene::{CursorShape, Screen, attr};
use crate::text::{CellMetrics, FontFamily, TextError, TextSystem};

const PASS_A_WGSL: &str = include_str!("../../../shaders/pass_a.wgsl");
const PASS_B_WGSL: &str = include_str!("../../../shaders/pass_b.wgsl");

/// Format of the offscreen pass A layers.
const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Amber of the type-guide dots (SPEC 3.8).
const AMBER: u32 = 0xF2_A3_3A;
/// `vec4`s in pass B's uniform block: 18 parameter rows plus the strike cells.
/// Parameter rows of the pass B uniforms before the strike cells.
const POST_PARAM_VEC4S: usize = 21;
const POST_VEC4S: usize = POST_PARAM_VEC4S + MAX_STRIKES;

/// Renderer errors.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No Metal adapter.
    #[error("no Metal adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    /// Device creation failed.
    #[error("device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    /// Font setup failed.
    #[error(transparent)]
    Text(#[from] TextError),
    /// Buffer mapping failed.
    #[error("buffer map failed")]
    Map,
}

/// Minimal executor for wgpu's futures (they resolve without an async runtime on Metal).
pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = std::pin::pin!(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => std::thread::park(),
        }
    }
}

/// Instance, adapter, device and queue.
#[derive(Debug)]
pub struct Gpu {
    /// Instance.
    pub instance: wgpu::Instance,
    /// Adapter.
    pub adapter: wgpu::Adapter,
    /// Device.
    pub device: wgpu::Device,
    /// Queue.
    pub queue: wgpu::Queue,
    /// Timestamp queries enabled.
    pub timestamps: bool,
}

impl Gpu {
    /// Metal-only instance (SPEC 5.1).
    #[must_use]
    pub fn instance() -> wgpu::Instance {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::METAL;
        wgpu::Instance::new(desc)
    }

    /// Creates adapter and device, optionally compatible with a surface.
    ///
    /// # Errors
    /// When no Metal adapter or device is available.
    pub fn new(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        }))?;
        let timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let required_features = if timestamps {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("inkterm"),
            required_features,
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            timestamps,
        })
    }
}

/// Cells tracked by the strike animation (SPEC 3.5: the last 32 printed cells).
pub const MAX_STRIKES: usize = 32;

/// Cells whose ink density is animated this frame: `[col, row, density, 0]` each.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strikes {
    cells: [[f32; 4]; MAX_STRIKES],
    n: usize,
}

impl Default for Strikes {
    fn default() -> Self {
        Self {
            cells: [[0.0; 4]; MAX_STRIKES],
            n: 0,
        }
    }
}

impl Strikes {
    /// Adds a cell (ignored when full).
    pub fn push(&mut self, col: u32, row: u32, density: f32) {
        if let Some(slot) = self.cells.get_mut(self.n) {
            *slot = [col as f32, row as f32, density, 0.0];
            self.n += 1;
        }
    }

    /// Number of cells.
    #[must_use]
    pub fn len(&self) -> usize {
        self.n
    }

    /// No cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Entry `i` (`[col, row, density, 0]`).
    #[must_use]
    pub fn get(&self, i: usize) -> [f32; 4] {
        self.cells.get(i).copied().unwrap_or_default()
    }
}

/// Per-frame inputs of pass B.
#[derive(Debug, Clone, Copy)]
pub struct FrameParams {
    /// Geometry.
    pub geo: Geometry,
    /// Effective look.
    pub eff: EffectiveLook,
    /// Lamp poses (eased) of this frame.
    pub light: LightState,
    /// `flicker(t)` multiplier (1.0 = none).
    pub flicker: f32,
    /// Final dim multiplier (focus, unfocused pane, bell).
    pub dim: f32,
    /// Shader time in seconds.
    pub time: f32,
    /// Apply dither.
    pub dither: bool,
    /// Draw the type-guide dots for the cursor at (col, row).
    pub guide_dots: Option<(u32, u32)>,
    /// Strike animation densities of freshly printed cells.
    pub strikes: Strikes,
}

impl FrameParams {
    /// Pass B inputs of the clean (un-skinned) look: no lamp motion, flicker, dim or guide
    /// dots; `eff` should come from a plain-mode [`crate::model::look::Look`].
    #[must_use]
    pub fn clean(geo: &Geometry, eff: &EffectiveLook) -> Self {
        Self {
            geo: *geo,
            eff: *eff,
            light: LightState::single(LampPose::reading(geo)),
            flicker: 1.0,
            dim: 1.0,
            time: 0.0,
            dither: true,
            guide_dots: None,
            strikes: Strikes::default(),
        }
    }
}

/// CPU and GPU timing of one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTiming {
    /// CPU time spent building and encoding pass A (0 when skipped), microseconds.
    pub cpu_pass_a_us: f64,
    /// CPU time spent encoding pass B and submitting, microseconds.
    pub cpu_pass_b_us: f64,
}

struct Targets {
    w: u32,
    h: u32,
    wash: wgpu::TextureView,
    ink: wgpu::TextureView,
}

struct InkMapTex {
    cols: u32,
    rows: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
}

struct Timestamps {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    period_ns: f32,
}

/// A glyph atlas texture array on the GPU.
struct AtlasTex {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    layers: u32,
    format: wgpu::TextureFormat,
}

impl AtlasTex {
    fn new(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, layers: u32) -> Self {
        let layers = layers.max(1);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self {
            tex,
            view,
            layers,
            format,
        }
    }
}

/// Brings an atlas texture in line with its CPU bookkeeping: grows the array (copying the old
/// layers) and writes pending uploads. Returns `true` when the texture was re-created.
fn sync_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: &mut Atlas,
    tex: &mut AtlasTex,
    label: &str,
) -> bool {
    let mut recreated = false;
    if atlas.pages() > tex.layers {
        let new = AtlasTex::new(device, label, tex.format, atlas.pages());
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("atlas_grow"),
        });
        enc.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex.tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &new.tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: tex.layers,
            },
        );
        queue.submit([enc.finish()]);
        *tex = new;
        recreated = true;
    }
    let bpp = atlas.bytes_per_texel();
    let mut zeros = Vec::new();
    for up in atlas.take_uploads() {
        if up.layer >= tex.layers {
            continue;
        }
        let data: &[u8] = if up.data.is_empty() {
            zeros.resize((up.w * up.h * bpp) as usize, 0);
            &zeros
        } else {
            &up.data
        };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex.tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: up.x,
                    y: up.y,
                    z: up.layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(up.w * bpp),
                rows_per_image: Some(up.h),
            },
            wgpu::Extent3d {
                width: up.w,
                height: up.h,
                depth_or_array_layers: 1,
            },
        );
    }
    recreated
}

/// The renderer for one window (one pane in M1).
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    output_format: wgpu::TextureFormat,
    encode_srgb: bool,
    pipe_wash: wgpu::RenderPipeline,
    pipe_ink: wgpu::RenderPipeline,
    pipe_knockout: wgpu::RenderPipeline,
    pipe_post: wgpu::RenderPipeline,
    bgl_a: wgpu::BindGroupLayout,
    bgl_post: wgpu::BindGroupLayout,
    bind_a: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    globals_a: wgpu::Buffer,
    post_buf: wgpu::Buffer,
    mask_tex: AtlasTex,
    color_tex: AtlasTex,
    instances: wgpu::Buffer,
    instance_cap: usize,
    targets: Option<Targets>,
    ink_map: Option<InkMapTex>,
    bind_post: Option<wgpu::BindGroup>,
    content: Content,
    bytes: Vec<u8>,
    pass_a_dirty: bool,
    timestamps: Option<Timestamps>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("output_format", &self.output_format)
            .field("content", &self.content)
            .finish_non_exhaustive()
    }
}

fn f32s_to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// Serialises instance words into a reusable byte buffer (no `unsafe` cast in this crate).
fn words_to_bytes(words: &[u32], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(words.len() * 4);
    for w in words {
        out.extend_from_slice(&w.to_ne_bytes());
    }
}

fn premultiplied_over() -> wgpu::BlendState {
    wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
}

/// `dst * (1 - src.a)`: erases ink where a knockout glyph covers it (reverse video).
fn knockout_blend() -> wgpu::BlendState {
    let c = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState { color: c, alpha: c }
}

impl Renderer {
    /// Creates the renderer for an output format with a font family at `size_pt` and `scale`.
    ///
    /// # Errors
    /// When the font family cannot be loaded.
    pub fn new(
        gpu: &Gpu,
        output_format: wgpu::TextureFormat,
        font: &FontFamily,
        size_pt: f32,
        scale: f32,
    ) -> Result<Self, RenderError> {
        let text = TextSystem::new(font, size_pt, scale)?;
        Ok(Self::with_text(gpu, output_format, text))
    }

    /// Creates the renderer around an existing text system (fonts loaded once by the caller).
    #[allow(
        clippy::too_many_lines,
        reason = "flat wgpu pipeline setup keeps the binding layout next to the pipelines"
    )]
    #[must_use]
    pub fn with_text(gpu: &Gpu, output_format: wgpu::TextureFormat, text: TextSystem) -> Self {
        let device = gpu.device.clone();
        let queue = gpu.queue.clone();

        let shader_a = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pass_a"),
            source: wgpu::ShaderSource::Wgsl(PASS_A_WGSL.into()),
        });
        let shader_b = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pass_b"),
            source: wgpu::ShaderSource::Wgsl(PASS_B_WGSL.into()),
        });

        let mask_tex = AtlasTex::new(&device, "atlas_mask", wgpu::TextureFormat::R8Unorm, 1);
        let color_tex = AtlasTex::new(
            &device,
            "atlas_color",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            1,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let globals_a = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals_a"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let post_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: (POST_VEC4S * 16) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let array_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        };
        let bgl_a = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass_a"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                array_entry(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                array_entry(3),
            ],
        });
        let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl_post = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass_b"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
            ],
        });

        let layout_a = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pass_a"),
            bind_group_layouts: &[Some(&bgl_a)],
            immediate_size: 0,
        });
        let layout_b = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pass_b"),
            bind_group_layouts: &[Some(&bgl_post)],
            immediate_size: 0,
        });
        let attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 32,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32x4,
                offset: 48,
                shader_location: 3,
            },
        ];
        let make_a = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout_a),
                vertex: wgpu::VertexState {
                    module: &shader_a,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: (INSTANCE_WORDS * 4) as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &attrs,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader_a,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: LAYER_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipe_wash = make_a("wash", premultiplied_over());
        let pipe_ink = make_a("ink", premultiplied_over());
        let pipe_knockout = make_a("knockout", knockout_blend());
        let pipe_post = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("post"),
            layout: Some(&layout_b),
            vertex: wgpu::VertexState {
                module: &shader_b,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader_b,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let instance_cap = 4096;
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (instance_cap * INSTANCE_WORDS * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let timestamps = gpu.timestamps.then(|| Timestamps {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 4,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ts_resolve"),
                size: 32,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            read: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ts_read"),
                size: 32,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            period_ns: queue.get_timestamp_period(),
        });

        Self {
            device,
            queue,
            output_format,
            encode_srgb: !output_format.is_srgb()
                && output_format != wgpu::TextureFormat::Rgba16Float,
            pipe_wash,
            pipe_ink,
            pipe_knockout,
            pipe_post,
            bgl_a,
            bgl_post,
            bind_a: None,
            sampler,
            globals_a,
            post_buf,
            mask_tex,
            color_tex,
            instances,
            instance_cap,
            targets: None,
            ink_map: None,
            bind_post: None,
            content: Content::new(text),
            bytes: Vec::new(),
            pass_a_dirty: true,
            timestamps,
        }
    }

    /// Cell metrics of the active font.
    #[must_use]
    pub fn cell_metrics(&self) -> CellMetrics {
        self.content.metrics()
    }

    /// Family of the active grid font.
    #[must_use]
    pub fn font_family(&self) -> &str {
        self.content.text.family()
    }

    /// Replaces the font (clears the atlas).
    ///
    /// # Errors
    /// When the family cannot be loaded; the previous font stays active.
    pub fn set_font(
        &mut self,
        font: &FontFamily,
        size_pt: f32,
        scale: f32,
    ) -> Result<(), RenderError> {
        self.content
            .set_text(TextSystem::new(font, size_pt, scale)?);
        self.pass_a_dirty = true;
        Ok(())
    }

    /// Changes the font size or backing scale (`HiDPI` change) without reloading fonts; the
    /// atlases are rebuilt at the new size on the next [`Renderer::prepare`].
    ///
    /// # Errors
    /// When the grid font cannot be shaped at the new size.
    pub fn set_font_size(&mut self, size_pt: f32, scale: f32) -> Result<(), RenderError> {
        self.content.text_mut().set_size(size_pt, scale)?;
        self.content.clear_glyphs();
        self.pass_a_dirty = true;
        Ok(())
    }

    /// Sets the weight of normal text and an extra emboldening in points (1x pixels);
    /// re-rasterises every glyph.
    pub fn set_font_weight(&mut self, weight: crate::text::FontWeight, embolden_pt: f32) {
        if self.content.text.weight() != (weight, embolden_pt.clamp(0.0, 1.0)) {
            self.content.text_mut().set_weight(weight, embolden_pt);
            self.content.clear_glyphs();
            self.pass_a_dirty = true;
        }
    }

    /// Clears the atlas and rebuilds every row.
    pub fn invalidate_glyphs(&mut self) {
        self.content.clear_glyphs();
        self.pass_a_dirty = true;
    }

    /// Output format.
    #[must_use]
    pub fn output_format(&self) -> wgpu::TextureFormat {
        self.output_format
    }

    /// Sets the window geometry (rows are added or dropped; everything is rebuilt on change).
    pub fn set_layout(&mut self, geo: &Geometry) {
        self.content.set_layout(geo);
    }

    /// Sets the look and colour mode (everything is rebuilt on change).
    pub fn set_look(&mut self, eff: &EffectiveLook, mode: ColorMode) {
        self.content.set_look(eff, mode);
    }

    /// A row to overwrite; marks it damaged so only it is rebuilt.
    pub fn row_mut(&mut self, row: usize) -> Option<&mut GridRow> {
        self.content.row_mut(row)
    }

    /// The row as last set.
    #[must_use]
    pub fn row(&self, row: usize) -> Option<&GridRow> {
        self.content.row(row)
    }

    /// Sets the cursor (`None` = hidden).
    pub fn set_cursor(&mut self, cursor: Option<GridCursor>) {
        self.content.set_cursor(cursor);
    }

    /// Sets search-match and link marks (SPEC 3.9, FR-LNK-1).
    pub fn set_marks(&mut self, marks: &[crate::content::Mark]) {
        self.content.set_marks(marks);
    }

    /// Sets the selected spans `(row, first column, last column)` (SPEC 3.9 highlighter).
    pub fn set_selection(&mut self, spans: &[(u32, u32, u32)]) {
        self.content.set_selection(spans);
    }

    /// True when content changed since the last frame (a frame must be rendered).
    #[must_use]
    pub fn needs_frame(&self) -> bool {
        self.pass_a_dirty || self.content.needs_prepare()
    }

    /// Statistics of the last content rebuild.
    #[must_use]
    pub fn prepare_stats(&self) -> PrepareStats {
        self.content.stats()
    }

    /// Rebuilds the pass A instance lists from a full screen (M0 prototype path): every row
    /// is replaced and rebuilt.
    pub fn set_content(
        &mut self,
        screen: &Screen,
        geo: &Geometry,
        eff: &EffectiveLook,
        mode: ColorMode,
    ) {
        self.content.set_layout(geo);
        self.content.set_look(eff, mode);
        for r in 0..geo.rows {
            let Some(row) = self.content.row_mut(r as usize) else {
                continue;
            };
            row.reset(geo.cols as usize, screen.first_line_id + u64::from(r));
            for (c, cell) in row.cells.iter_mut().enumerate() {
                let Some(src) = screen.get(c as u32, r) else {
                    continue;
                };
                let mut f = 0;
                for (from, to) in [
                    (attr::BOLD, flags::BOLD),
                    (attr::FAINT, flags::FAINT),
                    (attr::ITALIC, flags::ITALIC),
                    (attr::UNDERLINE, flags::UNDERLINE),
                    (attr::REVERSE, flags::REVERSE),
                    (attr::STRIKE, flags::STRIKE),
                ] {
                    if src.attrs & from != 0 {
                        f |= to;
                    }
                }
                *cell = GridCell {
                    ch: src.ch,
                    fg: src.fg,
                    bg: src.bg,
                    flags: f,
                    ..GridCell::default()
                };
            }
        }
        let c = screen.cursor;
        self.content.set_cursor(c.visible.then_some(GridCursor {
            col: c.col,
            row: c.row,
            style: match c.shape {
                CursorShape::Guide => CursorStyle::Guide,
                CursorShape::Block => CursorStyle::Block,
                CursorShape::Underline => CursorStyle::Underline,
                CursorShape::Bar => CursorStyle::Bar,
            },
            wide: false,
            focused: true,
        }));
        self.prepare();
    }

    /// Rebuilds damaged rows and the cursor, uploads instances and new glyphs. Returns `true`
    /// when pass A must be re-rendered. Called by [`Renderer::render`]; call it earlier to
    /// separate CPU build time from encoding.
    pub fn prepare(&mut self) -> bool {
        if !self.content.prepare() {
            return false;
        }
        let count = self.content.staging.len() / INSTANCE_WORDS;
        if count > self.instance_cap {
            self.instance_cap = count.next_power_of_two();
            self.instances = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: (self.instance_cap * INSTANCE_WORDS * 4) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if count > 0 {
            words_to_bytes(&self.content.staging, &mut self.bytes);
            self.queue.write_buffer(&self.instances, 0, &self.bytes);
        }
        let grew_mask = sync_atlas(
            &self.device,
            &self.queue,
            &mut self.content.mask,
            &mut self.mask_tex,
            "atlas_mask",
        );
        let grew_color = sync_atlas(
            &self.device,
            &self.queue,
            &mut self.content.color,
            &mut self.color_tex,
            "atlas_color",
        );
        if grew_mask || grew_color || self.bind_a.is_none() {
            self.bind_a = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pass_a"),
                layout: &self.bgl_a,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.globals_a.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.mask_tex.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.color_tex.view),
                    },
                ],
            }));
        }
        if self.content.globals_dirty
            && let (Some(geo), Some(eff)) = (self.content.geometry(), self.content.look())
        {
            let p = eff.style.params();
            let globals = [
                geo.window_w as f32,
                geo.window_h as f32,
                1.0 / ATLAS_SIZE as f32,
                0.0,
                p.density_min,
                p.density_max,
                p.offset_x,
                p.offset_y,
                p.rotation_deg.to_radians(),
                p.ribbon,
                eff.darkness,
                0.3,
                1.06,
                0.6,
                1.4 * geo.scale,
                0.0,
            ];
            self.queue
                .write_buffer(&self.globals_a, 0, &f32s_to_bytes(&globals));
            self.content.globals_dirty = false;
        }
        self.pass_a_dirty = true;
        true
    }

    /// Uploads the ink-state map (one byte per cell).
    pub fn upload_ink_map(&mut self, map: &InkStateMap) {
        let (cols, rows) = (map.cols().max(1), map.rows().max(1));
        let recreate = self
            .ink_map
            .as_ref()
            .is_none_or(|m| m.cols != cols || m.rows != rows);
        if recreate {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ink_state"),
                size: wgpu::Extent3d {
                    width: cols,
                    height: rows,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.ink_map = Some(InkMapTex {
                cols,
                rows,
                tex,
                view,
            });
            self.bind_post = None;
        }
        if let Some(m) = &self.ink_map
            && map.bytes().len() as u32 == cols * rows
        {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &m.tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                map.bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(cols),
                    rows_per_image: Some(rows),
                },
                wgpu::Extent3d {
                    width: cols,
                    height: rows,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    fn ensure_targets(&mut self, w: u32, h: u32) {
        if self.targets.as_ref().is_some_and(|t| t.w == w && t.h == h) {
            return;
        }
        let make = |label| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: LAYER_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        self.targets = Some(Targets {
            w,
            h,
            wash: make("pass_a_wash"),
            ink: make("pass_a_ink"),
        });
        self.bind_post = None;
        self.pass_a_dirty = true;
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat list mirroring the WGSL uniform struct row by row"
    )]
    fn post_uniforms(&self, f: &FrameParams) -> Vec<f32> {
        let geo = &f.geo;
        let eff = &f.eff;
        let field = LampField::new(geo, eff);
        let m = self.content.metrics();
        let (d1, d2, r) = boxdraw::guide_dots(m.cell_w, m.cell_h, m.baseline, geo.scale);
        let (dots_on, dots) = match f.guide_dots {
            Some((c, rr)) => {
                let x = geo.grid_x + c as f32 * geo.cell_w;
                let y = geo.grid_y + rr as f32 * geo.cell_h;
                (1.0, [x + d1[0], y + d1[1], x + d2[0], y + d2[1]])
            }
            None => (0.0, [-100.0; 4]),
        };
        let amber: Rgb = hex(AMBER);
        let pa = f.light.a;
        let pb = f.light.b;
        // The fixture sits at the origin of the pose the light mostly shows.
        let fixture = if f.light.mix < 0.5 {
            pa.origin
        } else {
            pb.origin
        };
        let resting = (fixture[1] - geo.fixture_y()).abs() < 0.5;
        let mut u = vec![
            geo.window_w as f32,
            geo.window_h as f32,
            geo.scale,
            f.time,
            geo.sheet.x0,
            geo.sheet.y0,
            geo.sheet.x1,
            geo.sheet.y1,
            geo.grid_x,
            geo.grid_y,
            geo.cell_w,
            geo.cell_h,
            geo.cols as f32,
            geo.rows as f32,
            // Radius and darker edge only where the sheet faces desk (SPEC 3.2).
            if geo.desk_margin > 0.0 {
                CORNER_RADIUS_PT * geo.scale
            } else {
                0.0
            },
            if geo.desk_margin > 0.0 { 1.0 } else { 0.0 },
            eff.theme.paper[0],
            eff.theme.paper[1],
            eff.theme.paper[2],
            eff.texture,
            eff.theme.desk[0],
            eff.theme.desk[1],
            eff.theme.desk[2],
            eff.vignette,
            eff.light_colour[0],
            eff.light_colour[1],
            eff.light_colour[2],
            if field.on { 1.0 } else { 0.0 },
            field.ambient,
            field.brightness * f.flicker,
            field.rx,
            field.ry,
            field.half_angle,
            field.edge,
            field.core,
            field.band,
            field.spill,
            field.below_ratio,
            field.tail,
            f.light.mix,
            pa.origin[0],
            pa.origin[1],
            pa.row_centre_y,
            if pa.reading { 1.0 } else { 0.0 },
            pb.origin[0],
            pb.origin[1],
            pb.row_centre_y,
            if pb.reading { 1.0 } else { 0.0 },
            field.centre[0],
            field.centre[1],
            field.half[0],
            field.half[1],
            eff.emissive_y.unwrap_or(0.0),
            if field.soft { 1.0 } else { 0.0 },
            field.soft_band,
            if eff.glow { 1.0 } else { 0.0 },
            f.dim,
            if f.dither { 1.0 } else { 0.0 },
            if self.encode_srgb { 1.0 } else { 0.0 },
            dots_on,
            dots[0],
            dots[1],
            dots[2],
            dots[3],
            amber[0],
            amber[1],
            amber[2],
            r,
            f.strikes.len() as f32,
            0.0,
            0.0,
            0.0,
            // Bottom model (SPEC 3.3.2): on, light floor, vignette radius factor, tint.
            if eff.bottom { 1.0 } else { 0.0 },
            field.floor,
            field.vignette_r,
            if eff.bottom { 1.0 } else { 0.0 },
            // Fixture (SPEC 3.3.3): centre, font size px, drawn.
            fixture[0],
            fixture[1],
            geo.font_px,
            if eff.bottom { 1.0 } else { 0.0 },
            // Glow clip: the bottom padding while the fixture rests there, the whole window
            // while it is carried (SPEC 3.3.3); desk visible; flicker multiplier.
            if resting {
                geo.sheet.y1 - geo.pad_bottom
            } else {
                0.0
            },
            if resting {
                geo.sheet.y1
            } else {
                geo.window_h as f32
            },
            if geo.desk_margin > 0.0 { 1.0 } else { 0.0 },
            f.flicker,
        ];
        for i in 0..MAX_STRIKES {
            u.extend_from_slice(&f.strikes.get(i));
        }
        u
    }

    /// Marks pass A for re-render (content unchanged, e.g. forced full redraw for timing).
    pub fn force_pass_a(&mut self) {
        self.pass_a_dirty = true;
    }

    /// Renders one frame into `view` (size `geo.window_w` x `geo.window_h`). Pass A runs only
    /// when content changed; a lamp-only change re-runs pass B alone.
    #[allow(
        clippy::too_many_lines,
        reason = "two passes encoded in one place keep the pass order obvious"
    )]
    pub fn render(&mut self, view: &wgpu::TextureView, f: &FrameParams) -> FrameTiming {
        let t0 = Instant::now();
        self.prepare();
        self.ensure_targets(f.geo.window_w, f.geo.window_h);
        if self.ink_map.is_none() {
            self.upload_ink_map(&InkStateMap::new(f.geo.cols, f.geo.rows));
        }
        let (Some(targets), Some(ink_map), Some(bind_a)) =
            (&self.targets, &self.ink_map, &self.bind_a)
        else {
            return FrameTiming::default();
        };
        if self.bind_post.is_none() {
            self.bind_post = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pass_b"),
                layout: &self.bgl_post,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.post_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.wash),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&targets.ink),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&ink_map.view),
                    },
                ],
            }));
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        let ts = self.timestamps.as_ref();
        let mut timing = FrameTiming::default();
        if self.pass_a_dirty {
            for (i, (view_a, pipe, ranges)) in [
                (
                    &targets.wash,
                    &self.pipe_wash,
                    self.content.ranges[0].clone(),
                ),
                (&targets.ink, &self.pipe_ink, self.content.ranges[1].clone()),
            ]
            .into_iter()
            .enumerate()
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pass_a"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: view_a,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts.map(|t| wgpu::RenderPassTimestampWrites {
                        query_set: &t.set,
                        beginning_of_pass_write_index: (i == 0).then_some(0),
                        end_of_pass_write_index: (i == 1).then_some(1),
                    }),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, bind_a, &[]);
                pass.set_vertex_buffer(0, self.instances.slice(..));
                if !ranges.is_empty() {
                    pass.set_pipeline(pipe);
                    pass.draw(0..4, ranges);
                }
                let knock = self.content.ranges[2].clone();
                if i == 1 && !knock.is_empty() {
                    pass.set_pipeline(&self.pipe_knockout);
                    pass.draw(0..4, knock);
                }
                let over = self.content.ranges[3].clone();
                if i == 1 && !over.is_empty() {
                    pass.set_pipeline(&self.pipe_ink);
                    pass.draw(0..4, over);
                }
            }
            self.pass_a_dirty = false;
            timing.cpu_pass_a_us = t0.elapsed().as_secs_f64() * 1e6;
        }
        let t1 = Instant::now();
        let mut uniforms = self.post_uniforms(f);
        // Only the strike cells in use are uploaded (parameter rows + n cells).
        uniforms.truncate((POST_PARAM_VEC4S + f.strikes.len()) * 4);
        self.queue
            .write_buffer(&self.post_buf, 0, &f32s_to_bytes(&uniforms));
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pass_b"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: ts.map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: &t.set,
                    beginning_of_pass_write_index: Some(2),
                    end_of_pass_write_index: Some(3),
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe_post);
            if let Some(b) = &self.bind_post {
                pass.set_bind_group(0, b, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        if let Some(t) = ts {
            encoder.resolve_query_set(&t.set, 0..4, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 32);
        }
        self.queue.submit([encoder.finish()]);
        timing.cpu_pass_b_us = t1.elapsed().as_secs_f64() * 1e6;
        timing
    }

    /// Blocks until the GPU is idle and returns `(pass A ns, pass B ns)` of the last frame
    /// (`None` for a pass that did not run or whose samples are unusable). `None` without
    /// timestamp support.
    pub fn read_gpu_times(&self, ran_pass_a: bool) -> Option<(Option<f64>, Option<f64>)> {
        let t = self.timestamps.as_ref()?;
        let words = read_buffer(&self.device, &t.read).ok()?;
        let (chunks, _) = words.as_chunks::<8>();
        let ticks: Vec<u64> = chunks.iter().map(|c| u64::from_ne_bytes(*c)).collect();
        if ticks.len() < 4 {
            return None;
        }
        let p = f64::from(t.period_ns);
        // Begin/end-of-pass timestamps on Apple's tile-based GPUs can come back out of order
        // (pass B "end" before its "begin"); such samples are reported as missing.
        let span = |b: u64, e: u64| (e > b).then(|| (e - b) as f64 * p);
        let a = if ran_pass_a {
            span(ticks[0], ticks[1])
        } else {
            None
        };
        Some((a, span(ticks[2], ticks[3])))
    }

    /// Device handle.
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Queue handle.
    #[must_use]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }
}

/// Maps a `MAP_READ` buffer and copies its bytes out (blocking).
///
/// # Errors
/// When mapping fails.
pub fn read_buffer(device: &wgpu::Device, buf: &wgpu::Buffer) -> Result<Vec<u8>, RenderError> {
    let done: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>> = Arc::new(Mutex::new(None));
    let d2 = done.clone();
    buf.map_async(wgpu::MapMode::Read, .., move |r| {
        if let Ok(mut g) = d2.lock() {
            *g = Some(r);
        }
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|_| RenderError::Map)?;
    let ok = done.lock().is_ok_and(|g| matches!(*g, Some(Ok(()))));
    if !ok {
        return Err(RenderError::Map);
    }
    let out = buf
        .get_mapped_range(..)
        .map_err(|_| RenderError::Map)?
        .to_vec();
    buf.unmap();
    Ok(out)
}

/// An offscreen output texture with read-back, for headless rendering.
#[derive(Debug)]
pub struct Offscreen {
    /// Texture.
    pub texture: wgpu::Texture,
    /// View.
    pub view: wgpu::TextureView,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Format.
    pub format: wgpu::TextureFormat,
}

impl Offscreen {
    /// Creates an offscreen target.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            width,
            height,
            format,
        }
    }

    /// Reads the texture back as tightly packed rows.
    ///
    /// # Errors
    /// When mapping fails.
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Vec<u8>, RenderError> {
        let bpp = self.format.block_copy_size(None).unwrap_or(4);
        let row = self.width * bpp;
        let padded = row.div_ceil(256) * 256;
        let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("readback"),
            contents: &vec![0u8; (padded * self.height) as usize],
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("readback"),
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let raw = read_buffer(device, &buf)?;
        let mut out = Vec::with_capacity((row * self.height) as usize);
        for y in 0..self.height {
            let s = (y * padded) as usize;
            out.extend_from_slice(&raw[s..s + row as usize]);
        }
        Ok(out)
    }
}
