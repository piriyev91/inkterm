//! Colour mapping of SPEC 3.6: ink palette for the 16 ANSI colours, OKLab tone mapping for
//! 256-colour and truecolor, washes for backgrounds, and the per-cell contrast guard.

use super::color::{Rgb, hex, linear_to_oklab, oklab_to_linear, srgb8};
use super::look::{NIGHT_INK, Scheme};
use super::ready::ReadyTheme;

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

/// The night ink palette for indices 0..=15 (SPEC 1.1, D308). Replaces [`INK_PALETTE`] in the
/// night scheme: "black" is a dim warm grey (visible on the dark paper), "white" a light ink.
pub const NIGHT_INK_PALETTE: [u32; 16] = [
    0x8E_84_7C, 0xFA_9E_8C, 0xA6_C8_86, 0xE6_C4_74, 0x9C_BA_EE, 0xE2_A2_D2, 0x84_C8_C8, 0xCF_C5_B8,
    0xA8_9E_96, 0xFF_B6_A8, 0xBE_DA_A0, 0xF2_DA_98, 0xAB_C6_F0, 0xE8_B4_DC, 0xA6_DC_DC, 0xFA_F4_EA,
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

/// Tone map of a colour: OKLab `L = l0 + l1 * L_in`, chroma scaled by `chroma`.
fn tone_map(c: Rgb, chroma: f32, l0: f32, l1: f32) -> Rgb {
    let lab = linear_to_oklab(c);
    oklab_to_linear([l0 + l1 * lab[0], lab[1] * chroma, lab[2] * chroma])
}

/// Where inks come from: a scheme's palette, or a ready-made theme standing on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inks {
    /// The scheme: light paper or dark.
    pub scheme: Scheme,
    /// The theme, when one is drawn.
    pub ready: Option<&'static ReadyTheme>,
}

impl From<Scheme> for Inks {
    fn from(scheme: Scheme) -> Self {
        Self {
            scheme,
            ready: None,
        }
    }
}

impl Inks {
    /// The default ink.
    #[must_use]
    pub fn default_ink(self) -> u32 {
        match (self.ready, self.scheme) {
            (Some(t), _) => t.ink,
            (None, Scheme::Paper) => INK_PALETTE[0],
            (None, Scheme::Night) => NIGHT_INK,
        }
    }

    /// The ink of colour `index` (0..=15).
    #[must_use]
    pub fn indexed(self, index: usize) -> u32 {
        match (self.ready, self.scheme) {
            (Some(t), _) => t.inks[index],
            (None, Scheme::Paper) => INK_PALETTE[index],
            (None, Scheme::Night) => NIGHT_INK_PALETTE[index],
        }
    }

    /// `c` (linear RGB) with its hue moved toward the default ink's by the theme's tint.
    fn tinted(self, c: Rgb) -> Rgb {
        let Some(t) = self.ready.filter(|t| t.tint > 0.0) else {
            return c;
        };
        let (mut lab, ink) = (linear_to_oklab(c), linear_to_oklab(hex(t.ink)));
        for i in 1..3 {
            lab[i] += (ink[i] - lab[i]) * t.tint;
        }
        oklab_to_linear(lab)
    }
}

/// Foreground tone map `(l0, l1)` of a scheme (SPEC 3.6; night SPEC 1.1).
const fn fg_map(scheme: Scheme) -> (f32, f32) {
    match scheme {
        Scheme::Paper => (0.18, 0.34),
        Scheme::Night => (0.76, 0.22),
    }
}

/// Background tone map `(chroma, l0, l1)` of a scheme (SPEC 3.6; night SPEC 1.1).
const fn bg_map(scheme: Scheme) -> (f32, f32, f32) {
    match scheme {
        Scheme::Paper => (0.6, 0.62, 0.30),
        Scheme::Night => (0.6, 0.30, 0.25),
    }
}

/// Maps a foreground colour.
#[must_use]
pub fn map_fg(c: TermColor, mode: ColorMode, inks: impl Into<Inks>) -> Rgb {
    let inks = inks.into();
    let (l0, l1) = fg_map(inks.scheme);
    match (c, mode) {
        (TermColor::Default, _) => hex(inks.default_ink()),
        (TermColor::Indexed(i), ColorMode::Ink) if i < 16 => hex(inks.indexed(usize::from(i))),
        (TermColor::Indexed(i), ColorMode::Ink) => {
            let (r, g, b) = xterm256(i);
            inks.tinted(tone_map(srgb8(r, g, b), FG_CHROMA, l0, l1))
        }
        (TermColor::Rgb(r, g, b), ColorMode::Ink) => {
            inks.tinted(tone_map(srgb8(r, g, b), FG_CHROMA, l0, l1))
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
pub fn map_bg(c: TermColor, mode: ColorMode, inks: impl Into<Inks>) -> Option<Rgb> {
    let inks = inks.into();
    let src = match c {
        TermColor::Default => return None,
        TermColor::Indexed(i) => {
            let (r, g, b) = xterm256(i);
            srgb8(r, g, b)
        }
        TermColor::Rgb(r, g, b) => srgb8(r, g, b),
    };
    Some(match mode {
        ColorMode::Ink => {
            let (chroma, l0, l1) = bg_map(inks.scheme);
            inks.tinted(tone_map(src, chroma, l0, l1))
        }
        ColorMode::Exact => src,
    })
}

/// Maps a cell's pair and applies the contrast guard (OKLab L difference >= 0.30). Paper pushes
/// the ink darker first; night pushes it lighter first (SPEC 1.1), since its washes are dark.
#[must_use]
pub fn map_cell(
    fg: TermColor,
    bg: TermColor,
    mode: ColorMode,
    inks: impl Into<Inks>,
) -> MappedColors {
    let inks = inks.into();
    let f = map_fg(fg, mode, inks);
    let b = map_bg(bg, mode, inks);
    let Some(b) = b else {
        return MappedColors { fg: f, bg: None };
    };
    if mode == ColorMode::Exact {
        return MappedColors { fg: f, bg: Some(b) };
    }
    let mut fl = linear_to_oklab(f);
    let bl = linear_to_oklab(b);
    if (fl[0] - bl[0]).abs() < 0.30 {
        fl[0] = guard_l(bl[0], inks.scheme);
    }
    MappedColors {
        fg: oklab_to_linear(fl),
        bg: Some(b),
    }
}

/// Ink lightness that keeps the 0.30 OKLab separation from a wash of lightness `bl`.
/// Paper: darker if that stays in range, else lighter. Night: lighter if that stays in range,
/// else darker.
#[must_use]
pub fn guard_l(bl: f32, scheme: Scheme) -> f32 {
    match scheme {
        Scheme::Paper => {
            let down = bl - 0.30;
            if down >= 0.0 {
                down
            } else {
                (bl + 0.30).min(1.0)
            }
        }
        Scheme::Night => {
            let up = bl + 0.30;
            if up <= 1.0 { up } else { (bl - 0.30).max(0.0) }
        }
    }
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "exact colour constants come back unchanged from the mapping"
)]
mod tests {
    use super::*;

    #[test]
    fn ink_fg_is_dark() {
        for i in 16..=255u8 {
            let l =
                linear_to_oklab(map_fg(TermColor::Indexed(i), ColorMode::Ink, Scheme::Paper))[0];
            assert!(l <= 0.53, "index {i}: L {l}");
        }
    }

    #[test]
    fn guard_separates_fg_and_wash() {
        for scheme in [Scheme::Paper, Scheme::Night] {
            let m = map_cell(
                TermColor::Indexed(231),
                TermColor::Indexed(231),
                ColorMode::Ink,
                scheme,
            );
            let fl = linear_to_oklab(m.fg)[0];
            let bl = linear_to_oklab(m.bg.unwrap_or([0.0; 3]))[0];
            assert!((fl - bl).abs() >= 0.299, "{scheme:?}");
        }
    }

    #[test]
    fn night_guard_pushes_the_ink_lighter_first() {
        // Dark wash: the night ink goes up by 0.30 (SPEC 1.1).
        assert!((guard_l(0.40, Scheme::Night) - 0.70).abs() < 1e-6);
        // Wash too light for +0.30: the ink goes down instead.
        assert!((guard_l(0.90, Scheme::Night) - 0.60).abs() < 1e-6);
        // Paper keeps its order: darker first.
        assert!((guard_l(0.90, Scheme::Paper) - 0.60).abs() < 1e-6);
        assert!((guard_l(0.10, Scheme::Paper) - 0.40).abs() < 1e-6);
    }

    #[test]
    fn night_default_fg_is_night_ink() {
        let got = map_fg(TermColor::Default, ColorMode::Ink, Scheme::Night);
        assert_eq!(got, hex(NIGHT_INK));
        let exact = map_fg(TermColor::Default, ColorMode::Exact, Scheme::Night);
        assert_eq!(exact, hex(NIGHT_INK));
        // Paper keeps index 0 as the default ink.
        assert_eq!(
            map_fg(TermColor::Default, ColorMode::Ink, Scheme::Paper),
            hex(INK_PALETTE[0])
        );
    }

    #[test]
    fn night_palette_is_separate_from_paper() {
        assert_ne!(NIGHT_INK_PALETTE[0], INK_PALETTE[0]);
        for i in 0..16u8 {
            let got = map_fg(TermColor::Indexed(i), ColorMode::Ink, Scheme::Night);
            assert_eq!(got, hex(NIGHT_INK_PALETTE[usize::from(i)]), "index {i}");
        }
    }

    #[test]
    fn night_ink_fg_is_light_and_bg_is_dark() {
        for i in 16..=255u8 {
            let l =
                linear_to_oklab(map_fg(TermColor::Indexed(i), ColorMode::Ink, Scheme::Night))[0];
            assert!((0.76 - 1e-4..=0.98 + 1e-4).contains(&l), "index {i}: L {l}");
        }
        for i in 0..=255u8 {
            let l = linear_to_oklab(
                map_bg(TermColor::Indexed(i), ColorMode::Ink, Scheme::Night).unwrap_or([0.0; 3]),
            )[0];
            assert!(l <= 0.56, "index {i}: wash L {l}");
        }
    }

    #[test]
    fn cube_levels() {
        assert_eq!(xterm256(16), (0, 0, 0));
        assert_eq!(xterm256(231), (255, 255, 255));
        assert_eq!(xterm256(196), (255, 0, 0));
        assert_eq!(xterm256(244), (128, 128, 128));
    }
}
