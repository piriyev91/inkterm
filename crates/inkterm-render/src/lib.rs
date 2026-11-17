//! Inkterm renderer (SPEC 3, 5.6).
//!
//! - [`model`]: headless CPU model of the look (lamp field, ink-state map, contrast gates,
//!   colour mapping, seeds). No GPU types.
//! - [`text`], [`boxdraw`], [`atlas`]: shaping with the font fallback chain and glyph
//!   rasterisation into our own atlases.
//! - [`grid`]: the render-side cell model the application fills from its terminal snapshot.
//! - [`content`]: pass A instance lists, rebuilt per damaged row.
//! - [`images`]: inline image placements, texture cache and quad layout (FR-IMG-4).
//! - [`gpu`]: the wgpu (Metal) renderer with pass A and pass B.
//! - [`skin`]: lamp follow, crossfades, reading mode, focus dim, strikes, ink-state map.
//! - [`window`]: the window scene (N pane sheets, one lamp), chrome layer, pane ids.
#![deny(unsafe_code)]

pub mod atlas;
pub mod boxdraw;
pub mod chrome;
pub mod content;
pub mod fxhash;
pub mod gpu;
pub mod grid;
pub mod images;
pub mod model;
pub mod scene;
pub mod skin;
pub mod text;
pub mod window;
