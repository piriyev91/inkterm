//! The typed schema of SPEC 7: one struct per table, defaults equal to the implemented
//! defaults (`inkterm-render::model::look`, `inkterm-app::cli`, `inkterm-term::types`), and the
//! field table that drives parsing, validation, profiles and the default file.

use std::collections::BTreeMap;
use std::fmt;

use crate::keys::{Binding, Chord};
use crate::profile::Profile;

/// An sRGB colour `0xRRGGBB`, written `"#RRGGBB"` in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

impl Color {
    /// Parses `#RRGGBB` (case-insensitive).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(Self)
    }

    /// WCAG relative luminance of the sRGB colour, `0..=1`.
    #[must_use]
    pub fn relative_luminance(self) -> f64 {
        let lin = |c: u32| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let v = self.0;
        0.2126 * lin((v >> 16) & 0xFF) + 0.7152 * lin((v >> 8) & 0xFF) + 0.0722 * lin(v & 0xFF)
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06X}", self.0 & 0x00FF_FFFF)
    }
}

/// A value in schema terms (after type checking).
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    /// Optional key not set.
    None,
    /// Boolean.
    Bool(bool),
    /// Integer.
    Int(i64),
    /// Float.
    Float(f32),
    /// String, enum name, colour or chord in canonical text form.
    Str(String),
    /// Array of strings (or colours in text form).
    List(Vec<String>),
}

/// Value type and range of a key.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// `true` / `false`.
    Bool,
    /// Integer, clamped to `min..=max`.
    Int {
        /// Lowest value.
        min: i64,
        /// Highest value.
        max: i64,
    },
    /// Number (integer or float), clamped to `min..=max`.
    Float {
        /// Lowest value.
        min: f32,
        /// Highest value.
        max: f32,
    },
    /// Any string.
    Str,
    /// One of the names.
    Enum(&'static [&'static str]),
    /// `"#RRGGBB"`.
    Color,
    /// Array of exactly 16 colours.
    Palette,
    /// Array of strings.
    StrList,
    /// A key chord (`"ctrl+grave"`).
    Chord,
}

/// Conversion between a Rust field and [`Val`]. `from_val` only sees values already checked
/// against the field's [`Kind`]; `None` means a schema bug and leaves the field unchanged.
pub trait ConfVal: Sized {
    /// Field to value.
    fn to_val(&self) -> Val;
    /// Value to field.
    fn from_val(v: Val) -> Option<Self>;
}

impl ConfVal for bool {
    fn to_val(&self) -> Val {
        Val::Bool(*self)
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::Bool(b) => Some(b),
            _ => None,
        }
    }
}

macro_rules! int_val {
    ($($t:ty),+) => {$(
        impl ConfVal for $t {
            fn to_val(&self) -> Val {
                Val::Int(i64::try_from(*self).unwrap_or(i64::MAX))
            }
            fn from_val(v: Val) -> Option<Self> {
                match v {
                    Val::Int(i) => <$t>::try_from(i).ok(),
                    _ => None,
                }
            }
        }
    )+};
}
int_val!(u16, u32, u64, usize);

impl ConfVal for f32 {
    fn to_val(&self) -> Val {
        Val::Float(*self)
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::Float(f) => Some(f),
            _ => None,
        }
    }
}

impl ConfVal for String {
    fn to_val(&self) -> Val {
        Val::Str(self.clone())
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }
}

impl ConfVal for Vec<String> {
    fn to_val(&self) -> Val {
        Val::List(self.clone())
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::List(l) => Some(l),
            _ => None,
        }
    }
}

impl ConfVal for Color {
    fn to_val(&self) -> Val {
        Val::Str(self.to_string())
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::Str(s) => Self::parse(&s),
            _ => None,
        }
    }
}

impl ConfVal for [Color; 16] {
    fn to_val(&self) -> Val {
        Val::List(self.iter().map(ToString::to_string).collect())
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::List(l) => {
                let colours: Option<Vec<Color>> = l.iter().map(|s| Color::parse(s)).collect();
                colours?.try_into().ok()
            }
            _ => None,
        }
    }
}

impl ConfVal for Chord {
    fn to_val(&self) -> Val {
        Val::Str(self.to_string())
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::Str(s) => Self::parse(&s).ok(),
            _ => None,
        }
    }
}

impl<T: ConfVal> ConfVal for Option<T> {
    fn to_val(&self) -> Val {
        self.as_ref().map_or(Val::None, ConfVal::to_val)
    }
    fn from_val(v: Val) -> Option<Self> {
        match v {
            Val::None => Some(None),
            v => T::from_val(v).map(Some),
        }
    }
}

macro_rules! config_enum {
    ($(#[$m:meta])* $name:ident default $def:ident { $($(#[$vm:meta])* $var:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vm])* $var),+
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$def
            }
        }

        impl $name {
            /// Config names, in schema order.
            pub const NAMES: &'static [&'static str] = &[$($s),+];

            /// Parses a config name.
            #[must_use]
            pub fn parse(s: &str) -> Option<Self> {
                match s {
                    $($s => Some(Self::$var),)+
                    _ => None,
                }
            }

            /// Config name.
            #[must_use]
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$var => $s),+
                }
            }
        }

        impl ConfVal for $name {
            fn to_val(&self) -> Val {
                Val::Str(self.name().to_owned())
            }
            fn from_val(v: Val) -> Option<Self> {
                match v {
                    Val::Str(s) => Self::parse(&s),
                    _ => None,
                }
            }
        }
    };
}

config_enum! {
    /// `general.on_exit` (FR-PTY-4).
    OnExit default Auto {
        /// Always close.
        Close = "close",
        /// Always hold until a key press.
        Hold = "hold",
        /// Close on status 0, otherwise hold.
        Auto = "auto",
    }
}

config_enum! {
    /// `effects.weather` (docs/specs/weather.md): what falls in the dark part of the sheet.
    Weather default Clear {
        /// Nothing falls.
        Clear = "clear",
        /// Rain: drops splash on the bottom edge.
        Rain = "rain",
        /// Snow: flakes settle on the bottom edge and now and then melt away.
        Snow = "snow",
    }
}

config_enum! {
    /// `visitors.father_frost` (docs/specs/visitors.md): when Father Frost may come.
    FatherFrost default Auto {
        /// In December, January and February.
        Auto = "auto",
        /// All year.
        On = "on",
        /// Never.
        Off = "off",
    }
}

config_enum! {
    /// `effects.ai_motion_working`: the clip shown when an AI tool works (docs/specs/ai-motion.md).
    AiWorking default Random {
        /// A new one each time.
        Random = "random",
        ThinkingFace = "thinking-face",
        Brain = "brain",
        Robot = "robot",
        Monocle = "monocle",
        NerdFace = "nerd-face",
        WritingHand = "writing-hand",
        Laptop = "laptop",
        Gear = "gear",
        Hourglass = "hourglass",
        LightBulb = "light-bulb",
        CrystalBall = "crystal-ball",
        MagicWand = "magic-wand",
        Sparkles = "sparkles",
        MagnifyingGlass = "magnifying-glass",
        Eyes = "eyes",
        SpeechBubble = "speech-bubble",
        Books = "books",
        Cooking = "cooking",
        Snail = "snail",
    }
}

config_enum! {
    /// `effects.ai_motion_blocked`: the clip shown when an AI tool waits for you (docs/specs/ai-motion.md).
    AiBlocked default Random {
        /// A new one each time.
        Random = "random",
        BellhopBell = "bellhop-bell",
        Bell = "bell",
        Wave = "wave",
        RaisedEyebrow = "raised-eyebrow",
        Locked = "locked",
        Warning = "warning",
        FoldedHands = "folded-hands",
    }
}

config_enum! {
    /// `effects.ai_motion_done`: the clip shown when an AI tool finished (docs/specs/ai-motion.md).
    AiDone default Random {
        /// A new one each time.
        Random = "random",
        CheckMark = "check-mark",
        PartyPopper = "party-popper",
        ConfettiBall = "confetti-ball",
        PartyingFace = "partying-face",
        Rocket = "rocket",
        Trophy = "trophy",
        Hundred = "100",
        Clap = "clap",
        ThumbsUp = "thumbs-up",
        Salute = "salute",
        DirectHit = "direct-hit",
        Fireworks = "fireworks",
        StarStruck = "star-struck",
        Sunglasses = "sunglasses",
        HeartEyesCat = "heart-eyes-cat",
    }
}

config_enum! {
    /// `effects.ai_motion_error`: the clip shown when an AI tool failed (docs/specs/ai-motion.md).
    AiError default Random {
        /// A new one each time.
        Random = "random",
        CrossMark = "cross-mark",
        Skull = "skull",
        XEyes = "x-eyes",
        Melting = "melting",
        MindBlown = "mind-blown",
        Collision = "collision",
        Bomb = "bomb",
        Bug = "bug",
        Fire = "fire",
        BrokenChain = "broken-chain",
        Sweat = "sweat",
        RollingEyes = "rolling-eyes",
        ScreamCat = "scream-cat",
    }
}

config_enum! {
    /// `window.tab_bar`.
    TabBar default Auto {
        /// Shown with two or more tabs.
        Auto = "auto",
        /// Always shown.
        Always = "always",
        /// Never shown.
        Never = "never",
    }
}

config_enum! {
    /// `session.resume_agents` (FR-SS-7).
    ResumeAgents default Auto {
        /// Coding agents start again in their panes after a reboot.
        Auto = "auto",
        /// Agent panes come back as plain shells.
        Off = "off",
    }
}

config_enum! {
    /// `window.new_tab_cwd`.
    NewTabCwd default Inherit {
        /// The focused pane's working directory.
        Inherit = "inherit",
        /// The home directory.
        Home = "home",
    }
}

config_enum! {
    /// `appearance.theme` (SPEC 3.10).
    Theme default Lamp {
        /// Dark scene lit by the lamp.
        Lamp = "lamp",
        /// Light scene, lamp off by default.
        Daylight = "daylight",
    }
}

config_enum! {
    /// `appearance.scheme` (SPEC 3.10, night-scheme D298): the colour scheme of the lamp theme.
    Scheme default Paper {
        /// Light paper, dark ink (the lamp theme as before).
        Paper = "paper",
        /// Dark grey paper lit by the lamp, black outside it, light ink.
        Night = "night",
        /// Warm brown night.
        Dusk = "dusk",
        /// Blue drafting paper with a grid.
        Blueprint = "blueprint",
        /// Green marble and gold.
        Emerald = "emerald",
        /// Red safelight.
        Darkroom = "darkroom",
        /// Amber monitor with scan lines.
        Phosphor = "phosphor",
        /// Green and violet light.
        Aurora = "aurora",
        /// Stars in the shadow.
        Cosmos = "cosmos",
        /// Old manuscript, candle light.
        Parchment = "parchment",
        /// Pale pink paper, plum ink.
        Sakura = "sakura",
        /// A wood at night with fireflies.
        Firefly = "firefly",
        /// Black marble with golden veins.
        Onyx = "onyx",
        /// Baku at night: the bay and the Flame Towers.
        Baku = "baku",
        /// Gas clouds and bright stars.
        Nebula = "nebula",
        /// Mountains in mist under the moon.
        Highlands = "highlands",
        /// City lights behind a wet window.
        Rain = "rain",
        /// Clouds at sunrise.
        Dawn = "dawn",
        /// The sea floor under moving light.
        Caspian = "caspian",
        /// Jellyfish in the deep sea.
        Abyss = "abyss",
        /// Cooling lava with glowing cracks.
        Magma = "magma",
        /// The coloured glass of a Sheki window.
        Shebeke = "shebeke",
        /// A school blackboard with chalk.
        Chalkboard = "chalkboard",
        /// A circuit board with golden tracks.
        Circuit = "circuit",
        /// Dunes at sunset, a caravan.
        Sahara = "sahara",
        /// Newspaper with halftone dots in the shadow.
        Newsprint = "newsprint",
        /// Sky lanterns over a lake.
        Lanterns = "lanterns",
        /// Glowing mushrooms in a dark wood.
        Mushroom = "mushroom",
        /// An amethyst cave.
        Crystal = "crystal",
        /// Glowing waves under the stars.
        Lagoon = "lagoon",
        /// Northern lights over snowy mountains.
        Polar = "polar",
        /// A bamboo grove in moonlight.
        Bamboo = "bamboo",
        /// Cherry blossom at night, paper lanterns.
        Hanami = "hanami",
        /// Autumn leaves and warm lights.
        Maple = "maple",
        /// The Milky Way, falling stars, a tent.
        Meteor = "meteor",
        /// The burning hillside near Baku.
        Yanardag = "yanardag",
        /// Green malachite with a golden vein.
        Malachite = "malachite",
        /// Blue lapis with golden specks.
        Lapis = "lapis",
        /// Agate rings around an amethyst heart.
        Geode = "geode",
        /// Dark pottery mended with gold.
        Kintsugi = "kintsugi",
        /// Red marble with rose gold.
        Garnet = "garnet",
    }
}

impl Scheme {
    /// A ready-made theme (docs/specs/ready-themes.md), which brings its own paper and light.
    #[must_use]
    pub fn is_ready(self) -> bool {
        !matches!(self, Self::Paper | Self::Night)
    }

    /// Light ink on dark paper.
    #[must_use]
    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::Paper | Self::Parchment | Self::Sakura | Self::Dawn | Self::Newsprint
        )
    }

    /// It has a background picture, which `[background]` adjusts.
    #[must_use]
    pub fn has_picture(self) -> bool {
        self as usize >= Self::Firefly as usize && self != Self::Newsprint
    }
}

config_enum! {
    /// `lamp.model` (SPEC 3.3).
    LampModel default Bottom {
        /// Fixture in the bottom padding under the cursor column (SPEC 3.3.2).
        Bottom = "bottom",
        /// Cursor-anchored soft fan.
        Fan = "fan",
    }
}

config_enum! {
    /// `lamp.carry_modifier` (SPEC 3.3 Carry).
    CarryModifier default Option {
        /// Option + click on the lit area.
        Option = "option",
        /// Gesture disabled.
        None = "none",
    }
}

config_enum! {
    /// `lamp.bottom.gates` (SPEC 3.3.2, 3.11).
    BottomGates default Strict {
        /// No floor: corners as dark as the design mock (owner decision Q17).
        Mock = "mock",
        /// Floor from G1 4.5:1 / G2 3.0:1.
        Midway = "midway",
        /// Floor from G1 7:1 / G2 4.5:1.
        Strict = "strict",
    }
}

config_enum! {
    /// `ink.style` (SPEC 3.5).
    InkStyle default Fresh {
        /// Crisp (default since the mock match).
        Fresh = "fresh",
        /// Moderate perturbation.
        Seasoned = "seasoned",
        /// Reduced legibility, opt-in.
        Worn = "worn",
        /// No perturbation.
        Clean = "clean",
    }
}

config_enum! {
    /// `colors.mode` (SPEC 3.6).
    ColorMode default Ink {
        /// Ink palette and tone mapping.
        Ink = "ink",
        /// Colours as the application sends them.
        Exact = "exact",
    }
}

config_enum! {
    /// `font.weight` (SPEC 3.7).
    FontWeight default Medium {
        /// 400.
        Regular = "regular",
        /// 500 (synthesised on Courier Prime).
        Medium = "medium",
        /// 600.
        Semibold = "semibold",
        /// 700.
        Bold = "bold",
    }
}

config_enum! {
    /// `cursor.skin` (SPEC 3.8).
    CursorSkin default Guide {
        /// Serifed I-beam (type guide).
        Guide = "guide",
        /// Plain block.
        Classic = "classic",
    }
}

config_enum! {
    /// `input.option_as_meta` (FR-IN-2).
    OptionAsMeta default Left {
        /// Both Option keys compose characters.
        None = "none",
        /// Left Option is Meta.
        Left = "left",
        /// Right Option is Meta.
        Right = "right",
        /// Both are Meta.
        Both = "both",
    }
}

config_enum! {
    /// `bell.strength`.
    BellStrength default Medium {
        /// Soft.
        Soft = "soft",
        /// Medium.
        Medium = "medium",
        /// Strong.
        Strong = "strong",
    }
}

config_enum! {
    /// `sound.pack` (FR-SND-5).
    SoundPack default Mechanical {
        /// Recorded soft tactile switches, with key-up sounds.
        Mechanical = "mechanical",
        /// The synthesised typewriter bank.
        Typewriter = "typewriter",
    }
}

/// `[general]`.
#[derive(Debug, Clone, PartialEq)]
pub struct General {
    /// Profile used when none is requested.
    pub default_profile: String,
    /// Ask before closing a pane with a running foreground program.
    pub confirm_close_running: bool,
    /// What happens when the child exits.
    pub on_exit: OnExit,
}

impl Default for General {
    fn default() -> Self {
        Self {
            default_profile: "default".into(),
            confirm_close_running: true,
            on_exit: OnExit::Auto,
        }
    }
}

/// `[window]`.
#[allow(clippy::struct_excessive_bools, reason = "independent config switches")]
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// Initial columns.
    pub columns: u16,
    /// Initial rows.
    pub rows: u16,
    /// Sheet inner padding, pt.
    pub padding: f32,
    /// Desk frame around the sheets, pt.
    pub desk_margin: f32,
    /// Tab bar visibility.
    pub tab_bar: TabBar,
    /// Quick bar shown.
    pub quick_bar: bool,
    /// Restore the session at launch.
    pub restore: bool,
    /// Working directory of a new tab.
    pub new_tab_cwd: NewTabCwd,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            columns: 100,
            rows: 30,
            padding: 14.0,
            desk_margin: 0.0,
            tab_bar: TabBar::Auto,
            quick_bar: false,
            restore: true,
            new_tab_cwd: NewTabCwd::Inherit,
        }
    }
}

/// `[appearance]`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Appearance {
    /// Theme.
    pub theme: Theme,
    /// Colour scheme of the lamp theme; ignored in daylight (D298, D313).
    pub scheme: Scheme,
    /// macOS Light selects daylight, Dark selects lamp.
    pub follow_system: bool,
    /// Plain mode.
    pub plain: bool,
    /// Vignette strength; `None` = theme default.
    pub vignette: Option<f32>,
}

/// `[lamp.bottom]` (SPEC 3.3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct LampBottom {
    /// Half opening of the upward cone, degrees.
    pub half_angle: f32,
    /// Angular half-width of its penumbra, degrees.
    pub edge: f32,
    /// Contrast gates (the light floor follows).
    pub gates: BottomGates,
    /// Explicit light floor overriding the derived one.
    pub floor: Option<f32>,
    /// Lamp colour of the bottom model.
    pub colour: Color,
    /// Tilt of the beam axis from vertical, degrees (positive = to the right).
    pub tilt: f32,
}

impl Default for LampBottom {
    fn default() -> Self {
        Self {
            half_angle: 56.0,
            edge: 8.0,
            gates: BottomGates::Strict,
            floor: None,
            colour: Color(0xF9_E3_DD),
            tilt: 0.0,
        }
    }
}

/// `[lamp]` (SPEC 3.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Lamp {
    /// Lamp switch; `None` = theme default (lamp on, daylight off).
    pub enabled: Option<bool>,
    /// Light field model.
    pub model: LampModel,
    /// Light pool size.
    pub coverage: f32,
    /// Peak intensity.
    pub brightness: f32,
    /// Lamp colour `#FFE9D6` (0) to `#FFB98A` (1), fan model.
    pub warmth: f32,
    /// Light floor.
    pub ambient: f32,
    /// Lamp distance below the cursor, cell heights (fan).
    pub drop: f32,
    /// Fan half angle, degrees.
    pub half_angle: f32,
    /// Fan edge softness, degrees.
    pub edge: f32,
    /// Glow radius, cell heights.
    pub core_radius: f32,
    /// Cursor-row band half-height, cell heights (fan).
    pub band_height: f32,
    /// Light outside the fan.
    pub spill: f32,
    /// Reach below the lamp relative to above.
    pub below_ratio: f32,
    /// Long soft tail weight.
    pub tail: f32,
    /// Flicker amplitude.
    pub flicker: f32,
    /// Follow time constant, ms.
    pub follow_ms: f32,
    /// Extra multiplier for unfocused panes.
    pub unfocused_dim: f32,
    /// Wide round light without a meaningful cursor.
    pub reading_mode: bool,
    /// Pick the lamp up with the mouse.
    pub carry: bool,
    /// Carry modifier.
    pub carry_modifier: CarryModifier,
    /// `[lamp.bottom]`.
    pub bottom: LampBottom,
}

impl Default for Lamp {
    fn default() -> Self {
        Self {
            enabled: None,
            model: LampModel::Bottom,
            coverage: 0.50,
            brightness: 1.00,
            warmth: 0.55,
            ambient: 0.16,
            drop: 3.5,
            half_angle: 56.0,
            edge: 18.0,
            core_radius: 4.0,
            band_height: 2.0,
            spill: 0.06,
            below_ratio: 0.12,
            tail: 0.35,
            flicker: 0.015,
            follow_ms: 60.0,
            unfocused_dim: 0.85,
            reading_mode: true,
            carry: true,
            carry_modifier: CarryModifier::Option,
            bottom: LampBottom::default(),
        }
    }
}

/// `[paper]` (SPEC 3.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    /// Paper colour of the paper scheme and daylight; `None` = theme default.
    pub color: Option<Color>,
    /// Lit-centre grey of the night scheme (D302); `None` = `#3A3A3A`.
    pub night_color: Option<Color>,
    /// Texture strength.
    pub texture: f32,
}

impl Default for Paper {
    fn default() -> Self {
        Self {
            color: None,
            night_color: None,
            texture: 1.0,
        }
    }
}

/// `[background]` (docs/specs/ready-themes.md FR-RT-8..10), each 0..1.
#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    /// Blur of a theme's picture.
    pub blur: f32,
    /// How much of the picture shows.
    pub strength: f32,
    /// How calm the picture is behind text.
    pub calm_text: f32,
    /// How dark the sheet is where the lamp does not reach.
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

/// `[ink]` (SPEC 3.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Ink {
    /// Ink style.
    pub style: InkStyle,
    /// Ink alpha multiplier.
    pub darkness: f32,
    /// Emissive ink in shadow (fan model only).
    pub glow_in_shadow: bool,
    /// Hysteresis of the dark / emissive switch.
    pub glow_hysteresis: f32,
    /// Strike animation on typing.
    pub strike_animation: bool,
    /// Ink in the lamp's light is drawn clean (no jitter, bleed, ribbon or density noise);
    /// the style's perturbation stays in the shadow.
    pub lit_clean: bool,
}

impl Default for Ink {
    fn default() -> Self {
        Self {
            style: InkStyle::Fresh,
            darkness: 1.2,
            glow_in_shadow: true,
            glow_hysteresis: 1.10,
            strike_animation: true,
            lit_clean: true,
        }
    }
}

/// `[colors]` (SPEC 3.6).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Colors {
    /// Colour mapping.
    pub mode: ColorMode,
    /// Default foreground.
    pub foreground: Option<Color>,
    /// Default background.
    pub background: Option<Color>,
    /// Cursor colour.
    pub cursor: Option<Color>,
    /// Selection colour.
    pub selection: Option<Color>,
    /// The 16 ANSI colours.
    pub palette: Option<[Color; 16]>,
}

/// `[font]` (SPEC 3.7).
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// Family (first in the fallback chain).
    pub family: String,
    /// Size, pt.
    pub size: f32,
    /// Line height multiplier.
    pub line_height: f32,
    /// Extra letter spacing, pt.
    pub letter_spacing: f32,
    /// Ligatures.
    pub ligatures: bool,
    /// Weight of normal text.
    pub weight: FontWeight,
    /// Synthetic emboldening, device px.
    pub embolden: f32,
    /// Bold text uses the bright colours.
    pub bold_is_bright: bool,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: "Courier Prime".into(),
            size: 15.0,
            line_height: 1.25,
            letter_spacing: 0.0,
            ligatures: false,
            weight: FontWeight::Medium,
            embolden: 0.0,
            bold_is_bright: false,
        }
    }
}

/// `[cursor]` (SPEC 3.8).
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    /// Cursor skin for the default shape.
    pub skin: CursorSkin,
    /// Blink unless the application chooses.
    pub blink: bool,
    /// Blink half period, ms.
    pub blink_interval_ms: u32,
    /// Stop blinking after this many seconds without input; 0 = never.
    pub blink_timeout_s: u32,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            skin: CursorSkin::Guide,
            blink: true,
            // docs/DEVIATIONS.md D57: 600 ms half period (1.2 s period, as Ghostty).
            blink_interval_ms: 600,
            blink_timeout_s: 0,
        }
    }
}

/// `[scrollback]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Scrollback {
    /// Lines kept.
    pub lines: u32,
}

impl Default for Scrollback {
    fn default() -> Self {
        Self { lines: 10_000 }
    }
}

/// `[scroll]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Scroll {
    /// Lines per wheel step.
    pub multiplier: u32,
    /// Wheel sends arrow keys on the alternate screen.
    pub alt_screen_arrows: bool,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            multiplier: 3,
            alt_screen_arrows: true,
        }
    }
}

/// `[input]`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Input {
    /// Option keys acting as Meta.
    pub option_as_meta: OptionAsMeta,
}

/// Default `selection.word_separators` (FR-SEL-1; equal to `inkterm_term::WORD_SEPARATORS`).
pub const WORD_SEPARATORS: &str = " \t\"'`()[]{}<>|,;:";

/// `[selection]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    /// Copy a mouse selection to the clipboard.
    pub copy_on_select: bool,
    /// Characters ending a double-click word.
    pub word_separators: String,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            copy_on_select: true,
            word_separators: WORD_SEPARATORS.into(),
        }
    }
}

/// `[paste]` (SEC-3).
#[derive(Debug, Clone, PartialEq)]
pub struct Paste {
    /// Confirm an unbracketed multi-line paste.
    pub confirm_multiline: bool,
    /// Confirm a paste with control characters.
    pub confirm_control_chars: bool,
}

impl Default for Paste {
    fn default() -> Self {
        Self {
            confirm_multiline: true,
            confirm_control_chars: true,
        }
    }
}

/// Default and ceiling of `clipboard.osc52_max_bytes` (docs/DEVIATIONS.md D60; equal to
/// `inkterm_term::OSC52_MAX_BYTES_DEFAULT`).
pub const OSC52_MAX_BYTES: u64 = 786_432;

/// `[clipboard]` (SEC-2).
#[derive(Debug, Clone, PartialEq)]
pub struct Clipboard {
    /// Allow OSC 52 writes.
    pub osc52_write: bool,
    /// Allow OSC 52 reads (asks each time).
    pub osc52_read: bool,
    /// Largest OSC 52 write, decoded bytes.
    pub osc52_max_bytes: u64,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            osc52_write: true,
            osc52_read: false,
            osc52_max_bytes: OSC52_MAX_BYTES,
        }
    }
}

/// `[links]` (FR-LNK-1, SEC-4).
#[derive(Debug, Clone, PartialEq)]
pub struct Links {
    /// Schemes that may be opened.
    pub schemes: Vec<String>,
    /// Detect URLs in plain text.
    pub detect_urls: bool,
}

impl Default for Links {
    fn default() -> Self {
        Self {
            schemes: ["http", "https", "mailto", "file"]
                .map(String::from)
                .to_vec(),
            detect_urls: true,
        }
    }
}

/// `[bell]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Bell {
    /// Audible bell.
    pub audio: bool,
    /// Visual bell.
    pub visual: bool,
    /// Bell strength.
    pub strength: BellStrength,
}

impl Default for Bell {
    fn default() -> Self {
        Self {
            audio: true,
            visual: true,
            strength: BellStrength::Medium,
        }
    }
}

/// `[sound]` (FR-SND).
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// Typewriter sounds.
    pub enabled: bool,
    /// Sound pack (global, not in profiles).
    pub pack: SoundPack,
    /// Volume.
    pub volume: f32,
    /// Silent while Secure Keyboard Entry is on.
    pub mute_on_secure_input: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            enabled: false,
            pack: SoundPack::Mechanical,
            volume: 0.5,
            mute_on_secure_input: true,
        }
    }
}

/// `[visitors]` (docs/specs/visitors.md): who may come into the dark corner. Global only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "independent config switches")]
pub struct Visitors {
    /// Seconds between one visitor and the next, 5..600 (D399).
    pub interval_s: u32,
    pub father_frost: FatherFrost,
    pub astronaut: bool,
    pub robot: bool,
    pub ninja: bool,
    pub duck: bool,
    pub snail: bool,
    pub raccoon: bool,
    pub imp: bool,
    pub hunter: bool,
}

impl Visitors {
    /// Nobody comes: what `effects.wanderer = false` of an older file means.
    pub const NOBODY: Self = Self {
        interval_s: 45,
        father_frost: FatherFrost::Off,
        astronaut: false,
        robot: false,
        ninja: false,
        duck: false,
        snail: false,
        raccoon: false,
        imp: false,
        hunter: false,
    };
}

impl Default for Visitors {
    fn default() -> Self {
        Self {
            interval_s: 45,
            father_frost: FatherFrost::Auto,
            astronaut: true,
            robot: true,
            ninja: true,
            duck: true,
            snail: true,
            raccoon: true,
            imp: true,
            hunter: true,
        }
    }
}

/// `[effects]` (FR-FX, clear-screen letter fall). Global only: not a profile table (D153).
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "independent config switches")]
pub struct Effects {
    /// The effect runs (also off while macOS Reduce Motion is on).
    pub enabled: bool,
    /// Gravity, pt/s^2.
    pub gravity: f32,
    /// Bounce energy kept on the floor (speed factor).
    pub restitution: f32,
    /// Plus or minus fraction applied to `restitution` per bounce.
    pub jitter: f32,
    /// Horizontal speed kept per 1/60 s while resting on the floor.
    pub friction: f32,
    /// Spread of start delays, s (bottom rows first).
    pub stagger: f32,
    /// Whole effect, s.
    pub duration: f32,
    /// Linear fade at the end, s (at most `duration`).
    pub fade: f32,
    /// Live falling glyphs per window.
    pub max_glyphs: u32,
    /// Landing ticks (only while `sound.enabled`).
    pub sound: bool,
    /// A small mark at the top-right of a pane when a command finishes (FR-MARK-7); needs OSC 133.
    pub result_mark: bool,
    /// Rain or snow in the dark part of the sheet (docs/specs/weather.md); the window's weather
    /// button cycles it.
    pub weather: Weather,
    /// The animated status of AI tools (OSC 7501) in the pane's corner (docs/specs/ai-motion.md).
    pub ai_motion: bool,
    /// Its night, long-session and welcome clips.
    pub ai_motion_mood: bool,
    pub ai_motion_working: AiWorking,
    pub ai_motion_blocked: AiBlocked,
    pub ai_motion_done: AiDone,
    pub ai_motion_error: AiError,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            gravity: 2400.0,
            restitution: 0.42,
            jitter: 0.20,
            friction: 0.86,
            stagger: 0.24,
            duration: 2.6,
            fade: 0.6,
            max_glyphs: 4000,
            sound: true,
            result_mark: true,
            weather: Weather::Clear,
            ai_motion: true,
            ai_motion_mood: true,
            ai_motion_working: AiWorking::Random,
            ai_motion_blocked: AiBlocked::Random,
            ai_motion_done: AiDone::Random,
            ai_motion_error: AiError::Random,
        }
    }
}

/// `[shell_integration]` (FR-SH).
#[derive(Debug, Clone, PartialEq)]
pub struct ShellIntegration {
    /// Inject the OSC 133 integration into new zsh and bare interactive bash shells (no rc file edit).
    pub inject: bool,
    /// Notify when a command ran longer than this, s.
    pub notify_after_s: u32,
    /// Record OSC 133 prompt marks.
    pub prompt_marks: bool,
    /// Vim colours (syntax and the Inkterm scheme) when the user has no vimrc; needs `inject`.
    pub editor_defaults: bool,
}

impl Default for ShellIntegration {
    fn default() -> Self {
        Self {
            inject: true,
            notify_after_s: 30,
            prompt_marks: true,
            editor_defaults: true,
        }
    }
}

/// `[images]` (FR-IMG, SEC-5).
#[derive(Debug, Clone, PartialEq)]
pub struct Images {
    /// Image protocols on.
    pub enabled: bool,
    /// Kitty file transmission (`t=f/t/s`).
    pub kitty_file_transfer: bool,
    /// Pixels per image.
    pub max_pixels: u64,
    /// Width or height per image.
    pub max_dimension: u32,
    /// Image memory per pane, MB.
    pub memory_limit_mb: u32,
    /// Sixel colour registers.
    pub sixel_color_registers: u32,
}

impl Default for Images {
    fn default() -> Self {
        Self {
            enabled: true,
            kitty_file_transfer: false,
            max_pixels: 67_108_864,
            max_dimension: 16_384,
            memory_limit_mb: 320,
            sixel_color_registers: 256,
        }
    }
}

/// `[session]` (session server, FR-SS-1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Session {
    /// Panes live in the session server and survive a quit (`false`: in-app panes, D-SS-6).
    /// Read at launch only.
    pub persistent: bool,
    /// Resume coding agents in their panes on a cold restore (FR-SS-7, D-SS-38).
    pub resume_agents: ResumeAgents,
}

/// `[hotkey_window]` (FR-HK).
#[derive(Debug, Clone, PartialEq)]
pub struct HotkeyWindow {
    /// Global hotkey registered.
    pub enabled: bool,
    /// The global chord.
    pub key: Chord,
    /// Height as a fraction of the screen.
    pub height: f32,
    /// Hide when it loses focus.
    pub hide_on_blur: bool,
    /// Profile of its panes.
    pub profile: String,
}

impl Default for HotkeyWindow {
    fn default() -> Self {
        Self {
            enabled: false,
            key: Chord {
                mods: crate::keys::Mods {
                    ctrl: true,
                    ..crate::keys::Mods::default()
                },
                key: crate::keys::ChordKey::Char('`'),
            },
            height: 0.45,
            hide_on_blur: true,
            profile: "default".into(),
        }
    }
}

config_enum! {
    /// `sidebar.mode` (FR-SB-4): when the sidebar is shown.
    SidebarMode default Auto {
        /// Shown with two or more workspaces.
        Auto = "auto",
        /// Always shown.
        Always = "always",
        /// Never shown.
        Never = "never",
    }
}

config_enum! {
    /// `sidebar.side` (D460): the window edge the sidebar sits at.
    SidebarSide default Left {
        /// The left edge.
        Left = "left",
        /// The right edge.
        Right = "right",
    }
}

config_enum! {
    /// `sidebar.collapsed` (FR-SB-5): what Cmd+B collapses to.
    SidebarCollapsed default Strip {
        /// A 40 pt strip with one cell per workspace.
        Strip = "strip",
        /// Zero width.
        Hidden = "hidden",
    }
}

config_enum! {
    /// `sidebar.detail` (FR-SB-7): how much a row shows.
    SidebarDetail default Standard {
        /// Labels, directory, running time and exit status.
        Standard = "standard",
        /// Status marks only.
        Minimal = "minimal",
    }
}

/// `[sidebar]` (FR-SB-13). Window-level: profiles cannot override it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches, one per config key"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct Sidebar {
    /// When the sidebar is shown.
    pub mode: SidebarMode,
    /// The window edge the sidebar sits at.
    pub side: SidebarSide,
    /// What Cmd+B collapses to.
    pub collapsed: SidebarCollapsed,
    /// Width in points.
    pub width: u16,
    /// How much a row shows.
    pub detail: SidebarDetail,
    /// Running time beside running commands.
    pub elapsed: bool,
    /// The marks of working and waiting sessions move.
    pub status_motion: bool,
    /// Why a session waits and for how long.
    pub status_detail: bool,
    /// The lamp points to a session that waits.
    pub lamp_points: bool,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            mode: SidebarMode::Auto,
            side: SidebarSide::Left,
            collapsed: SidebarCollapsed::Strip,
            width: 220,
            detail: SidebarDetail::Standard,
            elapsed: false,
            status_motion: true,
            status_detail: true,
            lamp_points: true,
        }
    }
}

/// The whole configuration file (SPEC 7).
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `[general]`.
    pub general: General,
    /// `[window]`.
    pub window: Window,
    /// `[sidebar]`.
    pub sidebar: Sidebar,
    /// `[appearance]`.
    pub appearance: Appearance,
    /// `[lamp]` and `[lamp.bottom]`.
    pub lamp: Lamp,
    /// `[paper]`.
    pub paper: Paper,
    /// `[background]`.
    pub background: Background,
    /// `[ink]`.
    pub ink: Ink,
    /// `[colors]`.
    pub colors: Colors,
    /// `[font]`.
    pub font: Font,
    /// `[cursor]`.
    pub cursor: Cursor,
    /// `[scrollback]`.
    pub scrollback: Scrollback,
    /// `[scroll]`.
    pub scroll: Scroll,
    /// `[input]`.
    pub input: Input,
    /// `[selection]`.
    pub selection: Selection,
    /// `[paste]`.
    pub paste: Paste,
    /// `[clipboard]`.
    pub clipboard: Clipboard,
    /// `[links]`.
    pub links: Links,
    /// `[bell]`.
    pub bell: Bell,
    /// `[sound]`.
    pub sound: Sound,
    /// `[effects]`.
    pub effects: Effects,
    /// `[visitors]`.
    pub visitors: Visitors,
    /// `[shell_integration]`.
    pub shell_integration: ShellIntegration,
    /// `[images]`.
    pub images: Images,
    /// `[hotkey_window]`.
    pub hotkey_window: HotkeyWindow,
    /// `[session]`.
    pub session: Session,
    /// `[keybindings]`: the user's entries only; see [`Config::keybindings`].
    pub keybindings: BTreeMap<Chord, Binding>,
    /// `[profiles.NAME]`; `default` always exists.
    pub profiles: BTreeMap<String, Profile>,
}

impl Default for Config {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert("default".to_owned(), Profile::default());
        Self {
            general: General::default(),
            window: Window::default(),
            sidebar: Sidebar::default(),
            appearance: Appearance::default(),
            lamp: Lamp::default(),
            paper: Paper::default(),
            background: Background::default(),
            ink: Ink::default(),
            colors: Colors::default(),
            font: Font::default(),
            cursor: Cursor::default(),
            scrollback: Scrollback::default(),
            scroll: Scroll::default(),
            input: Input::default(),
            selection: Selection::default(),
            paste: Paste::default(),
            clipboard: Clipboard::default(),
            links: Links::default(),
            bell: Bell::default(),
            sound: Sound::default(),
            effects: Effects::default(),
            visitors: Visitors::default(),
            shell_integration: ShellIntegration::default(),
            images: Images::default(),
            hotkey_window: HotkeyWindow::default(),
            session: Session::default(),
            keybindings: BTreeMap::new(),
            profiles,
        }
    }
}

impl Config {
    /// Default bindings of SPEC 6 merged with `[keybindings]`.
    #[must_use]
    pub fn keybindings(&self) -> BTreeMap<Chord, crate::keys::Action> {
        crate::keys::effective_bindings(&self.keybindings)
    }
}

/// One key of the schema.
pub struct Field {
    /// Table (`"lamp.bottom"` for the nested table).
    pub section: &'static str,
    /// Key.
    pub key: &'static str,
    /// Type and range.
    pub kind: Kind,
    /// Comment of the default file.
    pub doc: &'static str,
    /// Example value written (commented out) for an optional key without a default.
    pub example: Option<&'static str>,
    /// Reads the field.
    pub get: fn(&Config) -> Val,
    /// Writes the field (value already checked against `kind`).
    pub set: fn(&mut Config, Val),
}

impl fmt::Debug for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Field({}.{})", self.section, self.key)
    }
}

impl Field {
    /// `section.key`.
    #[must_use]
    pub fn path(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }
}

/// Tables of the schema with their comment in the default file, in file order.
pub const SECTIONS: &[(&str, &str)] = &[
    ("general", "General behaviour."),
    ("window", "New windows and the sheet layout (SPEC 3.2)."),
    (
        "sidebar",
        "Workspace sidebar (FR-SB-13). Window-level: profiles cannot override it.",
    ),
    ("appearance", "Theme and plain mode (SPEC 3.10, 3.11)."),
    (
        "lamp",
        "The desk lamp (SPEC 3.3). Lengths in cell heights unless noted.",
    ),
    (
        "lamp.bottom",
        "Bottom lamp model (SPEC 3.3.2): fixture in the bottom padding under the cursor column.",
    ),
    ("paper", "The paper sheet (SPEC 3.4)."),
    (
        "background",
        "The picture of a theme that has one, and the shadow around the lamp's light.",
    ),
    ("ink", "Ink rendering (SPEC 3.5)."),
    (
        "colors",
        "Colour mapping (SPEC 3.6). Optional: foreground, background, cursor, selection\n\
         (\"#RRGGBB\") and palette (16 colours, ANSI 0..15).",
    ),
    ("font", "Typography (SPEC 3.7)."),
    ("cursor", "Cursor (SPEC 3.8)."),
    ("scrollback", "Scrollback buffer (FR-VT-3)."),
    ("scroll", "Mouse wheel."),
    ("input", "Keyboard (FR-IN-2)."),
    ("selection", "Mouse selection (FR-SEL-1)."),
    ("paste", "Paste protection (SEC-3)."),
    ("clipboard", "OSC 52 clipboard access (SEC-2)."),
    ("links", "Hyperlinks and URL detection (FR-LNK-1, SEC-4)."),
    ("bell", "Terminal bell."),
    ("sound", "Typewriter sounds (FR-SND)."),
    (
        "effects",
        "Letter fall (FR-FX), result mark (FR-MARK), weather and AI status animations. Global only,\n\
         not in profiles. `enabled`, `sound`, `result_mark`, `weather` and `ai_motion*` apply at\n\
         once; the physics keys apply to the next clear.",
    ),
    (
        "visitors",
        "Who may come into the dark corner while the terminal rests (FR-VIS), one at random,\n\
         with a pause between them set by interval_s. Off while macOS Reduce Motion is on, in\n\
         plain mode and in the daylight theme.",
    ),
    ("shell_integration", "Shell integration (FR-SH)."),
    ("images", "Inline images (FR-IMG, SEC-5)."),
    ("hotkey_window", "Drop-down hotkey window (FR-HK)."),
    (
        "session",
        "Session server (FR-SS). Read at launch: a change applies to the next launch.",
    ),
];

/// Tables a profile may override (FR-CFG-2).
pub const PROFILE_SECTIONS: &[&str] = &[
    "appearance",
    "lamp",
    "lamp.bottom",
    "paper",
    "background",
    "ink",
    "colors",
    "font",
    "cursor",
    "scrollback",
];

macro_rules! field {
    ($sec:literal . $key:literal => $($path:ident).+ : $kind:expr, $doc:literal) => {
        field!(@ $sec, $key, $kind, $doc, None, $($path).+)
    };
    ($sec:literal . $key:literal => $($path:ident).+ : $kind:expr, $doc:literal, example $ex:literal) => {
        field!(@ $sec, $key, $kind, $doc, Some($ex), $($path).+)
    };
    (@ $sec:expr, $key:expr, $kind:expr, $doc:expr, $ex:expr, $($path:ident).+) => {
        Field {
            section: $sec,
            key: $key,
            kind: $kind,
            doc: $doc,
            example: $ex,
            get: |c| ConfVal::to_val(&c.$($path).+),
            set: |c, v| {
                if let Some(x) = ConfVal::from_val(v) {
                    c.$($path).+ = x;
                }
            },
        }
    };
}

const fn int(min: i64, max: i64) -> Kind {
    Kind::Int { min, max }
}

const fn num(min: f32, max: f32) -> Kind {
    Kind::Float { min, max }
}

/// Every key of SPEC 7 except `[keybindings]` and `[profiles]`, in file order.
pub static FIELDS: &[Field] = &[
    field!("general"."default_profile" => general.default_profile: Kind::Str,
        "Profile for new windows and tabs when none is chosen."),
    field!("general"."confirm_close_running" => general.confirm_close_running: Kind::Bool,
        "Ask before closing a pane whose foreground program is not the shell."),
    field!("general"."on_exit" => general.on_exit: Kind::Enum(OnExit::NAMES),
        "When the program exits: close, hold until a key, or auto (close on status 0)."),
    field!("window"."columns" => window.columns: int(2, 1000), "Initial columns."),
    field!("window"."rows" => window.rows: int(1, 500), "Initial rows."),
    field!("window"."padding" => window.padding: num(0.0, 100.0),
        "Sheet inner padding, pt; the bottom is raised to the lamp fixture's minimum (3.3.3)."),
    field!("window"."desk_margin" => window.desk_margin: num(0.0, 40.0),
        "Desk frame around the sheets, pt; 0 = paper edge to edge."),
    field!("window"."tab_bar" => window.tab_bar: Kind::Enum(TabBar::NAMES), "Tab bar visibility."),
    field!("window"."quick_bar" => window.quick_bar: Kind::Bool, "Show the quick bar."),
    field!("window"."restore" => window.restore: Kind::Bool,
        "Restore windows, tabs, splits and working directories at launch."),
    field!("window"."new_tab_cwd" => window.new_tab_cwd: Kind::Enum(NewTabCwd::NAMES),
        "Working directory of a new tab: the focused pane's or home."),
    field!("sidebar"."mode" => sidebar.mode: Kind::Enum(SidebarMode::NAMES),
        "When the sidebar shows: auto (two or more workspaces), always or never."),
    field!("sidebar"."side" => sidebar.side: Kind::Enum(SidebarSide::NAMES),
        "The window edge the sidebar sits at: left or right."),
    field!("sidebar"."collapsed" => sidebar.collapsed: Kind::Enum(SidebarCollapsed::NAMES),
        "What Cmd+B collapses to: strip (a 40 pt status rail) or hidden."),
    field!("sidebar"."width" => sidebar.width: int(160, 400),
        "Width in points. Dragging the edge changes this window only."),
    field!("sidebar"."detail" => sidebar.detail: Kind::Enum(SidebarDetail::NAMES),
        "standard (labels, directory, running time) or minimal (status marks only)."),
    field!("sidebar"."elapsed" => sidebar.elapsed: Kind::Bool,
        "Show the running time beside running commands (off by default)."),
    field!("sidebar"."status_motion" => sidebar.status_motion: Kind::Bool,
        "Animate the marks of sessions that work or wait for you (still with Reduce Motion)."),
    field!("sidebar"."status_detail" => sidebar.status_detail: Kind::Bool,
        "Show why a session waits for you and for how long."),
    field!("sidebar"."lamp_points" => sidebar.lamp_points: Kind::Bool,
        "The lamp leans to a session that has waited for you for 30 seconds, once a minute."),
    field!("appearance"."theme" => appearance.theme: Kind::Enum(Theme::NAMES), "Theme."),
    field!("appearance"."scheme" => appearance.scheme: Kind::Enum(Scheme::NAMES),
        "Colour scheme of the lamp theme: paper (light paper, dark ink), night (dark grey under the lamp, black outside it, light ink) or a ready-made theme with its own paper, light and inks: dusk, blueprint, emerald, darkroom, phosphor, aurora, cosmos, parchment, sakura, newsprint, and with a background picture firefly, onyx, baku, nebula, highlands, rain, dawn, caspian, abyss, magma, shebeke, chalkboard, circuit, sahara, lanterns, mushroom, crystal, lagoon, polar, bamboo, hanami, maple, meteor, yanardag, malachite, lapis, geode, kintsugi, garnet; ignored in daylight."),
    field!("appearance"."follow_system" => appearance.follow_system: Kind::Bool,
        "Follow macOS: Light selects daylight, Dark selects lamp."),
    field!("appearance"."plain" => appearance.plain: Kind::Bool,
        "Plain mode: no legibility-reducing effect."),
    field!("appearance"."vignette" => appearance.vignette: num(0.0, 1.0),
        "Vignette strength; theme default when absent (lamp 0.55, daylight 0.15).",
        example "0.55"),
    field!("lamp"."enabled" => lamp.enabled: Kind::Bool,
        "Lamp switch; theme default when absent (lamp theme on, daylight off).",
        example "true"),
    field!("lamp"."model" => lamp.model: Kind::Enum(LampModel::NAMES),
        "Light field: fixture under the cursor column (bottom) or cursor-anchored fan."),
    field!("lamp"."coverage" => lamp.coverage: num(0.0, 1.0),
        "Pool size: 0..1 maps to a radius of 260..900 pt."),
    field!("lamp"."brightness" => lamp.brightness: num(0.3, 1.6), "Peak intensity."),
    field!("lamp"."warmth" => lamp.warmth: num(0.0, 1.0),
        "Lamp colour #FFE9D6 (0) to #FFB98A (1); fan model (bottom uses lamp.bottom.colour)."),
    field!("lamp"."ambient" => lamp.ambient: num(0.05, 0.6), "Light floor of the room."),
    field!("lamp"."drop" => lamp.drop: num(0.0, 6.0),
        "Lamp distance below the cursor cell; fan model only."),
    field!("lamp"."half_angle" => lamp.half_angle: num(40.0, 90.0),
        "Fan half opening, degrees from vertical; fan model."),
    field!("lamp"."edge" => lamp.edge: num(2.0, 30.0), "Fan edge softness, degrees; fan model."),
    field!("lamp"."core_radius" => lamp.core_radius: num(0.0, 8.0),
        "Radius of the round glow around the lamp."),
    field!("lamp"."band_height" => lamp.band_height: num(0.0, 3.0),
        "Half-height of the cursor-row band; fan model."),
    field!("lamp"."spill" => lamp.spill: num(0.0, 0.3), "Fraction of light outside the fan."),
    field!("lamp"."below_ratio" => lamp.below_ratio: num(0.05, 0.15),
        "Reach below the lamp relative to above."),
    field!("lamp"."tail" => lamp.tail: num(0.0, 1.0), "Weight of the long soft tail."),
    field!("lamp"."flicker" => lamp.flicker: num(0.0, 0.05), "Flicker amplitude."),
    field!("lamp"."follow_ms" => lamp.follow_ms: num(0.0, 400.0),
        "Time constant of the follow spring, ms."),
    field!("lamp"."unfocused_dim" => lamp.unfocused_dim: num(0.5, 1.0),
        "Light multiplier of unfocused panes."),
    field!("lamp"."reading_mode" => lamp.reading_mode: Kind::Bool,
        "Wide round light when there is no meaningful cursor."),
    field!("lamp"."carry" => lamp.carry: Kind::Bool, "Pick the lamp up with the mouse."),
    field!("lamp"."carry_modifier" => lamp.carry_modifier: Kind::Enum(CarryModifier::NAMES),
        "Modifier of the carry click; none disables the gesture."),
    field!("lamp.bottom"."half_angle" => lamp.bottom.half_angle: num(20.0, 90.0),
        "Half opening of the upward cone from the fixture, degrees."),
    field!("lamp.bottom"."edge" => lamp.bottom.edge: num(2.0, 30.0),
        "Angular half-width of its penumbra, degrees (the linear width grows with the distance)."),
    field!("lamp.bottom"."gates" => lamp.bottom.gates: Kind::Enum(BottomGates::NAMES),
        "Contrast gates, the light floor follows: mock (no floor, as dark as the design mock),\n\
         midway (4.5:1 / 3.0:1) or strict (7:1 / 4.5:1)."),
    field!("lamp.bottom"."floor" => lamp.bottom.floor: num(0.0, 1.0),
        "Advanced: explicit light floor overriding the one derived from gates (0 = none).",
        example "0.0"),
    field!("lamp.bottom"."colour" => lamp.bottom.colour: Kind::Color,
        "Lamp colour of the bottom model (used instead of warmth)."),
    field!("lamp.bottom"."tilt" => lamp.bottom.tilt: num(-30.0, 30.0),
        "Tilt of the beam axis from vertical, degrees (positive = to the right)."),
    field!("paper"."color" => paper.color: Kind::Color,
        "Paper colour; theme default when absent (lamp #EADBD0, daylight #EFE6D6).",
        example "\"#EADBD0\""),
    field!("paper"."night_color" => paper.night_color: Kind::Color,
        "Night scheme: the paper's grey where the lamp is brightest (default #3A3A3A); it falls off toward black. Any colour is accepted; text contrast is guaranteed only for dark greys.",
        example "\"#3A3A3A\""),
    field!("paper"."texture" => paper.texture: num(0.0, 2.0), "Paper texture strength."),
    field!("background"."blur" => background.blur: num(0.0, 1.0),
        "Blur of the theme's picture (0 = sharp)."),
    field!("background"."strength" => background.strength: num(0.0, 1.0),
        "How much of the picture shows over the plain paper."),
    field!("background"."calm_text" => background.calm_text: num(0.0, 1.0),
        "How soft and dim the picture is behind text; below 1 text can be hard to read on bright places."),
    field!("background"."shadow" => background.shadow: num(0.0, 1.0),
        "Darkness where the lamp does not reach: 0 = as light as in the lamp's light, 0.5 = the scheme's own shadow, 1 = black on dark paper, as dark as the ink allows on light paper. Every scheme of the lamp theme."),
    field!("ink"."style" => ink.style: Kind::Enum(InkStyle::NAMES), "Ink style."),
    field!("ink"."darkness" => ink.darkness: num(0.6, 1.2),
        "Ink alpha multiplier (capped at full density)."),
    field!("ink"."glow_in_shadow" => ink.glow_in_shadow: Kind::Bool,
        "Glowing ink in shadow; fan model only (the bottom model always uses dark ink)."),
    field!("ink"."glow_hysteresis" => ink.glow_hysteresis: num(1.0, 1.25),
        "Hysteresis of the dark / glowing ink switch."),
    field!("ink"."strike_animation" => ink.strike_animation: Kind::Bool,
        "Typewriter strike animation."),
    field!("ink"."lit_clean" => ink.lit_clean: Kind::Bool,
        "Ink in the lamp's light is drawn clean; the ink style's texture stays in the shadow."),
    field!("colors"."mode" => colors.mode: Kind::Enum(ColorMode::NAMES),
        "ink: ink palette and tone mapping; exact: colours as sent."),
    field!("colors"."foreground" => colors.foreground: Kind::Color, "Default foreground.",
        example "\"#1A1210\""),
    field!("colors"."background" => colors.background: Kind::Color, "Default background.",
        example "\"#EADBD0\""),
    field!("colors"."cursor" => colors.cursor: Kind::Color, "Cursor colour.",
        example "\"#1A1210\""),
    field!("colors"."selection" => colors.selection: Kind::Color, "Selection highlighter.",
        example "\"#E8B45A\""),
    field!("colors"."palette" => colors.palette: Kind::Palette, "ANSI colours 0..15.",
        example "[\"#000000\", ...16 colours]"),
    field!("font"."family" => font.family: Kind::Str,
        "Family; fallback: Courier Prime, Menlo, system."),
    field!("font"."size" => font.size: num(4.0, 96.0), "Size, pt."),
    field!("font"."line_height" => font.line_height: num(0.8, 3.0), "Line height, times the size."),
    field!("font"."letter_spacing" => font.letter_spacing: num(-2.0, 10.0),
        "Extra letter spacing, pt."),
    field!("font"."ligatures" => font.ligatures: Kind::Bool, "Programming ligatures."),
    field!("font"."weight" => font.weight: Kind::Enum(FontWeight::NAMES),
        "Weight of normal text; a missing face is synthesised (bold text uses 700)."),
    field!("font"."embolden" => font.embolden: num(0.0, 1.0),
        "Extra synthetic emboldening, device px."),
    field!("font"."bold_is_bright" => font.bold_is_bright: Kind::Bool,
        "Bold text uses the bright colours."),
    field!("cursor"."skin" => cursor.skin: Kind::Enum(CursorSkin::NAMES),
        "Default cursor: guide (serifed I-beam) or classic (block)."),
    field!("cursor"."blink" => cursor.blink: Kind::Bool,
        "Blink; DECSCUSR / mode 12 from the application override it."),
    field!("cursor"."blink_interval_ms" => cursor.blink_interval_ms: int(100, 5000),
        "Blink half period, ms (visible this long, then hidden this long)."),
    field!("cursor"."blink_timeout_s" => cursor.blink_timeout_s: int(0, 86_400),
        "Stop blinking after this many seconds without input; 0 = never."),
    field!("scrollback"."lines" => scrollback.lines: int(0, 1_000_000), "Lines kept per pane."),
    field!("scroll"."multiplier" => scroll.multiplier: int(1, 100), "Lines per wheel step."),
    field!("scroll"."alt_screen_arrows" => scroll.alt_screen_arrows: Kind::Bool,
        "On the alternate screen without mouse reporting, the wheel sends arrow keys."),
    field!("input"."option_as_meta" => input.option_as_meta: Kind::Enum(OptionAsMeta::NAMES),
        "Option keys that act as Meta (the others compose characters)."),
    field!("selection"."copy_on_select" => selection.copy_on_select: Kind::Bool,
        "Copy a mouse selection to the clipboard."),
    field!("selection"."word_separators" => selection.word_separators: Kind::Str,
        "Characters that end a word for double-click selection."),
    field!("paste"."confirm_multiline" => paste.confirm_multiline: Kind::Bool,
        "Confirm an unbracketed paste with line breaks."),
    field!("paste"."confirm_control_chars" => paste.confirm_control_chars: Kind::Bool,
        "Confirm a paste containing control characters."),
    field!("clipboard"."osc52_write" => clipboard.osc52_write: Kind::Bool,
        "Programs may write the clipboard (OSC 52)."),
    field!("clipboard"."osc52_read" => clipboard.osc52_read: Kind::Bool,
        "Programs may ask to read the clipboard (asks every time)."),
    field!("clipboard"."osc52_max_bytes" => clipboard.osc52_max_bytes: int(0, 786_432),
        "Largest OSC 52 write, decoded bytes (at most what fits in the 1 MiB sequence limit)."),
    field!("links"."schemes" => links.schemes: Kind::StrList, "URL schemes that may be opened."),
    field!("links"."detect_urls" => links.detect_urls: Kind::Bool,
        "Detect URLs in plain text (Cmd+click opens)."),
    field!("bell"."audio" => bell.audio: Kind::Bool, "Audible bell."),
    field!("bell"."visual" => bell.visual: Kind::Bool, "Visual bell."),
    field!("bell"."strength" => bell.strength: Kind::Enum(BellStrength::NAMES), "Bell strength."),
    field!("sound"."enabled" => sound.enabled: Kind::Bool, "Typewriter sounds."),
    field!("sound"."pack" => sound.pack: Kind::Enum(SoundPack::NAMES),
        "Key sound pack."),
    field!("sound"."volume" => sound.volume: num(0.0, 1.0), "Volume."),
    field!("sound"."mute_on_secure_input" => sound.mute_on_secure_input: Kind::Bool,
        "Silent while Secure Keyboard Entry is on."),
    field!("effects"."enabled" => effects.enabled: Kind::Bool,
        "Letters fall when the screen is cleared; off: clears are instant (also off while macOS Reduce Motion is on)."),
    field!("effects"."gravity" => effects.gravity: num(200.0, 10_000.0), "Gravity, pt/s^2."),
    field!("effects"."restitution" => effects.restitution: num(0.0, 0.95),
        "Bounce energy kept on the floor (speed factor)."),
    field!("effects"."jitter" => effects.jitter: num(0.0, 0.5),
        "Plus or minus fraction applied to restitution per bounce."),
    field!("effects"."friction" => effects.friction: num(0.0, 1.0),
        "Horizontal speed kept per 1/60 s while resting on the floor."),
    field!("effects"."stagger" => effects.stagger: num(0.0, 1.0),
        "Spread of start delays, s, bottom rows first (clamped to duration - fade at trigger time)."),
    field!("effects"."duration" => effects.duration: num(0.5, 5.0),
        "Whole effect, s; every glyph is gone at this time."),
    field!("effects"."fade" => effects.fade: num(0.0, 5.0),
        "Linear fade at the end, s; larger than duration is clamped to duration."),
    field!("effects"."max_glyphs" => effects.max_glyphs: int(100, 20_000),
        "Live falling glyphs per window; over the cap whole top rows do not fall."),
    field!("effects"."sound" => effects.sound: Kind::Bool,
        "Landing ticks; only while sound.enabled = true."),
    field!("effects"."result_mark" => effects.result_mark: Kind::Bool,
        "A small mark at the top-right of a pane when a command finishes (OSC 133 shell integration); off in plain mode."),
    field!("effects"."weather" => effects.weather: Kind::Enum(Weather::NAMES),
        "Rain or snow where the lamp does not light the sheet (everywhere in daylight); the round button on the right of the window cycles it; off while macOS Reduce Motion is on."),
    field!("effects"."ai_motion" => effects.ai_motion: Kind::Bool,
        "Animated status of AI tools (OSC 7501) in the pane's corner; off in plain mode."),
    field!("effects"."ai_motion_mood" => effects.ai_motion_mood: Kind::Bool,
        "Night, long-session and welcome animations while an AI tool waits."),
    field!("effects"."ai_motion_working" => effects.ai_motion_working: Kind::Enum(AiWorking::NAMES),
        "Animation when an AI tool works; random picks a new one each time."),
    field!("effects"."ai_motion_blocked" => effects.ai_motion_blocked: Kind::Enum(AiBlocked::NAMES),
        "Animation when an AI tool waits for you; random picks a new one each time."),
    field!("effects"."ai_motion_done" => effects.ai_motion_done: Kind::Enum(AiDone::NAMES),
        "Animation when an AI tool finished; random picks a new one each time."),
    field!("effects"."ai_motion_error" => effects.ai_motion_error: Kind::Enum(AiError::NAMES),
        "Animation when an AI tool failed; random picks a new one each time."),
    field!("visitors"."interval_s" => visitors.interval_s: int(5, 600),
        "Seconds between one visitor and the next."),
    field!("visitors"."father_frost" => visitors.father_frost: Kind::Enum(FatherFrost::NAMES),
        "Father Frost falls in, dusts himself off and walks away; auto: December to February, on: all year, off: never."),
    field!("visitors"."astronaut" => visitors.astronaut: Kind::Bool,
        "An astronaut plants a flag with a prompt on it."),
    field!("visitors"."robot" => visitors.robot: Kind::Bool,
        "A sweeper robot swallows an \"error\" and prints an \"ok\"."),
    field!("visitors"."ninja" => visitors.ninja: Kind::Bool,
        "A ninja hunts a bug and leaves a log."),
    field!("visitors"."duck" => visitors.duck: Kind::Bool,
        "A rubber duck reads your screen and scores you."),
    field!("visitors"."snail" => visitors.snail: Kind::Bool,
        "A snail carries a progress bar to 99%."),
    field!("visitors"."raccoon" => visitors.raccoon: Kind::Bool,
        "A raccoon \"cracks\" the glass; it is a sticker."),
    field!("visitors"."imp" => visitors.imp: Kind::Bool,
        "An imp blows up a crate \"rm -rf\"; it is a joke, nothing is deleted."),
    field!("visitors"."hunter" => visitors.hunter: Kind::Bool,
        "A hunter shoots letters off the page; they fly home, the text itself never changes."),
    field!("shell_integration"."inject" => shell_integration.inject: Kind::Bool,
        "Inject the OSC 133 shell integration into new zsh and bare interactive bash shells, so no rc file needs a line (login bash and fish are not injected); new shells only."),
    field!("shell_integration"."notify_after_s" => shell_integration.notify_after_s:
        int(0, 86_400),
        "Notify when a command in an unfocused pane ran longer than this, s; 0 = never."),
    field!("shell_integration"."prompt_marks" => shell_integration.prompt_marks: Kind::Bool,
        "Record OSC 133 prompt marks (jump to prompt, select output)."),
    field!("shell_integration"."editor_defaults" => shell_integration.editor_defaults: Kind::Bool,
        "Vim colours when you have no vimrc: syntax on and the Inkterm colour scheme, through VIMINIT; your own vimrc always wins; needs inject; new shells only."),
    field!("images"."enabled" => images.enabled: Kind::Bool, "Kitty, iTerm2 and sixel images."),
    field!("images"."kitty_file_transfer" => images.kitty_file_transfer: Kind::Bool,
        "Kitty graphics from files (t=f/t/s)."),
    field!("images"."max_pixels" => images.max_pixels: int(1, 268_435_456),
        "Pixels per image."),
    field!("images"."max_dimension" => images.max_dimension: int(1, 65_535),
        "Width or height per image, px."),
    field!("images"."memory_limit_mb" => images.memory_limit_mb: int(0, 4096),
        "Image memory per pane, MB (least recently used images are evicted)."),
    field!("images"."sixel_color_registers" => images.sixel_color_registers: int(2, 1024),
        "Sixel colour registers."),
    field!("hotkey_window"."enabled" => hotkey_window.enabled: Kind::Bool,
        "Register the global hotkey (off by default: it collides with other apps' shortcuts)."),
    field!("hotkey_window"."key" => hotkey_window.key: Kind::Chord, "The global chord."),
    field!("hotkey_window"."height" => hotkey_window.height: num(0.1, 1.0),
        "Height as a fraction of the screen."),
    field!("hotkey_window"."hide_on_blur" => hotkey_window.hide_on_blur: Kind::Bool,
        "Hide when it loses focus."),
    field!("hotkey_window"."profile" => hotkey_window.profile: Kind::Str,
        "Profile of its panes."),
    field!("session"."persistent" => session.persistent: Kind::Bool,
        "Keep shells running in the session server after Inkterm quits."),
    field!("session"."resume_agents" => session.resume_agents: Kind::Enum(ResumeAgents::NAMES),
        "Start coding agents again in their panes after a reboot."),
];

/// The field `section.key`.
#[must_use]
pub fn field(section: &str, key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.section == section && f.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_unique_and_sections_known() {
        let mut seen = std::collections::BTreeSet::new();
        for f in FIELDS {
            assert!(seen.insert(f.path()), "duplicate {}", f.path());
            assert!(
                SECTIONS.iter().any(|(s, _)| *s == f.section),
                "{}",
                f.path()
            );
        }
    }

    #[test]
    fn every_field_round_trips_its_default() {
        let d = Config::default();
        for f in FIELDS {
            let mut c = Config::default();
            (f.set)(&mut c, (f.get)(&d));
            assert_eq!(c, d, "{}", f.path());
            // Optional keys without a default carry an example; others do not need one.
            assert_eq!(
                (f.get)(&d) == Val::None,
                f.example.is_some(),
                "{}",
                f.path()
            );
        }
    }

    #[test]
    fn defaults_lie_in_their_ranges() {
        let d = Config::default();
        for f in FIELDS {
            match ((f.get)(&d), f.kind) {
                (Val::Int(v), Kind::Int { min, max }) => {
                    assert!((min..=max).contains(&v), "{}", f.path());
                }
                (Val::Float(v), Kind::Float { min, max }) => {
                    assert!((min..=max).contains(&v), "{}", f.path());
                }
                (Val::Str(s), Kind::Enum(names)) => assert!(names.contains(&s.as_str())),
                _ => {}
            }
        }
    }

    #[test]
    fn sidebar_defaults_are_the_spec_defaults() {
        let s = Config::default().sidebar;
        assert_eq!(s.mode, SidebarMode::Auto);
        assert_eq!(s.side, SidebarSide::Left);
        assert_eq!(s.collapsed, SidebarCollapsed::Strip);
        assert_eq!(s.width, 220);
        assert_eq!(s.detail, SidebarDetail::Standard);
        assert!(!s.elapsed);
    }

    #[test]
    fn sidebar_values_parse_clamp_and_reject_unknown_names() {
        let l = crate::parse::parse(
            "[sidebar]\nmode = \"always\"\nside = \"right\"\ncollapsed = \"hidden\"\nwidth = 900\n\
             detail = \"minimal\"\nelapsed = true\n",
            None,
        )
        .expect("accepted");
        let s = &l.config.sidebar;
        assert_eq!(s.mode, SidebarMode::Always);
        assert_eq!(s.side, SidebarSide::Right);
        assert_eq!(s.collapsed, SidebarCollapsed::Hidden);
        assert_eq!(s.width, 400);
        assert_eq!(s.detail, SidebarDetail::Minimal);
        assert!(s.elapsed);
        assert_eq!(l.warnings.len(), 1, "the clamped width is located");
        assert!(l.warnings[0].message.contains("sidebar.width"));

        let narrow = crate::parse::parse("[sidebar]\nwidth = 100\n", None).expect("accepted");
        assert_eq!(narrow.config.sidebar.width, 160);
        assert!(crate::parse::parse("[sidebar]\nmode = \"sometimes\"\n", None).is_err());
        assert!(crate::parse::parse("[sidebar]\nside = \"top\"\n", None).is_err());
        assert!(crate::parse::parse("[sidebar]\ncollapsed = \"strip \"\n", None).is_err());
        assert!(crate::parse::parse("[sidebar]\nelapsed = 1\n", None).is_err());
    }

    #[test]
    fn colour_parse() {
        assert_eq!(Color::parse("#eadbd0"), Some(Color(0xEA_DB_D0)));
        assert_eq!(Color(0xEA_DB_D0).to_string(), "#EADBD0");
        for bad in ["EADBD0", "#EADBD", "#EADBD0F", "#GGGGGG", "#+ADBD0"] {
            assert_eq!(Color::parse(bad), None, "{bad}");
        }
    }
}
