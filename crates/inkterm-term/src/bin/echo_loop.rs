//! `echo-loop`: the fixed local echo program of SPEC 9 (D113). Puts the terminal in raw mode,
//! prints one line, then writes every byte it reads straight back, unbuffered. Key latency is
//! measured against it and its first line is the "first output" of the cold-start budget, so
//! no shell and no rc file is involved.
//!
//! Run: `cargo run --release -p inkterm-term --bin echo-loop` (or as the pane command of
//! Inkterm: `inkterm -e target/release/echo-loop`). Ends at end of input (the pane closes).

use std::io::{self, Read as _, Write as _};
use std::process::ExitCode;

/// The first output, written before the first read.
const BANNER: &[u8] = b"echo-loop ready\r\n";

/// Raw mode on stdin for the life of the guard; the saved settings return on drop.
struct Raw {
    saved: libc::termios,
}

impl Raw {
    fn enable() -> io::Result<Self> {
        let mut t = std::mem::MaybeUninit::<libc::termios>::uninit();
        // SAFETY: `t` is a valid out pointer; `tcgetattr` fully initialises it on success.
        if unsafe { libc::tcgetattr(libc::STDIN_FILENO, t.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: initialised by the successful `tcgetattr` above.
        let saved = unsafe { t.assume_init() };
        let mut raw = saved;
        // SAFETY: `raw` is a valid termios.
        unsafe { libc::cfmakeraw(&raw mut raw) };
        // SAFETY: `raw` is a valid termios derived from the current settings.
        if unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const raw) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { saved })
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: `saved` is the settings `tcgetattr` returned.
        unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const self.saved) };
    }
}

fn main() -> ExitCode {
    let _raw = match Raw::enable() {
        Ok(r) => Some(r),
        Err(e) => {
            // Not a terminal (piped): still echoes, only without raw mode.
            let _ = writeln!(io::stderr(), "echo-loop: no raw mode: {e}");
            None
        }
    };
    let mut out = io::stdout().lock();
    if out.write_all(BANNER).and_then(|()| out.flush()).is_err() {
        return ExitCode::FAILURE;
    }
    let mut stdin = io::stdin().lock();
    let mut buf = [0u8; 256];
    loop {
        match stdin.read(&mut buf) {
            Ok(0) => return ExitCode::SUCCESS,
            Ok(n) => {
                // Whatever one read returned goes back at once (one byte per key press).
                if out.write_all(&buf[..n]).and_then(|()| out.flush()).is_err() {
                    return ExitCode::FAILURE;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return ExitCode::FAILURE,
        }
    }
}
