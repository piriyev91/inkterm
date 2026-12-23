//! The ready-made themes (docs/specs/ready-themes.md): one table of colours and an effect each.
//! A theme is a value of `appearance.scheme`, beside `paper` and `night`. It stands on one of
//! these two ([`ReadyTheme::scheme`]), which decides how light and ink behave; the theme
//! brings its own paper, light, inks and lamp.

use super::color::{Rgb, hex};
use super::look::Scheme;

/// What a theme draws on its sheet. The numbers are the shader's (`shaders/lamp_common.wgsl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing.
    None = 0,
    /// Drafting lines under the text.
    Grid = 1,
    /// Dark lines across the sheet, over the text.
    Scan = 2,
    /// Stars in the shadow, never beside a letter.
    Stars = 3,
}

/// One ready-made theme. Colours are sRGB `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadyTheme {
    /// The value of `appearance.scheme`.
    pub name: &'static str,
    /// The scheme it stands on: light paper with dark ink, or dark paper with light ink.
    pub scheme: Scheme,
    /// The paper under white light.
    pub paper: u32,
    /// The lamp's light.
    pub light: u32,
    /// The light on the right of the lamp, when it differs.
    pub light_right: Option<u32>,
    /// The light in the shadow (`lamp.bottom.floor` overrides it).
    pub floor: f32,
    /// Default ink.
    pub ink: u32,
    /// The inks of colours 0..=15.
    pub inks: [u32; 16],
    /// How far the other colours a program sends turn to the ink's hue (0..1).
    pub tint: f32,
    /// The lamp's body.
    pub body: u32,
    /// The lamp's two dots.
    pub dots: u32,
    /// What it draws on the sheet.
    pub effect: Effect,
}

impl ReadyTheme {
    /// The theme called `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<&'static Self> {
        READY.iter().find(|t| t.name == name)
    }

    /// The paper as seen in the middle of the light (linear RGB).
    #[must_use]
    pub fn lit_paper(&self) -> Rgb {
        let (p, l) = (hex(self.paper), hex(self.light));
        let r = self.light_right.map_or(l, hex);
        std::array::from_fn(|i| p[i] * (l[i] + r[i]) / 2.0)
    }
}

/// The themes, in the order of the Settings menu.
pub static READY: [ReadyTheme; 9] = [
    ReadyTheme {
        name: "dusk",
        // Warm night, after the owner's picture.
        scheme: Scheme::Night,
        paper: 0x47_43_41,
        light: 0xF9_E3_DD,
        light_right: None,
        floor: 0.39,
        ink: 0xF0_E6_D8,
        inks: [
            0x9E_94_8B, 0xFE_9C_93, 0xA4_CC_92, 0xF2_C1_4E, 0x9C_C0_E6, 0xE0_A8_CE, 0x8F_CA_C4,
            0xDD_D2_C5, 0xB9_AD_A1, 0xF0_B1_A7, 0xBF_D5_AB, 0xF1_CE_7E, 0xB9_CD_E1, 0xE3_BC_D0,
            0xB1_D4_CB, 0xF8_F3_EC,
        ],
        tint: 0.0,
        body: 0x6B_51_40,
        dots: 0xF7_B0_4A,
        effect: Effect::None,
    },
    ReadyTheme {
        name: "blueprint",
        // Pale lines on blue drafting paper, with its grid.
        scheme: Scheme::Night,
        paper: 0x1F_4C_8A,
        light: 0xE6_F2_FF,
        light_right: None,
        floor: 0.42,
        ink: 0xEA_F4_FF,
        inks: [
            0x8F_AD_D3, 0xFF_B4_AA, 0x9B_E8_C0, 0xFF_D1_66, 0x9F_DC_FF, 0xF3_B8_E6, 0x9B_EE_F0,
            0xD7_E6_F8, 0xB4_CD_EA, 0xF8_C8_C5, 0xB7_EC_D6, 0xF8_DD_9C, 0xB9_E4_FF, 0xF0_CD_EF,
            0xB7_F0_F5, 0xF5_FA_FF,
        ],
        tint: 0.0,
        body: 0x0D_27_47,
        dots: 0xDF_F0_FF,
        effect: Effect::Grid,
    },
    ReadyTheme {
        name: "emerald",
        // The maze: green marble under golden light.
        scheme: Scheme::Night,
        paper: 0x1F_51_41,
        light: 0xFF_F0_C8,
        light_right: None,
        floor: 0.32,
        ink: 0xF3_E7_C4,
        inks: [
            0x95_B0_94, 0xFF_B0_9A, 0x9B_E8_B8, 0xEE_C6_5E, 0x9A_D8_E4, 0xE8_B6_D8, 0x8F_E6_D6,
            0xE0_DE_BC, 0xBC_CD_AE, 0xFB_C3_A9, 0xBA_E8_BC, 0xF0_D2_82, 0xB9_DD_D9, 0xEC_C7_D1,
            0xB2_E6_D0, 0xF9_F3_E2,
        ],
        tint: 0.0,
        body: 0x8A_6A_24,
        dots: 0xF7_C4_5A,
        effect: Effect::None,
    },
    ReadyTheme {
        name: "darkroom",
        // A photographer's red safelight.
        scheme: Scheme::Night,
        paper: 0x5C_1D_1A,
        light: 0xFF_C4_B6,
        light_right: None,
        floor: 0.40,
        ink: 0xFF_D9_CF,
        inks: [
            0xBE_85_7D, 0xFF_9D_8F, 0xDC_C7_93, 0xFF_BD_6B, 0xEC_B4_CD, 0xFF_A0_C0, 0xE6_C3_B8,
            0xF1_C7_BD, 0xD8_A6_9C, 0xFF_B2_A5, 0xE8_CD_A8, 0xFF_C7_8E, 0xF3_C1_CE, 0xFF_B4_C5,
            0xEF_CB_C0, 0xFF_EC_E7,
        ],
        tint: 0.6,
        body: 0x3A_0D_0B,
        dots: 0xFF_5A_48,
        effect: Effect::None,
    },
    ReadyTheme {
        name: "phosphor",
        // An old amber monitor with scan lines.
        scheme: Scheme::Night,
        paper: 0x33_27_0B,
        light: 0xFF_D8_90,
        light_right: None,
        floor: 0.42,
        ink: 0xFF_BE_45,
        inks: [
            0xA7_81_3F, 0xFF_9A_5E, 0xDC_C6_50, 0xFF_E4_9A, 0xEC_B2_6E, 0xF0_A0_70, 0xD8_C8_80,
            0xEA_B0_43, 0xC4_95_3E, 0xFF_A7_55, 0xE8_C3_4C, 0xFF_D7_7C, 0xF3_B6_60, 0xF5_AB_61,
            0xE6_C5_6B, 0xFF_DF_A2,
        ],
        tint: 0.7,
        body: 0x5A_40_10,
        dots: 0xFF_BE_45,
        effect: Effect::Scan,
    },
    ReadyTheme {
        name: "aurora",
        // Two lights: green on the left of the lamp, violet on the right.
        scheme: Scheme::Night,
        paper: 0x2B_3A_49,
        light: 0xB4_FF_E2,
        light_right: Some(0xD9_BA_FF),
        floor: 0.38,
        ink: 0xEE_FC_FF,
        inks: [
            0x9B_B5_C1, 0xFF_A2_9A, 0xA2_F5_C8, 0xFF_D9_86, 0xB3_D4_FF, 0xE6_B8_FF, 0x8F_F0_E6,
            0xDD_EE_F3, 0xBD_D3_DE, 0xFF_C6_BC, 0xBD_F7_DB, 0xF9_E5_B0, 0xC8_E2_FF, 0xE9_D0_FF,
            0xB0_F4_EF, 0xF7_FE_FF,
        ],
        tint: 0.0,
        body: 0x1A_34_40,
        dots: 0x8D_FF_D6,
        effect: Effect::None,
    },
    ReadyTheme {
        name: "cosmos",
        // Stars come out where the lamp does not reach.
        scheme: Scheme::Night,
        paper: 0x3A_36_68,
        light: 0xDF_E0_FF,
        light_right: None,
        floor: 0.31,
        ink: 0xEC_EB_FF,
        inks: [
            0x9C_9A_C3, 0xFF_A3_B5, 0x9B_E8_C8, 0xFF_D3_6B, 0xB0_C2_FF, 0xE2_B0_FF, 0x96_E0_F0,
            0xD9_D8_F2, 0xB6_B4_DA, 0xF8_BC_CF, 0xB7_E9_DB, 0xF8_DB_9F, 0xC5_D0_FF, 0xE6_C5_FF,
            0xB4_E4_F5, 0xF6_F5_FF,
        ],
        tint: 0.0,
        body: 0x6A_62_B0,
        dots: 0xF7_D0_8A,
        effect: Effect::Stars,
    },
    ReadyTheme {
        name: "parchment",
        // An old manuscript by candle light.
        scheme: Scheme::Paper,
        paper: 0xF6_E6_C4,
        light: 0xFF_F0_D2,
        light_right: None,
        floor: 0.76,
        ink: 0x2A_18_0A,
        inks: [
            0x2A_18_0A, 0x86_1C_12, 0x2F_4A_0D, 0x5C_36_00, 0x1A_3F_62, 0x6B_1F_55, 0x14_50_4F,
            0x52_3A_22, 0x5F_48_2F, 0x91_30_24, 0x43_5A_1F, 0x6B_48_14, 0x30_50_6C, 0x79_33_60,
            0x2B_5F_5B, 0x3A_26_14,
        ],
        tint: 0.0,
        body: 0x4A_2F_17,
        dots: 0xF7_B0_4A,
        effect: Effect::None,
    },
    ReadyTheme {
        name: "sakura",
        // Pale pink paper with plum ink.
        scheme: Scheme::Paper,
        paper: 0xFB_E0_E6,
        light: 0xFF_F4_F2,
        light_right: None,
        floor: 0.78,
        ink: 0x33_13_28,
        inks: [
            0x33_13_28, 0x8C_12_38, 0x1F_4A_34, 0x66_35_00, 0x2C_3A_80, 0x7C_1A_66, 0x17_50_5C,
            0x5C_38_52, 0x69_45_5E, 0x97_27_49, 0x35_59_46, 0x75_46_17, 0x41_4B_8A, 0x89_2E_73,
            0x2E_5E_6A, 0x43_22_39,
        ],
        tint: 0.0,
        body: 0x5B_2A_48,
        dots: 0xF7_9A_B0,
        effect: Effect::None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::color::{contrast, luminance, mul};
    use crate::model::look::{EffectiveLook, Look, ThemeKind};
    use crate::model::palette::{ColorMode, TermColor, map_fg};

    fn look(t: &'static ReadyTheme) -> Look {
        Look {
            ready: Some(t),
            ..Look::default()
        }
    }

    /// Contrast of `ink` on the sheet at light `l`, the worse of the theme's lights.
    fn at(eff: &EffectiveLook, ink: Rgb, l: f32) -> f32 {
        let paper_l = if eff.night { l * l } else { l };
        [Some(eff.light_colour), eff.light_right]
            .into_iter()
            .flatten()
            .map(|light| {
                contrast(
                    luminance(mul(eff.theme.paper, light)) * paper_l,
                    luminance(mul(ink, light)) * l,
                )
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn every_ink_reads_in_the_light_and_in_the_shadow() {
        let mut bad = Vec::new();
        for t in &READY {
            let eff = look(t).effective();
            let mut check = |name: String, ink: Rgb, lit: f32, dark: f32| {
                let (a, b) = (at(&eff, ink, 1.0), at(&eff, ink, eff.floor));
                if a < lit || b < dark {
                    bad.push(format!("{} {name}: {a:.2} {b:.2}", t.name));
                }
            };
            check("ink".into(), eff.default_ink(), 7.0, 4.5);
            for i in 0..16u8 {
                let ink = map_fg(TermColor::Indexed(i), ColorMode::Ink, eff.inks());
                let (lit, dark) = if i == 0 || i == 8 {
                    (3.0, 2.4)
                } else {
                    (4.5, 3.0)
                };
                check(format!("ink {i}"), ink, lit, dark);
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// The default ink stays readable where a 100 pt grid line crosses it (`grid_line` in
    /// `shaders/pass_b.wgsl`: 0.07 of the line colour).
    #[test]
    fn ink_reads_over_the_grid() {
        let t = ReadyTheme::parse("blueprint").unwrap();
        let mut eff = look(t).effective();
        let line = [0.514_917_7, 0.715_693_5, 1.0];
        for (p, l) in eff.theme.paper.iter_mut().zip(line) {
            *p += (l - *p) * 0.07;
        }
        for l in [1.0, eff.floor] {
            let c = at(&eff, eff.default_ink(), l);
            assert!(c >= 4.5, "{l}: {c:.2}");
        }
    }

    #[test]
    fn the_light_still_stands_out() {
        use crate::model::color::linear_to_oklab;
        for t in &READY {
            let eff = look(t).effective();
            let l = if eff.night {
                eff.floor * eff.floor
            } else {
                eff.floor
            };
            let lit = t.lit_paper();
            let step = linear_to_oklab(lit)[0] - linear_to_oklab(lit.map(|c| c * l))[0];
            assert!(step >= 0.05, "{}: {step:.3}", t.name);
        }
    }

    #[test]
    fn only_the_lamp_theme_draws_them_and_plain_mode_drops_the_effect() {
        for t in &READY {
            assert_eq!(ReadyTheme::parse(t.name), Some(t));
            let eff = look(t).effective();
            assert_eq!((eff.scheme(), eff.effect), (t.scheme, t.effect));
            let day = Look {
                theme: ThemeKind::Daylight,
                ..look(t)
            }
            .effective();
            assert!(day.ready.is_none() && !day.night && day.effect == Effect::None);
            for (plain, increase_contrast) in [(true, false), (false, true)] {
                let calm = Look {
                    plain,
                    increase_contrast,
                    ..look(t)
                }
                .effective();
                assert_eq!((calm.ready, calm.effect), (Some(t), Effect::None));
            }
        }
        assert_eq!(ReadyTheme::parse("night"), None);
    }

    #[test]
    fn a_monochrome_theme_pulls_program_colours_to_its_hue() {
        let blue = TermColor::Rgb(80, 120, 255);
        let of = |name| {
            let eff = look(ReadyTheme::parse(name).unwrap()).effective();
            map_fg(blue, ColorMode::Ink, eff.inks())
        };
        let (amber, night) = (of("phosphor"), of("dusk"));
        assert!(amber[0] > amber[2], "{amber:?}");
        assert!(night[2] > night[0], "{night:?}");
    }
}
