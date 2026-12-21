//! The emerald maze's GPU side (docs/specs/maze-game.md): the ray traced scene drawn into a
//! target at a quality scale, then scaled onto the window (`shaders/maze.wgsl`), and the
//! controller that picks the scale from frame times.

/// The maze shader.
pub const MAZE_WGSL: &str = include_str!("../../../shaders/maze.wgsl");

/// Format of the scene target (display values, not sRGB-encoded).
const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Quality scales from best to cheapest: the scene is drawn at this share of the window's
/// pixels per side and scaled up smoothly.
pub const SCALES: [f32; 3] = [1.0, 0.75, 0.5];
/// The frame interval aimed at (ms): 60 frames a second, also on faster screens.
pub const TARGET_MS: f32 = 1000.0 / 60.0;
/// A frame that comes later than this after the one before missed the target (ms).
pub const LATE_MS: f32 = TARGET_MS * 1.5;
/// Late frames in a row that drop one quality step.
pub const SLOW_RUN: u32 = 20;
/// On-time frames in a row before one step up is tried.
pub const FAST_RUN: u32 = 180;
/// The longest on-time run asked for before a retry (30 s at 60 frames a second).
pub const FAST_RUN_MAX: u32 = 1800;
/// A drop within this many frames of a climb means the climb failed: the next try waits twice
/// as long.
pub const CLIMB_TRIAL: u32 = 60;

/// Picks the quality scale from the intervals between frames: resolution gives way first,
/// effects never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    step: usize,
    slow: u32,
    fast: u32,
    need: u32,
    since_climb: Option<u32>,
}

impl Default for Quality {
    fn default() -> Self {
        Self {
            step: 0,
            slow: 0,
            fast: 0,
            need: FAST_RUN,
            since_climb: None,
        }
    }
}

impl Quality {
    /// The current scale (share of the window's pixels per side).
    #[must_use]
    pub fn scale(&self) -> f32 {
        SCALES[self.step]
    }

    /// Feeds the interval (ms) since the frame before, while frames run without a pause;
    /// returns whether the scale changed.
    pub fn frame(&mut self, gap_ms: f32) -> bool {
        if gap_ms > LATE_MS {
            self.slow += 1;
            self.fast = 0;
        } else {
            self.fast += 1;
            self.slow = 0;
        }
        self.since_climb = self.since_climb.map(|n| n + 1).filter(|n| *n < CLIMB_TRIAL);
        if self.slow >= SLOW_RUN && self.step + 1 < SCALES.len() {
            self.step += 1;
            self.slow = 0;
            self.fast = 0;
            if self.since_climb.take().is_some() {
                self.need = (self.need * 2).min(FAST_RUN_MAX);
            }
            return true;
        }
        if self.fast >= self.need && self.step > 0 {
            self.step -= 1;
            self.fast = 0;
            self.slow = 0;
            self.since_climb = Some(0);
            return true;
        }
        false
    }
}

/// What one frame of the maze shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MazeFrame {
    /// Eye position (x, height, z) in cells.
    pub eye: [f32; 3],
    /// View direction around the vertical axis (radians; 0 looks along +z).
    pub yaw: f32,
    /// View direction up or down (radians).
    pub pitch: f32,
    /// Exit light centre (x, height, z).
    pub exit: [f32; 3],
    /// Exit light strength (0.4..1).
    pub exit_light: f32,
    /// Mini map in window pixels: left, top, side (0 hides it) and the player dot's radius.
    pub map: [f32; 4],
    /// Share of the scene darkened under the menus (0 = none).
    pub veil: f32,
}

/// Pixel size of the scene target for a window of `w` x `h` pixels at `scale`.
#[must_use]
pub fn scene_size(w: u32, h: u32, scale: f32) -> (u32, u32) {
    let s = |v: u32| ((v as f32 * scale).round() as u32).max(1);
    (s(w), s(h))
}

/// The maze's pipelines and resources for one window.
pub struct MazeGpu {
    uniform: wgpu::Buffer,
    scene_bgl: wgpu::BindGroupLayout,
    blit_bgl: wgpu::BindGroupLayout,
    scene_pipe: wgpu::RenderPipeline,
    blit_pipe: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    cells: Option<(wgpu::TextureView, u32)>,
    scene: Option<(wgpu::Texture, wgpu::TextureView, (u32, u32))>,
    overlay: Option<(wgpu::Texture, wgpu::TextureView, (u32, u32))>,
    scene_bg: Option<wgpu::BindGroup>,
    blit_bg: Option<wgpu::BindGroup>,
}

impl MazeGpu {
    /// Builds the pipelines for a window whose surface has `out_format`.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "flat wgpu setup")]
    pub fn new(device: &wgpu::Device, out_format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("maze"),
            source: wgpu::ShaderSource::Wgsl(MAZE_WGSL.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("maze"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("maze_scene"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("maze_blit"),
            entries: &[
                uniform_entry,
                texture_entry(1, false),
                texture_entry(2, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_entry(4, false),
            ],
        });
        let pipe = |label: &str, bgl: &wgpu::BindGroupLayout, fs: &str, format| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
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
        let scene_pipe = pipe("maze_scene", &scene_bgl, "fs_maze", SCENE_FORMAT);
        let blit_fs = if out_format.is_srgb() {
            "fs_blit_srgb"
        } else {
            "fs_blit"
        };
        let blit_pipe = pipe("maze_blit", &blit_bgl, blit_fs, out_format);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("maze_blit"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            uniform,
            scene_bgl,
            blit_bgl,
            scene_pipe,
            blit_pipe,
            sampler,
            cells: None,
            scene: None,
            overlay: None,
            scene_bg: None,
            blit_bg: None,
        }
    }

    /// Loads a maze of `n` x `n` cells (`texels`: one byte per cell, row-major, 255 = wall).
    pub fn set_maze(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, n: u32, texels: &[u8]) {
        let size = wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: 1,
        };
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("maze_cells"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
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
            texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(n),
                rows_per_image: Some(n),
            },
            size,
        );
        self.cells = Some((tex.create_view(&wgpu::TextureViewDescriptor::default()), n));
        self.scene_bg = None;
        self.blit_bg = None;
    }

    /// Loads the overlay: `w` x `h` window pixels of premultiplied RGBA (display values).
    pub fn set_overlay(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        (w, h): (u32, u32),
        rgba: &[u8],
    ) {
        let size = wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        };
        if self
            .overlay
            .as_ref()
            .is_none_or(|o| o.2 != (size.width, size.height))
        {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("maze_overlay"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.overlay = Some((tex, view, (size.width, size.height)));
            self.blit_bg = None;
        }
        let Some((tex, _, _)) = &self.overlay else {
            return;
        };
        if rgba.len() as u64 != u64::from(size.width) * u64::from(size.height) * 4 {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: Some(size.height),
            },
            size,
        );
    }

    /// Draws `frame` onto `out` (`out_size` pixels) with the scene at `scale`. Does nothing
    /// before a maze is loaded.
    #[allow(
        clippy::too_many_lines,
        clippy::too_many_arguments,
        reason = "two passes of flat wgpu setup; the frame inputs are independent"
    )]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        out: &wgpu::TextureView,
        out_size: (u32, u32),
        scale: f32,
        frame: &MazeFrame,
    ) {
        let Some((_, n)) = &self.cells else {
            return;
        };
        let n = *n;
        let size = scene_size(out_size.0, out_size.1, scale);
        if self.scene.as_ref().is_none_or(|s| s.2 != size) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("maze_scene"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.blit_bg = None;
            self.scene = Some((tex, view, size));
        }
        if self.overlay.as_ref().is_none_or(|o| o.2 != out_size) {
            let (w, h) = (out_size.0.max(1), out_size.1.max(1));
            self.set_overlay(device, queue, (w, h), &vec![0u8; (w * h * 4) as usize]);
        }
        let words: [f32; 24] = [
            size.0 as f32,
            size.1 as f32,
            out_size.0 as f32,
            out_size.1 as f32,
            frame.eye[0],
            frame.eye[1],
            frame.eye[2],
            n as f32,
            frame.yaw,
            frame.pitch,
            0.0,
            0.0,
            frame.exit[0],
            frame.exit[1],
            frame.exit[2],
            frame.exit_light,
            frame.map[0],
            frame.map[1],
            frame.map[2],
            frame.map[3],
            frame.veil,
            0.0,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        queue.write_buffer(&self.uniform, 0, &bytes);
        if self.scene_bg.is_none()
            && let Some((cells, _)) = &self.cells
        {
            self.scene_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("maze_scene"),
                layout: &self.scene_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(cells),
                    },
                ],
            }));
        }
        if self.blit_bg.is_none()
            && let (Some((_, view, _)), Some((cells, _)), Some((_, over, _))) =
                (&self.scene, &self.cells, &self.overlay)
        {
            self.blit_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("maze_blit"),
                layout: &self.blit_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(cells),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(over),
                    },
                ],
            }));
        }
        let (Some((_, scene_view, _)), Some(scene_bg), Some(blit_bg)) =
            (&self.scene, &self.scene_bg, &self.blit_bg)
        else {
            return;
        };
        let pass = |encoder: &mut wgpu::CommandEncoder,
                    label: &str,
                    view: &wgpu::TextureView,
                    pipe: &wgpu::RenderPipeline,
                    bg: &wgpu::BindGroup| {
            let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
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
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            p.set_pipeline(pipe);
            p.set_bind_group(0, bg, &[]);
            p.draw(0..3, 0..1);
        };
        pass(
            encoder,
            "maze_scene",
            scene_view,
            &self.scene_pipe,
            scene_bg,
        );
        pass(encoder, "maze_blit", out, &self.blit_pipe, blit_bg);
    }
}

// Frames on time at 60 a second never count as late.
const _: () = assert!(TARGET_MS < LATE_MS);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_drops_on_late_runs_and_climbs_back_slowly() {
        let mut q = Quality::default();
        assert!((q.scale() - 1.0).abs() < 1e-6);
        for _ in 0..SLOW_RUN - 1 {
            assert!(!q.frame(33.3));
        }
        assert!(q.frame(33.3));
        assert!((q.scale() - 0.75).abs() < 1e-6);
        for _ in 0..SLOW_RUN {
            q.frame(33.3);
        }
        assert!((q.scale() - 0.5).abs() < 1e-6);
        for _ in 0..SLOW_RUN * 3 {
            assert!(!q.frame(50.0), "no step below the last");
        }
        // One late frame breaks an on-time run.
        for _ in 0..FAST_RUN - 1 {
            q.frame(16.7);
        }
        q.frame(33.3);
        for _ in 0..FAST_RUN - 1 {
            assert!(!q.frame(16.7));
        }
        assert!(q.frame(16.7));
        assert!((q.scale() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn a_failed_climb_doubles_the_wait_before_the_next() {
        let mut q = Quality::default();
        for _ in 0..SLOW_RUN {
            q.frame(33.3);
        }
        assert!((q.scale() - 0.75).abs() < 1e-6);
        for _ in 0..FAST_RUN {
            q.frame(16.7);
        }
        assert!((q.scale() - 1.0).abs() < 1e-6, "climbed");
        // Late again right after the climb: back down, and the next climb needs twice the run.
        for _ in 0..SLOW_RUN {
            q.frame(33.3);
        }
        assert!((q.scale() - 0.75).abs() < 1e-6);
        for _ in 0..FAST_RUN {
            assert!(!q.frame(16.7));
        }
        for _ in 0..FAST_RUN - 1 {
            assert!(!q.frame(16.7));
        }
        assert!(q.frame(16.7));
    }

    #[test]
    fn the_scene_target_follows_the_scale() {
        assert_eq!(scene_size(1600, 1000, 1.0), (1600, 1000));
        assert_eq!(scene_size(1600, 1000, 0.75), (1200, 750));
        assert_eq!(scene_size(1, 1, 0.5), (1, 1));
    }
}
