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

/// `sidebar.side`: the edge of the window the sidebar sits at (D460).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// The left edge.
    #[default]
    Left,
    /// The right edge.
    Right,
}

impl Side {
    /// Parses the config value. Unknown values give `None`.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    /// Where a sidebar `width` wide starts in a window `window_w` wide (points).
    #[must_use]
    pub fn origin(self, window_w: f64, width: f64) -> f64 {
        match self {
            Self::Left => 0.0,
            Self::Right => (window_w - width).max(0.0),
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
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches, one per config key"
)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidebarConfig {
    /// `sidebar.mode`.
    pub mode: Mode,
    /// `sidebar.side`.
    pub side: Side,
    /// `sidebar.collapsed`.
    pub collapsed: Collapse,
    /// `sidebar.width`, in points, clamped to 160..400.
    pub width_pt: f64,
    /// `sidebar.detail`.
    pub detail: Detail,
    /// `sidebar.elapsed`: running time beside running commands.
    pub elapsed: bool,
    /// `sidebar.status_motion`: the working and waiting marks move (FR-SP-6).
    pub status_motion: bool,
    /// `sidebar.status_detail`: a program's waiting reason and time (FR-SP-7).
    pub status_detail: bool,
    /// `sidebar.lamp_points`: the lamp points to a session that waits (docs/specs/lamp-points.md).
    pub lamp_points: bool,
}

impl Default for SidebarConfig {
    fn default() -> Self {
        Self {
            mode: Mode::Auto,
            side: Side::Left,
            collapsed: Collapse::Strip,
            width_pt: DEFAULT_WIDTH_PT,
            detail: Detail::Standard,
            elapsed: false,
            status_motion: true,
            status_detail: true,
            lamp_points: true,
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

/// The settled narrow-window state for one window size (FR-SB-5, D-SB-v).
///
/// The room beside the expanded sidebar is `window_w - expanded_w`. The state goes narrow when
/// that room is below `min_pane_w`, and leaves narrow only once it is `band` past it, so a
/// window resized around the threshold does not flip on every step. `prev` is the state the
/// last call settled; the caller keeps it and passes it back. All values are in points.
#[must_use]
pub fn settle_narrow(
    prev: bool,
    window_w: f64,
    expanded_w: f64,
    min_pane_w: f64,
    band: f64,
) -> bool {
    let room = window_w - expanded_w;
    if prev {
        room < min_pane_w + band
    } else {
        room < min_pane_w
    }
}

#[cfg(test)]
mod tests {
    use super::settle_narrow;

    #[test]
    fn settle_narrow_enters_below_the_threshold_only() {
        // Room 1000 - 300 = 700 against a 700 minimum: not below it, so expanded.
        assert!(!settle_narrow(false, 1000.0, 300.0, 700.0, 32.0));
        assert!(settle_narrow(false, 999.5, 300.0, 700.0, 32.0));
        assert!(settle_narrow(false, 0.0, 0.0, 700.0, 32.0));
    }

    #[test]
    fn settle_narrow_leaves_only_band_past_the_threshold() {
        // Narrow stays narrow inside [min, min + band) and leaves at exactly min + band.
        assert!(settle_narrow(true, 999.0, 300.0, 700.0, 32.0));
        assert!(settle_narrow(true, 1031.5, 300.0, 700.0, 32.0));
        assert!(!settle_narrow(true, 1032.0, 300.0, 700.0, 32.0));
        assert!(!settle_narrow(true, 2000.0, 300.0, 700.0, 32.0));
    }

    #[test]
    fn settle_narrow_with_zero_band_has_no_hysteresis() {
        for window_w in [699.0, 700.0, 701.0, 1000.0] {
            assert_eq!(
                settle_narrow(true, window_w, 0.0, 700.0, 0.0),
                settle_narrow(false, window_w, 0.0, 700.0, 0.0),
                "window {window_w}"
            );
        }
    }

    #[test]
    fn settle_narrow_is_false_for_a_nan_room_either_way() {
        // Comparisons with NaN are false, so a NaN window never forces the collapse.
        assert!(!settle_narrow(false, f64::NAN, 300.0, 700.0, 32.0));
        assert!(!settle_narrow(true, f64::NAN, 300.0, 700.0, 32.0));
    }
}
