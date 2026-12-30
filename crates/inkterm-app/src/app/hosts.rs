//! Hosts, gateways and logins in the application (`docs/specs/hosts.md`): the list and its file, and which
//! window a connection goes to. The panes are in `win/hosts.rs`.

use std::collections::BTreeSet;
use std::rc::Rc;

use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

use super::{App, UserEvent};
use crate::config_bridge::banner_text;
use crate::hosts::form::Kind;
use crate::hosts::{HostEvent, Hub, Programs, Start};
use crate::menu::HostCommand;

impl App {
    /// Loads `hosts.toml` beside the config file and watches it. Called once, before the loop.
    pub(crate) fn hosts_init(&mut self) {
        let config = self.config.as_ref().and_then(|c| c.path());
        let root = crate::ipc::default_dir().join("connect");
        let state = crate::layout::session::default_path();
        let hub = Hub::new(
            config,
            Programs::of(&self.opts),
            root,
            state.as_deref().and_then(std::path::Path::parent),
        );
        if let Some(file) = hub.file() {
            let proxy = self.proxy.clone();
            let watch = inkterm_config::ConfigWatcher::spawn_raw(file.to_path_buf(), move |_| {
                let _ = proxy.send_event(UserEvent::Host(None, HostEvent::Changed));
            });
            match watch {
                Ok(w) => self.hosts_watch = Some(w),
                Err(e) => tracing::warn!("hosts: cannot watch the file: {e}"),
            }
        }
        self.hosts = Rc::new(hub);
        #[cfg(feature = "e2e-hooks")]
        self.hosts_script();
        self.hosts_reload();
    }

    /// Reads the file; a faulty one keeps the last good list and shows the banner.
    fn hosts_reload(&mut self) {
        match self.hosts.reload() {
            Ok(warnings) if warnings.is_empty() => self.hosts_banner = None,
            Ok(w) => self.hosts_banner = Some((banner_text(&w, &[]), false)),
            Err(e) => self.hosts_banner = Some((banner_text(&e, &[]), true)),
        }
        self.hosts_show_banner();
        self.hosts_shown();
    }

    /// Shows a waiting message about the file once there is a window.
    fn hosts_show_banner(&mut self) {
        if !self.wins.is_empty()
            && let Some((text, error)) = self.hosts_banner.take()
        {
            self.show_config_banner(text.trim(), error);
        }
    }

    /// The menu and the sidebars follow the list.
    pub(super) fn hosts_shown(&mut self) {
        if let Some(menu) = &self.menu {
            menu.set_hosts(&menu_names(&self.hosts));
        }
        for w in self.wins.values_mut() {
            w.sidebar_paint.mark_dirty();
            w.window.request_redraw();
        }
    }

    /// After the start-up windows are there: ends what earlier runs left behind.
    pub(super) fn hosts_sweep(&mut self) {
        let live: BTreeSet<String> = self
            .wins
            .values()
            .flat_map(|w| w.panes.each())
            .filter_map(|(_, s)| s.pane.host.as_ref()?.nonce.clone())
            .collect();
        self.hosts.sweep(&live);
        self.hosts_show_banner();
    }

    /// After a connection started or ended: which hosts are open, in any window.
    pub(super) fn hosts_settle(&mut self) {
        if !self.hosts.take_touched() {
            return;
        }
        let open = self
            .wins
            .values()
            .flat_map(|w| w.panes.each())
            .filter(|(_, s)| s.pane.hold.is_none())
            .filter_map(|(_, s)| Some(s.pane.host.as_ref()?.id.clone()))
            .collect();
        self.hosts.set_open(open);
        self.hosts_shown();
    }

    /// An item of Shell > Connect or of a row's menu.
    pub(super) fn host_command(
        &mut self,
        el: &ActiveEventLoop,
        window: Option<WindowId>,
        cmd: &HostCommand,
    ) {
        let connect = |id: &String, another| HostEvent::Connect {
            id: id.clone(),
            another,
        };
        let event = match cmd {
            HostCommand::Connect(id) => connect(id, false),
            HostCommand::Another(id) => connect(id, true),
            HostCommand::EditHost(id) => HostEvent::EditHost(Some(id.clone())),
            HostCommand::NewHost => HostEvent::EditHost(None),
            HostCommand::EditGateway(id) => HostEvent::EditGateway(Some(id.clone())),
            HostCommand::NewGateway => HostEvent::EditGateway(None),
            HostCommand::EditLogin(id) => HostEvent::EditLogin(Some(id.clone())),
            HostCommand::NewLogin => HostEvent::EditLogin(None),
            HostCommand::Release(item) => HostEvent::Release(item.clone()),
        };
        self.host_event(el, window, event);
    }

    /// Runs `event`; `window` is the one it came from.
    pub(super) fn host_event(
        &mut self,
        el: &ActiveEventLoop,
        window: Option<WindowId>,
        event: HostEvent,
    ) {
        match event {
            HostEvent::Connect { id, another } => self.host_connect(el, window, &id, another),
            HostEvent::EditHost(id) => self.open_host_form(Kind::Host, id.as_deref()),
            HostEvent::EditGateway(id) => self.open_host_form(Kind::Gateway, id.as_deref()),
            HostEvent::EditLogin(id) => self.open_host_form(Kind::Login, id.as_deref()),
            HostEvent::Release(item) | HostEvent::Kept(item) => {
                self.hosts.release(&item);
                self.hosts_shown();
            }
            HostEvent::Changed => self.hosts_reload(),
            HostEvent::Saved(answer) => self.host_form_answer(el, answer),
            HostEvent::Form(form, act) => {
                if !self.host_ask_act(form, act) {
                    self.host_form_act(el, form, act);
                }
            }
            #[cfg(feature = "e2e-hooks")]
            HostEvent::Step(step) => self.host_step(el, &step),
        }
    }

    pub(super) fn host_connect(
        &mut self,
        el: &ActiveEventLoop,
        window: Option<WindowId>,
        id: &str,
        another: bool,
    ) {
        // The hotkey panel has one shell of its own and no tabs for hosts.
        let from = window
            .filter(|w| self.wins.get(w).is_some_and(|w| !w.is_hotkey()))
            .or_else(|| self.target_win())
            .filter(|w| self.wins.get(w).is_some_and(|w| !w.is_hotkey()));
        if !another {
            let first = from.iter().copied();
            let open = first
                .chain(self.wins.keys().copied())
                .filter_map(|w| Some((w, self.wins.get(&w)?.host_pane(id)?)))
                .collect::<Vec<_>>();
            let connected = |w: &WindowId| self.wins.get(w).is_some_and(|w| w.host_is_open(id));
            let found = open.iter().find(|(w, _)| connected(w)).or(open.first());
            if let Some(&(win, pane)) = found {
                if from != Some(win) {
                    self.show_window(win);
                }
                if let Some(w) = self.wins.get_mut(&win) {
                    w.show_host_pane(pane);
                }
                return;
            }
        }
        let profile = self.hosts.list().host(id).and_then(|h| h.profile.clone());
        let own = |w: &WindowId| {
            profile.is_none() || self.wins.get(w).is_some_and(|w| w.profile == profile)
        };
        match from.filter(own).and_then(|w| self.wins.get_mut(&w)) {
            Some(w) => w.connect_host(id),
            None => self.host_window(el, id, profile),
        }
    }

    /// A window for the host `id`: it names a profile of its own (D427), or none is open.
    fn host_window(&mut self, el: &ActiveEventLoop, id: &str, profile: Option<String>) {
        let state = self.config.as_ref();
        let named = profile
            .as_deref()
            .and_then(|p| state.map(|c| c.options_for(Some(p), false)));
        let (plain, profile) = match named {
            Some(Ok(o)) => (o, profile),
            Some(Err(e)) => {
                self.host_failed(&format!("The profile of this host cannot be used: {e}"));
                return;
            }
            None => (self.opts.clone(), None),
        };
        let start = match Rc::clone(&self.hosts).start(id) {
            Ok(s) => s,
            Err(e) => return self.host_failed(&e),
        };
        let mut opts = plain.clone();
        opts.command = Some(start.command.clone());
        opts.env.extend(start.env.iter().cloned());
        if let Err(e) = self.add_win(el, &opts, None, profile) {
            self.hosts.end(&mut start.pane.clone());
            return self.host_failed(&e);
        }
        if let Some(w) = self.front.and_then(|f| self.wins.get_mut(&f)) {
            // The next tab of the window is a plain one: neither the command nor the helper's
            // environment.
            w.opts_layout.command = plain.command;
            w.opts_layout.env = plain.env;
            Self::adopt_host(w, &start);
        }
    }

    /// The first pane of the new window `w` is the connection `start`.
    fn adopt_host(w: &mut crate::win::Win, start: &Start) {
        let id = w.panes.active_id();
        let pane = &mut w.panes.at_mut(id).pane;
        pane.host = Some(start.pane.clone());
        pane.name = Some(start.name.clone());
        w.host_started(id, start);
    }

    /// `INKTERM_HOSTS_E2E="MS WORD ARG;..."` of a scripted run: each step after MS milliseconds.
    #[cfg(feature = "e2e-hooks")]
    fn hosts_script(&self) {
        let Ok(script) = std::env::var("INKTERM_HOSTS_E2E") else {
            return;
        };
        for step in script.split(';') {
            let Some((ms, step)) = step.trim().split_once(' ') else {
                continue;
            };
            let (proxy, step) = (self.proxy.clone(), step.to_owned());
            let after = std::time::Duration::from_millis(ms.parse().unwrap_or(0));
            std::thread::spawn(move || {
                std::thread::sleep(after);
                let _ = proxy.send_event(UserEvent::Host(None, HostEvent::Step(step)));
            });
        }
    }

    #[cfg(feature = "e2e-hooks")]
    fn host_step(&mut self, el: &ActiveEventLoop, step: &str) {
        let (word, arg) = step.split_once(' ').unwrap_or((step, ""));
        let id = arg.to_owned();
        let some = |a| Some(a).filter(|a: &&str| !a.is_empty());
        match word {
            "connect" => self.host_connect(el, None, &id, false),
            "another" => self.host_connect(el, None, &id, true),
            "host" => self.open_host_form(Kind::Host, some(arg)),
            "gateway" => self.open_host_form(Kind::Gateway, some(arg)),
            "login" => self.open_host_form(Kind::Login, some(arg)),
            "answer" | "dismiss" | "askshot" => self.host_ask_step(word, arg),
            "fill" | "press" | "act" | "formshot" => self.host_form_step(el, word, arg),
            _ => {
                if let Some(w) = self.target_win().and_then(|i| self.wins.get_mut(&i)) {
                    w.host_step(word, arg);
                }
            }
        }
    }

    pub(super) fn host_failed(&mut self, text: &str) {
        tracing::warn!("hosts: a connection did not start");
        if let Some(w) = self.target_win().and_then(|i| self.wins.get_mut(&i)) {
            w.show_notice(w.panes.active_id(), &format!(" {text} "));
        }
    }
}

/// The hosts for the menu: id and name, with the group in front of it.
fn menu_names(hub: &Hub) -> Vec<(String, String)> {
    let list = hub.list();
    inkterm_core::hosts::list::rows(&list, "")
        .into_iter()
        .filter_map(|r| match r {
            inkterm_core::hosts::list::Row::Host(i) => list.hosts.get(i),
            _ => None,
        })
        .map(|h| {
            let name = match &h.group {
                Some(g) => format!("{g} \u{2013} {}", h.name),
                None => h.name.clone(),
            };
            (h.id.clone(), name)
        })
        .collect()
}
