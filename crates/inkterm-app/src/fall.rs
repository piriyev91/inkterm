//! Clear-screen letter fall, application side (`docs/specs/clear-fall.md`): turns the engine's
//! [`ClearSnapshot`]s into physics triggers (FR-FX-3, D174), advances the window's [`Fall`]
//! every frame, gates the landing ticks (FR-FX-6), and follows the switches and the lifecycle
//! table (FR-FX-7, FR-FX-9).
//!
//! Pure of AppKit, winit and wgpu: the window passes in what it knows (pane geometry, the
//! frame time, the sound gates) and takes out the draw list and the ticks. Reduce Motion comes
//! in through the [`MotionPolicy`] seam (`a11y::SystemMotion` in production); nothing in this
//! file calls AppKit.

use std::collections::{HashMap, VecDeque};

use inkterm_render::fall::{Fall, Frame, GlyphIn, Rect, Trigger};
use inkterm_render::fall_gpu::{FallGlyph, FallItem};
use inkterm_render::grid::{GridCell, flags};
use inkterm_render::model::geometry::Geometry;
use inkterm_render::model::palette::TermColor;
use inkterm_render::window::PaneId as RenderPane;
use inkterm_term::ClearSnapshot;

use crate::cli::Effects;
use crate::convert::{self, ColorPolicy};

/// Where the app reads "Reduce motion" (FR-FX-7): a value passed in, never a direct AppKit
/// call in the fall code. Production: `a11y::SystemMotion`; tests set it.
pub(crate) trait MotionPolicy {
    /// Reduce Motion is on (the system setting or `--reduce-motion`).
    fn reduce_motion(&self) -> bool;
}

/// Tag of a glyph handle: the glyph belongs to a user-caused trigger (FR-FX-6). The renderer
/// reads only its low 48 bits (slot and generation).
const USER_TAG: u64 = 1 << 62;
/// Landing ticks per second per window (FR-FX-6).
const LANDS_PER_SECOND: usize = 30;
/// `clamp(vy / 1200, 0.2, 1.0)`: the impact factor of a landing tick.
const IMPACT_REF: f32 = 1200.0;

/// Geometry of one pane as the fall needs it (window px; `scale` px per point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PaneGeo {
    pub scale: f32,
    pub sheet_x: f32,
    pub sheet_y: f32,
    pub sheet_w: f32,
    pub sheet_h: f32,
    pub grid_x: f32,
    pub grid_y: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub cols: u32,
    pub rows: u32,
}

impl PaneGeo {
    pub(crate) fn of(g: &Geometry) -> Self {
        Self {
            scale: g.scale.max(f32::EPSILON),
            sheet_x: g.sheet.x0,
            sheet_y: g.sheet.y0,
            sheet_w: g.sheet.w(),
            sheet_h: g.sheet.h(),
            grid_x: g.grid_x,
            grid_y: g.grid_y,
            cell_w: g.cell_w,
            cell_h: g.cell_h,
            cols: g.cols,
            rows: g.rows,
        }
    }

    /// The sheet in points: floor and walls of the physics.
    fn rect(&self) -> Rect {
        Rect {
            w: self.sheet_w / self.scale,
            h: self.sheet_h / self.scale,
        }
    }
}

/// The window-level gates of a landing tick that the driver cannot know (FR-FX-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SoundGates {
    /// `sound.enabled`.
    pub sound_enabled: bool,
    /// Muted by Secure Keyboard Entry with `sound.mute_on_secure_input`.
    pub secure_muted: bool,
    /// The window is the key window of the active app.
    pub key_window: bool,
}

/// What a frame step asks of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Step {
    /// A frame must be rendered (glyphs to draw, or the last ones just left).
    pub draw: bool,
    /// More frames follow: the window requests the next redraw (no timer while idle).
    pub more: bool,
}

/// Per-window state of the letter fall.
pub(crate) struct FallDriver {
    cfg: Effects,
    reduced: bool,
    fall: Fall,
    frame: Frame,
    items: Vec<FallItem>,
    panes: HashMap<u32, PaneGeo>,
    /// Times (s) of the landing ticks of the last second (30 per second cap).
    lands: VecDeque<f64>,
    /// The last step drew glyphs (one more frame must clear them).
    drew: bool,
}

impl FallDriver {
    pub(crate) fn new(cfg: Effects, reduce_motion: bool) -> Self {
        Self {
            cfg,
            reduced: reduce_motion,
            fall: Fall::new(),
            frame: Frame::default(),
            items: Vec::new(),
            panes: HashMap::new(),
            lands: VecDeque::new(),
            drew: false,
        }
    }

    /// The effect runs: `effects.enabled` and Reduce Motion off (FR-FX-7). This is what the
    /// panes' `fall_wanted` follows.
    pub(crate) fn wanted(&self) -> bool {
        self.cfg.enabled && !self.reduced
    }

    /// `effects.max_glyphs`, handed to every pane's engine hook.
    pub(crate) fn max_glyphs(&self) -> usize {
        self.cfg.params.max_glyphs
    }

    /// The glyphs of the frame stepped last.
    pub(crate) fn items(&self) -> &[FallItem] {
        &self.items
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.fall.is_idle()
    }

    /// New `[effects]` settings (live reload). `enabled` and `sound` act at once, the physics
    /// keys from the next trigger; turning the effect off mid-fall freezes it (FR-FX-7).
    pub(crate) fn set_config(&mut self, cfg: Effects, now: f64) {
        let was = self.wanted();
        self.cfg = cfg;
        if was && !self.wanted() {
            self.fall.freeze(now);
        }
    }

    /// Reduce Motion changed (read through the [`MotionPolicy`] seam).
    pub(crate) fn set_reduced(&mut self, reduced: bool, now: f64) {
        let was = self.wanted();
        self.reduced = reduced;
        if was && !self.wanted() {
            self.fall.freeze(now);
        }
    }

    /// Reads the policy and applies it.
    pub(crate) fn sync_motion(&mut self, policy: &dyn MotionPolicy, now: f64) {
        self.set_reduced(policy.reduce_motion(), now);
    }

    /// Geometry of a drawn pane; a changed sheet moves the floor and walls from the next step
    /// and pulls glyphs now outside back in (FR-FX-9).
    pub(crate) fn set_pane(&mut self, pane: u32, geo: PaneGeo) {
        let old = self.panes.insert(pane, geo);
        // A changed sheet (or cell grid) moves the floor and walls; resizing is idempotent.
        if old.is_some_and(|o| o != geo) {
            self.fall.resize(pane, geo.rect());
        }
    }

    /// Tab switch, hidden or zoomed-out pane, pane close: its glyphs go at once.
    pub(crate) fn end_pane(&mut self, pane: u32) {
        self.fall.end_pane(pane);
        self.panes.remove(&pane);
    }

    /// Occlusion, minimise, hotkey hide, font zoom, scale change, atlas rebuild.
    pub(crate) fn end_all(&mut self) {
        self.fall.end_all();
    }

    /// Applies the clear snapshots a pane published (FR-FX-3, D174): `t0` is this frame's time
    /// `now`. A snapshot is dropped when the effect is not wanted or its grid differs from the
    /// pane's current size. `register` hands a glyph to the renderer and returns its handle.
    /// Returns the number of triggers started.
    pub(crate) fn apply(
        &mut self,
        now: f64,
        pane: u32,
        snaps: &[ClearSnapshot],
        policy: &ColorPolicy,
        register: &mut dyn FnMut(u32, FallGlyph) -> u64,
    ) -> usize {
        let Some(geo) = self.panes.get(&pane).copied() else {
            return 0;
        };
        let mut started = 0;
        for snap in snaps {
            if !self.wanted()
                || u32::from(snap.cols) != geo.cols
                || u32::from(snap.lines) != geo.rows
            {
                continue;
            }
            let (glyphs, handles) = convert_snapshot(snap, &geo, policy, pane, register);
            if glyphs.is_empty() {
                continue;
            }
            self.fall.add_trigger(&Trigger {
                pane,
                serial: snap.serial,
                t0: now,
                rect: geo.rect(),
                rows: geo.rows,
                glyphs: &glyphs,
                params: self.cfg.params,
            });
            let _ = handles;
            started += 1;
        }
        started
    }

    /// Advances to frame time `now`: physics, the draw list, and the landing ticks of this
    /// frame. `land` plays one tick with the impact factor.
    pub(crate) fn step(
        &mut self,
        now: f64,
        gates: SoundGates,
        land: &mut dyn FnMut(f32),
    ) -> (Step, &[FallItem]) {
        self.fall.advance(now, &mut self.frame);
        self.items.clear();
        for i in &self.frame.instances {
            let Some(g) = self.panes.get(&i.pane) else {
                continue;
            };
            self.items.push(FallItem {
                pane: RenderPane(i.pane),
                x: g.sheet_x + i.x * g.scale,
                y: g.sheet_y + i.y * g.scale,
                rotation: i.rotation,
                opacity: i.opacity,
                glyph: i.handle,
            });
        }
        let ticks =
            self.cfg.sound && gates.sound_enabled && !gates.secure_muted && gates.key_window;
        while self.lands.front().is_some_and(|t| now - t >= 1.0) {
            self.lands.pop_front();
        }
        if ticks {
            for im in &self.frame.impacts {
                if im.handle & USER_TAG == 0 || self.lands.len() >= LANDS_PER_SECOND {
                    continue;
                }
                self.lands.push_back(now);
                land((im.vy / IMPACT_REF).clamp(0.2, 1.0));
            }
        }
        let draw = !self.items.is_empty() || self.drew;
        self.drew = !self.items.is_empty();
        let step = Step {
            draw,
            more: !self.fall.is_idle(),
        };
        (step, &self.items)
    }
}

/// One snapshot as physics input (glyph boxes in points, pane-local) and the renderer's glyph
/// handles (FR-FX-3: effective colours through the same function pass A uses).
fn convert_snapshot(
    snap: &ClearSnapshot,
    geo: &PaneGeo,
    policy: &ColorPolicy,
    pane: u32,
    register: &mut dyn FnMut(u32, FallGlyph) -> u64,
) -> (Vec<GlyphIn>, Vec<u64>) {
    let mut glyphs = Vec::with_capacity(snap.glyphs.len());
    let mut handles = Vec::with_capacity(snap.glyphs.len());
    let tag = if snap.user_caused { USER_TAG } else { 0 };
    for g in &snap.glyphs {
        let zw = snap
            .zerowidth
            .get(g.cell.zw_start as usize..g.cell.zw_start as usize + usize::from(g.cell.zw_len))
            .unwrap_or_default();
        let cell = effective_cell(convert::convert_cell(&g.cell, 0, policy));
        let wide = cell.flags & flags::WIDE != 0;
        let handle = register(
            pane,
            FallGlyph {
                cell,
                zerowidth: zw.to_vec(),
                line_id: convert::line_id(g.line_id),
                col: u32::from(g.col),
            },
        );
        let w = geo.cell_w * if wide { 2.0 } else { 1.0 };
        glyphs.push(GlyphIn {
            x: (geo.grid_x + f32::from(g.col) * geo.cell_w - geo.sheet_x) / geo.scale,
            y: (geo.grid_y + f32::from(g.line) * geo.cell_h - geo.sheet_y) / geo.scale,
            w: w / geo.scale,
            h: geo.cell_h / geo.scale,
            row: u32::from(g.line),
            handle: handle | tag,
        });
        handles.push(handle | tag);
    }
    (glyphs, handles)
}

/// The cell as the falling glyph is drawn: its effective ink colour on bare paper. The cell's
/// background wash vanishes with the clear, so it is dropped (no contrast guard against a wash
/// that is gone). A reverse-video cell (SGR 7) takes its background colour as ink when it has
/// one, else keeps its foreground (a paper-coloured glyph on paper would be invisible); the
/// flag stays, it only feeds the ink seed.
pub(crate) fn effective_cell(mut c: GridCell) -> GridCell {
    if c.flags & flags::REVERSE != 0 && c.bg != TermColor::Default {
        c.fg = c.bg;
    }
    c.bg = TermColor::Default;
    c.underline = None;
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_term::{Cell, CellFlags, ClearGlyph, Color, LineId, NamedColor, Rgb, Screen};

    fn geo() -> PaneGeo {
        PaneGeo {
            scale: 2.0,
            sheet_x: 20.0,
            sheet_y: 10.0,
            sheet_w: 400.0,
            sheet_h: 240.0,
            grid_x: 40.0,
            grid_y: 30.0,
            cell_w: 16.0,
            cell_h: 32.0,
            cols: 20,
            rows: 6,
        }
    }

    fn glyph(line: u16, col: u16, ch: char) -> ClearGlyph {
        ClearGlyph {
            line,
            col,
            line_id: LineId {
                screen: Screen::Primary,
                value: 100 + u64::from(line),
            },
            cell: Cell {
                ch,
                ..Cell::default()
            },
        }
    }

    fn snap(glyphs: Vec<ClearGlyph>, serial: u64, user: bool) -> ClearSnapshot {
        ClearSnapshot {
            cols: 20,
            lines: 6,
            glyphs,
            zerowidth: Vec::new(),
            serial,
            user_caused: user,
        }
    }

    fn effects() -> Effects {
        Effects::default()
    }

    const GATES: SoundGates = SoundGates {
        sound_enabled: true,
        secure_muted: false,
        key_window: true,
    };

    fn row(line: u16, n: u16) -> Vec<ClearGlyph> {
        (0..n).map(|c| glyph(line, c, 'x')).collect()
    }

    /// A registry that records glyphs and hands out sequential handles.
    struct Reg(Vec<FallGlyph>);
    impl Reg {
        fn f(&mut self) -> impl FnMut(u32, FallGlyph) -> u64 + '_ {
            |_, g| {
                self.0.push(g);
                (self.0.len() - 1) as u64
            }
        }
    }

    fn driver_with(snaps: &[ClearSnapshot], cfg: Effects, reg: &mut Reg) -> FallDriver {
        let mut d = FallDriver::new(cfg, false);
        d.set_pane(1, geo());
        d.apply(0.0, 1, snaps, &ColorPolicy::default(), &mut reg.f());
        d
    }

    #[test]
    fn fall_snapshot_content_effective_colour() {
        // Raw cells in, effective colours out through convert.rs (FR-FX-3).
        let red = Color::Rgb(Rgb { r: 200, g: 0, b: 0 });
        let blue = Color::Rgb(Rgb { r: 0, g: 0, b: 200 });
        let mut cells = vec![
            glyph(0, 0, 'a'),
            glyph(0, 1, 'b'),
            glyph(0, 2, 'c'),
            glyph(0, 3, '\u{4e2d}'),
            glyph(0, 4, 'e'),
        ];
        cells[1].cell.flags = CellFlags::BOLD;
        cells[1].cell.fg = Color::Indexed(1);
        cells[2].cell.flags = CellFlags::INVERSE;
        cells[2].cell.fg = red;
        cells[2].cell.bg = blue;
        cells[3].cell.flags = CellFlags::WIDE_CHAR;
        // Reverse with the paper as background keeps the ink colour.
        cells[4].cell.flags = CellFlags::INVERSE;
        cells[4].cell.fg = red;
        cells[4].cell.bg = Color::Named(NamedColor::Background);
        let mut s = snap(cells, 0, false);
        s.zerowidth = vec!['\u{301}'];
        s.glyphs[0].cell.zw_start = 0;
        s.glyphs[0].cell.zw_len = 1;
        let policy = ColorPolicy {
            bold_is_bright: true,
            ..ColorPolicy::default()
        };
        let mut reg = Reg(Vec::new());
        let mut d = FallDriver::new(effects(), false);
        d.set_pane(1, geo());
        assert_eq!(d.apply(0.0, 1, &[s], &policy, &mut reg.f()), 1);
        let g = &reg.0;
        assert_eq!(
            g[0].zerowidth,
            ['\u{301}'],
            "combining mark kept with its base"
        );
        assert_eq!(g[0].cell.fg, TermColor::Default);
        assert_eq!(g[1].cell.fg, TermColor::Indexed(9), "bold is bright");
        assert_eq!(
            g[2].cell.fg,
            TermColor::Rgb(0, 0, 200),
            "reverse: the background is the ink"
        );
        assert_eq!(g[2].cell.bg, TermColor::Default, "the wash does not fall");
        assert_ne!(
            g[2].cell.flags & flags::REVERSE,
            0,
            "flag kept for the seed"
        );
        assert_ne!(g[3].cell.flags & flags::WIDE, 0);
        assert_eq!(g[4].cell.fg, TermColor::Rgb(200, 0, 0));
        assert_eq!(g[0].line_id, 100);
        assert_eq!(g[0].col, 0);
        assert_eq!(g[3].col, 3, "wide glyph once, at its leading cell");
    }

    #[test]
    fn glyph_boxes_are_pane_local_points() {
        let mut reg = Reg(Vec::new());
        let s = snap(vec![glyph(2, 3, 'x')], 0, false);
        let mut d = driver_with(&[s], effects(), &mut reg);
        let mut nop = |_: f32| {};
        let (step, items) = d.step(0.0, GATES, &mut nop);
        assert!(step.draw && step.more);
        let it = items[0];
        // x: (40 + 3 * 16 - 20) / 2 = 34 pt left edge, +4 pt half width = 38 pt; window px:
        // 20 + 38 * 2 = 96. y: (30 + 2 * 32 - 10) / 2 = 42 pt top, +8 = 50 pt -> 10 + 100.
        // The glyph waits motionless until its delay, so t = 0 is the cell position.
        assert!((it.x - 96.0).abs() < 1e-3, "{}", it.x);
        assert!((it.y - 110.0).abs() < 1e-3, "{}", it.y);
        assert!(it.rotation.abs() < f32::EPSILON);
        assert!((it.opacity - 1.0).abs() < 1e-6);
    }

    #[test]
    fn size_mismatch_and_unwanted_snapshots_are_dropped() {
        let mut reg = Reg(Vec::new());
        let mut bad = snap(row(0, 3), 0, false);
        bad.cols = 21;
        let mut d = driver_with(&[bad], effects(), &mut reg);
        assert!(d.is_idle(), "D174: size mismatch dropped");
        let mut bad = snap(row(0, 3), 0, false);
        bad.lines = 5;
        assert_eq!(
            d.apply(0.0, 1, &[bad], &ColorPolicy::default(), &mut reg.f()),
            0
        );
        let off = Effects {
            enabled: false,
            ..effects()
        };
        let d = driver_with(&[snap(row(0, 3), 0, false)], off, &mut reg);
        assert!(d.is_idle() && !d.wanted());
        // Unknown pane (not drawn): nothing.
        let mut d = FallDriver::new(effects(), false);
        assert_eq!(
            d.apply(
                0.0,
                9,
                &[snap(row(0, 3), 0, false)],
                &ColorPolicy::default(),
                &mut reg.f()
            ),
            0
        );
    }

    fn live(d: &mut FallDriver, now: f64) -> usize {
        let mut nop = |_: f32| {};
        d.step(now, GATES, &mut nop).1.len()
    }

    #[test]
    fn fall_lifecycle() {
        let mut reg = Reg(Vec::new());
        let snaps = [snap(row(5, 10), 0, false)];
        let two_panes = |reg: &mut Reg| {
            let mut d = FallDriver::new(effects(), false);
            d.set_pane(1, geo());
            d.set_pane(2, geo());
            d.apply(0.0, 1, &snaps, &ColorPolicy::default(), &mut reg.f());
            d.apply(0.0, 2, &snaps, &ColorPolicy::default(), &mut reg.f());
            d
        };
        // Tab switch / pane close / hidden pane: that pane's glyphs go at once.
        let mut d = two_panes(&mut reg);
        assert_eq!(live(&mut d, 0.0), 20);
        d.end_pane(1);
        assert_eq!(live(&mut d, 0.05), 10);
        // Occlusion, minimise, hotkey hide, font zoom, scale change, atlas rebuild.
        d.end_all();
        let mut nop = |_: f32| {};
        let (step, items) = d.step(0.1, GATES, &mut nop);
        assert!(items.is_empty());
        assert!(step.draw, "one frame removes them");
        assert!(!step.more);
        let (step, _) = d.step(0.11, GATES, &mut nop);
        assert!(!step.draw && !step.more, "then idle");
        // Resize: glyphs are moved inside the new, smaller box and stay there.
        let mut d = two_panes(&mut reg);
        let small = PaneGeo {
            sheet_w: 100.0,
            sheet_h: 60.0,
            ..geo()
        };
        d.set_pane(1, small);
        let mut nop = |_: f32| {};
        let (_, items) = d.step(0.0, GATES, &mut nop);
        for it in items.iter().filter(|i| i.pane == RenderPane(1)) {
            assert!(
                it.x >= small.sheet_x && it.x <= small.sheet_x + small.sheet_w,
                "{it:?}"
            );
            assert!(it.y <= small.sheet_y + small.sheet_h, "{it:?}");
        }
        // Reduce Motion or `enabled = false` mid-fall: frozen, opacity 0 after 150 ms.
        for via_config in [false, true] {
            let mut d = two_panes(&mut reg);
            let _ = live(&mut d, 0.5);
            let at = 0.5;
            if via_config {
                d.set_config(
                    Effects {
                        enabled: false,
                        ..effects()
                    },
                    at,
                );
            } else {
                d.set_reduced(true, at);
            }
            let pos = |d: &mut FallDriver, t: f64| {
                let mut nop = |_: f32| {};
                let (_, items) = d.step(t, GATES, &mut nop);
                items
                    .iter()
                    .map(|i| (i.x, i.y, i.rotation, i.opacity))
                    .collect::<Vec<_>>()
            };
            let a = pos(&mut d, 0.5);
            let b = pos(&mut d, 0.55);
            let c = pos(&mut d, 0.6);
            assert!(!a.is_empty());
            for ((p, q), r) in a.iter().zip(&b).zip(&c) {
                assert_eq!(
                    (p.0, p.1, p.2),
                    (q.0, q.1, q.2),
                    "no position change after the switch"
                );
                assert_eq!((p.0, p.1, p.2), (r.0, r.1, r.2));
                assert!(q.3 < p.3 && r.3 < q.3, "fading");
            }
            assert!(pos(&mut d, 0.5 + 0.151).is_empty(), "gone after 150 ms");
            assert!(d.is_idle());
            // A later clear while off is dropped.
            assert_eq!(
                d.apply(1.0, 1, &snaps, &ColorPolicy::default(), &mut reg.f()),
                0
            );
        }
    }

    struct Policy(bool);
    impl MotionPolicy for Policy {
        fn reduce_motion(&self) -> bool {
            self.0
        }
    }

    #[test]
    fn fall_reduce_motion_seam() {
        let mut reg = Reg(Vec::new());
        let mut d = FallDriver::new(effects(), false);
        d.set_pane(1, geo());
        assert!(d.wanted());
        d.sync_motion(&Policy(true), 0.0);
        assert!(
            !d.wanted(),
            "fall_wanted false: the hook does not run, the clear is instant"
        );
        assert_eq!(
            d.apply(
                0.0,
                1,
                &[snap(row(0, 4), 0, false)],
                &ColorPolicy::default(),
                &mut reg.f()
            ),
            0
        );
        d.sync_motion(&Policy(false), 0.1);
        assert!(d.wanted());
        assert_eq!(
            d.apply(
                0.2,
                1,
                &[snap(row(0, 4), 1, false)],
                &ColorPolicy::default(),
                &mut reg.f()
            ),
            1
        );
        // Flipping it live mid-fall freezes and fades in place.
        let _ = live(&mut d, 0.3);
        d.sync_motion(&Policy(true), 0.3);
        assert!(live(&mut d, 0.35) > 0);
        assert_eq!(live(&mut d, 0.46), 0);
    }

    #[test]
    fn fall_code_calls_no_appkit_directly() {
        // The fall code reads Reduce Motion only through the MotionPolicy seam; the production
        // source is `a11y::SystemMotion` (a11y.rs owns the AppKit call).
        let src = include_str!("fall.rs");
        let code: String = src
            .split("#[cfg(test)]")
            .next()
            .expect("non-test part")
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "objc2",
            "NSWorkspace",
            "AppKit",
            "a11y::read",
            "a11y::observe",
            "accessibilityDisplay",
        ] {
            assert!(!code.contains(needle), "fall.rs must not use {needle}");
        }
        let gpu = include_str!("../../inkterm-render/src/fall.rs");
        for needle in ["objc2", "NSWorkspace", "use winit"] {
            assert!(
                !gpu.contains(needle),
                "render fall.rs must not use {needle}"
            );
        }
        let glue = include_str!("win/fall.rs");
        for needle in ["objc2", "NSWorkspace", "a11y::read", "a11y::observe"] {
            assert!(!glue.contains(needle), "win/fall.rs must not use {needle}");
        }
        let a11y = include_str!("a11y.rs");
        assert!(
            a11y.contains("impl crate::fall::MotionPolicy for SystemMotion"),
            "the production seam"
        );
        assert!(
            a11y.contains("accessibilityDisplayShouldReduceMotion"),
            "the seam reads the system setting"
        );
    }

    fn user_snap(serial: u64, user: bool) -> ClearSnapshot {
        // Rows low on the screen so the bounces come early.
        let mut g = Vec::new();
        for l in 3..6 {
            g.extend(row(l, 20));
        }
        snap(g, serial, user)
    }

    /// Runs the fall at 60 Hz and returns the ticks (time, factor).
    fn run(d: &mut FallDriver, gates: SoundGates, from: f64, to: f64) -> Vec<(f64, f32)> {
        let mut out = Vec::new();
        let mut t = from;
        while t < to {
            let mut f = |k: f32| out.push((t, k));
            let _ = d.step(t, gates, &mut f);
            t += 1.0 / 60.0;
        }
        out
    }

    fn user_driver(cfg: Effects) -> FallDriver {
        let mut reg = Reg(Vec::new());
        driver_with(&[user_snap(0, true)], cfg, &mut reg)
    }

    #[test]
    fn fall_sound_gating() {
        let all = run(&mut user_driver(effects()), GATES, 0.0, 2.6);
        assert!(!all.is_empty(), "with every gate on there are ticks");
        // Limits: at most 30 in any rolling second, every factor in 0.2..=1.
        for (t, k) in &all {
            assert!((0.2..=1.0).contains(k), "{k}");
            let n = all.iter().filter(|(u, _)| *u > t - 1.0 && u <= t).count();
            assert!(n <= 30, "{n} ticks in one second");
        }
        let early = all.iter().filter(|(t, _)| *t < 1.0).count();
        assert_eq!(
            early, 30,
            "the first impacts of a burst win, the rest are silent"
        );
        // Each gate silences it.
        let cases: [(&str, Effects, SoundGates); 4] = [
            (
                "sound.enabled off",
                effects(),
                SoundGates {
                    sound_enabled: false,
                    ..GATES
                },
            ),
            (
                "effects.sound off",
                Effects {
                    sound: false,
                    ..effects()
                },
                GATES,
            ),
            (
                "secure input",
                effects(),
                SoundGates {
                    secure_muted: true,
                    ..GATES
                },
            ),
            (
                "background window",
                effects(),
                SoundGates {
                    key_window: false,
                    ..GATES
                },
            ),
        ];
        for (name, cfg, gates) in cases {
            assert!(
                run(&mut user_driver(cfg), gates, 0.0, 2.6).is_empty(),
                "{name}"
            );
        }
        // Flipping a gate mid-fall silences the rest at once.
        let mut d = user_driver(effects());
        let first = run(&mut d, GATES, 0.0, 0.5);
        assert!(!first.is_empty());
        let off = SoundGates {
            sound_enabled: false,
            ..GATES
        };
        assert!(run(&mut d, off, 0.5, 2.6).is_empty());
    }

    #[test]
    fn fall_sound_user_caused_only() {
        let mut reg = Reg(Vec::new());
        // User-caused: ticks. Program-written (OQ-FX-2): falls with no tick.
        let user = run(
            &mut driver_with(&[user_snap(0, true)], effects(), &mut reg),
            GATES,
            0.0,
            2.6,
        );
        let prog = run(
            &mut driver_with(&[user_snap(0, false)], effects(), &mut reg),
            GATES,
            0.0,
            2.6,
        );
        assert!(!user.is_empty());
        assert!(prog.is_empty());
        // The program-written fall still shows.
        let mut d = driver_with(&[user_snap(0, false)], effects(), &mut reg);
        assert_eq!(live(&mut d, 0.0), 60);
        // A merge of a silent and a user-caused trigger ticks only for the user-caused glyphs.
        let mut merged = driver_with(
            &[user_snap(0, false), user_snap(1, true)],
            effects(),
            &mut reg,
        );
        let both = run(&mut merged, GATES, 0.0, 2.6);
        let mut only_user = driver_with(&[user_snap(1, true)], effects(), &mut reg);
        let one = run(&mut only_user, GATES, 0.0, 2.6);
        assert!(!both.is_empty());
        // The silent trigger adds no tick of its own: the ticks are exactly those of the
        // user-caused trigger alone (same serial, same seed, same impacts).
        assert_eq!(both, one);
        // Tagging: only the user trigger's handles carry the tag.
        let mut r2 = Reg(Vec::new());
        let s = [user_snap(0, false), user_snap(1, true)];
        let (_, handles_a) =
            convert_snapshot(&s[0], &geo(), &ColorPolicy::default(), 1, &mut r2.f());
        let (_, handles_b) =
            convert_snapshot(&s[1], &geo(), &ColorPolicy::default(), 1, &mut r2.f());
        assert!(handles_a.iter().all(|h| h & USER_TAG == 0));
        assert!(handles_b.iter().all(|h| h & USER_TAG != 0));
    }

    #[test]
    fn fall_idle_after_end() {
        let mut reg = Reg(Vec::new());
        let mut d = driver_with(&[snap(row(5, 8), 0, false)], effects(), &mut reg);
        let mut nop = |_: f32| {};
        let mut t = 0.0;
        let mut last_more = true;
        while last_more {
            let (step, _) = d.step(t, GATES, &mut nop);
            last_more = step.more;
            t += 1.0 / 60.0;
            assert!(t < 4.0, "the effect ends");
        }
        // One frame removes the last glyphs, then nothing is asked for: no frames, no timer.
        let (step, items) = d.step(t, GATES, &mut nop);
        assert!(items.is_empty() && !step.more);
        let mut asked = u32::from(step.draw);
        for k in 0..300 {
            let (step, _) = d.step(t + 0.0167 * f64::from(k), GATES, &mut nop);
            asked += u32::from(step.draw) + u32::from(step.more);
        }
        assert_eq!(
            asked, 0,
            "SPEC 9 idle row: 0 frames after the effect, no timer armed"
        );
        assert!(d.is_idle());
    }

    /// Real PTY, real engine: the child's `clear` bytes reach the driver as one snapshot and
    /// the fall runs to its end and then asks for nothing (the headless half of T-FALL; the
    /// window half is `tests/fall_e2e.rs`).
    #[test]
    fn fall_real_pty_clear_runs_to_the_end() {
        use inkterm_term::{PtyOptions, Snapshot, TermSize, Terminal, TerminalConfig};
        use std::time::{Duration, Instant};
        let options = PtyOptions {
            command: Some(vec![
                "/bin/sh".to_owned(),
                "-c".to_owned(),
                r"stty -echo; read x; printf 'hello\nworld'; printf '\033[H\033[2J\033[3J'; sleep 4"
                    .to_owned(),
            ]),
            pane_id: 21,
            ..PtyOptions::default()
        };
        let t = Terminal::spawn(
            TermSize::new(6, 20),
            TerminalConfig::default(),
            &options,
            || {},
        )
        .expect("spawn");
        t.set_fall_wanted(true);
        t.write_input(b"\n").expect("input");
        let mut snap = Snapshot::default();
        let start = Instant::now();
        let clears = loop {
            let _ = t.take_events();
            if t.snapshot_into(&mut snap) && !snap.full_clears.is_empty() {
                break std::mem::take(&mut snap.full_clears);
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "no clear snapshot"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(clears.len(), 1, "`clear` is one trigger");
        assert!(clears[0].user_caused, "input at most 1 s before the clear");
        let mut reg = Reg(Vec::new());
        let mut d = FallDriver::new(effects(), false);
        d.set_pane(1, geo());
        assert_eq!(
            d.apply(0.0, 1, &clears, &ColorPolicy::default(), &mut reg.f()),
            1
        );
        assert_eq!(reg.0.len(), 10, "hello world");
        let mut nop = |_: f32| {};
        let (mut now, mut frames) = (0.0, 0);
        loop {
            let (step, _) = d.step(now, GATES, &mut nop);
            frames += u32::from(step.draw);
            if !step.more {
                break;
            }
            now += 1.0 / 60.0;
            assert!(now < 3.0, "the effect ends");
        }
        assert!(frames > 100 && now > 2.5, "{frames} frames, ended at {now}");
        let (step, items) = d.step(now + 0.1, GATES, &mut nop);
        assert!(items.is_empty() && !step.more);
    }

    #[test]
    fn config_reload_keeps_a_running_fall_and_applies_to_the_next() {
        let mut reg = Reg(Vec::new());
        let mut d = driver_with(&[snap(row(5, 8), 0, false)], effects(), &mut reg);
        let _ = live(&mut d, 0.1);
        let mut faster = effects();
        faster.params.gravity = 8000.0;
        faster.params.max_glyphs = 500;
        d.set_config(faster, 0.1);
        assert_eq!(d.max_glyphs(), 500);
        assert!(live(&mut d, 0.12) > 0, "the running fall continues");
    }
}
