//! Terminal events of every pane of a window: titles, bells, child exits, clipboard writes.

use super::{DEFAULT_TITLE, Win};
use crate::cli::OnExit;
use crate::convert;
use crate::layout::tree::PaneId;
use crate::layout::window::Closed;
use inkterm_term::TermEvent;
use std::time::Instant;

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
    /// Takes the events of every pane (the wakeup does not say which pane it was for).
    pub(crate) fn process_events(&mut self, on_exit: OnExit) -> Outcome {
        let mut exits: Vec<(PaneId, Option<i32>)> = Vec::new();
        for id in self.model.all_panes() {
            let focused_tab = self.model.active().panes().contains(&id);
            let r = self.with_pane(id, |w| w.pane_events(id, on_exit, focused_tab));
            match r {
                Some(Flow::Bench(report)) => return Outcome::Bench(report),
                Some(Flow::Close(status)) => exits.push((id, status)),
                Some(Flow::Keep) | None => {}
            }
        }
        let mut last = None;
        for (id, status) in exits {
            last = status;
            if matches!(self.close_pane_id(id), Some(Closed::Window(_))) {
                return Outcome::WindowClosed(last);
            }
        }
        let _ = last;
        Outcome::None
    }

    /// Events of the loaded pane `id`.
    fn pane_events(&mut self, id: PaneId, on_exit: OnExit, in_active_tab: bool) -> Flow {
        self.pane.snapshot_due = true;
        let focused = self.model.focused() == id;
        let mut flow = Flow::Keep;
        for ev in self.pane.term.take_events() {
            match ev {
                TermEvent::Title(t) => {
                    tracing::trace!(title = %t, "title");
                    let t = convert::sanitize_title(&t);
                    if focused {
                        self.window.set_title(&t);
                    }
                    self.pane.title = Some(t);
                    self.force_frame = true;
                }
                TermEvent::ResetTitle => {
                    self.pane.title = None;
                    if focused {
                        self.window.set_title(DEFAULT_TITLE);
                    }
                    self.force_frame = true;
                }
                TermEvent::Bell => {
                    if !in_active_tab && self.model.window.note_bell(id) {
                        self.force_frame = true;
                    }
                    self.bell();
                }
                TermEvent::ChildExit(status) => {
                    tracing::info!(?status, pane = id.0, "child exited");
                    if let Some(b) = &self.bench {
                        return Flow::Bench(b.report(Instant::now()));
                    }
                    let close = match on_exit {
                        OnExit::Close => true,
                        OnExit::Hold => false,
                        OnExit::Auto => status == Some(0),
                    };
                    if close {
                        flow = Flow::Close(status);
                    } else {
                        self.pane.hold = Some(match status {
                            Some(n) => format!("[process exited with status {n}]"),
                            None => "[process exited]".to_owned(),
                        });
                        self.force_frame = true;
                    }
                }
                TermEvent::Fault(msg) => {
                    tracing::error!(%msg, "pane fault");
                    self.pane.hold = Some(format!(
                        "[terminal fault: {}]",
                        convert::sanitize_title(&msg)
                    ));
                    self.force_frame = true;
                }
                TermEvent::ClipboardStore(_, text) => {
                    // OSC 52 write (SEC-2: allowed by default, size-capped by the core).
                    if let Some(cb) = self.clipboard()
                        && let Err(e) = cb.set_text(text)
                    {
                        tracing::warn!("clipboard: {e}");
                    }
                }
                TermEvent::ClipboardLoadRequest(_) => self.clipboard_load_request(),
                // The app switched mouse modes: the I-beam / arrow follows at once (D141).
                TermEvent::MouseCursorDirty => {
                    if in_active_tab && self.hover_pane == Some(id) {
                        self.update_pointer_icon();
                    }
                }
                // OSC 133 D: a long command that ended out of sight notifies (FR-SH-2).
                TermEvent::CommandFinished {
                    status,
                    duration,
                    ran,
                } => {
                    self.command_finished(status, duration, in_active_tab);
                    self.mark_finished(id, status, ran, in_active_tab);
                }
                TermEvent::Cwd { .. }
                | TermEvent::PromptMark(_)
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
