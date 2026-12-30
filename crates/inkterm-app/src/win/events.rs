//! Terminal events of one pane of a window: titles, bells, child exits, clipboard writes.

use super::Win;
use crate::cli::OnExit;
use crate::convert;
use crate::layout::tree::PaneId;
use crate::layout::window::Closed;
use inkterm_term::{PromptMarkKind, TermEvent};
use inkterm_workspace::Event;
use std::time::Instant;

/// Whether a terminal event can change a sidebar label or status (titles, cwd, marks, bell,
/// exit). Cursor, mouse-pointer, image and clipboard events cannot, so they keep the view.
fn label_event(ev: &TermEvent) -> bool {
    !matches!(
        ev,
        TermEvent::CursorBlinkingChange
            | TermEvent::MouseCursorDirty
            | TermEvent::ImageDiscarded(_)
            | TermEvent::ClipboardStore(..)
    )
}

/// An OSC 133 mark (any of `A`, `B`, `C`, `D`): the shell reports its prompt and commands, so
/// the fallback title needs no poll (B-002).
fn shell_mark(ev: &TermEvent) -> bool {
    matches!(ev, TermEvent::PromptMark(_))
}

/// The OSC 133 marks that refresh the automatic title: command start (`C`) and end (`D`).
pub(crate) fn title_refresh_mark(ev: &TermEvent) -> bool {
    matches!(
        ev,
        TermEvent::PromptMark(m)
            if matches!(m.kind, PromptMarkKind::OutputStart | PromptMarkKind::CommandEnd(_))
    )
}

/// What the events asked of the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing beyond redrawing.
    None,
    /// `--bench-cat` finished: the report was built, the application ends.
    Bench(String),
    /// The last pane closed, so the window closes; the status of the last child that exited.
    WindowClosed(Option<i32>),
}

impl Win {
    /// Takes the events of pane `id`, the pane a wakeup named (refactor step 3). A pane this
    /// window does not hold gives [`Outcome::None`].
    pub(crate) fn process_pane_events(&mut self, id: PaneId, on_exit: OnExit) -> Outcome {
        let focused_tab = self.model.active().panes().contains(&id);
        let flow = if self.panes.has(id) {
            Some(self.pane_events(id, on_exit, focused_tab))
        } else {
            None
        };
        match flow {
            Some(Flow::Bench(report)) => Outcome::Bench(report),
            Some(Flow::Close(status)) => {
                if matches!(self.close_pane_id(id), Some(Closed::Window(_))) {
                    Outcome::WindowClosed(status)
                } else {
                    Outcome::None
                }
            }
            Some(Flow::Keep) | None => Outcome::None,
        }
    }

    /// Events of pane `id`.
    #[allow(
        clippy::too_many_lines,
        reason = "one arm per terminal event; each arm is a single call into the window"
    )]
    fn pane_events(&mut self, id: PaneId, on_exit: OnExit, in_active_tab: bool) -> Flow {
        let pane = &mut self.panes.at_mut(id).pane;
        pane.snapshot_due = true;
        // TS-5: the first wakeup of a pane is its child's first output (the reader wakes when
        // it has bytes), and the pane's label is read again on it.
        if pane.first_output.is_none() {
            pane.first_output = Some(Instant::now());
        }
        let focused = self.model.focused() == id;
        // A server pane's status, bell, notification and Dock badge come from the server's
        // events for every pane (D-SS-11, `Win::server_event`); its mirror keeps the effects
        // tied to a drawn frame.
        let remote = self.panes.at(id).pane.remote.is_some();
        let mut flow = Flow::Keep;
        for ev in self.panes.at(id).pane.term.take_events() {
            // Titles, bells, marks and cwd feed the sidebar's labels (FR-SB-7, D-SB-ad): an event
            // rebuilds its view on the next draw. Output does not pass through here.
            if label_event(&ev) {
                self.sidebar_paint.mark_dirty();
            }
            if shell_mark(&ev) {
                self.panes.at_mut(id).pane.shell_marks_seen = true;
            }
            if focused && title_refresh_mark(&ev) {
                self.refresh_title(id);
                self.force_frame = true;
            }
            match ev {
                TermEvent::Title(t) => {
                    tracing::trace!(title = %t, "title");
                    let t = convert::sanitize_title(&t);
                    self.panes.at_mut(id).pane.title = Some(t);
                    if focused {
                        self.sync_window_title();
                    }
                    self.force_frame = true;
                }
                TermEvent::ResetTitle => {
                    self.panes.at_mut(id).pane.title = None;
                    if focused {
                        self.refresh_title(id);
                    }
                    self.force_frame = true;
                }
                TermEvent::Bell => {
                    if !remote {
                        self.sidebar_status(id, id, Event::Bell);
                        if !in_active_tab && self.model.note_bell(id) {
                            self.force_frame = true;
                        }
                        self.bell();
                    }
                }
                TermEvent::ChildExit(_)
                    if self
                        .panes
                        .at(id)
                        .pane
                        .remote
                        .as_ref()
                        .is_some_and(inkterm_mux::remote::RemotePane::lost) =>
                {
                    // The server went away, not the pane: the window starts it again once a
                    // server is back (D-SS-5); no on-exit rule.
                    tracing::info!(pane = id.0, "session server: a pane lost its server");
                }
                TermEvent::ChildExit(status) => {
                    tracing::info!(?status, pane = id.0, "child exited");
                    self.actor_child_exited(id);
                    if !remote {
                        self.sidebar_status(id, id, Event::ChildExit);
                    }
                    if let Some(b) = &self.bench {
                        return Flow::Bench(format!(
                            "{}\n{}",
                            b.report(Instant::now()),
                            self.pace_line()
                        ));
                    }
                    if self.host_ended(id, status) {
                        continue;
                    }
                    let close = match on_exit {
                        OnExit::Close => true,
                        OnExit::Hold => false,
                        OnExit::Auto => status == Some(0),
                    };
                    if close {
                        flow = Flow::Close(status);
                    } else {
                        self.panes.at_mut(id).pane.hold = Some(match status {
                            Some(n) => format!("[process exited with status {n}]"),
                            None => "[process exited]".to_owned(),
                        });
                        self.force_frame = true;
                    }
                }
                TermEvent::Fault(msg) => {
                    tracing::error!(%msg, "pane fault");
                    self.panes.at_mut(id).pane.hold = Some(format!(
                        "[terminal fault: {}]",
                        convert::sanitize_title(&msg)
                    ));
                    self.force_frame = true;
                    self.actor_child_exited(id);
                }
                TermEvent::ClipboardStore(_, text) => {
                    // OSC 52 write (SEC-2: allowed by default, size-capped by the core).
                    if let Some(cb) = self.clipboard()
                        && let Err(e) = cb.set_text(text)
                    {
                        tracing::warn!("clipboard: {e}");
                    }
                }
                TermEvent::ClipboardLoadRequest(_) => self.clipboard_load_request(id),
                // The app switched mouse modes: the I-beam / arrow follows at once (D141).
                TermEvent::MouseCursorDirty => {
                    if in_active_tab && self.hover_pane == Some(id) {
                        self.update_pointer_icon(id);
                    }
                }
                // OSC 133 D: a long command that ended out of sight notifies (FR-SH-2).
                TermEvent::CommandFinished {
                    status,
                    duration,
                    ran,
                } => {
                    if !remote {
                        self.sidebar_status(id, id, Event::CommandFinished { ran, status });
                        self.command_finished(id, status, duration, in_active_tab);
                    }
                    self.mark_finished(id, status, ran, in_active_tab);
                }
                TermEvent::Cwd { host, path } => {
                    // The fallback title shows the folder (D-FIX-13).
                    if focused {
                        // The focused pane's folder names its workspace (D-SB-m).
                        self.sidebar_cwd(id, id, host, path);
                        self.refresh_title(id);
                        self.force_frame = true;
                    }
                }
                // Running state of the pane's command (FR-SB-7, D294): the sidebar's source.
                TermEvent::CommandRunning { running } => {
                    if !remote {
                        self.sidebar_status(id, id, Event::CommandRunning { running });
                    }
                }
                TermEvent::ProgramStatus(status) => self.actor_status(id, status.as_ref()),
                TermEvent::PromptMark(_)
                | TermEvent::CursorBlinkingChange
                | TermEvent::ImageDiscarded(_) => {}
            }
        }
        flow
    }
}

enum Flow {
    Keep,
    Close(Option<i32>),
    Bench(String),
}

#[cfg(test)]
mod title_tests {
    use super::*;
    use inkterm_term::{LineId, PromptMark, PromptMarkKind, Screen};

    fn mark(kind: PromptMarkKind) -> TermEvent {
        TermEvent::PromptMark(PromptMark {
            kind,
            line: LineId {
                screen: Screen::Primary,
                value: 0,
            },
            col: 0,
        })
    }

    #[test]
    fn osc_133_c_and_d_refresh_the_title_and_any_mark_stops_the_poll() {
        // OSC 133;C (command output start) and ;D (command end) refresh the automatic title.
        assert!(title_refresh_mark(&mark(PromptMarkKind::OutputStart)));
        assert!(title_refresh_mark(&mark(PromptMarkKind::CommandEnd(Some(
            0
        )))));
        // A and B do not, but they still show the shell reports its marks.
        assert!(!title_refresh_mark(&mark(PromptMarkKind::PromptStart)));
        assert!(!title_refresh_mark(&mark(PromptMarkKind::CommandStart)));
        assert!(shell_mark(&mark(PromptMarkKind::PromptStart)));
        assert!(!shell_mark(&TermEvent::Bell));
        assert!(!title_refresh_mark(&TermEvent::Bell));
    }
}
