//! T-LAMP `lamp_pty_real` (SPEC 3.3 "Slide or crossfade", D245): a real PTY running `/bin/sh`
//! through the real engine, with the lamp's classifier (`pane::lamp_stamp` and
//! `skin::cursor_transition`, the same calls `update_lamp` makes) applied to the snapshot at
//! each quiet point. A quiet point is one frame's view: only the end points of a burst count.
//! No window is involved; `tests/lamp_e2e.rs` runs the same cases in the real hidden binary.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::pane::lamp_stamp;
use inkterm_render::skin::{CursorStamp, Transition, cursor_transition};
use inkterm_term::{PtyOptions, Snapshot, TermSize, Terminal, TerminalConfig};
use std::time::{Duration, Instant};

const ROWS: u16 = 30;
const COLS: u16 = 100;
/// The screen must stay unchanged for this long before a snapshot counts as a frame.
const QUIET: Duration = Duration::from_millis(200);
const LIMIT: Duration = Duration::from_secs(20);

/// What a quiet frame compares: cursor, screen and the visible text of the cursor row.
type Key = (Option<usize>, usize, bool, u32, String);

struct Rig {
    t: Terminal,
    snap: Snapshot,
    track: Option<CursorStamp>,
}

impl Rig {
    fn new(dir: &std::path::Path) -> Self {
        let env = [
            ("TERM", "xterm-256color"),
            ("PS1", "K0> "),
            ("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
            ("HISTFILE", "/dev/null"),
            ("HOME", dir.to_str().unwrap()),
            ("LANG", "en_US.UTF-8"),
        ];
        let options = PtyOptions {
            command: Some(vec!["/bin/sh".into(), "-i".into()]),
            cwd: Some(dir.to_path_buf()),
            env: env
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            pane_id: 11,
            ..PtyOptions::default()
        };
        let t = Terminal::spawn(
            TermSize::new(ROWS, COLS),
            TerminalConfig::default(),
            &options,
            || {},
        )
        .expect("spawn");
        Self {
            t,
            snap: Snapshot::default(),
            track: None,
        }
    }

    fn key(&mut self) -> Key {
        let _ = self.t.snapshot_into(&mut self.snap);
        let c = self.snap.cursor;
        let text = c.row.map(|r| self.snap.row_text(r)).unwrap_or_default();
        (
            c.row,
            c.col,
            self.snap.modes.alt_screen,
            self.snap.erase_serial,
            text,
        )
    }

    /// Waits until `done` holds for the snapshot and the screen then stayed unchanged for
    /// [`QUIET`].
    fn settle(&mut self, what: &str, done: impl Fn(&Snapshot) -> bool) {
        let start = Instant::now();
        let mut last: Option<(Key, Instant)> = None;
        loop {
            let key = self.key();
            let ok = done(&self.snap);
            match &last {
                Some((k, since)) if *k == key && ok => {
                    if since.elapsed() >= QUIET {
                        return;
                    }
                }
                _ => last = Some((key, Instant::now())),
            }
            assert!(start.elapsed() < LIMIT, "timeout waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The cursor stands after the prompt `K<n>> ` on a row that holds nothing else.
    fn prompt(&mut self, n: u32) {
        let marker = format!("K{n}>");
        let width = marker.len() + 1;
        self.settle(&format!("prompt {marker}"), move |s| {
            s.cursor.col == width && s.cursor.row.is_some_and(|r| s.row_text(r) == marker)
        });
    }

    /// Types `text` without Enter and waits for the echo to stop.
    fn type_text(&mut self, text: &str) {
        let before = self.key();
        self.t.write_input(text.as_bytes()).unwrap();
        let start = Instant::now();
        while self.key() == before {
            assert!(start.elapsed() < LIMIT, "no echo of {text:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle("the echo", |_| true);
    }

    /// Runs `line` and sets the next prompt to `ps1` (`K<n>> ` with `lead` newlines first);
    /// waits for it.
    fn run(&mut self, line: &str, n: u32, lead: usize) {
        let nl = "\\n".repeat(lead);
        let line = format!("{line}; PS1=$(printf '{nl}K{n}> ')\n");
        self.t.write_input(line.as_bytes()).unwrap();
        self.prompt(n);
    }

    /// One lamp frame: what the application's `update_lamp` would do with the cursor now.
    fn frame(&mut self) -> Transition {
        let _ = self.t.snapshot_into(&mut self.snap);
        let row = self.snap.cursor.row.expect("cursor in view");
        let stamp = lamp_stamp(&self.snap, u32::try_from(row).unwrap());
        let how = self
            .track
            .map_or(Transition::Sweep, |p| cursor_transition(&p, &stamp));
        self.track = Some(stamp);
        how
    }
}

#[test]
fn lamp_pty_real() {
    if !std::path::Path::new("/bin/sh").exists() || !std::path::Path::new("/usr/bin/tput").exists()
    {
        eprintln!("lamp_pty_real: skipped (no /bin/sh or tput)");
        return;
    }
    let dir = std::env::temp_dir().join(format!("inkterm-lamp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut r = Rig::new(&dir);
    let (slide, fade) = (Transition::Sweep, Transition::Crossfade);

    r.prompt(0);
    assert_eq!(r.frame(), slide, "the first prompt");

    // Short line, then Enter.
    r.type_text("# ab");
    assert_eq!(r.frame(), slide, "typing");
    r.t.write_input(b"\n").unwrap();
    r.run(":", 1, 0);
    assert_eq!(r.frame(), slide, "Enter after a short line");

    // Long line, then Enter: the column jump over most of the window is a CR, it slides.
    r.type_text(&format!("# {}", "x".repeat(92)));
    assert_eq!(r.frame(), slide, "typing a long line");
    r.t.write_input(b"\n").unwrap();
    r.run(":", 2, 0);
    assert_eq!(r.frame(), slide, "Enter after a long line");

    // Soft wrap of a long line to the next row, then Enter.
    r.type_text(&format!("# {}", "y".repeat(120)));
    assert_eq!(r.frame(), slide, "soft wrap to row + 1");
    r.t.write_input(b"\n").unwrap();
    r.run(":", 3, 0);
    assert_eq!(r.frame(), slide, "Enter after a wrapped line");

    // A prompt that prints a blank line first.
    r.run(":", 4, 1);
    assert_eq!(r.frame(), slide, "blank-line prompt");
    r.run(":", 5, 0);
    assert_eq!(r.frame(), slide, "back to a one-line prompt");

    // Output bursts: `seq 1 200` scrolls the screen (one move, from the top region to the
    // bottom row, then on the bottom row); a CUU 5 + rewrite burst ends on the same line.
    r.run("seq 1 200", 6, 0);
    assert_eq!(r.frame(), slide, "seq burst down to the bottom row");
    r.run("seq 1 200", 7, 0);
    assert_eq!(r.frame(), slide, "seq burst on the bottom row");
    r.run(
        "printf 'a\\nb\\nc\\nd\\ne\\n\\033[5Aa2\\nb2\\nc2\\nd2\\ne2\\n'",
        8,
        0,
    );
    assert_eq!(r.frame(), slide, "cursor-up-5 redraw in one burst");

    // The prompt is on the bottom row (29): Enter keeps the cursor there, CUU 2 lands the next
    // prompt on row 27 (up by 2: slides). From row 27 Enter goes to 28 and CUU 4 to row 24
    // (up by 3: a far jump).
    r.run("printf '\\033[2A'", 9, 0);
    assert_eq!(r.frame(), slide, "up by 2 rows");
    r.run("printf '\\033[4A'", 10, 0);
    assert_eq!(r.frame(), fade, "up by 3 rows");
    r.run("seq 1 40", 11, 0);
    assert_eq!(r.frame(), slide, "down to the bottom again");

    // `clear`: ED 2.
    let serial = r.snap.erase_serial;
    r.run("clear", 12, 0);
    assert_ne!(r.snap.erase_serial, serial, "clear is an ED 2");
    assert_eq!(r.frame(), fade, "clear");

    // The alternate screen: enter and exit crossfade, Enter inside it slides (30 rows down).
    r.run("tput smcup", 13, 0);
    assert!(r.snap.modes.alt_screen);
    assert_eq!(r.frame(), fade, "tput smcup");
    r.run(":", 14, 0);
    assert_eq!(r.frame(), slide, "Enter on the alternate screen");
    r.run("seq 1 40", 15, 0);
    assert_eq!(r.frame(), slide, "output on the alternate screen");
    r.run("tput rmcup", 16, 0);
    assert!(!r.snap.modes.alt_screen);
    assert_eq!(r.frame(), fade, "tput rmcup");

    // RIS.
    r.run("printf '\\033c'", 17, 0);
    assert_eq!(r.frame(), fade, "RIS");
    r.run(":", 18, 0);
    assert_eq!(r.frame(), slide, "after the reset");

    r.t.write_input(b"exit\n").unwrap();
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}
