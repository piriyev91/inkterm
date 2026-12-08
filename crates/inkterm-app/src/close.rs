//! Close confirmations: what asks before a pane, tab, window or the app closes (FR-PTY-5).
//!
//! Only a pane whose foreground process is not the shell counts as running (Terminal.app and
//! Ghostty rule, Q18 a); an idle shell closes without asking. One dialog names the programs of
//! the whole scope, and Quit asks once for every window. `general.confirm_close_running = false`
//! never asks. The process lookup sits behind [`ProcTable`] so the counting is testable.

use crate::layout::tree::PaneId;
use inkterm_macos::macos;

/// What is about to close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Pane,
    Tab,
    /// The shown workspace of a window, with all its tabs (FR-SB-2, D274).
    Workspace,
    Window,
    /// Quit: every window.
    App,
}

/// The process facts a close needs.
pub(crate) trait ProcTable {
    /// Process group in the foreground of pane `pane`'s PTY when it is not the shell; `None`
    /// for an idle shell, a held (exited) pane or an unknown pane.
    fn foreground(&self, pane: PaneId) -> Option<u32>;
    /// Command name of process (group) `pgid`.
    fn name(&self, pgid: u32) -> Option<String>;
}

/// Shown when the name of a running program cannot be read.
const UNKNOWN: &str = "a program";
/// Longest program name shown (a process can name itself anything).
const NAME_MAX: usize = 48;

/// The programs running in `panes`: one name per pane that has a non-shell foreground process.
pub(crate) fn running(table: &dyn ProcTable, panes: &[PaneId]) -> Vec<String> {
    panes
        .iter()
        .filter_map(|p| table.foreground(*p))
        .map(|pgid| {
            let name: String = table
                .name(pgid)
                .unwrap_or_default()
                .chars()
                .filter(|c| {
                    !c.is_control()
                        && !matches!(
                            c,
                            '\u{200B}'..='\u{200F}'
                                | '\u{202A}'..='\u{202E}'
                                | '\u{2066}'..='\u{2069}'
                                | '\u{FEFF}'
                        )
                })
                .take(NAME_MAX)
                .collect();
            if name.trim().is_empty() {
                UNKNOWN.to_owned()
            } else {
                name
            }
        })
        .collect()
}

/// The PTYs of every window as `(master fd, shell pid)`, for the quit Apple Event: its handler
/// runs inside AppKit with no access to the app, and must decide at once whether a program
/// runs, even a silent one (`sleep 100`) that never wakes the event loop.
#[derive(Debug, Default)]
pub(crate) struct Ptys {
    list: std::sync::Mutex<Vec<(i32, u32)>>,
    enabled: std::sync::atomic::AtomicBool,
}

impl Ptys {
    /// Replaces the list (the app does this once per loop pass; no process lookups).
    pub(crate) fn set(&self, enabled: bool, list: Vec<(i32, u32)>) {
        self.enabled
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut l) = self.list.lock() {
            *l = list;
        }
    }

    /// Whether a program other than the shell runs in the foreground of any PTY, asked of the
    /// kernel now. Always `false` when confirming is off.
    pub(crate) fn busy(&self) -> bool {
        if !self.enabled.load(std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let Ok(list) = self.list.lock() else {
            return false;
        };
        any_foreground(&list, |fd| {
            // SAFETY: `tcgetpgrp` only reads the terminal's foreground group; a stale or wrong
            // descriptor makes it fail with -1.
            unsafe { libc::tcgetpgrp(fd) }
        })
    }
}

/// Whether some PTY's foreground group differs from its shell (`pgrp` is `tcgetpgrp`).
fn any_foreground(ptys: &[(i32, u32)], pgrp: impl Fn(i32) -> i32) -> bool {
    ptys.iter().any(|(fd, shell)| {
        let g = pgrp(*fd);
        g > 0 && u32::try_from(g).is_ok_and(|g| g != *shell)
    })
}

/// The programs of every window, in window order (one list for the Quit dialog).
pub(crate) fn aggregate(per_window: impl IntoIterator<Item = Vec<String>>) -> Vec<String> {
    per_window.into_iter().flatten().collect()
}

/// Runs `ask` when the close needs a confirmation: something runs and the setting is on.
pub(crate) fn decide(
    scope: Scope,
    programs: &[String],
    enabled: bool,
    ask: impl FnOnce(Scope, &[String]) -> bool,
) -> bool {
    if !enabled || programs.is_empty() {
        return true;
    }
    ask(scope, programs)
}

/// The dialog scope of Cmd+W on one pane (D-SB-aa): a pane that is not the last of its tab
/// closes alone; the last pane of a tab closes the tab; the last pane of the shown space's only
/// tab escalates to the Workspace dialog, and of the window's only tab to the Window dialog.
/// `window_tabs` counts every tab of the window, `space_tabs` those of the shown space.
#[must_use]
pub(crate) fn pane_scope(last_in_tab: bool, window_tabs: usize, space_tabs: usize) -> Scope {
    match (last_in_tab, window_tabs, space_tabs) {
        (false, _, _) => Scope::Pane,
        (true, 1, _) => Scope::Window,
        (true, _, 1) => Scope::Workspace,
        (true, _, _) => Scope::Tab,
    }
}

/// The dialog scope of closing a workspace: the window when it is the window's only one (it
/// closes the window), else the workspace.
#[must_use]
pub(crate) fn workspace_scope(only_workspace: bool) -> Scope {
    if only_workspace {
        Scope::Window
    } else {
        Scope::Workspace
    }
}

/// Asks (a modal alert, main thread) before `scope` closes over `programs`; `true` closes.
/// Closes without asking when nothing runs or `enabled` is off.
pub(crate) fn confirm(scope: Scope, programs: &[String], enabled: bool) -> bool {
    decide(scope, programs, enabled, |scope, programs| {
        let (message, info) = texts(scope, programs);
        macos::confirm_close(&message, &info)
    })
}

/// The unique program names in order of first appearance, with a count for repeats.
fn listing(programs: &[String]) -> String {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    for p in programs {
        match seen.iter_mut().find(|(n, _)| *n == p.as_str()) {
            Some((_, n)) => *n += 1,
            None => seen.push((p, 1)),
        }
    }
    seen.iter()
        .map(|(n, c)| {
            if *c > 1 {
                format!("{n} (x{c})")
            } else {
                (*n).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Message and informative text of the dialog (Terminal.app wording).
pub(crate) fn texts(scope: Scope, programs: &[String]) -> (String, String) {
    let (message, what) = match scope {
        Scope::Pane => ("Do you want to close this pane?", "Closing this pane"),
        Scope::Tab => ("Do you want to close this tab?", "Closing this tab"),
        Scope::Workspace => (
            "Do you want to close this workspace?",
            "Closing this workspace",
        ),
        Scope::Window => ("Do you want to close this window?", "Closing this window"),
        Scope::App => ("Do you want to quit Inkterm?", "Quitting"),
    };
    let noun = if programs.len() == 1 {
        "process"
    } else {
        "processes"
    };
    (
        message.to_owned(),
        format!(
            "{what} will terminate the running {noun}: {}.",
            listing(programs)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;

    /// A process table of a few panes: pane id -> (foreground group, its name).
    struct Fake(HashMap<u64, (u32, &'static str)>);
    impl ProcTable for Fake {
        fn foreground(&self, pane: PaneId) -> Option<u32> {
            self.0.get(&pane.0).map(|(g, _)| *g)
        }
        fn name(&self, pgid: u32) -> Option<String> {
            self.0
                .values()
                .find(|(g, _)| *g == pgid)
                .map(|(_, n)| (*n).to_owned())
        }
    }

    fn ids(v: &[u64]) -> Vec<PaneId> {
        v.iter().map(|i| PaneId(*i)).collect()
    }

    #[test]
    fn t_close_counts_non_shell_foreground_per_scope() {
        // Panes 1, 4 and 5 sit at an idle shell; 2 runs sleep, 3 runs vim, 6 has an unnamed
        // job.
        let table = Fake(HashMap::from([
            (2, (200, "sleep")),
            (3, (300, "vim")),
            (6, (600, "")),
        ]));
        // Pane scope: one idle pane asks nothing, a busy one names its program.
        assert!(running(&table, &ids(&[1])).is_empty());
        assert_eq!(running(&table, &ids(&[2])), ["sleep"]);
        // Tab scope: the panes of one tab.
        assert_eq!(running(&table, &ids(&[1, 2, 3])), ["sleep", "vim"]);
        // Window scope: every pane of the window; the unnamed job still counts.
        assert_eq!(
            running(&table, &ids(&[1, 2, 3, 4, 5, 6])),
            ["sleep", "vim", "a program"]
        );
        // A pane the table does not know is idle.
        assert!(running(&table, &ids(&[99])).is_empty());
    }

    #[test]
    fn a_program_name_is_stripped_of_control_characters_and_capped() {
        let table = Fake(HashMap::from([(1, (10, "ev\u{1b}[31mil\nname"))]));
        assert_eq!(running(&table, &ids(&[1])), ["ev[31milname"]);
        let long: &'static str = Box::leak("x".repeat(500).into_boxed_str());
        let table = Fake(HashMap::from([(1, (10, long))]));
        assert_eq!(running(&table, &ids(&[1]))[0].len(), NAME_MAX);
    }

    #[test]
    fn program_names_lose_bidi_and_zero_width_characters() {
        let table = Fake(HashMap::from([(
            1,
            (10, "a\u{200B}b\u{202E}c\u{2066}d\u{200F}e\u{FEFF}f"),
        )]));
        assert_eq!(running(&table, &ids(&[1])), ["abcdef"]);
    }

    #[test]
    fn cmd_w_on_the_last_pane_names_the_tab_the_workspace_or_the_window() {
        assert_eq!(pane_scope(false, 1, 1), Scope::Pane);
        assert_eq!(pane_scope(false, 3, 3), Scope::Pane);
        assert_eq!(pane_scope(true, 3, 3), Scope::Tab);
        // One space, one tab: closing it closes the window (as before spaces).
        assert_eq!(pane_scope(true, 1, 1), Scope::Window);
        // D-SB-aa: the last pane of a shown space's only tab, with other spaces, asks about
        // the workspace.
        assert_eq!(pane_scope(true, 3, 1), Scope::Workspace);
        assert_eq!(pane_scope(true, 3, 2), Scope::Tab);
    }

    #[test]
    fn closing_the_only_workspace_names_the_window() {
        assert_eq!(workspace_scope(true), Scope::Window);
        assert_eq!(workspace_scope(false), Scope::Workspace);
    }

    #[test]
    fn confirm_close_running_off_never_asks() {
        let programs = vec!["sleep".to_owned()];
        let asked = Cell::new(false);
        let go = decide(Scope::Window, &programs, false, |_, _| {
            asked.set(true);
            false
        });
        assert!(go && !asked.get(), "closes without a dialog");
        // On, but nothing running: no dialog either.
        assert!(decide(Scope::Window, &[], true, |_, _| {
            asked.set(true);
            false
        }));
        assert!(!asked.get());
        // On and running: the answer decides.
        assert!(!decide(Scope::Window, &programs, true, |_, _| false));
        assert!(decide(Scope::Window, &programs, true, |_, _| true));
    }

    #[test]
    fn quit_event_decision_probes_the_ptys_synchronously() {
        // fd 3: shell in front; fd 4: a job (sleep) in front; fd 5: probe failed.
        let pgrp = |fd| match fd {
            3 => 100,
            4 => 999,
            _ => -1,
        };
        assert!(!any_foreground(&[(3, 100), (5, 7)], pgrp));
        assert!(any_foreground(&[(3, 100), (4, 200)], pgrp));
        assert!(!any_foreground(&[], pgrp));
        // Off: never busy, whatever the list says.
        let p = Ptys::default();
        p.set(false, vec![(-1, 1)]);
        assert!(!p.busy());
        // On with a bad descriptor: the kernel refuses, so nothing runs.
        p.set(true, vec![(-1, 1)]);
        assert!(!p.busy());
    }

    #[test]
    fn quit_all_aggregates_windows() {
        // Two windows with jobs: Quit builds one list and asks once.
        let w1 = vec!["sleep".to_owned()];
        let w2 = vec!["vim".to_owned(), "sleep".to_owned()];
        let w3: Vec<String> = Vec::new();
        let all = aggregate([w1, w2, w3]);
        assert_eq!(all, ["sleep", "vim", "sleep"]);
        let asks = Cell::new(0);
        let go = decide(Scope::App, &all, true, |scope, programs| {
            asks.set(asks.get() + 1);
            assert_eq!(scope, Scope::App);
            assert_eq!(programs.len(), 3);
            true
        });
        assert!(go);
        assert_eq!(asks.get(), 1, "one dialog for all windows");
        let (message, info) = texts(Scope::App, &all);
        assert_eq!(message, "Do you want to quit Inkterm?");
        assert_eq!(
            info,
            "Quitting will terminate the running processes: sleep (x2), vim."
        );
    }

    #[test]
    fn dialog_texts_name_the_process() {
        let (m, i) = texts(Scope::Window, &["sleep".to_owned()]);
        assert_eq!(m, "Do you want to close this window?");
        assert_eq!(
            i,
            "Closing this window will terminate the running process: sleep."
        );
    }
}
