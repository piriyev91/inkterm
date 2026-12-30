//! Inkterm application library: every module of the app and its entry point, [`run`].
//!
//! The `inkterm` binary (`src/main.rs`) only calls [`run`]. Command line:
//! `inkterm [-e COMMAND ARGS...]`; see `inkterm --help`.
//!
//! The library target is named `inkterm`, not `inkterm_app`, so module paths and the `tracing`
//! targets in the log stay `inkterm::...` (refactor step 2, `docs/specs/refactor-step2.md`).

mod a11y;
mod act;
mod actor;
mod app;
#[cfg(test)]
mod arch_rules;
#[cfg(test)]
mod audit_b_tests;
mod blast;
mod carry;
mod claude_hooks;
mod cli;
mod close;
mod config_bridge;
mod convert;
mod export;
mod fall;
mod game;
mod games_win;
mod glass;
mod guide;
mod hosts;
mod hotkey;
mod hotkey_panel;
#[cfg(test)]
mod image_e2e;
mod instance;
#[allow(
    dead_code,
    reason = "M4 glue: the client helpers and error variants are used by tests and the CLI"
)]
mod ipc;
mod keys;
#[cfg(test)]
mod lamp_pty;
mod layout;
mod links;
mod logging;
mod mark;
#[cfg(test)]
mod mark_pty;
mod maze;
mod menu;
mod menu_glue;
mod mux_link;
mod notify;
mod pane;
mod paste;
mod point;
mod print;
mod resources;
mod responder;
mod search;
mod select;
mod session_glue;
mod settings;
#[cfg(test)]
mod shell_inject_pty;
mod shortcuts;
#[cfg(test)]
mod sidebar_pty;
#[cfg(test)]
mod sidebar_record_tests;
#[cfg(feature = "soak")]
mod soak;
mod sound;
#[cfg(test)]
mod t_sec_app;
mod tab_editor;
#[cfg(debug_assertions)]
mod ui_selftest;
mod update;
mod volley;
mod wanderer;
mod win;

use std::process::ExitCode;

use winit::event_loop::EventLoop;
use winit::platform::macos::EventLoopBuilderExtMacOS as _;

use crate::app::{App, UserEvent};
use crate::cli::Parsed;
use inkterm_macos::{apple_events, dock};

/// Debug builds only: `inkterm --render-ipc-dialog PNG` renders the D121 dialog to a PNG
/// without showing it (no window, no modal loop, no command run). `None` for any other launch.
#[cfg(debug_assertions)]
fn render_ipc_dialog_flag() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, png] = args.as_slice() else {
        return None;
    };
    if flag != "--render-ipc-dialog" {
        return None;
    }
    let (message, info) = instance::sample_command_prompt();
    Some(
        match inkterm_macos::macos::render_ipc_dialog(std::path::Path::new(png), &message, &info) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("inkterm: --render-ipc-dialog: {e}");
                ExitCode::from(1)
            }
        },
    )
}

/// Runs the application: parses the command line, loads the configuration, claims the single
/// instance and runs the event loop until the app quits. Returns the process exit code.
/// Called only by `main` of the `inkterm` binary.
#[must_use = "the exit code must be returned from `main`"]
#[allow(clippy::too_many_lines, reason = "start-up sequence in one place")]
pub fn run() -> ExitCode {
    let started = std::time::Instant::now();
    #[cfg(debug_assertions)]
    if let Some(code) = render_ipc_dialog_flag() {
        return code;
    }
    // Debug builds: `--settings-selftest DIR` and `--render-settings DIR` run the Settings
    // window offscreen (never shown).
    #[cfg(debug_assertions)]
    if let Some(code) = settings::selftest::flag() {
        return code;
    }
    // Debug builds: `--ui-selftest` builds the paste sheet and the tab editor field (no window).
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--ui-selftest") {
        return ui_selftest::run();
    }
    let opts = match cli::parse(std::env::args().skip(1)) {
        Ok(Parsed::Run(o)) => *o,
        Ok(Parsed::Print(text)) => {
            // The default config and the action list already end with a newline.
            if text.ends_with('\n') {
                print!("{text}");
            } else {
                println!("{text}");
            }
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("inkterm: {e}");
            return ExitCode::from(2);
        }
    };
    let log = logging::init();
    tracing::info!(version = inkterm_term::VERSION, log = ?log, "start");
    // Configuration (FR-CFG-1, FR-CFG-5): loaded before anything is forwarded or opened, so a
    // launch with an unknown profile or a missing `--config` file ends here with exit 2 even
    // when an instance is running; a broken file starts with the defaults and shows its
    // errors in the banner.
    let (mut config, effective) = match config_bridge::ConfigState::load(&opts) {
        Ok(loaded) => loaded,
        Err(e) => {
            eprintln!("inkterm: {e}");
            return ExitCode::from(2);
        }
    };
    // Single instance (FR-CFG-6): every launch claims the instance lock first. A second
    // launch forwards its request to the running instance and exits.
    let intake = instance::Intake::new();
    match instance::acquire(&opts) {
        instance::Acquired::Forwarded => {
            let ignored = instance::ignored_flags(&opts);
            if !ignored.is_empty() {
                eprintln!(
                    "inkterm: forwarded to the running instance; ignored (they apply to a new \
                     instance only): {}",
                    ignored.join(" ")
                );
            }
            return ExitCode::SUCCESS;
        }
        instance::Acquired::Refused(e) => {
            eprintln!("inkterm: the running instance refused the request: {e}");
            return ExitCode::from(2);
        }
        instance::Acquired::Primary(server) => {
            if let Some(server) = server {
                instance::serve(server, &intake, config.profile_names());
            }
        }
    }
    // The default menu stays off: `menu_glue::install` sets Inkterm's own bar, and winit must not
    // replace it in `applicationDidFinishLaunching`.
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    builder.with_default_menu(false);
    let event_loop = match builder.build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("inkterm: cannot create the event loop: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Apple Events (open folder, Dock reopen, Finder services): registered before the loop
    // runs (and again on will / did finish launching by `apple_events` itself); requests
    // that arrive before the loop is ready queue in the intake.
    instance::install_apple_events(&intake);
    // Dock click without a window and the Dock menu: two methods added to winit's delegate
    // (the event loop has just set it); they feed the same intake (D-APP-REOPEN-1).
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        dock::install(mtm);
    }
    let proxy = event_loop.create_proxy();
    // Session server (WP-SS5a): connecting (and starting it when none answers) runs on a thread
    // while the windows and the GPU come up (D-SS-2).
    mux_link::set_resume_agents(effective.session_resume_agents);
    claude_hooks::refresh_installed_shim();
    let mux = match mux_link::choose(&mux_link::Choice::of(&effective)) {
        mux_link::Mode::Monolithic(why) => {
            tracing::info!(why, "session server not used");
            None
        }
        mux_link::Mode::Server(ep) => {
            let mux_proxy = proxy.clone();
            Some(mux_link::Link::start(
                ep,
                inkterm_term::VERSION.to_owned(),
                std::sync::Arc::new(move |s| {
                    let _ = mux_proxy.send_event(UserEvent::Mux(s));
                }),
            ))
        }
    };
    let reload_proxy = proxy.clone();
    config.watch(move || {
        let _ = reload_proxy.send_event(UserEvent::ConfigReloaded);
    });
    // The menu bar goes in right after the event loop created NSApp, before the loop runs and
    // so before `applicationDidFinishLaunching`; its events come back as `UserEvent::Menu`.
    let profiles = config
        .profile_names()
        .lock()
        .map(|n| n.clone())
        .unwrap_or_default();
    let menu = menu_glue::install(proxy.clone(), &effective.keybindings, profiles);
    // D133: an automation run never registers the global hotkey.
    let app_hidden = effective.bench_hidden;
    let mut app = App::new(effective, proxy.clone(), started);
    if let Some(link) = mux {
        app.set_mux(link);
    }
    let quit_proxy = proxy.clone();
    let quit_kind = |system: bool| {
        if system {
            crate::close::QuitKind::System
        } else {
            crate::close::QuitKind::Plain
        }
    };
    apple_events::set_quit_hook(apple_events::QuitHook {
        busy: {
            let ptys = app.ptys();
            Box::new(move |system| ptys.busy_for(quit_kind(system)))
        },
        ask: Box::new(move |system| {
            let _ = quit_proxy.send_event(UserEvent::QuitRequested(quit_kind(system)));
        }),
        // A quit with nothing to ask about: the system's freezes the server first (D-SS-64).
        leaving: Box::new(|system| {
            if system && crate::mux_link::connected() {
                crate::mux_link::freeze();
            }
        }),
    });
    if let Some(menu) = menu {
        app.set_menu(menu);
    }
    app.set_config(config);
    app.hosts_init();
    // The global hotkey is registered before the event loop runs (see `App::register_hotkey`).
    if !app_hidden {
        app.register_hotkey();
    }
    app.set_intake(intake);
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("inkterm: event loop: {e}");
        return ExitCode::FAILURE;
    }
    if let Some(e) = &app.error {
        eprintln!("inkterm: {e}");
    }
    ExitCode::from(u8::try_from(app.exit_code.clamp(0, 255)).unwrap_or(1))
}
