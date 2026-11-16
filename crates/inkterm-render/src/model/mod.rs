//! Headless CPU model of the look: colour math, lamp field, ink-state decision, contrast
//! gates, colour mapping and seeds. No GPU types live here, so it is testable without a
//! device and is the single implementation used by both the renderer and T-CONTRAST.

pub mod color;
pub mod contrast;
pub mod geometry;
pub mod ink;
pub mod lamp;
pub mod look;
pub mod palette;
pub mod seed;
