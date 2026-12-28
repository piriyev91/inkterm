//! wgpu (Metal) renderer: pass A (washes + ink glyph instances) and pass B (post-process).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wgpu::util::DeviceExt as _;

use crate::atlas::GlyphKey;
use crate::atlas::{ATLAS_SIZE, Atlas};
use crate::boxdraw;
use crate::content::{Content, FLAG_PLAIN, FLAG_SOLID, GlyphCache, INSTANCE_WORDS, PrepareStats};
use crate::fall_gpu::{FALL_WORDS, FallGlyph, FallItem, FallState};
use crate::glass::{self, Glass};
#[cfg(feature = "single-pane")]
use crate::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use crate::images::{ImageCache, PaneQuads, live_keys};
use crate::model::color::{Rgb, hex};
use crate::model::geometry::{CORNER_RADIUS_PT, Geometry};
use crate::model::ink::InkStateMap;
use crate::model::lamp::{LampField, LampPose, LightState};
use crate::model::look::{EffectiveLook, InkStyle};
use crate::model::palette::ColorMode;
use crate::model::ready::Effect;
use crate::picture::{Picture, PictureTex};
#[cfg(feature = "single-pane")]
use crate::scene::{CursorShape, Screen, attr};
use crate::stroke::{self, ActorDraw, FIGURES, FigureDraw, Figures};
use crate::text::{CellMetrics, FontFamily, TextError, TextSystem};
use crate::window::{Chrome, ChromeItem, MAX_PANES, PaneFrame, PaneId, SceneParams};

const INK_COMMON_WGSL: &str = include_str!("../../../shaders/ink_common.wgsl");
const PASS_A_WGSL: &str = include_str!("../../../shaders/pass_a.wgsl");
const FALL_WGSL: &str = include_str!("../../../shaders/fall.wgsl");
const PASS_B_WGSL: &str = include_str!("../../../shaders/pass_b.wgsl");
/// The `Post` uniform and the lamp field, prepended to pass B and pass A.
const LAMP_COMMON_WGSL: &str = include_str!("../../../shaders/lamp_common.wgsl");
const CHROME_WGSL: &str = include_str!("../../../shaders/chrome.wgsl");
const IMAGE_WGSL: &str = include_str!("../../../shaders/image.wgsl");

/// Format of the offscreen pass A layers.
const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Image layers: 8-bit sRGB (hardware encodes the linear premultiplied output and decodes it
/// again in pass B), a quarter of the memory of the wash and ink targets.
const IMG_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Amber of the type-guide dots (SPEC 3.8).
const AMBER: u32 = 0xF2_A3_3A;
/// Parameter rows of the pass B uniforms before the pane table (26 rows, the figure boxes at 4
/// rows each, the figure count).
const POST_PARAM_VEC4S: usize = 26 + 4 * FIGURES + 1;
/// Rows of the pane table (5 `vec4`s per pane).
const POST_PANE_VEC4S: usize = MAX_PANES * 6;
/// `vec4`s in pass B's uniform block: parameters, pane table, strike cells.
const POST_VEC4S: usize = POST_PARAM_VEC4S + POST_PANE_VEC4S + MAX_STRIKES;
/// `f32`s per chrome instance (rect, uv, colour, misc).
const CHROME_WORDS: usize = 16;
/// Initial capacity (instances) of a pane's overlay buffer.
const OVERLAY_CAP: usize = 64;
/// Chunk size of the staging belt (one chunk covers a full 200 x 60 frame).
const BELT_CHUNK: u64 = 2 << 20;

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

/// Set by the device-lost callback (MR-6, D-BF2-11): the device is gone and nothing recovers
/// it. One flag for the process, because the loss leaves every window without a device.
static DEVICE_LOST: AtomicBool = AtomicBool::new(false);

/// Answers whether the device was lost since the last take (MR-6): `true` once per loss. The
/// app logs it and writes the session, so a relaunch restores the layout; the window keeps
/// its last frame.
#[must_use]
pub fn take_device_lost() -> bool {
    DEVICE_LOST.swap(false, Ordering::SeqCst)
}

/// Records a loss. This is the whole body of the callback, which runs on the thread that lost
/// the device and may neither log nor call wgpu again.
fn note_device_lost() {
    DEVICE_LOST.store(true, Ordering::SeqCst);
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
        // A lost device is only recorded here (MR-6): the app logs it on its next wake-up.
        device.set_device_lost_callback(|_reason, _message| note_device_lost());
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
    /// Adds a cell of the primary pane (ignored when full).
    pub fn push(&mut self, col: u32, row: u32, density: f32) {
        self.push_pane(PaneId::PRIMARY, col, row, density);
    }

    /// Adds a cell of a pane (ignored when full).
    pub fn push_pane(&mut self, pane: PaneId, col: u32, row: u32, density: f32) {
        if let Some(slot) = self.cells.get_mut(self.n) {
            *slot = [col as f32, row as f32, density, pane.0 as f32];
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

    /// Entry `i` (`[col, row, density, pane id]`).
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
    /// Panes of the frame beyond [`MAX_PANES`] that were not drawn (the application refuses
    /// splits past the limit; 0 normally).
    pub panes_dropped: usize,
}

struct Targets {
    w: u32,
    h: u32,
    wash: wgpu::TextureView,
    ink: wgpu::TextureView,
    /// Image layers below (`z < 0`) and above (`z >= 0`) the text; each present only while
    /// some drawn pane holds placements of that kind (4 bytes per window pixel).
    img: [Option<wgpu::TextureView>; 2],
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

/// One pane of the window: its pass A content and the GPU buffers of it.
#[allow(clippy::struct_excessive_bools, reason = "independent dirty flags")]
struct Pane {
    id: PaneId,
    content: Content,
    instances: wgpu::Buffer,
    instance_cap: usize,
    /// The instance buffer must be rewritten (content was rebuilt).
    upload: bool,
    /// The overlay (cursor, selection, marks, preedit; D132): a small separate instance
    /// buffer, so a frame where only the overlay changed does not touch `instances`.
    overlay: wgpu::Buffer,
    overlay_cap: usize,
    overlay_upload: bool,
    /// Pass A of this pane must be re-rendered into the shared targets.
    a_dirty: bool,
    /// Only the overlay changed: pass A repaints just this pixel box (x0, y0, x1, y1) of
    /// the sheet. Ignored while `a_dirty`.
    patch: Option<[f32; 4]>,
    /// Ink-state map as last uploaded (`cols * rows` bytes) and its size.
    ink_bytes: Vec<u8>,
    ink_dims: (u32, u32),
    ink_dirty: bool,
}

impl Pane {
    fn new(device: &wgpu::Device, id: PaneId) -> Self {
        let instance_cap = 1024;
        Self {
            id,
            content: Content::new(),
            instances: Self::buffer(device, "instances", instance_cap),
            instance_cap,
            upload: false,
            overlay: Self::buffer(device, "overlay", OVERLAY_CAP),
            overlay_cap: OVERLAY_CAP,
            overlay_upload: false,
            a_dirty: true,
            patch: None,
            ink_bytes: Vec::new(),
            ink_dims: (0, 0),
            ink_dirty: false,
        }
    }

    fn buffer(device: &wgpu::Device, label: &'static str, cap: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (cap * INSTANCE_WORDS * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Writes the clear instance (the sheet rectangle, replaces the target with
    /// transparent) followed by the content's instances.
    fn write_instances(
        &mut self,
        device: &wgpu::Device,
        belt: &mut wgpu::util::StagingBelt,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let count = self.content.staging.len() / INSTANCE_WORDS + 1;
        if count > self.instance_cap {
            self.instance_cap = count.next_power_of_two();
            self.instances = Self::buffer(device, "instances", self.instance_cap);
        }
        let sheet = self.content.geometry().map_or([0.0; 4], |g| {
            [g.sheet.x0, g.sheet.y0, g.sheet.w(), g.sheet.h()]
        });
        let mut clear = [0u32; INSTANCE_WORDS];
        for (w, v) in clear.iter_mut().zip(sheet) {
            *w = v.to_bits();
        }
        // Words 4..8 uv and 8..12 colour stay zero (transparent); 12 seed; 13 flags.
        clear[13] = FLAG_SOLID | FLAG_PLAIN;
        belt_words(
            belt,
            encoder,
            &self.instances,
            &clear,
            &self.content.staging,
        );
        self.upload = false;
    }

    /// Writes the overlay's instances (no clear instance: the rows' buffer has it).
    fn write_overlay(
        &mut self,
        device: &wgpu::Device,
        belt: &mut wgpu::util::StagingBelt,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let count = self.content.overlay.len() / INSTANCE_WORDS;
        if count > self.overlay_cap {
            self.overlay_cap = count.next_power_of_two();
            self.overlay = Self::buffer(device, "overlay", self.overlay_cap);
        }
        belt_words(belt, encoder, &self.overlay, &[], &self.content.overlay);
        self.overlay_upload = false;
    }
}

/// Copies `head` then `tail` into `target` at offset 0 through the staging belt (the copy is
/// recorded in `encoder`, so it runs before the frame's passes; no per-call staging buffer).
fn belt_words(
    belt: &mut wgpu::util::StagingBelt,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Buffer,
    head: &[u32],
    tail: &[u32],
) {
    let Some(size) = wgpu::BufferSize::new(((head.len() + tail.len()) * 4) as u64) else {
        return;
    };
    let mut view = belt.write_buffer(encoder, target, 0, size);
    // Mapped memory may be write-combined: write it in blocks, front to back.
    let mut block = [0u8; 4096];
    let mut at = 0usize;
    let mut words = head.iter().chain(tail);
    loop {
        let mut n = 0;
        for (dst, w) in block.as_chunks_mut::<4>().0.iter_mut().zip(&mut words) {
            *dst = w.to_ne_bytes();
            n += 4;
        }
        if n == 0 {
            break;
        }
        view.slice(at..at + n).copy_from_slice(&block[..n]);
        at += n;
    }
}

/// Same for a byte slice whose length is a multiple of 4 (uniform and chrome blocks).
fn belt_bytes(
    belt: &mut wgpu::util::StagingBelt,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::Buffer,
    bytes: &[u8],
) {
    let Some(size) = wgpu::BufferSize::new(bytes.len() as u64) else {
        return;
    };
    belt.write_buffer(encoder, target, 0, size)
        .copy_from_slice(bytes);
}

/// The ink-state maps of every visible pane, stacked in one texture (`cols` = widest pane,
/// `rows` = sum): pane `k` starts at row `offset[k]`.
struct InkAtlas {
    cols: u32,
    rows: u32,
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    /// Where the text is ([`Content::text_mask`]), stacked the same way.
    mask: wgpu::Texture,
    mask_view: wgpu::TextureView,
    /// `(pane, cols, rows)` per stacked pane, in order.
    layout: Vec<(PaneId, u32, u32)>,
}

/// The renderer for one window: shared pipelines, glyph atlases and the window-sized pass A
/// targets, plus one [`Content`] per pane.
///
/// The single-pane API (`Renderer::row_mut`, `Renderer::set_layout`,
/// `Renderer::render`, ...) addresses the primary pane ([`PaneId::PRIMARY`]); a window with
/// splits adds panes with [`Renderer::add_pane`] and draws them with
/// [`Renderer::render_scene`].
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    output_format: wgpu::TextureFormat,
    encode_srgb: bool,
    pipe_wash: wgpu::RenderPipeline,
    pipe_ink: wgpu::RenderPipeline,
    pipe_knockout: wgpu::RenderPipeline,
    pipe_clear: wgpu::RenderPipeline,
    pipe_post: wgpu::RenderPipeline,
    pipe_chrome: wgpu::RenderPipeline,
    /// Falling glyphs (FR-FX-4): templates, items, the instance buffer and its pipeline.
    pipe_fall: wgpu::RenderPipeline,
    /// The lamp fixture over the falling glyphs.
    pipe_fixture: wgpu::RenderPipeline,
    fall: FallState,
    /// Created when glyphs fall, released when the last one is gone.
    fall_buf: Option<wgpu::Buffer>,
    fall_cap: usize,
    bgl_a: wgpu::BindGroupLayout,
    bgl_post: wgpu::BindGroupLayout,
    bgl_chrome: wgpu::BindGroupLayout,
    bind_a: Option<wgpu::BindGroup>,
    bind_chrome: Option<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    globals_a: wgpu::Buffer,
    /// Bit patterns of the globals last written.
    last_globals: [u32; 16],
    post_buf: wgpu::Buffer,
    /// Pass B uniforms and chrome instances as last uploaded (unchanged blocks are skipped).
    last_post: Vec<u8>,
    /// The light pass A was last drawn under with `ink.lit_clean` (`None`: off).
    lit_light: Option<LightState>,
    last_chrome: Vec<u8>,
    /// Persistent upload memory: instance and uniform writes are copies out of recycled
    /// chunks (D132 note; `queue.write_buffer` allocates a staging buffer on every call).
    belt: wgpu::util::StagingBelt,
    /// Pane repaints that took the overlay-only path (D132), for tests.
    patched: u64,
    mask_tex: AtlasTex,
    color_tex: AtlasTex,
    glyphs: GlyphCache,
    panes: Vec<Pane>,
    targets: Option<Targets>,
    ink: Option<InkAtlas>,
    bind_post: Option<wgpu::BindGroup>,
    images: ImageCache,
    /// Bound as the image layer while there is none.
    img_dummy: wgpu::TextureView,
    /// Bound as the figure atlas while no figure runs (1 x 1, transparent).
    fig_dummy: wgpu::TextureView,
    /// The window's figures (wanderer region, marks): atlas and stroke layer (M9).
    figs: Figures,
    /// The theme's picture, bound while there is one, and its stand-in.
    picture: Option<PictureTex>,
    picture_dummy: wgpu::TextureView,
    picture_sampler: wgpu::Sampler,
    /// Atlas generation the pass B bind group was built with.
    fig_gen: u64,
    chrome_buf: wgpu::Buffer,
    chrome_cap: usize,
    chrome_words: Vec<f32>,
    /// Chrome instance runs with their scissor (window px `[x0, y0, x1, y1]`, `None` = whole
    /// window), in draw order; one run per clip scope (`ChromeItem::Clip`).
    chrome_runs: Vec<(std::ops::Range<u32>, Option<[f32; 4]>)>,
    /// The first of them after `ChromeItem::Over`.
    chrome_over: usize,
    /// The broken window (docs/specs/break-glass.md).
    glass: Glass,
    look: Option<(EffectiveLook, ColorMode)>,
    selection_colour: Option<u32>,
    /// The selected cells are drawn in reverse video by the rows (D338): the selection marks
    /// add no highlighter colour, pass B only keeps their contrast against the paper.
    selection_inverted: bool,
    /// The lamp game's beam over the bottom cone (`None` = the lamp's own cone).
    beam: Option<crate::model::lamp::Beam>,
    cursor_colour: Option<u32>,
    timestamps: Option<Timestamps>,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("output_format", &self.output_format)
            .field("panes", &self.panes.len())
            .finish_non_exhaustive()
    }
}

fn f32s_to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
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

/// Cells x cells of the stacked ink-state texture for `layout`.
fn ink_dims(layout: &[(PaneId, u32, u32)]) -> (u32, u32) {
    let cols = layout.iter().map(|l| l.1).max().unwrap_or(1).max(1);
    let rows = layout.iter().map(|l| l.2).sum::<u32>().max(1);
    (cols, rows)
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
            source: wgpu::ShaderSource::Wgsl(
                format!("{INK_COMMON_WGSL}\n{LAMP_COMMON_WGSL}\n{PASS_A_WGSL}").into(),
            ),
        });
        let shader_b = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pass_b"),
            source: wgpu::ShaderSource::Wgsl(format!("{LAMP_COMMON_WGSL}\n{PASS_B_WGSL}").into()),
        });
        let shader_c = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chrome"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{LAMP_COMMON_WGSL}\n{PASS_B_WGSL}\n{CHROME_WGSL}").into(),
            ),
        });

        let shader_f = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fall"),
            source: wgpu::ShaderSource::Wgsl(
                format!("{INK_COMMON_WGSL}\n{LAMP_COMMON_WGSL}\n{PASS_B_WGSL}\n{FALL_WGSL}").into(),
            ),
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
                // The pass B uniform: the lamp field for `ink.lit_clean`.
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let bgl_chrome = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("chrome"),
            entries: &[
                array_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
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
        let bgl_post = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pass_b"),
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
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                tex_entry(5),
                tex_entry(6),
                array_entry(7),
                array_entry(8),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(10),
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
        let layout_c = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chrome"),
            bind_group_layouts: &[Some(&bgl_post), Some(&bgl_chrome)],
            immediate_size: 0,
        });
        let layout_f = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fall"),
            bind_group_layouts: &[Some(&bgl_post), Some(&bgl_a)],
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
            #[cfg(feature = "e2e-hooks")]
            crate::perf::note_creation();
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
        let pipe_clear = make_a("clear", wgpu::BlendState::REPLACE);
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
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
        let chrome_attrs: [wgpu::VertexAttribute; 4] =
            std::array::from_fn(|i| wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 16 * i as u64,
                shader_location: i as u32,
            });
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        let pipe_chrome = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chrome"),
            layout: Some(&layout_c),
            vertex: wgpu::VertexState {
                module: &shader_c,
                entry_point: Some("vs_chrome"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (CHROME_WORDS * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &chrome_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader_c,
                entry_point: Some("fs_chrome"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: Some(premultiplied_over()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let fall_attrs = [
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
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 64,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 80,
                shader_location: 5,
            },
        ];
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        let pipe_fixture = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fixture"),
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
                entry_point: Some("fs_fixture"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: Some(premultiplied_over()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // Falling glyphs (FR-FX-4): pass B, over the composited sheets, under the chrome.
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        let pipe_fall = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fall"),
            layout: Some(&layout_f),
            vertex: wgpu::VertexState {
                module: &shader_f,
                entry_point: Some("vs_fall"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (FALL_WORDS * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &fall_attrs,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader_f,
                entry_point: Some("fs_fall"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: Some(premultiplied_over()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let chrome_cap = 256;
        let chrome_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chrome"),
            size: (chrome_cap * CHROME_WORDS * 4) as u64,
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

        // Pane 0 always exists (single-pane API). A multi-pane window (the app) draws panes of
        // its own ids, so this one is never drawn there and stays dirty: see `needs_frame_in`.
        let primary = Pane::new(&device, PaneId::PRIMARY);
        let images = ImageCache::new(&device, IMG_FORMAT, &globals_a, IMAGE_WGSL);
        let img_dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("image_layer_none"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: LAYER_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let fig_dummy = stroke::stand_in(&device);
        let figs = Figures::new(&device, &queue);
        let picture_dummy = crate::picture::stand_in(&device, &queue);
        let picture_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("theme_picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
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
            pipe_clear,
            pipe_post,
            pipe_chrome,
            pipe_fall,
            pipe_fixture,
            fall: FallState::default(),
            fall_buf: None,
            fall_cap: 0,
            bgl_a,
            bgl_post,
            bgl_chrome,
            bind_a: None,
            bind_chrome: None,
            sampler,
            globals_a,
            last_globals: [u32::MAX; 16],
            post_buf,
            last_post: Vec::new(),
            lit_light: None,
            last_chrome: Vec::new(),
            belt: wgpu::util::StagingBelt::new(gpu.device.clone(), BELT_CHUNK),
            patched: 0,
            mask_tex,
            color_tex,
            glyphs: GlyphCache::new(text),
            panes: vec![primary],
            targets: None,
            ink: None,
            bind_post: None,
            images,
            img_dummy,
            fig_dummy,
            figs,
            picture: None,
            picture_dummy,
            picture_sampler,
            fig_gen: 0,
            chrome_buf,
            chrome_cap,
            chrome_words: Vec::new(),
            chrome_runs: Vec::new(),
            chrome_over: usize::MAX,
            glass: Glass::default(),
            look: None,
            selection_colour: None,
            selection_inverted: false,
            beam: None,
            cursor_colour: None,
            timestamps,
        }
    }

    /// Cell metrics of the active font.
    #[must_use]
    pub fn cell_metrics(&self) -> CellMetrics {
        self.glyphs.metrics()
    }

    /// Family of the active grid font.
    #[must_use]
    pub fn font_family(&self) -> &str {
        self.glyphs.text.family()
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
        let (lh, ls) = self.glyphs.text.spacing();
        let ligatures = self.glyphs.text.ligatures();
        let mut text = TextSystem::new(font, size_pt, scale)?;
        text.set_ligatures(ligatures);
        text.set_spacing(lh, ls)?;
        self.glyphs.set_text(text);
        self.mark_all_a();
        Ok(())
    }

    /// Changes the font size or backing scale (`HiDPI` change) without reloading fonts; the
    /// atlases are rebuilt at the new size on the next [`Renderer::prepare`].
    ///
    /// # Errors
    /// When the grid font cannot be shaped at the new size.
    pub fn set_font_size(&mut self, size_pt: f32, scale: f32) -> Result<(), RenderError> {
        self.glyphs.text_mut().set_size(size_pt, scale)?;
        self.glyphs.clear();
        self.mark_all_a();
        Ok(())
    }

    /// `font.line_height` (0.8..3, multiple of the font size) and `font.letter_spacing`
    /// (points, -2..10, added to the cell width). The cell metrics change when they differ
    /// from the current ones: read [`Renderer::cell_metrics`] and lay the panes out again
    /// ([`Geometry::for_pane`]); the atlas is rebuilt on the next frame.
    ///
    /// # Errors
    /// When the grid font cannot be measured at the new spacing.
    pub fn set_cell_spacing(
        &mut self,
        line_height: f32,
        letter_spacing_pt: f32,
    ) -> Result<(), RenderError> {
        let before = self.glyphs.text.spacing();
        self.glyphs
            .text_mut()
            .set_spacing(line_height, letter_spacing_pt)?;
        if self.glyphs.text.spacing() != before {
            self.glyphs.clear();
            self.mark_all_a();
        }
        Ok(())
    }

    /// `font.ligatures`: runs of symbol cells are shaped across cells (off by default,
    /// SPEC 3.7). Rebuilds every row when it changes.
    pub fn set_ligatures(&mut self, on: bool) {
        if self.glyphs.text_mut().set_ligatures(on) {
            self.glyphs.clear();
            self.mark_all_a();
        }
    }

    /// Sets the weight of normal text and an extra emboldening in points (1x pixels);
    /// re-rasterises every glyph.
    pub fn set_font_weight(&mut self, weight: crate::text::FontWeight, embolden_pt: f32) {
        if self.glyphs.text.weight() != (weight, embolden_pt.clamp(0.0, 1.0)) {
            self.glyphs.text_mut().set_weight(weight, embolden_pt);
            self.glyphs.clear();
            self.mark_all_a();
        }
    }

    /// Clears the atlas and rebuilds every row.
    pub fn invalidate_glyphs(&mut self) {
        self.glyphs.clear();
        self.mark_all_a();
    }

    fn mark_all_a(&mut self) {
        for p in &mut self.panes {
            p.a_dirty = true;
        }
    }

    /// Output format.
    #[must_use]
    pub fn output_format(&self) -> wgpu::TextureFormat {
        self.output_format
    }

    // ---- wanderer (FR-WAN-6) and marks (FR-MARK-5) -----------------------------------------

    /// Uploads the wanderer's bitmap (premultiplied RGBA8, `size` px, row-major) for `pane`, its
    /// box origin in window device px, into region 0 of the figure atlas. Only `dirty`
    /// (`[x0, y0, x1, y1)` in bitmap px, the part that changed since the last call; `None`:
    /// nothing) is copied; the atlas is created on the first call of an appearance (then the
    /// whole bitmap is uploaded) and when the size changes, and lives until
    /// [`Renderer::wanderer_release`] (and no mark is alive).
    pub fn set_wanderer(
        &mut self,
        pane: PaneId,
        origin: [i32; 2],
        size: [u32; 2],
        rgba: &[u8],
        dirty: Option<[u32; 4]>,
    ) {
        let scale = self.glyphs.metrics().scale;
        self.figs
            .set_wanderer(scale, pane, origin, size, rgba, dirty);
    }

    /// A frame of a visitor (FR-VIS-7): drawn by the stroke layer in the next frame, above the
    /// paper of its pane and below the ink; until [`Renderer::wanderer_release`].
    pub fn set_visitor(&mut self, v: crate::stroke::VisitorDraw) {
        let scale = self.glyphs.metrics().scale;
        self.figs.set_visitor(scale, v);
    }

    /// Drops the wanderer's region (the appearance ended): pass B composites it no more, and
    /// the atlas goes with it when no mark is alive.
    pub fn wanderer_release(&mut self) {
        self.figs.release_wanderer();
    }

    /// The wanderer's region is in use.
    #[must_use]
    pub fn wanderer_live(&self) -> bool {
        self.figs.wanderer_live()
    }

    /// Sets the figures to draw with the stroke layer (FR-MARK-5): the complete list of this
    /// frame, an empty list ends every figure and releases the atlas. A figure's slot is
    /// rendered only when its `version` changed; `fade` and `colour` only change the composite.
    /// Contract: at most seven figures besides the wanderer (one per pane, the last draw of a pane
    /// counts); the extra ones draw nothing (debug assertion). The passes go into the next [`Renderer::render_scene`]'s encoder.
    pub fn set_figures(&mut self, figures: &[FigureDraw]) {
        self.figs.set_figures(figures);
    }

    /// Sets the AI status actors to draw (docs/specs/ai-motion.md section 4): the complete list of
    /// this frame, at most [`stroke::ACTOR_SLOTS`], one per pane. An actor's pixels are uploaded
    /// only when its `version` changed.
    pub fn set_actors(&mut self, actors: &[ActorDraw]) {
        self.figs.set_actors(actors);
    }

    /// The figure atlas and its layout (tests, previews), while a figure is alive.
    #[must_use]
    pub fn figure_atlas(&self) -> Option<&stroke::Atlas> {
        self.figs.atlas()
    }

    /// The figures (tests).
    #[must_use]
    pub fn figures(&self) -> &Figures {
        &self.figs
    }

    /// Times the stroke passes of the frames that draw a mark (benchmarks; needs
    /// `TIMESTAMP_QUERY`), read with [`Renderer::stroke_gpu_ns`].
    pub fn time_stroke_passes(&mut self) {
        self.figs.time_stroke_passes();
    }

    /// Blocks until the GPU is idle and returns the nanoseconds the stroke passes of the last
    /// frame that drew a mark took.
    #[must_use]
    pub fn stroke_gpu_ns(&self) -> Option<f64> {
        self.figs.layer()?.read_gpu_ns()
    }

    // ---- clear-screen letter fall (FR-FX-4) -------------------------------------------

    /// Registers a glyph of a clear snapshot for `pane`: its pass A quads are built through
    /// the shared glyph cache now. Returns a handle for [`FallItem::glyph`] (valid until
    /// [`Renderer::fall_release`]; the caller may use the top 32 bits for its own tags).
    pub fn fall_register(&mut self, pane: PaneId, glyph: FallGlyph) -> u64 {
        let look = self
            .panes
            .iter()
            .find(|p| p.id == pane)
            .and_then(|p| Some((p.content.look()?, p.content.mode())));
        self.fall.register(&mut self.glyphs, pane, look, glyph)
    }

    /// Sets the glyphs drawn from the next frame on (an empty list ends the layer). Pass A is
    /// never re-rendered for it.
    pub fn set_fall(&mut self, items: &[FallItem]) {
        self.fall.items.clear();
        self.fall.items.extend_from_slice(items);
        // Glyphs of finished or evicted triggers are no longer referenced: free them now.
        self.fall.retain_items();
        if items.is_empty() {
            self.fall_release();
        } else {
            self.glyphs.pinned = self.fall.layers();
        }
    }

    /// Drops every registered glyph and item and the instance buffer (the falls ended).
    pub fn fall_release(&mut self) {
        self.fall.release();
        self.glyphs.pinned = (Vec::new(), Vec::new());
        self.fall_buf = None;
        self.fall_cap = 0;
    }

    /// Registered falling glyphs and an estimate of their heap size in bytes (FR-FX-8).
    #[must_use]
    pub fn fall_stats(&self) -> (usize, usize) {
        self.fall.stats()
    }

    /// Items are set for the next frame.
    #[must_use]
    pub fn fall_live(&self) -> bool {
        self.fall.live()
    }

    /// Number of times the glyph atlases were rebuilt from scratch (font, size, scale or style
    /// change): the live falls end when it changes (FR-FX-9).
    #[must_use]
    pub fn glyph_rebuilds(&self) -> u64 {
        self.glyphs.rebuilds
    }

    /// `true` once after a rebuild pushed atlas pages out from under the live glyphs; the
    /// renderer already dropped them and the caller ends its falls.
    pub fn take_fall_dropped(&mut self) -> bool {
        std::mem::take(&mut self.fall.dropped)
    }

    // ---- panes -------------------------------------------------------------------------

    /// Adds a pane (or returns the existing one) and gives it the current look and colours.
    pub fn add_pane(&mut self, id: PaneId) -> &mut Content {
        if let Some(i) = self.panes.iter().position(|p| p.id == id) {
            return &mut self.panes[i].content;
        }
        let mut pane = Pane::new(&self.device, id);
        if let Some((eff, mode)) = &self.look {
            pane.content.set_look(eff, *mode);
        }
        pane.content.set_selection_colour(self.selection_colour);
        pane.content.set_cursor_colour(self.cursor_colour);
        self.panes.push(pane);
        let last = self.panes.len() - 1;
        &mut self.panes[last].content
    }

    /// Drops a pane and its buffers. The primary pane stays (it only loses its content).
    pub fn remove_pane(&mut self, id: PaneId) {
        if id == PaneId::PRIMARY {
            return;
        }
        self.panes.retain(|p| p.id != id);
        self.bind_post = None;
    }

    /// The content of a pane (rows, cursor, marks, selection, preedit).
    pub fn pane_mut(&mut self, id: PaneId) -> Option<&mut Content> {
        self.panes
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut p.content)
    }

    /// The content of a pane, read only.
    #[must_use]
    pub fn pane(&self, id: PaneId) -> Option<&Content> {
        self.panes.iter().find(|p| p.id == id).map(|p| &p.content)
    }

    /// Ids of every pane the renderer holds.
    #[must_use]
    pub fn pane_ids(&self) -> Vec<PaneId> {
        self.panes.iter().map(|p| p.id).collect()
    }

    #[cfg(feature = "single-pane")]
    fn primary_mut(&mut self) -> &mut Content {
        self.add_pane(PaneId::PRIMARY)
    }

    /// Sets the window geometry of the primary pane (rows are added or dropped; everything
    /// is rebuilt on change).
    #[cfg(feature = "single-pane")]
    pub fn set_layout(&mut self, geo: &Geometry) {
        self.primary_mut().set_layout(geo);
    }

    /// Sets the look and colour mode of every pane (everything is rebuilt on change).
    pub fn set_look(&mut self, eff: &EffectiveLook, mode: ColorMode) {
        self.look = Some((*eff, mode));
        for p in &mut self.panes {
            p.content.set_look(eff, mode);
        }
    }

    /// The picture of the ready-made theme (`EffectiveLook::picture`), blurred by
    /// `background.blur`; `None` draws the theme's plain paper. The caller sets it when the
    /// theme or the blur changes: blurring takes tens of milliseconds.
    pub fn set_picture(&mut self, picture: Option<(&Picture, f32)>) {
        self.picture = picture.map(|(p, blur)| PictureTex::new(&self.device, &self.queue, p, blur));
        self.bind_post = None;
    }

    /// The window is broken as in `frame` (docs/specs/break-glass.md); `None`: it is whole, and the
    /// textures of the break are given back.
    pub fn set_glass(&mut self, frame: Option<glass::Frame>) {
        self.glass.set(frame);
    }

    /// `colors.selection`: sRGB `0xRRGGBB` of the selection highlighter in every pane
    /// (`None` = the SPEC 3.9 highlighter).
    pub fn set_selection_colour(&mut self, srgb: Option<u32>) {
        self.selection_colour = srgb;
        for p in &mut self.panes {
            p.content.set_selection_colour(srgb);
        }
    }

    /// `colors.selection` as last set: `None` when the selection is drawn as reverse video of
    /// the cells instead of the highlighter wash (SPEC 3.9).
    #[must_use]
    pub fn selection_colour(&self) -> Option<u32> {
        self.selection_colour
    }

    /// Whether the selected cells are drawn in reverse video by the rows (D338): the selection
    /// spans then add no highlighter colour, and pass B only moves the selected cells lighter
    /// or darker (hue kept) until they read against the paper around them.
    pub fn set_selection_inverted(&mut self, on: bool) {
        self.selection_inverted = on;
    }

    /// The lamp game's or the pointing lamp's beam (`docs/specs/lamp-game.md`,
    /// `docs/specs/lamp-points.md`): pass B lights the sheets with the
    /// bottom cone narrowed and turned by it; `None` restores the lamp's own cone. The look,
    /// the config and the ink-state map are not touched.
    pub fn set_beam(&mut self, beam: Option<crate::model::lamp::Beam>) {
        self.beam = beam;
    }

    /// `colors.cursor`: sRGB `0xRRGGBB` of the cursor shape in every pane (`None` = ink).
    pub fn set_cursor_colour(&mut self, srgb: Option<u32>) {
        self.cursor_colour = srgb;
        for p in &mut self.panes {
            p.content.set_cursor_colour(srgb);
        }
    }

    /// A row of the primary pane to overwrite; marks it damaged so only it is rebuilt.
    #[cfg(feature = "single-pane")]
    pub fn row_mut(&mut self, row: usize) -> Option<&mut GridRow> {
        self.primary_mut().row_mut(row)
    }

    /// The row of the primary pane as last set.
    #[must_use]
    #[cfg(feature = "single-pane")]
    pub fn row(&self, row: usize) -> Option<&GridRow> {
        self.pane(PaneId::PRIMARY)?.row(row)
    }

    /// Sets the cursor of the primary pane (`None` = hidden).
    #[cfg(feature = "single-pane")]
    pub fn set_cursor(&mut self, cursor: Option<GridCursor>) {
        self.primary_mut().set_cursor(cursor);
    }

    /// Sets search-match and link marks of the primary pane (SPEC 3.9, FR-LNK-1).
    #[cfg(feature = "single-pane")]
    pub fn set_marks(&mut self, marks: &[crate::content::Mark]) {
        self.primary_mut().set_marks(marks);
    }

    /// Sets the selected spans `(row, first column, last column)` of the primary pane
    /// (SPEC 3.9 highlighter).
    #[cfg(feature = "single-pane")]
    pub fn set_selection(&mut self, spans: &[(u32, u32, u32)]) {
        self.primary_mut().set_selection(spans);
    }

    /// Pane repaints so far that took the overlay-only path (D132).
    #[must_use]
    pub fn patched_frames(&self) -> u64 {
        self.patched
    }

    /// True when content changed since the last frame (a frame must be rendered).
    #[must_use]
    pub fn needs_frame(&self) -> bool {
        self.needs_frame_in(None)
    }

    /// [`needs_frame`](Self::needs_frame) for the panes of `only` (`None`: every pane). A pane
    /// that is not drawn (another tab, hidden by zoom) is never prepared or painted, so its
    /// dirty flags stay set; counting it would make every idle flicker tick draw a frame.
    #[must_use]
    pub fn needs_frame_in(&self, only: Option<&[PaneId]>) -> bool {
        self.panes
            .iter()
            .filter(|p| only.is_none_or(|ids| ids.contains(&p.id)))
            .any(|p| {
                p.a_dirty
                    || p.upload
                    || p.overlay_upload
                    || p.patch.is_some()
                    || p.content.needs_prepare_with(&self.glyphs)
            })
    }

    /// Caps the bytes of image textures kept (default [`crate::images::CACHE_CAP_BYTES`]);
    /// unreferenced ones go least recently used first.
    pub fn set_image_cache_cap(&mut self, bytes: usize) {
        self.images.set_cap(bytes);
    }

    /// Image textures uploaded so far.
    #[must_use]
    pub fn image_uploads(&self) -> u64 {
        self.images.uploads
    }

    /// `(textures, bytes)` of the image cache.
    #[must_use]
    pub fn image_cache_stats(&self) -> (usize, usize) {
        (self.images.len(), self.images.bytes())
    }

    /// Statistics of the last content rebuild (summed over the panes).
    #[must_use]
    pub fn prepare_stats(&self) -> PrepareStats {
        let mut s = PrepareStats::default();
        for p in &self.panes {
            let st = p.content.stats();
            s.rows_rebuilt += st.rows_rebuilt;
            s.instances += st.instances;
            s.atlas_overflow |= st.atlas_overflow;
        }
        s
    }

    /// Rebuilds the pass A instance lists of the primary pane from a full screen (M0
    /// prototype path): every row is replaced and rebuilt.
    #[cfg(feature = "single-pane")]
    pub fn set_content(
        &mut self,
        screen: &Screen,
        geo: &Geometry,
        eff: &EffectiveLook,
        mode: ColorMode,
    ) {
        self.set_look(eff, mode);
        let content = self.primary_mut();
        content.set_layout(geo);
        for r in 0..geo.rows {
            let Some(row) = content.row_mut(r as usize) else {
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
        content.set_cursor(c.visible.then_some(GridCursor {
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

    /// Rebuilds damaged rows and cursors of every pane, uploads instances and new glyphs.
    /// Returns `true` when pass A must be re-rendered for some pane. Called by
    /// `Renderer::render`; call it earlier to separate CPU build time from encoding.
    pub fn prepare(&mut self) -> bool {
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("prepare"),
            });
        let any = self.prepare_panes(&mut encoder, None, &Chrome::new());
        self.submit(encoder);
        any
    }

    /// Submits `encoder` and recycles the staging belt's chunks once the GPU is done with them.
    fn submit(&mut self, encoder: wgpu::CommandEncoder) {
        self.belt.finish_and_recall_on_submit(&encoder);
        self.queue.submit([encoder.finish()]);
    }

    /// Prepares the panes in `only` (all when `None`) and the chrome text glyphs; the shared
    /// atlases are synced once at the end. Pane instances built before another pane (or the
    /// chrome) evicted atlas pages are rebuilt, so every instance points at a live glyph.
    fn prepare_panes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        only: Option<&[PaneId]>,
        chrome: &Chrome,
    ) -> bool {
        let mut any = false;
        let mut settled = false;
        for _ in 0..4 {
            let (changed, stable) = self.prepare_round(only, chrome);
            any |= changed;
            if stable {
                settled = true;
                break;
            }
        }
        if !settled {
            // Evictions keep invalidating each other (more glyphs than the atlas holds across
            // the panes): start over with an empty atlas, one more round.
            self.glyphs.clear();
            any |= self.prepare_round(only, chrome).0;
        }
        {
            let panes = &self.panes;
            self.fall.refresh(&mut self.glyphs, |id| {
                let c = &panes.iter().find(|p| p.id == id)?.content;
                Some((*c.look()?, c.mode()))
            });
        }
        for pane in &mut self.panes {
            if pane.upload {
                pane.write_instances(&self.device, &mut self.belt, encoder);
            }
            if pane.overlay_upload {
                pane.write_overlay(&self.device, &mut self.belt, encoder);
            }
        }
        let grew_mask = sync_atlas(
            &self.device,
            &self.queue,
            &mut self.glyphs.mask,
            &mut self.mask_tex,
            "atlas_mask",
        );
        let grew_color = sync_atlas(
            &self.device,
            &self.queue,
            &mut self.glyphs.color,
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
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.post_buf.as_entire_binding(),
                    },
                ],
            }));
            self.bind_chrome = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("chrome"),
                layout: &self.bgl_chrome,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&self.mask_tex.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
        }
        any
    }

    /// One round of content preparation for the panes in `only` plus the chrome layout.
    /// Returns `(some pane was rebuilt, no eviction invalidated anything meanwhile)`.
    fn prepare_round(&mut self, only: Option<&[PaneId]>, chrome: &Chrome) -> (bool, bool) {
        let mut any = false;
        for pane in &mut self.panes {
            if only.is_some_and(|ids| !ids.contains(&pane.id)) {
                continue;
            }
            if pane.content.prepare(&mut self.glyphs) {
                pane.overlay_upload = true;
                if pane.content.rows_changed {
                    pane.upload = true;
                    pane.a_dirty = true;
                    pane.patch = None;
                    any = true;
                } else if !pane.a_dirty
                    && let Some(r) = pane.content.overlay_region
                {
                    // Only the overlay changed (cursor blink, selection): repaint its box.
                    pane.patch = Some(match pane.patch {
                        Some(o) => [
                            o[0].min(r[0]),
                            o[1].min(r[1]),
                            o[2].max(r[2]),
                            o[3].max(r[3]),
                        ],
                        None => r,
                    });
                    any = true;
                }
            }
        }
        let epoch = self.glyphs.epoch;
        self.layout_chrome(chrome);
        let stale = self.panes.iter().any(|p| {
            only.is_none_or(|ids| ids.contains(&p.id)) && p.content.needs_prepare_with(&self.glyphs)
        });
        (any, !stale && epoch == self.glyphs.epoch)
    }

    /// Pass A globals: target size, ink style, scale (identical for every pane).
    fn write_globals(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        window: (u32, u32),
        scale: f32,
        eff: &EffectiveLook,
    ) {
        let p = eff.style.params();
        let globals = [
            window.0 as f32,
            window.1 as f32,
            1.0 / ATLAS_SIZE as f32,
            // `ink.lit_clean`: the bleed pass A blurs the shadowed glyphs by (px).
            if eff.lit_clean { p.bleed_px } else { 0.0 },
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
            1.4 * scale,
            f32::from(u8::from(eff.lit_clean)),
        ];
        let bits = globals.map(f32::to_bits);
        if bits != self.last_globals {
            belt_bytes(
                &mut self.belt,
                encoder,
                &self.globals_a,
                &f32s_to_bytes(&globals),
            );
            self.last_globals = bits;
        }
    }

    /// Lays the chrome out as instance words (16 `f32` each) in `chrome_words`; returns the
    /// instance count. Text glyphs are rasterised into the shared coverage atlas.
    #[allow(
        clippy::too_many_lines,
        reason = "one pass over the chrome items: rects, glyphs and clip runs"
    )]
    fn layout_chrome(&mut self, chrome: &Chrome) -> usize {
        self.chrome_words.clear();
        self.chrome_runs.clear();
        self.chrome_over = usize::MAX;
        let mut run_start = 0_u32;
        let mut clip: Option<[f32; 4]> = None;
        let m = self.glyphs.text.metrics();
        let style = InkStyle::Clean;
        for item in &chrome.items {
            match item {
                ChromeItem::Clip(rect) => {
                    let count = (self.chrome_words.len() / CHROME_WORDS) as u32;
                    if count > run_start {
                        self.chrome_runs.push((run_start..count, clip));
                    }
                    run_start = count;
                    clip = rect.map(|r| [r.x0, r.y0, r.x1, r.y1]);
                }
                ChromeItem::Over => {
                    let count = (self.chrome_words.len() / CHROME_WORDS) as u32;
                    if count > run_start {
                        self.chrome_runs.push((run_start..count, clip));
                    }
                    run_start = count;
                    self.chrome_over = self.chrome_runs.len();
                }
                ChromeItem::Rect(r) => {
                    self.chrome_words.extend_from_slice(&[
                        r.rect.x0,
                        r.rect.y0,
                        r.rect.w(),
                        r.rect.h(),
                        // uv slot of rectangles: the light floor (background luminance, ratio).
                        r.floor.map_or(0.0, |f| f.bg_luminance),
                        r.floor.map_or(0.0, |f| f.ratio),
                        0.0,
                        0.0,
                        r.colour[0],
                        r.colour[1],
                        r.colour[2],
                        r.colour[3],
                        0.0,
                        if r.lit {
                            1.0
                        } else if r.shade {
                            2.0
                        } else {
                            0.0
                        },
                        r.radius,
                        0.0,
                    ]);
                }
                ChromeItem::Text(t) => {
                    let limit = t.max_cols.unwrap_or(usize::MAX);
                    let chars: Vec<char> = t.text.chars().collect();
                    let n = chars.len().min(limit);
                    for (i, &ch0) in chars.iter().take(n).enumerate() {
                        let ch = if chars.len() > limit && i + 1 == n {
                            '\u{2026}'
                        } else {
                            ch0
                        };
                        if ch == ' ' {
                            continue;
                        }
                        let shaped = self.glyphs.text.shape_cell(ch, &[], t.bold, false, false);
                        for pg in shaped.iter() {
                            let (ix, sub) = TextSystem::subpixel(pg.x);
                            let raster = self.glyphs.text.raster_key(pg, sub);
                            let key = GlyphKey::Font {
                                raster,
                                style: style.index(),
                            };
                            let entry = if let Some(e) = self.glyphs.mask.get(&key) {
                                e
                            } else {
                                match self.glyphs.text.rasterize(
                                    &raster,
                                    style.params().bleed_px,
                                    false,
                                ) {
                                    Some(img) if !img.color => {
                                        self.glyphs.mask.insert(key, img.bitmap)
                                    }
                                    _ => {
                                        self.glyphs.mask.insert_blank(key);
                                        None
                                    }
                                }
                            };
                            let Some(e) = entry else { continue };
                            let ax = t.x + i as f32 * m.cell_w as f32 + ix as f32;
                            let ay = t.y + m.baseline + pg.y.round();
                            self.chrome_words.extend_from_slice(&[
                                ax + e.left as f32,
                                ay + e.top as f32,
                                e.w as f32,
                                e.h as f32,
                                e.x as f32,
                                e.y as f32,
                                (e.x + e.w) as f32,
                                (e.y + e.h) as f32,
                                t.colour[0],
                                t.colour[1],
                                t.colour[2],
                                t.colour[3],
                                1.0,
                                if t.lit { 1.0 } else { 0.0 },
                                0.0,
                                e.layer as f32,
                            ]);
                        }
                    }
                }
            }
        }
        let count = (self.chrome_words.len() / CHROME_WORDS) as u32;
        if count > run_start {
            self.chrome_runs.push((run_start..count, clip));
        }
        self.chrome_words.len() / CHROME_WORDS
    }

    /// Uploads the ink-state map of the primary pane (one byte per cell).
    #[cfg(feature = "single-pane")]
    pub fn upload_ink_map(&mut self, map: &InkStateMap) {
        self.upload_pane_ink_map(PaneId::PRIMARY, map);
    }

    /// Uploads the ink-state map of a pane (one byte per cell). The map is placed in the
    /// shared texture at the next frame; a map whose size differs from the pane's grid is
    /// ignored until the pane's map is recomputed for the new layout.
    pub fn upload_pane_ink_map(&mut self, id: PaneId, map: &InkStateMap) {
        let Some(pane) = self.panes.iter_mut().find(|p| p.id == id) else {
            return;
        };
        pane.ink_bytes.clear();
        pane.ink_bytes.extend_from_slice(map.bytes());
        pane.ink_dims = (map.cols(), map.rows());
        pane.ink_dirty = true;
    }

    /// Stacks the maps of the visible panes in one texture and writes the changed ones.
    /// Returns the row offset of each pane in `panes` order.
    /// The text masks beside them are written only while `masked` (a picture or the halftone).
    fn sync_ink(&mut self, panes: &[PaneFrame], masked: bool) -> Vec<u32> {
        let layout: Vec<(PaneId, u32, u32)> = panes
            .iter()
            .map(|p| (p.id, p.geo.cols.max(1), p.geo.rows.max(1)))
            .collect();
        let (cols, rows) = ink_dims(&layout);
        let recreate = self
            .ink
            .as_ref()
            .is_none_or(|m| m.cols != cols || m.rows != rows || m.layout != layout);
        let mut offsets = Vec::with_capacity(panes.len());
        let mut off = 0;
        for l in &layout {
            offsets.push(off);
            off += l.2;
        }
        if recreate {
            let make = |label| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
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
                })
            };
            let (tex, mask) = (make("ink_state"), make("text_mask"));
            self.ink = Some(InkAtlas {
                cols,
                rows,
                view: tex.create_view(&wgpu::TextureViewDescriptor::default()),
                tex,
                mask_view: mask.create_view(&wgpu::TextureViewDescriptor::default()),
                mask,
                layout: layout.clone(),
            });
            self.bind_post = None;
        }
        if let Some(atlas) = &self.ink {
            for (pf, off) in panes.iter().zip(&offsets) {
                let Some(pane) = self.panes.iter_mut().find(|p| p.id == pf.id) else {
                    continue;
                };
                let (c, r) = (pf.geo.cols.max(1), pf.geo.rows.max(1));
                let write = |texture: &wgpu::Texture, cells: &[u8]| {
                    if cells.len() as u32 != c * r {
                        return;
                    }
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: 0,
                                y: *off,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        cells,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(c),
                            rows_per_image: Some(r),
                        },
                        wgpu::Extent3d {
                            width: c,
                            height: r,
                            depth_or_array_layers: 1,
                        },
                    );
                };
                // A mask not written now stays dirty until it is needed.
                pane.content.mask_dirty |= recreate;
                if masked && pane.content.mask_dirty {
                    pane.content.mask_dirty = false;
                    write(&atlas.mask, &pane.content.text_mask());
                }
                if !(recreate || pane.ink_dirty) {
                    continue;
                }
                pane.ink_dirty = false;
                if pane.ink_dims == (c, r) {
                    write(&atlas.tex, &pane.ink_bytes);
                }
            }
        }
        offsets
    }

    fn layer_view(
        &self,
        label: &str,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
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
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn ensure_targets(&mut self, w: u32, h: u32) {
        if self.targets.as_ref().is_some_and(|t| t.w == w && t.h == h) {
            return;
        }
        self.targets = Some(Targets {
            w,
            h,
            wash: self.layer_view("pass_a_wash", w, h, LAYER_FORMAT),
            ink: self.layer_view("pass_a_ink", w, h, LAYER_FORMAT),
            img: [None, None],
        });
        self.bind_post = None;
        self.mark_all_a();
    }

    /// Creates each image layer while some drawn pane holds placements for it and drops it
    /// when none does (pass B then reads a 1 x 1 stand-in and skips the layer).
    fn ensure_image_layers(&mut self, want: [bool; 2]) {
        let Some(t) = &self.targets else { return };
        if (0..2).all(|i| want[i] == t.img[i].is_some()) {
            return;
        }
        let (w, h) = (t.w, t.h);
        let mut views: [Option<wgpu::TextureView>; 2] = [None, None];
        for (i, v) in views.iter_mut().enumerate() {
            if want[i] {
                let label = ["pass_a_image_below", "pass_a_image_above"][i];
                *v = Some(self.layer_view(label, w, h, IMG_FORMAT));
            }
        }
        if let Some(t) = &mut self.targets {
            t.img = views;
        }
        self.bind_post = None;
        self.mark_all_a();
    }

    /// The pass B uniform block for a frame (see `shaders/pass_b.wgsl`, `struct Post`): the
    /// parameter rows, the pane table (`MAX_PANES` x 6 rows), the strike cells.
    #[allow(
        clippy::too_many_lines,
        reason = "one flat list mirroring the WGSL uniform struct row by row"
    )]
    /// `n_fall` is this frame's falling-quad count, the same value that gates the fall pass, so the
    /// fixture is lifted above the glyphs exactly when glyphs are drawn.
    fn post_uniforms(
        &self,
        f: &SceneParams,
        panes: &[PaneFrame],
        ink_off: &[u32],
        n_fall: usize,
    ) -> Vec<f32> {
        let geo = &panes[0].geo;
        let eff = &f.eff;
        let field = match self.beam {
            Some(b) => LampField::new(geo, eff).with_beam(b),
            None => LampField::new(geo, eff),
        };
        let m = self.glyphs.metrics();
        let (d1, d2, r) = boxdraw::guide_dots(m.cell_w, m.cell_h, m.baseline, geo.scale);
        let (dots_on, dots) = match f.guide_dots {
            Some((id, c, rr)) => match panes.iter().find(|p| p.id == id) {
                Some(p) => {
                    let x = p.geo.grid_x + c as f32 * p.geo.cell_w;
                    let y = p.geo.grid_y + rr as f32 * p.geo.cell_h;
                    (1.0, [x + d1[0], y + d1[1], x + d2[0], y + d2[1]])
                }
                None => (0.0, [-100.0; 4]),
            },
            None => (0.0, [-100.0; 4]),
        };
        let amber: Rgb = hex(eff.ready.map_or(AMBER, |t| t.dots));
        let pa = f.light.a;
        let pb = f.light.b;
        // The fixture sits at the origin of the pose the light mostly shows.
        let fixture = if f.light.mix < 0.5 {
            pa.origin
        } else {
            pb.origin
        };
        // The pane whose bottom padding holds the fixture (resting): the one at that height
        // containing its x, else the nearest in x. A carried fixture has none.
        let holder = panes
            .iter()
            .filter(|p| (fixture[1] - p.geo.fixture_y()).abs() < 0.5)
            .min_by(|a, b| {
                let dx = |p: &PaneFrame| {
                    (p.geo.sheet.x0 - fixture[0])
                        .max(fixture[0] - p.geo.sheet.x1)
                        .max(0.0)
                };
                dx(a).total_cmp(&dx(b))
            });
        let any_desk = panes.iter().any(|p| p.geo.faces_desk().iter().any(|&d| d));
        let (clip_y, clip_x) = match holder {
            Some(p) => {
                let faces = p.geo.faces_desk();
                (
                    [p.geo.sheet.y1 - p.geo.pad_bottom, p.geo.sheet.y1],
                    [
                        if faces[0] { p.geo.sheet.x0 } else { -1.0e6 },
                        if faces[2] { p.geo.sheet.x1 } else { 1.0e6 },
                    ],
                )
            }
            None => ([0.0, geo.window_h as f32], [-1.0e6, 1.0e6]),
        };
        let mut u = vec![
            geo.window_w as f32,
            geo.window_h as f32,
            geo.scale,
            f.time,
            // hdr: pane count, darker paper edge on desk-facing sides (px), 1 / atlas size, image layers (bit mask).
            panes.len().min(MAX_PANES) as f32,
            if any_desk { 1.0 } else { 0.0 },
            1.0 / ATLAS_SIZE as f32,
            // hdr.w: image layers present, bit 0 below the text, bit 1 above it.
            self.targets.as_ref().map_or(0.0, |t| {
                f32::from(u8::from(t.img[0].is_some()) + 2 * u8::from(t.img[1].is_some()))
            }),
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
            // The bottom model needs only its source height; the fan its radii.
            if field.bottom { field.height } else { field.rx },
            if field.bottom { 0.0 } else { field.ry },
            field.half_angle,
            field.edge,
            // Bottom model: the cone's early-out bounds instead of the fan's core / band.
            if field.bottom {
                field.cos_lo
            } else {
                field.core
            },
            if field.bottom {
                field.cos_hi
            } else {
                field.band
            },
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
            field.tilt_sc[0],
            field.tilt_sc[1],
            // Night scheme flag (SPEC 2.1, D307): paper and lit chrome by `L^2`.
            if eff.night { 1.0 } else { 0.0 },
            // Bottom model (SPEC 3.3.2): on, light floor, vignette radius factor, tint (off in
            // the night scheme, which keeps the greys neutral; SPEC 1.1).
            if eff.bottom { 1.0 } else { 0.0 },
            field.floor,
            field.vignette_r,
            if eff.bottom && !eff.night { 1.0 } else { 0.0 },
            // Fixture (SPEC 3.3.3): centre, font size px, drawn.
            fixture[0],
            fixture[1],
            geo.font_px,
            if eff.bottom { 1.0 } else { 0.0 },
            // Glow clip: the bottom padding of the pane holding the fixture while it rests
            // there, the whole window while it is carried (SPEC 3.3.3); desk visible;
            // flicker multiplier.
            clip_y[0],
            clip_y[1],
            if any_desk { 1.0 } else { 0.0 },
            f.flicker,
            clip_x[0],
            clip_x[1],
            // The fixture is drawn above the falling glyphs while any fall.
            if n_fall > 0 { 1.0 } else { 0.0 },
            self.beam.map_or(0.0, |b| b.fixture),
        ];
        // Selection highlighter (D338): colour (linear) and its mix with the paper; no mix
        // when the rows draw the selected cells in reverse video.
        let sel = crate::content::selection_rgb(self.selection_colour, eff.night);
        let mix = if self.selection_inverted {
            0.0
        } else {
            crate::content::SELECTION_MIX
        };
        u.extend_from_slice(&[sel[0], sel[1], sel[2], mix]);
        // The ready-made theme: the right light and the effect, the fixture body and the kind.
        let right = eff.light_right.unwrap_or(eff.light_colour);
        let body = eff.ready.map_or([0.0; 3], |t| hex(t.body));
        let kind = match (eff.ready, eff.light_right) {
            (None, _) => 0.0,
            (Some(_), None) => 1.0,
            (Some(_), Some(_)) => 2.0,
        };
        u.extend_from_slice(&[right[0], right[1], right[2], f32::from(eff.effect as u8)]);
        u.extend_from_slice(&[body[0], body[1], body[2], kind]);
        // The picture and `[background]`.
        let (bg, shade) = (eff.background, eff.shade);
        let uv = self
            .picture
            .as_ref()
            .map_or([0.0; 4], |p| p.uv(geo.window_w as f32, geo.window_h as f32));
        let on = f32::from(u8::from(self.draws_picture(eff)));
        u.extend_from_slice(&[on, bg.strength, bg.calm_text, shade.effect]);
        u.extend_from_slice(&uv);
        u.extend_from_slice(&[shade.sheet, shade.chrome, shade.from, shade.to]);
        // Figures (FR-MARK-5): the wanderer's box and the marks, then their count.
        let (boxes, count) = self.figs.boxes();
        for b in boxes {
            u.extend_from_slice(&b.words());
        }
        u.extend_from_slice(&[f32::from_bits(count), 0.0, 0.0, 0.0]);
        let radius = CORNER_RADIUS_PT * geo.scale;
        for i in 0..MAX_PANES {
            let Some(p) = panes.get(i) else {
                u.extend_from_slice(&[0.0; 24]);
                continue;
            };
            let g = &p.geo;
            let [l, t, rt, b] = g.faces_desk();
            let rad = |a: bool, c: bool| if a && c { radius } else { 0.0 };
            u.extend_from_slice(&[
                g.sheet.x0,
                g.sheet.y0,
                g.sheet.x1,
                g.sheet.y1,
                g.grid_x,
                g.grid_y,
                g.cell_w,
                g.cell_h,
                g.cols as f32,
                g.rows as f32,
                ink_off.get(i).copied().unwrap_or(0) as f32,
                p.id.0 as f32,
                rad(l, t),
                rad(t, rt),
                rad(rt, b),
                rad(b, l),
                f32::from(u8::from(l)),
                f32::from(u8::from(t)),
                f32::from(u8::from(rt)),
                f32::from(u8::from(b)),
                p.dim,
                0.0,
                0.0,
                0.0,
            ]);
        }
        for i in 0..MAX_STRIKES {
            u.extend_from_slice(&f.strikes.get(i));
        }
        u
    }

    fn draws_picture(&self, eff: &EffectiveLook) -> bool {
        eff.picture && self.picture.is_some()
    }

    /// Marks pass A of every pane for re-render (content unchanged, e.g. forced full redraw
    /// for timing).
    pub fn force_pass_a(&mut self) {
        self.mark_all_a();
    }

    /// Renders one frame of the primary pane into `view` (size `geo.window_w` x
    /// `geo.window_h`). Pass A runs only when content changed; a lamp-only change re-runs
    /// pass B alone. Shorthand for [`Renderer::render_scene`] with one pane and no chrome.
    #[cfg(feature = "single-pane")]
    pub fn render(&mut self, view: &wgpu::TextureView, f: &FrameParams) -> FrameTiming {
        let pane = PaneFrame {
            id: PaneId::PRIMARY,
            geo: f.geo,
            dim: 1.0,
        };
        let scene = SceneParams {
            eff: f.eff,
            light: f.light,
            flicker: f.flicker,
            dim: f.dim,
            time: f.time,
            dither: f.dither,
            guide_dots: f.guide_dots.map(|(c, r)| (PaneId::PRIMARY, c, r)),
            strikes: f.strikes,
        };
        self.render_scene(view, &scene, &[pane], &Chrome::new())
    }

    /// Renders one frame of the whole window into `view`: every pane of `panes` as a sheet
    /// (pass A per pane with damage, then pass B once with the window's lamp, so light
    /// crosses the dividers), then the `chrome` layer. `view` has the window's size.
    ///
    /// Panes are created on demand; their contents are addressed by id
    /// ([`Renderer::pane_mut`]). A pane's layout is set from its [`PaneFrame::geo`].
    #[allow(
        clippy::too_many_lines,
        reason = "two passes encoded in one place keep the pass order obvious"
    )]
    pub fn render_scene(
        &mut self,
        view: &wgpu::TextureView,
        scene: &SceneParams,
        panes: &[PaneFrame],
        chrome: &Chrome,
    ) -> FrameTiming {
        let t0 = Instant::now();
        let panes_dropped = panes.len().saturating_sub(MAX_PANES);
        let panes = &panes[..panes.len().min(MAX_PANES)];
        let Some(first) = panes.first() else {
            return FrameTiming::default();
        };
        let (win_w, win_h) = (first.geo.window_w, first.geo.window_h);
        let ids: Vec<PaneId> = panes.iter().map(|p| p.id).collect();
        for pf in panes {
            self.add_pane(pf.id).set_layout(&pf.geo);
        }
        // One encoder per frame: the belt's buffer copies, pass A and pass B.
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        self.write_globals(&mut encoder, (win_w, win_h), first.geo.scale, &scene.eff);
        self.prepare_panes(&mut encoder, Some(&ids), chrome);
        self.ensure_targets(win_w, win_h);
        // Figures: the marks whose pixels changed are rendered into the atlas now (same
        // encoder, before pass B), then the composite entries are known.
        self.figs.prepare(
            &mut encoder,
            self.glyphs.metrics().scale,
            (win_w, win_h),
            &|id| panes.iter().position(|p| p.id == id),
        );
        if self.fig_gen != self.figs.generation() {
            self.fig_gen = self.figs.generation();
            self.bind_post = None;
        }
        let masked = self.draws_picture(&scene.eff) || scene.eff.effect == Effect::Dots;
        let ink_off = self.sync_ink(panes, masked);
        let mut want = [false; 2];
        for p in self.panes.iter().filter(|p| ids.contains(&p.id)) {
            for im in p.content.images() {
                want[usize::from(im.z >= 0)] = true;
            }
        }
        self.ensure_image_layers(want);
        // Unreferenced textures stay in the LRU; the first frame's uploads happen here,
        // within the per-frame budget.
        let live = live_keys(self.panes.iter().map(|p| (p.id, p.content.images())));
        self.images.begin_frame();
        self.images.retain_live(&live);
        let mut quads: Vec<PaneQuads> = Vec::new();
        if want.iter().any(|&w| w) {
            for p in &self.panes {
                if !p.a_dirty || !ids.contains(&p.id) {
                    continue;
                }
                let Some(geo) = p.content.geometry() else {
                    continue;
                };
                quads.push(self.images.add_pane(
                    &self.device,
                    &self.queue,
                    p.id,
                    geo,
                    p.content.images(),
                    want,
                ));
            }
            self.images.flush(&self.device, &self.queue);
        }
        let n_fall = self.fall.build(&ids);
        if n_fall > self.fall_cap {
            self.fall_cap = n_fall.next_power_of_two().max(256);
            self.fall_buf = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("fall"),
                size: (self.fall_cap * FALL_WORDS * 4) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if n_fall > 0
            && let Some(buf) = &self.fall_buf
        {
            belt_words(&mut self.belt, &mut encoder, buf, &[], &self.fall.words);
        }
        let n_chrome = self.chrome_words.len() / CHROME_WORDS;
        if n_chrome > self.chrome_cap {
            self.chrome_cap = n_chrome.next_power_of_two();
            self.chrome_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("chrome"),
                size: (self.chrome_cap * CHROME_WORDS * 4) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.last_chrome.clear();
        }
        if n_chrome > 0 {
            let bytes = f32s_to_bytes(&self.chrome_words);
            if bytes != self.last_chrome {
                belt_bytes(&mut self.belt, &mut encoder, &self.chrome_buf, &bytes);
                self.last_chrome = bytes;
            }
        }
        if self.targets.is_none() || self.ink.is_none() || self.bind_a.is_none() {
            // Not drawable yet: still submit, the encoder holds this frame's uploads.
            self.submit(encoder);
            return FrameTiming::default();
        }
        let (Some(targets), Some(ink), Some(bind_a)) = (&self.targets, &self.ink, &self.bind_a)
        else {
            return FrameTiming::default();
        };
        if self.bind_post.is_none() {
            self.bind_post = Some(
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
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
                            resource: wgpu::BindingResource::TextureView(&ink.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(
                                targets.img[0].as_ref().unwrap_or(&self.img_dummy),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(
                                targets.img[1].as_ref().unwrap_or(&self.img_dummy),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(
                                self.figs.view().unwrap_or(&self.fig_dummy),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::TextureView(
                                self.picture
                                    .as_ref()
                                    .map_or(&self.picture_dummy, |p| &p.sharp),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: wgpu::BindingResource::TextureView(
                                self.picture
                                    .as_ref()
                                    .map_or(&self.picture_dummy, |p| &p.calm),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::Sampler(&self.picture_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 10,
                            resource: wgpu::BindingResource::TextureView(&ink.mask_view),
                        },
                    ],
                }),
            );
        }
        // The pass B uniform goes up before pass A: `ink.lit_clean` reads the lamp from it.
        let mut uniforms = self.post_uniforms(scene, panes, &ink_off, n_fall);
        // Only the strike cells in use are uploaded (parameter rows, pane table, n cells).
        uniforms.truncate((POST_PARAM_VEC4S + POST_PANE_VEC4S + scene.strikes.len()) * 4);
        let post_bytes = f32s_to_bytes(&uniforms);
        if post_bytes != self.last_post {
            belt_bytes(&mut self.belt, &mut encoder, &self.post_buf, &post_bytes);
            self.last_post = post_bytes;
        }
        // `ink.lit_clean`: the ink depends on the light, so a moved lamp repaints pass A.
        let lit_light = scene.eff.lit_clean.then_some(scene.light);
        if lit_light.is_some() && lit_light != self.lit_light {
            for p in self.panes.iter_mut().filter(|p| ids.contains(&p.id)) {
                p.a_dirty = true;
            }
        }
        self.lit_light = lit_light;
        let ts = self.timestamps.as_ref();
        let mut timing = FrameTiming {
            panes_dropped,
            ..FrameTiming::default()
        };
        // Panes needing pass A: a full repaint (`a_dirty`), or only the box the overlay moved
        // through (`patch`, the same passes under a smaller scissor).
        // Scissors are computed up front: a pane with nothing to repaint (no geometry, an
        // empty patch box) is dropped here, so the timestamp writes below always get their
        // first and last pass.
        let mut jobs: Vec<(usize, [u32; 4], [u32; 4], bool)> = Vec::new();
        for pi in 0..self.panes.len() {
            let pane = &self.panes[pi];
            if !(pane.a_dirty || pane.patch.is_some()) || !ids.contains(&pane.id) {
                continue;
            }
            let Some(sheet) = pane.content.geometry().map(|g| g.sheet) else {
                continue;
            };
            // Scissor to the sheet: glyph jitter never reaches a neighbour's cells.
            let x = (sheet.x0.max(0.0) as u32).min(win_w.saturating_sub(1));
            let y = (sheet.y0.max(0.0) as u32).min(win_h.saturating_sub(1));
            let w = (sheet.x1.ceil() as u32).min(win_w).saturating_sub(x).max(1);
            let h = (sheet.y1.ceil() as u32).min(win_h).saturating_sub(y).max(1);
            let full = pane.a_dirty;
            // Patch: the overlay's old and new box, clipped to the sheet's scissor.
            let rect = match pane.patch.filter(|_| !full) {
                Some(b) => {
                    let x0 = (b[0].floor().max(x as f32) as u32).min(x + w);
                    let y0 = (b[1].floor().max(y as f32) as u32).min(y + h);
                    let x1 = (b[2].ceil().max(0.0) as u32).min(x + w).max(x0);
                    let y1 = (b[3].ceil().max(0.0) as u32).min(y + h).max(y0);
                    [x0, y0, x1 - x0, y1 - y0]
                }
                None => [x, y, w, h],
            };
            if rect[2] == 0 || rect[3] == 0 {
                self.panes[pi].patch = None;
                continue;
            }
            jobs.push((pi, [x, y, w, h], rect, full));
        }
        let n_passes = jobs.len() * 2;
        let mut pass_i = 0;
        for &(pi, [x, y, w, h], [sx, sy, sw, sh], full) in &jobs {
            let pane = &self.panes[pi];
            for (i, (view_a, pipe, ranges, over_ranges)) in [
                (
                    &targets.wash,
                    &self.pipe_wash,
                    pane.content.ranges[0].clone(),
                    pane.content.overlay_ranges[0].clone(),
                ),
                (
                    &targets.ink,
                    &self.pipe_ink,
                    pane.content.ranges[1].clone(),
                    pane.content.overlay_ranges[1].clone(),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                // Instance 0 is the clear quad: ranges start one later.
                let shift = |r: std::ops::Range<u32>| r.start + 1..r.end + 1;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pass_a"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: view_a,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts.filter(|_| pass_i == 0 || pass_i + 1 == n_passes).map(
                        |t| wgpu::RenderPassTimestampWrites {
                            query_set: &t.set,
                            beginning_of_pass_write_index: (pass_i == 0).then_some(0),
                            end_of_pass_write_index: (pass_i + 1 == n_passes).then_some(1),
                        },
                    ),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass_i += 1;
                pass.set_scissor_rect(sx, sy, sw, sh);
                pass.set_bind_group(0, bind_a, &[]);
                pass.set_vertex_buffer(0, pane.instances.slice(..));
                pass.set_pipeline(&self.pipe_clear);
                pass.draw(0..4, 0..1);
                // Per layer the rows' instances, then the overlay's (own buffer, no clear
                // instance): the order the cursor had when it was part of the rows.
                let knock = pane.content.ranges[2].clone();
                let over = pane.content.ranges[3].clone();
                let (over_knock, over_over) = (
                    pane.content.overlay_ranges[2].clone(),
                    pane.content.overlay_ranges[3].clone(),
                );
                let layer = |pass: &mut wgpu::RenderPass<'_>,
                             pipe: &wgpu::RenderPipeline,
                             rows: std::ops::Range<u32>,
                             overlay: std::ops::Range<u32>| {
                    if !rows.is_empty() {
                        pass.set_pipeline(pipe);
                        pass.set_vertex_buffer(0, pane.instances.slice(..));
                        pass.draw(0..4, shift(rows));
                    }
                    if !overlay.is_empty() {
                        pass.set_pipeline(pipe);
                        pass.set_vertex_buffer(0, pane.overlay.slice(..));
                        pass.draw(0..4, overlay);
                    }
                };
                layer(&mut pass, pipe, ranges, over_ranges);
                if i == 1 {
                    layer(&mut pass, &self.pipe_knockout, knock, over_knock);
                    layer(&mut pass, &self.pipe_ink, over, over_over);
                }
            }
            if !full {
                self.patched += 1;
                continue;
            }
            for (layer, view_i) in targets.img.iter().enumerate() {
                let Some(view_i) = view_i else { continue };
                let q = quads.iter().find(|q| q.pane == pane.id);
                let range = q.map(|q| [&q.below, &q.above][layer].clone());
                // Image layer: the sheet cleared, then the pane's placements in z order.
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pass_a_image"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: view_i,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_scissor_rect(x, y, w, h);
                let Some(range) = range.filter(|r| !r.is_empty()) else {
                    continue;
                };
                pass.set_bind_group(0, &self.images.bind_globals, &[]);
                pass.set_vertex_buffer(0, self.images.instances().slice(..));
                pass.set_pipeline(self.images.clear_pipeline());
                pass.draw(0..4, range.start..range.start + 1);
                pass.set_pipeline(self.images.pipeline());
                for k in range.start + 1..range.end {
                    if let Some(b) = self.images.bind_of(k as usize) {
                        pass.set_bind_group(1, b, &[]);
                        pass.draw(0..4, k..k + 1);
                    }
                }
            }
        }
        if !jobs.is_empty() {
            timing.cpu_pass_a_us = t0.elapsed().as_secs_f64() * 1e6;
        }
        for &(pi, ..) in &jobs {
            // Images over the upload budget wait for the next frame.
            if self.panes[pi].a_dirty {
                self.panes[pi].a_dirty = quads
                    .iter()
                    .any(|q| q.pane == self.panes[pi].id && q.incomplete);
            }
            self.panes[pi].patch = None;
        }
        let t1 = Instant::now();
        // A broken window is drawn into a texture, its pieces carry it to `view`.
        let page = self
            .glass
            .target(&self.device, self.output_format, (win_w, win_h));
        let over = self.chrome_over.min(self.chrome_runs.len());
        let (under, over) = self.chrome_runs.split_at(if page.is_some() {
            over
        } else {
            self.chrome_runs.len()
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pass_b"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: page.as_ref().unwrap_or(view),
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
            if n_fall > 0
                && let (Some(b), Some(a), Some(fb)) =
                    (&self.bind_post, &self.bind_a, &self.fall_buf)
            {
                // Falling glyphs: after the content composite, before the chrome, each pane's
                // glyphs under its own sheet scissor (never over a divider or the desk).
                pass.set_pipeline(&self.pipe_fall);
                pass.set_bind_group(0, b, &[]);
                pass.set_bind_group(1, a, &[]);
                pass.set_vertex_buffer(0, fb.slice(..));
                for (slot, range) in &self.fall.ranges {
                    let sheet = panes[*slot].geo.sheet;
                    let x = (sheet.x0.max(0.0) as u32).min(win_w.saturating_sub(1));
                    let y = (sheet.y0.max(0.0) as u32).min(win_h.saturating_sub(1));
                    let w = (sheet.x1.ceil() as u32).min(win_w).saturating_sub(x).max(1);
                    let h = (sheet.y1.ceil() as u32).min(win_h).saturating_sub(y).max(1);
                    pass.set_scissor_rect(x, y, w, h);
                    pass.draw(0..4, range.clone());
                }
                pass.set_scissor_rect(0, 0, win_w, win_h);
                // The lamp fixture is drawn over the letters (they land behind it).
                pass.set_pipeline(&self.pipe_fixture);
                pass.set_bind_group(0, b, &[]);
                pass.draw(0..3, 0..1);
            }
            if n_chrome > 0 {
                self.draw_chrome(&mut pass, under, (win_w, win_h));
            }
        }
        if page.is_some() {
            self.glass.draw(
                &self.device,
                &self.queue,
                &mut encoder,
                view,
                &scene.eff,
                self.encode_srgb,
            );
            if !over.is_empty() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("chrome_over"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                self.draw_chrome(&mut pass, over, (win_w, win_h));
            }
        }
        if let Some(t) = ts {
            encoder.resolve_query_set(&t.set, 0..4, &t.resolve, 0);
            encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 32);
        }
        self.belt.finish_and_recall_on_submit(&encoder);
        self.queue.submit([encoder.finish()]);
        timing.cpu_pass_b_us = t1.elapsed().as_secs_f64() * 1e6;
        timing
    }

    /// Runs of the chrome layer, each under the scissor of its clip scope.
    fn draw_chrome(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        runs: &[(std::ops::Range<u32>, Option<[f32; 4]>)],
        (win_w, win_h): (u32, u32),
    ) {
        let (Some(b), Some(c)) = (&self.bind_post, &self.bind_chrome) else {
            return;
        };
        pass.set_pipeline(&self.pipe_chrome);
        pass.set_bind_group(0, b, &[]);
        pass.set_bind_group(1, c, &[]);
        pass.set_vertex_buffer(0, self.chrome_buf.slice(..));
        for (range, clip) in runs {
            // Scissor of the clip scope, inside the window; a run whose clip is empty after
            // clamping (starts at or past the edge) draws nothing.
            let Some((x, y, w, h)) = crate::chrome::clip_scissor(
                clip.unwrap_or([0.0, 0.0, win_w as f32, win_h as f32]),
                win_w,
                win_h,
            ) else {
                continue;
            };
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..4, range.clone());
        }
        pass.set_scissor_rect(0, 0, win_w, win_h);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::PoisonError;

    /// The latch is process-wide; these tests take it in turn.
    static GATE: Mutex<()> = Mutex::new(());

    fn gate() -> std::sync::MutexGuard<'static, ()> {
        GATE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[test]
    fn a_device_loss_is_taken_once() {
        let _g = gate();
        let _ = take_device_lost();
        note_device_lost();
        assert!(take_device_lost(), "the first take reports the loss");
        assert!(!take_device_lost(), "the report is consumed");
    }

    #[test]
    fn a_repeated_loss_report_does_not_queue_a_second_one() {
        let _g = gate();
        let _ = take_device_lost();
        note_device_lost();
        note_device_lost();
        assert!(take_device_lost(), "one report");
        assert!(!take_device_lost(), "the second callback adds none");
    }
}
