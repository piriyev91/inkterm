//! Inkterm renderer (SPEC 3, 5.6).
//!
//! - [`model`]: headless CPU model of the look (lamp field, ink-state map, contrast gates,
//!   colour mapping, seeds). No GPU types.
//! - [`text`], [`boxdraw`], [`atlas`]: shaping with the font fallback chain and glyph
//!   rasterisation into our own atlases.
//! - [`grid`]: the render-side cell model the application fills from its terminal snapshot.
//! - [`content`]: pass A instance lists, rebuilt per damaged row.
//! - [`fall`]: pure clear-screen letter-fall physics (FR-FX-5, no GPU types).
//! - [`fall_gpu`]: glyph templates and instance words of the falling-glyph layer (FR-FX-4).
//! - [`images`]: inline image placements, texture cache and quad layout (FR-IMG-4).
//! - [`gpu`]: the wgpu (Metal) renderer with pass A and pass B.
//! - [`skin`]: lamp follow, crossfades, reading mode, focus dim, strikes, ink-state map.
//! - [`mark`], [`stroke`]: the command-result mark (geometry, layout, contrast) and the GPU stroke
//!   layer with the figure atlas it shares with the wanderer (M9).
//! - [`lottie`]: the Lottie layer: velato parses and evaluates a clip, a flattening sink feeds the stroke
//!   layer (M9 `WP1d`).
//! - [`wanderer`]: pure motion, figure, unlit-area check and scheduler of the wanderer, Father
//!   Frost in winter (FR-WAN-1..4).
//! - [`window`]: the window scene (N pane sheets, one lamp), chrome layer, pane ids.
#![deny(unsafe_code)]

pub mod actor;
pub mod atlas;
pub mod boxdraw;
pub mod chrome;
mod chrome_sidebar;
pub mod content;
pub mod fall;
pub mod fall_gpu;
pub mod fxhash;
pub mod glass;
pub mod gpu;
pub mod grid;
pub mod images;
pub mod lottie;
pub mod mark;
pub mod maze;
pub mod maze_overlay;
pub mod model;
pub mod picture;
pub mod scene;
pub mod skin;
pub mod stroke;
pub mod text;
pub mod visitor;
pub mod wanderer;
pub mod window;

/// Counters of the e2e perf gate (`e2e-hooks`, P-5): GPU objects created at run time (the
/// render pipelines and the atlas textures). Compiled out of every other build.
#[cfg(feature = "e2e-hooks")]
pub mod perf {
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Pipelines and atlas textures created (`create_render_pipeline` and atlas construction).
    pub static GPU_CREATIONS: AtomicU64 = AtomicU64::new(0);

    /// Counts one creation.
    pub fn note_creation() {
        GPU_CREATIONS.fetch_add(1, Ordering::Relaxed);
    }

    /// Zeroes the counter (the start of a measured burst).
    pub fn reset() {
        GPU_CREATIONS.store(0, Ordering::Relaxed);
    }

    /// The creations counted since the last reset.
    pub fn count() -> u64 {
        GPU_CREATIONS.load(Ordering::Relaxed)
    }
}
