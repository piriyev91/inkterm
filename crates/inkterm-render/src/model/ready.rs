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
    /// Halftone dots in the shadow, never beside a letter.
    Dots = 4,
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
    /// It has a picture, `assets/themes/<name>.webp` ([`crate::picture`]). `paper` is then the
    /// plain sheet without it (plain mode, sidebar tones) and what it is held to behind text.
    pub picture: bool,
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

pub use super::ready_table::READY;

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

    /// Contrast of `ink` on the sheet at light `l`, the worst of the theme's lights and, with a
    /// picture, of the two ways the paper is lit: the picture is held to it lit linearly.
    fn at(eff: &EffectiveLook, ink: Rgb, l: f32) -> f32 {
        at_paper(eff, eff.theme.paper, ink, l)
    }

    fn at_paper(eff: &EffectiveLook, paper: Rgb, ink: Rgb, l: f32) -> f32 {
        let squared = if eff.night { l * l } else { l };
        let linear = if eff.picture { l } else { squared };
        [Some(eff.light_colour), eff.light_right]
            .into_iter()
            .flatten()
            .flat_map(|light| [(light, squared), (light, linear)])
            .map(|(light, paper_l)| {
                contrast(
                    luminance(mul(paper, light)) * paper_l,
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

    fn with_shadow(base: Look, shadow: f32) -> EffectiveLook {
        let mut look = base;
        look.background.shadow = shadow;
        look.effective()
    }

    /// `background.shadow` never costs the rules of the shadow: at 0 the floor rises, at 1 the
    /// paper darkens as far as the inks allow.
    #[test]
    fn every_ink_reads_at_every_shadow() {
        let strict = |scheme| {
            let mut l = Look {
                scheme,
                ..Look::default()
            };
            l.lamp.bottom.gates = crate::model::look::BottomGates::Strict;
            l
        };
        let own = [strict(Scheme::Paper), strict(Scheme::Night)];
        let mut bad = Vec::new();
        for base in READY.iter().map(look).chain(own) {
            let name = base.ready.map_or(base.scheme.name(), |t| t.name);
            for s in [0.0, 0.25, 0.75, 1.0] {
                let eff = with_shadow(base, s);
                let low = eff.floor.max(eff.lamp.ambient);
                for l in [low, low.max(eff.shade.from), 1.0] {
                    let share = 1.0
                        - ((l - eff.shade.from) / (eff.shade.to - eff.shade.from)).clamp(0.0, 1.0);
                    let paper = eff.theme.paper.map(|c| c * (1.0 - eff.shade.sheet * share));
                    for i in 0..=16u8 {
                        let (ink, need) = match i {
                            16 => (eff.default_ink(), 4.5),
                            0 | 8 => (
                                map_fg(TermColor::Indexed(i), ColorMode::Ink, eff.inks()),
                                2.4,
                            ),
                            _ => (
                                map_fg(TermColor::Indexed(i), ColorMode::Ink, eff.inks()),
                                3.0,
                            ),
                        };
                        let c = at_paper(&eff, paper, ink, l);
                        // The originals' colours have their own, older rules.
                        if c < need - 0.01 && (base.ready.is_some() || i == 16) {
                            bad.push(format!("{name} {s} ink {i} at {l:.2}: {c:.2}"));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn the_shadow_setting_goes_from_no_shadow_to_black() {
        use crate::model::look::Shade;
        for t in &READY {
            let half = with_shadow(look(t), 0.5);
            assert_eq!(
                (half.floor, half.shade),
                (t.floor, Shade::NONE),
                "{}",
                t.name
            );
            let none = with_shadow(look(t), 0.0);
            assert!(none.floor > 0.9 && none.shade.effect == 0.0, "{}", t.name);
            let full = with_shadow(look(t), 1.0).shade;
            if t.scheme == Scheme::Night {
                assert_eq!((full.sheet, full.chrome), (1.0, 1.0));
            } else {
                assert!(
                    full.sheet > 0.15 && full.chrome <= full.sheet,
                    "{} {full:?}",
                    t.name
                );
            }
            assert!(full.to < 1.0 && full.from < full.to);
        }
        let calm = Look {
            increase_contrast: true,
            ..look(&READY[0])
        };
        assert_eq!(with_shadow(calm, 1.0).shade, Shade::NONE);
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
            assert_eq!(eff.picture, t.picture);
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
                assert!(!calm.picture);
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
