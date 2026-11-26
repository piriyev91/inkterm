//! The Inkterm session server (`docs/specs/session-server.md`, WP-SS3): a small per-user
//! process that owns the PTYs and the authoritative terminal engine of every pane; the GUI is
//! a client over a local Unix socket (D-SS-1, D-SS-15).
//!
//! Scope of this package: directory, lock, peer check, lifetime, environment, spawn, kill,
//! `Fault`, data connections with the PTY output tap, backpressure, GUI takeover and the log.
//! The model document, the state file and agent notes come in later packages. No winit, wgpu
//! or AppKit crate may appear in this crate's dependency tree (AC-1.5).
//!
//! `unsafe` is confined to [`sys`] (D-SS-30): the rest of the crate denies it.

#![deny(unsafe_code)]

pub mod dir;
pub mod env;
pub mod log;
pub mod pane;
mod run;
pub mod server;
#[allow(unsafe_code)]
pub mod sys;

pub use run::run_main;
pub use server::{BUILD, CAPS, Config, Handle, Start, StopReason, start};
