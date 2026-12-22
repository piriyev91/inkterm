//! The AI status actor without `AppKit`, `winit` or `wgpu` (docs/specs/ai-motion.md section 2): which
//! clip a pane shows for the status its program reports (OSC 7501), when it starts, fades and ends,
//! and where it stands. Time is `f64` seconds on one clock for the whole app (a pane may move to
//! another window), so every rule is testable with a fake clock. `win/actor.rs` feeds it and draws.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use inkterm_render::actor::{CLIPS, Clip, ClipFile, Group, clips_of};
use inkterm_term::{ProgramState, ProgramStatus};

/// A change waits until the running clip was shown this long, s (FR-ACT-2).
const MIN_SHOW: f64 = 0.6;
/// Fade in, and out to the next episode, s.
const FADE: f64 = 0.15;
/// A one-shot plays this long before its own fade of [`ONCE_FADE`], s (D348).
const ONCE: f64 = 2.2;
const ONCE_FADE: f64 = 0.3;
/// A result that could not start for this long (no slot, no drawable) is not shown any more, s.
const STALE: f64 = 5.0;
/// Step of the fades, and of the look for a clip that is still being decoded, s.
const STEP: f64 = 1.0 / 30.0;
/// Where in the clip the still frame of Reduce Motion is taken (D354).
const STILL_AT: f64 = 0.4;
/// At most one mood clip per pane in this time, s (D353).
const MOOD_GAP: f64 = 3600.0;
/// A session this long earns a coffee, s.
const LONG_SESSION: f64 = 7200.0;

const NIGHT: &[&str] = &["ghost", "owl", "sleep", "yawn"];
const COFFEE: &[&str] = &["coffee"];
const WELCOME: &[&str] = &["hatching-chick", "plant", "smiley-cat"];

/// A clip on its way from the decoder thread.
pub(crate) type Loading = Receiver<Result<Clip, String>>;

/// Chooses the clips of one window: at random, never the same one twice in a row in a group,
/// unless Settings pins one (D351).
#[derive(Debug)]
pub(crate) struct Picker {
    rng: u64,
    last: HashMap<Group, &'static str>,
    /// `effects.ai_motion_<group>` of the groups that have a pin.
    pub(crate) pins: HashMap<Group, &'static str>,
}

impl Picker {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            // xorshift never leaves zero.
            rng: seed | 1,
            last: HashMap::new(),
            pins: HashMap::new(),
        }
    }

    fn next(&mut self) -> u64 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32
    }

    /// The clip of a new episode; `only` narrows the group to these names.
    fn pick(&mut self, group: Group, only: Option<&[&str]>) -> &'static ClipFile {
        if let Some(pin) = self.pins.get(&group)
            && let Some(c) = clips_of(group).find(|c| c.name == *pin)
        {
            return c;
        }
        let of: Vec<_> = clips_of(group)
            .filter(|c| only.is_none_or(|names| names.contains(&c.name)))
            .collect();
        let last = self.last.get(&group).copied();
        let mut fresh: Vec<_> = of
            .iter()
            .copied()
            .filter(|c| Some(c.name) != last)
            .collect();
        if fresh.is_empty() {
            fresh = of;
        }
        let k = self.next() as usize % fresh.len().max(1);
        let clip = fresh.get(k).copied().unwrap_or(&CLIPS[0]);
        self.last.insert(group, clip.name);
        clip
    }
}

/// What comes after the running clip.
#[derive(Debug, Clone, Copy)]
enum Next {
    /// The running clip fades out and nothing follows.
    Nothing,
    Episode {
        group: Group,
        /// The names to choose from (mood rules); `None`: the whole group.
        only: Option<&'static [&'static str]>,
        /// The clip of a loop that was interrupted by a gate goes on.
        again: Option<&'static ClipFile>,
    },
}

#[derive(Debug)]
enum Play {
    Loading(Loading),
    Playing { clip: Arc<Clip>, start: f64 },
}

/// One episode.
#[derive(Debug)]
struct Run {
    group: Group,
    file: &'static ClipFile,
    play: Play,
    /// Fading out since (with its length); the end of the episode follows.
    out: Option<(f64, f64)>,
    /// Reduce Motion is on.
    still: bool,
}

fn loops(group: Group) -> bool {
    matches!(group, Group::Working | Group::Blocked)
}

/// What to draw now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct View {
    /// Frame of the clip.
    pub frame: usize,
    pub alpha: f32,
}

/// What a step needs of the window.
pub(crate) struct Stage<'a> {
    pub picker: &'a mut Picker,
    pub load: &'a dyn Fn(&'static ClipFile) -> Loading,
    /// Reduce Motion is on.
    pub reduced: bool,
    /// An actor slot is left for a pane that has none.
    pub free: bool,
}

/// The actor of one pane.
#[derive(Debug, Default)]
pub(crate) struct Driver {
    state: Option<ProgramState>,
    /// When the first status after "none" arrived: the session's start.
    since: f64,
    /// The first idle of the session was seen.
    welcomed: bool,
    last_mood: Option<f64>,
    /// `serial` of the newest result that was reported: an older one that comes back into view
    /// (a record above it was cleared) was played already.
    result: u64,
    run: Option<Run>,
    next: Option<Next>,
    /// When the pending episode was asked for (admission order).
    asked: f64,
    view: Option<View>,
    /// The next step is due then; `None`: nothing moves.
    due: Option<f64>,
}

impl Driver {
    /// The pane's program reported `status` (`None`: no status left) at `now`, at the local
    /// `hour`; `moods`: the mood rules are on.
    pub(crate) fn report(
        &mut self,
        now: f64,
        status: Option<&ProgramStatus>,
        hour: Option<u32>,
        moods: bool,
    ) {
        let Some(s) = status else {
            self.state = None;
            self.welcomed = false;
            self.result = 0;
            self.go(now, Next::Nothing);
            return;
        };
        if self.state.is_none() {
            self.since = now;
        }
        let became = self.state.replace(s.state) != Some(s.state);
        let news = matches!(s.state, ProgramState::Done | ProgramState::Error)
            && s.serial > self.result
            && !s.replayed;
        if news {
            self.result = s.serial;
        }
        let episode = |group, only| Next::Episode {
            group,
            only,
            again: None,
        };
        let next = match s.state {
            ProgramState::Working => episode(Group::Working, None),
            ProgramState::Blocked => episode(Group::Blocked, None),
            ProgramState::Done if news => episode(Group::Done, None),
            ProgramState::Error if news => episode(Group::Error, None),
            ProgramState::Idle => {
                let rule = became.then(|| self.mood(now, hour, s.replayed)).flatten();
                match rule.filter(|_| moods) {
                    Some(names) => episode(Group::Mood, Some(names)),
                    None => Next::Nothing,
                }
            }
            ProgramState::Done | ProgramState::Error => Next::Nothing,
        };
        self.go(now, next);
    }

    /// The child exited: what was running no longer is (FR-PS-2).
    pub(crate) fn child_exited(&mut self, now: f64) {
        if matches!(
            self.state,
            Some(ProgramState::Working | ProgramState::Blocked)
        ) {
            self.report(now, None, None, false);
        }
    }

    /// The clips of the mood rule that fires for an idle at `now` (FR-ACT-4).
    fn mood(
        &mut self,
        now: f64,
        hour: Option<u32>,
        replayed: bool,
    ) -> Option<&'static [&'static str]> {
        let first = !std::mem::replace(&mut self.welcomed, true);
        if replayed || self.last_mood.is_some_and(|t| now - t < MOOD_GAP) {
            None
        } else if hour.is_some_and(|h| (1..6).contains(&h)) {
            Some(NIGHT)
        } else if now - self.since >= LONG_SESSION {
            Some(COFFEE)
        } else if first {
            Some(WELCOME)
        } else {
            None
        }
    }

    fn go(&mut self, now: f64, next: Next) {
        // The running clip, unless it is on its way out for another one.
        let running = self.run.as_ref().filter(|r| r.out.is_none());
        match next {
            // The same again: the clip stays, a change that was waiting is off.
            Next::Episode { group, .. } if running.is_some_and(|r| r.group == group) => {
                self.next = None;
            }
            // A result that waits for its turn goes before a mood.
            Next::Episode {
                group: Group::Mood, ..
            } if self.result_waits() => {}
            // Asked for already.
            Next::Episode { group, .. } if matches!(self.next, Some(Next::Episode { group: g, .. }) if g == group) =>
                {}
            Next::Episode { .. } => {
                self.asked = now;
                self.next = Some(next);
            }
            Next::Nothing if self.state.is_some() && self.result_waits() => {}
            // Idle again: the mood that waits for the end of a result stays.
            Next::Nothing
                if self.state == Some(ProgramState::Idle)
                    && self.pending() == Some(Group::Mood) => {}
            // A one-shot plays to its end; a session that ended takes everything away.
            Next::Nothing => {
                let once = self.run.as_ref().is_some_and(|r| !loops(r.group));
                self.next = (self.run.is_some() && !(once && self.state.is_some()))
                    .then_some(Next::Nothing);
            }
        }
        // Nothing to do: no deadline either, nobody would clear it.
        self.due = (self.run.is_some() || self.next.is_some()).then_some(now);
    }

    /// The group of the pending episode.
    fn pending(&self) -> Option<Group> {
        match self.next {
            Some(Next::Episode { group, .. }) => Some(group),
            _ => None,
        }
    }

    /// A result is the next episode.
    fn result_waits(&self) -> bool {
        matches!(self.pending(), Some(Group::Done | Group::Error))
    }

    /// What comes next cuts the running clip short; a mood waits for the end of a result.
    fn cut(&self) -> bool {
        let result = self.run.as_ref().is_some_and(|r| !loops(r.group));
        self.next.is_some() && !(result && self.pending() == Some(Group::Mood))
    }

    /// The pane has an actor.
    pub(crate) fn active(&self) -> bool {
        self.run.is_some()
    }

    /// What the running episode shows.
    pub(crate) fn episode(&self) -> Option<(Group, &'static str)> {
        self.run.as_ref().map(|r| (r.group, r.file.name))
    }

    /// The pane waits for its actor to start; the time it was asked for.
    pub(crate) fn waiting(&self) -> Option<f64> {
        (self.run.is_none() && matches!(self.next, Some(Next::Episode { .. })))
            .then_some(self.asked)
    }

    /// The gate closed (pane hidden, search, plain mode, switched off): the actor ends at once. A
    /// loop starts again with its clip when the gate opens; a one-shot is over. True when
    /// something has to leave the screen.
    pub(crate) fn close(&mut self) -> bool {
        let run = self.run.take();
        if let Some(r) = run.as_ref().filter(|r| loops(r.group) && r.out.is_none())
            && self.next.is_none()
        {
            self.next = Some(Next::Episode {
                group: r.group,
                only: None,
                again: Some(r.file),
            });
        }
        if !matches!(self.next, Some(Next::Episode { group, .. }) if loops(group)) {
            self.next = None;
        }
        self.due = None;
        self.view.take().is_some()
    }

    /// The next instant a step is due.
    pub(crate) fn deadline(&self) -> Option<f64> {
        self.due
    }

    pub(crate) fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// The clip that is playing.
    pub(crate) fn clip(&self) -> Option<&Arc<Clip>> {
        match &self.run.as_ref()?.play {
            Play::Playing { clip, .. } => Some(clip),
            Play::Loading(_) => None,
        }
    }

    /// Runs the pane's actor up to `now` (the gate is open). True when what it shows changed.
    pub(crate) fn step(&mut self, now: f64, stage: &mut Stage<'_>) -> bool {
        self.advance(now, stage);
        let view = self.look(now);
        let changed = view != self.view;
        self.view = view;
        changed
    }

    fn advance(&mut self, now: f64, stage: &mut Stage<'_>) {
        let cut = self.cut();
        if let Some(r) = &mut self.run {
            r.still = stage.reduced;
            // The decoder's answer; the episode starts when it is there. A change waits for it
            // too, so that a program that flips its state never has two clips being decoded.
            if let Play::Loading(rx) = &r.play {
                match rx.try_recv() {
                    Ok(Ok(_)) if cut => self.run = None,
                    Ok(Ok(clip)) => {
                        r.play = Play::Playing {
                            clip: Arc::new(clip),
                            start: now,
                        };
                    }
                    Err(TryRecvError::Empty) => {}
                    Ok(Err(e)) => {
                        tracing::warn!(clip = r.file.name, "status actor: {e}");
                        self.run = None;
                    }
                    Err(TryRecvError::Disconnected) => self.run = None,
                }
            }
        }
        if let Some(r) = &mut self.run {
            match r.play {
                Play::Loading(_) => {}
                Play::Playing { start, .. } => {
                    if r.out.is_none() {
                        if cut && now >= start + MIN_SHOW {
                            r.out = Some((now, FADE));
                        } else if !loops(r.group) && now >= start + ONCE {
                            r.out = Some((start + ONCE, ONCE_FADE));
                        }
                    }
                    if r.out.is_some_and(|(at, len)| now >= at + len) {
                        self.run = None;
                    }
                }
            }
        }
        if self.run.is_none() {
            if self.result_waits() && now > self.asked + STALE {
                self.next = None;
            }
            match self.next {
                Some(Next::Episode { group, only, again }) if stage.free => {
                    let file = again.unwrap_or_else(|| stage.picker.pick(group, only));
                    self.next = None;
                    if group == Group::Mood {
                        self.last_mood = Some(now);
                    }
                    self.run = Some(Run {
                        group,
                        file,
                        play: Play::Loading((stage.load)(file)),
                        out: None,
                        still: stage.reduced,
                    });
                }
                Some(Next::Episode { .. }) => {}
                Some(Next::Nothing) | None => self.next = None,
            }
        }
    }

    /// What is on screen at `now`; sets the next deadline.
    fn look(&mut self, now: f64) -> Option<View> {
        self.due = None;
        let r = self.run.as_ref()?;
        let Play::Playing { clip, start } = &r.play else {
            self.due = Some(now + STEP);
            return None;
        };
        let t = now - start;
        let (frame, left) = if r.still {
            (clip.frame_at(clip.seconds() * STILL_AT).0, f64::INFINITY)
        } else {
            clip.frame_at(t)
        };
        // Rounding may leave a sliver of the frame: never a deadline that is already due.
        let mut due = now + left.max(0.001);
        let mut alpha = 1.0;
        if t < FADE {
            alpha = t / FADE;
            due = due.min(now + STEP);
        }
        if let Some((at, len)) = r.out {
            alpha *= 1.0 - ((now - at) / len).clamp(0.0, 1.0);
            due = due.min(now + STEP);
        } else if self.cut() {
            due = due.min(start + MIN_SHOW);
        } else if !loops(r.group) {
            due = due.min(start + ONCE);
        }
        self.due = due.is_finite().then_some(due);
        Some(View {
            frame,
            alpha: alpha.clamp(0.0, 1.0) as f32,
        })
    }
}

/// The part of a pane's geometry the actor is placed by, window px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ground {
    pub scale: f32,
    /// `[x0, y0, x1, y1]` of the sheet.
    pub sheet: [f32; 4],
    /// Origin of the grid and size of a cell.
    pub grid: [f32; 4],
    pub cols: usize,
    pub rows: usize,
}

/// Insets of the box from the right and the bottom of the sheet, pt (D352).
const INSET_PT: [f32; 2] = [10.0, 8.0];
/// Smallest pane with an actor, pt.
const MIN_PANE_PT: [f32; 2] = [300.0, 160.0];

impl Ground {
    /// The pane is large enough for an actor.
    pub(crate) fn roomy(&self) -> bool {
        let [x0, y0, x1, y1] = self.sheet;
        x1 - x0 >= MIN_PANE_PT[0] * self.scale && y1 - y0 >= MIN_PANE_PT[1] * self.scale
    }

    /// Every cell under the `side` px box at `at` is blank.
    fn clear(&self, at: [i32; 2], side: u32, blank: &dyn Fn(usize, usize) -> bool) -> bool {
        let span = |from: i32, origin: f32, cell: f32, count: usize| {
            let a = ((from as f32 - origin) / cell).floor().max(0.0) as usize;
            let b = ((from as f32 + side as f32 - origin) / cell)
                .ceil()
                .max(0.0) as usize;
            a.min(count)..b.min(count)
        };
        let [gx, gy, cw, ch] = self.grid;
        let cols = span(at[0], gx, cw, self.cols);
        span(at[1], gy, ch, self.rows).all(|r| cols.clone().all(|c| blank(r, c)))
    }

    /// Top-left of the `side` px box (FR-ACT-3): where it was (`last`) while that is still free,
    /// else the bottom-right corner or the first free place above it, at most up to the middle of
    /// the sheet; the corner when there is none.
    pub(crate) fn place(
        &self,
        side: u32,
        last: Option<[i32; 2]>,
        blank: &dyn Fn(usize, usize) -> bool,
    ) -> [i32; 2] {
        if let Some(at) = last.filter(|&at| self.clear(at, side, blank)) {
            return at;
        }
        let [_, y0, x1, y1] = self.sheet;
        let corner = |edge: f32, inset: f32| (edge - inset * self.scale - side as f32).floor();
        let (x, y) = (corner(x1, INSET_PT[0]) as i32, corner(y1, INSET_PT[1]));
        let middle = f32::midpoint(y0, y1);
        (0..self.rows)
            .map(|k| y - k as f32 * self.grid[3].max(1.0))
            .take_while(|&top| top >= middle)
            .map(|top| [x, top as i32])
            .find(|&at| self.clear(at, side, blank))
            .unwrap_or([x, y as i32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn status(state: ProgramState) -> ProgramStatus {
        ProgramStatus {
            state,
            kind: None,
            app: None,
            serial: 1,
            replayed: false,
        }
    }

    /// A pane, its window's picker and a clock.
    struct Rig {
        d: Driver,
        picker: Picker,
        now: f64,
        reduced: bool,
        free: bool,
        serial: u64,
    }

    fn load(file: &'static ClipFile) -> Loading {
        let (tx, rx) = channel();
        tx.send(crate::resources::clip(file)).unwrap();
        rx
    }

    impl Rig {
        fn new() -> Self {
            Self {
                d: Driver::default(),
                picker: Picker::new(7),
                now: 100.0,
                reduced: false,
                free: true,
                serial: 0,
            }
        }

        fn step(&mut self) -> bool {
            self.d.step(
                self.now,
                &mut Stage {
                    picker: &mut self.picker,
                    load: &load,
                    reduced: self.reduced,
                    free: self.free,
                },
            )
        }

        /// Reports `state` at noon and lets the clip arrive.
        fn say(&mut self, state: ProgramState) {
            self.serial += 1;
            self.tell(state, self.serial);
        }

        fn tell(&mut self, state: ProgramState, serial: u64) {
            let s = ProgramStatus {
                serial,
                ..status(state)
            };
            self.d.report(self.now, Some(&s), Some(12), true);
            self.step();
            self.step();
        }

        /// Runs every step that is due in the next `s` seconds; the steps that were run.
        fn run(&mut self, s: f64) -> usize {
            let (end, mut n) = (self.now + s, 0);
            while let Some(t) = self.d.deadline().filter(|t| *t <= end) {
                assert!(t >= self.now, "the clock goes back");
                self.now = t;
                self.step();
                n += 1;
                assert!(n < 10_000, "a deadline that never passes");
            }
            self.now = end;
            n
        }

        fn shown(&self) -> Option<(Group, &'static str)> {
            self.d.view()?;
            self.d.run.as_ref().map(|r| (r.group, r.file.name))
        }

        fn group(&self) -> Option<Group> {
            self.shown().map(|s| s.0)
        }

        fn alpha(&self) -> f32 {
            self.d.view().map_or(0.0, |v| v.alpha)
        }
    }

    #[test]
    fn a_loop_keeps_its_clip_until_the_state_changes() {
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        assert_eq!((r.group(), r.alpha()), (Some(Group::Working), 0.0));
        r.run(0.2);
        assert_eq!(r.alpha().to_bits(), 1.0_f32.to_bits());
        let first = r.shown();
        // The same state again and again is the same episode, for minutes.
        for _ in 0..20 {
            r.say(ProgramState::Working);
            assert!(r.run(5.0) > 50, "it moves");
            assert_eq!(r.shown(), first);
        }
        r.say(ProgramState::Blocked);
        assert_eq!(r.shown(), first, "fades out first");
        r.run(0.1);
        assert!(r.alpha() < 0.5 && r.shown() == first);
        r.run(0.3);
        assert_eq!(r.group(), Some(Group::Blocked));
        assert!(r.alpha() > 0.5);
    }

    #[test]
    fn a_short_state_does_not_flash() {
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        r.run(0.2);
        // Blocked for a moment only: the held change is dropped.
        r.say(ProgramState::Blocked);
        r.run(0.2);
        r.say(ProgramState::Working);
        r.run(2.0);
        assert_eq!(r.group(), Some(Group::Working));
        // The latest held change counts.
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        r.say(ProgramState::Blocked);
        r.say(ProgramState::Error);
        r.run(0.55);
        assert_eq!(r.group(), Some(Group::Working));
        r.run(0.6);
        assert_eq!(r.group(), Some(Group::Error));
    }

    #[test]
    fn a_result_plays_once() {
        for (state, group) in [
            (ProgramState::Done, Group::Done),
            (ProgramState::Error, Group::Error),
        ] {
            let mut r = Rig::new();
            r.say(state);
            r.run(2.15);
            assert_eq!(
                (r.group(), r.alpha().to_bits()),
                (Some(group), 1.0_f32.to_bits())
            );
            // Idle after the result does not cut it short.
            r.d.report(r.now, Some(&status(ProgramState::Idle)), Some(12), false);
            r.step();
            r.run(0.2);
            assert!(r.alpha() > 0.2 && r.alpha() < 0.8, "{}", r.alpha());
            r.run(0.3);
            assert_eq!(r.shown(), None);
            assert_eq!(r.d.deadline(), None, "nothing moves any more");
            // The next result plays again, with another clip.
            r.say(state);
            r.run(1.0);
            assert_eq!(r.group(), Some(group));
        }
        // Known from a replay: seen before.
        let mut r = Rig::new();
        let mut s = status(ProgramState::Done);
        s.replayed = true;
        r.d.report(r.now, Some(&s), Some(12), true);
        r.run(1.0);
        assert_eq!(r.shown(), None);
    }

    #[test]
    fn the_end_of_a_session_takes_the_actor_away() {
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        r.run(1.0);
        r.d.child_exited(r.now);
        r.run(0.5);
        assert_eq!((r.shown(), r.d.deadline()), (None, None));
        r.say(ProgramState::Done);
        r.run(1.0);
        r.d.child_exited(r.now);
        r.run(0.5);
        assert_eq!(r.group(), Some(Group::Done), "a result survives the exit");
        r.d.report(r.now, None, None, true);
        r.run(0.5);
        assert_eq!(r.shown(), None);
    }

    #[test]
    fn picks_are_random_without_repeats_and_pins_win() {
        let mut p = Picker::new(1);
        let mut seen = std::collections::HashSet::new();
        let mut last = "";
        for _ in 0..400 {
            let c = p.pick(Group::Working, None);
            assert_eq!(c.group, Group::Working);
            assert_ne!(c.name, last);
            last = c.name;
            seen.insert(c.name);
        }
        assert_eq!(seen.len(), clips_of(Group::Working).count());
        assert_eq!(p.pick(Group::Mood, Some(COFFEE)).name, "coffee");
        assert_eq!(p.pick(Group::Mood, Some(COFFEE)).name, "coffee");
        p.pins.insert(Group::Working, "robot");
        assert_eq!(p.pick(Group::Working, None).name, "robot");
        assert_eq!(p.pick(Group::Working, None).name, "robot");
        for names in [NIGHT, COFFEE, WELCOME] {
            for n in names {
                assert!(clips_of(Group::Mood).any(|c| c.name == *n), "{n}");
            }
        }
    }

    /// The mood clip an idle at `now` and `hour` gets, after some work.
    fn mood(d: &mut Driver, now: f64, hour: u32) -> Option<&'static [&'static str]> {
        d.report(now, Some(&status(ProgramState::Working)), None, true);
        d.next = None;
        d.report(now, Some(&status(ProgramState::Idle)), Some(hour), true);
        match d.next.take() {
            Some(Next::Episode { only, .. }) => {
                d.last_mood = Some(now);
                only
            }
            _ => None,
        }
    }

    #[test]
    fn moods_follow_the_clock_and_the_session() {
        let mut d = Driver::default();
        assert_eq!(mood(&mut d, 0.0, 12), Some(WELCOME));
        assert_eq!(mood(&mut d, 10.0, 12), None);
        // Once an hour at most; then the night, and later the long session.
        assert_eq!(mood(&mut d, 3599.0, 3), None);
        assert_eq!(mood(&mut d, 3600.0, 3), Some(NIGHT));
        assert_eq!(mood(&mut d, 7199.0, 12), None);
        assert_eq!(mood(&mut d, 7200.0, 12), Some(COFFEE));
        for (hour, want) in [(0, WELCOME), (1, NIGHT), (5, NIGHT), (6, WELCOME)] {
            assert_eq!(
                mood(&mut Driver::default(), 0.0, hour),
                Some(want),
                "{hour}"
            );
        }
        // A new session is welcomed again.
        d.report(8000.0, None, None, true);
        assert_eq!(mood(&mut d, 11_000.0, 12), Some(WELCOME));
        // Switched off.
        let mut d = Driver::default();
        d.report(0.0, Some(&status(ProgramState::Idle)), Some(12), false);
        assert!(d.next.is_none());
    }

    /// A report that shows nothing leaves no deadline behind: it would spin the event loop.
    #[test]
    fn a_report_that_shows_nothing_asks_for_no_frame() {
        let mut d = Driver::default();
        let idle = status(ProgramState::Idle);
        d.report(1.0, Some(&idle), Some(12), false);
        assert_eq!(d.deadline(), None);
        d.report(2.0, Some(&idle), Some(12), false);
        assert_eq!(d.deadline(), None);
        d.report(3.0, None, None, true);
        assert_eq!(d.deadline(), None);
        d.report(4.0, Some(&status(ProgramState::Working)), None, true);
        d.close();
        d.child_exited(5.0);
        assert_eq!((d.deadline(), d.waiting()), (None, None));
    }

    #[test]
    fn a_result_is_shown_once_whatever_covers_it() {
        let mut r = Rig::new();
        r.say(ProgramState::Done);
        r.run(5.0);
        // Another record works and is cleared: the old result is in view again.
        r.tell(ProgramState::Working, 2);
        r.run(1.0);
        r.tell(ProgramState::Done, 1);
        r.run(0.4);
        assert_eq!((r.shown(), r.d.deadline()), (None, None));
        // A newer one plays.
        r.tell(ProgramState::Done, 3);
        r.run(0.5);
        assert_eq!(r.group(), Some(Group::Done));
    }

    #[test]
    fn idle_does_not_swallow_a_result() {
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        r.run(0.1);
        r.say(ProgramState::Done);
        // The first idle: a welcome, but the result goes first.
        r.say(ProgramState::Idle);
        r.run(1.0);
        assert_eq!(r.group(), Some(Group::Done));
        r.run(4.0);
        assert_eq!((r.shown(), r.d.last_mood), (None, None));
        // The result is on: the mood waits for its end.
        let mut r = Rig::new();
        r.say(ProgramState::Done);
        r.run(1.0);
        r.say(ProgramState::Idle);
        r.say(ProgramState::Idle);
        r.run(1.1);
        assert_eq!(r.group(), Some(Group::Done));
        assert!(r.alpha() > 0.99);
        r.run(1.0);
        assert_eq!(r.group(), Some(Group::Mood));
        r.run(3.0);
        assert_eq!((r.shown(), r.d.deadline()), (None, None));
    }

    #[test]
    fn one_clip_is_decoded_at_a_time() {
        let (_tx, rx) = channel();
        let rx = std::cell::RefCell::new(Some(rx));
        let slow = |_: &'static ClipFile| rx.borrow_mut().take().expect("a second decode");
        let (mut d, mut picker) = (Driver::default(), Picker::new(3));
        for k in 0..50_u32 {
            let state = [ProgramState::Working, ProgramState::Blocked][k as usize % 2];
            let now = f64::from(k) / 60.0;
            d.report(now, Some(&status(state)), None, true);
            let stage = &mut Stage {
                picker: &mut picker,
                load: &slow,
                reduced: false,
                free: true,
            };
            d.step(now, stage);
        }
        assert!(d.active());
    }

    #[test]
    fn a_result_that_waited_too_long_is_dropped() {
        let mut r = Rig::new();
        r.free = false;
        r.say(ProgramState::Done);
        r.now += 6.0;
        r.free = true;
        r.step();
        assert!(!r.d.active() && r.d.waiting().is_none());
    }

    #[test]
    fn a_closed_gate_ends_it_at_once() {
        let mut r = Rig::new();
        r.say(ProgramState::Working);
        r.run(1.0);
        let clip = r.shown();
        assert!(r.d.close());
        assert_eq!((r.shown(), r.d.deadline()), (None, None));
        assert!(!r.d.close(), "nothing left to remove");
        // Open again: the same clip.
        assert!(r.d.waiting().is_some());
        r.step();
        r.run(0.3);
        assert_eq!(r.shown(), clip);
        // A result that came or ran behind the gate is not shown later.
        r.say(ProgramState::Done);
        r.run(1.0);
        r.d.close();
        assert_eq!(r.d.waiting(), None);
        r.d.report(r.now, Some(&status(ProgramState::Error)), None, true);
        r.d.close();
        assert_eq!(r.d.waiting(), None);
    }

    #[test]
    fn without_a_slot_it_waits() {
        let mut r = Rig::new();
        r.free = false;
        r.say(ProgramState::Working);
        assert_eq!((r.shown(), r.d.deadline()), (None, None));
        assert_eq!(r.d.waiting(), Some(100.0));
        r.free = true;
        r.step();
        r.run(0.5);
        assert_eq!(r.group(), Some(Group::Working));
    }

    #[test]
    fn reduce_motion_shows_one_frame() {
        let mut r = Rig::new();
        r.reduced = true;
        r.say(ProgramState::Working);
        r.run(0.2);
        let frame = r.d.view().unwrap().frame;
        assert!(frame > 0);
        assert_eq!(r.run(60.0), 0, "a still picture costs nothing");
        assert_eq!(r.d.view().unwrap().frame, frame);
        r.say(ProgramState::Done);
        assert!(r.run(5.0) < 30);
        assert_eq!(r.shown(), None);
        // Switched on and off in the middle of a loop.
        r.reduced = false;
        r.say(ProgramState::Working);
        assert!(r.run(1.0) > 10);
        r.reduced = true;
        r.step();
        assert_eq!(r.run(10.0), 0);
        r.reduced = false;
        r.step();
        assert!(r.run(1.0) > 10);
    }

    /// 80 x 24 cells of 16 x 32 px at 2x with 24 px of padding.
    fn ground() -> Ground {
        Ground {
            scale: 2.0,
            sheet: [0.0, 0.0, 1328.0, 816.0],
            grid: [24.0, 24.0, 16.0, 32.0],
            cols: 80,
            rows: 24,
        }
    }

    #[test]
    fn it_stands_in_the_corner_or_above_the_text() {
        let g = ground();
        let home = [1328 - 20 - 96, 816 - 16 - 96];
        assert_eq!(g.place(96, None, &|_, _| true), home);
        // Three rows of text at the bottom (rows 21..=23 start at 696 px): the first free place
        // ends above them.
        let at = g.place(96, None, &|r, _| r < 21);
        assert_eq!(at[0], home[0]);
        assert!(at[1] + 96 <= 696 && at[1] + 96 > 696 - 32, "{at:?}");
        // It stays there while it is free, also when the corner is free again.
        assert_eq!(g.place(96, Some(at), &|_, _| true), at);
        assert_eq!(g.place(96, Some(at), &|r, _| r > 21), home);
        // Text on the left does not matter; a full screen leaves the corner.
        assert_eq!(g.place(96, None, &|_, c| c > 60), home);
        assert_eq!(g.place(96, None, &|_, _| false), home);
        // Never above the middle of the sheet.
        assert_eq!(g.place(96, None, &|r, _| r < 8), home);
    }

    #[test]
    fn small_panes_have_none() {
        let mut g = ground();
        assert!(g.roomy());
        g.sheet = [100.0, 0.0, 699.0, 816.0];
        assert!(!g.roomy());
        g.sheet = [0.0, 0.0, 600.0, 319.0];
        assert!(!g.roomy());
        g.sheet = [0.0, 0.0, 600.0, 320.0];
        assert!(g.roomy());
    }
}
