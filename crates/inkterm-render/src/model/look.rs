//! Look settings (SPEC 3.3 - 3.5, 3.10) and their effective values after theme and plain-mode
//! overrides. The effective values are what both the CPU model and the shaders consume.

use super::color::{Rgb, contrast, hex, linear_to_oklab, luminance, mix, mul, oklab_to_linear};
use super::palette::Inks;
use super::ready::{Effect, ReadyTheme};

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

/// Colour scheme of the lamp theme (SPEC 3.10, D298). `Paper` is the light sheet with dark ink;
/// `Night` lights the sheet by `L^2` (black outside the lamp) and uses light ink. Ignored in
/// daylight (D313).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    /// Light paper, dark ink (default).
    #[default]
    Paper,
    /// Dark grey under the lamp, black outside it, light ink.
    Night,
}

impl Scheme {
    /// Parses `paper` / `night`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "paper" => Some(Self::Paper),
            "night" => Some(Self::Night),
            _ => None,
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Night => "night",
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

/// Light field model (`lamp.model`, SPEC 3.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LampModel {
    /// Fixture in the bottom padding under the cursor column (SPEC 3.3.2, default).
    #[default]
    Bottom,
    /// Cursor-anchored soft fan (SPEC 3.3, the M2 look).
    Fan,
}

impl LampModel {
    /// Parses `bottom` / `fan`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bottom" => Some(Self::Bottom),
            "fan" => Some(Self::Fan),
            _ => None,
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Fan => "fan",
        }
    }
}

/// `lamp.bottom.gates` (SPEC 3.3.2, 3.11): which contrast gates the bottom model keeps; the
/// light floor is derived from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BottomGates {
    /// No floor: corners as dark as the design mock; relaxed regression gates
    /// ([`RELAXED_GATES`]).
    Mock,
    /// Floor from G1 4.5:1 / G2 3.0:1.
    Midway,
    /// Floor from G1 7:1 / G2 4.5:1. The default since 2026-12-09: the owner asked for
    /// readable text in every theme, and the mock corners left the shadow text faint.
    #[default]
    Strict,
}

impl BottomGates {
    /// Parses `mock` / `midway` / `strict` (`off` = `mock`, hidden alias).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mock" | "off" => Some(Self::Mock),
            "midway" => Some(Self::Midway),
            "strict" => Some(Self::Strict),
            _ => None,
        }
    }

    /// Config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Mock => "mock",
            Self::Midway => "midway",
            Self::Strict => "strict",
        }
    }

    /// The next set (live comparison shortcut).
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Mock => Self::Midway,
            Self::Midway => Self::Strict,
            Self::Strict => Self::Mock,
        }
    }
}

/// `[lamp.bottom]` (SPEC 3.3.2): the cone of the bottom model, from the design mock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BottomParams {
    /// Half opening of the upward cone from the fixture, degrees, 20..90.
    pub half_angle: f32,
    /// Angular half-width of its penumbra, degrees, 2..30 (the linear width grows with the
    /// distance from the fixture).
    pub edge: f32,
    /// Contrast gates; the light floor is derived from them.
    pub gates: BottomGates,
    /// Explicit light floor in `L` units overriding the derived one (`--lamp-floor F`).
    pub floor: Option<f32>,
    /// Lamp colour of the bottom model (sRGB hex), matched to the design mock's lit paper
    /// (docs/STACK.md "Mock match"); replaces the `warmth` interpolation for this model.
    pub colour: u32,
    /// Tilt of the fan's axis from vertical, degrees, -30..30 (positive = to the right).
    pub tilt: f32,
}

/// Bottom-model lamp colour: paper `#EADBD0` under it at the pool gives the mock's `#F1CDBE`.
pub const BOTTOM_LAMP_COLOUR: u32 = 0xF9_E3_DD;

impl Default for BottomParams {
    fn default() -> Self {
        Self {
            half_angle: BOTTOM_DEFAULT_HALF_ANGLE,
            edge: BOTTOM_DEFAULT_EDGE,
            // Owner decision Q17: corners as dark as the design mock (no floor); the gate
            // floors stay available (`--lamp-gates midway|strict`).
            gates: BottomGates::Mock,
            floor: None,
            colour: BOTTOM_LAMP_COLOUR,
            tilt: 0.0,
        }
    }
}

/// Default `lamp.bottom.half_angle`, degrees (owner decision 2026-11-17).
pub const BOTTOM_DEFAULT_HALF_ANGLE: f32 = 56.0;
/// Default `lamp.bottom.edge`, degrees.
pub const BOTTOM_DEFAULT_EDGE: f32 = 8.0;
/// Source height of the bottom model over the fixture, as a fraction of `rx` (SPEC 3.3.2):
/// `h = 1.15 * rx` (580 pt -> 667 pt at the default coverage). Chosen from a measured
/// criterion (owner request "carry the light higher", 2026-11-17): on the beam axis at the
/// top edge of a default 100x30 window the light `E` is 0.39 of its value at the bottom
/// cursor row (it was 0.08 with `0.5`), so the cone visibly reaches the top while the
/// falloff stays visible.
pub const BOTTOM_HEIGHT_FRAC: f32 = 1.15;
/// Reading mode lifts the lamp overhead: its height is multiplied by this.
pub const BOTTOM_READING_HEIGHT_SCALE: f32 = 2.5;
/// Range of `lamp.bottom.half_angle`, degrees.
pub const BOTTOM_HALF_ANGLE_RANGE: (f32, f32) = (20.0, 90.0);
/// Range of `lamp.bottom.tilt`, degrees.
pub const BOTTOM_TILT_RANGE: (f32, f32) = (-30.0, 30.0);
/// Step of the live half-angle and tilt shortcuts, degrees.
pub const BOTTOM_ANGLE_STEP: f32 = 2.0;

/// Vignette radius factor of the bottom model: SPEC 3.3.2 has `0.85 * r`; 0.77 matches the
/// design mock's corner tones with the full window (title strip included) as the sheet
/// (sampled dE76 <= 2.8, docs/STACK.md "Mock match").
pub const BOTTOM_VIGNETTE_R: f32 = 0.77;
/// Margin of the computed floor over the gate solutions (SPEC 3.3.2).
pub const FLOOR_MARGIN: f32 = 1.03;

/// Lamp parameters of SPEC 3.3 (lengths in points or cell heights as documented there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampParams {
    /// `lamp.model`.
    pub model: LampModel,
    /// `[lamp.bottom]`.
    pub bottom: BottomParams,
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
    /// Soft lamp (docs/DEVIATIONS.md D55, default on: accepted by the owner): the fan, core and band combine by
    /// a smooth union instead of `max`, and the reach changes from `ry` above to
    /// `ry * below_ratio` below the lamp over a band of [`SOFT_REACH_CELLS`] cell heights
    /// instead of at `w.y = 0`, so the light field has no kink and no horizon ledge.
    pub soft: bool,
}

/// Half-width of the soft change of reach around the lamp's row, in cell heights (D55).
pub const SOFT_REACH_CELLS: f32 = 2.0;

impl Default for LampParams {
    fn default() -> Self {
        Self {
            model: LampModel::Bottom,
            bottom: BottomParams::default(),
            coverage: 0.50,
            brightness: 1.00,
            warmth: 0.55,
            ambient: 0.16,
            drop: 3.5,
            half_angle: DEFAULT_HALF_ANGLE,
            edge: DEFAULT_EDGE,
            core_radius: 4.0,
            band_height: DEFAULT_BAND_HEIGHT,
            spill: 0.06,
            below_ratio: 0.12,
            tail: 0.35,
            flicker: 0.015,
            follow_ms: DEFAULT_FOLLOW_MS,
            unfocused_dim: 0.85,
            reading_mode: true,
            soft: true,
        }
    }
}

/// Defaults chosen by the owner (docs/DEVIATIONS.md D40, D52, D55: "soft + candidate b +
/// 60 ms"): the cone of candidate b, the soft lamp, `follow_ms` 60.
pub const DEFAULT_HALF_ANGLE: f32 = 56.0;
/// See [`DEFAULT_HALF_ANGLE`].
pub const DEFAULT_EDGE: f32 = 18.0;
/// See [`DEFAULT_HALF_ANGLE`].
pub const DEFAULT_BAND_HEIGHT: f32 = 2.0;
/// See [`DEFAULT_HALF_ANGLE`].
pub const DEFAULT_FOLLOW_MS: f32 = 60.0;
/// The cone as written in SPEC 3.3 (`--lamp-candidate spec`).
pub const SPEC_CONE: (f32, f32, f32) = (76.0, 12.0, 0.9);
/// `follow_ms` as written in SPEC 3.3 (kept by the "ref" preset).
pub const SPEC_FOLLOW_MS: f32 = 120.0;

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
        self.bottom.half_angle = self
            .bottom
            .half_angle
            .clamp(BOTTOM_HALF_ANGLE_RANGE.0, BOTTOM_HALF_ANGLE_RANGE.1);
        self.bottom.edge = self.bottom.edge.clamp(2.0, 30.0);
        self.bottom.tilt = self
            .bottom
            .tilt
            .clamp(BOTTOM_TILT_RANGE.0, BOTTOM_TILT_RANGE.1);
        if let Some(v) = &mut self.bottom.floor {
            *v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }

    /// `(half_angle, edge, band_height)` of the active model (the bottom model has no band).
    #[must_use]
    pub fn cone(&self) -> (f32, f32, f32) {
        match self.model {
            LampModel::Bottom => (self.bottom.half_angle, self.bottom.edge, 0.0),
            LampModel::Fan => (self.half_angle, self.edge, self.band_height),
        }
    }

    /// Tilt of the beam axis in degrees: exists only in the bottom model, the fan has none.
    #[must_use]
    pub fn tilt_deg(&self) -> f32 {
        match self.model {
            LampModel::Bottom => self.bottom.tilt,
            LampModel::Fan => 0.0,
        }
    }

    /// Names accepted by [`set`](Self::set) (config keys of `[lamp]` and `[lamp.bottom]`,
    /// SPEC 7).
    pub const NAMES: [&'static str; 18] = [
        "coverage",
        "brightness",
        "warmth",
        "ambient",
        "drop",
        "half_angle",
        "edge",
        "core_radius",
        "band_height",
        "spill",
        "below_ratio",
        "tail",
        "flicker",
        "follow_ms",
        "unfocused_dim",
        "bottom.half_angle",
        "bottom.edge",
        "bottom.tilt",
    ];

    /// The range `set` clamps the parameter `name` to (the bounds `clamp` applies), or `None`
    /// for an unknown name.
    #[must_use]
    pub fn range(name: &str) -> Option<(f32, f32)> {
        Some(match name {
            "coverage" | "warmth" | "tail" => (0.0, 1.0),
            "brightness" => (0.3, 1.6),
            "ambient" => (0.05, 0.6),
            "drop" => (0.0, 6.0),
            "half_angle" => (40.0, 90.0),
            "edge" | "bottom.edge" => (2.0, 30.0),
            "core_radius" => (0.0, 8.0),
            "band_height" => (0.0, 3.0),
            "spill" => (0.0, 0.3),
            "below_ratio" => (0.05, 0.15),
            "flicker" => (0.0, 0.05),
            "follow_ms" => (0.0, 400.0),
            "unfocused_dim" => (0.5, 1.0),
            "bottom.half_angle" => BOTTOM_HALF_ANGLE_RANGE,
            "bottom.tilt" => BOTTOM_TILT_RANGE,
            _ => return None,
        })
    }

    /// Sets one numeric parameter by its config name; the value is clamped to its range.
    ///
    /// # Errors
    /// The name is unknown or the value is not a finite number.
    pub fn set(&mut self, name: &str, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err(format!("lamp.{name}: not a finite number"));
        }
        let slot = match name {
            "coverage" => &mut self.coverage,
            "brightness" => &mut self.brightness,
            "warmth" => &mut self.warmth,
            "ambient" => &mut self.ambient,
            "drop" => &mut self.drop,
            "half_angle" => &mut self.half_angle,
            "edge" => &mut self.edge,
            "core_radius" => &mut self.core_radius,
            "band_height" => &mut self.band_height,
            "spill" => &mut self.spill,
            "below_ratio" => &mut self.below_ratio,
            "tail" => &mut self.tail,
            "flicker" => &mut self.flicker,
            "follow_ms" => &mut self.follow_ms,
            "unfocused_dim" => &mut self.unfocused_dim,
            "bottom.half_angle" => &mut self.bottom.half_angle,
            "bottom.edge" => &mut self.bottom.edge,
            "bottom.tilt" => &mut self.bottom.tilt,
            _ => {
                return Err(format!(
                    "unknown lamp parameter {name:?} (one of: {})",
                    Self::NAMES.join(", ")
                ));
            }
        };
        *slot = value;
        self.clamp();
        Ok(())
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

/// Emissive ink with an explicit luminance (`--emissive-y`, docs/DEVIATIONS.md D53): the
/// hue-shifted cream of [`emissive_for`] with its OKLab lightness solved by bisection so that
/// its luminance is `y` (as far as the hue allows). `None` = [`emissive_for`]. The WGSL twin
/// is the `u.glow.x > 0` branch of `emissive_for` in `shaders/pass_b.wgsl`.
#[must_use]
pub fn emissive_for_y(ink: Rgb, y: Option<f32>) -> Rgb {
    let Some(y) = y else {
        return emissive_for(ink);
    };
    let cream = linear_to_oklab(hex(EMISSIVE_CREAM));
    let ink_lab = linear_to_oklab(ink);
    let (a, b) = (
        cream[1] + EMISSIVE_HUE_SHIFT * ink_lab[1],
        cream[2] + EMISSIVE_HUE_SHIFT * ink_lab[2],
    );
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..EMISSIVE_BISECT_STEPS {
        let mid = f32::midpoint(lo, hi);
        if luminance(oklab_to_linear([mid, a, b])) < y {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    oklab_to_linear([hi, a, b])
}

/// Bisection steps of [`emissive_for_y`] (shared with the shader).
pub const EMISSIVE_BISECT_STEPS: u32 = 20;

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
#[allow(
    clippy::struct_excessive_bools,
    reason = "mirrors independent boolean config keys and system settings of SPEC 7 / 3.11"
)]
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
    /// `ink.strike_animation`: the strike animation of struck-through text (SPEC 3.9).
    pub strike_animation: bool,
    /// `ink.lit_clean`: ink in the lamp's light is drawn clean; the style's perturbation
    /// stays in the shadow.
    pub lit_clean: bool,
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
    /// `paper.color`, else `colors.background` (paper scheme), as sRGB `0xRRGGBB`: replaces the
    /// theme's paper albedo (the sheet and the default cell background); `None` = the theme's.
    pub paper_colour: Option<u32>,
    /// `appearance.scheme` (SPEC 3.10, D298): applies to the lamp theme only.
    pub scheme: Scheme,
    /// `paper.night_color` (sRGB `0xRRGGBB`, D302): the lit-centre grey of the night scheme;
    /// `None` = [`NIGHT_PAPER`]. Used only in the night scheme.
    pub night_paper: Option<u32>,
    /// A ready-made theme (`docs/specs/ready-themes.md`): its scheme, paper, light and inks
    /// replace the ones above; lamp theme only.
    pub ready: Option<&'static ReadyTheme>,
    /// Flicker switch of the prototype (amplitude itself is `lamp.flicker`).
    pub flicker_on: bool,
    /// Vignette of the lamp theme when `vignette` is not overridden (theme property; the
    /// "ref" preset changes it, daylight keeps its own).
    pub lamp_theme_vignette: f32,
    /// macOS "Reduce motion" (SPEC 3.11): flicker off, lamp follow becomes a 100 ms
    /// crossfade, strike animation and visual-bell pulse off.
    pub reduce_motion: bool,
    /// macOS "Increase contrast" (SPEC 3.11): ink style Clean, vignette 0, `ambient` raised
    /// until `light >= 0.40` everywhere.
    pub increase_contrast: bool,
    /// Luminance of emissive ink (`None` = cream `#CDB9A6`, Y about 0.50; D53).
    pub emissive_y: Option<f32>,
    /// `[background]`.
    pub background: Background,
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

/// Lamp-cone candidates for the owner's live comparison at the M2 demo (docs/DEVIATIONS.md
/// D52). They change only the fan and the cursor-row band; the owner chose b as the default,
/// "spec" (76 degrees) and a stay selectable for comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LampCandidate {
    /// The preset's own cone (default preset: candidate b, D52 accepted).
    #[default]
    Default,
    /// The cone of SPEC 3.3: `half_angle` 76, `edge` 12, `band_height` 0.9.
    Spec,
    /// `half_angle` 45, `edge` 20, `band_height` 3.0.
    A,
    /// `half_angle` 56, `edge` 18, `band_height` 2.0 (the default since the owner's choice).
    B,
}

impl LampCandidate {
    /// `(half_angle, edge, band_height)` of a candidate; `None` for
    /// [`LampCandidate::Default`]. The edges of a and b are wider than the spec's 12 degrees
    /// so the narrower fans stay soft.
    #[must_use]
    pub fn values(self) -> Option<(f32, f32, f32)> {
        match self {
            Self::Default => None,
            Self::Spec => Some(SPEC_CONE),
            Self::A => Some((45.0, 20.0, 3.0)),
            Self::B => Some((DEFAULT_HALF_ANGLE, DEFAULT_EDGE, DEFAULT_BAND_HEIGHT)),
        }
    }

    /// Parses `default` / `spec` / `a` / `b`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "default" => Some(Self::Default),
            "spec" => Some(Self::Spec),
            "a" => Some(Self::A),
            "b" => Some(Self::B),
            _ => None,
        }
    }

    /// Name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Spec => "spec",
            Self::A => "a",
            Self::B => "b",
        }
    }

    /// Applies the candidate on top of `base` (the preset's lamp parameters).
    #[must_use]
    pub fn apply(self, base: LampParams) -> LampParams {
        let mut l = base;
        if let Some((half_angle, edge, band_height)) = self.values() {
            l.half_angle = half_angle;
            l.edge = edge;
            l.band_height = band_height;
        }
        l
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
            // The "ref" preset keeps the M2 values it was tuned with (fan model, spec band,
            // follow, hard lamp).
            model: LampModel::Fan,
            band_height: SPEC_CONE.2,
            follow_ms: SPEC_FOLLOW_MS,
            soft: false,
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
            // Fresh: crisp, dark ink like the design mock (docs/STACK.md "Mock match").
            style: InkStyle::Fresh,
            // Full-density, crisp ink at the top of its range (darker anti-aliased edges), so
            // text in the mock-dark corners stays as legible as the paper allows (Q17).
            darkness: 1.2,
            glow_in_shadow: true,
            glow_hysteresis: 1.10,
            texture: 1.0,
            paper_colour: None,
            scheme: Scheme::Paper,
            night_paper: None,
            ready: None,
            flicker_on: true,
            lamp_theme_vignette: ThemeKind::Lamp.theme().vignette,
            reduce_motion: false,
            increase_contrast: false,
            emissive_y: None,
            background: Background::default(),
            strike_animation: true,
            lit_clean: false,
        }
    }
}

/// `[background]` (docs/specs/ready-themes.md FR-RT-8..10), each 0..1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Background {
    /// Blur of the theme's picture.
    pub blur: f32,
    /// How much of the picture shows over the plain paper.
    pub strength: f32,
    /// How calm the picture is behind text.
    pub calm_text: f32,
    /// How dark the sheet is where the lamp does not reach: 0 = as light as in the lamp's
    /// light, 0.5 = the scheme's own shadow, 1 = black on a dark sheet.
    pub shadow: f32,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            blur: 0.0,
            strength: 1.0,
            calm_text: 1.0,
            shadow: 0.5,
        }
    }
}

impl Background {
    fn clamped(self) -> Self {
        Self {
            blur: self.blur.clamp(0.0, 1.0),
            strength: self.strength.clamp(0.0, 1.0),
            calm_text: self.calm_text.clamp(0.0, 1.0),
            shadow: self.shadow.clamp(0.0, 1.0),
        }
    }
}

/// `background.shadow` resolved: how much the paper darkens where the lamp does not reach.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade {
    /// Share of its light the sheet loses there (0 = none, 1 = black).
    pub sheet: f32,
    /// The same for the sidebar and the tab bar.
    pub chrome: f32,
    /// Full at this light and below.
    pub from: f32,
    /// None at this light and above.
    pub to: f32,
    /// Strength of the theme's effect in the shadow: gone when the shadow is.
    pub effect: f32,
}

impl Shade {
    /// The scheme's own shadow.
    pub const NONE: Self = Self {
        sheet: 0.0,
        chrome: 0.0,
        from: 0.0,
        to: 1.0,
        effect: 1.0,
    };
}

/// The light floor at `background.shadow = 0`.
const NO_SHADOW_FLOOR: f32 = 0.92;
/// The darkest lit ground of the sidebar and the tab bar against the sheet, light schemes.
const CHROME_GROUND: f32 = 0.75;

/// Share of its light a light sheet with luminance `paper` (lit, at light 1) can lose at light
/// `l` while the scheme's inks still read on it: 4.5:1 for the default ink, 3:1 for the colours.
fn light_sheet_shade(paper: f32, light: Rgb, l: f32, inks: Inks) -> f32 {
    let y = |c: u32| luminance(mul(hex(c), light)) * l + 0.05;
    let mut need = 4.5 * y(inks.default_ink());
    for i in 0..16 {
        let ratio = if i % 8 == 0 { 2.4 } else { 3.0 };
        need = need.max(ratio * y(inks.indexed(i)));
    }
    (1.0 - (need - 0.05) / (paper * l).max(1e-6)).clamp(0.0, 1.0)
}

/// Look after applying theme defaults, daylight overrides and plain mode (SPEC 3.3, 3.10).
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent resolved switches consumed by the model and the shaders"
)]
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
    /// Strike animation of freshly printed cells (SPEC 3.5; off in plain mode and under
    /// reduced motion).
    pub strike: bool,
    /// Ink in the lamp's light is drawn clean (`ink.lit_clean`, lamp on, a perturbed style):
    /// pass A fades the style's perturbation out by the light at each glyph, and the glyphs
    /// are rasterised without baked bleed (pass A blurs the shadowed ones).
    pub lit_clean: bool,
    /// Lamp moves crossfade instead of easing (reduced motion, SPEC 3.11).
    pub crossfade_follow: bool,
    /// Emissive ink luminance override (0.30..0.95), `None` = default cream.
    pub emissive_y: Option<f32>,
    /// The bottom model is active with the lamp on: fixture, floor, tint, `0.77 r` vignette.
    pub bottom: bool,
    /// Soft light floor on sheets in `L` units (0 = none; SPEC 3.3.2).
    pub floor: f32,
    /// Which contrast gates apply (SPEC 3.11; bottom model by its floor setting).
    pub gates: GateSet,
    /// Night scheme active (lamp theme and `appearance.scheme = "night"`, D307). Paper, washes
    /// and lit chrome rectangles are lit by `L^2`, ink stays linear, no emissive ink.
    pub night: bool,
    /// Resolved `paper.night_color` (linear RGB, [`NIGHT_PAPER`] by default). Always set; it is
    /// the paper colour only while [`night`](Self::night) is on.
    pub night_paper: Rgb,
    /// The ready-made theme drawn, if any.
    pub ready: Option<&'static ReadyTheme>,
    /// The light on the right of the lamp when it differs from `light_colour`.
    pub light_right: Option<Rgb>,
    /// What the theme draws on the sheet (nothing in plain mode or under Increase Contrast).
    pub effect: Effect,
    /// The theme's picture is drawn (not in plain mode or under Increase Contrast).
    pub picture: bool,
    /// `[background]`, each value in its range.
    pub background: Background,
    /// `background.shadow` resolved.
    pub shade: Shade,
}

impl EffectiveLook {
    /// Default foreground ink: [`NIGHT_INK`] in the night scheme, [`INK_BLACK`] otherwise.
    #[must_use]
    pub fn default_ink(&self) -> Rgb {
        if let Some(t) = self.ready {
            hex(t.ink)
        } else if self.night {
            hex(NIGHT_INK)
        } else {
            hex(INK_BLACK)
        }
    }

    /// The scheme and the theme the inks come from.
    #[must_use]
    pub fn inks(&self) -> Inks {
        Inks {
            scheme: self.scheme(),
            ready: self.ready,
        }
    }

    /// The colour scheme in effect (`Night` only while [`night`](Self::night) is on).
    #[must_use]
    pub fn scheme(&self) -> Scheme {
        if self.night {
            Scheme::Night
        } else {
            Scheme::Paper
        }
    }
}

/// The contrast gate set of a look (SPEC 3.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateSet {
    /// Fan model, lamp off, daylight, plain mode: the 3.11 table.
    Table,
    /// Bottom model with the `"gates"` floor: 7:1 / 4.5:1 everywhere.
    Strict,
    /// Bottom model with the midway floor: 4.5:1 / 3.0:1 everywhere.
    Midway,
    /// Bottom model without a floor (default, Q17: as dark as the mock): regression floors
    /// measured by T-CONTRAST ([`RELAXED_GATES`]).
    Relaxed,
    /// Night scheme without a floor (bottom `"mock"`, fan model): regression floors measured by
    /// T-CONTRAST ([`NIGHT_RELAXED_GATES`]).
    NightRelaxed,
}

/// Relaxed gates of the default bottom model (no floor, Q17), `(G1, G2 Fresh / Seasoned /
/// Clean, G2 Worn)`: the measured worst cell (T-CONTRAST `bottom_relaxed_gates`: 1.86 for every
/// style at density 1.0 and at the style minimum x darkness 1.2 (1.97 since the vignette
/// factor 0.77), Worn 1.86; far corner with the fixture at the opposite side) minus a small
/// margin (0.07 / 0.06), asserted as regression floors.
pub const RELAXED_GATES: (f32, f32, f32) = (1.90, 1.90, 1.80);

/// Relaxed gates of the night scheme without a floor (D312), `(G1, G2 Fresh / Seasoned /
/// Clean, G2 Worn)`: the measured worst cell (fan model, 1x, the centre and after a sweep: G1
/// 1.81, G2 1.81, Worn G2 1.76; the `"mock"` bottom model's worst is 2.27) minus 0.07, asserted
/// as regression floors by T-CONTRAST `night_relaxed_gates`.
pub const NIGHT_RELAXED_GATES: (f32, f32, f32) = (1.74, 1.74, 1.69);

/// Lowest `light` everywhere under "Increase contrast" (SPEC 3.11).
pub const INCREASE_CONTRAST_MIN_LIGHT: f32 = 0.40;

impl Look {
    /// The ready-made theme, which only the lamp theme draws.
    fn ready_in(&self, kind: ThemeKind) -> Option<&'static ReadyTheme> {
        self.ready.filter(|_| kind == ThemeKind::Lamp)
    }

    /// What `ready` draws on the sheet: nothing in plain mode or under Increase Contrast.
    fn effect(&self, ready: Option<&ReadyTheme>) -> Effect {
        match ready {
            Some(t) if !self.plain && !self.increase_contrast => t.effect,
            _ => Effect::None,
        }
    }

    /// `background.shadow` over the light `floor` of the bottom model: the floor to draw with
    /// and the darkening. Contrast never drops below the inks' rules: a dark sheet only gets
    /// darker, a light one as far as [`light_sheet_shade`] lets it.
    fn shadow(&self, floor: f32, ambient: f32, paper: Rgb, light: Rgb, inks: Inks) -> (f32, Shade) {
        let s = self.background.shadow.clamp(0.0, 1.0);
        if s <= 0.5 {
            let t = 1.0 - 2.0 * s;
            return (
                floor + (NO_SHADOW_FLOOR - floor).max(0.0) * t,
                Shade {
                    effect: 1.0 - t,
                    ..Shade::NONE
                },
            );
        }
        let t = 2.0 * s - 1.0;
        let from = (floor.max(ambient) + 0.02).min(0.95);
        let (sheet, chrome) = if inks.scheme == Scheme::Night {
            (1.0, 1.0)
        } else {
            let y = luminance(mul(paper, light));
            let most = |ground| light_sheet_shade(y * ground, light, floor.max(ambient), inks);
            (most(1.0), most(CHROME_GROUND))
        };
        let shade = Shade {
            sheet: sheet * t,
            chrome: chrome * t,
            from,
            to: from + (0.75 * (1.0 - from)).min(0.35),
            effect: 1.0,
        };
        (floor, shade)
    }

    /// Whether the night scheme is drawn, and its paper colour. A dark `paper.color` in the
    /// paper scheme is drawn as the night scheme with that colour as its night paper: light ink,
    /// the night floor and `L^2` paper light. Dark ink on a dark sheet cannot be read, and a
    /// floor for it only flattens the lamp's cone.
    fn night_and_paper(&self, kind: ThemeKind) -> (bool, Rgb) {
        if let Some(t) = self.ready_in(kind) {
            return (t.scheme == Scheme::Night, t.lit_paper());
        }
        let lamp = kind == ThemeKind::Lamp;
        let (night, colour) = match (self.scheme, self.paper_colour) {
            // A dark sheet in either theme: dark ink would be unreadable on it.
            (scheme, Some(c)) if (!lamp || scheme == Scheme::Paper) && is_dark_paper(c) => {
                (true, hex(c & 0x00FF_FFFF))
            }
            (scheme, _) => (
                lamp && scheme == Scheme::Night,
                hex(self.night_paper.unwrap_or(NIGHT_PAPER) & 0x00FF_FFFF),
            ),
        };
        (night, lift_night_paper(colour))
    }

    fn vignette_in(&self, theme: &Theme) -> f32 {
        if self.plain || self.increase_contrast {
            return 0.0;
        }
        let theme_default = match theme.kind {
            ThemeKind::Lamp => self.lamp_theme_vignette,
            ThemeKind::Daylight => theme.vignette,
        };
        self.vignette.unwrap_or(theme_default).clamp(0.0, 1.0)
    }

    /// Resolves overrides.
    #[must_use]
    pub fn effective(&self) -> EffectiveLook {
        let mut theme = self.theme.theme();
        // The night scheme exists only in the lamp theme (D313); its paper is set below, once
        // the light colour is known. `paper.color` reaches it only as a dark sheet
        // (`night_and_paper`); otherwise the night paper is `paper.night_color` (D302).
        let (night, night_paper) = self.night_and_paper(theme.kind);
        if let (false, Some(c)) = (night, self.paper_colour) {
            theme.paper = hex(c & 0x00FF_FFFF);
        }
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
        if self.increase_contrast {
            // light = ambient + brightness * f >= ambient, and the vignette is 0.
            lamp.ambient = lamp.ambient.max(INCREASE_CONTRAST_MIN_LIGHT);
        }
        let bottom = lamp_on && lamp.model == LampModel::Bottom;
        let ready = self.ready_in(theme.kind);
        let light_colour = if !lamp_on {
            [1.0; 3]
        } else if let Some(t) = ready {
            hex(t.light)
        } else if bottom {
            hex(lamp.bottom.colour)
        } else {
            lamp.colour()
        };
        if let Some(t) = ready {
            theme.paper = hex(t.paper);
        } else if night {
            theme.paper = night_albedo(night_paper, light_colour);
        }
        let light_right = ready
            .filter(|_| lamp_on)
            .and_then(|t| t.light_right)
            .map(hex);
        let gates = gate_set(
            bottom,
            lamp.bottom.gates,
            night && lamp_on && !self.increase_contrast,
        );
        let inks = Inks {
            scheme: if night { Scheme::Night } else { Scheme::Paper },
            ready,
        };
        let floor = if bottom {
            bottom_floor(&lamp, ready, night, theme.paper, light_colour)
        } else {
            0.0
        };
        let (floor, shade) = if bottom && !daylight && !self.increase_contrast {
            self.shadow(floor, lamp.ambient, theme.paper, light_colour, inks)
        } else {
            (floor, Shade::NONE)
        };
        EffectiveLook {
            vignette: self.vignette_in(&theme),
            theme,
            lamp_on,
            lamp,
            light_colour,
            style: if self.plain || self.increase_contrast {
                InkStyle::Clean
            } else {
                self.style
            },
            darkness: self.darkness.clamp(0.6, 1.2),
            // The bottom model keeps dark ink everywhere like the mock: no emissive shadow
            // ink, so no ink-state flips (Q17).
            // The night scheme draws no emissive ink in either model (D307).
            glow: lamp_on && !daylight && self.glow_in_shadow && !bottom && !night,
            hysteresis: self.glow_hysteresis.clamp(1.0, 1.25),
            texture: if self.plain {
                0.0
            } else {
                self.texture.clamp(0.0, 2.0)
            },
            flicker_amp: if lamp_on && self.flicker_on && !self.reduce_motion {
                lamp.flicker
            } else {
                0.0
            },
            strike: self.strike_animation && !self.plain && !self.reduce_motion,
            lit_clean: self.lit_clean
                && lamp_on
                && !self.plain
                && !self.increase_contrast
                && self.style != InkStyle::Clean,
            crossfade_follow: self.reduce_motion,
            emissive_y: self.emissive_y.map(|y| y.clamp(0.30, 0.95)),
            bottom,
            gates,
            floor,
            night,
            night_paper,
            ready,
            light_right,
            effect: self.effect(ready),
            picture: ready.is_some_and(|t| t.picture) && !self.plain && !self.increase_contrast,
            background: self.background.clamped(),
            shade,
        }
    }
}

/// The contrast gates; `night`: the night scheme, lit and without Increase Contrast.
fn gate_set(bottom: bool, gates: BottomGates, night: bool) -> GateSet {
    match (bottom, gates) {
        (false, _) | (true, BottomGates::Mock) if night => GateSet::NightRelaxed,
        (false, _) => GateSet::Table,
        (true, BottomGates::Strict) => GateSet::Strict,
        (true, BottomGates::Midway) => GateSet::Midway,
        (true, BottomGates::Mock) => GateSet::Relaxed,
    }
}

/// Whether an sRGB `0xRRGGBB` paper colour is dark: the light night ink ([`NIGHT_INK`]) reads
/// better on it than the dark default ink ([`INK_BLACK`]), so it is drawn as the night scheme.
#[must_use]
pub fn is_dark_paper(c: u32) -> bool {
    let y = luminance(hex(c & 0x00FF_FFFF));
    contrast(y, luminance(hex(NIGHT_INK))) > contrast(y, luminance(hex(INK_BLACK)))
}

/// Lowest luminance of the night paper's lit centre. Below it the lamp has nothing to light
/// (a black sheet stays black under any light), so the cone vanishes; a darker colour is
/// lifted to it with a neutral grey, keeping its hue.
pub const NIGHT_PAPER_MIN_Y: f32 = 0.010;

/// `colour` (linear RGB) lifted to [`NIGHT_PAPER_MIN_Y`] by adding a neutral grey.
#[must_use]
pub fn lift_night_paper(colour: Rgb) -> Rgb {
    let add = (NIGHT_PAPER_MIN_Y - luminance(colour)).max(0.0);
    colour.map(|c| c + add)
}

/// Highest light floor of the bottom model (SPEC 3.3.2). A floor above it would light the
/// corners almost like the pool, so the cone disappears; a sheet whose gates need more light
/// than this (a mid-grey paper) keeps the lamp's shape instead of reaching the gates.
pub const MAX_LIGHT_FLOOR: f32 = 0.70;

/// Light floor of the bottom model (SPEC 3.3.2): `lamp.bottom.floor`, else the one the gates
/// need on `paper` under `light`, at most [`MAX_LIGHT_FLOOR`].
fn bottom_floor(
    lamp: &LampParams,
    ready: Option<&ReadyTheme>,
    night: bool,
    paper: Rgb,
    light: Rgb,
) -> f32 {
    // A theme is tuned with its own floor (`ready::tests`), whatever the gates.
    if let (None, Some(t)) = (lamp.bottom.floor, ready) {
        return t.floor;
    }
    match (lamp.bottom.floor, lamp.bottom.gates) {
        (Some(v), _) => v,
        (None, BottomGates::Strict) if night => night_floor(paper, light, STRICT_GATES),
        (None, BottomGates::Midway) if night => night_floor(paper, light, MIDWAY_GATES),
        (None, BottomGates::Strict) => gates_floor(paper, light),
        (None, BottomGates::Midway) => gates_floor_for(paper, light, MIDWAY_GATES),
        (None, BottomGates::Mock) => 0.0,
    }
    .min(MAX_LIGHT_FLOOR)
}

/// Default `paper.night_color` (SPEC 1.2, D302): the lit-centre grey of the night scheme.
pub const NIGHT_PAPER: u32 = 0x3A_3A_3A;
/// Night default ink (SPEC 1.1): light ink for the dark sheet; separate from palette index 0.
pub const NIGHT_INK: u32 = 0xF0_E6_D8;

/// Night paper albedo for a `night_colour` (linear RGB) under `light` (SPEC 1.1): divided per
/// channel by the luminance of the light, so that at `L = 1` the lit paper has the luminance of
/// `night_colour` (exact for a neutral colour). With the lamp off the light is white and the
/// albedo is the colour itself.
#[must_use]
pub fn night_albedo(night_colour: Rgb, light: Rgb) -> Rgb {
    let y = luminance(light).max(1e-6);
    [
        night_colour[0] / y,
        night_colour[1] / y,
        night_colour[2] / y,
    ]
}

/// Night light floor from the paper and ink luminances under the light (SPEC 2.4, D312): the
/// lowest `L` in `[0, 2]` (20 bisection steps after a 0.01 scan) where light ink `I L` meets
/// `gates.0` on paper `P L^2` and the 0.90-density pixel meets `gates.1`, times
/// [`FLOOR_MARGIN`]. `paper_lit_y` is `Y(albedo * light)`, `ink_lit_y` is `Y(NIGHT_INK * light)`.
#[must_use]
pub fn night_gates_floor(paper_lit_y: f32, ink_lit_y: f32, gates: (f32, f32)) -> f32 {
    let ok = |l: f32| {
        let p = paper_lit_y * l * l;
        let i = ink_lit_y * l;
        contrast(p, i) >= gates.0 && contrast(p, 0.90 * i + 0.10 * p) >= gates.1
    };
    let mut hi = 2.0f32;
    let mut lo = 0.0f32;
    let mut found = false;
    let mut l = 0.0f32;
    while l <= 2.0 + 1e-6 {
        if ok(l) {
            hi = l;
            found = true;
            break;
        }
        lo = l;
        l += 0.01;
    }
    if !found {
        return 1.0;
    }
    for _ in 0..20 {
        let mid = f32::midpoint(lo, hi);
        if ok(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (FLOOR_MARGIN * hi).clamp(0.0, 1.0)
}

/// Night floor of a `(G1, G2)` gate set under `light` for the night albedo `paper`.
fn night_floor(paper: Rgb, light: Rgb, gates: (f32, f32)) -> f32 {
    use super::color::mul;
    night_gates_floor(
        luminance(mul(paper, light)),
        luminance(mul(hex(NIGHT_INK), light)),
        gates,
    )
}

/// The `"gates"` light floor (SPEC 3.3.2): `1.03 * max(L_G1, L_G2)`, where dark default ink
/// on `paper` under `lamp_colour` meets G1 7:1 at density 1.0 and G2 4.5:1 at the Seasoned
/// minimum density 0.90.
#[must_use]
pub fn gates_floor(paper: Rgb, lamp_colour: Rgb) -> f32 {
    gates_floor_for(paper, lamp_colour, STRICT_GATES)
}

/// `(G1, G2)` of the bottom gates (SPEC 3.11).
pub const STRICT_GATES: (f32, f32) = (7.0, 4.5);
/// `(G1, G2)` of the midway variant.
pub const MIDWAY_GATES: (f32, f32) = (4.5, 3.0);

/// [`gates_floor`] for arbitrary `(G1, G2)` gates.
#[must_use]
pub fn gates_floor_for(paper: Rgb, lamp_colour: Rgb, gates: (f32, f32)) -> f32 {
    use super::color::mul;
    let yp = luminance(mul(paper, lamp_colour));
    let yi = luminance(mul(hex(INK_BLACK), lamp_colour));
    // (yp L + 0.05) / (y L + 0.05) = c  =>  L = 0.05 (c - 1) / (yp - c y).
    let solve = |y: f32, c: f32| {
        let den = yp - c * y;
        // No light reaches the gate (paper too dark for dark ink): no floor, since raising the
        // light would only wash out the cone without making the text readable.
        if den > 0.0 {
            0.05 * (c - 1.0) / den
        } else {
            0.0
        }
    };
    let g1 = solve(yi, gates.0);
    let g2 = solve(0.10 * yp + 0.90 * yi, gates.1);
    (FLOOR_MARGIN * g1.max(g2)).clamp(0.0, 1.0)
}

#[cfg(test)]
#[allow(
    clippy::float_cmp,
    reason = "exact round-trips of colour constants and of the night albedo"
)]
mod tests {
    use super::*;
    use crate::model::color::{luminance, mul};

    fn lamp_look(scheme: Scheme) -> Look {
        Look {
            scheme,
            ..Look::default()
        }
    }

    #[test]
    fn scheme_names_round_trip() {
        assert_eq!(Scheme::default(), Scheme::Paper);
        for s in [Scheme::Paper, Scheme::Night] {
            assert_eq!(Scheme::parse(s.name()), Some(s));
        }
        assert_eq!(Scheme::parse("Night"), None);
        assert_eq!(Scheme::parse(""), None);
    }

    #[test]
    fn night_albedo_gives_the_night_grey_at_full_light() {
        let eff = lamp_look(Scheme::Night).effective();
        assert!(eff.night);
        assert_eq!(eff.scheme(), Scheme::Night);
        // Lit paper at L = 1 has the luminance of the night colour (exact for a neutral colour).
        let lit = luminance(mul(eff.theme.paper, eff.light_colour));
        let want = luminance(hex(NIGHT_PAPER));
        assert!((lit - want).abs() / want < 0.01, "{lit} vs {want}");
        // The paper albedo is the night colour divided by the luminance of the lamp colour.
        let y = luminance(eff.light_colour);
        let albedo = night_albedo(hex(NIGHT_PAPER), eff.light_colour);
        let want = hex(NIGHT_PAPER);
        for ((paper, a), w) in eff.theme.paper.iter().zip(&albedo).zip(&want) {
            assert!((paper - a).abs() < 1e-6);
            assert!((a * y - w).abs() < 1e-4 * a.max(1.0));
        }
    }

    #[test]
    fn lamp_off_night_paper_is_the_night_colour() {
        let eff = Look {
            plain: true,
            ..lamp_look(Scheme::Night)
        }
        .effective();
        assert!(eff.night && !eff.lamp_on);
        assert_eq!(eff.theme.paper, hex(NIGHT_PAPER));
        assert_eq!(eff.light_colour, [1.0; 3]);
    }

    #[test]
    fn daylight_ignores_the_scheme() {
        let day = Look {
            theme: ThemeKind::Daylight,
            ..Look::default()
        };
        let day_night = Look {
            scheme: Scheme::Night,
            ..day
        };
        assert_eq!(day.effective(), day_night.effective());
        assert!(!day_night.effective().night);
        assert_eq!(day_night.effective().default_ink(), hex(INK_BLACK));
    }

    #[test]
    fn dark_paper_colour_draws_as_night() {
        // The owner's sheet: paper scheme, `paper.color = "#0E1C21"`.
        let eff = Look {
            paper_colour: Some(0x0E_1C_21),
            ..lamp_look(Scheme::Paper)
        }
        .effective();
        assert!(eff.night);
        assert_eq!(eff.scheme(), Scheme::Night);
        assert_eq!(eff.night_paper, hex(0x0E_1C_21));
        assert_eq!(eff.default_ink(), hex(NIGHT_INK));
        // A light paper colour stays in the paper scheme.
        let light = Look {
            paper_colour: Some(0xF0_E8_D8),
            ..lamp_look(Scheme::Paper)
        }
        .effective();
        assert!(!light.night);
        assert!(is_dark_paper(0x0E_1C_21) && !is_dark_paper(0xF0_E8_D8));
    }

    #[test]
    fn unsolvable_paper_gates_give_no_floor() {
        // Dark ink can never reach 7:1 on a dark sheet: no floor instead of full light.
        assert_eq!(gates_floor(hex(0x1E_2A_44), [1.0; 3]), 0.0);
    }

    #[test]
    fn paper_colour_and_night_colour_do_not_cross() {
        // `paper.color` never reaches the night paper (D302).
        let night = Look {
            scheme: Scheme::Night,
            paper_colour: Some(0x20_30_40),
            ..Look::default()
        }
        .effective();
        assert_eq!(
            night.theme.paper,
            night_albedo(hex(NIGHT_PAPER), night.light_colour)
        );
        // `paper.night_color` never reaches the paper scheme.
        let paper = Look {
            night_paper: Some(0x20_30_40),
            ..Look::default()
        }
        .effective();
        assert_eq!(paper.theme.paper, hex(0xEA_DB_D0));
        // The resolved night colour is reported whatever the scheme; only the paper ignores it.
        assert_eq!(paper.night_paper, hex(0x20_30_40));
        assert!(!paper.night);
    }

    #[test]
    fn night_paper_override_is_resolved() {
        let eff = Look {
            scheme: Scheme::Night,
            night_paper: Some(0x20_30_40),
            ..Look::default()
        }
        .effective();
        assert_eq!(eff.night_paper, hex(0x20_30_40));
        assert_eq!(
            eff.theme.paper,
            night_albedo(hex(0x20_30_40), eff.light_colour)
        );
    }

    #[test]
    fn night_disables_emissive_ink_and_sets_light_ink() {
        for lamp_model in [LampModel::Bottom, LampModel::Fan] {
            let mut look = lamp_look(Scheme::Night);
            look.lamp.model = lamp_model;
            let eff = look.effective();
            assert!(!eff.glow, "{lamp_model:?}");
            assert_eq!(eff.default_ink(), hex(NIGHT_INK));
        }
        assert_eq!(
            lamp_look(Scheme::Paper).effective().default_ink(),
            hex(INK_BLACK)
        );
    }

    #[test]
    fn night_gate_sets_and_floors() {
        let mut strict = lamp_look(Scheme::Night);
        strict.lamp.bottom.gates = BottomGates::Strict;
        let eff = strict.effective();
        assert_eq!(eff.gates, GateSet::Strict);
        assert!(
            (eff.floor - 0.6911).abs() / 0.6911 < 0.02,
            "strict {}",
            eff.floor
        );

        let mut midway = lamp_look(Scheme::Night);
        midway.lamp.bottom.gates = BottomGates::Midway;
        let eff = midway.effective();
        assert_eq!(eff.gates, GateSet::Midway);
        assert!(
            (eff.floor - 0.3059).abs() / 0.3059 < 0.02,
            "midway {}",
            eff.floor
        );

        let mock = lamp_look(Scheme::Night).effective();
        assert_eq!(mock.gates, GateSet::NightRelaxed);
        assert!(mock.floor.abs() < f32::EPSILON);

        let mut fan = lamp_look(Scheme::Night);
        fan.lamp.model = LampModel::Fan;
        assert_eq!(fan.effective().gates, GateSet::NightRelaxed);

        // Paper keeps its own sets.
        let paper = Look::default().effective();
        assert_eq!(paper.gates, GateSet::Relaxed);
        assert!(!paper.night);
    }

    #[test]
    fn night_floor_meets_both_gates_just_above() {
        // At the solved floor (before the margin) the strict gates hold; the floor is the least L.
        let eff = {
            let mut l = lamp_look(Scheme::Night);
            l.lamp.bottom.gates = BottomGates::Strict;
            l.effective()
        };
        let p = luminance(mul(eff.theme.paper, eff.light_colour));
        let i = luminance(mul(hex(NIGHT_INK), eff.light_colour));
        let ok = |l: f32| {
            let pl = p * l * l;
            let il = i * l;
            contrast(pl, il) >= 7.0 && contrast(pl, 0.9 * il + 0.1 * pl) >= 4.5
        };
        assert!(ok(eff.floor * 1.001), "above the floor");
        assert!(!ok(eff.floor * 0.97), "below the floor");
    }

    #[test]
    fn night_relaxed_gates_are_the_documented_floors() {
        assert_eq!(NIGHT_RELAXED_GATES, (1.74, 1.74, 1.69));
        assert_eq!(NIGHT_INK, 0xF0_E6_D8);
        assert_eq!(NIGHT_PAPER, 0x3A_3A_3A);
    }
}
