//! Glyph atlas bookkeeping (SPEC 5.6): shelf allocation over up to [`MAX_PAGES`] pages of
//! [`ATLAS_SIZE`]² texels in one texture array, with pending uploads and LRU eviction.
//!
//! Two atlases exist per renderer: a one-byte coverage atlas for text and procedural glyphs and
//! an RGBA atlas for colour emoji. When the last page is full a new page is added (the GPU side
//! re-creates the texture array with more layers and copies the old ones); once
//! [`MAX_PAGES`] exist, the least recently used page is evicted as a whole. Eviction is per page
//! (not per glyph) because shelf packing cannot reuse single holes; it is recorded in
//! docs/DEVIATIONS.md.

use crate::fxhash::FxHashMap;

use cosmic_text::fontdb;

use crate::text::{GlyphBitmap, RasterKey};

/// Atlas page size in texels.
pub const ATLAS_SIZE: u32 = 2048;
/// Pages per atlas before eviction starts (SPEC 5.6).
pub const MAX_PAGES: u32 = 4;
/// Empty border kept around every glyph (texels), so linear filtering never reads a neighbour.
const PAD: u32 = 2;

/// What a slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlyphKey {
    /// A font glyph (SPEC 5.6 key: font id, glyph id, size, subpixel bucket, style) with the
    /// bleed of an ink style baked in.
    Font {
        /// Rasterisation key.
        raster: RasterKey,
        /// Ink style index (bleed is baked per style).
        style: u32,
    },
    /// A procedural cell glyph (box drawing, blocks, braille, sextants, Powerline).
    Procedural(char),
    /// An underline stroke pattern of one cell (curly, dotted, dashed).
    Underline(u8),
    /// The type-guide cursor.
    GuideCursor,
    /// The plain serifed I-beam of the bottom lamp model.
    IBeamCursor,
}

impl GlyphKey {
    /// Font face of a font glyph.
    #[must_use]
    pub fn font_id(&self) -> Option<fontdb::ID> {
        match self {
            Self::Font { raster, .. } => Some(raster.font_id),
            _ => None,
        }
    }
}

/// A placed glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasEntry {
    /// Page (texture array layer).
    pub layer: u32,
    /// Texel x of the bitmap.
    pub x: u32,
    /// Texel y of the bitmap.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Bitmap left relative to its anchor (px).
    pub left: i32,
    /// Bitmap top relative to its anchor (px).
    pub top: i32,
}

/// A pending texture write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    /// Layer.
    pub layer: u32,
    /// Texel x.
    pub x: u32,
    /// Texel y.
    pub y: u32,
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Bytes (`w * h * bytes_per_texel`); empty = clear the whole layer to zero.
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Page {
    shelf_x: u32,
    shelf_y: u32,
    shelf_h: u32,
    last_used: u64,
}

/// Shelf-packed atlas pages with LRU page eviction.
#[derive(Debug)]
pub struct Atlas {
    size: u32,
    max_pages: u32,
    bytes_per_texel: u32,
    pages: Vec<Page>,
    current: usize,
    entries: FxHashMap<GlyphKey, Option<AtlasEntry>>,
    uploads: Vec<Upload>,
    frame: u64,
    /// A page was evicted since the flag was last cleared: instances built before may point
    /// at reused texels and must be rebuilt.
    pub evicted: bool,
    /// A page used in the current frame had to be evicted (more distinct glyphs in one frame
    /// than [`MAX_PAGES`] hold); cleared by the caller.
    pub overflow: bool,
}

impl Atlas {
    /// Empty atlas with one page.
    #[must_use]
    pub fn new(bytes_per_texel: u32) -> Self {
        Self::with_size(bytes_per_texel, ATLAS_SIZE, MAX_PAGES)
    }

    /// Empty atlas with custom page size and page limit (tests).
    #[must_use]
    pub fn with_size(bytes_per_texel: u32, size: u32, max_pages: u32) -> Self {
        #[cfg(feature = "e2e-hooks")]
        crate::perf::note_creation();
        Self {
            size,
            max_pages: max_pages.max(1),
            bytes_per_texel,
            pages: vec![Page::default()],
            current: 0,
            entries: FxHashMap::default(),
            uploads: Vec::new(),
            frame: 1,
            evicted: false,
            overflow: false,
        }
    }

    /// Number of pages (texture array layers).
    #[must_use]
    pub fn pages(&self) -> u32 {
        self.pages.len() as u32
    }

    /// Page size in texels.
    #[must_use]
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Bytes per texel.
    #[must_use]
    pub fn bytes_per_texel(&self) -> u32 {
        self.bytes_per_texel
    }

    /// Drops every entry and keeps one empty (cleared) page.
    pub fn clear(&mut self) {
        *self = Self::with_size(self.bytes_per_texel, self.size, self.max_pages);
        self.push_clear(0);
    }

    fn push_clear(&mut self, layer: u32) {
        self.uploads.retain(|u| u.layer != layer);
        self.uploads.push(Upload {
            layer,
            x: 0,
            y: 0,
            w: self.size,
            h: self.size,
            data: Vec::new(),
        });
    }

    /// Starts a new frame for LRU accounting.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    /// Cached lookup; `Some(None)` means "known to be blank". Marks the page as used.
    pub fn get(&mut self, key: &GlyphKey) -> Option<Option<AtlasEntry>> {
        let e = self.entries.get(key).copied()?;
        if let Some(entry) = e
            && let Some(p) = self.pages.get_mut(entry.layer as usize)
        {
            p.last_used = self.frame;
        }
        Some(e)
    }

    /// Marks page `layer` as used in the current frame (glyphs drawn without a lookup).
    pub fn touch_layer(&mut self, layer: u32) {
        if let Some(p) = self.pages.get_mut(layer as usize) {
            p.last_used = self.frame;
        }
    }

    /// Records a blank glyph.
    pub fn insert_blank(&mut self, key: GlyphKey) {
        self.entries.insert(key, None);
    }

    /// Inserts a bitmap, growing or evicting pages as needed. A bitmap larger than a page is
    /// recorded as blank.
    pub fn insert(&mut self, key: GlyphKey, bmp: GlyphBitmap) -> Option<AtlasEntry> {
        let (w, h) = (bmp.width + 2 * PAD, bmp.height + 2 * PAD);
        let bytes = (bmp.width * bmp.height * self.bytes_per_texel) as usize;
        if w > self.size || h > self.size || bmp.data.len() != bytes {
            self.entries.insert(key, None);
            return None;
        }
        let (layer, x, y) = loop {
            if let Some(pos) = self.place(self.current, w, h) {
                break pos;
            }
            self.next_page();
        };
        let entry = AtlasEntry {
            layer,
            x: x + PAD,
            y: y + PAD,
            w: bmp.width,
            h: bmp.height,
            left: bmp.left,
            top: bmp.top,
        };
        self.uploads.push(Upload {
            layer,
            x: entry.x,
            y: entry.y,
            w: entry.w,
            h: entry.h,
            data: bmp.data,
        });
        self.entries.insert(key, Some(entry));
        Some(entry)
    }

    fn place(&mut self, page: usize, w: u32, h: u32) -> Option<(u32, u32, u32)> {
        let size = self.size;
        let frame = self.frame;
        let p = self.pages.get_mut(page)?;
        if p.shelf_x + w > size {
            p.shelf_y += p.shelf_h;
            p.shelf_x = 0;
            p.shelf_h = 0;
        }
        if p.shelf_y + h > size {
            return None;
        }
        let pos = (page as u32, p.shelf_x, p.shelf_y);
        p.shelf_x += w;
        p.shelf_h = p.shelf_h.max(h);
        p.last_used = frame;
        Some(pos)
    }

    /// Moves allocation to a new page, or evicts the least recently used page.
    fn next_page(&mut self) {
        if (self.pages.len() as u32) < self.max_pages {
            self.pages.push(Page::default());
            self.current = self.pages.len() - 1;
            // The GPU layer may hold glyphs from before a `clear`.
            self.push_clear(self.current as u32);
            return;
        }
        // Never evict a page this frame has used while an older one exists: its glyphs may
        // already be in this frame's instances.
        let frame = self.frame;
        let older = self
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.last_used < frame)
            .min_by_key(|(_, p)| p.last_used)
            .map(|(i, _)| i);
        let victim = older.unwrap_or_else(|| {
            // The frame's working set exceeds every page.
            self.overflow = true;
            self.pages
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != self.current || self.pages.len() == 1)
                .min_by_key(|(_, p)| p.last_used)
                .map_or(0, |(i, _)| i)
        });
        let layer = victim as u32;
        self.entries
            .retain(|_, e| e.is_none_or(|e| e.layer != layer));
        self.push_clear(layer);
        self.pages[victim] = Page {
            last_used: self.frame,
            ..Page::default()
        };
        self.current = victim;
        self.evicted = true;
    }

    /// Takes the pending uploads (in order).
    pub fn take_uploads(&mut self) -> Vec<Upload> {
        std::mem::take(&mut self.uploads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bmp(w: u32, h: u32) -> GlyphBitmap {
        GlyphBitmap {
            width: w,
            height: h,
            left: 0,
            top: 0,
            data: vec![255; (w * h) as usize],
        }
    }

    #[test]
    fn grows_then_evicts_least_recently_used_page() {
        // 64 texel pages, glyphs of 28 + 4 pad = 32: 4 per page.
        let mut a = Atlas::with_size(1, 64, 2);
        let _ = a.take_uploads();
        for i in 0..4 {
            assert_eq!(
                a.insert(GlyphKey::Procedural(char::from(b'a' + i)), bmp(28, 28))
                    .map(|e| e.layer),
                Some(0)
            );
        }
        assert_eq!(a.pages(), 1);
        a.begin_frame();
        let e = a.insert(GlyphKey::Procedural('x'), bmp(28, 28)).unwrap();
        assert_eq!(e.layer, 1);
        assert_eq!(a.pages(), 2);
        for i in 0..3 {
            a.insert(GlyphKey::Procedural(char::from(b'p' + i)), bmp(28, 28));
        }
        // Page 0 was last used two frames ago; touch a glyph of page 1 in a later frame.
        a.begin_frame();
        a.begin_frame();
        assert!(a.get(&GlyphKey::Procedural('x')).is_some());
        let e = a.insert(GlyphKey::Procedural('z'), bmp(28, 28)).unwrap();
        assert_eq!(e.layer, 0, "the LRU page is reused");
        assert!(a.evicted);
        assert!(
            a.get(&GlyphKey::Procedural('a')).is_none(),
            "evicted entries are gone"
        );
        assert!(a.get(&GlyphKey::Procedural('x')).is_some());
        let ups = a.take_uploads();
        assert!(
            ups.iter().any(|u| u.layer == 0 && u.data.is_empty()),
            "the page is cleared"
        );
    }

    #[test]
    fn pages_used_this_frame_are_never_evicted_while_an_older_one_exists() {
        // 2 glyphs per page, 3 pages.
        let mut a = Atlas::with_size(1, 64, 3);
        let key = |i: u32| GlyphKey::Procedural(char::from_u32(0x41 + i).unwrap());
        for i in 0..2 {
            a.insert(key(i), bmp(28, 60));
        }
        a.begin_frame();
        for i in 2..6 {
            a.insert(key(i), bmp(28, 60));
        }
        assert_eq!(a.pages(), 3);
        // Same frame: page 0 is the only one not used now, so it is the victim.
        let e = a.insert(key(6), bmp(28, 60)).unwrap();
        assert_eq!(e.layer, 0);
        assert!(!a.overflow);
        for i in 2..6 {
            assert!(
                a.get(&key(i)).is_some_and(|e| e.is_some()),
                "glyph {i} kept"
            );
        }
    }

    #[test]
    fn more_distinct_glyphs_than_pages_in_one_frame_is_an_overflow() {
        // 2 glyphs per page, 4 pages = 8 glyphs; the 9th in the same frame overflows.
        let mut a = Atlas::with_size(1, 64, 4);
        for i in 0..8 {
            a.insert(
                GlyphKey::Procedural(char::from_u32(0x41 + i).unwrap()),
                bmp(28, 60),
            );
        }
        assert!(!a.overflow && !a.evicted);
        a.insert(GlyphKey::Procedural('z'), bmp(28, 60));
        assert!(a.overflow && a.evicted);
    }

    #[test]
    fn oversized_and_mismatched_bitmaps_are_blank() {
        let mut a = Atlas::with_size(1, 64, 1);
        assert!(a.insert(GlyphKey::GuideCursor, bmp(80, 8)).is_none());
        assert_eq!(a.get(&GlyphKey::GuideCursor), Some(None));
        let mut bad = bmp(4, 4);
        bad.data.pop();
        assert!(a.insert(GlyphKey::Underline(1), bad).is_none());
    }
}
