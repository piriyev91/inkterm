//! The way of a host pane until the host is reached (FR-HOST-7, FR-HOST-9): looks at the pane a few
//! times a second, types what `hosts::run` says and keeps the question for the application's window.
//! A password goes from the helper or the window to the terminal and is dropped here at once.

use std::rc::Rc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use inkterm_core::hosts::auto::{Do, Screen, Why};

use super::Win;
use super::hosts::NOTE_FOR;
use crate::app::UserEvent;
use crate::hosts::Start;
use crate::hosts::helper::Secret;
use crate::hosts::run::{Ask, LOOK, Reason, Run, is_report, screen, stop_text};
use crate::layout::tree::PaneId;

impl Win {
    /// Follows the connection `start` in pane `id`.
    pub(super) fn follow_host(&mut self, id: PaneId, start: &Start) {
        let run = match (&start.pane.nonce, &start.way) {
            (Some(n), Some(way)) => Some(Run::new(n.clone(), way.clone(), Instant::now())),
            _ => None,
        };
        self.panes.at_mut(id).pane.host_run = run.map(Box::new);
    }

    /// The person typed into pane `id`.
    pub(super) fn host_typed(&self, id: PaneId, bytes: &[u8]) {
        if let Some(run) = &self.panes.at(id).pane.host_run
            && !is_report(bytes)
        {
            run.person.set(true);
        }
    }

    /// When a connection has to be looked at.
    pub(crate) fn hosts_deadline(&self) -> Option<Instant> {
        self.panes
            .each()
            .filter_map(|(_, s)| Some(s.pane.host_run.as_ref()?.next))
            .min()
    }

    /// Looks at the connections that are due.
    pub(crate) fn hosts_tick(&mut self, now: Instant) {
        let due: Vec<PaneId> = self
            .panes
            .each()
            .filter(|(_, s)| s.pane.host_run.as_ref().is_some_and(|r| now >= r.next))
            .map(|(id, _)| id)
            .collect();
        for id in due {
            // Out of the pane while it works, back when there is more to do.
            let Some(mut run) = self.panes.at_mut(id).pane.host_run.take() else {
                continue;
            };
            run.next = now + LOOK;
            if self.host_look(id, &mut run, now) {
                self.panes.at_mut(id).pane.host_run = Some(run);
            }
        }
    }

    /// One look at `run` in pane `id`; `false` when it is over.
    fn host_look(&mut self, id: PaneId, run: &mut Run, now: Instant) -> bool {
        let hosts = Rc::clone(&self.hosts);
        let Some(logged_in) = hosts.logged_in(&run.nonce) else {
            return false;
        };
        let was_in_login = run.auto.in_login();
        if was_in_login && !logged_in {
            run.person.set(false);
            run.ssh_asks(hosts.asks(&run.nonce), |i| hosts.reason(i));
            return true;
        }
        if was_in_login {
            // Every login of the local `ssh` was accepted.
            run.ask = None;
            self.host_keep(run.accepted(run.logins()));
            tracing::info!(pane = id.0, "hosts: logged in");
        }
        // Scrolled back: the look waits, and so does a password that comes meanwhile.
        let Some(seen) = screen(&self.panes.at(id).pane.term.peek()) else {
            return true;
        };
        let at = run.time(now);
        self.host_given(id, run, at, &seen);
        if run.auto.is_over() {
            return !run.given.is_empty();
        }
        let person = run.person.take();
        let step = run.auto.step().cloned();
        let act = run.auto.look(at, true, person, &seen);
        if act.is_some() {
            run.ask = None;
        }
        if !run.auto.wants_password() {
            run.line_asks(at, &seen);
        }
        match act {
            None => {}
            Some(Do::Type(command)) => {
                tracing::info!(pane = id.0, "hosts: typed the command");
                let _ = self
                    .panes
                    .at(id)
                    .pane
                    .term
                    .write_input(format!("{command}\r").as_bytes());
            }
            Some(Do::Password { n, saved }) => {
                let item = step.as_ref().and_then(|s| s.item.as_deref());
                if item.is_some_and(|i| hosts.is_held(i)) {
                    run.typed_asks(n, Reason::Held);
                } else if saved && item.is_some() {
                    // One order for a command, also when its question went and came back.
                    if run.given.iter().all(|(k, _)| *k != n) {
                        let rx = hosts.give(&run.nonce, run.ticket(n));
                        run.given.push((n, rx));
                    }
                } else {
                    run.typed_asks(n, Reason::NotSaved);
                }
            }
            Some(Do::Accepted(n)) => {
                hosts.passed(&run.nonce, run.ticket(n));
                self.host_keep(run.accepted(run.ticket(n)));
            }
            Some(Do::Refused(n)) => {
                tracing::info!(pane = id.0, "hosts: a password was refused");
                run.forget(run.ticket(n));
                hosts.refused(&run.nonce, run.ticket(n));
                if run.auto.wants_password() {
                    run.typed_asks(n, Reason::Refused);
                } else {
                    self.host_stopped(id, Why::Refused, step.as_ref());
                }
            }
            Some(Do::Stop(why)) => {
                // Nobody will say whether the saved password was taken: the others need not wait.
                if matches!(why, Why::Failed | Why::NoAnswer) {
                    hosts.refused(&run.nonce, run.ticket(run.auto.at()));
                }
                self.host_stopped(id, why, step.as_ref());
            }
            Some(Do::Done) => tracing::info!(pane = id.0, "hosts: the host is reached"),
        }
        !run.auto.is_over() || !run.given.is_empty()
    }

    /// Takes what the helper has for `run`. A saved password goes only to the question of the
    /// command it was asked for, and not into something the person has begun to type.
    fn host_given(&self, id: PaneId, run: &mut Run, at: Duration, seen: &Screen) {
        let mut open = Vec::new();
        for (n, rx) in std::mem::take(&mut run.given) {
            let now = n == run.auto.at() && run.auto.wants_password();
            match rx.try_recv() {
                Err(TryRecvError::Empty) => open.push((n, rx)),
                Ok(Some(p)) => {
                    if now && !run.person.get() && run.auto.may_answer(at, seen, true) {
                        self.host_write(id, &p.line());
                    } else {
                        // Not sent: nothing is open.
                        self.hosts.passed(&run.nonce, run.ticket(n));
                    }
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    if now {
                        run.typed_asks(n, Reason::NotSaved);
                    }
                }
            }
        }
        run.given = open;
    }

    fn host_stopped(
        &mut self,
        id: PaneId,
        why: Why,
        step: Option<&inkterm_core::hosts::connect::Typed>,
    ) {
        tracing::info!(pane = id.0, ?why, "hosts: nothing more is typed");
        if let Some(text) = step.and_then(|s| stop_text(why, s)) {
            self.show_notice_for(id, &format!(" {text} "), NOTE_FOR * 2);
        }
    }

    fn host_write(&self, id: PaneId, line: &Secret) {
        if self
            .panes
            .at(id)
            .pane
            .term
            .write_input(line.bytes())
            .is_err()
        {
            tracing::warn!("hosts: input queue full; the answer was not sent");
        }
    }

    /// Saves the person's passwords that were just accepted.
    fn host_keep(&self, accepted: Vec<(String, Secret)>) {
        for (item, password) in accepted {
            let proxy = self.proxy.clone();
            self.hosts.keep(item, &password, move |event| {
                let _ = proxy.send_event(UserEvent::Host(None, event));
            });
        }
    }

    /// The open questions of this window's connections.
    pub(crate) fn host_asks(&self) -> impl Iterator<Item = (PaneId, &Ask)> {
        self.panes
            .each()
            .filter_map(|(id, s)| Some((id, s.pane.host_run.as_ref()?.ask.as_ref()?)))
    }

    /// The person closed the question `ask` (`answer`: `None`) or answered it. `keep`: save the
    /// password once it was accepted.
    pub(crate) fn host_answer(&mut self, id: PaneId, ask: u64, answer: Option<Secret>, keep: bool) {
        let hosts = Rc::clone(&self.hosts);
        let Some(slot) = self.pane_mut(id) else {
            return;
        };
        let Some(mut run) = slot.host_run.take() else {
            return;
        };
        if run.ask.as_ref().is_some_and(|a| a.id == ask)
            && let Some(asked) = run.take_ask()
            && let Some(answer) = answer
        {
            let at = run.time(Instant::now());
            // As with typing: the answer needs the live lines.
            let term = &self.panes.at(id).pane.term;
            term.scroll(inkterm_term::Scroll::Bottom);
            let seen = screen(&term.peek());
            // Only while the question still stands: the answer must not reach anything else.
            let now = hosts.asks(&run.nonce);
            if run.stands(&asked, at, now.as_ref(), seen.as_ref()) {
                self.host_write(id, &answer.line());
                run.auto.answered(at);
                if keep {
                    run.keep(asked, answer);
                }
            }
        }
        self.panes.at_mut(id).pane.host_run = Some(run);
    }

    /// Whether the saved password of `item` is on hold: the red mark of its row.
    pub(super) fn host_held(&self, login: &str) -> bool {
        self.hosts
            .is_held(&inkterm_core::hosts::connect::login_item(login))
    }
}
