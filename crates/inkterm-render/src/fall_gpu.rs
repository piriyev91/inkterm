//! CPU side of the falling-glyph layer (FR-FX-4, D148): glyph templates (the pass A quads of a
//! cell, built through the shared glyph cache) and the per-frame instance words of the fall
//! pipeline (`shaders/fall.wgsl`). The physics is [`crate::fall`]; the app hands the renderer
//! the glyphs once ([`FallGlyph`], at the trigger) and the positions every frame
//! ([`FallItem`]).
//!
//! Instance layout (24 x 32-bit words): glyph quad `x y w h` px relative to the box centre, uv
//! (atlas texels), linear colour, `seed`, `flags`, cell centre relative to the box centre (f32
//! bits), box centre `x y` in window px, rotation, opacity, pane slot, three unused.

use crate::content::{FallQuad, GlyphCache, LAYER_SHIFT, fall_quads};
use crate::grid::GridCell;
use crate::model::look::EffectiveLook;
use crate::model::palette::ColorMode;
use crate::window::PaneId;

/// 32-bit words per fall instance.
pub const FALL_WORDS: usize = 24;

/// A glyph of a clear snapshot as the renderer draws it: the cell with its effective colours
/// (`fg`, `bg`; reverse video already resolved by the caller, the flag is kept for the ink
/// seed) and the data of its ink seed (absolute line id and column, SPEC 3.5).
#[derive(Debug, Clone, PartialEq)]
pub struct FallGlyph {
    /// The cell.
    pub cell: GridCell,
    /// Zero-width characters of the cell.
    pub zerowidth: Vec<char>,
    /// Absolute line id.
    pub line_id: u64,
    /// Column.
    pub col: u32,
}

/// Where to draw a registered glyph this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FallItem {
    /// Pane whose sheet clips the glyph.
    pub pane: PaneId,
    /// Centre of the glyph's box, window px.
    pub x: f32,
    /// Centre of the glyph's box, window px.
    pub y: f32,
    /// Rotation about the box centre, radians.
    pub rotation: f32,
    /// Opacity 0..1.
    pub opacity: f32,
    /// Handle from [`crate::gpu::Renderer::fall_register`] (high bits are ignored).
    pub glyph: u64,
}

#[derive(Debug)]
struct Template {
    pane: PaneId,
    glyph: FallGlyph,
    quads: Vec<FallQuad>,
    epoch: u64,
}

#[derive(Debug, Default)]
struct Slot {
    /// Bumped when the slot is freed: a stale handle never reaches the next occupant.
    generation: u16,
    t: Option<Box<Template>>,
}

/// Registered glyphs (a slab with a free list) and this frame's items.
#[derive(Debug, Default)]
pub(crate) struct FallState {
    slots: Vec<Slot>,
    free: Vec<u32>,
    /// Last generation handed out; one counter for the whole slab, never reset, so a slot
    /// that is freed, truncated away and created again never repeats a generation.
    last_generation: u16,
    pub(crate) items: Vec<FallItem>,
    pub(crate) words: Vec<u32>,
    /// `(pane slot, instance range)` of `words`, ascending slots.
    pub(crate) ranges: Vec<(usize, std::ops::Range<u32>)>,
    /// A rebuild evicted atlas pages: the app must end its falls.
    pub(crate) dropped: bool,
}

/// Handle bits that select a template: slot (low 32) and generation (next 16). The app uses
/// the bits above for its own tags.
const SLOT_MASK: u64 = 0xFFFF_FFFF;

impl FallState {
    fn next_generation(&mut self) -> u16 {
        self.last_generation = self.last_generation.wrapping_add(1);
        self.last_generation
    }

    fn get(&self, handle: u64) -> Option<&Template> {
        let s = self.slots.get((handle & SLOT_MASK) as usize)?;
        (u64::from(s.generation) == (handle >> 32) & 0xFFFF)
            .then_some(s.t.as_deref())
            .flatten()
    }

    pub(crate) fn register(
        &mut self,
        g: &mut GlyphCache,
        pane: PaneId,
        look: Option<(EffectiveLook, ColorMode)>,
        glyph: FallGlyph,
    ) -> u64 {
        let quads = look.map_or_else(Vec::new, |(eff, mode)| {
            fall_quads(
                g,
                &glyph.cell,
                &glyph.zerowidth,
                glyph.line_id,
                glyph.col,
                mode,
                &eff,
            )
        });
        let t = Template {
            pane,
            glyph,
            quads,
            epoch: g.epoch,
        };
        let i = if let Some(i) = self.free.pop() {
            i
        } else {
            let generation = self.next_generation();
            self.slots.push(Slot {
                generation,
                t: None,
            });
            (self.slots.len() - 1) as u32
        };
        let slot = &mut self.slots[i as usize];
        slot.t = Some(Box::new(t));
        (u64::from(slot.generation) << 32) | u64::from(i)
    }

    /// Frees every template no item refers to (glyphs of finished or evicted triggers). Called
    /// whenever the items are set, so the slab holds at most the live glyphs plus the ones
    /// registered since.
    pub(crate) fn retain_items(&mut self) {
        let mut used = vec![false; self.slots.len()];
        for it in &self.items {
            if self.get(it.glyph).is_some() {
                used[(it.glyph & SLOT_MASK) as usize] = true;
            }
        }
        let mut generation = self.last_generation;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if !used[i] && slot.t.is_some() {
                generation = generation.wrapping_add(1);
                slot.t = None;
                slot.generation = generation;
                self.free.push(i as u32);
            }
        }
        self.last_generation = generation;
        if self.items.is_empty() {
            // Nothing falls: the slab itself goes.
            self.slots = Vec::new();
            self.free = Vec::new();
            return;
        }
        // Trailing free slots go too, so the slab does not keep its peak.
        while self.slots.last().is_some_and(|s| s.t.is_none()) {
            self.slots.pop();
        }
        let len = self.slots.len();
        self.free.retain(|&i| (i as usize) < len);
        self.slots.shrink_to(len + len / 4);
    }

    /// Live templates and an estimate of their heap size in bytes.
    pub(crate) fn stats(&self) -> (usize, usize) {
        let mut n = 0;
        let mut bytes = self.slots.capacity() * size_of::<Slot>();
        for t in self.slots.iter().filter_map(|s| s.t.as_deref()) {
            n += 1;
            bytes += size_of::<Template>()
                + t.quads.capacity() * size_of::<FallQuad>()
                + t.glyph.zerowidth.capacity() * size_of::<char>();
        }
        (n, bytes)
    }

    /// Drops every template and item (the falls ended).
    pub(crate) fn release(&mut self) {
        self.slots = Vec::new();
        self.free = Vec::new();
        self.items = Vec::new();
        self.words = Vec::new();
        self.ranges.clear();
    }

    pub(crate) fn live(&self) -> bool {
        !self.items.is_empty()
    }

    /// Atlas layers `(coverage, colour)` the live glyphs draw from.
    pub(crate) fn layers(&self) -> (Vec<u32>, Vec<u32>) {
        let (mut mask, mut color) = ([false; 256], [false; 256]);
        for it in &self.items {
            let Some(t) = self.get(it.glyph) else {
                continue;
            };
            for q in &t.quads {
                let layer = ((q.flags >> LAYER_SHIFT) & 0xFF) as usize;
                if q.flags & crate::content::FLAG_COLOR != 0 {
                    color[layer] = true;
                } else {
                    mask[layer] = true;
                }
            }
        }
        let idx = |m: [bool; 256]| {
            m.iter()
                .enumerate()
                .filter(|(_, u)| **u)
                .map(|(i, _)| i as u32)
                .collect()
        };
        (idx(mask), idx(color))
    }

    /// Rebuilds live templates built under an older atlas epoch, and re-pins the layers.
    pub(crate) fn refresh(
        &mut self,
        g: &mut GlyphCache,
        look: impl Fn(PaneId) -> Option<(EffectiveLook, ColorMode)>,
    ) {
        if self.items.is_empty() {
            return;
        }
        let epoch = g.epoch;
        let mut changed = false;
        for t in self.slots.iter_mut().filter_map(|s| s.t.as_deref_mut()) {
            if t.epoch == epoch {
                continue;
            }
            changed = true;
            t.quads = look(t.pane).map_or_else(Vec::new, |(eff, mode)| {
                fall_quads(
                    g,
                    &t.glyph.cell,
                    &t.glyph.zerowidth,
                    t.glyph.line_id,
                    t.glyph.col,
                    mode,
                    &eff,
                )
            });
            t.epoch = g.epoch;
        }
        if !changed {
            return;
        }
        if g.mask.evicted || g.color.evicted || g.mask.overflow || g.color.overflow {
            // The rebuild itself pushed glyphs out: nothing drawn from a stale slot, the
            // falls end and every pane rebuilds against the new epoch.
            g.mask.evicted = false;
            g.color.evicted = false;
            g.mask.overflow = false;
            g.color.overflow = false;
            g.epoch += 1;
            self.release();
            g.pinned = (Vec::new(), Vec::new());
            self.dropped = true;
            return;
        }
        g.pinned = self.layers();
    }

    /// Builds the instance words of the items for the panes drawn this frame (`slots`, in
    /// pane-table order). Returns the instance count.
    pub(crate) fn build(&mut self, slots: &[PaneId]) -> usize {
        self.words.clear();
        self.ranges.clear();
        // Items of one pane are drawn together under that pane's scissor.
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        let slot_of = |p: PaneId| slots.iter().position(|s| *s == p);
        order.sort_by_key(|&i| slot_of(self.items[i].pane).unwrap_or(usize::MAX));
        let mut n = 0u32;
        let mut cur: Option<(usize, u32)> = None;
        let mut words = std::mem::take(&mut self.words);
        let mut ranges = Vec::new();
        for i in order {
            let it = self.items[i];
            let Some(slot) = slot_of(it.pane) else {
                continue;
            };
            let Some(t) = self.get(it.glyph) else {
                continue;
            };
            if t.pane != it.pane {
                continue;
            }
            match cur {
                Some((s, _)) if s == slot => {}
                Some((s, start)) => {
                    ranges.push((s, start..n));
                    cur = Some((slot, n));
                }
                None => cur = Some((slot, n)),
            }
            for q in &t.quads {
                words.extend(q.rect.iter().map(|v| v.to_bits()));
                words.extend(q.uv.iter().map(|v| v.to_bits()));
                words.extend(q.col.iter().map(|v| v.to_bits()));
                words.extend([
                    q.seed,
                    q.flags,
                    q.centre[0].to_bits(),
                    q.centre[1].to_bits(),
                ]);
                words.extend([
                    it.x.to_bits(),
                    it.y.to_bits(),
                    it.rotation.to_bits(),
                    it.opacity.clamp(0.0, 1.0).to_bits(),
                ]);
                words.extend([(slot as f32).to_bits(), 0, 0, 0]);
                n += 1;
            }
        }
        self.words = words;
        if let Some((s, start)) = cur {
            ranges.push((s, start..n));
        }
        self.ranges = ranges;
        n as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph() -> FallGlyph {
        FallGlyph {
            cell: GridCell::default(),
            zerowidth: Vec::new(),
            line_id: 0,
            col: 0,
        }
    }

    fn item(handle: u64) -> FallItem {
        FallItem {
            pane: PaneId(0),
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            opacity: 1.0,
            glyph: handle,
        }
    }

    fn state_with(n: usize) -> (FallState, Vec<u64>) {
        let mut st = FallState::default();
        let mut g = GlyphCache::new(
            crate::text::TextSystem::with_chain(&crate::text::bundled_family(), None, 15.0, 2.0)
                .expect("fonts"),
        );
        let hs = (0..n)
            .map(|_| st.register(&mut g, PaneId(0), None, glyph()))
            .collect();
        (st, hs)
    }

    #[test]
    fn a_stale_handle_never_resolves_after_free_pop_reset_or_reuse() {
        let mut g = GlyphCache::new(
            crate::text::TextSystem::with_chain(&crate::text::bundled_family(), None, 15.0, 2.0)
                .expect("fonts"),
        );
        let (mut st, hs) = state_with(3);
        // Free the last slot (it is popped), keep the first.
        st.items = vec![item(hs[0])];
        st.retain_items();
        assert!(st.get(hs[0]).is_some());
        assert!(st.get(hs[1]).is_none() && st.get(hs[2]).is_none());
        // The index is reused (slot 1 was freed, then truncated: a new slot gets index 1).
        let again = st.register(&mut g, PaneId(0), None, glyph());
        assert_eq!(again & SLOT_MASK, hs[1] & SLOT_MASK, "same index");
        assert_ne!(again, hs[1], "different generation");
        assert!(st.get(again).is_some());
        assert!(
            st.get(hs[1]).is_none(),
            "the old handle does not alias the new glyph"
        );
        // A reset (everything gone) then reuse of every index.
        st.items.clear();
        st.retain_items();
        let fresh: Vec<u64> = (0..3)
            .map(|_| st.register(&mut g, PaneId(0), None, glyph()))
            .collect();
        for old in hs.iter().chain([&again]) {
            assert!(
                fresh.iter().all(|f| f != old),
                "a handle is never handed out twice"
            );
            assert!(st.get(*old).is_none(), "stale handle {old:#x} resolves");
        }
        st.release();
        let after: Vec<u64> = (0..3)
            .map(|_| st.register(&mut g, PaneId(0), None, glyph()))
            .collect();
        for old in hs.iter().chain(&fresh) {
            assert!(
                st.get(*old).is_none(),
                "stale handle {old:#x} after release"
            );
        }
        assert!(after.iter().all(|h| st.get(*h).is_some()));
    }
}
