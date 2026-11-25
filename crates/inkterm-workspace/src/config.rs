//! The `[sidebar]` values (FR-SB-13) and the presentation rule (FR-SB-4, FR-SB-5).
//!
//! The app's config crate owns the file format and maps these values (WP-SB4); the defaults
//! here are the spec's defaults.

/// Default width in points (FR-SB-5).
pub const DEFAULT_WIDTH_PT: f64 = 220.0;
/// Narrowest width in points.
pub const MIN_WIDTH_PT: f64 = 160.0;
/// Widest width in points.
pub const MAX_WIDTH_PT: f64 = 400.0;
/// Width of the collapsed strip in points.
pub const STRIP_WIDTH_PT: f64 = 40.0;

/// `sidebar.mode`: when the sidebar is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Shown with two or more workspaces.
    #[default]
    Auto,
    /// Always shown.
    Always,
    /// Never shown.
    Never,
}

impl Mode {
    /// Parses the config value. Unknown values give `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

/// `sidebar.collapsed`: what Cmd+B collapses to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collapse {
    /// A 40 pt strip with one cell per workspace.
    #[default]
    Strip,
    /// Zero width.
    Hidden,
}

impl Collapse {
    /// Parses the config value. Unknown values give `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "strip" => Some(Self::Strip),
            "hidden" => Some(Self::Hidden),
            _ => None,
        }
    }
}

/// `sidebar.detail`: how much a row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detail {
    /// Labels, pane cwd, running time and exit status (FR-SB-7).
    #[default]
    Standard,
    /// Marks only.
    Minimal,
}

impl Detail {
    /// Parses the config value. Unknown values give `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "standard" => Some(Self::Standard),
            "minimal" => Some(Self::Minimal),
            _ => None,
        }
    }
}

/// The `[sidebar]` table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidebarConfig {
    /// `sidebar.mode`.
    pub mode: Mode,
    /// `sidebar.collapsed`.
    pub collapsed: Collapse,
    /// `sidebar.width`, in points, clamped to 160..400.
    pub width_pt: f64,
    /// `sidebar.detail`.
    pub detail: Detail,
    /// `sidebar.elapsed`: running time beside running commands.
    pub elapsed: bool,
}

impl Default for SidebarConfig {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            collapsed: Collapse::Strip,
            width_pt: DEFAULT_WIDTH_PT,
            detail: Detail::Standard,
            elapsed: true,
        }
    }
}

/// How the sidebar is drawn in this window now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    /// Full width with rows; the tab bar is hidden (FR-SB-5, D297).
    Expanded,
    /// The 40 pt strip.
    Strip,
    /// Not drawn: zero width.
    Hidden,
}

/// Clamps a width to 160..400 pt. A non-finite width gives the default.
#[must_use]
pub fn clamp_width(width_pt: f64) -> f64 {
    if width_pt.is_finite() {
        width_pt.clamp(MIN_WIDTH_PT, MAX_WIDTH_PT)
    } else {
        DEFAULT_WIDTH_PT
    }
}

/// The presentation of one window.
///
/// `shown` is the window's Cmd+B override (`None` follows the config). `narrow` says the
/// expanded sidebar would leave less than the minimum pane width (FR-SB-5), which draws it
/// collapsed without changing the saved choice.
#[must_use]
pub fn presentation(
    config: &SidebarConfig,
    shown: Option<bool>,
    space_count: usize,
    narrow: bool,
) -> Presentation {
    let collapsed = match config.collapsed {
        Collapse::Strip => Presentation::Strip,
        Collapse::Hidden => Presentation::Hidden,
    };
    if config.mode == Mode::Never {
        return Presentation::Hidden;
    }
    let by_config = config.mode == Mode::Always || space_count >= 2;
    match (shown.unwrap_or(by_config), by_config) {
        (false, false) => Presentation::Hidden,
        (false, true) => collapsed,
        (true, _) if narrow => collapsed,
        (true, _) => Presentation::Expanded,
    }
}
