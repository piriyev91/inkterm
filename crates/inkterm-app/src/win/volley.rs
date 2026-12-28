//! The letters the hunter shot, in the window (`docs/specs/visitors.md` FR-VIS-10): their cells
//! are drawn blank while their glyphs fly in the falling-glyph layer (`win/fall.rs`), and whatever
//! changes the page brings them home at once. The text of the terminal is never touched.

use super::{Win, rid};
use crate::convert;
use crate::fall::{PaneGeo, effective_cell};
use crate::layout::tree::PaneId;
use crate::volley::{State, Volley, anchor, pick, pick_everywhere};
use inkterm_render::fall_gpu::{FallGlyph, FallItem};
use inkterm_render::grid::{GridCell, flags};
use inkterm_render::visitor::hunt::{self, MIN_SHOTS, PER_SHOT, Place};
use inkterm_render::wanderer::{self, Anchor};
use std::time::Instant;

impl Win {
    /// Whether letters may leave the page of pane `id`: not while it shows more than its text
    /// (search, a notice in the grid), and not where the ink shines by itself in the dark, which a
    /// flying glyph cannot do.
    pub(super) fn letters_may(&self, id: PaneId) -> bool {
        self.pane_ref(id)
            .is_some_and(|p| p.search.is_none() && p.hold.is_none())
            && !self.eff().glow
    }

    /// What the hunter would shoot at in pane `id` now.
    pub(crate) fn pick_letters(&self, id: PaneId) -> Option<Volley> {
        let (geo, _) = self.slot_geo(id)?;
        let pane = self.pane_ref(id).filter(|_| self.letters_may(id))?;
        let geo = PaneGeo::of(&geo);
        let a = anchor(&geo);
        let seed = super::wanderer::seed();
        let mut letters = pick(&pane.snap, &geo, hunt::zone(&a), seed);
        // Too few letters in his corner: search the whole sheet, the cursor's cell alone left
        // out; one target (three letters) is enough for him to come (D400).
        if letters.len() < MIN_SHOTS * PER_SHOT {
            let all = pick_everywhere(&pane.snap, &geo, seed ^ 0x9E37_79B9);
            if all.len() > letters.len() {
                letters = all;
            }
        }
        Some(Volley::new(id, letters))
    }

    /// Moves the letters to where they are in the visitor's frame drawn last. A key that was sent
    /// meanwhile, an open search or a hunter who fades out brings them home.
    pub(crate) fn letters_step(&mut self, now: Instant) {
        let Some(mut volley) = self.volley.take() else {
            return;
        };
        let stay = self.wan_input.get().is_none() && self.letters_may(volley.pane);
        let hunt = self
            .wan
            .hunt()
            .filter(|_| stay)
            .map(|(t, targets)| (t, targets.to_vec()));
        let geo = self.slot_geo(volley.pane).map(|g| PaneGeo::of(&g.0));
        let (Some((t, targets)), Some(geo)) = (hunt, geo) else {
            self.volley = Some(volley);
            self.letters_home(now);
            self.hand_fall();
            return;
        };
        let a = anchor(&geo);
        let scale = f64::from(geo.scale);
        let mut rows = Vec::new();
        volley.items.clear();
        for (i, l) in volley.letters.iter_mut().enumerate() {
            if matches!(l.state, State::Home) {
                continue;
            }
            let Some(hit) = hunt::hit_at(&targets, l.shot) else {
                continue;
            };
            let nth = i % PER_SHOT;
            // It comes to rest on the snow where it lands.
            let x = hunt::landing_x(i, nth, l.at, a.bottom);
            let floor = a.bottom + self.snow_under(&a, scale, x);
            match (hunt::place(i, nth, l.at, t, hit, floor), l.state) {
                (Place::Away([x, y, turn]), state) => {
                    let glyph = if let State::Away(glyph) = state {
                        glyph
                    } else {
                        let Some(glyph) = self.letter_glyph(volley.pane, l.row, l.col) else {
                            continue;
                        };
                        l.state = State::Away(glyph);
                        rows.push(l.row);
                        glyph
                    };
                    volley.items.push(FallItem {
                        pane: rid(volley.pane),
                        x: (x * scale) as f32,
                        y: (y * scale) as f32,
                        rotation: turn.to_radians() as f32,
                        opacity: 1.0,
                        glyph,
                    });
                }
                (Place::Home, State::Away(_)) => {
                    l.state = State::Home;
                    rows.push(l.row);
                }
                _ => {}
            }
        }
        rows.sort_unstable();
        rows.dedup();
        let pane = volley.pane;
        self.volley = Some(volley);
        for row in rows {
            self.draw_row(pane, row);
        }
        self.hand_fall();
    }

    /// The shift (pt, negative: up) of the ground onto the weather's snow under a letter at `x`.
    pub(super) fn snow_under(&self, a: &Anchor, scale: f64, x: f64) -> f64 {
        const HALF: f64 = 5.0;
        self.weather_area().map_or(0.0, |area| {
            let [x0, x1] = [x - HALF, x + HALF].map(|v| (v * scale) as f32);
            let depth = self.sky.depth(&area, scale as f32, x0, x1);
            wanderer::snow_floor(a, f64::from(depth), f64::from(area.y1) / scale, 0.0)
        })
    }

    /// Hands the glyph of a cell to the renderer, in its colour on the page.
    pub(super) fn letter_glyph(&mut self, id: PaneId, row: usize, col: usize) -> Option<u64> {
        let snap = &self.pane_ref(id)?.snap;
        let cell = snap.cell(row, col)?;
        let glyph = FallGlyph {
            cell: effective_cell(convert::convert_cell(cell, 0, &self.color_policy)),
            zerowidth: snap.zerowidth_of(cell).to_vec(),
            line_id: convert::line_id(snap.lines.get(row)?.id),
            col: u32::try_from(col).ok()?,
        };
        Some(self.renderer.fall_register(rid(id), glyph))
    }

    /// Converts `row` of pane `id` again, with blank cells where a letter is away.
    pub(super) fn draw_row(&mut self, id: PaneId, row: usize) {
        let Some((geo, _)) = self.slot_geo(id) else {
            return;
        };
        let invert = self.renderer.selection_colour().is_none();
        let away: Vec<usize> = self
            .volley
            .as_ref()
            .filter(|v| v.pane == id)
            .map_or_else(Vec::new, |v| v.away(row).collect());
        let blasted: Vec<usize> = self.blast.game.away(id, row).collect();
        let Some(slot) = self.panes.get(id).filter(|s| row < s.pane.snap.rows) else {
            return;
        };
        let Some(out) = self.renderer.add_pane(rid(id)).row_mut(row) else {
            return;
        };
        convert::row_into(
            &slot.pane.snap,
            row,
            geo.cols as usize,
            out,
            &self.color_policy,
            invert,
        );
        for col in away {
            if let Some(c) = out.cells.get_mut(col) {
                *c = GridCell::default();
            }
        }
        // A blasted cell keeps its background (FR-LB-5).
        for col in blasted {
            if let Some(c) = out.cells.get_mut(col) {
                *c = GridCell {
                    fg: c.fg,
                    bg: c.bg,
                    flags: c.flags & flags::REVERSE,
                    ..GridCell::default()
                };
            }
        }
    }

    /// Every letter is back in its cell with the next frame, and the volley is over.
    pub(crate) fn letters_home(&mut self, now: Instant) {
        let Some(volley) = self.volley.take() else {
            return;
        };
        for row in volley.rows() {
            self.draw_row(volley.pane, row);
        }
        let t = self.fall_time(now);
        self.wan.call_off(t);
        self.force_frame = true;
    }

    /// The page of pane `id` changed (D402): a letter whose cell still holds its character
    /// stays away and its cell is blanked again after the row was converted; only a letter
    /// whose cell changed goes home. The hunter is not called off by output.
    pub(crate) fn letters_changed(&mut self, id: PaneId, now: Instant) {
        let Some(v) = self.volley.as_mut().filter(|v| v.pane == id) else {
            return;
        };
        let Some(slot) = self.panes.get(id) else {
            return;
        };
        let mut rows = Vec::new();
        for l in &mut v.letters {
            if !matches!(l.state, State::Away(_)) {
                continue;
            }
            if slot
                .pane
                .snap
                .cell(l.row, l.col)
                .is_some_and(|c| c.ch == l.ch)
            {
                rows.push(l.row);
            } else {
                l.state = State::Home;
            }
        }
        rows.sort_unstable();
        rows.dedup();
        for row in rows {
            self.draw_row(id, row);
        }
        self.letters_step(now);
    }

    /// Gives the renderer everything that flies: the glyphs of the clears, the hunter's and those
    /// of the letter blast.
    pub(crate) fn hand_fall(&mut self) {
        let shot = self.volley.as_ref().map_or(&[][..], |v| &v.items);
        let blasted = &self.blast.items[..];
        if shot.is_empty() && blasted.is_empty() {
            self.renderer.set_fall(self.fall.items());
        } else {
            self.renderer
                .set_fall(&[self.fall.items(), shot, blasted].concat());
        }
    }
}
