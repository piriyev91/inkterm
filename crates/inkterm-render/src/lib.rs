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
//! - [`wanderer`]: pure geometry, unlit-area check and scheduler of the wanderer (FR-WAN-1..4).
//! - [`window`]: the window scene (N pane sheets, one lamp), chrome layer, pane ids.
#![deny(unsafe_code)]

pub mod atlas;
pub mod boxdraw;
pub mod chrome;
pub mod content;
pub mod fall;
pub mod fall_gpu;
pub mod fxhash;
pub mod gpu;
pub mod grid;
pub mod images;
pub mod lottie;
pub mod mark;
pub mod model;
pub mod scene;
pub mod skin;
pub mod stroke;
pub mod text;
pub mod wanderer;
pub mod window;
