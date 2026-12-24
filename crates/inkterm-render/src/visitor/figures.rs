//! The figures, one per file. Each draws the frame at the time `t` (s); it is a pure function: no
//! state, no randomness.

#![allow(
    clippy::unreadable_literal,
    clippy::wildcard_imports,
    clippy::too_many_lines,
    reason = "colours are written as in the mock-up; the kit is the figures' vocabulary; a pose is one flat timeline"
)]

use super::kit::*;
use std::f64::consts::{PI, TAU};

mod astronaut;
mod duck;
mod hunter;
mod imp;
mod ninja;
mod raccoon;
mod robot;
mod snail;

pub(super) use astronaut::astronaut;
pub(super) use duck::duck;
pub(super) use hunter::hunter;
pub(super) use imp::imp;
pub(super) use ninja::ninja;
pub(super) use raccoon::raccoon;
pub(super) use robot::robot;
pub(super) use snail::snail;
