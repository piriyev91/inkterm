//! The row table of the Settings window (FR-SET-2, D155): every key of the schema either has a
//! row here or is listed as file only. The window builds its controls from [`ROWS`], and the
//! test `set_every_key_is_placed` reads the same table, so a new config key cannot be forgotten.
//!
//! Pure data, no AppKit. Slider ranges lie inside the schema range of their key (checked by the
//! test); a segment's written value is the schema's enum name, which may differ from its label
//! ("Current folder" writes `"inherit"`).

use crate::schema::{self, Config, Field, Kind, Scheme, Theme};

/// A section of the window, in sidebar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    /// Windows, tabs and the clipboard.
    General,
    /// The sheet, the ink and the room light.
    Appearance,
    /// The light at the bottom edge.
    Lamp,
    /// Typeface, size and the cursor.
    Text,
    /// Key sounds and the bell.
    Sound,
    /// The drop-down hotkey window.
    Hotkey,
    /// Paste safety, clipboard access and memory.
    Advanced,
}

impl Section {
    /// Every section, in sidebar order.
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Lamp,
        Self::Text,
        Self::Sound,
        Self::Hotkey,
        Self::Advanced,
    ];

    /// Sidebar label and title of the content column.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Lamp => "Lamp",
            Self::Text => "Text",
            Self::Sound => "Sound",
            Self::Hotkey => "Hotkey window",
            Self::Advanced => "Advanced",
        }
    }

    /// The one-line lede under the title.
    #[must_use]
    pub const fn lede(self) -> &'static str {
        match self {
            Self::General => "Windows, tabs and the clipboard.",
            Self::Appearance => "The sheet, the ink and the room light.",
            Self::Lamp => "The light at the bottom edge that follows your cursor.",
            Self::Text => "Typeface, size and the cursor.",
            // D170: the artboard text named the typewriter as the only pack.
            Self::Sound => "Key sounds while you type, and the bell.",
            Self::Hotkey => "A sheet that slides down over any app.",
            Self::Advanced => "Paste safety, clipboard access and memory.",
        }
    }
}

/// How a slider's number is shown next to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// A bare number.
    Plain,
    /// The value times 100, with `%`.
    Percent,
    /// Points.
    Points,
    /// Degrees.
    Degrees,
    /// Milliseconds.
    Millis,
    /// Seconds.
    Seconds,
}

impl Unit {
    /// Factor from the stored value to the shown one.
    #[must_use]
    pub const fn scale(self) -> f64 {
        match self {
            Self::Percent => 100.0,
            _ => 1.0,
        }
    }

    /// The text after the number.
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Percent => "%",
            Self::Points => " pt",
            Self::Degrees => "\u{b0}",
            Self::Millis => " ms",
            Self::Seconds => " s",
        }
    }
}

/// A slider: the range may be narrower than the schema's, never wider.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slider {
    /// Lowest knob position.
    pub min: f32,
    /// Highest knob position.
    pub max: f32,
    /// Step of the knob and of a typed value.
    pub step: f32,
    /// How the value is shown.
    pub unit: Unit,
}

/// Where a pop-up gets its entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Options {
    /// Fixed entries: (label, written value).
    Fixed(&'static [(&'static str, &'static str)]),
    /// `default`, then the names of `[profiles.*]`.
    Profiles,
    /// Installed fixed-pitch families plus the bundled one.
    Fonts,
}

/// What a text row accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    /// Comma-separated URI schemes (`links.schemes`).
    Schemes,
    /// Any printable string without control characters (`selection.word_separators`).
    Separators,
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonAction {
    /// Plays the sound sample (D163, D170).
    PlaySample,
    /// Opens the file in the default editor (`open_config_file`).
    OpenConfig,
    /// Enables or removes Claude resume: Inkterm's hooks in `~/.claude/settings.json` (D-SS-63).
    ClaudeResume,
}

/// The control of a row (FR-SET-2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    /// A switch.
    Toggle,
    /// One segment per entry: (label, written value).
    Segmented(&'static [(&'static str, &'static str)]),
    /// A slider with an editable value field.
    Slider(Slider),
    /// An integer field with a stepper; the range is the schema's.
    Number,
    /// A pop-up button.
    Select(Options),
    /// Colour chips (name, `#RRGGBB`) and a Custom chip.
    Swatches(&'static [(&'static str, &'static str)]),
    /// A colour well.
    Colour,
    /// A text field.
    Text(TextKind),
    /// The key recorder.
    Shortcut,
    /// A button; writes no key.
    Button(ButtonAction),
}

/// What a row edits and shows while another key of the schema is active (D303).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alt {
    /// `section.key` edited while this alternative is active.
    pub key: &'static str,
    /// Label shown while this alternative is active.
    pub label: &'static str,
    /// Hint shown while this alternative is active.
    pub hint: &'static str,
}

/// The key, label and hint a row uses for the scheme in force ([`Row::active`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Active {
    /// `section.key` the row reads and writes.
    pub key: &'static str,
    /// Label of the row.
    pub label: &'static str,
    /// Hint line under the label.
    pub hint: &'static str,
}

/// Hint of `paper.night_color` (D303).
pub const NIGHT_HINT: &str = "Grey where the lamp is brightest; it falls off toward black.";

/// Hint of `paper.night_color` while the colour is light (D305).
pub const NIGHT_LIGHT_HINT: &str = concat!(
    "Grey where the lamp is brightest; it falls off toward black. ",
    "Light colours are accepted, but text contrast is then not guaranteed."
);

/// Relative luminance above which a night grey counts as light (D305): `#595959`, where the
/// default text stops reaching its contrast in the lit area. A judgement, not a WCAG limit.
const NIGHT_LIGHT_LUMA: f64 = 0.10;

/// What dims a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dep {
    /// The lamp theme is selected (`appearance.theme`).
    LampTheme,
    /// The lamp is on (`lamp.enabled`, else the theme's default).
    Lamp,
    /// The lamp model is the fan.
    Fan,
    /// The lamp model is the one at the bottom edge.
    Bottom,
    /// Plain mode is off (`appearance.plain`); plain mode draws no lamp.
    NotPlain,
    /// The scheme is not the night scheme (`appearance.scheme`).
    NotNight,
    /// The theme drawn has a background picture.
    Picture,
    /// The scheme is not a ready-made theme, which brings its own paper and light.
    OwnColours,
    /// `appearance.follow_system` is off: the file's theme is the one drawn.
    ManualTheme,
    /// The sidebar can show: `sidebar.mode` is not `never` (FR-SB-13).
    SidebarShown,
    /// The sidebar rows carry text: `sidebar.detail` is not `minimal` (FR-SB-13).
    SidebarStandard,
    /// This boolean key is on.
    Key(&'static str),
}

impl Dep {
    /// Whether a change of `key` (`section.key`) can change this dependency, so the row that
    /// carries it must be redrawn (P-1: only the written row and its dependants are redrawn).
    #[must_use]
    pub fn watches(&self, key: &str) -> bool {
        match self {
            Self::LampTheme => key == "appearance.theme",
            Self::Lamp => matches!(key, "lamp.enabled" | "appearance.theme"),
            Self::Fan | Self::Bottom => key == "lamp.model",
            Self::NotPlain => key == "appearance.plain",
            Self::NotNight => key == "appearance.scheme",
            Self::OwnColours => matches!(key, "appearance.scheme" | "appearance.theme"),
            Self::Picture => matches!(
                key,
                "appearance.scheme" | "appearance.theme" | "appearance.plain"
            ),
            Self::ManualTheme => key == "appearance.follow_system",
            Self::SidebarShown => key == "sidebar.mode",
            Self::SidebarStandard => key == "sidebar.detail",
            Self::Key(k) => *k == key,
        }
    }
}

/// One row of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Section the row is in.
    pub section: Section,
    /// Sub-heading above the row ("" = the section's top).
    pub group: &'static str,
    /// Label.
    pub label: &'static str,
    /// Hint line under the label ("" = none).
    pub hint: &'static str,
    /// `section.key` it edits ("" for a button).
    pub key: &'static str,
    /// The control.
    pub control: Control,
    /// Shows a Default button that removes the key (optional keys whose absence means the
    /// theme default).
    pub default_button: bool,
    /// The key this row edits instead while another scheme is active (D303); `None` = none.
    pub alt: Option<Alt>,
    /// Switches that must all be on for the row to be enabled.
    pub deps: &'static [Dep],
}

impl Row {
    /// The schema field of the row's key.
    #[must_use]
    pub fn field(&self) -> Option<&'static Field> {
        field_at(self.key)
    }

    /// The key, label and hint the row uses for `config`: the alternative when the scheme in
    /// force selects it (D303), else the row's own. The colour row of the lamp theme is
    /// `paper.night_color` under the night scheme and `paper.color` otherwise.
    #[must_use]
    pub fn active(&self, config: &Config) -> Active {
        let own = Active {
            key: self.key,
            label: self.label,
            hint: self.hint,
        };
        let Some(alt) = self.alt else {
            return own;
        };
        if config.appearance.theme != Theme::Lamp || config.appearance.scheme != Scheme::Night {
            return own;
        }
        let light = matches!(
            config.paper.night_color,
            Some(c) if c.relative_luminance() > NIGHT_LIGHT_LUMA
        );
        let hint = if light { NIGHT_LIGHT_HINT } else { alt.hint };
        Active {
            key: alt.key,
            label: alt.label,
            hint,
        }
    }

    /// Whether the row exists in this build: its key must be in `schema::FIELDS` (the
    /// `effects` rows exist only once the clear-fall keys are).
    #[must_use]
    pub fn present(&self) -> bool {
        self.key.is_empty() || self.field().is_some()
    }

    const fn new(
        section: Section,
        group: &'static str,
        label: &'static str,
        key: &'static str,
        control: Control,
    ) -> Self {
        Self {
            section,
            group,
            label,
            hint: "",
            key,
            control,
            default_button: false,
            alt: None,
            deps: &[],
        }
    }

    const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    const fn default(mut self) -> Self {
        self.default_button = true;
        self
    }

    const fn dep(mut self, deps: &'static [Dep]) -> Self {
        self.deps = deps;
        self
    }

    const fn alt(mut self, alt: Alt) -> Self {
        self.alt = Some(alt);
        self
    }
}

/// The schema field at `section.key`.
#[must_use]
pub fn field_at(path: &str) -> Option<&'static Field> {
    let (section, key) = path.rsplit_once('.')?;
    schema::field(section, key)
}

const fn slider(min: f32, max: f32, step: f32, unit: Unit) -> Control {
    Control::Slider(Slider {
        min,
        max,
        step,
        unit,
    })
}

use Control::{Button, Colour, Number, Segmented, Select, Shortcut, Swatches, Text, Toggle};
use Section::{
    Advanced, Appearance, General, Hotkey, Lamp as LampSection, Sound, Text as TextSection,
};
use Unit::{Degrees, Millis, Percent, Plain, Points, Seconds};

const LAMP: &[Dep] = &[Dep::Lamp];
const LAMP_THEME: &[Dep] = &[Dep::LampTheme];
const FAN: &[Dep] = &[Dep::Lamp, Dep::Fan];
/// Brightness and ambient: the render ignores them in Daylight (forced values) and in plain mode.
const LAMP_LIT: &[Dep] = &[Dep::Lamp, Dep::LampTheme, Dep::NotPlain];
/// The shadow around the light: drawn by the bottom model only.
const SHADOW: &[Dep] = &[Dep::Lamp, Dep::Bottom, Dep::LampTheme, Dep::NotPlain];
/// Glow in shadow: fan model only, and not under the night scheme.
const GLOW: &[Dep] = &[Dep::Lamp, Dep::Fan, Dep::NotNight];
/// Paper colour: a ready-made theme brings its own.
const OWN_COLOURS: &[Dep] = &[Dep::OwnColours];
/// Light colour: the same, and the lamp is on.
const LAMP_COLOUR: &[Dep] = &[Dep::Lamp, Dep::OwnColours];
/// The picture settings: a theme without a picture has nothing to adjust.
const PICTURE: &[Dep] = &[Dep::Picture];
const MANUAL_THEME: &[Dep] = &[Dep::ManualTheme];
/// Hint of a row that is dimmed because `appearance.follow_system` picks the theme (D-FIX-10).
pub const FOLLOW_SYSTEM_HINT: &str = "Follows the system appearance";
/// The sidebar rows other than the mode: nothing to set while the sidebar never shows.
const SIDEBAR_SHOWN: &[Dep] = &[Dep::SidebarShown];
/// Running time is a standard-detail row part; minimal shows marks only.
const SIDEBAR_STANDARD: &[Dep] = &[Dep::SidebarShown, Dep::SidebarStandard];
/// Hint of `window.tab_bar` (FR-SB-5, D297).
pub const TAB_BAR_HINT: &str = "Hidden while the sidebar is open";
const AI_MOTION: &[Dep] = &[Dep::Key("effects.ai_motion")];
const SOUND: &[Dep] = &[Dep::Key("sound.enabled")];
const HOTKEY: &[Dep] = &[Dep::Key("hotkey_window.enabled")];
const BLINK: &[Dep] = &[Dep::Key("cursor.blink")];
const SHELL_INJECT: &[Dep] = &[Dep::Key("shell_integration.inject")];
const CLIP_WRITE: &[Dep] = &[Dep::Key("clipboard.osc52_write")];
const IMAGES: &[Dep] = &[Dep::Key("images.enabled")];

/// Swatches of `lamp.bottom.colour` (artboard).
pub const LAMP_SWATCHES: &[(&str, &str)] = &[
    ("Rose", "#F9E3DD"),
    ("Amber", "#F7D6AE"),
    ("Candle", "#FBF0DA"),
    ("Moon", "#E9E6EF"),
];

/// Keys that have no row: the file is the editor. The window shows one "Open config file" row
/// for them (the `[keybindings]` and `[profiles.*]` tables are not schema fields at all).
pub const FILE_ONLY: &[&str] = &[
    "colors.palette",
    "effects.gravity",
    "effects.restitution",
    "effects.jitter",
    "effects.friction",
    "effects.stagger",
    "effects.duration",
    "effects.fade",
    "effects.max_glyphs",
];

/// The label of the file-only row.
pub const FILE_ONLY_LABEL: &str = "Keybindings, profiles, palette, clear-fall physics";

/// Every row, in window order. Rows whose key is not in `schema::FIELDS` are skipped
/// ([`Row::present`]).
pub static ROWS: &[Row] = &[
    // ---- General ----
    Row::new(
        General,
        "",
        "Tab bar",
        "window.tab_bar",
        Segmented(&[("Auto", "auto"), ("Always", "always"), ("Never", "never")]),
    )
    .hint(TAB_BAR_HINT),
    Row::new(
        General,
        "",
        "New tab opens in",
        "window.new_tab_cwd",
        Segmented(&[("Current folder", "inherit"), ("Home", "home")]),
    ),
    Row::new(
        General,
        "",
        "Restore windows on launch",
        "window.restore",
        Toggle,
    ),
    Row::new(
        General,
        "",
        "Keep sessions after quit",
        "session.persistent",
        Toggle,
    )
    .hint("Shells keep running in the session server. Applies at the next launch."),
    Row::new(
        General,
        "",
        "Resume agents after a reboot",
        "session.resume_agents",
        Segmented(&[("Auto", "auto"), ("Off", "off")]),
    )
    .hint("Coding agents start again in their panes, with Claude resume enabled."),
    Row::new(
        General,
        "",
        "Claude resume",
        "",
        Button(ButtonAction::ClaudeResume),
    )
    .hint("Adds Inkterm's hooks to ~/.claude/settings.json; a backup is kept."),
    Row::new(General, "", "Quick bar", "window.quick_bar", Toggle),
    Row::new(
        General,
        "",
        "Copy on select",
        "selection.copy_on_select",
        Toggle,
    ),
    // ---- General > Sidebar (FR-SB-13) ----
    Row::new(
        General,
        "Sidebar",
        "Show sidebar",
        "sidebar.mode",
        Select(Options::Fixed(&[
            ("Auto", "auto"),
            ("Always", "always"),
            ("Never", "never"),
        ])),
    )
    .hint("Auto shows it with two or more workspaces"),
    Row::new(
        General,
        "Sidebar",
        "Side",
        "sidebar.side",
        Segmented(&[("Left", "left"), ("Right", "right")]),
    )
    .hint("The edge of the window it sits at")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Sidebar",
        "Collapse to",
        "sidebar.collapsed",
        Segmented(&[("Strip", "strip"), ("Hidden", "hidden")]),
    )
    .hint("What Cmd+B leaves of the sidebar")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Sidebar",
        "Width",
        "sidebar.width",
        slider(160.0, 400.0, 10.0, Points),
    )
    .hint("Dragging the edge resizes one window only")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Sidebar",
        "Detail",
        "sidebar.detail",
        Segmented(&[("Standard", "standard"), ("Minimal", "minimal")]),
    )
    .hint("Minimal shows status marks only")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Sidebar",
        "Show running time",
        "sidebar.elapsed",
        Toggle,
    )
    .dep(SIDEBAR_STANDARD),
    Row::new(
        General,
        "Sidebar",
        "Animate session status",
        "sidebar.status_motion",
        Toggle,
    )
    .hint("The marks of working and waiting sessions move")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Sidebar",
        "Show waiting reason and time",
        "sidebar.status_detail",
        Toggle,
    )
    .dep(SIDEBAR_STANDARD),
    Row::new(
        General,
        "Sidebar",
        "Lamp points to waiting session",
        "sidebar.lamp_points",
        Toggle,
    )
    .hint("After 30 seconds, once a minute, not while you type")
    .dep(SIDEBAR_SHOWN),
    Row::new(
        General,
        "Windows",
        "Columns of a new window",
        "window.columns",
        Number,
    ),
    Row::new(
        General,
        "Windows",
        "Rows of a new window",
        "window.rows",
        Number,
    ),
    Row::new(
        General,
        "Windows",
        "Confirm closing running programs",
        "general.confirm_close_running",
        Toggle,
    ),
    Row::new(
        General,
        "Windows",
        "When the shell exits",
        "general.on_exit",
        Segmented(&[("Close", "close"), ("Hold", "hold"), ("Auto", "auto")]),
    ),
    Row::new(
        General,
        "Windows",
        "Default profile",
        "general.default_profile",
        Select(Options::Profiles),
    ),
    Row::new(
        General,
        "Scrolling",
        "Wheel lines per step",
        "scroll.multiplier",
        slider(1.0, 100.0, 1.0, Plain),
    ),
    Row::new(
        General,
        "Scrolling",
        "Arrow keys for the wheel in full-screen apps",
        "scroll.alt_screen_arrows",
        Toggle,
    ),
    // ---- General > Visitors (FR-VIS-2) ----
    Row::new(
        General,
        "Visitors",
        "Time between visitors",
        "visitors.interval_s",
        slider(5.0, 600.0, 1.0, Seconds),
    )
    .hint("Seconds between one visitor and the next"),
    Row::new(
        General,
        "Visitors",
        "Father Frost",
        "visitors.father_frost",
        Segmented(&[("Auto", "auto"), ("On", "on"), ("Off", "off")]),
    )
    .hint("Auto: December to February; visitors come to the dark corner while you rest"),
    Row::new(
        General,
        "Visitors",
        "Astronaut",
        "visitors.astronaut",
        Toggle,
    ),
    Row::new(
        General,
        "Visitors",
        "Sweeper robot",
        "visitors.robot",
        Toggle,
    ),
    Row::new(
        General,
        "Visitors",
        "Bug hunter ninja",
        "visitors.ninja",
        Toggle,
    ),
    Row::new(General, "Visitors", "Rubber duck", "visitors.duck", Toggle),
    Row::new(General, "Visitors", "99% snail", "visitors.snail", Toggle),
    Row::new(
        General,
        "Visitors",
        "Prankster raccoon",
        "visitors.raccoon",
        Toggle,
    ),
    Row::new(General, "Visitors", "Prankster imp", "visitors.imp", Toggle),
    Row::new(
        General,
        "Visitors",
        "Letter hunter",
        "visitors.hunter",
        Toggle,
    ),
    // ---- Appearance ----
    Row::new(
        Appearance,
        "",
        "Theme",
        "appearance.theme",
        Segmented(&[("Lamp", "lamp"), ("Daylight", "daylight")]),
    )
    .dep(MANUAL_THEME),
    Row::new(
        Appearance,
        "",
        "Scheme",
        "appearance.scheme",
        Select(Options::Fixed(&[
            ("Paper", "paper"),
            ("Night", "night"),
            ("Dusk", "dusk"),
            ("Blueprint", "blueprint"),
            ("Emerald", "emerald"),
            ("Darkroom", "darkroom"),
            ("Phosphor", "phosphor"),
            ("Aurora", "aurora"),
            ("Cosmos", "cosmos"),
            ("Parchment", "parchment"),
            ("Sakura", "sakura"),
            ("Firefly", "firefly"),
            ("Onyx", "onyx"),
            ("Baku", "baku"),
            ("Nebula", "nebula"),
            ("Highlands", "highlands"),
            ("Rain", "rain"),
            ("Dawn", "dawn"),
            ("Caspian", "caspian"),
            ("Abyss", "abyss"),
            ("Magma", "magma"),
            ("Shebeke", "shebeke"),
            ("Chalkboard", "chalkboard"),
            ("Circuit", "circuit"),
            ("Sahara", "sahara"),
            ("Newsprint", "newsprint"),
            ("Lanterns", "lanterns"),
            ("Mushroom", "mushroom"),
            ("Crystal", "crystal"),
            ("Lagoon", "lagoon"),
            ("Polar", "polar"),
            ("Bamboo", "bamboo"),
            ("Hanami", "hanami"),
            ("Maple", "maple"),
            ("Meteor", "meteor"),
            ("Yanardag", "yanardag"),
            ("Malachite", "malachite"),
            ("Lapis", "lapis"),
            ("Geode", "geode"),
            ("Kintsugi", "kintsugi"),
            ("Garnet", "garnet"),
        ])),
    )
    .hint("Paper and Night take the colours below; the others bring their own")
    .dep(LAMP_THEME),
    Row::new(
        Appearance,
        "",
        "Follow system appearance",
        "appearance.follow_system",
        Toggle,
    ),
    Row::new(Appearance, "", "Plain mode", "appearance.plain", Toggle),
    Row::new(
        Appearance,
        "Background",
        "Picture blur",
        "background.blur",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .hint("For the themes with a picture, Firefly to Garnet")
    .dep(PICTURE),
    Row::new(
        Appearance,
        "Background",
        "Picture strength",
        "background.strength",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .dep(PICTURE),
    Row::new(
        Appearance,
        "Background",
        "Calm behind text",
        "background.calm_text",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .hint("The picture is soft and dim where there is text")
    .dep(PICTURE),
    Row::new(
        Appearance,
        "Background",
        "Darkness outside the light",
        "background.shadow",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .hint("50% is the scheme's own; 100% is black, or on light paper as dark as text allows")
    .dep(SHADOW),
    Row::new(
        Appearance,
        "Paper and ink",
        "Paper texture",
        "paper.texture",
        slider(0.0, 2.0, 0.1, Plain),
    ),
    Row::new(
        Appearance,
        "Paper and ink",
        "Ink",
        "ink.style",
        Segmented(&[
            ("Fresh", "fresh"),
            ("Seasoned", "seasoned"),
            ("Worn", "worn"),
            ("Clean", "clean"),
        ]),
    ),
    Row::new(
        Appearance,
        "Paper and ink",
        "Ink darkness",
        "ink.darkness",
        slider(0.6, 1.2, 0.05, Plain),
    ),
    Row::new(
        Appearance,
        "Paper and ink",
        "Paper colour",
        "paper.color",
        Colour,
    )
    .hint("Sheet colour of this theme.")
    .alt(Alt {
        key: "paper.night_color",
        label: "Night paper",
        hint: NIGHT_HINT,
    })
    .dep(OWN_COLOURS)
    .default(),
    Row::new(
        Appearance,
        "Paper and ink",
        "Vignette",
        "appearance.vignette",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .default(),
    Row::new(
        Appearance,
        "Paper and ink",
        "Strike animation",
        "ink.strike_animation",
        Toggle,
    ),
    Row::new(
        Appearance,
        "Paper and ink",
        "Clean ink in the lamp light",
        "ink.lit_clean",
        Toggle,
    ),
    Row::new(
        Appearance,
        "Colours",
        "Colour mode",
        "colors.mode",
        Segmented(&[("Ink", "ink"), ("Exact", "exact")]),
    ),
    Row::new(
        Appearance,
        "Colours",
        "Foreground",
        "colors.foreground",
        Colour,
    )
    .default(),
    Row::new(
        Appearance,
        "Colours",
        "Background",
        "colors.background",
        Colour,
    )
    .default(),
    Row::new(Appearance, "Colours", "Cursor", "colors.cursor", Colour).default(),
    Row::new(
        Appearance,
        "Colours",
        "Selection",
        "colors.selection",
        Colour,
    )
    .default(),
    Row::new(
        Appearance,
        "Window",
        "Sheet padding",
        "window.padding",
        slider(0.0, 100.0, 1.0, Points),
    ),
    Row::new(
        Appearance,
        "Window",
        "Desk margin",
        "window.desk_margin",
        slider(0.0, 40.0, 1.0, Points),
    ),
    Row::new(
        Appearance,
        "Motion",
        "Letters fall when the screen clears",
        "effects.enabled",
        Toggle,
    )
    .hint("Off while Reduce Motion is on"),
    Row::new(
        Appearance,
        "Motion",
        "Weather",
        "effects.weather",
        Segmented(&[("Clear", "clear"), ("Rain", "rain"), ("Snow", "snow")]),
    )
    .hint("Off while Reduce Motion is on"),
    Row::new(
        Appearance,
        "Motion",
        "AI status animations",
        "effects.ai_motion",
        Toggle,
    )
    .hint("Shows what Claude and other AI tools are doing (OSC 7501)"),
    Row::new(
        Appearance,
        "Motion",
        "Mood animations",
        "effects.ai_motion_mood",
        Toggle,
    )
    .hint("Night owl, coffee after two hours, welcome")
    .dep(AI_MOTION),
    Row::new(
        Appearance,
        "Motion",
        "While working",
        "effects.ai_motion_working",
        Select(Options::Fixed(&[
            ("Random", "random"),
            ("Thinking face", "thinking-face"),
            ("Brain", "brain"),
            ("Robot", "robot"),
            ("Monocle", "monocle"),
            ("Nerd face", "nerd-face"),
            ("Writing hand", "writing-hand"),
            ("Laptop", "laptop"),
            ("Gear", "gear"),
            ("Hourglass", "hourglass"),
            ("Light bulb", "light-bulb"),
            ("Crystal ball", "crystal-ball"),
            ("Magic wand", "magic-wand"),
            ("Sparkles", "sparkles"),
            ("Magnifying glass", "magnifying-glass"),
            ("Eyes", "eyes"),
            ("Speech bubble", "speech-bubble"),
            ("Books", "books"),
            ("Cooking", "cooking"),
            ("Snail", "snail"),
        ])),
    )
    .dep(AI_MOTION),
    Row::new(
        Appearance,
        "Motion",
        "Waiting for you",
        "effects.ai_motion_blocked",
        Select(Options::Fixed(&[
            ("Random", "random"),
            ("Bellhop bell", "bellhop-bell"),
            ("Bell", "bell"),
            ("Wave", "wave"),
            ("Raised eyebrow", "raised-eyebrow"),
            ("Locked", "locked"),
            ("Warning", "warning"),
            ("Folded hands", "folded-hands"),
        ])),
    )
    .dep(AI_MOTION),
    Row::new(
        Appearance,
        "Motion",
        "Done",
        "effects.ai_motion_done",
        Select(Options::Fixed(&[
            ("Random", "random"),
            ("Check mark", "check-mark"),
            ("Party popper", "party-popper"),
            ("Confetti ball", "confetti-ball"),
            ("Partying face", "partying-face"),
            ("Rocket", "rocket"),
            ("Trophy", "trophy"),
            ("100", "100"),
            ("Clap", "clap"),
            ("Thumbs up", "thumbs-up"),
            ("Salute", "salute"),
            ("Direct hit", "direct-hit"),
            ("Fireworks", "fireworks"),
            ("Star struck", "star-struck"),
            ("Sunglasses", "sunglasses"),
            ("Heart eyes cat", "heart-eyes-cat"),
        ])),
    )
    .dep(AI_MOTION),
    Row::new(
        Appearance,
        "Motion",
        "Failed",
        "effects.ai_motion_error",
        Select(Options::Fixed(&[
            ("Random", "random"),
            ("Cross mark", "cross-mark"),
            ("Skull", "skull"),
            ("X eyes", "x-eyes"),
            ("Melting", "melting"),
            ("Mind blown", "mind-blown"),
            ("Collision", "collision"),
            ("Bomb", "bomb"),
            ("Bug", "bug"),
            ("Fire", "fire"),
            ("Broken chain", "broken-chain"),
            ("Sweat", "sweat"),
            ("Rolling eyes", "rolling-eyes"),
            ("Scream cat", "scream-cat"),
        ])),
    )
    .dep(AI_MOTION),
    // ---- Lamp ----
    Row::new(LampSection, "", "Lamp", "lamp.enabled", Toggle).default(),
    Row::new(
        LampSection,
        "",
        "Cone width",
        "lamp.bottom.half_angle",
        slider(20.0, 90.0, 1.0, Degrees),
    )
    .hint("Cmd+Option+[ and ]")
    .dep(LAMP),
    Row::new(
        LampSection,
        "",
        "Tilt",
        "lamp.bottom.tilt",
        slider(-30.0, 30.0, 1.0, Degrees),
    )
    .hint("Cmd+Option+, and .")
    .dep(LAMP),
    Row::new(
        LampSection,
        "",
        "Brightness",
        "lamp.brightness",
        slider(0.3, 1.6, 0.05, Percent),
    )
    .dep(LAMP_LIT),
    Row::new(
        LampSection,
        "",
        "Light colour",
        "lamp.bottom.colour",
        Swatches(LAMP_SWATCHES),
    )
    .dep(LAMP_COLOUR),
    Row::new(
        LampSection,
        "",
        "Light on unfocused panes",
        "lamp.unfocused_dim",
        slider(0.5, 1.0, 0.05, Percent),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "",
        "Carry the lamp with Option+click",
        "lamp.carry",
        Toggle,
    )
    .hint("Use Shift+Option+click in apps that use the mouse")
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Lamp model",
        "lamp.model",
        Segmented(&[("Bottom", "bottom"), ("Fan", "fan")]),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Carry modifier",
        "lamp.carry_modifier",
        Segmented(&[("Option", "option"), ("None", "none")]),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Reading light when scrolled back",
        "lamp.reading_mode",
        Toggle,
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Corner legibility",
        "lamp.bottom.gates",
        Segmented(&[("Mock", "mock"), ("Midway", "midway"), ("Strict", "strict")]),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Light floor",
        "lamp.bottom.floor",
        slider(0.0, 1.0, 0.05, Plain),
    )
    .default()
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Cone edge softness",
        "lamp.bottom.edge",
        slider(2.0, 30.0, 1.0, Degrees),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Coverage",
        "lamp.coverage",
        slider(0.0, 1.0, 0.01, Plain),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Ambient",
        "lamp.ambient",
        slider(0.05, 0.6, 0.01, Plain),
    )
    .dep(LAMP_LIT),
    Row::new(
        LampSection,
        "Fine tuning",
        "Core radius",
        "lamp.core_radius",
        slider(0.0, 8.0, 0.1, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fine tuning",
        "Spill",
        "lamp.spill",
        slider(0.0, 0.3, 0.01, Plain),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Below ratio",
        "lamp.below_ratio",
        slider(0.05, 0.15, 0.01, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fine tuning",
        "Tail",
        "lamp.tail",
        slider(0.0, 1.0, 0.01, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fine tuning",
        "Flicker",
        "lamp.flicker",
        slider(0.0, 0.05, 0.005, Plain),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fine tuning",
        "Follow time",
        "lamp.follow_ms",
        slider(0.0, 400.0, 10.0, Millis),
    )
    .dep(LAMP),
    Row::new(
        LampSection,
        "Fan model",
        "Warmth",
        "lamp.warmth",
        slider(0.0, 1.0, 0.01, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fan model",
        "Drop",
        "lamp.drop",
        slider(0.0, 6.0, 0.1, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fan model",
        "Fan half angle",
        "lamp.half_angle",
        slider(40.0, 90.0, 1.0, Degrees),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fan model",
        "Fan edge",
        "lamp.edge",
        slider(2.0, 30.0, 1.0, Degrees),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fan model",
        "Band height",
        "lamp.band_height",
        slider(0.0, 3.0, 0.1, Plain),
    )
    .dep(FAN),
    Row::new(
        LampSection,
        "Fan model",
        "Glowing ink in shadow",
        "ink.glow_in_shadow",
        Toggle,
    )
    .dep(GLOW),
    Row::new(
        LampSection,
        "Fan model",
        "Glow hysteresis",
        "ink.glow_hysteresis",
        slider(1.0, 1.25, 0.01, Plain),
    )
    .dep(GLOW),
    // ---- Text ----
    Row::new(
        TextSection,
        "",
        "Font",
        "font.family",
        Select(Options::Fonts),
    )
    .hint("Applies to new windows"),
    Row::new(
        TextSection,
        "",
        "Size",
        "font.size",
        slider(8.0, 32.0, 0.5, Points),
    ),
    Row::new(
        TextSection,
        "",
        "Line height",
        "font.line_height",
        slider(0.8, 2.0, 0.05, Plain),
    ),
    Row::new(
        TextSection,
        "",
        "Weight",
        "font.weight",
        Segmented(&[
            ("Regular", "regular"),
            ("Medium", "medium"),
            ("Semibold", "semibold"),
            ("Bold", "bold"),
        ]),
    ),
    Row::new(TextSection, "", "Blinking cursor", "cursor.blink", Toggle),
    Row::new(
        TextSection,
        "Keyboard",
        "Option key as Meta",
        "input.option_as_meta",
        Segmented(&[
            ("Off", "none"),
            ("Left", "left"),
            ("Right", "right"),
            ("Both", "both"),
        ]),
    ),
    Row::new(
        TextSection,
        "Type details",
        "Letter spacing",
        "font.letter_spacing",
        slider(-2.0, 10.0, 0.1, Points),
    ),
    Row::new(
        TextSection,
        "Type details",
        "Ligatures",
        "font.ligatures",
        Toggle,
    )
    .hint("Needs a font with ligatures"),
    Row::new(
        TextSection,
        "Type details",
        "Embolden",
        "font.embolden",
        slider(0.0, 1.0, 0.05, Plain),
    ),
    Row::new(
        TextSection,
        "Type details",
        "Bold text in bright colours",
        "font.bold_is_bright",
        Toggle,
    ),
    Row::new(
        TextSection,
        "Cursor",
        "Cursor style",
        "cursor.skin",
        Segmented(&[("Guide", "guide"), ("Classic", "classic")]),
    ),
    Row::new(
        TextSection,
        "Cursor",
        "Blink speed",
        "cursor.blink_interval_ms",
        slider(100.0, 5000.0, 50.0, Millis),
    )
    .dep(BLINK),
    Row::new(
        TextSection,
        "Cursor",
        "Stop blinking after",
        "cursor.blink_timeout_s",
        Number,
    )
    .hint("Seconds; 0 means never")
    .dep(BLINK),
    // ---- Sound ----
    Row::new(Sound, "", "Typing sounds", "sound.enabled", Toggle),
    Row::new(
        Sound,
        "",
        "Sound pack",
        "sound.pack",
        Select(Options::Fixed(&[
            ("Mechanical (soft tactile)", "mechanical"),
            ("Typewriter", "typewriter"),
        ])),
    )
    .dep(SOUND),
    Row::new(
        Sound,
        "",
        "Volume",
        "sound.volume",
        slider(0.0, 1.0, 0.05, Percent),
    )
    .dep(SOUND),
    Row::new(
        Sound,
        "",
        "Mute during Secure Keyboard Entry",
        "sound.mute_on_secure_input",
        Toggle,
    )
    .dep(SOUND),
    Row::new(Sound, "", "Try it", "", Button(ButtonAction::PlaySample)).dep(SOUND),
    Row::new(
        Sound,
        "",
        "Landing ticks when letters fall",
        "effects.sound",
        Toggle,
    )
    .dep(SOUND),
    Row::new(Sound, "Bell", "Bell sound", "bell.audio", Toggle),
    Row::new(Sound, "Bell", "Flash the sheet", "bell.visual", Toggle),
    Row::new(
        Sound,
        "Bell",
        "Bell strength",
        "bell.strength",
        Segmented(&[("Soft", "soft"), ("Medium", "medium"), ("Strong", "strong")]),
    ),
    // ---- Hotkey window ----
    Row::new(Hotkey, "", "Hotkey window", "hotkey_window.enabled", Toggle)
        .hint("Off by default: the key may clash with other apps"),
    Row::new(Hotkey, "", "Shortcut", "hotkey_window.key", Shortcut).dep(HOTKEY),
    Row::new(
        Hotkey,
        "",
        "Height",
        "hotkey_window.height",
        slider(0.1, 1.0, 0.05, Percent),
    )
    .dep(HOTKEY),
    Row::new(
        Hotkey,
        "",
        "Hide when another app is active",
        "hotkey_window.hide_on_blur",
        Toggle,
    )
    .dep(HOTKEY),
    Row::new(
        Hotkey,
        "",
        "Profile",
        "hotkey_window.profile",
        Select(Options::Profiles),
    )
    .hint("Look applies now")
    .dep(HOTKEY),
    // ---- Advanced ----
    Row::new(
        Advanced,
        "",
        "Confirm multi-line paste",
        "paste.confirm_multiline",
        Toggle,
    )
    .hint("Off: pasted lines run at once"),
    Row::new(
        Advanced,
        "",
        "Confirm paste with control characters",
        "paste.confirm_control_chars",
        Toggle,
    )
    .hint("Off: hidden control characters paste without a warning"),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Let programs copy to the clipboard",
        "clipboard.osc52_write",
        Toggle,
    ),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Let programs read the clipboard",
        "clipboard.osc52_read",
        Toggle,
    )
    .hint("Off is safer"),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Inline images",
        "images.enabled",
        Toggle,
    ),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Scrollback",
        "scrollback.lines",
        slider(1000.0, 100_000.0, 1000.0, Plain),
    )
    .hint("Lines kept per pane"),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Clipboard size limit",
        "clipboard.osc52_max_bytes",
        Number,
    )
    .hint("Bytes")
    .dep(CLIP_WRITE),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Kitty file transfer",
        "images.kitty_file_transfer",
        Toggle,
    )
    .hint("Lets programs ask Inkterm to read local files (SEC-5)")
    .dep(IMAGES),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Image pixels",
        "images.max_pixels",
        Number,
    )
    .dep(IMAGES),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Image dimension",
        "images.max_dimension",
        Number,
    )
    .dep(IMAGES),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Image memory",
        "images.memory_limit_mb",
        Number,
    )
    .hint("Megabytes per pane")
    .dep(IMAGES),
    Row::new(
        Advanced,
        "Clipboard and images",
        "Sixel colours",
        "images.sixel_color_registers",
        Number,
    )
    .dep(IMAGES),
    Row::new(
        Advanced,
        "Links and selection",
        "Clickable link schemes",
        "links.schemes",
        Text(TextKind::Schemes),
    )
    .hint("Programs can make text open these kinds of links"),
    Row::new(
        Advanced,
        "Links and selection",
        "Detect URLs in text",
        "links.detect_urls",
        Toggle,
    ),
    Row::new(
        Advanced,
        "Links and selection",
        "Word separators",
        "selection.word_separators",
        Text(TextKind::Separators),
    ),
    Row::new(
        Advanced,
        "Shell integration",
        "Inject shell integration",
        "shell_integration.inject",
        Toggle,
    )
    .hint("Zsh and bash started as interactive or login shells; new shells only"),
    Row::new(
        Advanced,
        "Shell integration",
        "Vim colours when you have no vimrc",
        "shell_integration.editor_defaults",
        Toggle,
    )
    .hint("Highlights code in vim; your own vimrc always wins; new shells only")
    .dep(SHELL_INJECT),
    Row::new(
        Advanced,
        "Shell integration",
        "Prompt marks",
        "shell_integration.prompt_marks",
        Toggle,
    ),
    Row::new(
        Advanced,
        "Shell integration",
        "Notify when a command takes longer than",
        "shell_integration.notify_after_s",
        Number,
    )
    .hint("Seconds; 0 means never"),
    Row::new(
        Advanced,
        "Shell integration",
        "Show a mark when a command finishes",
        "effects.result_mark",
        Toggle,
    )
    .hint("Needs shell integration"),
    Row::new(
        Advanced,
        "Config file",
        FILE_ONLY_LABEL,
        "",
        Button(ButtonAction::OpenConfig),
    ),
];

/// The rows of `section` that exist in this build, in window order.
pub fn rows_of(section: Section) -> impl Iterator<Item = &'static Row> {
    ROWS.iter()
        .filter(move |r| r.section == section && r.present())
}

/// The row that edits `key` (`section.key`), if it has one.
#[must_use]
pub fn row_for(key: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.key == key && r.present())
}

/// The range of a numeric key as `f64`s, from its schema kind.
#[must_use]
pub fn schema_range(kind: Kind) -> Option<(f64, f64)> {
    match kind {
        Kind::Int { min, max } => Some((min as f64, max as f64)),
        Kind::Float { min, max } => Some((f64::from(min), f64::from(max))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Color, FIELDS};

    #[test]
    fn set_every_key_is_placed() {
        // Every schema key has a row or is listed file only; the effects keys exist now.
        for f in FIELDS {
            let path = f.path();
            // A key an alternative of a row edits (`paper.night_color`) is placed by that row.
            let placed = ROWS
                .iter()
                .any(|r| (r.key == path || r.alt.is_some_and(|a| a.key == path)) && r.present());
            let file_only = FILE_ONLY.contains(&path.as_str());
            assert!(
                placed || file_only,
                "{path} has neither a row nor a file-only entry"
            );
            assert!(!(placed && file_only), "{path} is both a row and file only");
        }
        // No row names a key the schema lacks, except the clear-fall rows (they exist only
        // while the keys are in FIELDS) and sound.pack.
        for r in ROWS {
            if r.key.is_empty() {
                continue;
            }
            let known = r.field().is_some();
            assert!(
                known || r.key.starts_with("effects.") || r.key == "sound.pack",
                "row {:?} names the unknown key {}",
                r.label,
                r.key
            );
        }
        // No key twice (alternatives included); no file-only entry names a key the schema lacks.
        let mut seen = std::collections::BTreeSet::new();
        for r in ROWS.iter().filter(|r| !r.key.is_empty()) {
            assert!(seen.insert(r.key), "{} has two rows", r.key);
            if let Some(alt) = r.alt {
                assert!(seen.insert(alt.key), "{} has two rows", alt.key);
                let kind = schema::field(
                    alt.key.split_once('.').unwrap().0,
                    alt.key.rsplit_once('.').unwrap().1,
                )
                .unwrap_or_else(|| panic!("alternative {} is not a key", alt.key))
                .kind;
                assert_eq!(kind, Kind::Color, "{}", alt.key);
            }
        }
        for k in FILE_ONLY {
            let (s, key) = k.rsplit_once('.').unwrap();
            assert!(
                schema::field(s, key).is_some(),
                "file-only {k} is not a key"
            );
        }
        // Every dependency names a boolean key that has a row.
        for r in ROWS {
            for d in r.deps {
                if let Dep::Key(k) = d {
                    let dep = row_for(k).unwrap_or_else(|| panic!("{k}: no row"));
                    assert_eq!(dep.field().unwrap().kind, Kind::Bool, "{k}");
                }
            }
        }
    }

    #[test]
    fn sidebar_keys_have_rows_in_one_group_after_the_ungrouped_rows() {
        // FR-SB-13, FR-SP-8, D460: nine rows, none file-only, one contiguous "Sidebar" group of General.
        let keys = [
            "sidebar.mode",
            "sidebar.side",
            "sidebar.collapsed",
            "sidebar.width",
            "sidebar.detail",
            "sidebar.elapsed",
            "sidebar.status_motion",
            "sidebar.status_detail",
            "sidebar.lamp_points",
        ];
        for k in keys {
            assert!(!FILE_ONLY.contains(&k), "{k} is still file only");
            let row = row_for(k).unwrap_or_else(|| panic!("{k}: no row"));
            assert_eq!((row.section, row.group), (General, "Sidebar"), "{k}");
        }
        let at: Vec<usize> = keys
            .iter()
            .map(|k| ROWS.iter().position(|r| r.key == *k).unwrap())
            .collect();
        assert!(at.windows(2).all(|w| w[1] == w[0] + 1), "not contiguous");
        // The group starts after every ungrouped row and the tab bar row (and its hint).
        let tab_bar = ROWS.iter().position(|r| r.key == "window.tab_bar").unwrap();
        assert!(tab_bar < at[0]);
        assert!(
            ROWS[..at[0]]
                .iter()
                .filter(|r| r.section == General)
                .all(|r| r.group.is_empty())
        );
        assert_eq!(ROWS[tab_bar].hint, TAB_BAR_HINT);
    }

    #[test]
    fn sidebar_width_slider_is_the_spec_range_and_reaches_the_default() {
        let Control::Slider(s) = row_for("sidebar.width").unwrap().control else {
            panic!("sidebar.width is a slider");
        };
        assert_eq!((s.min, s.max, s.unit), (160.0, 400.0, Points));
        let (lo, hi) = schema_range(field_at("sidebar.width").unwrap().kind).unwrap();
        assert_eq!((lo, hi), (160.0, 400.0));
        // The default 220 pt is a step of the slider.
        assert!(((220.0 - s.min) / s.step).fract().abs() < 1e-6);
    }

    #[test]
    fn dependencies_name_the_keys_that_change_them() {
        assert!(Dep::SidebarShown.watches("sidebar.mode"));
        assert!(!Dep::SidebarShown.watches("sidebar.detail"));
        assert!(Dep::SidebarStandard.watches("sidebar.detail"));
        assert!(Dep::Key("sound.enabled").watches("sound.enabled"));
        assert!(!Dep::Key("sound.enabled").watches("sound.volume"));
        let elapsed = row_for("sidebar.elapsed").unwrap();
        assert!(elapsed.deps.iter().any(|d| d.watches("sidebar.detail")));
        assert!(elapsed.deps.iter().any(|d| d.watches("sidebar.mode")));
    }

    #[test]
    fn rows_agree_with_their_schema_kind() {
        for r in ROWS.iter().filter(|r| r.present() && !r.key.is_empty()) {
            let kind = r.field().unwrap().kind;
            match (r.control, kind) {
                (Control::Toggle, Kind::Bool)
                | (Control::Colour | Control::Swatches(_), Kind::Color)
                | (Control::Shortcut, Kind::Chord)
                | (Control::Text(TextKind::Schemes), Kind::StrList)
                | (
                    Control::Text(TextKind::Separators)
                    | Control::Select(Options::Fonts | Options::Profiles),
                    Kind::Str,
                )
                | (Control::Number, Kind::Int { .. }) => {}
                (Control::Slider(s), Kind::Int { .. } | Kind::Float { .. }) => {
                    let (lo, hi) = schema_range(kind).unwrap();
                    assert!(
                        f64::from(s.min) >= lo && f64::from(s.max) <= hi,
                        "{}: slider {}..{} leaves the schema range {lo}..{hi}",
                        r.key,
                        s.min,
                        s.max
                    );
                    assert!(s.step > 0.0 && s.min < s.max, "{}", r.key);
                }
                (Control::Segmented(segs), Kind::Enum(names)) => {
                    let written: Vec<&str> = segs.iter().map(|s| s.1).collect();
                    assert_eq!(written, names, "{}: segments differ from the enum", r.key);
                }
                (Control::Select(Options::Fixed(opts)), Kind::Enum(names)) => {
                    let written: Vec<&str> = opts.iter().map(|s| s.1).collect();
                    assert_eq!(written, names, "{}", r.key);
                }
                (c, k) => panic!("{}: control {c:?} does not fit {k:?}", r.key),
            }
            // Optional keys (absence = theme default) are the ones with a Default button.
            let optional = matches!(
                r.key,
                "appearance.vignette"
                    | "lamp.enabled"
                    | "paper.color"
                    | "lamp.bottom.floor"
                    | "colors.foreground"
                    | "colors.background"
                    | "colors.cursor"
                    | "colors.selection"
            );
            assert_eq!(r.default_button, optional, "{}", r.key);
        }
    }

    #[test]
    fn colour_row_edits_the_active_scheme_key() {
        let row = row_for("paper.color").unwrap();
        let mut cfg = Config::default();
        // Paper scheme: the paper key, its own label and hint.
        let paper = row.active(&cfg);
        assert_eq!(
            paper,
            Active {
                key: "paper.color",
                label: "Paper colour",
                hint: "Sheet colour of this theme.",
            }
        );
        // Night scheme under the lamp theme: the night key, both keys never at once.
        cfg.appearance.scheme = Scheme::Night;
        let night = row.active(&cfg);
        assert_eq!(night.key, "paper.night_color");
        assert_eq!(night.label, "Night paper");
        assert_eq!(night.hint, NIGHT_HINT);
        // The night key is not light by default (`#3A3A3A`), so no caution is shown.
        cfg.paper.night_color = Some(Color::parse("#3A3A3A").unwrap());
        assert_eq!(row.active(&cfg).hint, NIGHT_HINT);
        // A light night grey gets the D305 hint.
        cfg.paper.night_color = Some(Color::parse("#E0E0E0").unwrap());
        assert_eq!(row.active(&cfg).hint, NIGHT_LIGHT_HINT);
        // Daylight ignores the scheme: the paper key again.
        cfg.appearance.theme = Theme::Daylight;
        assert_eq!(row.active(&cfg).key, "paper.color");
        // Paper scheme under the lamp theme: the paper key.
        cfg.appearance.theme = Theme::Lamp;
        cfg.appearance.scheme = Scheme::Paper;
        assert_eq!(row.active(&cfg).key, "paper.color");
    }

    #[test]
    fn night_grey_limit_is_between_dark_and_light_greys() {
        let lum = |h: &str| Color::parse(h).unwrap().relative_luminance();
        assert!(lum("#3A3A3A") < NIGHT_LIGHT_LUMA);
        assert!(lum("#595959") <= NIGHT_LIGHT_LUMA + 1e-3);
        assert!(lum("#EADBD0") > NIGHT_LIGHT_LUMA);
        assert!((lum("#FFFFFF") - 1.0).abs() < 1e-9);
        assert!(lum("#000000").abs() < 1e-12);
    }

    #[test]
    fn scheme_row_is_dimmed_only_in_daylight_and_writes_the_enum_names() {
        let row = row_for("appearance.scheme").unwrap();
        assert_eq!(row.deps, &[Dep::LampTheme]);
        let Control::Select(Options::Fixed(options)) = row.control else {
            panic!("{:?}", row.control);
        };
        let values: Vec<&str> = options.iter().map(|o| o.1).collect();
        assert_eq!(values, Scheme::NAMES);
        assert!(row.alt.is_none());
    }

    #[test]
    fn labels_are_unique_within_a_section_and_sound_follows_d170() {
        let mut seen = std::collections::BTreeSet::new();
        for r in ROWS {
            assert!(seen.insert((r.section, r.label)), "{:?} twice", r.label);
        }
        let sound: Vec<&str> = rows_of(Section::Sound).map(|r| r.label).collect();
        assert_eq!(&sound[..3], ["Typing sounds", "Sound pack", "Volume"]);
        assert_eq!(
            Section::Sound.lede(),
            "Key sounds while you type, and the bell."
        );
        assert_eq!(Section::Hotkey.title(), "Hotkey window");
    }
}
