//! Panes of hosts (`docs/specs/hosts.md`, FR-HOST-6, FR-HOST-10): connect, the end of a connection,
//! connect again. The list, the folders and the holds are in `crate::hosts`.

use std::rc::Rc;
use std::time::Duration;

use crate::app::UserEvent;
use crate::hosts::{HostEvent, Start, hold_text, offers_retry};
use crate::layout::tree::PaneId;

use super::Win;

/// How long a note about a connection stays.
pub(super) const NOTE_FOR: Duration = Duration::from_secs(8);

impl Win {
    /// Sends `event` to the application.
    pub(crate) fn host_event(&self, event: HostEvent) {
        let id = self.window.id();
        let _ = self.proxy.send_event(UserEvent::Host(Some(id), event));
    }

    /// The pane of the host `id`, a connected one first.
    pub(crate) fn host_pane(&self, id: &str) -> Option<PaneId> {
        let of_host = |p: &&(PaneId, bool)| p.1;
        let all: Vec<(PaneId, bool)> = self
            .panes
            .each()
            .filter_map(|(pn, s)| {
                let h = s.pane.host.as_ref().filter(|h| h.id == id)?;
                Some((pn, s.pane.hold.is_none() && !h.retry))
            })
            .collect();
        all.iter().find(of_host).or(all.first()).map(|p| p.0)
    }

    /// Whether the host `id` has a connected pane here.
    pub(crate) fn host_is_open(&self, id: &str) -> bool {
        self.panes
            .each()
            .any(|(_, s)| s.pane.hold.is_none() && s.pane.host.as_ref().is_some_and(|h| h.id == id))
    }

    /// Goes to pane `id` and, when it waits for it, connects it again.
    pub(crate) fn show_host_pane(&mut self, id: PaneId) {
        let pane = inkterm_workspace::PaneRef::new(id.0);
        self.select_sidebar_row(inkterm_workspace::RowTarget::Pane(pane));
        if self.panes.active_id() == id && self.host_waits() {
            self.reconnect_host(id);
        }
    }

    /// A new tab connected to the host `id`.
    pub(crate) fn connect_host(&mut self, id: &str) {
        let start = match Rc::clone(&self.hosts).start(id) {
            Ok(s) => s,
            Err(e) => {
                self.show_notice_for(self.panes.active_id(), &format!(" {e} "), NOTE_FOR);
                return;
            }
        };
        if self.new_tab_with(None, Some(&start)) {
            self.host_started(self.panes.active_id(), &start);
        } else {
            self.hosts.end(&mut start.pane.clone());
        }
    }

    /// The note of a started connection.
    pub(crate) fn host_started(&mut self, id: PaneId, start: &Start) {
        tracing::info!(pane = id.0, "hosts: a connection started");
        if let Some(note) = &start.note {
            self.show_notice_for(id, &format!(" {note} "), NOTE_FOR);
        }
        self.follow_host(id, start);
        self.hosts.touch();
    }

    /// Whether the active pane shows "Enter: connect".
    pub(crate) fn host_waits(&self) -> bool {
        let p = &self.panes.active().pane;
        p.hold.is_some() && p.host.as_ref().is_some_and(|h| h.retry)
    }

    /// The program of pane `id` ended. Returns `true` when it was a connection that is offered
    /// again; every other end follows `on_exit`.
    pub(super) fn host_ended(&mut self, id: PaneId, status: Option<i32>) -> bool {
        let hosts = Rc::clone(&self.hosts);
        let Some(host) = &mut self.panes.at_mut(id).pane.host else {
            return false;
        };
        let refused = hosts.end(host);
        if !refused && !offers_retry(status) {
            return false;
        }
        self.wait_for_enter(id, hold_text(status, refused));
        true
    }

    /// Pane `id` shows `text` and waits for Enter.
    fn wait_for_enter(&mut self, id: PaneId, text: String) {
        let pane = &mut self.panes.at_mut(id).pane;
        if let Some(host) = &mut pane.host {
            host.retry = true;
        }
        pane.host_run = None;
        pane.hold = Some(text);
        pane.snapshot_due = true;
        self.hosts.touch();
        self.force_frame = true;
        self.window.request_redraw();
    }

    /// The session server of the host pane `id` is gone: it does not connect by itself.
    pub(super) fn offer_connect(&mut self, id: PaneId) {
        let hosts = Rc::clone(&self.hosts);
        let host = &mut self.panes.at_mut(id).pane.host;
        let refused = host.as_mut().is_some_and(|h| hosts.end(h));
        self.wait_for_enter(id, hold_text(None, refused));
    }

    /// Connects the held host pane `id` again, in its place.
    pub(crate) fn reconnect_host(&mut self, id: PaneId) {
        let Some(host) = self.pane_ref(id).and_then(|p| p.host.clone()) else {
            return;
        };
        let started = Rc::clone(&self.hosts).start(&host.id).and_then(|start| {
            self.respawn_host(id, &start).inspect_err(|_| {
                self.hosts.end(&mut start.pane.clone());
            })?;
            Ok(start)
        });
        match started {
            Ok(start) => self.host_started(id, &start),
            Err(e) => self.show_notice_for(id, &format!(" {e} "), NOTE_FOR),
        }
    }
}
