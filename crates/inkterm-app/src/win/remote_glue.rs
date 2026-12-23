//! The window's side of server panes (WP-SS6b): status from the server's `PaneEvent`s for every
//! pane (D-SS-11), lazy mirrors (D-SS-12), `Pane.Seen`, and the statuses a relaunch finds.

use std::time::{Duration, Instant};

use inkterm_mux::remote::RemotePane;
use inkterm_mux_proto::PaneEventKind;
use inkterm_workspace::{Event, PaneStatus};

use super::Win;
use crate::convert;
use crate::layout::space::pane_ref;
use crate::layout::tree::PaneId;

impl Win {
    /// The pane of this window that is the server's pane `key`.
    pub(crate) fn pane_of_key(&self, key: u64) -> Option<PaneId> {
        self.model.all_panes().into_iter().find(|&id| {
            self.panes
                .get(id)
                .and_then(|s| s.pane.remote.as_ref())
                .is_some_and(|r| r.key() == key)
        })
    }

    /// Subscribes the shown panes whose mirror is not subscribed yet (D-SS-12): a tab is
    /// subscribed when it is first shown in this run and stays subscribed. The pane asks for its
    /// own size at once, so the replay is reflowed to it.
    pub(crate) fn subscribe_shown(&self) {
        if let Some(c) = self.model.computed() {
            for p in &c.panes {
                self.subscribe_pane(p.pane);
            }
        }
    }

    /// Whether panes wait for a mirror in the background and the window's layout knows their
    /// sizes (FR-SP-3).
    pub(crate) fn mirrors_due(&self) -> bool {
        !self.mirrors_wanted.is_empty() && self.model.computed().is_some()
    }

    /// Subscribes the next pane that runs a command and was never shown: one a turn of the event
    /// loop, so a relaunch with many tabs does not stall. Not tied to frames: a covered,
    /// minimised or hidden window draws none.
    pub(crate) fn subscribe_wanted(&mut self) {
        if !self.mirrors_due() {
            return;
        }
        while let Some(id) = self.mirrors_wanted.pop_front() {
            if self.subscribe_pane(id) {
                break;
            }
        }
    }

    /// Subscribes the mirror of pane `id`. False when there is nothing to subscribe.
    fn subscribe_pane(&self, id: PaneId) -> bool {
        let Some(slot) = self.panes.get(id) else {
            return false;
        };
        let Some(remote) = slot.pane.remote.as_ref().filter(|r| !r.is_subscribed()) else {
            return false;
        };
        let size = slot.pane.term.size();
        match remote.subscribe(size) {
            Ok(true) => {
                slot.pane.term.resize(size);
                tracing::debug!(key = remote.key(), "mirror subscribed");
            }
            Ok(false) => {}
            Err(e) => {
                tracing::warn!(key = remote.key(), "session server: subscribe failed: {e}");
            }
        }
        true
    }

    /// A command runs in pane `id`, shown or not: its mirror tells what the program reports
    /// (OSC 7501), which the server does not send (FR-SP-3).
    fn want_mirror(&mut self, id: PaneId) {
        self.mirrors_wanted.push_back(id);
    }

    /// What the server reports about pane `id` (D-SS-11): sidebar status, bell, sound, Dock
    /// badge and notification for every server pane, shown or not. A subscribed pane's title
    /// and output come from its mirror; a pane without one takes them from here.
    pub(crate) fn server_event(&mut self, id: PaneId, event: &PaneEventKind) {
        let in_active_tab = self.model.active().panes().contains(&id);
        let subscribed = self
            .panes
            .get(id)
            .and_then(|s| s.pane.remote.as_ref())
            .is_some_and(RemotePane::is_subscribed);
        match event {
            PaneEventKind::Bell => {
                self.owe_seen(id);
                self.sidebar_status(id, id, Event::Bell);
                if !in_active_tab && self.model.note_bell(id) {
                    self.force_frame = true;
                }
                self.bell();
            }
            PaneEventKind::CommandRunning { running } => {
                self.sidebar_status(id, id, Event::CommandRunning { running: *running });
                if *running && !subscribed {
                    self.want_mirror(id);
                }
            }
            PaneEventKind::CommandFinished {
                exit,
                ran,
                duration_ms,
            } => {
                self.owe_seen(id);
                self.sidebar_status(
                    id,
                    id,
                    Event::CommandFinished {
                        ran: *ran,
                        status: *exit,
                    },
                );
                let duration = Duration::from_millis(duration_ms.unwrap_or(0));
                self.command_finished(id, *exit, duration, in_active_tab);
            }
            PaneEventKind::Output => {
                if !subscribed {
                    self.owe_seen(id);
                    self.sidebar_status(id, id, Event::Output);
                }
            }
            PaneEventKind::Exit { .. } => {
                self.sidebar_status(id, id, Event::ChildExit);
                self.actor_child_exited(id);
                // The on-exit rule runs on the mirror's end: a pane without one subscribes now.
                if !subscribed
                    && let Some(slot) = self.panes.get(id)
                    && let Some(remote) = &slot.pane.remote
                {
                    let _ = remote.subscribe(slot.pane.term.size());
                }
            }
            PaneEventKind::Title { title } => {
                if !subscribed {
                    let pane = &mut self.panes.at_mut(id).pane;
                    pane.title = (!title.is_empty()).then(|| convert::sanitize_title(title));
                    self.sidebar_paint.mark_dirty();
                    self.force_frame = true;
                }
            }
            PaneEventKind::Notice { code } => {
                if let Some(text) = notice_text(code) {
                    tracing::info!(code = %code, "session server: pane notice");
                    self.show_notice(id, &format!(" {text} "));
                }
            }
            PaneEventKind::Cwd { .. } | PaneEventKind::Fault { .. } | PaneEventKind::Other => {}
        }
    }

    /// The server's statuses of this window's server panes, taken over once after a restore
    /// (AC-2.3: a relaunch shows every mark without a mirror).
    pub(crate) fn import_server_status(&mut self) {
        let now = Instant::now().saturating_duration_since(self.started);
        let mut any = false;
        for id in self.model.all_panes() {
            let Some(key) = self
                .panes
                .get(id)
                .and_then(|s| s.pane.remote.as_ref())
                .map(RemotePane::key)
            else {
                continue;
            };
            let Some(snap) = crate::mux_link::status_of(key) else {
                continue;
            };
            if snap.running_for_ms.is_some() {
                self.want_mirror(id);
            }
            let status = PaneStatus::from_snapshot(snap, now);
            if status != PaneStatus::default()
                && self
                    .model
                    .sidebar
                    .import_status(pane_ref(id), status)
                    .is_ok()
            {
                self.panes.at_mut(id).pane.seen_owed = true;
                any = true;
            }
        }
        if any {
            self.sidebar_paint.mark_dirty();
            self.force_frame = true;
        }
    }

    fn owe_seen(&mut self, id: PaneId) {
        if let Some(slot) = self.panes.get_mut(id)
            && slot.pane.remote.is_some()
        {
            slot.pane.seen_owed = true;
        }
    }

    /// Sends `Pane.Seen` for every server pane the sidebar now shows as seen after the server
    /// reported something unseen (D-SS-11), so the server's flags follow.
    pub(crate) fn settle_seen(&mut self) {
        for id in self.model.all_panes() {
            let Some(slot) = self.panes.get(id) else {
                continue;
            };
            if !slot.pane.seen_owed {
                continue;
            }
            let st = self.model.sidebar.status().pane(pane_ref(id));
            if st.bell_unseen() || st.result_unseen() || st.output_unseen() {
                continue;
            }
            if let Some(key) = slot.pane.remote.as_ref().map(RemotePane::key) {
                crate::mux_link::pane_seen(key);
            }
            self.panes.at_mut(id).pane.seen_owed = false;
        }
    }
}

/// The text of a server `Notice` code; `None` for a code this build does not know.
fn notice_text(code: &str) -> Option<&'static str> {
    (code == inkterm_mux_proto::ErrCode::NOTICE_RESUME_NO_PROMPT).then_some(RESUME_NO_PROMPT)
}

/// D-SS-51 notice.
pub(crate) const RESUME_NO_PROMPT: &str = "Agent not resumed: the shell showed no prompt.";
