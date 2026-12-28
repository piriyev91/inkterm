//! The window-level scene (SPEC 3.2, 4.5, 5.6): N pane sheets lit by one lamp, plus the
//! chrome layer (tab bar, search pill, banner, quick bar) and the inline IME composition.
//!
//! All coordinates are window device pixels. A pane's [`Geometry`] comes from
//! [`Geometry::for_pane`] with the rectangle the split layout assigned to it; the lamp poses
//! of a [`SceneParams::light`] are in the same coordinates, so light crosses the dividers.

use crate::gpu::Strikes;
use crate::model::geometry::{Geometry, Rect};
use crate::model::lamp::LightState;
use crate::model::look::EffectiveLook;

/// Most panes one window draws (uniform block size; further panes are not drawn).
pub const MAX_PANES: usize = 16;

/// Identifies a pane to the renderer (the application's own pane id).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PaneId(pub u32);

impl PaneId {
    /// The pane of the single-pane API (`Renderer::row_mut` and friends).
    pub const PRIMARY: PaneId = PaneId(0);
}

/// A prompt row of a pane (FR-SH-2): a 3 pt ink mark in the sheet's left padding, red ink
/// when the command failed. Set per pane with
/// [`crate::content::Content::set_prompt_marks`]; it is lit like the row's ink.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GutterMark {
    /// Viewport row.
    pub row: u32,
    /// The prompt's command finished with a non-zero exit status.
    pub failed: bool,
}

/// One visible pane of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneFrame {
    /// Pane.
    pub id: PaneId,
    /// Layout of its sheet in window px ([`Geometry::for_pane`]).
    pub geo: Geometry,
    /// Multiplier of the sheet's lamp term (SPEC 3.3): 1.0 for the focused pane,
    /// `lamp.unfocused_dim` for the others ([`crate::skin::PaneFocus::dim`] crossfades it on
    /// a focus change). Ambient light and the desk between sheets are not dimmed; give the
    /// pane's [`crate::skin::Skin::set_lamp_dim`] the same value.
    pub dim: f32,
}

/// Pass B inputs shared by every pane of a frame.
#[derive(Debug, Clone, Copy)]
pub struct SceneParams {
    /// Effective look.
    pub eff: EffectiveLook,
    /// The window's lamp in window px ([`crate::skin::PaneFocus::light`]).
    pub light: LightState,
    /// `flicker(t)` multiplier (1.0 = none).
    pub flicker: f32,
    /// Final dim multiplier (window blur, bell). Unfocused panes get no extra dim: they are
    /// lit by the spill and the ambient light only.
    pub dim: f32,
    /// Shader time in seconds.
    pub time: f32,
    /// Apply dither.
    pub dither: bool,
    /// Draw the type-guide dots for the focused pane's cursor at (col, row).
    pub guide_dots: Option<(PaneId, u32, u32)>,
    /// Strike animation densities of freshly printed cells, tagged with their pane
    /// ([`Strikes::push_pane`]).
    pub strikes: Strikes,
}

/// A filled rounded rectangle of the chrome layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeRect {
    /// Rectangle in window px.
    pub rect: Rect,
    /// Corner radius in px (0 = square; `height / 2` = pill).
    pub radius: f32,
    /// Colour: linear RGB and straight alpha.
    pub colour: [f32; 4],
    /// Lit by the lamp: the colour is multiplied by the light at each pixel with the sheet's
    /// light floor (the tab bar of SPEC 3.9 on the sheet); unlit elements keep their colour
    /// (quick bar, search pill).
    pub lit: bool,
    /// Per-element light floor (lit rectangles only): the lamp light here is raised to the
    /// lowest value at which the colour reaches the required ratio against the lit background
    /// behind it, so the element is not darkened by the falloff below that ratio. On a shade
    /// or unlit rectangle only `ratio` counts: the colour keeps its hue and moves lighter or
    /// darker until it reaches `ratio` against the lit paper at each pixel
    /// (`chrome::contrast_shift`; the rain, the lamp game's bullets).
    pub floor: Option<ContrastFloor>,
    /// Shown only in the dark: the alpha falls to 0 where the lamp lights the sheet, so the
    /// element appears outside the cone and with the lamp off; everywhere in daylight. For the
    /// weather (docs/specs/weather.md); ignored on lit rectangles.
    pub shade: bool,
}

/// A light floor of a lit rectangle (`ChromeRect::floor`): the element's light is raised to
/// the lowest value that gives `ratio` against the background behind it at that pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContrastFloor {
    /// Relative luminance of the background behind the element, unlit (linear RGB weights).
    pub bg_luminance: f32,
    /// The required WCAG contrast ratio (3.0 for marks).
    pub ratio: f32,
}

/// A run of text of the chrome layer in the grid font (one monospace cell per character).
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeText {
    /// Left of the first cell (px).
    pub x: f32,
    /// Top of the cell row (px); the baseline sits at the font's cell baseline below it.
    pub y: f32,
    /// Text; characters past `max_cols` are dropped and the last visible one becomes an
    /// ellipsis.
    pub text: String,
    /// Colour: linear RGB and straight alpha.
    pub colour: [f32; 4],
    /// Lit by the lamp like [`ChromeRect::lit`].
    pub lit: bool,
    /// Bold face.
    pub bold: bool,
    /// Width limit in cells (`None` = none).
    pub max_cols: Option<usize>,
}

/// One element of the chrome layer.
#[derive(Debug, Clone, PartialEq)]
pub enum ChromeItem {
    /// A filled rounded rectangle.
    Rect(ChromeRect),
    /// A text run.
    Text(ChromeText),
    /// Clips the following elements to a window px rectangle (`None` ends the clip). Used for
    /// scrolled lists so that a partly visible row never draws over the fixed header.
    Clip(Option<Rect>),
    /// The elements after this one lie on top of a broken window instead of on its pieces
    /// (`docs/specs/break-glass.md`); it changes nothing while the window is whole.
    Over,
}

/// The chrome layer of a frame: elements are drawn in order after the sheets, in window
/// coordinates, alpha blended.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chrome {
    /// Elements, back to front.
    pub items: Vec<ChromeItem>,
}

impl Chrome {
    /// An empty layer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a rectangle.
    pub fn rect(&mut self, rect: ChromeRect) -> &mut Self {
        self.items.push(ChromeItem::Rect(rect));
        self
    }

    /// Adds a text run.
    pub fn text(&mut self, text: ChromeText) -> &mut Self {
        self.items.push(ChromeItem::Text(text));
        self
    }

    /// Clips the elements added after this to `rect` (window px); `None` ends the clip.
    pub fn clip(&mut self, rect: Option<Rect>) -> &mut Self {
        self.items.push(ChromeItem::Clip(rect));
        self
    }

    /// The elements added after this lie on top of a broken window ([`ChromeItem::Over`]).
    pub fn over(&mut self) -> &mut Self {
        self.items.push(ChromeItem::Over);
        self
    }

    /// Nothing to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
