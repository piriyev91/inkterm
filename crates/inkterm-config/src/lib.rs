//! Configuration schema, defaults, validation and live reload (SPEC 7, FR-CFG-*).
//!
//! M0 stub: the schema arrives in M4. Until then the look defaults live in
//! `inkterm-render::model`.
#![forbid(unsafe_code)]

/// Crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
