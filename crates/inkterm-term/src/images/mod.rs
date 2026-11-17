//! Image protocols as a pure layer (SPEC 4.8, FR-IMG-1..4; SEC-5, SEC-6).
//!
//! Nothing here touches the terminal grid or the PTY stream: the parsers turn protocol bytes
//! into commands and pixel buffers, the [`store::ImageStore`] keeps images and placements per
//! pane with LRU eviction, and [`decode`] runs the format decoders under limits checked from
//! the header before any allocation. The engine wires these pieces to the cursor and the line
//! tracker.
//!
//! - [`kitty`]: kitty graphics protocol (APC `G`), implemented from the public protocol
//!   description.
//! - [`iterm`]: iTerm2 inline images (OSC 1337 `File=`, multipart).
//! - [`sixel`]: own sixel decoder (DCS `q`).
#![allow(
    // Every fallible function returns `ImageError` or a documented protocol error; a
    // `# Errors` section on each would only repeat the variant list.
    clippy::missing_errors_doc,
    clippy::must_use_candidate
)]

pub mod decode;
pub mod iterm;
pub mod kitty;
pub mod limits;
pub mod sixel;
pub mod store;

pub use decode::{Busy, DecodeOutcome, DecodePool, DecodedImage};
pub use limits::{ImageError, ImageLimits};
pub use store::{DeleteSpec, ImageStore, Placement};

use crate::types::ImageCrop;

/// Resolves a requested source rectangle (0 = "to the edge") against the image size.
///
/// Returns `None` when the rectangle starts outside the image.
pub fn resolve_crop(img_w: u32, img_h: u32, x: u32, y: u32, w: u32, h: u32) -> Option<ImageCrop> {
    if x >= img_w || y >= img_h {
        return None;
    }
    let max_w = img_w - x;
    let max_h = img_h - y;
    let w = if w == 0 { max_w } else { w.min(max_w) };
    let h = if h == 0 { max_h } else { h.min(max_h) };
    Some(ImageCrop { x, y, w, h })
}

/// Cell span of an image of `px_w` x `px_h` pixels.
///
/// With neither `cols` nor `rows` the natural size in whole cells is used; with one of them
/// the other follows the aspect ratio; with both they are used as given. The result is at
/// least 1x1 and capped at `u16::MAX`.
pub fn resolve_span(
    px_w: u32,
    px_h: u32,
    cols: Option<u32>,
    rows: Option<u32>,
    cell_w: u32,
    cell_h: u32,
) -> (u16, u16) {
    let cell_w = u64::from(cell_w.max(1));
    let cell_h = u64::from(cell_h.max(1));
    let (pw, ph) = (u64::from(px_w.max(1)), u64::from(px_h.max(1)));
    let natural_cols = pw.div_ceil(cell_w);
    let natural_rows = ph.div_ceil(cell_h);
    let (c, r) = match (cols.filter(|c| *c > 0), rows.filter(|r| *r > 0)) {
        (Some(c), Some(r)) => (u64::from(c), u64::from(r)),
        (Some(c), None) => {
            let c = u64::from(c);
            // Rows needed to keep the aspect ratio at c cells wide.
            (
                c,
                c.saturating_mul(cell_w)
                    .saturating_mul(ph)
                    .div_ceil(pw * cell_h),
            )
        }
        (None, Some(r)) => {
            let r = u64::from(r);
            (
                r.saturating_mul(cell_h)
                    .saturating_mul(pw)
                    .div_ceil(ph * cell_w),
                r,
            )
        }
        (None, None) => (natural_cols, natural_rows),
    };
    let clamp = |v: u64| u16::try_from(v.clamp(1, u64::from(u16::MAX))).unwrap_or(u16::MAX);
    (clamp(c), clamp(r))
}

/// Destination pixel size of a placement (`ImagePlacement::dest_w` / `dest_h`): the natural
/// size of the source rectangle unless the span was set explicitly (`explicit_span`: kitty
/// `c`/`r`, iTerm2 cells, pixels or percent), then the span in cell pixels.
pub fn resolve_dest(
    crop: ImageCrop,
    explicit_span: bool,
    span: (u16, u16),
    cell_w: u32,
    cell_h: u32,
) -> (u32, u32) {
    if explicit_span {
        (
            u32::from(span.0).saturating_mul(cell_w.max(1)),
            u32::from(span.1).saturating_mul(cell_h.max(1)),
        )
    } else {
        (crop.w, crop.h)
    }
}
