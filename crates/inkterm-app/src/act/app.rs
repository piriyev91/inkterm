//! Application actions: the Settings window and the config file in the default editor, and what the native menus run
//! in a window (menu items, the context menu at the pointer).

use crate::carry::KeyKind;
use crate::keys;
use crate::menu::{ContextAction, ContextInfo, Shortcuts};
use crate::menu_glue::{self, ContextData};
use crate::search;
use crate::shortcuts::Route;
use crate::win::Win;
use inkterm_config::keys::Action;
use inkterm_term::LinkTarget;

impl Win {
    /// Settings (Cmd+,, FR-SET-6): the Settings window, which the application owns, so the
    /// request goes to the event loop.
    #[allow(clippy::unused_self, reason = "one arm of the exhaustive action table")]
    pub(crate) fn open_settings(&mut self) {
        if !menu_glue::post_app_action(Action::OpenSettings) {
            tracing::warn!("settings: no event loop to open the window");
        }
    }

    /// Help (Cmd+Shift+/): the guide window, which the application owns.
    #[allow(clippy::unused_self, reason = "one arm of the exhaustive action table")]
    pub(crate) fn open_guide(&mut self) {
        if !menu_glue::post_app_action(Action::Help) {
            tracing::warn!("guide: no event loop to open the window");
        }
    }

    /// Weather (the window's button, View > Change Weather; bindable, no default chord): the
    /// application cycles it for every window and writes `effects.weather`.
    #[allow(clippy::unused_self, reason = "one arm of the exhaustive action table")]
    pub(crate) fn cycle_weather(&mut self) {
        if !menu_glue::post_app_action(Action::CycleWeather) {
            tracing::warn!("weather: no event loop");
        }
    }

    /// Go to Waiting Session (Cmd+J, the sidebar's pill): the session may be in another window,
    /// so the application goes there (FR-SP-4).
    #[allow(clippy::unused_self, reason = "one arm of the exhaustive action table")]
    pub(crate) fn go_to_waiting(&mut self) {
        if !menu_glue::post_app_action(Action::NextWaiting) {
            tracing::warn!("sidebar: no event loop to go to a session");
        }
    }

    /// Check for Updates (bindable, no default chord): the updater belongs to the application.
    #[allow(clippy::unused_self, reason = "one arm of the exhaustive action table")]
    pub(crate) fn check_for_updates(&mut self) {
        if !menu_glue::post_app_action(Action::CheckForUpdates) {
            tracing::warn!("update: no event loop to check");
        }
    }

    /// `open_config_file` (FR-CFG-3): creates the commented default file when there is none,
    /// then opens it in the default text editor (`open -t`; the path is an argument, never
    /// parsed).
    pub(crate) fn open_config_file(&mut self) {
        match menu_glue::open_settings_file(self.opts_layout.config.as_deref()) {
            Ok(path) => tracing::info!(path = %path.display(), "config file opened"),
            Err(e) => {
                tracing::warn!(error = %e, "open config file");
                self.show_notice(self.panes.active_id(), &format!(" {e} "));
            }
        }
    }

    /// A menu item (or the Edit menu's `copy:` / `paste:` / `selectAll:`) chosen for this
    /// window. Same as the key dispatcher's path to `run_shortcut`, including the lamp-carry
    /// rule of a shortcut (3.3.1 e): Cmd+C copies with the lamp held, Paste or Find ends it.
    pub(crate) fn menu_action(&mut self, action: Action) {
        let ends = Route::Action(action).ends_carry();
        if self
            .panes
            .active_mut()
            .pane
            .carry
            .key(KeyKind::Shortcut { ends })
            .release
        {
            self.return_lamp(self.panes.active_id());
        }
        self.run_shortcut(action);
    }

    /// A shortcut the key dispatcher resolved to `action`: application-level actions (new
    /// window, quit, settings, ...) go to the app through the event loop, the rest run here.
    pub(crate) fn run_key_action(&mut self, action: Action) {
        if !menu_glue::post_app_action(action) {
            self.run_shortcut(action);
        }
    }

    /// Whether a right-click (or Ctrl-click) opens the context menu instead of going to the
    /// application: not while an application has a mouse mode and the lamp is not carried,
    /// unless Shift is held (FR-MENU-3, SPEC 3.3.1 d: a carried lamp never forwards the mouse).
    pub(crate) fn context_menu_wanted(&self, pn: crate::layout::tree::PaneId) -> bool {
        let mods = keys::modifiers(self.modifiers);
        let app_mouse = keys::mouse_mode(&self.panes.at(pn).pane.term.input_modes()).is_some();
        !self.panes.at(pn).pane.carry.forwards_mouse(
            app_mouse,
            mods.shift(),
            self.panes.at(pn).pane.search.is_some(),
        )
    }

    /// Pops the context menu at the pointer (FR-MENU-3). Returns when it is dismissed; a chosen
    /// item arrives later as a menu event for this window ([`Win::run_context`] or an action).
    /// The lamp stays where it is while the menu is open, held or not.
    pub(crate) fn show_context_menu(&mut self, pn: crate::layout::tree::PaneId) {
        let (p, _) = self.pointer_point(pn);
        let hit = self
            .panes
            .at(pn)
            .pane
            .term
            .detect_links(&self.panes.at(pn).pane.link_policy)
            .into_iter()
            .find(|l| search::contains(l.start, l.end, p.row, p.col));
        // The command under the pointer, from the prompt marks (FR-SH-2): its output items
        // are in the menu only when the pane knows where that output is.
        let line = usize::try_from(p.row)
            .ok()
            .and_then(|r| self.panes.at(pn).pane.snap.lines.get(r))
            .map(|l| l.id);
        let info = ContextInfo {
            selection: self.panes.at(pn).pane.snap.selection.is_some(),
            link: hit
                .as_ref()
                .is_some_and(|l| matches!(l.target, LinkTarget::Url(_))),
            path: hit
                .as_ref()
                .is_some_and(|l| matches!(l.target, LinkTarget::File(_))),
            command_output: line.is_some_and(|id| {
                self.panes
                    .at(pn)
                    .pane
                    .term
                    .command_output(Some(id))
                    .is_some()
            }),
        };
        let data = ContextData {
            window: self.window.id(),
            link: hit.as_ref().map(|l| l.target.clone()),
            uri: hit.map(|l| l.uri),
            line,
        };
        let shortcuts = Shortcuts::new(&self.opts_layout.keybindings);
        let scale = f64::from(self.panes.at(pn).geo.scale.max(1.0));
        let at = (
            self.panes.at(pn).pane.mouse.pos.x / scale,
            self.panes.at(pn).pane.mouse.pos.y / scale,
        );
        // The menu's tracking loop takes the button release.
        self.panes.at_mut(pn).pane.mouse.held = None;
        menu_glue::show_context(&self.window, &shortcuts, info, data, at);
        self.update_pointer_icon(pn);
        self.window.request_redraw();
    }

    /// A pointer-position context-menu item (`link` is what was under the pointer when the
    /// menu opened).
    pub(crate) fn run_context(&mut self, item: ContextAction, data: &ContextData) {
        match (item, &data.link) {
            // Links open as Cmd-click does (SEC-4): allowed schemes only, files revealed.
            (ContextAction::OpenLink | ContextAction::RevealInFinder, Some(target)) => {
                crate::links::open_link(target);
            }
            (ContextAction::CopyLink, Some(target)) => {
                let text = data.uri.clone().unwrap_or_else(|| match target {
                    LinkTarget::Url(u) => u.clone(),
                    LinkTarget::File(p) => p.to_string_lossy().into_owned(),
                });
                if let Some(cb) = self.clipboard()
                    && let Err(e) = cb.set_text(text)
                {
                    tracing::warn!("clipboard: {e}");
                }
            }
            (ContextAction::SelectCommandOutput, _) => self.select_output_at(data.line),
            (ContextAction::CopyCommandOutput, _) => self.copy_output_at(data.line),
            (_, None) => tracing::debug!("context item without a link under the pointer"),
        }
    }
}
