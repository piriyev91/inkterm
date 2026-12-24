//! Window glue of the AI status actor (docs/specs/ai-motion.md section 2): feeds each pane's
//! [`crate::actor::Driver`] from OSC 7501, applies the gates, shares the window's actor slots out,
//! places the actors and hands their pixels to the renderer. The logic is in `crate::actor`.

use super::{Win, rid};
use crate::actor::{Ground, Loading, Picker, Stage};
use crate::layout::tree::PaneId;
use inkterm_config::schema::{AiBlocked, AiDone, AiError, AiWorking};
use inkterm_render::actor::{Clip, ClipFile, Group};
use inkterm_render::stroke::{ACTOR_SLOTS, ActorDraw, AtlasLayout};
use inkterm_render::visitor::Visitor;
use inkterm_term::{
    CellFlags, Color, NamedColor, ProgramKind, ProgramState, ProgramStatus, Snapshot,
};
use inkterm_workspace::{Event, ProgramState as SidebarState, WaitReason};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// A place is looked for again at most this often while the pane's text changes, s.
const PLACE_GAP: f64 = 0.25;

/// The clock of every actor: the panes of a tab may move to another window.
static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

fn seconds(now: Instant) -> f64 {
    now.saturating_duration_since(*EPOCH).as_secs_f64()
}

/// What a pane's actor looks like on screen.
struct Shown {
    ground: Ground,
    origin: [i32; 2],
    placed: f64,
    /// The pane's text changed since then.
    stale: bool,
    /// Clip, frame and side the pixels were made for.
    made: Option<(*const Clip, usize, u32)>,
    rgba: Arc<Vec<u8>>,
    version: u64,
}

/// The window's actor state.
pub(crate) struct ActorGfx {
    picker: Picker,
    shown: HashMap<PaneId, Shown>,
    version: u64,
    /// The renderer holds actors.
    live: bool,
    /// A change was handed to the renderer and no frame has shown it yet.
    owed: bool,
}

impl ActorGfx {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            picker: Picker::new(seed),
            shown: HashMap::new(),
            version: 0,
            live: false,
            owed: false,
        }
    }

    /// A frame was drawn with what the renderer holds.
    pub(crate) fn drawn(&mut self) {
        self.owed = false;
    }
}

/// Reads and decodes `file` on a thread of its own (a few ms; nothing is kept once the actor is
/// gone).
fn load(file: &'static ClipFile) -> Loading {
    let (tx, rx) = std::sync::mpsc::channel();
    // Without a thread the sender is dropped and the episode ends unseen.
    let _ = std::thread::Builder::new()
        .name("actor-clip".to_owned())
        .spawn(move || {
            let _ = tx.send(crate::resources::clip(file));
        });
    rx
}

/// Cell (`row`, `col`) shows nothing but the paper.
fn blank(snap: &Snapshot, row: usize, col: usize) -> bool {
    const MARKS: CellFlags = CellFlags(
        CellFlags::INVERSE.0
            | CellFlags::UNDERLINE.0
            | CellFlags::DOUBLE_UNDERLINE.0
            | CellFlags::UNDERCURL.0
            | CellFlags::DOTTED_UNDERLINE.0
            | CellFlags::DASHED_UNDERLINE.0
            | CellFlags::STRIKEOUT.0
            | CellFlags::WIDE_CHAR_SPACER.0,
    );
    let at = i64::try_from(row).unwrap_or(i64::MAX);
    let image = || {
        snap.images.iter().any(|i| {
            crate::convert::image_row(snap, i.line)
                .is_some_and(|top| (top..top + i64::from(i.rows.max(1))).contains(&at))
        })
    };
    snap.cell(row, col).is_none_or(|c| {
        c.ch == ' '
            && c.bg == Color::Named(NamedColor::Background)
            && !c.flags.intersects(MARKS)
            && !image()
    })
}

/// A program's report as the sidebar keeps it (docs/specs/sidebar-program-status.md FR-SP-1).
fn sidebar_state(status: &ProgramStatus) -> SidebarState {
    match status.state {
        ProgramState::Idle => SidebarState::Idle,
        ProgramState::Working => SidebarState::Working,
        ProgramState::Blocked => SidebarState::Waiting(status.kind.map(|kind| match kind {
            ProgramKind::Permission => WaitReason::Permission,
            ProgramKind::Question => WaitReason::Question,
            ProgramKind::Auth => WaitReason::SignIn,
        })),
        ProgramState::Done => SidebarState::Done,
        ProgramState::Error => SidebarState::Error,
    }
}

impl Win {
    /// The pins of `effects.ai_motion_*`, taken over with every configuration.
    pub(crate) fn actor_config(&mut self) {
        let e = &self.opts_layout.effects;
        self.actors.picker.pins = [
            (
                Group::Working,
                e.ai_working.name(),
                AiWorking::Random.name(),
            ),
            (
                Group::Blocked,
                e.ai_blocked.name(),
                AiBlocked::Random.name(),
            ),
            (Group::Done, e.ai_done.name(), AiDone::Random.name()),
            (Group::Error, e.ai_error.name(), AiError::Random.name()),
        ]
        .into_iter()
        .filter(|(_, name, random)| name != random)
        .map(|(group, name, _)| (group, name))
        .collect();
        // The gate may have changed too.
        self.window.request_redraw();
    }

    /// The status of pane `id`'s programs changed (OSC 7501).
    pub(crate) fn actor_status(&mut self, id: PaneId, status: Option<&ProgramStatus>) {
        tracing::debug!(pane = id.0, ?status, "program status");
        let now = seconds(Instant::now());
        let moods = self.opts_layout.effects.ai_mood;
        let hour = crate::wanderer::local_hour();
        let pane = &mut self.panes.at_mut(id).pane;
        // A replay may bring the record of a program that is gone: nothing works there any more.
        let gone = pane.hold.is_some() || !pane.term.is_alive();
        let status = status
            .filter(|s| !gone || !matches!(s.state, ProgramState::Working | ProgramState::Blocked));
        pane.actor.report(now, status, hour, moods);
        let event = Event::Program {
            state: status.map(sidebar_state),
            replayed: status.is_some_and(|s| s.replayed),
        };
        self.sidebar_status(id, id, event);
        if !self.actor_open() {
            // Nobody sees it: a result is not shown later (FR-ACT-5).
            self.panes.at_mut(id).pane.actor.close();
        }
        self.window.request_redraw();
    }

    /// The window can show actors at all.
    fn actor_open(&self) -> bool {
        self.opts_layout.effects.ai_motion
            && !self.look.plain
            && !self.game.owns_lamp()
            && (self.render_occluded || !self.occluded)
    }

    /// Pane `id`'s child exited.
    pub(crate) fn actor_child_exited(&mut self, id: PaneId) {
        let now = seconds(Instant::now());
        self.panes.at_mut(id).pane.actor.child_exited(now);
        self.window.request_redraw();
    }

    /// Pane `id` has new text: its actor may stand on it.
    pub(crate) fn actor_text_changed(&mut self, id: PaneId) {
        if let Some(s) = self.actors.shown.get_mut(&id) {
            s.stale = true;
        }
    }

    /// An actor shows (or loads) in pane `id`: Father Frost keeps away.
    pub(crate) fn actor_in(&self, id: PaneId) -> bool {
        self.pane_ref(id).is_some_and(|p| p.actor.active())
    }

    fn actor_ground(&self, id: PaneId) -> Option<Ground> {
        let (g, _) = self.slot_geo(id)?;
        Some(Ground {
            scale: g.scale,
            sheet: [g.sheet.x0, g.sheet.y0, g.sheet.x1, g.sheet.y1],
            grid: [g.grid_x, g.grid_y, g.cell_w, g.cell_h],
            cols: g.cols as usize,
            rows: g.rows as usize,
        })
    }

    /// The next instant an actor moves; `None` when none does (no timer, SPEC 9).
    pub(crate) fn actor_deadline(&self) -> Option<Instant> {
        // Text came right after the last look for a place: look again when the gap is over.
        let places = self.actors.shown.values().filter(|s| s.stale);
        let t = self
            .all_panes()
            .filter_map(|p| p.actor.deadline())
            .chain(places.map(|s| s.placed + PLACE_GAP))
            .chain(self.actors.owed.then_some(0.0))
            .min_by(f64::total_cmp);
        self.gated(t.map(|t| *EPOCH + Duration::from_secs_f64(t.max(0.0))))
    }

    /// One frame step of the actors. True when a frame must be rendered.
    pub(crate) fn actor_frame(&mut self, now: Instant) -> bool {
        actor_e2e::called();
        let busy = |p: &crate::pane::Pane| {
            p.actor.active() || p.actor.waiting().is_some() || p.actor.deadline().is_some()
        };
        if !self.actors.live && !self.actors.owed && !self.all_panes().any(busy) {
            return false;
        }
        let took = Instant::now();
        let t = seconds(now);
        let open = self.actor_open();
        let visible = self.visible_panes();
        let focused = self.model.focused();
        let reduced = self.motion.reduce_motion();
        let mut draw = false;
        let mut ids = Vec::new();
        for id in self.model.all_panes() {
            let ground = self.actor_ground(id);
            let Some(p) = self.pane_mut(id) else { continue };
            let gate = open
                && visible.contains(&id)
                && !p.hidden
                && p.search.is_none()
                && ground.is_some_and(|g| g.roomy());
            if gate {
                ids.push(id);
            } else {
                draw |= p.actor.close();
            }
        }
        // Running actors keep their slots; then the focused pane, then the latest request.
        let rank = |p: &crate::pane::Pane, id: PaneId| {
            let asked = p.actor.waiting().unwrap_or(0.0);
            (!p.actor.active(), id != focused, -asked)
        };
        let mut order: Vec<_> = ids
            .into_iter()
            .filter_map(|id| self.pane_ref(id).map(|p| (rank(p, id), id)))
            .collect();
        order.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut used = order.iter().filter(|((idle, ..), _)| !idle).count();
        let mut list = Vec::new();
        for (_, id) in order {
            let Some(slot) = self.panes.get_mut(id) else {
                continue;
            };
            let actor = &mut slot.pane.actor;
            let (had, before) = (actor.active(), actor.episode());
            draw |= actor.step(
                t,
                &mut Stage {
                    picker: &mut self.actors.picker,
                    load: &load,
                    reduced,
                    free: had || used < ACTOR_SLOTS,
                },
            );
            let has = actor.active();
            if actor.episode() != before {
                actor_e2e::changed(self.frames, actor.episode());
            }
            used = used + usize::from(has) - usize::from(had);
            // The others stand beside it (FR-VIS-9).
            if has && self.wan_pane == Some(id) && self.wan.who() == Some(Visitor::FatherFrost) {
                self.wan_end(now);
            }
            if let Some(d) = self.actor_draw(id, t, &mut draw) {
                list.push(d);
            }
        }
        self.actors
            .shown
            .retain(|id, _| list.iter().any(|d| d.pane == rid(*id)));
        if self.actors.live || !list.is_empty() {
            draw |= list.is_empty();
            self.actors.live = !list.is_empty();
            self.renderer.set_actors(&list);
        }
        self.actors.owed |= draw;
        actor_e2e::step(took, draw);
        self.actors.owed
    }

    /// The actor of pane `id` as the renderer takes it: placed, its frame scaled when it is a new
    /// one. Sets `draw` when it moved.
    fn actor_draw(&mut self, id: PaneId, t: f64, draw: &mut bool) -> Option<ActorDraw> {
        let ground = self.actor_ground(id)?;
        let pane = &self.panes.get(id)?.pane;
        let (view, clip) = (pane.actor.view()?, pane.actor.clip()?);
        let side = AtlasLayout::for_scale(ground.scale).a;
        let free = |r, c| blank(&pane.snap, r, c);
        let s = self.actors.shown.entry(id).or_insert_with(|| Shown {
            ground,
            origin: ground.place(side, None, &free),
            placed: t,
            stale: false,
            made: None,
            rgba: Arc::default(),
            version: 0,
        });
        let moved = s.ground != ground;
        if moved || (s.stale && t >= s.placed + PLACE_GAP) {
            let at = ground.place(side, (!moved).then_some(s.origin), &free);
            *draw |= at != s.origin;
            (s.ground, s.origin, s.placed, s.stale) = (ground, at, t, false);
        }
        let made = Some((Arc::as_ptr(clip), view.frame, side));
        if s.made != made {
            self.actors.version += 1;
            s.rgba = Arc::new(clip.scaled(view.frame, side));
            (s.made, s.version) = (made, self.actors.version);
        }
        Some(ActorDraw {
            pane: rid(id),
            origin: s.origin,
            fade: view.alpha,
            rgba: Arc::clone(&s.rgba),
            version: s.version,
        })
    }
}

/// Hook `INKTERM_ACTOR_E2E` for `tests/it/actor_e2e.rs` and `actor_cpu.rs`: reports the start and
/// the end of every episode, the frames rendered after the last end and the CPU time of a step,
/// to stderr. The window is hidden; everything else is the production path.
#[cfg(feature = "e2e-hooks")]
mod actor_e2e {
    use super::{Group, Instant, Win};
    use std::cell::RefCell;

    #[derive(Default)]
    struct State {
        ended: Option<u64>,
        drawn: u64,
        steps: Vec<u128>,
        /// Frame requests since the last episode started or ended.
        calls: u64,
    }

    thread_local! {
        static STATE: RefCell<Option<State>> = RefCell::new(
            std::env::var_os("INKTERM_ACTOR_E2E").is_some().then(State::default),
        );
    }

    fn with(f: impl FnOnce(&mut State)) {
        STATE.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                f(s);
            }
        });
    }

    /// An episode started (`Some`) or the pane's actor ended, at window frame `frames`.
    pub(super) fn changed(frames: u64, episode: Option<(Group, &'static str)>) {
        with(|s| {
            s.ended = episode.is_none().then_some(frames);
            s.calls = 0;
            match episode {
                Some((group, clip)) => {
                    eprintln!("actor e2e: started group={group:?} clip={clip}");
                }
                None => eprintln!("actor e2e: ended drawn={}", s.drawn),
            }
        });
    }

    pub(super) fn called() {
        with(|s| s.calls += 1);
    }

    pub(super) fn step(since: Instant, draw: bool) {
        with(|s| {
            s.drawn += u64::from(draw);
            s.steps.push(since.elapsed().as_micros());
        });
    }

    pub(crate) fn finish(win: &Win) {
        with(|s| {
            if let Some(f) = s.ended {
                eprintln!(
                    "actor e2e: frames_after_end={} calls_after_end={}",
                    win.frames - f,
                    s.calls
                );
            }
            s.steps.sort_unstable();
            if let Some(us) = s.steps.get(s.steps.len() / 2) {
                eprintln!("actor e2e: steps={} median_us={us}", s.steps.len());
            }
        });
    }
}

#[cfg(not(feature = "e2e-hooks"))]
mod actor_e2e {
    use super::{Group, Instant, Win};
    pub(super) fn changed(_: u64, _: Option<(Group, &'static str)>) {}
    pub(super) fn called() {}
    pub(super) fn step(_: Instant, _: bool) {}
    pub(crate) fn finish(_: &Win) {}
}

pub(super) use actor_e2e::finish as e2e_finish;

#[cfg(test)]
mod tests {
    use super::*;
    use inkterm_render::actor::clips_of;
    use inkterm_term::{TermSize, Terminal, TerminalConfig};

    /// The pin names of the config file are the shipped clips, in catalog order.
    #[test]
    fn pins_name_the_shipped_clips() {
        for (group, names) in [
            (Group::Working, AiWorking::NAMES),
            (Group::Blocked, AiBlocked::NAMES),
            (Group::Done, AiDone::NAMES),
            (Group::Error, AiError::NAMES),
        ] {
            let mut want = vec!["random"];
            want.extend(clips_of(group).map(|c| c.name));
            assert_eq!(names, want, "{group:?}");
        }
    }

    #[test]
    fn only_bare_paper_is_blank() {
        let t = Terminal::headless(TermSize::new(4, 10), TerminalConfig::default());
        t.feed("a\x1b[41m \x1b[0;7m \x1b[0;4m \x1b[0m 漢".as_bytes());
        let s = t.snapshot();
        let row: Vec<bool> = (0..10).map(|c| blank(&s, 0, c)).collect();
        assert_eq!(
            row,
            [
                false, false, false, false, true, false, false, true, true, true
            ]
        );
        assert!(
            blank(&s, 3, 0) && blank(&s, 9, 0),
            "below the text and the grid"
        );
    }
}
