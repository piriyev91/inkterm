//! Per-pane image store: pixel buffers, placements anchored to line id + column, LRU eviction
//! at the memory limit and the delete operations of the kitty protocol.

use std::collections::HashMap;
use std::sync::Arc;

use super::decode::DecodedImage;
use super::limits::{ImageError, ImageLimits};
use crate::types::{ImageCrop, ImagePlacement, LineId};

/// First id handed out to images the client did not name (kitty `i`); client ids are
/// expected below it.
const AUTO_ID_BASE: u32 = 1 << 31;
/// Placements kept per pane; older ones are dropped first.
const MAX_PLACEMENTS: usize = 8192;

#[derive(Debug)]
struct StoredImage {
    number: Option<u32>,
    generation: u32,
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
    last_used: u64,
}

/// A placement request or stored placement. `cols` and `rows` are the resolved cell span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub image_id: u32,
    /// Client placement id (kitty `p`); re-placing with the same pair replaces.
    pub placement_id: Option<u32>,
    pub line: LineId,
    pub col: usize,
    pub cols: u16,
    pub rows: u16,
    pub offset_x: u32,
    pub offset_y: u32,
    pub crop: ImageCrop,
    /// Destination size in device pixels (see `ImagePlacement::dest_w`).
    pub dest_w: u32,
    pub dest_h: u32,
    /// Explicit span in cells (kitty `c`/`r`, iTerm2 cells or `%`, D97); `None` = natural size.
    pub span: Option<(u16, u16)>,
    /// With a span: aspect-fit the image inside the box (iTerm2 `preserveAspectRatio`, D97).
    pub preserve_aspect: bool,
    pub z: i32,
}

impl Placement {
    /// The placement covers a cell of `line` in columns `from..to`.
    pub fn overlaps_span(&self, line: LineId, from: usize, to: usize) -> bool {
        ImageStore::covers_line(self, line)
            && self.col < to
            && self.col.saturating_add(usize::from(self.cols)) > from
    }

    /// The placement covers a row of `screen` whose id is in `lo..=hi`.
    pub fn overlaps_ids(&self, screen: crate::types::Screen, lo: u64, hi: u64) -> bool {
        self.line.screen == screen
            && self.line.value <= hi
            && self.line.value.saturating_add(u64::from(self.rows)) > lo
    }
}

/// What `delete` removes. `free` also frees the pixel data of affected images that have no
/// placement left (kitty upper-case delete keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteSpec {
    /// All placements.
    All { free: bool },
    /// Placements of an image id, optionally only one placement id.
    Id {
        id: u32,
        placement: Option<u32>,
        free: bool,
    },
    /// Placements of images with an id in `lo..=hi` (kitty `d=r`).
    IdRange { lo: u32, hi: u32, free: bool },
    /// Placements of the newest image with this number (kitty `I`).
    Number {
        number: u32,
        placement: Option<u32>,
        free: bool,
    },
    /// Placements covering a cell (the cursor cell for "at cursor"), optionally only at `z`.
    Cell {
        line: LineId,
        col: usize,
        z: Option<i32>,
        free: bool,
    },
    /// Placements covering a column.
    Column { col: usize, free: bool },
    /// Placements covering a line.
    Row { line: LineId, free: bool },
    /// Placements with this z-index.
    Z { z: i32, free: bool },
}

/// Images and placements of one pane.
#[derive(Debug)]
pub struct ImageStore {
    limits: ImageLimits,
    images: HashMap<u32, StoredImage>,
    placements: Vec<Placement>,
    next_auto: u32,
    next_generation: u32,
    clock: u64,
    bytes: usize,
}

impl ImageStore {
    pub fn new(limits: ImageLimits) -> Self {
        Self {
            limits,
            images: HashMap::new(),
            placements: Vec::new(),
            next_auto: AUTO_ID_BASE,
            next_generation: 1,
            clock: 0,
            bytes: 0,
        }
    }

    pub fn limits(&self) -> &ImageLimits {
        &self.limits
    }

    /// Applies new limits (config reload). Evicts at once when the memory limit shrank.
    pub fn set_limits(&mut self, limits: ImageLimits) {
        self.limits = limits;
        self.evict_to(self.limits.memory_limit, None);
    }

    pub fn used_bytes(&self) -> usize {
        self.bytes
    }

    pub fn image_count(&self) -> usize {
        self.images.len()
    }

    pub fn placement_count(&self) -> usize {
        self.placements.len()
    }

    pub fn has_image(&self, id: u32) -> bool {
        self.images.contains_key(&id)
    }

    /// Id of the newest image stored under this client number.
    pub fn id_for_number(&self, number: u32) -> Option<u32> {
        self.images
            .iter()
            .filter(|(_, i)| i.number == Some(number))
            .max_by_key(|(_, i)| i.generation)
            .map(|(id, _)| *id)
    }

    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// Stores an image. `id` is the client id (kitty `i`); `None` allocates one. An existing
    /// id replaces the image: its placements are removed and the generation changes. `number` is the client number
    /// (kitty `I`). Least recently used images are evicted to stay within the memory limit;
    /// the new image is never evicted by its own insertion.
    pub fn insert(
        &mut self,
        id: Option<u32>,
        number: Option<u32>,
        img: DecodedImage,
    ) -> Result<u32, ImageError> {
        self.limits.check_dims(img.width, img.height)?;
        let expected = img.width as usize * img.height as usize * 4;
        if img.rgba.len() != expected {
            return Err(ImageError::Invalid);
        }
        let size = img.rgba.len();
        if size > self.limits.memory_limit {
            return Err(ImageError::TooLarge);
        }
        let id = match id.filter(|i| *i != 0) {
            Some(i) => i,
            None => self.alloc_id(),
        };
        // Release the old buffer of a replaced id before measuring.
        if let Some(old) = self.images.remove(&id) {
            self.bytes -= old.pixels.len();
            // Transmitting an existing id replaces the image and removes its placements
            // (kitty behaviour).
            self.placements.retain(|p| p.image_id != id);
        }
        self.evict_to(self.limits.memory_limit - size, Some(id));
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let last_used = self.tick();
        self.bytes += size;
        self.images.insert(
            id,
            StoredImage {
                number,
                generation,
                width: img.width,
                height: img.height,
                pixels: Arc::from(img.rgba),
                last_used,
            },
        );
        Ok(id)
    }

    fn alloc_id(&mut self) -> u32 {
        loop {
            let id = self.next_auto;
            self.next_auto = if self.next_auto == u32::MAX {
                AUTO_ID_BASE
            } else {
                self.next_auto + 1
            };
            if !self.images.contains_key(&id) {
                return id;
            }
        }
    }

    /// Evicts least recently used images until at most `target` bytes remain. `keep` is never
    /// evicted. Placements of evicted images go with them.
    fn evict_to(&mut self, target: usize, keep: Option<u32>) {
        while self.bytes > target {
            let victim = self
                .images
                .iter()
                .filter(|(id, _)| Some(**id) != keep)
                .min_by_key(|(_, i)| i.last_used)
                .map(|(id, _)| *id);
            let Some(victim) = victim else { break };
            self.remove_image(victim);
        }
    }

    fn remove_image(&mut self, id: u32) {
        if let Some(img) = self.images.remove(&id) {
            self.bytes -= img.pixels.len();
        }
        self.placements.retain(|p| p.image_id != id);
    }

    /// Pixel size of a stored image.
    pub fn image_size(&self, id: u32) -> Option<(u32, u32)> {
        self.images.get(&id).map(|i| (i.width, i.height))
    }

    /// Adds a placement. Fails with `NotFound` for an unknown image. A placement with the
    /// same image id and placement id replaces the earlier one.
    pub fn place(&mut self, p: Placement) -> Result<(), ImageError> {
        let now = self.tick();
        let img = self
            .images
            .get_mut(&p.image_id)
            .ok_or(ImageError::NotFound)?;
        img.last_used = now;
        if p.crop.w == 0
            || p.crop.h == 0
            || p.crop.x.saturating_add(p.crop.w) > img.width
            || p.crop.y.saturating_add(p.crop.h) > img.height
            || p.cols == 0
            || p.rows == 0
            || p.dest_w == 0
            || p.dest_h == 0
        {
            return Err(ImageError::Invalid);
        }
        if let Some(pid) = p.placement_id.filter(|p| *p != 0) {
            self.placements
                .retain(|q| !(q.image_id == p.image_id && q.placement_id == Some(pid)));
        }
        if self.placements.len() >= MAX_PLACEMENTS {
            self.placements.remove(0);
        }
        self.placements.push(p);
        Ok(())
    }

    /// Marks an image as recently used (it was drawn).
    pub fn touch(&mut self, id: u32) {
        let now = self.tick();
        if let Some(img) = self.images.get_mut(&id) {
            img.last_used = now;
        }
    }

    fn covers(p: &Placement, line: LineId, col: usize) -> bool {
        Self::covers_line(p, line)
            && col >= p.col
            && col < p.col.saturating_add(usize::from(p.cols))
    }

    fn covers_line(p: &Placement, line: LineId) -> bool {
        p.line.screen == line.screen
            && line.value >= p.line.value
            && line.value < p.line.value.saturating_add(u64::from(p.rows))
    }

    /// Removes placements per `spec`; with `free` also their images when unreferenced.
    /// Returns the number of placements removed.
    pub fn delete(&mut self, spec: &DeleteSpec) -> usize {
        let (free, number_id) = match spec {
            DeleteSpec::All { free }
            | DeleteSpec::Id { free, .. }
            | DeleteSpec::IdRange { free, .. }
            | DeleteSpec::Cell { free, .. }
            | DeleteSpec::Column { free, .. }
            | DeleteSpec::Row { free, .. }
            | DeleteSpec::Z { free, .. } => (*free, None),
            DeleteSpec::Number { number, free, .. } => (*free, self.id_for_number(*number)),
        };
        let matches = |p: &Placement| match *spec {
            DeleteSpec::All { .. } => true,
            DeleteSpec::Id { id, placement, .. } => {
                p.image_id == id
                    && placement.is_none_or(|pid| pid == 0 || p.placement_id == Some(pid))
            }
            DeleteSpec::IdRange { lo, hi, .. } => (lo..=hi).contains(&p.image_id),
            DeleteSpec::Number { placement, .. } => {
                Some(p.image_id) == number_id
                    && placement.is_none_or(|pid| pid == 0 || p.placement_id == Some(pid))
            }
            DeleteSpec::Cell { line, col, z, .. } => {
                Self::covers(p, line, col) && z.is_none_or(|z| z == p.z)
            }
            DeleteSpec::Column { col, .. } => {
                col >= p.col && col < p.col.saturating_add(usize::from(p.cols))
            }
            DeleteSpec::Row { line, .. } => Self::covers_line(p, line),
            DeleteSpec::Z { z, .. } => p.z == z,
        };
        let mut touched: Vec<u32> = Vec::new();
        self.placements.retain(|p| {
            if matches(p) {
                touched.push(p.image_id);
                false
            } else {
                true
            }
        });
        let removed = touched.len();
        if free {
            match spec {
                DeleteSpec::Id { id, .. } => touched.push(*id),
                DeleteSpec::Number { .. } => touched.extend(number_id),
                DeleteSpec::IdRange { lo, hi, .. } => {
                    touched.extend(
                        self.images
                            .keys()
                            .copied()
                            .filter(|i| (*lo..=*hi).contains(i)),
                    );
                }
                DeleteSpec::All { .. } => touched.extend(self.images.keys().copied()),
                _ => {}
            }
            touched.sort_unstable();
            touched.dedup();
            for id in touched {
                if !self.placements.iter().any(|p| p.image_id == id) {
                    self.remove_image(id);
                }
            }
        }
        removed
    }

    /// Drops every placement anchored on `line` in columns `from..to` (cells erased or
    /// overwritten by text). Returns the number removed.
    pub fn remove_anchored(&mut self, line: LineId, from: usize, to: usize) -> usize {
        let before = self.placements.len();
        self.placements
            .retain(|p| !(p.line == line && p.col >= from && p.col < to));
        before - self.placements.len()
    }

    /// Keeps the placements for which `keep` returns true (reflow, scrollback eviction, screen
    /// switches). Images stay stored. Returns the number removed.
    pub fn retain_placements(&mut self, mut keep: impl FnMut(&Placement) -> bool) -> usize {
        let before = self.placements.len();
        self.placements.retain(|p| keep(p));
        before - self.placements.len()
    }

    /// The stored placements, oldest first.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// Removes and returns the placements for which `hit` is true (erased cells). Images stay.
    pub fn drain_placements(&mut self, mut hit: impl FnMut(&Placement) -> bool) -> Vec<Placement> {
        let mut removed = Vec::new();
        self.placements.retain(|p| {
            if hit(p) {
                removed.push(*p);
                false
            } else {
                true
            }
        });
        removed
    }

    /// Removes all images and placements.
    pub fn clear(&mut self) {
        self.images.clear();
        self.placements.clear();
        self.bytes = 0;
    }

    /// Render view of the placements accepted by `visible`, in insertion order.
    pub fn views(&self, mut visible: impl FnMut(&Placement) -> bool) -> Vec<ImagePlacement> {
        self.placements
            .iter()
            .filter(|p| visible(p))
            .filter_map(|p| {
                let img = self.images.get(&p.image_id)?;
                Some(ImagePlacement {
                    image_id: p.image_id,
                    generation: img.generation,
                    pixels: Arc::clone(&img.pixels),
                    width: img.width,
                    height: img.height,
                    line: p.line,
                    col: p.col,
                    cols: p.cols,
                    rows: p.rows,
                    offset_x: p.offset_x,
                    offset_y: p.offset_y,
                    crop: p.crop,
                    dest_w: p.dest_w,
                    dest_h: p.dest_h,
                    span: p.span,
                    preserve_aspect: p.preserve_aspect,
                    z: p.z,
                })
            })
            .collect()
    }
}
