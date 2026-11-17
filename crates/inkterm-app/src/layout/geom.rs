//! Plain geometry: axes, directions and rectangles in device pixels and points.

use serde::{Deserialize, Serialize};

/// The axis along which a split lays out its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Children side by side, left to right (split right); dividers are vertical bars.
    X,
    /// Children stacked top to bottom (split down); dividers are horizontal bars.
    Y,
}

/// A direction on screen (focus, split side, keyboard resize).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// The axis this direction moves along.
    pub fn axis(self) -> Axis {
        match self {
            Self::Left | Self::Right => Axis::X,
            Self::Up | Self::Down => Axis::Y,
        }
    }

    /// Right and down point toward increasing coordinates.
    pub fn is_forward(self) -> bool {
        matches!(self, Self::Right | Self::Down)
    }
}

/// Rectangle in device pixels. Integer so neighbouring rectangles tile without gaps or
/// overlaps at any backing scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PxRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PxRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn area(self) -> i64 {
        i64::from(self.w.max(0)) * i64::from(self.h.max(0))
    }

    /// Start coordinate along `axis`.
    pub fn start(self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
        }
    }

    /// Length along `axis`.
    pub fn len(self, axis: Axis) -> i32 {
        match axis {
            Axis::X => self.w,
            Axis::Y => self.h,
        }
    }

    /// End coordinate (exclusive) along `axis`.
    pub fn end(self, axis: Axis) -> i32 {
        self.start(axis) + self.len(axis)
    }

    /// The same rectangle with its span along `axis` replaced.
    pub fn with_span(self, axis: Axis, start: i32, len: i32) -> Self {
        match axis {
            Axis::X => Self {
                x: start,
                w: len,
                ..self
            },
            Axis::Y => Self {
                y: start,
                h: len,
                ..self
            },
        }
    }

    /// Half-open containment of a pixel position.
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Area of the intersection (0 when the rectangles only touch).
    pub fn overlap_area(self, other: Self) -> i64 {
        let w = self.right().min(other.right()) - self.x.max(other.x);
        let h = self.bottom().min(other.bottom()) - self.y.max(other.y);
        if w <= 0 || h <= 0 {
            0
        } else {
            i64::from(w) * i64::from(h)
        }
    }

    /// Length of the overlap of the two spans along `axis` (0 or negative when disjoint).
    pub fn span_overlap(self, other: Self, axis: Axis) -> i32 {
        self.end(axis).min(other.end(axis)) - self.start(axis).max(other.start(axis))
    }

    /// The rectangle in points for a backing scale.
    pub fn to_points(self, scale: f64) -> Rect {
        let s = if scale > 0.0 { scale } else { 1.0 };
        Rect {
            x: f64::from(self.x) / s,
            y: f64::from(self.y) / s,
            w: f64::from(self.w) / s,
            h: f64::from(self.h) / s,
        }
    }
}

/// Rectangle in points (logical units).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Which edges of a sheet face desk (3.2: corner radius and the darker 1 px edge are drawn
/// only there; edges lying on the window edge have neither).
#[allow(clippy::struct_excessive_bools)] // four independent edges, not a state machine
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Edges {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

/// Points to device pixels, rounded to the nearest pixel. Non-finite or negative input is 0.
pub fn to_px(pt: f64, scale: f64) -> i32 {
    let v = pt * scale;
    if v.is_finite() && v > 0.0 {
        v.round().min(f64::from(i32::MAX / 4)) as i32
    } else {
        0
    }
}

/// Points to device pixels, rounded up (minimum sizes must never round below the request).
pub fn to_px_ceil(pt: f64, scale: f64) -> i32 {
    let v = pt * scale;
    if v.is_finite() && v > 0.0 {
        // Absorb float noise such as 30.000000000004 before rounding up.
        (v - 1e-6).ceil().min(f64::from(i32::MAX / 4)) as i32
    } else {
        0
    }
}
