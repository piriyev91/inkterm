//! Look settings (SPEC 3.3 - 3.5, 3.10) and their effective values after theme and plain-mode
//! overrides. The effective values are what both the CPU model and the shaders consume.

use super::color::{Rgb, hex, linear_to_oklab, luminance, mix, oklab_to_linear};

/// Theme selection (SPEC 3.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    /// Dark scene lit by the lamp (default).
    Lamp,
    /// Light scene, lamp disabled by default.
    Daylight,
}

impl ThemeKind {
    /// Colours and defaults of the theme.
    #[must_use]
    pub fn theme(self) -> Theme {
        match self {
            Self::Lamp => Theme {
                kind: self,
                desk: hex(0x0F_0B_0A),
                paper: hex(0xEA_DB_D0),
                vignette: 0.55,
                lamp_enabled_default: true,
            },
            Self::Daylight => Theme {
                kind: self,
                desk: hex(0xCF_C6_B8),
                paper: hex(0xEF_E6_D6),
                vignette: 0.15,
                lamp_enabled_default: false,
            },
        }
    }

    /// Parses `lamp` / `daylight`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "lamp" => Some(Self::Lamp),
            "daylight" => Some(Self::Daylight),
            _ => None,
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Lamp => "lamp",
            Self::Daylight => "daylight",
        }
    }
}

/// Theme colours (linear RGB).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Which theme.
    pub kind: ThemeKind,
    /// Desk (area around sheets).
    pub desk: Rgb,
    /// Paper albedo.
    pub paper: Rgb,
    /// `appearance.vignette` default.
    pub vignette: f32,
    /// Whether `lamp.enabled` defaults to on in this theme.
    pub lamp_enabled_default: bool,
}

/// Lamp parameters of SPEC 3.3 (lengths in points or cell heights as documented there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampParams {
    /// 0..1, maps linearly to `rx` = 260..900 pt; `ry = 0.8 * rx`.
    pub coverage: f32,
    /// Peak intensity, 0.3..1.6.
    pub brightness: f32,
    /// Lamp colour from `#FFE9D6` (0) to `#FFB98A` (1).
    pub warmth: f32,
    /// Light floor, 0.05..0.6.
    pub ambient: f32,
    /// Lamp distance below the cursor cell in cell heights, 0..6.
    pub drop: f32,
    /// Half opening angle of the fan in degrees from vertical, 40..90.
    pub half_angle: f32,
    /// Softness of the fan side edge in degrees, 2..30.
    pub edge: f32,
    /// Radius of the round glow around the lamp in cell heights, 0..8.
    pub core_radius: f32,
    /// Half-height of the cursor-row band in cell heights, 0..3.
    pub band_height: f32,
    /// Fraction of light outside the fan, 0..0.3.
    pub spill: f32,
    /// Reach below the lamp relative to above, 0.05..0.15.
    pub below_ratio: f32,
    /// Weight of the long soft tail, 0..1.
    pub tail: f32,
    /// Flicker amplitude, 0..0.05.
    pub flicker: f32,
    /// Follow time constant in ms, 0..400.
    pub follow_ms: f32,
    /// Extra multiplier for unfocused panes.
    pub unfocused_dim: f32,
    /// Wide round light when there is no meaningful cursor.
    pub reading_mode: bool,
}

impl Default for LampParams {
    fn default() -> Self {
        Self {
            coverage: 0.50,
            brightness: 1.00,
            warmth: 0.55,
            ambient: 0.16,
            drop: 3.5,
            half_angle: 76.0,
            edge: 12.0,
            core_radius: 4.0,
            band_height: 0.9,
            spill: 0.06,
            below_ratio: 0.12,
            tail: 0.35,
            flicker: 0.015,
            follow_ms: 120.0,
            unfocused_dim: 0.85,
            reading_mode: true,
        }
    }
}

impl LampParams {
    /// Clamps every parameter to its documented range (SPEC 3.3 table).
    pub fn clamp(&mut self) {
        self.coverage = self.coverage.clamp(0.0, 1.0);
        self.brightness = self.brightness.clamp(0.3, 1.6);
        self.warmth = self.warmth.clamp(0.0, 1.0);
        self.ambient = self.ambient.clamp(0.05, 0.6);
        self.drop = self.drop.clamp(0.0, 6.0);
        self.half_angle = self.half_angle.clamp(40.0, 90.0);
        self.edge = self.edge.clamp(2.0, 30.0);
        self.core_radius = self.core_radius.clamp(0.0, 8.0);
        self.band_height = self.band_height.clamp(0.0, 3.0);
        self.spill = self.spill.clamp(0.0, 0.3);
        self.below_ratio = self.below_ratio.clamp(0.05, 0.15);
        self.tail = self.tail.clamp(0.0, 1.0);
        self.flicker = self.flicker.clamp(0.0, 0.05);
        self.follow_ms = self.follow_ms.clamp(0.0, 400.0);
        self.unfocused_dim = self.unfocused_dim.clamp(0.5, 1.0);
    }

    /// `rx` in points.
    #[must_use]
    pub fn rx_pt(&self) -> f32 {
        260.0 + (900.0 - 260.0) * self.coverage
    }

    /// Lamp colour (linear RGB), interpolated in linear RGB by `warmth`.
    #[must_use]
    pub fn colour(&self) -> Rgb {
        mix(hex(0xFF_E9_D6), hex(0xFF_B9_8A), self.warmth)
    }
}

/// Ink style (SPEC 3.5 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InkStyle {
    /// Light perturbation.
    Fresh,
    /// Default.
    Seasoned,
    /// Reduced legibility, opt-in.
    Worn,
    /// No perturbation.
    Clean,
}

/// Numeric parameters of an ink style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkStyleParams {
    /// Lowest density (alpha multiplier).
    pub density_min: f32,
    /// Highest density.
    pub density_max: f32,
    /// Max offset x in device px.
    pub offset_x: f32,
    /// Max offset y in device px.
    pub offset_y: f32,
    /// Max rotation in degrees.
    pub rotation_deg: f32,
    /// Edge bleed blur radius in device px.
    pub bleed_px: f32,
    /// Ribbon texture strength (alpha noise inside the glyph).
    pub ribbon: f32,
}

impl InkStyle {
    /// All styles, in key order 1..4.
    pub const ALL: [Self; 4] = [Self::Fresh, Self::Seasoned, Self::Worn, Self::Clean];

    /// Table values.
    #[must_use]
    pub fn params(self) -> InkStyleParams {
        match self {
            Self::Fresh => InkStyleParams {
                density_min: 0.94,
                density_max: 1.00,
                offset_x: 0.15,
                offset_y: 0.20,
                rotation_deg: 0.2,
                bleed_px: 0.35,
                ribbon: 0.04,
            },
            Self::Seasoned => InkStyleParams {
                density_min: 0.90,
                density_max: 1.00,
                offset_x: 0.30,
                offset_y: 0.45,
                rotation_deg: 0.5,
                bleed_px: 0.50,
                ribbon: 0.09,
            },
            Self::Worn => InkStyleParams {
                density_min: 0.78,
                density_max: 0.96,
                offset_x: 0.45,
                offset_y: 0.70,
                rotation_deg: 0.9,
                bleed_px: 0.70,
                ribbon: 0.18,
            },
            Self::Clean => InkStyleParams {
                density_min: 1.0,
                density_max: 1.0,
                offset_x: 0.0,
                offset_y: 0.0,
                rotation_deg: 0.0,
                bleed_px: 0.0,
                ribbon: 0.0,
            },
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Seasoned => "seasoned",
            Self::Worn => "worn",
            Self::Clean => "clean",
        }
    }

    /// Parses a config name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|st| st.name() == s)
    }

    /// Small stable index (atlas key, shader uniform).
    #[must_use]
    pub fn index(self) -> u32 {
        match self {
            Self::Fresh => 0,
            Self::Seasoned => 1,
            Self::Worn => 2,
            Self::Clean => 3,
        }
    }
}

/// Default foreground ink (palette index 0, SPEC 3.6).
pub const INK_BLACK: u32 = 0x1A_12_10;
/// Emissive ink base colour (SPEC 3.5).
pub const EMISSIVE_CREAM: u32 = 0xCD_B9_A6;
/// Lowest luminance an emissive ink may have (SPEC 3.5).
pub const EMISSIVE_MIN_Y: f32 = 0.45;
/// How far emissive ink moves toward the ink colour's hue in OKLab a/b.
pub const EMISSIVE_HUE_SHIFT: f32 = 0.5;

/// Emissive ink for a given (linear) ink colour: cream, hue-shifted toward the ink colour,
/// luminance never below [`EMISSIVE_MIN_Y`]. The WGSL twin is `emissive_for` in
/// `shaders/pass_b.wgsl`; keep them identical.
#[must_use]
pub fn emissive_for(ink: Rgb) -> Rgb {
    let cream = linear_to_oklab(hex(EMISSIVE_CREAM));
    let ink_lab = linear_to_oklab(ink);
    let mut lab = [
        cream[0],
        cream[1] + EMISSIVE_HUE_SHIFT * ink_lab[1],
        cream[2] + EMISSIVE_HUE_SHIFT * ink_lab[2],
    ];
    let mut rgb = oklab_to_linear(lab);
    // Raise L until the luminance floor holds (a few steps are enough in practice).
    for _ in 0..8 {
        if luminance(rgb) >= EMISSIVE_MIN_Y {
            break;
        }
        lab[0] += 0.02;
        rgb = oklab_to_linear(lab);
    }
    rgb
}

/// User-facing look settings (a subset of the config of SPEC 7 used by the renderer).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Active theme.
    pub theme: ThemeKind,
    /// `lamp.enabled`; `None` = theme default.
    pub lamp_enabled: Option<bool>,
    /// Lamp parameters.
    pub lamp: LampParams,
    /// `appearance.plain`.
    pub plain: bool,
    /// `appearance.vignette` override.
    pub vignette: Option<f32>,
    /// `ink.style`.
    pub style: InkStyle,
    /// `ink.darkness`.
    pub darkness: f32,
    /// `ink.glow_in_shadow`.
    pub glow_in_shadow: bool,
    /// `ink.glow_hysteresis`.
    pub glow_hysteresis: f32,
    /// `paper.texture`.
    pub texture: f32,
    /// Flicker switch of the prototype (amplitude itself is `lamp.flicker`).
    pub flicker_on: bool,
    /// Vignette of the lamp theme when `vignette` is not overridden (theme property; the
    /// "ref" preset changes it, daylight keeps its own).
    pub lamp_theme_vignette: f32,
}

/// Named starting points for the M0 tuning review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// The defaults of SPEC 3.3 / 3.10.
    Spec,
    /// Tuned toward the reference screenshots (near-black scene, small bright pool opening
    /// upward from the typing point). Not a spec default: proposed at the M0 review.
    Ref,
}

impl Preset {
    /// Config-style name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Spec => "spec",
            Self::Ref => "ref",
        }
    }

    /// Parses `spec` / `ref`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "spec" => Some(Self::Spec),
            "ref" => Some(Self::Ref),
            _ => None,
        }
    }
}

/// Lamp parameters and lamp-theme vignette of the "ref" preset.
#[must_use]
pub fn ref_preset_lamp() -> (LampParams, f32) {
    (
        LampParams {
            coverage: REF_COVERAGE,
            brightness: REF_BRIGHTNESS,
            ambient: REF_AMBIENT,
            half_angle: REF_HALF_ANGLE,
            edge: REF_EDGE,
            tail: REF_TAIL,
            drop: REF_DROP,
            core_radius: REF_CORE_RADIUS,
            ..LampParams::default()
        },
        REF_VIGNETTE,
    )
}

const REF_COVERAGE: f32 = 0.22;
const REF_BRIGHTNESS: f32 = 1.5;
const REF_AMBIENT: f32 = 0.05;
const REF_HALF_ANGLE: f32 = 52.0;
const REF_EDGE: f32 = 7.0;
const REF_TAIL: f32 = 0.20;
const REF_VIGNETTE: f32 = 0.80;
const REF_DROP: f32 = 2.5;
const REF_CORE_RADIUS: f32 = 3.0;

impl Look {
    /// The look of a preset (lamp theme, other settings default).
    #[must_use]
    pub fn preset(p: Preset) -> Self {
        match p {
            Preset::Spec => Self::default(),
            Preset::Ref => {
                let (lamp, vignette) = ref_preset_lamp();
                Self {
                    lamp,
                    lamp_theme_vignette: vignette,
                    ..Self::default()
                }
            }
        }
    }

    /// Applies a preset's lamp parameters and lamp-theme vignette, keeping theme, style,
    /// plain mode and switches.
    pub fn apply_preset(&mut self, p: Preset) {
        let base = Self::preset(p);
        self.lamp = base.lamp;
        self.lamp_theme_vignette = base.lamp_theme_vignette;
        self.vignette = None;
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: ThemeKind::Lamp,
            lamp_enabled: None,
            lamp: LampParams::default(),
            plain: false,
            vignette: None,
            style: InkStyle::Seasoned,
            darkness: 1.0,
            glow_in_shadow: true,
            glow_hysteresis: 1.10,
            texture: 1.0,
            flicker_on: true,
            lamp_theme_vignette: ThemeKind::Lamp.theme().vignette,
        }
    }
}

/// Look after applying theme defaults, daylight overrides and plain mode (SPEC 3.3, 3.10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectiveLook {
    /// Theme colours.
    pub theme: Theme,
    /// Lamp darkness active (`false` = `light = 1` everywhere, neutral white light).
    pub lamp_on: bool,
    /// Lamp parameters with theme overrides applied.
    pub lamp: LampParams,
    /// Light colour: lamp colour when on, `(1, 1, 1)` when off.
    pub light_colour: Rgb,
    /// Vignette strength.
    pub vignette: f32,
    /// Ink style.
    pub style: InkStyle,
    /// Ink darkness multiplier.
    pub darkness: f32,
    /// Emissive ink allowed.
    pub glow: bool,
    /// Hysteresis factor.
    pub hysteresis: f32,
    /// Paper texture amplitude scale.
    pub texture: f32,
    /// Flicker amplitude (0 = off).
    pub flicker_amp: f32,
}

impl Look {
    /// Resolves overrides.
    #[must_use]
    pub fn effective(&self) -> EffectiveLook {
        let theme = self.theme.theme();
        let mut lamp = self.lamp;
        lamp.clamp();
        let enabled = self.lamp_enabled.unwrap_or(theme.lamp_enabled_default);
        let daylight = theme.kind == ThemeKind::Daylight;
        if daylight {
            // Daylight with the lamp on is a gentle warm highlight (SPEC 3.10).
            lamp.ambient = 0.80;
            lamp.brightness = 0.25;
        }
        let lamp_on = enabled && !self.plain;
        let vignette = if self.plain {
            0.0
        } else {
            let theme_default = match theme.kind {
                ThemeKind::Lamp => self.lamp_theme_vignette,
                ThemeKind::Daylight => theme.vignette,
            };
            self.vignette.unwrap_or(theme_default).clamp(0.0, 1.0)
        };
        EffectiveLook {
            theme,
            lamp_on,
            lamp,
            light_colour: if lamp_on { lamp.colour() } else { [1.0; 3] },
            vignette,
            style: if self.plain {
                InkStyle::Clean
            } else {
                self.style
            },
            darkness: self.darkness.clamp(0.6, 1.2),
            glow: lamp_on && !daylight && self.glow_in_shadow,
            hysteresis: self.glow_hysteresis.clamp(1.0, 1.25),
            texture: if self.plain {
                0.0
            } else {
                self.texture.clamp(0.0, 2.0)
            },
            flicker_amp: if lamp_on && self.flicker_on {
                lamp.flicker
            } else {
                0.0
            },
        }
    }
}
