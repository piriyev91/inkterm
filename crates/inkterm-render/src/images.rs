//! Inline images (SPEC 4.8, FR-IMG-4, 5.6): the render-side image list of a pane, the GPU
//! texture cache keyed by image id and generation, and the quad layout.
//!
//! The application converts the terminal snapshot's placements (`ImagePlacement`: anchored
//! to a line id) into [`RenderImage`]s positioned on the viewport grid and hands them to
//! [`crate::content::Content::set_images`]. Images are drawn into their own window-sized
//! layer of pass A (`shaders/image.wgsl`, premultiplied linear, cleared and redrawn per
//! pane with damage) and composited by pass B between the paper and the ink as
//! `paper * (1 - a) + image * lit(p)`: lit by the lamp exactly like paper, with no ink
//! perturbation, and under the text.
//!
//! z order: placements are drawn in ascending `z` (ties keep the list order) into one of two
//! layers by the sign of `z`, as in kitty: `z < 0` goes to the layer below the text, `z >= 0`
//! to a second layer drawn above the text (and its ink). Both layers are optional (allocated
//! only while a drawn pane holds such a placement) and `Rgba8UnormSrgb`. `z < -1073741824`
//! ("below cell backgrounds") is not told from `z < 0`: the below layer sits under the cell
//! background washes, so a background colour tints the image there.
//!
//! The below layer is composited into the paper albedo (so selection and search washes show
//! on image cells); the above layer after the ink. Both are lit like paper.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::model::geometry::Geometry;
use crate::window::PaneId;

/// Bytes of texture data uploaded per frame at most (a single larger image still goes up
/// alone, so it appears one frame after the budget would have been exhausted).
pub const UPLOAD_BUDGET_BYTES: usize = 8 << 20;
/// Default byte cap of the texture cache: unreferenced textures stay (least recently used
/// go first) so an image scrolled out and back in is not uploaded again.
pub const CACHE_CAP_BYTES: usize = 256 << 20;

/// One image placement of a pane, positioned on the viewport grid.
#[derive(Debug, Clone)]
pub struct RenderImage {
    /// Image id, unique per pane while the image is stored.
    pub image_id: u32,
    /// Increases when the pixels behind `image_id` are replaced.
    pub generation: u32,
    /// The whole image, RGBA8, premultiplied alpha, `width * height * 4` bytes.
    pub pixels: Arc<[u8]>,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Viewport row of the anchor cell; negative when the anchor is above the viewport
    /// (a partly scrolled-off image keeps its rows below the top edge).
    pub row: i32,
    /// Viewport column of the anchor cell (negative = left of the grid).
    pub col: i32,
    /// Shift inside the anchor cell in device pixels.
    pub offset_x: i32,
    /// Shift inside the anchor cell in device pixels.
    pub offset_y: i32,
    /// Destination width in device pixels.
    pub dest_w: u32,
    /// Destination height in device pixels.
    pub dest_h: u32,
    /// Source rectangle `x, y, w, h` in image pixels.
    pub crop: [u32; 4],
    /// Order key (see the module docs for what it can express).
    pub z: i32,
}

impl PartialEq for RenderImage {
    fn eq(&self, o: &Self) -> bool {
        self.image_id == o.image_id
            && self.generation == o.generation
            && Arc::ptr_eq(&self.pixels, &o.pixels)
            && self.width == o.width
            && self.height == o.height
            && self.row == o.row
            && self.col == o.col
            && self.offset_x == o.offset_x
            && self.offset_y == o.offset_y
            && self.dest_w == o.dest_w
            && self.dest_h == o.dest_h
            && self.crop == o.crop
            && self.z == o.z
    }
}

impl RenderImage {
    /// Pixel data is well formed and the crop lies inside the image.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let [cx, cy, cw, ch] = self.crop;
        self.width > 0
            && self.height > 0
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|n| n.checked_mul(4))
                == Some(self.pixels.len())
            && cw > 0
            && ch > 0
            && cx.checked_add(cw).is_some_and(|e| e <= self.width)
            && cy.checked_add(ch).is_some_and(|e| e <= self.height)
            && self.dest_w > 0
            && self.dest_h > 0
    }
}

/// Destination rectangle `x, y, w, h` (window px) and source `u0, v0, u1, v1` (0..1) of an
/// image in a pane with geometry `geo`.
#[must_use]
pub fn quad(geo: &Geometry, im: &RenderImage) -> ([f32; 4], [f32; 4]) {
    let x = geo.grid_x + im.col as f32 * geo.cell_w + im.offset_x as f32;
    let y = geo.grid_y + im.row as f32 * geo.cell_h + im.offset_y as f32;
    let [cx, cy, cw, ch] = im.crop;
    let (w, h) = (im.width as f32, im.height as f32);
    // A scaled crop whose edge lies inside the image would blend in texels beyond the edge:
    // inset those edges by half a texel. At 1:1 the samples hit texel centres exactly.
    let scaled = (im.dest_w, im.dest_h) != (cw, ch);
    let inset = |on: bool| if on && scaled { 0.5 } else { 0.0 };
    (
        [x, y, im.dest_w as f32, im.dest_h as f32],
        [
            (cx as f32 + inset(cx > 0)) / w,
            (cy as f32 + inset(cy > 0)) / h,
            ((cx + cw) as f32 - inset(cx + cw < im.width)) / w,
            ((cy + ch) as f32 - inset(cy + ch < im.height)) / h,
        ],
    )
}

/// Cache key: image ids are unique per pane only.
type Key = (PaneId, u32, u32);

fn key(pane: PaneId, im: &RenderImage) -> Key {
    (pane, im.image_id, im.generation)
}

struct Entry {
    /// `None` = cannot be shown (too large for the device); never retried.
    bind: Option<wgpu::BindGroup>,
    bytes: usize,
    /// [`ImageCache`] frame counter when last referenced.
    last_used: u64,
}

/// Floats per quad instance: rect (4) and uv (4).
pub(crate) const QUAD_FLOATS: usize = 8;

/// Instance ranges of one pane in the frame's instance buffer, per layer: the clear quad of
/// the sheet first, then the placements. An empty range = layer not drawn.
pub(crate) struct PaneQuads {
    pub pane: PaneId,
    /// `z < 0` layer (below the text).
    pub below: std::ops::Range<u32>,
    /// `z >= 0` layer (above the text).
    pub above: std::ops::Range<u32>,
    /// Some image did not fit the upload budget: the pane must be drawn again next frame.
    pub incomplete: bool,
}

/// Texture cache and pipeline of the image layer.
pub(crate) struct ImageCache {
    entries: HashMap<Key, Entry>,
    pipe: wgpu::RenderPipeline,
    pipe_clear: wgpu::RenderPipeline,
    bgl_tex: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pub(crate) bind_globals: wgpu::BindGroup,
    inst: wgpu::Buffer,
    inst_cap: usize,
    /// Texture key per instance of the current frame (`None` = a layer clear quad).
    pub(crate) draws: Vec<Option<Key>>,
    floats: Vec<f32>,
    max_dim: u32,
    /// Bytes uploaded in the current frame.
    spent: usize,
    /// Frame counter (LRU clock).
    tick: u64,
    cap: usize,
    /// Textures uploaded so far.
    pub(crate) uploads: u64,
}

impl ImageCache {
    #[allow(clippy::too_many_lines, reason = "one pipeline description")]
    pub(crate) fn new(
        device: &wgpu::Device,
        layer_format: wgpu::TextureFormat,
        globals: &wgpu::Buffer,
        shader_src: &str,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image"),
            source: wgpu::ShaderSource::Wgsl(shader_src.into()),
        });
        let bgl_globals = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image_globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bgl_tex = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image_tex"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image"),
            bind_group_layouts: &[Some(&bgl_globals), Some(&bgl_tex)],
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
        ];
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        let pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("image"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (QUAD_FLOATS * 4) as u64,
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
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: layer_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let layout_clear = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image_clear"),
            bind_group_layouts: &[Some(&bgl_globals)],
            immediate_size: 0,
        });
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        let pipe_clear = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("image_clear"),
            layout: Some(&layout_clear),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (QUAD_FLOATS * 4) as u64,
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
                module: &shader,
                entry_point: Some("fs_clear"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: layer_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind_globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image_globals"),
            layout: &bgl_globals,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let inst_cap = 16;
        Self {
            entries: HashMap::new(),
            pipe,
            pipe_clear,
            bgl_tex,
            sampler,
            bind_globals,
            inst: Self::buffer(device, inst_cap),
            inst_cap,
            draws: Vec::new(),
            floats: Vec::new(),
            max_dim: device.limits().max_texture_dimension_2d,
            spent: 0,
            tick: 0,
            cap: CACHE_CAP_BYTES,
            uploads: 0,
        }
    }

    fn buffer(device: &wgpu::Device, cap: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("image_quads"),
            size: (cap * QUAD_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(crate) fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipe
    }

    pub(crate) fn clear_pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipe_clear
    }

    pub(crate) fn set_cap(&mut self, bytes: usize) {
        self.cap = bytes;
    }

    pub(crate) fn instances(&self) -> &wgpu::Buffer {
        &self.inst
    }

    pub(crate) fn bind_of(&self, k: usize) -> Option<&wgpu::BindGroup> {
        self.entries.get(&(*self.draws.get(k)?)?)?.bind.as_ref()
    }

    /// Textures held.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Bytes of texture data held.
    #[must_use]
    pub(crate) fn bytes(&self) -> usize {
        self.entries.values().map(|e| e.bytes).sum()
    }

    /// Keeps the textures of `live` (marking them used) and drops the stale generations of
    /// live images; unreferenced textures stay in an LRU until the byte cap is exceeded,
    /// least recently used first.
    pub(crate) fn retain_live(&mut self, live: &HashSet<Key>) {
        let tick = self.tick;
        let current: HashSet<(PaneId, u32)> = live.iter().map(|k| (k.0, k.1)).collect();
        self.entries
            .retain(|k, _| live.contains(k) || !current.contains(&(k.0, k.1)));
        for k in live {
            if let Some(e) = self.entries.get_mut(k) {
                e.last_used = tick;
            }
        }
        let mut total = self.bytes();
        if total <= self.cap {
            return;
        }
        let mut idle: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(k, _)| !live.contains(k))
            .map(|(k, e)| (e.last_used, *k))
            .collect();
        idle.sort_unstable();
        for (_, k) in idle {
            if total <= self.cap {
                break;
            }
            if let Some(e) = self.entries.remove(&k) {
                total -= e.bytes;
            }
        }
    }

    /// Starts a frame: resets the upload budget and the quad list.
    pub(crate) fn begin_frame(&mut self) {
        self.spent = 0;
        self.tick += 1;
        self.draws.clear();
        self.floats.clear();
    }

    /// Uploads what the budget allows of `images` and appends the pane's instances to the
    /// frame's list: per wanted layer (`want[0]` below, `want[1]` above the text) a clear
    /// quad of the sheet, then the placements in ascending `z`. Images not uploaded yet are
    /// skipped and reported through [`PaneQuads::incomplete`].
    pub(crate) fn add_pane(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pane: PaneId,
        geo: &Geometry,
        images: &[RenderImage],
        want: [bool; 2],
    ) -> PaneQuads {
        let mut incomplete = false;
        let mut order: Vec<&RenderImage> = images.iter().filter(|i| i.is_valid()).collect();
        order.sort_by_key(|i| i.z);
        let mut ready: Vec<(&RenderImage, Key)> = Vec::new();
        for im in order {
            let k = key(pane, im);
            if !self.entries.contains_key(&k) {
                let entry = if im.width > self.max_dim || im.height > self.max_dim {
                    // Cannot be shown on this device; costs no budget and is never retried.
                    Entry {
                        bind: None,
                        bytes: 0,
                        last_used: self.tick,
                    }
                } else {
                    // The first upload of a frame always goes ahead; later ones need budget.
                    let size = im.pixels.len();
                    if self.spent > 0 && self.spent + size > UPLOAD_BUDGET_BYTES {
                        incomplete = true;
                        continue;
                    }
                    self.spent += size;
                    self.uploads += 1;
                    self.upload(device, queue, im)
                };
                self.entries.insert(k, entry);
            }
            if let Some(e) = self.entries.get_mut(&k) {
                e.last_used = self.tick;
                if e.bind.is_some() {
                    ready.push((im, k));
                }
            }
        }
        let s = geo.sheet;
        let mut ranges = [0..0, 0..0];
        for (layer, range) in ranges.iter_mut().enumerate() {
            if !want[layer] {
                continue;
            }
            let first = self.draws.len() as u32;
            self.floats
                .extend_from_slice(&[s.x0, s.y0, s.w(), s.h(), 0.0, 0.0, 0.0, 0.0]);
            self.draws.push(None);
            for &(im, k) in &ready {
                if (im.z >= 0) != (layer == 1) {
                    continue;
                }
                let (rect, uv) = quad(geo, im);
                self.floats.extend_from_slice(&rect);
                self.floats.extend_from_slice(&uv);
                self.draws.push(Some(k));
            }
            *range = first..self.draws.len() as u32;
        }
        let [below, above] = ranges;
        PaneQuads {
            pane,
            below,
            above,
            incomplete,
        }
    }

    /// Writes the frame's quads to the GPU.
    pub(crate) fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let n = self.draws.len();
        if n == 0 {
            return;
        }
        if n > self.inst_cap {
            self.inst_cap = n.next_power_of_two();
            self.inst = Self::buffer(device, self.inst_cap);
        }
        let bytes: Vec<u8> = self.floats.iter().flat_map(|f| f.to_ne_bytes()).collect();
        queue.write_buffer(&self.inst, 0, &bytes);
    }

    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, im: &RenderImage) -> Entry {
        let bytes = im.pixels.len();
        let size = wgpu::Extent3d {
            width: im.width,
            height: im.height,
            depth_or_array_layers: 1,
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Premultiplied sRGB-encoded bytes, decoded in the shader.
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &im.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(im.width * 4),
                rows_per_image: Some(im.height),
            },
            size,
        );
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image"),
            layout: &self.bgl_tex,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Entry {
            bind: Some(bind),
            bytes,
            last_used: self.tick,
        }
    }
}

/// The cache keys the panes' image lists reference.
pub(crate) fn live_keys<'a>(
    panes: impl Iterator<Item = (PaneId, &'a [RenderImage])>,
) -> HashSet<(PaneId, u32, u32)> {
    let mut set = HashSet::new();
    for (id, images) in panes {
        for im in images {
            set.insert(key(id, im));
        }
    }
    set
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::float_cmp,
        reason = "exact placement arithmetic on small integers"
    )]
    use super::*;

    fn geo() -> Geometry {
        Geometry::fit(800, 600, 2.0, 18, 38)
    }

    fn image() -> RenderImage {
        RenderImage {
            image_id: 1,
            generation: 1,
            pixels: vec![255; 8 * 4 * 4].into(),
            width: 8,
            height: 4,
            row: 2,
            col: 3,
            offset_x: 5,
            offset_y: 7,
            dest_w: 40,
            dest_h: 20,
            crop: [2, 1, 4, 2],
            z: 0,
        }
    }

    #[test]
    fn quad_is_placed_by_cell_offset_and_dest_and_cropped() {
        let g = geo();
        let (rect, uv) = quad(&g, &image());
        assert_eq!(rect[0], g.grid_x + 3.0 * 18.0 + 5.0);
        assert_eq!(rect[1], g.grid_y + 2.0 * 38.0 + 7.0);
        assert_eq!(&rect[2..], &[40.0, 20.0]);
        // Scaled crop with interior edges: inset by half a texel.
        assert_eq!(uv, [0.3125, 0.375, 0.6875, 0.625]);
    }

    #[test]
    fn one_to_one_and_border_crops_are_not_inset() {
        let g = geo();
        let mut im = image();
        im.dest_w = 4;
        im.dest_h = 2;
        let (_, uv) = quad(&g, &im);
        assert_eq!(uv, [0.25, 0.25, 0.75, 0.75]);
        // Scaled, but the crop is the whole image: its edges are the image's own.
        im.crop = [0, 0, 8, 4];
        im.dest_w = 40;
        im.dest_h = 20;
        let (_, uv) = quad(&g, &im);
        assert_eq!(uv, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn scrolled_anchor_gives_a_negative_row() {
        let g = geo();
        let mut im = image();
        im.row = -2;
        im.offset_y = 0;
        let (rect, _) = quad(&g, &im);
        assert_eq!(rect[1], g.grid_y - 76.0);
    }

    #[test]
    fn malformed_images_are_invalid() {
        assert!(image().is_valid());
        let mut a = image();
        a.pixels = vec![0; 3].into();
        assert!(!a.is_valid());
        let mut b = image();
        b.crop = [6, 0, 4, 1];
        assert!(!b.is_valid());
        let mut c = image();
        c.dest_w = 0;
        assert!(!c.is_valid());
        let mut d = image();
        d.crop[0] = u32::MAX;
        assert!(!d.is_valid());
    }

    #[test]
    fn equality_ignores_pixel_contents_but_not_the_handle() {
        let a = image();
        let b = a.clone();
        assert_eq!(a, b);
        let mut c = a.clone();
        c.pixels = vec![255; 8 * 4 * 4].into();
        assert_ne!(a, c);
    }

    #[test]
    fn live_keys_are_per_pane_and_generation() {
        let a = image();
        let mut b = image();
        b.generation = 2;
        let list = [a, b];
        let k = live_keys([(PaneId(1), &list[..]), (PaneId(2), &list[..1])].into_iter());
        assert_eq!(k.len(), 3);
        assert!(k.contains(&(PaneId(2), 1, 1)));
        assert!(!k.contains(&(PaneId(2), 1, 2)));
    }
}
