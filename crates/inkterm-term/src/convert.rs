//! Conversions from core types to the crate's plain types (nothing from the core leaks out).

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{
    Color as CoreColor, CursorShape as CoreShape, NamedColor as CoreNamed, Rgb as CoreRgb,
};

use crate::types::{CellFlags, Color, CursorShape, NamedColor, Rgb};

pub(crate) fn rgb(c: CoreRgb) -> Rgb {
    Rgb::new(c.r, c.g, c.b)
}

pub(crate) fn core_rgb(c: Rgb) -> CoreRgb {
    CoreRgb {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

pub(crate) fn named(c: CoreNamed) -> NamedColor {
    match c {
        CoreNamed::Black => NamedColor::Black,
        CoreNamed::Red => NamedColor::Red,
        CoreNamed::Green => NamedColor::Green,
        CoreNamed::Yellow => NamedColor::Yellow,
        CoreNamed::Blue => NamedColor::Blue,
        CoreNamed::Magenta => NamedColor::Magenta,
        CoreNamed::Cyan => NamedColor::Cyan,
        CoreNamed::White => NamedColor::White,
        CoreNamed::BrightBlack => NamedColor::BrightBlack,
        CoreNamed::BrightRed => NamedColor::BrightRed,
        CoreNamed::BrightGreen => NamedColor::BrightGreen,
        CoreNamed::BrightYellow => NamedColor::BrightYellow,
        CoreNamed::BrightBlue => NamedColor::BrightBlue,
        CoreNamed::BrightMagenta => NamedColor::BrightMagenta,
        CoreNamed::BrightCyan => NamedColor::BrightCyan,
        CoreNamed::BrightWhite => NamedColor::BrightWhite,
        CoreNamed::Foreground => NamedColor::Foreground,
        CoreNamed::Background => NamedColor::Background,
        CoreNamed::Cursor => NamedColor::Cursor,
        CoreNamed::DimBlack => NamedColor::DimBlack,
        CoreNamed::DimRed => NamedColor::DimRed,
        CoreNamed::DimGreen => NamedColor::DimGreen,
        CoreNamed::DimYellow => NamedColor::DimYellow,
        CoreNamed::DimBlue => NamedColor::DimBlue,
        CoreNamed::DimMagenta => NamedColor::DimMagenta,
        CoreNamed::DimCyan => NamedColor::DimCyan,
        CoreNamed::DimWhite => NamedColor::DimWhite,
        CoreNamed::BrightForeground => NamedColor::BrightForeground,
        CoreNamed::DimForeground => NamedColor::DimForeground,
    }
}

#[inline]
pub(crate) fn color(c: CoreColor) -> Color {
    match c {
        CoreColor::Named(n) => Color::Named(named(n)),
        CoreColor::Indexed(i) => Color::Indexed(i),
        CoreColor::Spec(c) => Color::Rgb(rgb(c)),
    }
}

#[inline]
pub(crate) fn flags(f: Flags) -> CellFlags {
    const MAP: [(Flags, CellFlags); 15] = [
        (Flags::BOLD, CellFlags::BOLD),
        (Flags::DIM, CellFlags::DIM),
        (Flags::ITALIC, CellFlags::ITALIC),
        (Flags::UNDERLINE, CellFlags::UNDERLINE),
        (Flags::DOUBLE_UNDERLINE, CellFlags::DOUBLE_UNDERLINE),
        (Flags::UNDERCURL, CellFlags::UNDERCURL),
        (Flags::DOTTED_UNDERLINE, CellFlags::DOTTED_UNDERLINE),
        (Flags::DASHED_UNDERLINE, CellFlags::DASHED_UNDERLINE),
        (Flags::INVERSE, CellFlags::INVERSE),
        (Flags::HIDDEN, CellFlags::HIDDEN),
        (Flags::STRIKEOUT, CellFlags::STRIKEOUT),
        (Flags::WIDE_CHAR, CellFlags::WIDE_CHAR),
        (Flags::WIDE_CHAR_SPACER, CellFlags::WIDE_CHAR_SPACER),
        (
            Flags::LEADING_WIDE_CHAR_SPACER,
            CellFlags::LEADING_WIDE_CHAR_SPACER,
        ),
        (Flags::WRAPLINE, CellFlags::WRAPLINE),
    ];
    if f.is_empty() {
        return CellFlags::empty();
    }
    let mut out = CellFlags::empty();
    for (core, ours) in MAP {
        if f.contains(core) {
            out.insert(ours);
        }
    }
    out
}

pub(crate) fn cursor_shape(s: CoreShape) -> CursorShape {
    match s {
        CoreShape::Block => CursorShape::Block,
        CoreShape::Underline => CursorShape::Underline,
        CoreShape::Beam => CursorShape::Beam,
        CoreShape::HollowBlock | CoreShape::Hidden => CursorShape::HollowBlock,
    }
}
