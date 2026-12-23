//! Pass A content on the CPU (SPEC 5.6 "Collect"): per-row instance lists rebuilt only for
//! damaged rows, the cursor overlay, and glyph lookup through the atlases.
//!
//! Instance layout (16 x 32-bit words, `shaders/pass_a.wgsl`): rect `x y w h` (px), uv
//! `u0 v0 u1 v1` (atlas texels), linear colour `r g b a`, then `seed`, `flags` (low 16 bits
//! [`FLAG_*`](FLAG_EXEMPT), atlas layer in bits 16..24), and the cell centre as `f32` bits.

use crate::atlas::{Atlas, AtlasEntry, GlyphKey};
use crate::boxdraw;
use crate::grid::{CursorStyle, GridCell, GridCursor, GridRow, flags};
use crate::images::RenderImage;
use crate::model::color::{Rgb, hex};
use crate::model::geometry::Geometry;
use crate::model::look::{EffectiveLook, InkStyle};
use crate::model::palette::{ColorMode, map_cell, map_fg};
use crate::text::{CellMetrics, Shaped, TextSystem};
use crate::window::GutterMark;

/// Geometry-critical: no offset or rotation, density at 30% strength.
pub const FLAG_EXEMPT: u32 = 1;
/// Bold density.
pub const FLAG_BOLD: u32 = 2;
/// Faint density.
pub const FLAG_FAINT: u32 = 4;
/// Full coverage, no atlas sample.
pub const FLAG_SOLID: u32 = 8;
/// The selection mark (D338): a plain wash whose colour is added to the wash layer as it is,
/// with alpha 0 (see `SELECTION_MARK`).
pub const FLAG_MARK: u32 = 16;
/// No ink model at all (washes, cursor).
pub const FLAG_PLAIN: u32 = 32;
/// Sample the colour (emoji) atlas.
pub const FLAG_COLOR: u32 = 64;
/// Bit position of the atlas layer inside the flags word.
pub const LAYER_SHIFT: u32 = 16;

/// A highlighted span of one viewport row (search match, focused match, hovered link).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// Viewport row.
    pub row: u32,
    /// First column.
    pub c0: u32,
    /// Last column (inclusive).
    pub c1: u32,
    /// What it marks.
    pub kind: MarkKind,
}

/// Kind of [`Mark`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    /// A search match (highlighter 30%).
    Match,
    /// The focused search match (60%, 1 px ink outline).
    FocusedMatch,
    /// The Cmd-hovered link (underline).
    Link,
}

/// Width of a prompt gutter mark in points (FR-SH-2).
const GUTTER_MARK_PT: f32 = 3.0;
/// Height of a prompt gutter mark as a fraction of the row.
const GUTTER_MARK_HEIGHT: f32 = 0.6;
/// Red ink of a failed command's gutter mark: the ink palette's ANSI red.
const RED_INK: u32 = 0x008A_2216;

/// Selection highlighter colour (SPEC 3.9).
const SELECTION: u32 = 0x00E8_B45A;

/// The selection highlighter colour (linear RGB) pass B draws: `custom` (`colors.selection`,
/// sRGB) or the scheme's default.
#[must_use]
pub fn selection_rgb(custom: Option<u32>, night: bool) -> Rgb {
    hex(custom.unwrap_or(if night { NIGHT_SELECTION } else { SELECTION }))
}
/// Selection highlighter colour of the night scheme (SPEC 2.3, D309): an over wash, not a
/// multiply, so it lightens the dark paper.
const NIGHT_SELECTION: u32 = 0x008C_6A2E;
/// Share of the highlighter colour in a selected cell (SPEC 3.9: a 38% mix with the paper).
/// Mirrored by `SELECTION_MIX` in `shaders/pass_b.wgsl`.
pub const SELECTION_MIX: f32 = 0.38;
/// Contrast a selected cell keeps against the paper around it (D338): the highlighter moves
/// darker on light paper and lighter on dark paper, hue kept, until it reaches this ratio.
/// Mirrored by `SELECTION_CONTRAST` in `shaders/pass_b.wgsl`.
pub const SELECTION_CONTRAST: f32 = 1.5;
/// What a selection span adds to the red of the wash layer (D338): pass B reads a red below
/// -0.5 as selected and takes this off again. Washes are premultiplied and never negative.
pub const SELECTION_MARK: f32 = -2.0;

/// Build passes per frame when atlas pages are evicted while building.
const MAX_BUILD_PASSES: usize = 4;

/// Words per instance (4 x vec4 of 32-bit values).
pub const INSTANCE_WORDS: usize = 16;

#[derive(Debug, Default, Clone)]
struct RowInstances {
    wash: Vec<u32>,
    ink: Vec<u32>,
    knock: Vec<u32>,
    /// Ink drawn after the knockouts (the cursor over a reversed cell).
    over: Vec<u32>,
}

impl RowInstances {
    /// 0 washes, 1 ink, 2 knockouts, 3 ink over knockouts.
    fn part(&self, k: usize) -> &[u32] {
        match k {
            0 => &self.wash,
            1 => &self.ink,
            2 => &self.knock,
            _ => &self.over,
        }
    }
}

/// Where an instance goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Wash,
    Ink,
    Knock,
    Over,
}

struct Out<'a> {
    wash: &'a mut Vec<u32>,
    ink: &'a mut Vec<u32>,
    knock: &'a mut Vec<u32>,
    over: &'a mut Vec<u32>,
}

impl Out<'_> {
    #[allow(clippy::too_many_arguments, reason = "one instance = these fields")]
    fn push(
        &mut self,
        layer: Layer,
        rect: [f32; 4],
        uv: [f32; 4],
        col: [f32; 4],
        seed: u32,
        flags: u32,
        centre: [f32; 2],
    ) {
        let v = match layer {
            Layer::Wash => &mut *self.wash,
            Layer::Ink => &mut *self.ink,
            Layer::Knock => &mut *self.knock,
            Layer::Over => &mut *self.over,
        };
        v.extend(rect.iter().map(|x| x.to_bits()));
        v.extend(uv.iter().map(|x| x.to_bits()));
        v.extend(col.iter().map(|x| x.to_bits()));
        v.extend([seed, flags, centre[0].to_bits(), centre[1].to_bits()]);
    }
}

/// Statistics of the last [`Content::prepare`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrepareStats {
    /// Rows whose instances were rebuilt.
    pub rows_rebuilt: u32,
    /// Instances in the frame.
    pub instances: u32,
    /// The frame needed more distinct glyphs than the atlas pages hold; some may show
    /// texels of other glyphs until the next frame.
    pub atlas_overflow: bool,
}

/// Inline IME composition drawn at a cell of the pane (SPEC 4.4): the text is underlined and
/// washed like a marked range; double-width characters take two cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    /// Viewport row.
    pub row: u32,
    /// First column.
    pub col: u32,
    /// Composition text.
    pub text: String,
    /// Selected (converted) segment in characters `(start, end)`, drawn with a thicker
    /// underline.
    pub selected: Option<(usize, usize)>,
}

/// Blanks between two words that still count as text in [`Content::text_mask`].
const MASK_GAP: usize = 4;
/// The mask one and two cells away from text. The shader takes 0.68 as full, so every pixel of
/// a text cell is.
const MASK_NEAR: u32 = 168;
const MASK_FAR: u32 = 84;

/// One row of [`Content::text_mask`]: the text cells, the short gaps between them, two cells
/// around.
fn spread_row(on: &[bool], out: &mut [u8]) {
    let mut last: Option<usize> = None;
    for (x, _) in on.iter().enumerate().filter(|(_, on)| **on) {
        let gap = last.filter(|l| x - l <= MASK_GAP + 1).map_or(x, |l| l + 1);
        out[gap..=x].fill(255);
        last = Some(x);
    }
    let full: Vec<bool> = out.iter().map(|v| *v == 255).collect();
    for x in (0..on.len()).filter(|x| !full[*x]) {
        let has = |d: usize| {
            x.checked_sub(d).is_some_and(|i| full[i]) || full.get(x + d).copied().unwrap_or(false)
        };
        out[x] = if has(1) {
            MASK_NEAR as u8
        } else if has(2) {
            MASK_FAR as u8
        } else {
            0
        };
    }
}

/// Glyph key bit of the sharp, padded rasters of `ink.lit_clean` (no baked bleed).
const LIT_CLEAN_KEY: u32 = 0x100;

/// What every pane of a window shares: the text system and the glyph atlases (SPEC 5.6: one
/// atlas per window).
#[derive(Debug)]
pub struct GlyphCache {
    pub(crate) text: TextSystem,
    /// Coverage atlas (text, procedural glyphs).
    pub(crate) mask: Atlas,
    /// RGBA atlas (colour emoji).
    pub(crate) color: Atlas,
    /// Bumped whenever atlas entries may have moved (eviction, clear): panes whose cached
    /// instances were built under an older epoch rebuild everything.
    pub(crate) epoch: u64,
    /// Counts [`GlyphCache::clear`] (font, size, scale or style change): the glyphs of live
    /// falls no longer match their cells (FR-FX-9, "atlas rebuild").
    pub(crate) rebuilds: u64,
    /// Atlas layers `(coverage, colour)` the live falling glyphs draw from: touched right after
    /// every `begin_frame`, so they count as used in that frame (FR-FX-4).
    pub(crate) pinned: (Vec<u32>, Vec<u32>),
}

impl GlyphCache {
    /// Glyph cache with a text system and empty atlases.
    #[must_use]
    pub fn new(text: TextSystem) -> Self {
        Self {
            text,
            mask: Atlas::new(1),
            color: Atlas::new(4),
            epoch: 0,
            rebuilds: 0,
            pinned: (Vec::new(), Vec::new()),
        }
    }

    /// Glyph cache with custom atlases (tests).
    #[cfg(test)]
    fn with_atlases(text: TextSystem, mask: Atlas, color: Atlas) -> Self {
        Self {
            text,
            mask,
            color,
            epoch: 0,
            rebuilds: 0,
            pinned: (Vec::new(), Vec::new()),
        }
    }

    /// Cell metrics of the grid font.
    #[must_use]
    pub fn metrics(&self) -> CellMetrics {
        self.text.metrics()
    }

    /// Replaces the text system (font or size change) and clears the atlases.
    pub fn set_text(&mut self, text: TextSystem) {
        self.text = text;
        self.clear();
    }

    /// Text system (for size changes).
    pub fn text_mut(&mut self) -> &mut TextSystem {
        &mut self.text
    }

    /// Drops every cached glyph (size, scale or font change, ink style bleed); every pane
    /// rebuilds.
    pub fn clear(&mut self) {
        self.mask.clear();
        self.color.clear();
        self.epoch += 1;
        self.rebuilds += 1;
    }

    /// Looks up or rasterises a coverage glyph.
    pub(crate) fn mask_glyph(
        &mut self,
        key: GlyphKey,
        make: impl FnOnce() -> Option<crate::text::GlyphBitmap>,
    ) -> Option<AtlasEntry> {
        if let Some(e) = self.mask.get(&key) {
            return e;
        }
        if let Some(bmp) = make() {
            self.mask.insert(key, bmp)
        } else {
            self.mask.insert_blank(key);
            None
        }
    }
}

/// CPU side of pass A for one pane. Glyphs come from the window's shared [`GlyphCache`],
/// passed to [`Content::prepare`].
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools, reason = "independent dirty flags")]
pub struct Content {
    /// [`GlyphCache::epoch`] the cached instances were built under.
    epoch: u64,
    rows: Vec<GridRow>,
    cache: Vec<RowInstances>,
    dirty: Vec<bool>,
    any_dirty: bool,
    cursor: Option<GridCursor>,
    /// Selected cells per viewport row (row, first column, last column), drawn with the
    /// cursor overlay as highlighter washes (SPEC 3.9).
    selection: Vec<(u32, u32, u32)>,
    /// Search matches, the focused match and the hovered link (SPEC 3.9, FR-LNK-1).
    marks: Vec<Mark>,
    /// Inline IME composition (SPEC 4.4 FR-IN-2), drawn over the cells with the overlay.
    preedit: Option<Preedit>,
    /// Image placements of the viewport (FR-IMG-4), drawn by the renderer's image layer.
    images: Vec<RenderImage>,
    /// Prompt rows with a gutter mark (FR-SH-2), drawn as ink with the overlay.
    prompt_marks: Vec<GutterMark>,
    /// `colors.selection` override (linear), `None` = the SPEC 3.9 highlighter.
    selection_colour: Option<Rgb>,
    /// `colors.cursor` override (linear), `None` = ink.
    cursor_colour: Option<Rgb>,
    cursor_dirty: bool,
    /// Image placements changed: the image layers must be redrawn, so pass A runs in full.
    images_dirty: bool,
    geo: Option<Geometry>,
    eff: Option<EffectiveLook>,
    mode: ColorMode,
    /// Globals of pass A must be rewritten.
    pub(crate) globals_dirty: bool,
    /// All instances of the frame: washes, then ink, then knockouts.
    pub(crate) staging: Vec<u32>,
    /// Instance ranges of washes, ink and knockouts inside `staging`.
    pub(crate) ranges: [std::ops::Range<u32>; 4],
    cursor_out: RowInstances,
    /// The overlay (selection, marks, gutter, preedit, cursor), a separate small instance
    /// set drawn after the rows' instances of each layer (D132): a frame where only the
    /// overlay changed re-uploads just this and repaints just its region.
    pub(crate) overlay: Vec<u32>,
    /// Instance ranges of the overlay's washes, ink, knockouts and over-ink inside `overlay`.
    pub(crate) overlay_ranges: [std::ops::Range<u32>; 4],
    /// The last [`Content::prepare`] rebuilt rows (staging was rewritten): pass A must run in
    /// full. `false`: only the overlay changed.
    pub(crate) rows_changed: bool,
    /// Pixel box (x0, y0, x1, y1) of the old and the new overlay together, set by an
    /// overlay-only [`Content::prepare`] (`None`: both overlays are empty).
    pub(crate) overlay_region: Option<[f32; 4]>,
    /// Pixel box of the overlay as last built.
    overlay_box: Option<[f32; 4]>,
    /// Instance count of the rows as last concatenated.
    rows_instances: u32,
    /// The rows or the composition changed since the renderer took [`Content::text_mask`].
    pub(crate) mask_dirty: bool,
    stats: PrepareStats,
}

impl Default for Content {
    fn default() -> Self {
        Self::new()
    }
}

impl Content {
    /// Empty content (no geometry yet).
    #[must_use]
    pub fn new() -> Self {
        Self {
            epoch: 0,
            rows: Vec::new(),
            cache: Vec::new(),
            dirty: Vec::new(),
            any_dirty: true,
            cursor: None,
            selection: Vec::new(),
            marks: Vec::new(),
            preedit: None,
            images: Vec::new(),
            prompt_marks: Vec::new(),
            selection_colour: None,
            cursor_colour: None,
            cursor_dirty: true,
            images_dirty: false,
            geo: None,
            eff: None,
            mode: ColorMode::Ink,
            globals_dirty: true,
            staging: Vec::new(),
            ranges: [0..0, 0..0, 0..0, 0..0],
            cursor_out: RowInstances::default(),
            overlay: Vec::new(),
            overlay_ranges: [0..0, 0..0, 0..0, 0..0],
            rows_changed: true,
            overlay_region: None,
            overlay_box: None,
            rows_instances: 0,
            mask_dirty: true,
            stats: PrepareStats::default(),
        }
    }

    /// Colour mode of the cells (`colors.mode`).
    pub(crate) fn mode(&self) -> ColorMode {
        self.mode
    }

    /// Statistics of the last prepare.
    #[must_use]
    pub fn stats(&self) -> PrepareStats {
        self.stats
    }

    /// Marks every row and the cursor for rebuild.
    pub fn invalidate_all(&mut self) {
        self.dirty.iter_mut().for_each(|d| *d = true);
        self.any_dirty = true;
        self.cursor_dirty = true;
    }

    /// Sets the geometry; rows are added or dropped to match and everything is rebuilt when
    /// it changed.
    pub fn set_layout(&mut self, geo: &Geometry) {
        if self.geo.as_ref() == Some(geo) {
            return;
        }
        self.geo = Some(*geo);
        let rows = geo.rows as usize;
        self.rows.resize_with(rows, GridRow::default);
        self.cache.resize_with(rows, RowInstances::default);
        self.dirty.resize(rows, true);
        self.globals_dirty = true;
        self.invalidate_all();
    }

    /// Sets the look and colour mode; everything is rebuilt when they changed.
    pub fn set_look(&mut self, eff: &EffectiveLook, mode: ColorMode) {
        if self.eff.as_ref() == Some(eff) && self.mode == mode {
            return;
        }
        self.eff = Some(*eff);
        self.mode = mode;
        self.globals_dirty = true;
        self.invalidate_all();
    }

    /// Current geometry.
    #[must_use]
    pub fn geometry(&self) -> Option<&Geometry> {
        self.geo.as_ref()
    }

    /// Current look.
    #[must_use]
    pub fn look(&self) -> Option<&EffectiveLook> {
        self.eff.as_ref()
    }

    /// A row to overwrite; marks it damaged.
    pub fn row_mut(&mut self, row: usize) -> Option<&mut GridRow> {
        let r = self.rows.get_mut(row)?;
        if let Some(d) = self.dirty.get_mut(row) {
            *d = true;
        }
        self.any_dirty = true;
        Some(r)
    }

    /// A row as last set.
    #[must_use]
    pub fn row(&self, row: usize) -> Option<&GridRow> {
        self.rows.get(row)
    }

    /// Sets the cursor (`None` = hidden).
    pub fn set_cursor(&mut self, cursor: Option<GridCursor>) {
        if self.cursor != cursor {
            self.cursor = cursor;
            self.cursor_dirty = true;
        }
    }

    /// Sets the selected spans `(row, first column, last column)` of the viewport.
    /// Sets the marks (search matches, focused match, link underline) of the viewport.
    pub fn set_marks(&mut self, marks: &[Mark]) {
        if self.marks != marks {
            self.marks.clear();
            self.marks.extend_from_slice(marks);
            self.cursor_dirty = true;
        }
    }

    /// Sets the image placements of the viewport (replaces the previous list). The pane is
    /// redrawn when the list changed; pixel data is compared by handle, not by content.
    pub fn set_images(&mut self, images: &[RenderImage]) {
        if self.images != images {
            self.images.clear();
            self.images.extend_from_slice(images);
            self.cursor_dirty = true;
            self.images_dirty = true;
        }
    }

    /// The image placements of the viewport.
    #[must_use]
    pub fn images(&self) -> &[RenderImage] {
        &self.images
    }

    /// Sets the prompt rows that get a gutter mark (replaces the previous list).
    pub fn set_prompt_marks(&mut self, marks: &[GutterMark]) {
        if self.prompt_marks != marks {
            self.prompt_marks.clear();
            self.prompt_marks.extend_from_slice(marks);
            self.cursor_dirty = true;
        }
    }

    /// Sets the selected spans `(row, first column, last column)` of the viewport.
    pub fn set_selection(&mut self, spans: &[(u32, u32, u32)]) {
        if self.selection != spans {
            self.selection.clear();
            self.selection.extend_from_slice(spans);
            self.cursor_dirty = true;
        }
    }

    /// Sets the inline IME composition (`None` = none); drawn over the cells with the cursor
    /// overlay, so a change rebuilds no row.
    pub fn set_preedit(&mut self, preedit: Option<Preedit>) {
        if self.preedit != preedit {
            self.preedit = preedit;
            self.cursor_dirty = true;
            self.mask_dirty = true;
        }
    }

    /// The composition as last set.
    #[must_use]
    pub fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// `colors.selection`: sRGB `0xRRGGBB` of the selection highlighter (`None` = SPEC 3.9
    /// `#E8B45A`; the alpha stays 38%).
    pub fn set_selection_colour(&mut self, srgb: Option<u32>) {
        let c = srgb.map(hex);
        if self.selection_colour != c {
            self.selection_colour = c;
            self.cursor_dirty = true;
        }
    }

    /// `colors.cursor`: sRGB `0xRRGGBB` of the cursor (`None` = ink). Recolours the cursor
    /// shape; the glyph under a block cursor stays paper-coloured.
    pub fn set_cursor_colour(&mut self, srgb: Option<u32>) {
        let c = srgb.map(hex);
        if self.cursor_colour != c {
            self.cursor_colour = c;
            self.cursor_dirty = true;
        }
    }

    /// True when [`Content::prepare`] has work to do.
    #[must_use]
    pub fn needs_prepare(&self) -> bool {
        self.any_dirty || self.cursor_dirty || self.globals_dirty || self.images_dirty
    }

    /// [`needs_prepare`](Self::needs_prepare), or the shared atlases moved glyphs since the
    /// cached instances were built.
    #[must_use]
    pub fn needs_prepare_with(&self, g: &GlyphCache) -> bool {
        self.needs_prepare() || self.epoch != g.epoch
    }

    /// Rebuilds damaged rows and the cursor and concatenates the frame's instances into
    /// `staging`. Returns `false` when nothing changed.
    pub fn prepare(&mut self, g: &mut GlyphCache) -> bool {
        let (Some(geo), Some(eff)) = (self.geo, self.eff) else {
            return false;
        };
        if self.epoch != g.epoch {
            // Another pane evicted atlas pages (or the cache was cleared) since this pane's
            // instances were built.
            self.invalidate_all();
        }
        if !self.needs_prepare() {
            self.stats.rows_rebuilt = 0;
            return false;
        }
        g.mask.begin_frame();
        g.color.begin_frame();
        for &l in &g.pinned.0 {
            g.mask.touch_layer(l);
        }
        for &l in &g.pinned.1 {
            g.color.touch_layer(l);
        }
        // Rows are concatenated again only when something other than the overlay changed.
        let mut rows_changed =
            self.any_dirty || self.globals_dirty || self.images_dirty || self.staging.is_empty();
        let old_box = self.overlay_box;
        let mut rebuilt = 0;
        self.stats.atlas_overflow = false;
        for pass in 0..MAX_BUILD_PASSES {
            for i in 0..self.rows.len() {
                if self.dirty[i] {
                    self.build_row(i, &geo, &eff, g);
                    self.dirty[i] = false;
                    rebuilt += 1;
                }
            }
            self.build_cursor(&geo, &eff, g);
            if g.mask.overflow || g.color.overflow {
                // More distinct glyphs than the atlas holds: another pass cannot converge.
                g.mask.overflow = false;
                g.color.overflow = false;
                g.mask.evicted = false;
                g.color.evicted = false;
                g.epoch += 1;
                self.stats.atlas_overflow = true;
                break;
            }
            // A page evicted while building may have held glyphs of rows kept from earlier
            // frames (or of other panes): rebuild everything until a pass evicts nothing.
            if !(g.mask.evicted || g.color.evicted) {
                break;
            }
            g.mask.evicted = false;
            g.color.evicted = false;
            g.epoch += 1;
            if pass + 1 == MAX_BUILD_PASSES {
                self.stats.atlas_overflow = true;
                break;
            }
            self.dirty.iter_mut().for_each(|d| *d = true);
        }
        self.any_dirty = false;
        self.cursor_dirty = false;
        self.images_dirty = false;
        // The renderer writes the pass A globals itself (compare and write).
        self.globals_dirty = false;
        self.epoch = g.epoch;
        rows_changed |= rebuilt > 0;
        self.mask_dirty |= rows_changed;
        self.concat(rows_changed);
        self.rows_changed = rows_changed;
        self.overlay_region = if rows_changed {
            None
        } else {
            union_box(old_box, self.overlay_box)
        };
        self.stats.rows_rebuilt = rebuilt;
        true
    }

    /// Where the text is, one byte per cell (docs/specs/ready-themes.md FR-RT-9): 255 on text
    /// and in gaps of up to [`MASK_GAP`] blanks, less in the cells around it, 0 far from it.
    pub(crate) fn text_mask(&self) -> Vec<u8> {
        let Some(geo) = self.geo else {
            return Vec::new();
        };
        let (cols, rows) = (geo.cols.max(1) as usize, geo.rows.max(1) as usize);
        let mut on = vec![false; cols * rows];
        for (row, line) in self.rows.iter().zip(on.chunks_exact_mut(cols)) {
            for (cell, on) in row.cells.iter().zip(line) {
                *on = cell.flags & flags::HIDDEN == 0
                    && ((cell.ch != ' ' && cell.ch != '\0')
                        || cell.flags & (flags::SPACER | flags::STRIKE | flags::ANY_UNDERLINE)
                            != 0);
            }
        }
        if let Some(p) = &self.preedit {
            let from = p.row as usize * cols + p.col as usize;
            // Double-width characters take two cells.
            let to = (from + 2 * p.text.chars().count()).min((p.row as usize + 1) * cols);
            if let Some(cells) = on.get_mut(from..to) {
                cells.fill(true);
            }
        }
        let mut flat = vec![0u8; cols * rows];
        for (line, out) in on.chunks_exact(cols).zip(flat.chunks_exact_mut(cols)) {
            spread_row(line, out);
        }
        let mut out = flat.clone();
        for y in 0..rows {
            for (dy, k) in [(1, MASK_NEAR), (2, MASK_FAR)] {
                for from in [y.checked_sub(dy), Some(y + dy).filter(|r| *r < rows)]
                    .into_iter()
                    .flatten()
                {
                    for x in 0..cols {
                        let v = (u32::from(flat[from * cols + x]) * k / 255) as u8;
                        let cell = &mut out[y * cols + x];
                        *cell = (*cell).max(v);
                    }
                }
            }
        }
        out
    }

    /// Concatenates the rows' instances into `staging` (only when `rows` changed) and the
    /// overlay's into `overlay`.
    fn concat(&mut self, rows: bool) {
        if rows {
            let mut n = [0usize; 4];
            for (k, total) in n.iter_mut().enumerate() {
                *total = self.cache.iter().map(|r| r.part(k).len()).sum::<usize>();
            }
            self.staging.clear();
            self.staging.reserve(n.iter().sum());
            for k in 0..4 {
                for r in &self.cache {
                    self.staging.extend_from_slice(r.part(k));
                }
            }
            let [a, b, c, d] = n.map(|w| (w / INSTANCE_WORDS) as u32);
            self.ranges = [0..a, a..a + b, a + b..a + b + c, a + b + c..a + b + c + d];
            self.rows_instances = a + b + c + d;
        }
        let mut n = [0usize; 4];
        self.overlay.clear();
        for (k, total) in n.iter_mut().enumerate() {
            let part = self.cursor_out.part(k);
            *total = part.len();
            self.overlay.extend_from_slice(part);
        }
        let [a, b, c, d] = n.map(|w| (w / INSTANCE_WORDS) as u32);
        self.overlay_ranges = [0..a, a..a + b, a + b..a + b + c, a + b + c..a + b + c + d];
        self.stats.instances = self.rows_instances + a + b + c + d;
    }

    /// Pixel box of every instance of the overlay, grown by the ink model's jitter and
    /// rotation (pass A moves a non-exempt glyph by up to a few pixels).
    fn compute_overlay_box(&mut self, eff: &EffectiveLook) {
        let style = eff.style.params();
        let rot = style.rotation_deg.to_radians().abs().sin();
        let shift = style.offset_x.abs().max(style.offset_y.abs());
        let mut b: Option<[f32; 4]> = None;
        for k in 0..4 {
            let (insts, _) = self.cursor_out.part(k).as_chunks::<INSTANCE_WORDS>();
            for inst in insts {
                let [x, y, w, h] = [0, 1, 2, 3].map(|i| f32::from_bits(inst[i]));
                let flags_ = inst[13];
                let g = if flags_ & (FLAG_EXEMPT | FLAG_PLAIN) == 0 {
                    // Rotation about the centre moves a corner by half the diagonal times
                    // sin(angle); plus the jitter offset and a pixel of edge.
                    0.5 * w.hypot(h) * rot + shift + 2.0
                } else {
                    1.0
                };
                b = union_box(b, Some([x - g, y - g, x + w + g, y + h + g]));
            }
        }
        self.overlay_box = b;
    }

    fn build_row(&mut self, i: usize, geo: &Geometry, eff: &EffectiveLook, g: &mut GlyphCache) {
        let row = std::mem::take(&mut self.rows[i]);
        let mut out_row = std::mem::take(&mut self.cache[i]);
        out_row.wash.clear();
        out_row.ink.clear();
        out_row.knock.clear();
        out_row.over.clear();
        {
            let mut out = Out {
                wash: &mut out_row.wash,
                ink: &mut out_row.ink,
                knock: &mut out_row.knock,
                over: &mut out_row.over,
            };
            let y = geo.grid_y + i as f32 * geo.cell_h;
            let lig = if g.text.ligatures() {
                Self::ligature_cells(&row, geo.cols as usize, g)
            } else {
                Vec::new()
            };
            for (col, cell) in row.cells.iter().enumerate().take(geo.cols as usize) {
                let shaped = lig.get(col).and_then(Option::as_ref);
                self.build_cell(&row, cell, col as u32, y, geo, eff, g, shaped, &mut out);
            }
        }
        self.rows[i] = row;
        self.cache[i] = out_row;
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "one cell: washes, reverse block, glyphs, five underline styles, strike"
    )]
    fn build_cell(
        &mut self,
        row: &GridRow,
        cell: &GridCell,
        col: u32,
        y: f32,
        geo: &Geometry,
        eff: &EffectiveLook,
        g: &mut GlyphCache,
        shaped: Option<&Shaped>,
        out: &mut Out<'_>,
    ) {
        let m = g.text.metrics();
        let x = geo.grid_x + col as f32 * geo.cell_w;
        let centre = [x + geo.cell_w * 0.5, y + geo.cell_h * 0.5];
        let cell_rect = [x, y, geo.cell_w, geo.cell_h];
        let colors = map_cell(cell.fg, cell.bg, self.mode, eff.inks());
        let fg = colors.fg;
        if let Some(bg) = colors.bg {
            out.push(
                Layer::Wash,
                cell_rect,
                [0.0; 4],
                [bg[0], bg[1], bg[2], 1.0],
                0,
                FLAG_SOLID | FLAG_PLAIN,
                centre,
            );
        }
        let f = cell.flags;
        if f & flags::SPACER != 0 || f & flags::HIDDEN != 0 {
            return;
        }
        let wide = f & flags::WIDE != 0;
        let width = geo.cell_w * if wide { 2.0 } else { 1.0 };
        let seed = row.seed(col as usize);
        let ink_flags = ink_flags_of(cell);
        let reverse = f & flags::REVERSE != 0;
        if reverse {
            // Solid ink block; the glyph is knocked out to paper (SPEC 3.4, 3.8).
            out.push(
                Layer::Ink,
                [x, y, width, geo.cell_h],
                [0.0; 4],
                [fg[0], fg[1], fg[2], 1.0],
                seed,
                ink_flags | FLAG_SOLID | FLAG_EXEMPT,
                centre,
            );
        }
        let zw = row.zerowidth_of(cell);
        if cell.ch != ' ' || !zw.is_empty() {
            let target = if reverse { Layer::Knock } else { Layer::Ink };
            Self::emit_glyphs(
                g, cell, zw, shaped, x, y, fg, seed, ink_flags, eff, target, out,
            );
        }
        if f & (flags::ANY_UNDERLINE | flags::STRIKE) == 0 {
            return;
        }
        let ucol = cell
            .underline
            .map_or(fg, |c| map_fg(c, self.mode, eff.inks()));
        let ucol = [ucol[0], ucol[1], ucol[2], 1.0];
        let stroke = (geo.cell_h * 0.06).round().max(1.0);
        let uy = (y + m.baseline + m.descent * 0.35).round();
        let solid = ink_flags | FLAG_SOLID | FLAG_EXEMPT;
        // On a reversed cell the strokes are knocked out of the ink block like the glyph,
        // otherwise they would vanish into it (screen reverse video, SGR 7).
        let stroke_layer = if reverse { Layer::Knock } else { Layer::Ink };
        if f & flags::UNDERLINE != 0 {
            out.push(
                stroke_layer,
                [x, uy, width, stroke],
                [0.0; 4],
                ucol,
                seed ^ 0x55,
                solid,
                centre,
            );
        }
        if f & flags::DOUBLE_UNDERLINE != 0 {
            let top = (uy - stroke).min(y + geo.cell_h - 3.0 * stroke);
            for yy in [top, top + 2.0 * stroke] {
                out.push(
                    stroke_layer,
                    [x, yy, width, stroke],
                    [0.0; 4],
                    ucol,
                    seed ^ 0x56,
                    solid,
                    centre,
                );
            }
        }
        for (bit, kind) in [
            (flags::CURLY_UNDERLINE, boxdraw::UNDERLINE_CURLY),
            (flags::DOTTED_UNDERLINE, boxdraw::UNDERLINE_DOTTED),
            (flags::DASHED_UNDERLINE, boxdraw::UNDERLINE_DASHED),
        ] {
            if f & bit == 0 {
                continue;
            }
            let t = stroke as u32;
            let cell_w = geo.cell_w as u32;
            let Some(e) = g.mask_glyph(GlyphKey::Underline(kind), || {
                boxdraw::underline(kind, cell_w, t)
            }) else {
                continue;
            };
            for k in 0..if wide { 2 } else { 1 } {
                let ax = x + k as f32 * geo.cell_w;
                out.push(
                    stroke_layer,
                    [
                        ax + e.left as f32,
                        uy + e.top as f32,
                        e.w as f32,
                        e.h as f32,
                    ],
                    uv(&e),
                    ucol,
                    seed ^ 0x57,
                    ink_flags | FLAG_EXEMPT | (e.layer << LAYER_SHIFT),
                    centre,
                );
            }
        }
        if f & flags::STRIKE != 0 {
            let sy = (y + m.baseline - m.size_px * 0.28).round();
            out.push(
                stroke_layer,
                [x, sy, width, stroke],
                [0.0; 4],
                [fg[0], fg[1], fg[2], 1.0],
                seed ^ 0xAA,
                solid,
                centre,
            );
        }
    }

    /// Emits the glyph instances of one cell (procedural or shaped) with anchor at the cell.
    #[allow(clippy::too_many_arguments, reason = "cell context")]
    fn emit_glyphs(
        g: &mut GlyphCache,
        cell: &GridCell,
        zw: &[char],
        shaped: Option<&Shaped>,
        x: f32,
        y: f32,
        fg: Rgb,
        seed: u32,
        ink_flags: u32,
        eff: &EffectiveLook,
        target: Layer,
        out: &mut Out<'_>,
    ) {
        let m = g.text.metrics();
        let centre = [x + m.cell_w as f32 * 0.5, y + m.cell_h as f32 * 0.5];
        let col = [fg[0], fg[1], fg[2], 1.0];
        if zw.is_empty() && boxdraw::is_procedural(cell.ch) {
            let (ch, w, h) = (cell.ch, m.cell_w, m.cell_h);
            if let Some(e) = g.mask_glyph(GlyphKey::Procedural(ch), || boxdraw::rasterize(ch, w, h))
            {
                out.push(
                    target,
                    [x + e.left as f32, y + e.top as f32, e.w as f32, e.h as f32],
                    uv(&e),
                    col,
                    seed,
                    ink_flags | FLAG_EXEMPT | (e.layer << LAYER_SHIFT),
                    centre,
                );
            }
            return;
        }
        let f = cell.flags;
        let shaped = match shaped {
            Some(s) => s.clone(),
            None => g.text.shape_cell(
                cell.ch,
                zw,
                f & flags::BOLD != 0,
                f & flags::ITALIC != 0,
                f & flags::WIDE != 0,
            ),
        };
        // Geometry-critical glyphs drawn from fonts (Powerline) carry no bleed (SPEC 3.5).
        let style = if boxdraw::is_geometry_critical(cell.ch) {
            InkStyle::Clean
        } else {
            eff.style
        };
        let bleed = style.params().bleed_px;
        // `ink.lit_clean`: sharp glyphs with the blur's border; pass A blurs by the light.
        let pad_only = eff.lit_clean;
        for pg in shaped.iter() {
            let (ix, sub) = TextSystem::subpixel(pg.x);
            let raster = g.text.raster_key(pg, sub);
            let key = GlyphKey::Font {
                raster,
                style: style.index() | if pad_only { LIT_CLEAN_KEY } else { 0 },
            };
            let (entry, color) = if let Some(e) = g.mask.get(&key) {
                (e, false)
            } else if let Some(e) = g.color.get(&key) {
                (e, true)
            } else {
                match g.text.rasterize(&raster, bleed, pad_only) {
                    Some(img) if img.color => {
                        // Colour glyphs carry no bleed; one copy per raster key.
                        (g.color.insert(key, img.bitmap), true)
                    }
                    Some(img) => (g.mask.insert(key, img.bitmap), false),
                    None => {
                        g.mask.insert_blank(key);
                        (None, false)
                    }
                }
            };
            let Some(e) = entry else { continue };
            let ax = x + ix as f32;
            let ay = y + m.baseline + pg.y.round();
            let mut fl = ink_flags | (e.layer << LAYER_SHIFT);
            let mut c = col;
            if color {
                // Colour emoji: no ink perturbation except density (SPEC 3.7).
                fl |= FLAG_COLOR | FLAG_EXEMPT;
                c = [1.0; 4];
            }
            out.push(
                target,
                [
                    ax + e.left as f32,
                    ay + e.top as f32,
                    e.w as f32,
                    e.h as f32,
                ],
                uv(&e),
                c,
                seed,
                fl,
                centre,
            );
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one overlay list: selection, marks, gutter, preedit, cursor"
    )]
    fn build_cursor(&mut self, geo: &Geometry, eff: &EffectiveLook, g: &mut GlyphCache) {
        let mut cur = std::mem::take(&mut self.cursor_out);
        cur.wash.clear();
        cur.ink.clear();
        cur.knock.clear();
        cur.over.clear();
        let hl = hex(if eff.night {
            NIGHT_SELECTION
        } else {
            SELECTION
        });
        // Search matches #E8B45A at 30% (focused 60%, capped at the wash strength 55%) with a
        // 1 px ink outline on the focused one; hovered link: 1 px ink underline (SPEC 3.9,
        // FR-LNK-1).
        let ink = eff.default_ink();
        let t = geo.scale.round().max(1.0);
        for m in &self.marks {
            if m.row >= geo.rows || m.c0 > m.c1 {
                continue;
            }
            let c1 = m.c1.min(geo.cols.saturating_sub(1));
            let x = geo.grid_x + m.c0 as f32 * geo.cell_w;
            let y = geo.grid_y + m.row as f32 * geo.cell_h;
            let w = (c1 + 1 - m.c0) as f32 * geo.cell_w;
            let h = geo.cell_h;
            let centre = [x + w * 0.5, y + h * 0.5];
            let mut out = Out {
                wash: &mut cur.wash,
                ink: &mut cur.ink,
                knock: &mut cur.knock,
                over: &mut cur.over,
            };
            let solid = FLAG_SOLID | FLAG_PLAIN;
            let ink_col = [ink[0], ink[1], ink[2], 1.0];
            match m.kind {
                MarkKind::Match | MarkKind::FocusedMatch => {
                    let a = if m.kind == MarkKind::Match {
                        0.30
                    } else {
                        0.60
                    };
                    let col = [hl[0], hl[1], hl[2], (a / 0.55f32).min(1.0)];
                    out.push(Layer::Wash, [x, y, w, h], [0.0; 4], col, 0, solid, centre);
                    if m.kind == MarkKind::FocusedMatch {
                        for r in [
                            [x, y, w, t],
                            [x, y + h - t, w, t],
                            [x, y, t, h],
                            [x + w - t, y, t, h],
                        ] {
                            out.push(Layer::Ink, r, [0.0; 4], ink_col, 1, solid, centre);
                        }
                    }
                }
                MarkKind::Link => {
                    let r = [x, y + h - 2.0 * t, w, t];
                    out.push(Layer::Ink, r, [0.0; 4], ink_col, 1, solid, centre);
                }
            }
        }
        let mut out = Out {
            wash: &mut cur.wash,
            ink: &mut cur.ink,
            knock: &mut cur.knock,
            over: &mut cur.over,
        };
        self.gutter_marks(geo, ink, &mut out);
        if let Some(p) = self.preedit.clone() {
            let mut out = Out {
                wash: &mut cur.wash,
                ink: &mut cur.ink,
                knock: &mut cur.knock,
                over: &mut cur.over,
            };
            Self::preedit_instances(&p, geo, eff, hl, g, &mut out);
        }
        if let Some(c) = self.cursor
            && c.col < geo.cols
            && c.row < geo.rows
        {
            let mut out = Out {
                wash: &mut cur.wash,
                ink: &mut cur.ink,
                knock: &mut cur.knock,
                over: &mut cur.over,
            };
            self.cursor_instances(c, geo, eff, g, &mut out);
        }
        // Selection (SPEC 3.9, D338): the highlighter colour and its 38% mix come from the
        // pass B uniform (`selection_rgb`); here each span is only marked in the wash layer: an
        // additive `SELECTION_MARK` on red with alpha 0, so the washes under it (cell
        // backgrounds) are kept. Pushed last, so no later wash scales the mark. Pass B draws
        // the highlighter where it finds the mark, moved lighter or darker (hue kept) until it
        // reads against the paper there; the text keeps its ink.
        for &(row, c0, c1) in &self.selection {
            if row >= geo.rows || c0 > c1 {
                continue;
            }
            let c1 = c1.min(geo.cols.saturating_sub(1));
            let x = geo.grid_x + c0 as f32 * geo.cell_w;
            let y = geo.grid_y + row as f32 * geo.cell_h;
            let w = (c1 + 1 - c0) as f32 * geo.cell_w;
            cur.wash.extend(
                [x, y, w, geo.cell_h]
                    .iter()
                    .chain(&[0.0; 4])
                    .chain(&[SELECTION_MARK, 0.0, 0.0, 0.0])
                    .map(|v| v.to_bits()),
            );
            cur.wash.extend([
                0,
                FLAG_SOLID | FLAG_PLAIN | FLAG_MARK,
                (x + w * 0.5).to_bits(),
                (y + geo.cell_h * 0.5).to_bits(),
            ]);
        }
        self.cursor_out = cur;
        self.compute_overlay_box(eff);
    }

    /// Gutter marks (FR-SH-2): a 3 pt wide ink bar, 60% of the row tall, centred in the left
    /// padding; red ink for a failed command. Its column clamps to 0 in pass B, so it is lit
    /// and glows like the row's first cell.
    fn gutter_marks(&self, geo: &Geometry, ink: Rgb, out: &mut Out<'_>) {
        let w = (GUTTER_MARK_PT * geo.scale).round().max(1.0);
        let h = (geo.cell_h * GUTTER_MARK_HEIGHT).round();
        let x = (geo.sheet.x0 + (geo.grid_x - geo.sheet.x0 - w) * 0.5).round();
        let red = hex(RED_INK);
        for m in &self.prompt_marks {
            if m.row >= geo.rows {
                continue;
            }
            let y = (geo.grid_y + m.row as f32 * geo.cell_h + (geo.cell_h - h) * 0.5).round();
            let c = if m.failed { red } else { ink };
            out.push(
                Layer::Ink,
                [x, y, w, h],
                [0.0; 4],
                [c[0], c[1], c[2], 1.0],
                1,
                FLAG_SOLID | FLAG_PLAIN,
                [x + w * 0.5, y + h * 0.5],
            );
        }
    }

    /// The IME composition: a highlighter wash, the ink under it knocked out, the characters
    /// on top and an underline (2 px under the selected segment, 1 px elsewhere; SPEC 4.4).
    fn preedit_instances(
        p: &Preedit,
        geo: &Geometry,
        eff: &EffectiveLook,
        hl: Rgb,
        g: &mut GlyphCache,
        out: &mut Out<'_>,
    ) {
        if p.row >= geo.rows {
            return;
        }
        let ink = eff.default_ink();
        let m = g.text.metrics();
        let y = geo.grid_y + p.row as f32 * geo.cell_h;
        let t = geo.scale.round().max(1.0);
        let solid = FLAG_SOLID | FLAG_PLAIN;
        let (clusters, start_col) = preedit_layout(&p.text, p.col, geo.cols);
        let mut col = start_col;
        for (ch, zw, i, cells) in clusters {
            let wide = cells == 2;
            if col + cells > geo.cols {
                break;
            }
            let x = geo.grid_x + col as f32 * geo.cell_w;
            let w = cells as f32 * geo.cell_w;
            let centre = [x + w * 0.5, y + geo.cell_h * 0.5];
            let chosen = p.selected.is_some_and(|(a, b)| (a..b).contains(&i));
            let a = if chosen { 0.60 } else { 0.30 };
            // Knockout first (drawn after the ink), then the wash and the new glyph.
            out.push(
                Layer::Knock,
                [x, y, w, geo.cell_h],
                [0.0; 4],
                [1.0; 4],
                0,
                solid,
                centre,
            );
            out.push(
                Layer::Wash,
                [x, y, w, geo.cell_h],
                [0.0; 4],
                [hl[0], hl[1], hl[2], (a / 0.55f32).min(1.0)],
                0,
                solid,
                centre,
            );
            if ch != ' ' || !zw.is_empty() {
                let cell = GridCell {
                    ch,
                    flags: if wide { flags::WIDE } else { 0 },
                    ..GridCell::default()
                };
                let seed = 0x1ee7 ^ (start_col + i as u32);
                Self::emit_glyphs(
                    g,
                    &cell,
                    &zw,
                    None,
                    x,
                    y,
                    ink,
                    seed,
                    0,
                    eff,
                    Layer::Over,
                    out,
                );
            }
            let th = if chosen { 2.0 * t } else { t };
            let uy = (y + m.baseline + m.descent * 0.35).round();
            out.push(
                Layer::Over,
                [x, uy, w, th],
                [0.0; 4],
                [ink[0], ink[1], ink[2], 1.0],
                1,
                solid | FLAG_EXEMPT,
                centre,
            );
            col += cells;
        }
    }

    /// `font.ligatures`: per cell the glyphs of runs of symbol cells shaped together
    /// ([`TextSystem::shape_run`]); `None` where the cell draws as usual.
    fn ligature_cells(row: &GridRow, cols: usize, g: &mut GlyphCache) -> Vec<Option<Shaped>> {
        let mut out: Vec<Option<Shaped>> = vec![None; cols];
        let style = |c: &GridCell| c.flags & (flags::BOLD | flags::ITALIC);
        let ok = |c: &GridCell| {
            c.zw_len == 0
                && c.flags & (flags::WIDE | flags::SPACER | flags::HIDDEN) == 0
                && is_ligature_char(c.ch)
        };
        let cells = &row.cells[..cols.min(row.cells.len())];
        let mut i = 0;
        while i < cells.len() {
            if !ok(&cells[i]) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < cells.len() && ok(&cells[j]) && style(&cells[j]) == style(&cells[i]) {
                j += 1;
            }
            if j - i >= 2 {
                let chars: Vec<char> = cells[i..j].iter().map(|c| c.ch).collect();
                let f = cells[i].flags;
                if let Some(v) =
                    g.text
                        .shape_run(&chars, f & flags::BOLD != 0, f & flags::ITALIC != 0)
                {
                    for (k, sh) in v.into_iter().enumerate() {
                        out[i + k] = Some(sh);
                    }
                }
            }
            i = j;
        }
        out
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one match over the five cursor shapes plus the hollow outline"
    )]
    fn cursor_instances(
        &mut self,
        c: GridCursor,
        geo: &Geometry,
        eff: &EffectiveLook,
        g: &mut GlyphCache,
        out: &mut Out<'_>,
    ) {
        let x = geo.grid_x + c.col as f32 * geo.cell_w;
        let y = geo.grid_y + c.row as f32 * geo.cell_h;
        let w = geo.cell_w
            * if c.wide && c.col + 1 < geo.cols {
                2.0
            } else {
                1.0
            };
        let h = geo.cell_h;
        let centre = [x + w * 0.5, y + h * 0.5];
        let ink = self.cursor_colour.unwrap_or_else(|| eff.default_ink());
        let col = [ink[0], ink[1], ink[2], 1.0];
        let solid = FLAG_SOLID | FLAG_PLAIN;
        let bar = (geo.cell_w * 0.14).round().max(1.0);
        let under = self
            .rows
            .get(c.row as usize)
            .and_then(|r| r.cells.get(c.col as usize))
            .copied();
        // On a reversed cell (SGR 7 or screen reverse video) the cell is already solid ink:
        // the cursor is drawn inverted, as paper, so it stays visible.
        let reversed = under.is_some_and(|cell| cell.flags & flags::REVERSE != 0);
        let shape_layer = if reversed { Layer::Knock } else { Layer::Ink };
        if !c.focused {
            // Hollow outline (SPEC 3.8).
            let t = geo.scale.round().max(1.0);
            for rect in [
                [x, y, w, t],
                [x, y + h - t, w, t],
                [x, y, t, h],
                [x + w - t, y, t, h],
            ] {
                out.push(shape_layer, rect, [0.0; 4], col, 1, solid, centre);
            }
            return;
        }
        match c.style {
            CursorStyle::Block => {
                out.push(shape_layer, [x, y, w, h], [0.0; 4], col, 1, solid, centre);
                // The glyph under a block cursor is drawn in paper colour (SPEC 3.8); on a
                // reversed cell the block is paper and the glyph ink, drawn after knockouts.
                let glyph_layer = if reversed { Layer::Over } else { Layer::Knock };
                if let Some(row) = self.rows.get(c.row as usize).cloned()
                    && let Some(cell) = row.cells.get(c.col as usize)
                {
                    let zw = row.zerowidth_of(cell);
                    let hidden = cell.flags & (flags::HIDDEN | flags::SPACER) != 0;
                    if !hidden && (cell.ch != ' ' || !zw.is_empty()) {
                        let fg = map_cell(cell.fg, cell.bg, self.mode, eff.inks()).fg;
                        let seed = row.seed(c.col as usize);
                        Self::emit_glyphs(
                            g,
                            cell,
                            zw,
                            None,
                            x,
                            y,
                            fg,
                            seed,
                            0,
                            eff,
                            glyph_layer,
                            out,
                        );
                    }
                }
            }
            CursorStyle::Underline => {
                out.push(
                    shape_layer,
                    [x, y + h - bar, w, bar],
                    [0.0; 4],
                    col,
                    1,
                    solid,
                    centre,
                );
            }
            CursorStyle::Bar => {
                out.push(shape_layer, [x, y, bar, h], [0.0; 4], col, 1, solid, centre);
            }
            CursorStyle::IBeam => {
                let m = g.text.metrics();
                let (cw, ch, fs) = (m.cell_w, m.cell_h, m.size_px);
                if let Some(e) = g.mask_glyph(GlyphKey::IBeamCursor, || {
                    Some(boxdraw::ibeam_cursor(cw, ch, fs))
                }) {
                    out.push(
                        Layer::Ink,
                        [x + e.left as f32, y + e.top as f32, e.w as f32, e.h as f32],
                        uv(&e),
                        col,
                        1,
                        FLAG_EXEMPT | FLAG_PLAIN | (e.layer << LAYER_SHIFT),
                        centre,
                    );
                }
            }
            CursorStyle::Guide => {
                let m = g.text.metrics();
                let (cw, ch, base, scale) = (m.cell_w, m.cell_h, m.baseline, m.scale);
                if let Some(e) = g.mask_glyph(GlyphKey::GuideCursor, || {
                    Some(boxdraw::guide_cursor(cw, ch, base, scale))
                }) {
                    out.push(
                        Layer::Ink,
                        [x + e.left as f32, y + e.top as f32, e.w as f32, e.h as f32],
                        uv(&e),
                        col,
                        1,
                        FLAG_EXEMPT | FLAG_PLAIN | (e.layer << LAYER_SHIFT),
                        centre,
                    );
                }
            }
        }
    }
}

/// Ink flags of a cell's glyph (geometry-critical, bold, faint).
fn ink_flags_of(cell: &GridCell) -> u32 {
    let mut ink_flags = 0;
    if boxdraw::is_geometry_critical(cell.ch) {
        ink_flags |= FLAG_EXEMPT;
    }
    if cell.flags & flags::BOLD != 0 {
        ink_flags |= FLAG_BOLD;
    }
    if cell.flags & flags::FAINT != 0 {
        ink_flags |= FLAG_FAINT;
    }
    ink_flags
}

/// One glyph quad of a falling glyph (FR-FX-4): the pass A instance of its cell with the
/// rectangle and the cell centre taken relative to the centre of the glyph's box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FallQuad {
    /// `x y w h` in px, relative to the box centre.
    pub rect: [f32; 4],
    /// Atlas texels `u0 v0 u1 v1`.
    pub uv: [f32; 4],
    /// Linear colour and alpha.
    pub col: [f32; 4],
    /// Ink seed (absolute line id and column, SPEC 3.5).
    pub seed: u32,
    /// Instance flags (low 16 bits flags, atlas layer in bits 16..24).
    pub flags: u32,
    /// Cell centre relative to the box centre (the pivot of the ink rotation).
    pub centre: [f32; 2],
}

/// The ink quads of one cell for the fall layer: exactly the glyph instances pass A builds for
/// the cell (same atlas keys, flags, seed and colour), so the glyph at `t = 0` is the glyph of
/// the cell. `cell.fg` / `cell.bg` are the effective colours (the caller resolved reverse
/// video); washes, underlines and the cursor are not part of it.
pub(crate) fn fall_quads(
    g: &mut GlyphCache,
    cell: &GridCell,
    zw: &[char],
    line_id: u64,
    col: u32,
    mode: ColorMode,
    eff: &EffectiveLook,
) -> Vec<FallQuad> {
    let m = g.text.metrics();
    let box_w = m.cell_w as f32
        * if cell.flags & flags::WIDE != 0 {
            2.0
        } else {
            1.0
        };
    let (bx, by) = (box_w * 0.5, m.cell_h as f32 * 0.5);
    let fg = map_cell(cell.fg, cell.bg, mode, eff.inks()).fg;
    let seed = crate::model::seed::cell_seed(line_id, col, cell.ch as u32, u32::from(cell.flags));
    let (mut wash, mut ink, mut knock, mut over) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut out = Out {
        wash: &mut wash,
        ink: &mut ink,
        knock: &mut knock,
        over: &mut over,
    };
    Content::emit_glyphs(
        g,
        cell,
        zw,
        None,
        0.0,
        0.0,
        fg,
        seed,
        ink_flags_of(cell),
        eff,
        Layer::Ink,
        &mut out,
    );
    ink.as_chunks::<INSTANCE_WORDS>()
        .0
        .iter()
        .map(|w| {
            let f = |i: usize| f32::from_bits(w[i]);
            FallQuad {
                rect: [f(0) - bx, f(1) - by, f(2), f(3)],
                uv: [f(4), f(5), f(6), f(7)],
                col: [f(8), f(9), f(10), f(11)],
                seed: w[12],
                flags: w[13],
                centre: [f(14) - bx, f(15) - by],
            }
        })
        .collect()
}

/// Smallest box holding both (either may be absent).
fn union_box(a: Option<[f32; 4]>, b: Option<[f32; 4]>) -> Option<[f32; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        (a, b) => a.or(b),
    }
}

/// Characters that take part in programming ligatures (ASCII symbols).
fn is_ligature_char(ch: char) -> bool {
    "-<>=!/*+|&:.~#$%^?@\\_;".contains(ch)
}

/// Zero-width characters that attach to the previous character: combining marks,
/// variation selectors, ZWJ and the zero-width space.
fn is_zero_width(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200D
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xE0100..=0xE01EF
    )
}

/// Double-width characters (East Asian wide and fullwidth ranges, emoji presentation): two
/// cells.
#[must_use]
pub fn is_wide(ch: char) -> bool {
    matches!(
        ch as u32,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    )
}

fn uv(e: &AtlasEntry) -> [f32; 4] {
    [
        e.x as f32,
        e.y as f32,
        (e.x + e.w) as f32,
        (e.y + e.h) as f32,
    ]
}

/// Cluster of a composition: base character, its zero-width followers, index of the base in
/// characters and its width in cells.
type PreeditCluster = (char, Vec<char>, usize, u32);

/// Splits a composition into clusters (a base character with its combining marks, variation
/// selectors and ZWJ joined characters take the width of the base: one or two cells) and
/// returns them with the first column. At the right edge the composition shifts left instead
/// of being cut off; one longer than the row starts at column 0 and is cut at the edge.
fn preedit_layout(text: &str, col: u32, cols: u32) -> (Vec<PreeditCluster>, u32) {
    let mut clusters: Vec<PreeditCluster> = Vec::new();
    let mut join = false;
    for (i, ch) in text.chars().enumerate() {
        if let Some(last) = clusters.last_mut()
            && (join || is_zero_width(ch))
        {
            last.1.push(ch);
            join = ch == '\u{200D}';
            continue;
        }
        join = false;
        clusters.push((ch, Vec::new(), i, if is_wide(ch) { 2 } else { 1 }));
    }
    let total: u32 = clusters.iter().map(|c| c.3).sum();
    let start = if col.saturating_add(total) > cols {
        cols.saturating_sub(total)
    } else {
        col
    };
    (clusters, start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::look::Look;
    use crate::text::bundled_family;

    /// Every glyph instance must point at an atlas entry that still holds its glyph.
    fn glyph_layers_valid(c: &mut Content, g: &mut GlyphCache) -> bool {
        let rows: Vec<GridRow> = (0..c.rows.len())
            .filter_map(|i| c.row(i).cloned())
            .collect();
        rows.iter().flat_map(|r| r.cells.iter()).all(|cell| {
            let key = GlyphKey::Procedural(cell.ch);
            cell.ch == ' ' || g.mask.get(&key).is_some_and(|e| e.is_some())
        })
    }

    fn content(pages: u32) -> (Content, GlyphCache, Geometry, EffectiveLook) {
        let text = TextSystem::with_chain(&bundled_family(), None, 15.0, 1.0).unwrap();
        let m = text.metrics();
        // Pages of 64 texels hold 2 procedural cell glyphs (9 x 19 px + padding) per shelf row.
        let g = GlyphCache::with_atlases(
            text,
            Atlas::with_size(1, 64, pages),
            Atlas::with_size(4, 64, 1),
        );
        let c = Content::new();
        let geo = Geometry::fit(400, 200, 1.0, m.cell_w, m.cell_h);
        let eff = Look {
            plain: true,
            ..Look::default()
        }
        .effective();
        (c, g, geo, eff)
    }

    fn fill(c: &mut Content, geo: &Geometry, first: u32, n: u32) {
        for r in 0..geo.rows as usize {
            let row = c.row_mut(r).unwrap();
            row.reset(geo.cols as usize, r as u64);
        }
        let row = c.row_mut(0).unwrap();
        for i in 0..n {
            row.cells[i as usize].ch = char::from_u32(0x2500 + first + i).unwrap();
        }
    }

    #[test]
    fn eviction_rebuilds_until_every_instance_is_valid() {
        let (mut c, mut g, geo, eff) = content(4);
        c.set_layout(&geo);
        c.set_look(&eff, ColorMode::Ink);
        let per_page = {
            fill(&mut c, &geo, 0, 1);
            c.prepare(&mut g);
            // Count how many cell glyphs fit one page.
            let mut a = Atlas::with_size(1, 64, 1);
            let m = g.metrics();
            let mut n = 0;
            while a
                .insert(
                    GlyphKey::Procedural(char::from_u32(0x2500 + n).unwrap()),
                    crate::boxdraw::rasterize('\u{2588}', m.cell_w, m.cell_h).unwrap(),
                )
                .is_some_and(|e| e.layer == 0)
                && !a.evicted
            {
                n += 1;
            }
            n
        };
        assert!(per_page >= 1);
        let capacity = per_page * 4;
        // Frame 1 fills every page; frame 2 uses as many new glyphs as fit without overflow,
        // which forces evictions of frame 1's pages while row 0 keeps changing.
        fill(&mut c, &geo, 0, capacity);
        c.prepare(&mut g);
        assert!(!c.stats().atlas_overflow);
        fill(&mut c, &geo, 0x50, capacity - per_page);
        c.prepare(&mut g);
        assert!(!c.stats().atlas_overflow);
        assert!(glyph_layers_valid(&mut c, &mut g));
    }

    fn range_len(c: &Content, k: usize) -> u32 {
        c.ranges[k].end - c.ranges[k].start + c.overlay_ranges[k].end - c.overlay_ranges[k].start
    }

    fn one_cell(flags_: u16, cursor: Option<CursorStyle>) -> (Content, GlyphCache) {
        let (mut c, mut g, geo, eff) = content(4);
        c.set_layout(&geo);
        c.set_look(&eff, ColorMode::Ink);
        for r in 0..geo.rows as usize {
            c.row_mut(r).unwrap().reset(geo.cols as usize, r as u64);
        }
        let row = c.row_mut(0).unwrap();
        row.cells[0].ch = 'A';
        row.cells[0].flags = flags_;
        c.set_cursor(cursor.map(|style| GridCursor {
            col: 0,
            row: 0,
            style,
            wide: false,
            focused: true,
        }));
        c.prepare(&mut g);
        (c, g)
    }

    #[test]
    fn underline_on_a_reversed_cell_is_knocked_out_not_lost_in_the_block() {
        // Normal: glyph + underline in ink, nothing knocked out.
        let (c, _g) = one_cell(flags::UNDERLINE, None);
        assert_eq!((range_len(&c, 1), range_len(&c, 2)), (2, 0));
        // Reversed (screen reverse video XOR): block in ink; glyph and underline knocked out.
        let (c, _g) = one_cell(flags::UNDERLINE | flags::REVERSE, None);
        assert_eq!((range_len(&c, 1), range_len(&c, 2)), (1, 2));
        let (c, _g) = one_cell(
            flags::STRIKE | flags::DOUBLE_UNDERLINE | flags::REVERSE,
            None,
        );
        assert_eq!((range_len(&c, 1), range_len(&c, 2)), (1, 4));
    }

    #[test]
    fn cursor_on_a_reversed_cell_is_drawn_inverted() {
        // Normal cell: ink block + glyph knocked out.
        let (c, _g) = one_cell(0, Some(CursorStyle::Block));
        assert_eq!(
            (range_len(&c, 1), range_len(&c, 2), range_len(&c, 3)),
            (2, 1, 0)
        );
        // Reversed cell: cell block in ink, cursor block knocked out, glyph in ink over it.
        let (c, _g) = one_cell(flags::REVERSE, Some(CursorStyle::Block));
        assert_eq!(
            (range_len(&c, 1), range_len(&c, 2), range_len(&c, 3)),
            (1, 2, 1)
        );
        for style in [CursorStyle::Bar, CursorStyle::Underline] {
            let (c, _g) = one_cell(flags::REVERSE, Some(style));
            assert_eq!((range_len(&c, 1), range_len(&c, 2)), (1, 2), "{style:?}");
        }
    }

    #[test]
    fn blink_phase_rebuilds_the_cursor_overlay_only() {
        // A blink phase sets the cursor to `None` and back: no row is rebuilt, only the
        // overlay's instances come and go (SPEC 5.6, docs/PERF.md "Cursor blink").
        let guide = Some(GridCursor {
            col: 0,
            row: 0,
            style: CursorStyle::Guide,
            wide: false,
            focused: true,
        });
        let (mut c, mut g) = one_cell(0, guide.map(|g| g.style));
        let on = c.stats().instances;
        c.set_cursor(None);
        assert!(c.needs_prepare());
        assert!(c.prepare(&mut g));
        assert_eq!(c.stats().rows_rebuilt, 0);
        assert_eq!(c.stats().instances, on - 1, "the I-beam is one instance");
        // D132: the rows' instances are not rewritten; the old cursor's box is repainted.
        assert!(!c.rows_changed && c.overlay_region.is_some());
        assert_eq!(c.overlay.len(), 0);
        c.set_cursor(guide);
        assert!(c.prepare(&mut g));
        assert!(!c.rows_changed && c.overlay_region.is_some());
        assert_eq!(c.stats().rows_rebuilt, 0);
        assert_eq!(c.stats().instances, on);
        // The same phase again leaves nothing to rebuild.
        c.set_cursor(guide);
        assert!(!c.cursor_dirty && !c.any_dirty);
    }

    #[test]
    fn more_glyphs_than_four_pages_in_one_frame_is_reported() {
        let (mut c, mut g, geo, eff) = content(4);
        c.set_layout(&geo);
        c.set_look(&eff, ColorMode::Ink);
        fill(&mut c, &geo, 0, geo.cols.min(0x7F));
        c.prepare(&mut g);
        assert!(c.stats().atlas_overflow);
    }

    #[test]
    fn preedit_wide_char_at_last_column_shifts_left() {
        let (cl, start) = preedit_layout("\u{3042}", 9, 10);
        assert_eq!(cl.len(), 1);
        assert_eq!(cl[0].3, 2);
        assert_eq!(start, 8, "a 2-cell char at cols-1 starts at cols-2");
    }

    #[test]
    fn preedit_longer_than_the_row_starts_at_zero_and_is_cut() {
        let (cl, start) = preedit_layout("abcdefghijkl", 4, 10);
        assert_eq!(start, 0);
        assert_eq!(cl.len(), 12, "all clusters kept; drawing stops at the edge");
        let (_, start) = preedit_layout("\u{3042}\u{3044}\u{3046}\u{3048}\u{304a}\u{304b}", 3, 10);
        assert_eq!(start, 0);
    }

    #[test]
    fn preedit_combining_and_zwj_clusters_take_the_base_width() {
        // e + combining acute: one 1-cell cluster; ZWJ family: man ZWJ woman is one 2-cell one.
        let (cl, _) = preedit_layout("e\u{301}x", 0, 10);
        assert_eq!(cl.len(), 2);
        assert_eq!((cl[0].1.clone(), cl[0].3), (vec!['\u{301}'], 1));
        assert_eq!(cl[1].2, 2, "indices stay in characters");
        let (cl, start) = preedit_layout("\u{1f468}\u{200d}\u{1f469}b", 0, 10);
        assert_eq!(cl.len(), 2);
        assert_eq!(cl[0].1, vec!['\u{200d}', '\u{1f469}']);
        assert_eq!(cl[0].3, 2);
        assert_eq!((cl[1].0, cl[1].3, start), ('b', 1, 0));
    }
}
