//! The application: windows with tabs and split panes (SPEC 11, M1; skin of SPEC 3 from M2;
//! layout of SPEC 3.2 / 4.5 from M4).
//!
//! Frame scheduling (SPEC 5.6): the pane thread posts a coalesced wakeup through an
//! [`EventLoopProxy`]; the main thread takes the pane's events and asks for a redraw. A redraw
//! copies the snapshot, converts damaged rows only, and renders only when something changed,
//! so an idle window renders no frames. Skin animations (lamp follow, crossfades, reading
//! mode, focus dim, strikes) advance by the real frame interval and request the next frame
//! (vsync paced) until they settle; flicker frames are capped at 30 fps and stop while the
//! window is inactive or occluded. A lamp-only frame re-runs pass B only. A cursor blink
//! phase (on by default, hard on/off, steady while typing, unfocused or occluded) redraws the
//! cursor overlay only: no row is rebuilt.

use crate::a11y;
use crate::cli::Options;
use crate::close::{self, Scope};
use crate::config_bridge::{self, ConfigState};
use crate::instance::Intake;
use crate::layout::session::Session;
use crate::layout::tree::PaneId;
use crate::layout::window::Window as LayoutWindow;
use crate::menu_glue::{self, Checks, Dispatch, MenuBar, MenuPick};
use crate::paste;
use crate::responder::{self, Edit};
use crate::session_glue::{self, Saver};
use crate::win::{Outcome, Win};
use inkterm_render::chrome::BannerKind;
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{Ime, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::WindowId;

/// Messages from other threads to the event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserEvent {
    /// A pane has a new snapshot or events.
    Wakeup,
    /// The macOS accessibility display options changed.
    Accessibility,
    /// The map thread finished an ink-state map.
    MapReady,
    /// An open request from the IPC socket or an Apple Event (`instance::Intake`).
    Open(OpenRequest),
    /// The watcher queued a reload of the configuration file (`config_bridge`).
    ConfigReloaded,
    /// A menu item (bar or context menu) was chosen (`menu_glue`).
    Menu(MenuPick),
    /// The Edit menu's `copy:` / `paste:` / `selectAll:` reached a window's responder.
    MenuEdit(WindowId, Edit),
    /// A quit Apple Event (Dock menu Quit, logout, `AppleScript`) found a program running: ask
    /// once for every window, then quit (`apple_events::QuitReply::Ask`).
    QuitRequested,
}

pub(crate) use crate::instance::OpenRequest;

/// Environment variable of the automation hook (a comma separated list of layout actions).
pub(crate) const SETUP_ENV: &str = "INKTERM_SETUP_ACTIONS";

/// The actions of the automation hook: nothing unless `enabled` (debug build and a
/// `--shot-after` run), and only layout actions (tabs, splits, pane focus).
fn setup_actions(enabled: bool, list: Option<&str>) -> Option<Vec<inkterm_config::keys::Action>> {
    use inkterm_config::keys::Action;
    if !enabled {
        return None;
    }
    let actions = list?
        .split(',')
        .filter_map(|n| Action::parse(n.trim()))
        .filter(|a| {
            matches!(
                a,
                Action::NewTab
                    | Action::SplitRight
                    | Action::SplitDown
                    | Action::FocusPaneLeft
                    | Action::FocusPaneRight
                    | Action::FocusPaneUp
                    | Action::FocusPaneDown
                    | Action::NextPane
                    | Action::PreviousPane
            )
        })
        .collect();
    Some(actions)
}

/// The winit application.
pub struct App {
    opts: Options,
    proxy: EventLoopProxy<UserEvent>,
    /// The open windows.
    wins: HashMap<WindowId, Win>,
    started: Instant,
    /// Accessibility display options observer (kept alive while the app runs).
    a11y_observer: Option<a11y::Observer>,
    /// Open requests from the IPC socket and Apple Events (armed on `resumed`).
    intake: Option<Intake>,
    /// The window that was key last (Reopen brings it forward).
    front: Option<WindowId>,
    /// The configuration file: profiles, live reload (`config_bridge`).
    config: Option<ConfigState>,
    /// The installed menu bar (`menu_glue`).
    menu: Option<MenuBar>,
    /// The Edit-menu responder of each window (kept alive while the window is open).
    responders: HashMap<WindowId, responder::Installed>,
    /// Layout actions of the automation hook, run once on the first window.
    setup_actions: Option<Vec<inkterm_config::keys::Action>>,
    /// The session file writer (FR-WIN-2).
    saver: Saver,
    /// The PTYs of every window, probed by the quit Apple Event (`close::Ptys`).
    ptys: std::sync::Arc<close::Ptys>,
    /// Process exit code.
    pub exit_code: i32,
    /// Fatal error to report after the loop ends.
    pub error: Option<String>,
}

impl App {
    /// A new application; the window is created on `resumed`. `started` is the process start
    /// (deadlines and cold-start timing count from it).
    #[must_use]
    pub fn new(opts: Options, proxy: EventLoopProxy<UserEvent>, started: Instant) -> Self {
        let setup_actions = setup_actions(
            cfg!(debug_assertions) && opts.shot.is_some(),
            std::env::var(SETUP_ENV).ok().as_deref(),
        );
        let saver = Saver::new(
            crate::layout::session::default_path(),
            session_enabled(&opts),
        );
        Self {
            opts,
            proxy,
            wins: HashMap::new(),
            started,
            a11y_observer: None,
            intake: None,
            front: None,
            config: None,
            menu: None,
            responders: HashMap::new(),
            setup_actions,
            saver,
            ptys: std::sync::Arc::default(),
            exit_code: 0,
            error: None,
        }
    }

    /// Sets the configuration whose reloads the event loop applies (`UserEvent::ConfigReloaded`)
    /// and whose profiles new windows use.
    pub(crate) fn set_config(&mut self, config: ConfigState) {
        self.config = Some(config);
    }

    /// The PTY list the quit Apple Event handler probes.
    pub(crate) fn ptys(&self) -> std::sync::Arc<close::Ptys> {
        self.ptys.clone()
    }

    /// Refreshes the PTY list for the quit Apple Event: descriptors and shell pids only.
    fn refresh_ptys(&self) {
        let list = self.wins.values().flat_map(Win::pty_list).collect();
        self.ptys.set(self.opts.confirm_close_running, list);
    }

    /// Sets the installed menu bar whose events, check marks and shortcuts the app drives.
    pub(crate) fn set_menu(&mut self, menu: MenuBar) {
        self.menu = Some(menu);
    }

    /// The profile names of the configuration in force.
    fn profile_names(&self) -> Vec<String> {
        self.config
            .as_ref()
            .and_then(|c| c.profile_names().lock().ok().map(|n| n.clone()))
            .unwrap_or_default()
    }

    /// Sets the intake of open requests; its queue is drained when the event loop resumes.
    pub fn set_intake(&mut self, intake: Intake) {
        self.intake = Some(intake);
    }

    /// Opens one more window with `opts`, starting in `cwd`.
    fn add_win(
        &mut self,
        el: &ActiveEventLoop,
        opts: &Options,
        cwd: Option<&Path>,
        profile: Option<String>,
    ) -> Result<(), String> {
        self.add_win_with(el, opts, cwd, profile, None)
    }

    /// As [`Self::add_win`]; `restored` replaces the start-up pane by a saved layout and
    /// puts the window at its saved frame (FR-WIN-2).
    fn add_win_with(
        &mut self,
        el: &ActiveEventLoop,
        opts: &Options,
        cwd: Option<&Path>,
        profile: Option<String>,
        restored: Option<(
            LayoutWindow,
            Vec<(PaneId, crate::layout::session::PaneState)>,
        )>,
    ) -> Result<(), String> {
        let cwd = crate::instance::resolve_cwd(cwd.or(opts.cwd.as_deref()));
        let mut r = Win::new(el, opts, &self.proxy, self.started, cwd.as_deref())?;
        r.profile = profile;
        if let Some((window, panes)) = restored {
            session_glue::apply_frame(el, &r.window, window.frame, window.fullscreen);
            r.restore_layout(window, &panes)?;
        }
        if let Some(banner) = self.config.as_ref().and_then(ConfigState::banner) {
            // The configuration in force has errors or warnings (a rejected file, or one with
            // clamped values): every new window shows them until a good reload clears them.
            let kind = if self
                .config
                .as_ref()
                .is_some_and(ConfigState::banner_is_error)
            {
                BannerKind::Error
            } else {
                BannerKind::Info
            };
            r.show_banner(&banner, config_bridge::BANNER_FOR, kind);
        }
        r.sync_palette();
        // Automation hook (debug builds, `--shot-after` runs only): layout actions run once on
        // the first window.
        for a in self.setup_actions.take().unwrap_or_default() {
            r.run_shortcut(a);
        }
        r.window.request_redraw();
        r.window.focus_window();
        self.front = Some(r.window.id());
        let id = r.window.id();
        if self.menu.is_some()
            && let Some(installed) = responder::install(&r.window, self.proxy.clone())
        {
            self.responders.insert(id, installed);
        }
        self.wins.insert(id, r);
        self.sync_menu(false);
        if self.a11y_observer.is_none() {
            let proxy = self.proxy.clone();
            self.a11y_observer = Some(a11y::observe(move || {
                let _ = proxy.send_event(UserEvent::Accessibility);
            }));
        }
        Ok(())
    }

    /// Handles an open request (IPC socket, Apple Event). A request never runs anything but
    /// the shell (or the explicit `-e` command of a socket request), whatever path it names.
    /// A tab request opens a tab in the front window (a window when none is open). A profile
    /// of the request applies through the configuration.
    pub(crate) fn open(&mut self, el: &ActiveEventLoop, request: &OpenRequest) {
        let Some(params) = request.spawn_params() else {
            // Reopen: bring a window forward, or open one when there is none.
            let front = self
                .front
                .and_then(|id| self.wins.get(&id))
                .or_else(|| self.wins.values().next());
            if let Some(w) = front {
                w.window.focus_window();
                return;
            }
            let mut opts = self.opts.clone();
            opts.command = None;
            if let Err(e) = self.add_win(el, &opts, None, None) {
                tracing::error!("reopen: {e}");
            }
            return;
        };
        // "New Tab at Folder": a tab of the front window (a window when none is open).
        if matches!(request, OpenRequest::Tab { .. })
            && params.profile.is_none()
            && params.command.is_none()
            && let Some(id) = self
                .front
                .filter(|id| self.wins.contains_key(id))
                .or_else(|| self.focused_win())
                .or_else(|| self.wins.keys().next().copied())
            && let Some(w) = self.wins.get_mut(&id)
        {
            let cwd =
                crate::instance::resolve_cwd(params.cwd.as_deref().or(self.opts.cwd.as_deref()));
            w.new_tab_at(cwd);
            w.window.focus_window();
            self.front = Some(id);
            return;
        }
        // A profile of the request: its settings, its command unless the request names one.
        let mut opts = self.opts.clone();
        let mut profile = None;
        if let Some(name) = params.profile.as_deref() {
            match self
                .config
                .as_ref()
                .map(|c| c.options_for(Some(name), false))
            {
                Some(Ok(o)) => {
                    opts = o;
                    profile = Some(name.to_owned());
                }
                Some(Err(e)) => tracing::warn!("open request: {e}; using the default profile"),
                None => tracing::warn!("open request: profile {name:?} without a configuration"),
            }
        }
        if params.command.is_some() || profile.is_none() {
            opts.command = params.command;
        }
        if let Err(e) = self.add_win(el, &opts, params.cwd.as_deref(), profile) {
            tracing::error!("open request: {e}");
        }
    }

    /// Applies the reloads the watcher queued: a changed configuration moves every window to
    /// its new options; a rejected one keeps the last good configuration. The banner (located
    /// diagnostics, or "config reloaded") shows on every window's notice row.
    fn config_reloaded(&mut self) {
        let Some(state) = self.config.as_mut() else {
            return;
        };
        let Some(reloaded) = state.poll() else {
            return;
        };
        // What each window adds to the banner: notes of its own (font family, a profile that
        // is gone), so the reload message is not overwritten by a second notice.
        let mut extra: Vec<(WindowId, Vec<String>)> = Vec::new();
        if reloaded.changed {
            let shot = self.opts.shot.take();
            match state.options_for(None, true) {
                Ok(opts) => self.opts = opts,
                Err(e) => tracing::warn!("config: {e}; keeping the previous settings"),
            }
            self.opts.shot = shot;
            for (id, win) in &mut self.wins {
                let inherit = win.profile.is_none();
                let notes = match state.options_for(win.profile.as_deref(), inherit) {
                    Ok(mut o) => {
                        // The command and directory only matter when a pane starts.
                        o.command.clone_from(&win.opts_layout.command);
                        o.cwd.clone_from(&win.opts_layout.cwd);
                        win.apply_options(&o)
                            .into_iter()
                            .map(str::to_owned)
                            .collect()
                    }
                    Err(e) => {
                        tracing::warn!("config: {e}; keeping the window's settings");
                        vec![format!(
                            "profile {:?} is no longer defined, window settings kept",
                            win.profile.as_deref().unwrap_or_default()
                        )]
                    }
                };
                extra.push((*id, notes));
            }
        }
        tracing::info!(banner = %reloaded.banner.trim(), rejected = reloaded.rejected, "config reload");
        for (id, win) in &mut self.wins {
            let notes = extra
                .iter()
                .find(|(i, _)| i == id)
                .map_or(&[][..], |(_, n)| n.as_slice());
            let banner = config_bridge::with_notes(&reloaded.banner, notes);
            let kind = if reloaded.error || reloaded.rejected {
                BannerKind::Error
            } else {
                BannerKind::Info
            };
            win.show_banner(&banner, config_bridge::BANNER_FOR, kind);
        }
        // Menu titles, key equivalents, profile submenus and the Edit selectors follow the new
        // effective bindings (FR-MENU-2).
        self.saver.set_enabled(session_enabled(&self.opts));
        if reloaded.changed
            && let Some(menu) = &self.menu
        {
            menu.refresh(&self.opts.keybindings, &self.profile_names());
        }
    }

    /// Whether the application stays open with no window (as Terminal.app, iTerm2 and
    /// Ghostty do; SPEC is silent): Dock click or New Window opens one, Cmd+Q quits. Runs
    /// that name a command (`-e`) or are automation end with their last window, which keeps
    /// the exit code of the command.
    fn keeps_running(&self) -> bool {
        self.opts.command.is_none() && !crate::instance::is_automation(&self.opts)
    }

    /// Closes window `id`; the last one ends the application unless [`Self::keeps_running`].
    fn close_win(&mut self, el: &ActiveEventLoop, id: WindowId) {
        if self.wins.len() > 1 || self.keeps_running() {
            self.remove_win(id);
        } else {
            self.finish(el);
        }
    }

    /// Quit (Cmd+Q, menu, IME commit of a held pane): one dialog for the programs running in
    /// every window (FR-PTY-5), then the application ends.
    fn quit_all(&mut self, el: &ActiveEventLoop) {
        let enabled = self.opts.confirm_close_running;
        let programs = if enabled {
            close::aggregate(self.wins.values().map(Win::running_all))
        } else {
            Vec::new()
        };
        if close::confirm(Scope::App, &programs, enabled) {
            self.finish(el);
        }
    }

    /// Looks for a session change and writes it when the debounce ran out (FR-WIN-2).
    fn session_tick(&mut self) {
        let now = Instant::now();
        let wins = &mut self.wins;
        self.saver.observe(now, || snapshot(wins));
        self.saver.poll(now, || snapshot(wins));
    }

    /// Drops window `id` and its Edit-menu responder (taken out of the chain first).
    fn remove_win(&mut self, id: WindowId) {
        self.responders.remove(&id);
        self.wins.remove(&id);
        if self.front == Some(id) {
            self.front = None;
        }
        self.sync_menu(false);
    }

    /// The window with the keys, if a terminal window has them.
    fn focused_win(&self) -> Option<WindowId> {
        self.wins.iter().find(|(_, w)| w.focused).map(|(id, _)| *id)
    }

    /// The window the look-driven check marks follow: the focused one, else the one that was
    /// key last.
    fn target_win(&self) -> Option<WindowId> {
        self.wins
            .iter()
            .find(|(_, w)| w.focused)
            .map(|(id, _)| *id)
            .or_else(|| self.front.filter(|id| self.wins.contains_key(id)))
            .or_else(|| self.wins.keys().next().copied())
    }

    /// Brings the menu bar in line with the windows: the items for the key window, Copy's
    /// selection state and the check marks of the target window's look. A click flips a check item by itself,
    /// so `force` rewrites them after a menu choice.
    fn sync_menu(&self, force: bool) {
        let Some(menu) = &self.menu else {
            return;
        };
        let focused = self.target_win().and_then(|id| self.wins.get(&id));
        menu.sync_key_window(focused.is_some_and(|w| w.pane.snap.selection.is_some()));
        let checks = self
            .target_win()
            .and_then(|id| self.wins.get(&id))
            .map_or_else(Checks::default, |w| Checks {
                lamp: w.eff().lamp_on,
                theme: w.look.theme == inkterm_render::model::look::ThemeKind::Daylight,
                plain: w.look.plain,
                quick_bar: w.overlays.quick,
            });
        menu.set_checks(checks, force);
    }

    /// Brings the saved session back (FR-WIN-2): its windows, tabs, splits and folders, no
    /// scrollback. Returns whether a window opened. A corrupt or missing file starts fresh.
    fn restore_session(&mut self, el: &ActiveEventLoop) -> bool {
        if !session_enabled(&self.opts) || self.opts.working_directory.is_some() {
            return false;
        }
        let Some(path) = crate::layout::session::default_path() else {
            return false;
        };
        let Some(restored) = session_glue::load_restored(&path) else {
            return false;
        };
        let mut opened = 0;
        for window in restored.workspace.windows() {
            let panes: Vec<_> = restored
                .panes
                .iter()
                .filter(|(id, _)| window.tabs().iter().any(|t| t.tree().contains(*id)))
                .cloned()
                .collect();
            // The window's profile is its first pane's, when the configuration still has it.
            let mut opts = self.opts.clone();
            let mut profile = None;
            if let Some(name) = panes.first().and_then(|(_, s)| s.profile.clone())
                && let Some(Ok(o)) = self
                    .config
                    .as_ref()
                    .map(|c| c.options_for(Some(&name), false))
            {
                opts = o;
                profile = Some(name);
            }
            match self.add_win_with(el, &opts, None, profile, Some((window.clone(), panes))) {
                Ok(()) => opened += 1,
                Err(e) => tracing::warn!("session restore: {e}"),
            }
        }
        opened > 0
    }

    /// A new window with `profile` (`None` = the application's), as the Dock's New Window does.
    fn open_window(&mut self, el: &ActiveEventLoop, profile: Option<String>) {
        let request = OpenRequest::Window {
            origin: crate::instance::Origin::Ipc,
            cwd: None,
            profile,
            command: None,
        };
        self.open(el, &request);
    }

    /// Runs a chosen menu item (bar or context menu).
    fn menu_pick(&mut self, el: &ActiveEventLoop, pick: &MenuPick) {
        let target = pick
            .context
            .as_ref()
            .map(|c| c.window)
            .filter(|id| self.wins.contains_key(id))
            // Never a window that is not key: a panel in front means no terminal acts.
            .or_else(|| self.focused_win());
        match menu_glue::dispatch(&pick.command) {
            Dispatch::OpenWindow(profile) => self.open_window(el, profile),
            Dispatch::NewTab => {
                // A tab of the target window (P3); a window when none is open.
                match target.and_then(|id| self.wins.get_mut(&id)) {
                    Some(w) => w.menu_action(inkterm_config::keys::Action::NewTab),
                    None => self.open_window(el, None),
                }
            }
            Dispatch::Quit => self.quit_all(el),
            Dispatch::Settings => match target.and_then(|id| self.wins.get_mut(&id)) {
                Some(w) => w.open_settings(),
                None => {
                    if let Err(e) = menu_glue::open_settings_file(self.opts.config.as_deref()) {
                        tracing::warn!(error = %e, "settings");
                    }
                }
            },
            Dispatch::SecureKeyboardEntry => {
                if let Some(menu) = &self.menu {
                    menu.toggle_secure();
                }
            }
            Dispatch::Window(action) => {
                if let Some(w) = target.and_then(|id| self.wins.get_mut(&id)) {
                    w.menu_action(action);
                }
            }
            Dispatch::Context(item) => {
                if let (Some(w), Some(data)) = (
                    target.and_then(|id| self.wins.get_mut(&id)),
                    pick.context.as_ref(),
                ) {
                    w.run_context(item, data);
                }
            }
        }
        self.sync_menu(true);
    }

    fn fail(&mut self, el: &ActiveEventLoop, msg: String) {
        tracing::error!("{msg}");
        self.error = Some(msg);
        self.exit_code = 1;
        el.exit();
    }

    fn next_deadline(&self) -> Option<Instant> {
        let shot = self.opts.shot.as_ref().map(|(d, _)| self.started + *d);
        let exit = self.opts.exit_after.map(|d| self.started + d);
        let paced = self.wins.values().filter_map(|r| r.paced_redraw).min();
        let skin = self.wins.values().filter_map(Win::skin_deadline).min();
        let session = self.saver.deadline();
        [shot, exit, paced, skin, session]
            .into_iter()
            .flatten()
            .min()
    }

    fn handle_deadlines(&mut self, el: &ActiveEventLoop) {
        self.session_tick();
        let now = Instant::now();
        for r in self.wins.values_mut() {
            if r.paced_redraw.is_some_and(|t| now >= t) {
                r.paced_redraw = None;
                r.redraw();
            }
            if r.pane.mouse.autoscroll_at.is_some_and(|t| now >= t) {
                r.autoscroll_step();
            }
            if r.skin_deadline().is_some_and(|t| now >= t) {
                r.redraw();
            }
        }
        if let Some((d, path)) = self.opts.shot.clone()
            && now >= self.started + d
        {
            self.opts.shot = None;
            for r in self.wins.values_mut() {
                match r.shot(&path, self.opts.select) {
                    Ok(()) => println!("wrote {}", path.display()),
                    Err(e) => {
                        let msg = format!("shot failed: {e}");
                        self.fail(el, msg);
                        return;
                    }
                }
            }
            self.finish(el);
            return;
        }
        if self
            .opts
            .exit_after
            .is_some_and(|d| now >= self.started + d)
        {
            self.finish(el);
        }
    }

    fn finish(&mut self, el: &ActiveEventLoop) {
        if !el.exiting() {
            for r in self.wins.values() {
                tracing::info!(frames = r.frames, "session end");
            }
        }
        el.exit();
    }

    fn pane_events(&mut self, el: &ActiveEventLoop) {
        let ids: Vec<WindowId> = self.wins.keys().copied().collect();
        for id in ids {
            let Some(r) = self.wins.get_mut(&id) else {
                continue;
            };
            match r.process_events(self.opts.on_exit) {
                Outcome::None => {}
                Outcome::Bench(report) => {
                    println!("{report}");
                    el.exit();
                    return;
                }
                Outcome::WindowClosed(status) => {
                    if self.wins.len() > 1 || self.keeps_running() {
                        // Only this window closes.
                        self.remove_win(id);
                        continue;
                    }
                    self.exit_code = status.unwrap_or(1);
                    self.finish(el);
                    return;
                }
            }
            if !r.occluded || r.render_occluded {
                r.window.request_redraw();
            }
        }
        self.reap_closed(el);
    }

    /// Closes the windows that asked for it (Cmd+W on the last pane, the last tab's close
    /// button, Close Window). The last window follows [`Self::close_win`].
    fn reap_closed(&mut self, el: &ActiveEventLoop) {
        let ids: Vec<WindowId> = self
            .wins
            .iter()
            .filter(|(_, w)| w.close_requested)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.close_win(el, id);
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.handle_deadlines(el);
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.wins.is_empty() {
            return;
        }
        // Requests that arrived before the loop was ready (the launch `odoc` of
        // `open -a Inkterm DIR`): they open the windows, so no default window is added
        // unless they only ask to reopen.
        let proxy = self.proxy.clone();
        let queued = self.intake.as_ref().map_or_else(Vec::new, |i| {
            i.ready(move |r| {
                let _ = proxy.send_event(UserEvent::Open(r));
            })
        });
        // The saved session comes back first (FR-WIN-2); a launch that names a command or a
        // folder, and automation runs, start as asked.
        let restored = self.restore_session(el);
        if !restored
            && !crate::instance::replaces_default_window(self.opts.command.is_some(), &queued)
        {
            let opts = self.opts.clone();
            if let Err(e) = self.add_win(el, &opts, None, None) {
                self.fail(el, e);
                return;
            }
        }
        for r in &queued {
            self.open(el, r);
        }
        if self.wins.is_empty() {
            // Every queued request failed: the primary still shows its own window.
            let opts = self.opts.clone();
            if let Err(e) = self.add_win(el, &opts, None, None) {
                self.fail(el, e);
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wakeup => {
                self.pane_events(el);
                self.session_tick();
            }
            UserEvent::QuitRequested => self.quit_all(el),
            UserEvent::Open(r) => {
                self.open(el, &r);
                self.session_tick();
            }
            UserEvent::ConfigReloaded => self.config_reloaded(),
            UserEvent::Menu(pick) => {
                self.menu_pick(el, &pick);
                self.reap_closed(el);
            }
            UserEvent::MenuEdit(id, edit) => {
                if let Some(w) = self.wins.get_mut(&id) {
                    w.menu_edit(edit);
                }
            }
            UserEvent::MapReady => {
                for r in self.wins.values_mut() {
                    if !r.occluded || r.render_occluded {
                        r.window.request_redraw();
                    }
                }
            }
            UserEvent::Accessibility => {
                for r in self.wins.values_mut() {
                    r.accessibility_changed();
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(r) = self.wins.get_mut(&id) else {
            return;
        };
        if !matches!(event, WindowEvent::RedrawRequested) {
            // Input, focus, resize and scroll may change what the snapshot shows.
            for p in r.all_panes_mut() {
                p.snapshot_due = true;
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                if r.confirm_close_window() {
                    self.close_win(el, id);
                }
            }
            WindowEvent::DroppedFile(path) => {
                // Drag-and-drop (SEL-15): shell-escaped path through the paste path.
                r.paste_text(&paste::shell_escape_path(&path.to_string_lossy()));
            }
            WindowEvent::RedrawRequested => {
                r.redraw();
                // The snapshot's selection decides Copy's enabled state (cached, cheap).
                self.sync_menu(false);
            }
            WindowEvent::Resized(size) => r.resized(size.width, size.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                r.scale_changed(scale_factor as f32);
            }
            WindowEvent::Focused(f) => {
                r.focus(f);
                if f {
                    self.front = Some(id);
                    self.sync_menu(false);
                }
            }
            WindowEvent::Occluded(o) => {
                if o {
                    r.end_carry();
                }
                r.occluded = o;
                r.no_drawable = false;
                if !o {
                    r.force_frame = true;
                    r.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                r.modifiers = m;
                r.update_pointer_icon();
                r.update_link_hover();
            }
            WindowEvent::ThemeChanged(t) => r.system_theme(t),
            WindowEvent::KeyboardInput { event, .. } => {
                if r.key(&event) {
                    self.quit_all(el);
                }
                // A shortcut may have flipped the lamp, theme or plain mode.
                self.sync_menu(false);
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => r.ime_preedit_sel(&text, cursor),
            WindowEvent::Ime(Ime::Enabled) => r.ime_enabled(true),
            WindowEvent::Ime(Ime::Disabled) => r.ime_enabled(false),
            WindowEvent::Ime(Ime::Commit(text)) => {
                if r.ime_commit(&text) {
                    self.quit_all(el);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => r.wheel(delta),
            WindowEvent::MouseInput { state, button, .. } => r.mouse_button(state, button),
            WindowEvent::CursorMoved { position, .. } => r.mouse_moved(position),
            _ => {}
        }
        self.reap_closed(el);
        self.session_tick();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.refresh_ptys();
        match self.next_deadline() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        // The last state goes to the session file before the windows go (Cmd+Q, the Dock's
        // Quit, the last window of a run that ends with it never writes: see `session_enabled`).
        let wins = &mut self.wins;
        self.saver.flush(|| snapshot(wins));
        // Dropping the terminal asks its thread to hang up the child; it never blocks here.
        self.a11y_observer = None;
        self.responders.clear();
        self.wins.clear();
    }
}

/// Whether this run writes the session file: `window.restore` on, and not a run that ends with
/// its window (`-e` command, screenshot, benchmark, timed exit).
fn session_enabled(opts: &Options) -> bool {
    opts.restore && opts.command.is_none() && !crate::instance::is_automation(opts)
}

/// The session of the open windows.
fn snapshot(wins: &mut HashMap<WindowId, Win>) -> Session {
    session_glue::capture(wins.values_mut().map(Win::session_state).collect())
}

#[cfg(test)]
mod tests {
    use super::setup_actions;
    use inkterm_config::keys::Action;

    #[test]
    fn setup_hook_is_off_without_the_automation_gate() {
        assert_eq!(setup_actions(false, Some("new_tab")), None);
        assert_eq!(setup_actions(true, None), None);
    }

    #[test]
    fn setup_hook_allows_layout_actions_only() {
        assert_eq!(
            setup_actions(
                true,
                Some("new_tab, split_right,quit,paste,bogus,focus_pane_left")
            ),
            Some(vec![
                Action::NewTab,
                Action::SplitRight,
                Action::FocusPaneLeft
            ])
        );
    }
}
