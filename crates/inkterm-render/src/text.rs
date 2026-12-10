//! Font loading, cell shaping with a fallback chain (cosmic-text) and glyph rasterisation
//! (swash) into bitmaps for our own atlas (SPEC 3.7, 5.6). `glyphon` is deliberately not used.
//!
//! Fallback chain (SPEC 3.7): configured family -> bundled family (Courier Prime) -> Menlo ->
//! cosmic-text's own fallback over the system fonts (docs/DEVIATIONS.md D3). A cell is shaped
//! as one cluster (base character plus its zero-width characters), so combining marks, ZWJ
//! sequences and variation selectors reach the shaper together.

use crate::fxhash::FxHashMap;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, CacheKeyFlags, Family, FeatureTag, Font, FontFeatures, FontSystem, Metrics,
    Shaping, Style, Weight, fontdb,
};
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform, Vector};

/// Line height factor (SPEC 3.7).
pub const LINE_HEIGHT: f32 = 1.25;
/// Family name of the bundled default font.
pub const BUNDLED_FAMILY: &str = "Courier Prime";
/// System monospace fallback (SPEC 3.7).
pub const SYSTEM_MONO: &str = "Menlo";
/// OpenType features enabled for a ligature run (`font.ligatures`).
const RUN_FEATURES: [FeatureTag; 4] = [
    FeatureTag::STANDARD_LIGATURES,
    FeatureTag::CONTEXTUAL_LIGATURES,
    FeatureTag::CONTEXTUAL_ALTERNATES,
    FeatureTag::DISCRETIONARY_LIGATURES,
];
/// Range of `font.line_height`.
pub const MIN_LINE_HEIGHT: f32 = 0.8;
/// Range of `font.line_height`.
pub const MAX_LINE_HEIGHT: f32 = 3.0;
/// Range of `font.letter_spacing` in points.
pub const MIN_LETTER_SPACING_PT: f32 = -2.0;
/// Range of `font.letter_spacing` in points.
pub const MAX_LETTER_SPACING_PT: f32 = 10.0;
/// Subpixel positions per pixel in x (SPEC 5.6: "subpixel bucket (4 in x)").
pub const SUBPIXEL_BUCKETS: u8 = 4;

/// Errors from font setup.
#[derive(Debug, thiserror::Error)]
pub enum TextError {
    /// The configured family has no usable face.
    #[error("font family {0:?} not found or has no 'M' glyph")]
    FamilyNotFound(String),
}

/// A font family to load from memory.
#[derive(Debug, Clone)]
pub struct FontFamily {
    /// Family name as stored in the font files (used for matching).
    pub family: String,
    /// Raw font files (regular, bold, ...).
    pub files: Vec<Arc<Vec<u8>>>,
}

/// Number of font faces the text system's database reads from `data` (0: not a font).
#[must_use]
pub fn font_face_count(data: &[u8]) -> usize {
    let mut db = fontdb::Database::new();
    db.load_font_source(fontdb::Source::Binary(Arc::new(data.to_vec())));
    db.faces().count()
}

/// The bundled Courier Prime family (regular, bold, italic, bold italic; SIL OFL 1.1,
/// `assets/ASSETS.md`), compiled into the binary so no runtime path is needed.
#[must_use]
pub fn bundled_family() -> FontFamily {
    let files: [&'static [u8]; 4] = [
        include_bytes!("../../../assets/fonts/courier-prime/CourierPrime-Regular.ttf"),
        include_bytes!("../../../assets/fonts/courier-prime/CourierPrime-Bold.ttf"),
        include_bytes!("../../../assets/fonts/courier-prime/CourierPrime-Italic.ttf"),
        include_bytes!("../../../assets/fonts/courier-prime/CourierPrime-BoldItalic.ttf"),
    ];
    FontFamily {
        family: BUNDLED_FAMILY.to_owned(),
        files: files.iter().map(|f| Arc::new(f.to_vec())).collect(),
    }
}

/// A rasterised glyph positioned relative to its anchor, in device px.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphBitmap {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Left edge relative to the anchor.
    pub left: i32,
    /// Top edge relative to the anchor.
    pub top: i32,
    /// Coverage (`width * height` bytes) or, for colour glyphs, straight sRGB RGBA
    /// (`width * height * 4` bytes).
    pub data: Vec<u8>,
}

/// A rasterised glyph and whether it is a colour image (emoji).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphImage {
    /// Bitmap; anchor = pen position on the baseline.
    pub bitmap: GlyphBitmap,
    /// RGBA colour image instead of a coverage mask.
    pub color: bool,
}

/// One glyph of a shaped cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedGlyph {
    /// Font face.
    pub font_id: fontdb::ID,
    /// Glyph in that face.
    pub glyph_id: u16,
    /// Weight used to fetch the face.
    pub weight: Weight,
    /// Pen x relative to the cell's left edge (px, fractional).
    pub x: f32,
    /// Baseline offset (px, positive = down).
    pub y: f32,
    /// Bold requested but the face is not bold: embolden when rasterising.
    pub synthetic_bold: bool,
    /// Italic requested but the face has none: skew when rasterising.
    pub fake_italic: bool,
    /// Outline emboldening in 1/64 device px: the requested weight is heavier than the face
    /// found, plus the configured extra (`--font-embolden`).
    pub embolden_64: u16,
}

/// Rasterisation key of a font glyph (SPEC 5.6: font id, glyph id, size, subpixel bucket,
/// style). The atlas key adds the ink style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RasterKey {
    /// Font face.
    pub font_id: fontdb::ID,
    /// Glyph id.
    pub glyph_id: u16,
    /// `f32` bits of the pixel size.
    pub size_bits: u32,
    /// Subpixel bucket in x (0..4).
    pub subpx: u8,
    /// Synthetic bold.
    pub synthetic_bold: bool,
    /// Synthetic italic.
    pub fake_italic: bool,
    /// Weight used to fetch the face.
    pub weight: u16,
    /// Outline emboldening in 1/64 device px.
    pub embolden_64: u16,
}

/// Font weight of normal text (`font.weight`); bold text uses at least 700 and 300 more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontWeight {
    /// 400.
    #[default]
    Regular,
    /// 500.
    Medium,
    /// 600.
    Semibold,
    /// 700.
    Bold,
}

impl FontWeight {
    /// CSS weight.
    #[must_use]
    pub fn value(self) -> u16 {
        match self {
            Self::Regular => 400,
            Self::Medium => 500,
            Self::Semibold => 600,
            Self::Bold => 700,
        }
    }

    /// Weight of bold (SGR 1) text.
    #[must_use]
    pub fn bold_value(self) -> u16 {
        (self.value() + 300).clamp(700, 900)
    }

    /// Parses `regular` / `medium` / `semibold` / `bold`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "regular" => Some(Self::Regular),
            "medium" => Some(Self::Medium),
            "semibold" => Some(Self::Semibold),
            "bold" => Some(Self::Bold),
            _ => None,
        }
    }
}

/// Synthetic emboldening per 100 weight units missing in the face, in points (applied as
/// outline dilation at the backing scale; medium on a regular-only face: 0.5 px at 2x).
pub const EMBOLDEN_PT_PER_100: f32 = 0.25;

/// Cell metrics of the primary font, device px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellMetrics {
    /// Cell width (integer px).
    pub cell_w: u32,
    /// Cell height (integer px).
    pub cell_h: u32,
    /// Baseline offset from the cell top.
    pub baseline: f32,
    /// Descent below the baseline.
    pub descent: f32,
    /// Font size in px.
    pub size_px: f32,
    /// Backing scale factor.
    pub scale: f32,
}

/// Shaping cache flags.
const SHAPE_BOLD: u8 = 1;
const SHAPE_ITALIC: u8 = 2;
const SHAPE_WIDE: u8 = 4;

/// Shaped cell: its glyphs (empty = nothing to draw).
pub type Shaped = Arc<[PlacedGlyph]>;

/// Font system + shaper + rasteriser for one font chain at one size and scale.
pub struct TextSystem {
    fs: FontSystem,
    /// Fallback chain of family names; the first is the grid font.
    chain: Vec<String>,
    ctx: ScaleContext,
    buffer: Buffer,
    size_pt: f32,
    metrics: CellMetrics,
    single: FxHashMap<(char, u8), Shaped>,
    clusters: FxHashMap<(String, u8), Shaped>,
    scratch: String,
    weight: FontWeight,
    /// Extra emboldening of every text glyph in points.
    embolden_pt: f32,
    /// `font.line_height`: cell height as a multiple of the font size.
    line_height: f32,
    /// `font.letter_spacing` in points, added to the cell width.
    letter_spacing_pt: f32,
    /// `font.ligatures`: runs of symbol cells are shaped as one string.
    ligatures: bool,
    /// OpenType features asked for while shaping a ligature run (none for single cells).
    run_features: Option<FontFeatures>,
}

impl std::fmt::Debug for TextSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextSystem")
            .field("chain", &self.chain)
            .field("metrics", &self.metrics)
            .finish_non_exhaustive()
    }
}

impl TextSystem {
    /// Loads `family` (plus system fonts for fallback) at `size_pt` and `scale`; `family` is
    /// the grid font, followed by Menlo and cosmic-text's fallback.
    ///
    /// # Errors
    /// [`TextError::FamilyNotFound`] when the family cannot shape `M`.
    pub fn new(family: &FontFamily, size_pt: f32, scale: f32) -> Result<Self, TextError> {
        Self::with_chain(family, None, size_pt, scale)
    }

    /// Loads the bundled `family` and the system fonts; the chain is `configured` (if it
    /// exists on the system or in `family`) -> `family` -> Menlo -> cosmic-text fallback.
    /// A configured family that cannot be found is skipped (and reported by
    /// [`TextSystem::skipped`]).
    ///
    /// # Errors
    /// [`TextError::FamilyNotFound`] when neither the configured nor the bundled family can
    /// shape `M`.
    pub fn with_chain(
        family: &FontFamily,
        configured: Option<&str>,
        size_pt: f32,
        scale: f32,
    ) -> Result<Self, TextError> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        for f in &family.files {
            db.load_font_source(fontdb::Source::Binary(f.clone()));
        }
        let fs = FontSystem::new_with_locale_and_db("en-US".to_owned(), db);
        let mut chain = Vec::new();
        for name in configured
            .into_iter()
            .chain([family.family.as_str(), SYSTEM_MONO])
        {
            if !chain.iter().any(|c: &String| c.eq_ignore_ascii_case(name)) {
                chain.push(name.to_owned());
            }
        }
        let mut this = Self {
            buffer: Buffer::new_empty(Metrics::new(1.0, 1.0)),
            fs,
            chain,
            ctx: ScaleContext::new(),
            size_pt,
            metrics: CellMetrics {
                cell_w: 1,
                cell_h: 1,
                baseline: 0.0,
                descent: 0.0,
                size_px: 1.0,
                scale,
            },
            single: FxHashMap::default(),
            clusters: FxHashMap::default(),
            scratch: String::new(),
            weight: FontWeight::Regular,
            embolden_pt: 0.0,
            line_height: LINE_HEIGHT,
            letter_spacing_pt: 0.0,
            ligatures: false,
            run_features: None,
        };
        // Drop chain entries that cannot shape 'M' in their own family (unknown configured
        // family, Menlo missing). The bundled family must work.
        let names = std::mem::take(&mut this.chain);
        for name in names {
            if this.family_has_glyph(&name, 'M') {
                this.chain.push(name);
            } else if name == family.family {
                return Err(TextError::FamilyNotFound(name));
            }
        }
        this.set_size(size_pt, scale)?;
        Ok(this)
    }

    /// The active fallback chain (families that exist), grid font first.
    #[must_use]
    pub fn chain(&self) -> &[String] {
        &self.chain
    }

    /// Changes the size or backing scale without reloading fonts; clears shaping caches.
    ///
    /// # Errors
    /// [`TextError::FamilyNotFound`] when the grid font cannot shape `M` (should not happen
    /// after construction).
    pub fn set_size(&mut self, size_pt: f32, scale: f32) -> Result<(), TextError> {
        let size_px = size_pt * scale;
        let line_px = (size_pt * self.line_height * scale).round().max(1.0);
        self.buffer = Buffer::new(&mut self.fs, Metrics::new(size_px, line_px));
        self.size_pt = size_pt;
        self.single.clear();
        self.clusters.clear();
        let primary = self.chain.first().cloned().unwrap_or_default();
        let m = self
            .shape_family("M", &primary, false, false)
            .and_then(|g| g.first().cloned())
            .ok_or_else(|| TextError::FamilyNotFound(primary.clone()))?;
        let font = self
            .fs
            .get_font(m.font_id, m.font_weight)
            .ok_or_else(|| TextError::FamilyNotFound(primary.clone()))?;
        let sw = font.as_swash();
        let fm = sw.metrics(&[]).scale(size_px);
        let advance = sw
            .glyph_metrics(&[])
            .scale(size_px)
            .advance_width(m.glyph_id);
        let cell_w = (advance + self.letter_spacing_pt * scale).round().max(1.0) as u32;
        let top_pad = ((line_px - (fm.ascent + fm.descent)) * 0.5).max(0.0);
        self.metrics = CellMetrics {
            cell_w,
            cell_h: line_px as u32,
            baseline: (top_pad + fm.ascent).round(),
            descent: fm.descent,
            size_px,
            scale,
        };
        Ok(())
    }

    /// `font.line_height` (0.8..3, a multiple of the font size) and `font.letter_spacing`
    /// (points, -2..10, added to the cell width): the cell metrics change, so the caller
    /// relays out and clears the atlas. Glyphs stay centred in their cell.
    ///
    /// # Errors
    /// [`TextError::FamilyNotFound`] when the grid font cannot be measured again.
    pub fn set_spacing(
        &mut self,
        line_height: f32,
        letter_spacing_pt: f32,
    ) -> Result<(), TextError> {
        let lh = line_height.clamp(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT);
        let ls = letter_spacing_pt.clamp(MIN_LETTER_SPACING_PT, MAX_LETTER_SPACING_PT);
        if (lh - self.line_height).abs() < f32::EPSILON
            && (ls - self.letter_spacing_pt).abs() < f32::EPSILON
        {
            return Ok(());
        }
        self.line_height = lh;
        self.letter_spacing_pt = ls;
        self.set_size(self.size_pt, self.metrics.scale)
    }

    /// Line height factor and letter spacing in points as set.
    #[must_use]
    pub fn spacing(&self) -> (f32, f32) {
        (self.line_height, self.letter_spacing_pt)
    }

    /// `font.ligatures`: shape runs of symbol cells across cells ([`TextSystem::shape_run`]).
    /// Returns `true` when the setting changed (the caller clears the atlas and rebuilds).
    pub fn set_ligatures(&mut self, on: bool) -> bool {
        let changed = self.ligatures != on;
        self.ligatures = on;
        changed
    }

    /// `font.ligatures` as set.
    #[must_use]
    pub fn ligatures(&self) -> bool {
        self.ligatures
    }

    /// Sets the weight of normal text and an extra emboldening in points (0..1); clears the
    /// shaping caches (the caller clears the atlas).
    pub fn set_weight(&mut self, weight: FontWeight, embolden_pt: f32) {
        self.weight = weight;
        self.embolden_pt = embolden_pt.clamp(0.0, 1.0);
        self.single.clear();
        self.clusters.clear();
    }

    /// Weight of normal text and the extra emboldening in points.
    #[must_use]
    pub fn weight(&self) -> (FontWeight, f32) {
        (self.weight, self.embolden_pt)
    }

    /// Point size.
    #[must_use]
    pub fn size_pt(&self) -> f32 {
        self.size_pt
    }

    /// Cell metrics.
    #[must_use]
    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    /// Grid font family name.
    #[must_use]
    pub fn family(&self) -> &str {
        self.chain.first().map_or("", String::as_str)
    }

    fn family_has_glyph(&mut self, family: &str, ch: char) -> bool {
        let mut s = [0u8; 4];
        self.buffer = Buffer::new(&mut self.fs, Metrics::new(16.0, 20.0));
        self.shape_family(ch.encode_utf8(&mut s), family, false, false)
            .is_some_and(|g| self.all_from(&g, family))
    }

    /// Shapes `text` with `family` as the requested family (cosmic-text may substitute its own
    /// fallback). `None` when nothing or a missing glyph (id 0) comes out.
    fn shape_family(
        &mut self,
        text: &str,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<Vec<cosmic_text::LayoutGlyph>> {
        let wanted = if bold {
            self.weight.bold_value()
        } else {
            self.weight.value()
        };
        // Ask for a weight the family really has (CSS matching); a weight it lacks would
        // send cosmic-text to another family. The difference is synthesised when rasterising.
        let weight = self.nearest_weight(family, wanted);
        let mut attrs = Attrs::new()
            .family(Family::Name(family))
            .weight(Weight(weight))
            .style(if italic { Style::Italic } else { Style::Normal });
        if let Some(f) = &self.run_features {
            attrs = attrs.font_features(f.clone());
        }
        self.buffer.set_text(text, &attrs, Shaping::Advanced, None);
        self.buffer.shape_until_scroll(&mut self.fs, false);
        let glyphs: Vec<_> = self
            .buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter().cloned())
            .collect();
        (!glyphs.is_empty() && glyphs.iter().all(|g| g.glyph_id != 0)).then_some(glyphs)
    }

    /// CSS font-weight matching inside one family: the wanted weight if present; for 400 and
    /// 500 the next lighter, then heavier; above 500 the next heavier, then lighter. `wanted`
    /// when the family has no face (cosmic-text's own fallback decides).
    fn nearest_weight(&self, family: &str, wanted: u16) -> u16 {
        let mut weights: Vec<u16> = self
            .fs
            .db()
            .faces()
            .filter(|f| {
                f.families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(family))
            })
            .map(|f| f.weight.0)
            .collect();
        if weights.is_empty() || weights.contains(&wanted) {
            return wanted;
        }
        weights.sort_unstable();
        weights.dedup();
        let lighter = weights.iter().rev().find(|w| **w < wanted).copied();
        let heavier = weights.iter().find(|w| **w > wanted).copied();
        let pick = if wanted <= 500 {
            lighter.or(heavier)
        } else {
            heavier.or(lighter)
        };
        pick.unwrap_or(wanted)
    }

    #[cfg(test)]
    fn all_from_ids(&self, ids: &[fontdb::ID], family: &str) -> bool {
        ids.iter().all(|id| {
            self.fs.db().face(*id).is_some_and(|f| {
                f.families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(family))
            })
        })
    }

    fn all_from(&self, glyphs: &[cosmic_text::LayoutGlyph], family: &str) -> bool {
        glyphs.iter().all(|g| {
            self.fs.db().face(g.font_id).is_some_and(|f| {
                f.families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(family))
            })
        })
    }

    /// Shapes one cell: `base` plus the zero-width characters `zw`, `bold`/`italic` faces,
    /// in a box of one or two (`wide`) cells. Cached; returns an empty slice when no font of
    /// the chain or the system fallback has the glyphs.
    pub fn shape_cell(
        &mut self,
        base: char,
        zw: &[char],
        bold: bool,
        italic: bool,
        wide: bool,
    ) -> Shaped {
        let flags = (u8::from(bold) * SHAPE_BOLD)
            | (u8::from(italic) * SHAPE_ITALIC)
            | (u8::from(wide) * SHAPE_WIDE);
        if zw.is_empty() {
            if let Some(s) = self.single.get(&(base, flags)) {
                return s.clone();
            }
        } else {
            self.scratch.clear();
            self.scratch.push(base);
            self.scratch.extend(zw);
            if let Some(s) = self.clusters.get(&(self.scratch.clone(), flags)) {
                return s.clone();
            }
        }
        let mut text = String::with_capacity(4 * (1 + zw.len()));
        text.push(base);
        text.extend(zw);
        let shaped = self.shape_uncached(&text, bold, italic, wide);
        if zw.is_empty() {
            self.single.insert((base, flags), shaped.clone());
        } else {
            self.clusters.insert((text, flags), shaped.clone());
        }
        shaped
    }

    fn shape_uncached(&mut self, text: &str, bold: bool, italic: bool, wide: bool) -> Shaped {
        let chain = self.chain.clone();
        let mut chosen = None;
        for family in &chain {
            if let Some(g) = self.shape_family(text, family, bold, italic)
                && self.all_from(&g, family)
            {
                chosen = Some(g);
                break;
            }
        }
        if chosen.is_none() {
            // cosmic-text's own fallback over the system fonts (CJK, emoji, symbols).
            let primary = chain.first().cloned().unwrap_or_default();
            chosen = self.shape_family(text, &primary, bold, italic);
        }
        let Some(glyphs) = chosen else {
            return Arc::from(Vec::new());
        };
        let m = self.metrics;
        let box_w = m.cell_w as f32 * if wide { 2.0 } else { 1.0 };
        let advance: f32 = glyphs.iter().map(|g| g.w).sum();
        // Glyphs with the cell advance sit at the cell origin; others (fallback fonts, wide
        // characters) are centred in their box.
        let mut offset = (box_w - advance) * 0.5;
        if offset.abs() < 0.5 {
            offset = 0.0;
        }
        let placed: Vec<PlacedGlyph> = glyphs
            .iter()
            .map(|g| self.place_glyph(g, offset, bold, italic))
            .collect();
        Arc::from(placed)
    }

    /// A shaped glyph as a [`PlacedGlyph`] of the cell it is drawn from; `offset` is added to
    /// its x (centring in the box, or the run start for a ligature run).
    fn place_glyph(
        &self,
        g: &cosmic_text::LayoutGlyph,
        offset: f32,
        bold: bool,
        italic: bool,
    ) -> PlacedGlyph {
        let m = self.metrics;
        let face_weight = self.fs.db().face(g.font_id).map_or(400, |f| f.weight.0);
        let wanted = if bold {
            self.weight.bold_value()
        } else {
            self.weight.value()
        };
        let text_face = self.is_text_face(g.font_id);
        // Bold below 600 is emboldened by swash's synthetic bold; other missing weight
        // (medium on a regular-only face) by outline dilation, text faces only.
        let missing = if bold && face_weight < 600 {
            wanted.saturating_sub(700)
        } else {
            wanted.saturating_sub(face_weight)
        };
        let embolden_pt = if text_face {
            f32::from(missing) / 100.0 * EMBOLDEN_PT_PER_100 + self.embolden_pt
        } else {
            0.0
        };
        let embolden_64 = (embolden_pt * m.scale * 64.0)
            .round()
            .clamp(0.0, f32::from(u16::MAX)) as u16;
        let face_italic = self
            .fs
            .db()
            .face(g.font_id)
            .is_some_and(|f| f.style != fontdb::Style::Normal);
        PlacedGlyph {
            font_id: g.font_id,
            glyph_id: g.glyph_id,
            weight: g.font_weight,
            x: offset + g.x + g.x_offset * g.font_size,
            y: -(g.y_offset * g.font_size),
            synthetic_bold: bold && face_weight < 600,
            fake_italic: g.cache_key_flags.contains(CacheKeyFlags::FAKE_ITALIC)
                || (italic && !face_italic && text_face),
            embolden_64,
        }
    }

    /// Shapes a run of single-width ASCII symbol cells as one string (`font.ligatures`).
    /// `Some(per cell glyphs)` when the font substituted anything (a ligature, or a
    /// contextual alternate), `None` when the run draws exactly as its cells do alone or the
    /// setting is off. A continuation cell of a ligature gets no glyphs.
    pub fn shape_run(&mut self, chars: &[char], bold: bool, italic: bool) -> Option<Vec<Shaped>> {
        if !self.ligatures || chars.len() < 2 || !chars.iter().all(char::is_ascii) {
            return None;
        }
        let text: String = chars.iter().collect();
        let family = self.chain.first().cloned()?;
        let mut features = FontFeatures::new();
        for tag in RUN_FEATURES {
            features.enable(tag);
        }
        self.run_features = Some(features);
        let glyphs = self.shape_family(&text, &family, bold, italic);
        self.run_features = None;
        let glyphs = glyphs?;
        if !self.all_from(&glyphs, &family) {
            return None;
        }
        let cell_w = self.metrics.cell_w as f32;
        let mut per_cell: Vec<Vec<PlacedGlyph>> = vec![Vec::new(); chars.len()];
        for g in &glyphs {
            let i = g.start.min(chars.len() - 1);
            // Letter spacing widens the cell but not the glyph advance: centre like a cell.
            let centre = (cell_w - self.single_advance(&family, bold, italic)) * 0.5;
            let centre = if centre.abs() < 0.5 { 0.0 } else { centre };
            per_cell[i].push(self.place_glyph(g, centre - i as f32 * cell_w, bold, italic));
        }
        let mut substituted = false;
        for (i, ch) in chars.iter().enumerate() {
            let alone = self.shape_cell(*ch, &[], bold, italic, false);
            let run_ids: Vec<u16> = per_cell[i].iter().map(|g| g.glyph_id).collect();
            let alone_ids: Vec<u16> = alone.iter().map(|g| g.glyph_id).collect();
            if run_ids != alone_ids {
                substituted = true;
            }
        }
        substituted.then(|| per_cell.into_iter().map(Arc::from).collect())
    }

    /// Advance of one cell's glyph in the grid font, device px (`M`).
    fn single_advance(&mut self, family: &str, bold: bool, italic: bool) -> f32 {
        self.shape_family("M", family, bold, italic)
            .and_then(|g| g.first().map(|g| g.w))
            .unwrap_or(self.metrics.cell_w as f32)
    }

    /// Faces of the chain get a synthetic italic; system fallback faces (emoji, CJK) do not.
    fn is_text_face(&self, id: fontdb::ID) -> bool {
        self.fs.db().face(id).is_some_and(|f| {
            f.families
                .iter()
                .any(|(n, _)| self.chain.iter().any(|c| c.eq_ignore_ascii_case(n)))
        })
    }

    /// Splits a pen x into its integer part and subpixel bucket.
    #[must_use]
    pub fn subpixel(x: f32) -> (i32, u8) {
        let n = f32::from(SUBPIXEL_BUCKETS);
        let q = (x * n).round();
        let whole = (q / n).floor();
        let bucket = (q - whole * n) as u8 % SUBPIXEL_BUCKETS;
        (whole as i32, bucket)
    }

    /// Rasterisation key of a placed glyph at its subpixel bucket.
    #[must_use]
    pub fn raster_key(&self, g: &PlacedGlyph, subpx: u8) -> RasterKey {
        RasterKey {
            font_id: g.font_id,
            glyph_id: g.glyph_id,
            size_bits: self.metrics.size_px.to_bits(),
            subpx,
            synthetic_bold: g.synthetic_bold,
            fake_italic: g.fake_italic,
            weight: g.weight.0,
            embolden_64: g.embolden_64,
        }
    }

    /// Rasterises a glyph with the style's edge bleed baked in (coverage masks only).
    /// The bitmap's anchor is the integer pen position on the baseline. `None` for blank
    /// glyphs. With `pad_only` the glyph stays sharp and only gets the blur's border, so
    /// pass A can blur it by the light (`ink.lit_clean`).
    pub fn rasterize(
        &mut self,
        key: &RasterKey,
        bleed_px: f32,
        pad_only: bool,
    ) -> Option<GlyphImage> {
        let font: Arc<Font> = self.fs.get_font(key.font_id, Weight(key.weight))?;
        let sw = font.as_swash();
        let size = self.metrics.size_px;
        let mut scaler = self.ctx.builder(sw).size(size).hint(false).build();
        let frac = f32::from(key.subpx) / f32::from(SUBPIXEL_BUCKETS);
        let sources = [
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
            Source::Bitmap(StrikeWith::BestFit),
        ];
        let mut render = Render::new(&sources);
        render.format(Format::Alpha).offset(Vector::new(frac, 0.0));
        let extra = f32::from(key.embolden_64) / 64.0;
        let embolden = if key.synthetic_bold {
            size * 0.035
        } else {
            0.0
        } + extra;
        if embolden > 0.0 {
            render.embolden(embolden);
        }
        if key.fake_italic {
            render.transform(Some(Transform::skew(
                Angle::from_degrees(14.0),
                Angle::from_degrees(0.0),
            )));
        }
        let img = render.render(&mut scaler, key.glyph_id)?;
        let p = img.placement;
        if p.width == 0 || p.height == 0 {
            return None;
        }
        let color = img.content == Content::Color;
        let bmp = GlyphBitmap {
            width: p.width,
            height: p.height,
            left: p.left,
            top: -p.top,
            data: img.data,
        };
        if color {
            let expected = (p.width * p.height * 4) as usize;
            if bmp.data.len() != expected {
                return None;
            }
            return Some(GlyphImage {
                bitmap: fit_color(bmp, self.metrics),
                color: true,
            });
        }
        if img.content != Content::Mask || bmp.data.len() != (p.width * p.height) as usize {
            return None;
        }
        Some(GlyphImage {
            bitmap: if bleed_px > 0.0 && pad_only {
                pad(&bmp, blur_radius(bleed_px))
            } else if bleed_px > 0.0 {
                blur(&bmp, bleed_px)
            } else {
                bmp
            },
            color: false,
        })
    }
}

/// Scales a colour bitmap (embedded emoji strikes come in fixed sizes) down so it is at most
/// one cell high, keeping it on the baseline.
fn fit_color(bmp: GlyphBitmap, m: CellMetrics) -> GlyphBitmap {
    let max_h = m.cell_h as f32;
    if bmp.height as f32 <= max_h * 1.05 {
        return bmp;
    }
    let s = max_h / bmp.height as f32;
    let nw = ((bmp.width as f32 * s).round() as u32).max(1);
    let nh = ((bmp.height as f32 * s).round() as u32).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    let (sw, sh) = (bmp.width as f32 / nw as f32, bmp.height as f32 / nh as f32);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, x1) = (
                (x as f32 * sw) as u32,
                (((x + 1) as f32 * sw).ceil() as u32),
            );
            let (y0, y1) = (
                (y as f32 * sh) as u32,
                (((y + 1) as f32 * sh).ceil() as u32),
            );
            let mut acc = [0f32; 4];
            let mut n = 0f32;
            for sy in y0..y1.min(bmp.height) {
                for sx in x0..x1.min(bmp.width) {
                    let i = ((sy * bmp.width + sx) * 4) as usize;
                    let a = f32::from(bmp.data[i + 3]) / 255.0;
                    // Average premultiplied, store straight.
                    for (c, slot) in acc.iter_mut().take(3).enumerate() {
                        *slot += f32::from(bmp.data[i + c]) * a;
                    }
                    acc[3] += a;
                    n += 1.0;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            if n > 0.0 && acc[3] > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / acc[3]).round().clamp(0.0, 255.0) as u8;
                }
                out[o + 3] = (acc[3] / n * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    GlyphBitmap {
        width: nw,
        height: nh,
        left: (bmp.left as f32 * s).round() as i32,
        top: (bmp.top as f32 * s).round() as i32,
        data: out,
    }
}

/// Border in px that [`blur`] adds on each side for `radius`.
fn blur_radius(radius: f32) -> i32 {
    (radius * 3.0).ceil().max(1.0) as i32
}

/// `src` with `k` empty px added on each side (the anchor moves with it), as [`blur`] grows it.
#[must_use]
pub fn pad(src: &GlyphBitmap, k: i32) -> GlyphBitmap {
    let (w, h) = (src.width as usize, src.height as usize);
    let k_u = k.max(0) as usize;
    let nw = w + 2 * k_u;
    let mut data = vec![0u8; nw * (h + 2 * k_u)];
    for y in 0..h {
        let dst = (y + k_u) * nw + k_u;
        data[dst..dst + w].copy_from_slice(&src.data[y * w..(y + 1) * w]);
    }
    GlyphBitmap {
        width: nw as u32,
        height: (h + 2 * k_u) as u32,
        left: src.left - k,
        top: src.top - k,
        data,
    }
}

/// Separable Gaussian blur with sigma = `radius` px; grows the bitmap by the kernel radius.
#[must_use]
pub fn blur(src: &GlyphBitmap, radius: f32) -> GlyphBitmap {
    let k = blur_radius(radius);
    let weights: Vec<f32> = (-k..=k)
        .map(|i| (-(i * i) as f32 / (2.0 * radius * radius)).exp())
        .collect();
    let sum: f32 = weights.iter().sum();
    let weights: Vec<f32> = weights.iter().map(|w| w / sum).collect();
    let (w, h) = (
        i32::try_from(src.width).unwrap_or(0),
        i32::try_from(src.height).unwrap_or(0),
    );
    let (nw, nh) = (w + 2 * k, h + 2 * k);
    let get = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= w || y >= h {
            0.0
        } else {
            f32::from(src.data[(y * w + x) as usize])
        }
    };
    let mut tmp = vec![0.0f32; (nw * h) as usize];
    for y in 0..h {
        for x in 0..nw {
            let mut acc = 0.0;
            for (j, wt) in (-k..=k).zip(&weights) {
                acc += wt * get(x - k + j, y);
            }
            tmp[(y * nw + x) as usize] = acc;
        }
    }
    let mut out = vec![0u8; (nw * nh) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = 0.0;
            for (j, wt) in (-k..=k).zip(&weights) {
                let sy = y - k + j;
                if sy >= 0 && sy < h {
                    acc += wt * tmp[(sy * nw + x) as usize];
                }
            }
            out[(y * nw + x) as usize] = acc.round().clamp(0.0, 255.0) as u8;
        }
    }
    GlyphBitmap {
        width: nw as u32,
        height: nh as u32,
        left: src.left - k,
        top: src.top - k,
        data: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_preserves_mass() {
        let src = GlyphBitmap {
            width: 3,
            height: 3,
            left: 0,
            top: 0,
            data: vec![0, 0, 0, 0, 255, 0, 0, 0, 0],
        };
        let b = blur(&src, 0.5);
        let mass: u32 = b.data.iter().map(|&v| u32::from(v)).sum();
        assert!((240..=270).contains(&mass), "{mass}");
        assert_eq!(b.left, -2);
    }

    #[test]
    fn weights_use_real_faces_and_synthesise_the_rest() {
        let mut t = TextSystem::with_chain(&bundled_family(), None, 15.0, 2.0).unwrap();
        let regular = t.shape_cell('a', &[], false, false, false)[0];
        for (w, face, emboldened) in [
            (FontWeight::Medium, 400, true),
            (FontWeight::Semibold, 700, false),
            (FontWeight::Bold, 700, false),
        ] {
            t.set_weight(w, 0.0);
            let g = t.shape_cell('a', &[], false, false, false)[0];
            assert!(
                t.all_from_ids(&[g.font_id], BUNDLED_FAMILY),
                "{w:?} left the family"
            );
            assert_eq!(g.weight.0, face, "{w:?}");
            assert_eq!(g.embolden_64 > 0, emboldened, "{w:?}");
            assert!(
                (g.x - regular.x).abs() < 1e-6,
                "{w:?} keeps the cell position"
            );
        }
        t.set_weight(FontWeight::Regular, 0.3);
        assert!(t.shape_cell('a', &[], false, false, false)[0].embolden_64 > 0);
    }

    #[test]
    fn subpixel_buckets() {
        assert_eq!(TextSystem::subpixel(3.0), (3, 0));
        assert_eq!(TextSystem::subpixel(3.26), (3, 1));
        assert_eq!(TextSystem::subpixel(3.5), (3, 2));
        assert_eq!(TextSystem::subpixel(3.9), (4, 0));
        assert_eq!(TextSystem::subpixel(-0.25), (-1, 3));
    }

    fn system() -> TextSystem {
        TextSystem::with_chain(&bundled_family(), None, 15.0, 2.0).unwrap()
    }

    #[test]
    fn chain_and_metrics() {
        let ts = system();
        assert_eq!(ts.family(), BUNDLED_FAMILY);
        let m = ts.metrics();
        assert_eq!((m.cell_w, m.cell_h), (18, 38));
    }

    #[test]
    fn unknown_configured_family_is_skipped() {
        let ts =
            TextSystem::with_chain(&bundled_family(), Some("No Such Font 123"), 15.0, 1.0).unwrap();
        assert_eq!(ts.family(), BUNDLED_FAMILY);
    }

    #[test]
    fn fallback_finds_box_drawing_cjk_and_emoji() {
        let mut ts = system();
        assert_eq!(ts.shape_cell('A', &[], false, false, false).len(), 1);
        // Courier Prime has no box drawing: Menlo (or the system fallback) supplies it.
        assert!(
            !ts.shape_cell('\u{2524}', &[], false, false, false)
                .is_empty()
        );
        assert!(
            !ts.shape_cell('\u{4e2d}', &[], false, false, true)
                .is_empty()
        );
        let emoji = ts.shape_cell('\u{1F600}', &[], false, false, true);
        assert!(!emoji.is_empty());
        let key = ts.raster_key(&emoji[0], 0);
        let img = ts.rasterize(&key, 0.0, false).unwrap();
        assert!(img.color, "emoji must rasterise as a colour image");
        assert!(img.bitmap.height <= ts.metrics().cell_h + 2);
    }

    #[test]
    fn combining_mark_is_shaped_with_its_base() {
        let mut ts = system();
        let g = ts.shape_cell('e', &['\u{0301}'], false, false, false);
        assert!(!g.is_empty());
        for p in g.iter() {
            assert!(p.x > -5.0 && p.x < 18.0, "{p:?}");
        }
    }

    #[test]
    fn wide_glyph_is_centred_in_two_cells() {
        let mut ts = system();
        let g = ts.shape_cell('\u{4e2d}', &[], false, false, true);
        assert!(g[0].x >= 0.0 && g[0].x < 18.0, "{:?}", g[0]);
    }
}
