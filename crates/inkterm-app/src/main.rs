//! Inkterm binary (SPEC 11, M2: one window with one pane, skin of SPEC 3).
//!
//! `inkterm [-e COMMAND ARGS...]`; see `inkterm --help`.

mod a11y;
mod app;
mod carry;
mod cli;
mod convert;
mod keys;
mod logging;
mod macos;
mod paste;
mod search;
mod select;
mod shortcuts;

use std::process::ExitCode;

use winit::event_loop::EventLoop;

use crate::app::{App, UserEvent};
use crate::cli::Parsed;

fn main() -> ExitCode {
    let started = std::time::Instant::now();
    let opts = match cli::parse(std::env::args().skip(1)) {
        Ok(Parsed::Run(o)) => *o,
        Ok(Parsed::Print(text)) => {
            println!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("inkterm: {e}");
            return ExitCode::from(2);
        }
    };
    let log = logging::init();
    tracing::info!(version = inkterm_term::VERSION, log = ?log, "start");
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("inkterm: cannot create the event loop: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut app = App::new(opts, event_loop.create_proxy(), started);
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("inkterm: event loop: {e}");
        return ExitCode::FAILURE;
    }
    if let Some(e) = &app.error {
        eprintln!("inkterm: {e}");
    }
    ExitCode::from(u8::try_from(app.exit_code.clamp(0, 255)).unwrap_or(1))
}
