//! Colour mapping of SPEC 3.6: ink palette for the 16 ANSI colours, OKLab tone mapping for
//! 256-colour and truecolor, washes for backgrounds, and the per-cell contrast guard.

use super::color::{Rgb, hex, linear_to_oklab, oklab_to_linear, srgb8};

/// A terminal colour as sent by the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermColor {
    /// Default foreground or background.
    Default,
    /// Palette index 0..=255.
    Indexed(u8),
    /// 24-bit colour.
    Rgb(u8, u8, u8),
}

/// `colors.mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// Muted ink palette and tone mapping (default).
    Ink,
    /// Colours as sent.
    Exact,
}

impl ColorMode {
    /// Parses `ink` / `exact`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ink" => Some(Self::Ink),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ink => "ink",
            Self::Exact => "exact",
        }
    }
}

/// The fixed ink palette for indices 0..=15 (SPEC 3.6). Red, green and yellow follow the
/// design mock's inks (`#8A2216`, `#2E4A20`, `#6A4A12`; docs/STACK.md "Mock match"): darker
/// and clearer on lit paper than the 1.1 values `#8E2B22`, `#3E5B2C`, `#8A6A1E`.
pub const INK_PALETTE: [u32; 16] = [
    0x1A_12_10,
    0x008A_2216,
    0x2E_4A_20,
    0x6A_4A_12,
    0x24_40_6E,
    0x6B_2F_5E,
    0x24_5E_63,
    0x6E_5F_56,
    0x5A_4B_44,
    0xB2_3A_2E,
    0x55_79_3B,
    0xA9_86_2B,
    0x33_58_9A,
    0x8B_40_79,
    0x32_7E_85,
    0x3A_2E_29,
];

/// xterm's default 16 colours, used for exact mode and as the source of tone mapping.
pub const XTERM_16: [u32; 16] = [
    0x00_00_00, 0xCD_00_00, 0x00_CD_00, 0xCD_CD_00, 0x00_00_EE, 0xCD_00_CD, 0x00_CD_CD, 0xE5_E5_E5,
    0x7F_7F_7F, 0xFF_00_00, 0x00_FF_00, 0xFF_FF_00, 0x5C_5C_FF, 0xFF_00_FF, 0x00_FF_FF, 0xFF_FF_FF,
];

/// xterm 256-colour palette entry (sRGB 8-bit).
#[must_use]
pub fn xterm256(i: u8) -> (u8, u8, u8) {
    match i {
        0..=15 => {
            let v = XTERM_16[usize::from(i)];
            ((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
        16..=231 => {
            let n = i - 16;
            let level = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
            (level(n / 36), level((n / 6) % 6), level(n % 6))
        }
        232..=255 => {
            let v = 8 + (i - 232) * 10;
            (v, v, v)
        }
    }
}

/// A mapped cell colour pair: ink (foreground) and optional wash (background).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MappedColors {
    /// Linear foreground ink.
    pub fg: Rgb,
    /// Linear wash colour; `None` = bare paper.
    pub bg: Option<Rgb>,
}

/// Chroma kept by the foreground tone mapping (SPEC 3.6: 0.75; raised to 0.90 so 256-colour
/// and truecolor inks read as colours like the mock's, docs/STACK.md "Mock match").
pub const FG_CHROMA: f32 = 0.90;

fn tone_map(c: Rgb, chroma: f32, l0: f32, l1: f32) -> Rgb {
    let lab = linear_to_oklab(c);
    oklab_to_linear([l0 + l1 * lab[0], lab[1] * chroma, lab[2] * chroma])
}

/// Maps a foreground colour.
#[must_use]
pub fn map_fg(c: TermColor, mode: ColorMode) -> Rgb {
    match (c, mode) {
        (TermColor::Default, _) => hex(INK_PALETTE[0]),
        (TermColor::Indexed(i), ColorMode::Ink) if i < 16 => hex(INK_PALETTE[usize::from(i)]),
        (TermColor::Indexed(i), ColorMode::Ink) => {
            let (r, g, b) = xterm256(i);
            tone_map(srgb8(r, g, b), FG_CHROMA, 0.18, 0.34)
        }
        (TermColor::Rgb(r, g, b), ColorMode::Ink) => {
            tone_map(srgb8(r, g, b), FG_CHROMA, 0.18, 0.34)
        }
        (TermColor::Indexed(i), ColorMode::Exact) => {
            let (r, g, b) = xterm256(i);
            srgb8(r, g, b)
        }
        (TermColor::Rgb(r, g, b), ColorMode::Exact) => srgb8(r, g, b),
    }
}

/// Maps a background colour to a wash.
#[must_use]
pub fn map_bg(c: TermColor, mode: ColorMode) -> Option<Rgb> {
    let src = match c {
        TermColor::Default => return None,
        TermColor::Indexed(i) => {
            let (r, g, b) = xterm256(i);
            srgb8(r, g, b)
        }
        TermColor::Rgb(r, g, b) => srgb8(r, g, b),
    };
    Some(match mode {
        ColorMode::Ink => tone_map(src, 0.6, 0.62, 0.30),
        ColorMode::Exact => src,
    })
}

/// Maps a cell's pair and applies the contrast guard (OKLab L difference >= 0.30).
#[must_use]
pub fn map_cell(fg: TermColor, bg: TermColor, mode: ColorMode) -> MappedColors {
    let f = map_fg(fg, mode);
    let b = map_bg(bg, mode);
    let Some(b) = b else {
        return MappedColors { fg: f, bg: None };
    };
    if mode == ColorMode::Exact {
        return MappedColors { fg: f, bg: Some(b) };
    }
    let mut fl = linear_to_oklab(f);
    let bl = linear_to_oklab(b);
    if (fl[0] - bl[0]).abs() < 0.30 {
        // Washes are light, so push the ink darker; if that leaves the range, go lighter.
        let down = bl[0] - 0.30;
        fl[0] = if down >= 0.0 {
            down
        } else {
            (bl[0] + 0.30).min(1.0)
        };
    }
    MappedColors {
        fg: oklab_to_linear(fl),
        bg: Some(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_fg_is_dark() {
        for i in 16..=255u8 {
            let l = linear_to_oklab(map_fg(TermColor::Indexed(i), ColorMode::Ink))[0];
            assert!(l <= 0.53, "index {i}: L {l}");
        }
    }

    #[test]
    fn guard_separates_fg_and_wash() {
        let m = map_cell(
            TermColor::Indexed(231),
            TermColor::Indexed(231),
            ColorMode::Ink,
        );
        let fl = linear_to_oklab(m.fg)[0];
        let bl = linear_to_oklab(m.bg.unwrap_or([0.0; 3]))[0];
        assert!((fl - bl).abs() >= 0.299);
    }

    #[test]
    fn cube_levels() {
        assert_eq!(xterm256(16), (0, 0, 0));
        assert_eq!(xterm256(231), (255, 255, 255));
        assert_eq!(xterm256(196), (255, 0, 0));
        assert_eq!(xterm256(244), (128, 128, 128));
    }
}
