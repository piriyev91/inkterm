//! Deterministic regression test for the race between `Terminal::feed` and
//! `Terminal::resize_local` on a mirror (D-SS-69): bytes parsed at a size other than the
//! server's must make the next `Sized` a resync. A hook between the divergence check and the
//! parse of a chunk forces `resize_local` to try to land exactly there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::terminal::set_window_hook;
use crate::{SizedVerdict, TermSize, Terminal, TerminalConfig};

const BYTES: &[u8] = b"\x1b[3;25HX\r\nsecond line of some length 0123456789\r\n";

fn text(t: &Terminal) -> Vec<String> {
    let s = t.snapshot();
    (0..s.rows).map(|r| s.row_text(r)).collect()
}

#[test]
fn resize_local_cannot_land_between_the_check_and_the_parse() {
    let server_size = TermSize::new(10, 30);
    let local = TermSize::new(12, 17);
    let mirror = Arc::new(Terminal::mirror(
        server_size,
        TerminalConfig::default(),
        std::io::sink(),
        || {},
    ));
    mirror.begin_replay(server_size);
    mirror.end_replay();

    let resize_started = Arc::new(AtomicBool::new(false));
    let resize_done = Arc::new(AtomicBool::new(false));
    let landed_in_window = Arc::new(AtomicBool::new(false));
    let in_window = Arc::new(AtomicBool::new(false));

    let feeder = {
        let (m, started, done, landed, window) = (
            Arc::clone(&mirror),
            Arc::clone(&resize_started),
            Arc::clone(&resize_done),
            Arc::clone(&landed_in_window),
            Arc::clone(&in_window),
        );
        std::thread::spawn(move || {
            set_window_hook(Some(Box::new(move || {
                // The GUI thread is released and gets up to a second to finish its resize
                // while this chunk is between its check and its parse.
                window.store(true, Ordering::SeqCst);
                let end = Instant::now() + Duration::from_secs(1);
                while !started.load(Ordering::SeqCst) && Instant::now() < end {
                    std::thread::yield_now();
                }
                let end = Instant::now() + Duration::from_millis(300);
                while !done.load(Ordering::SeqCst) && Instant::now() < end {
                    std::thread::yield_now();
                }
                landed.store(done.load(Ordering::SeqCst), Ordering::SeqCst);
            })));
            m.feed(BYTES);
            set_window_hook(None);
        })
    };
    while !in_window.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    resize_started.store(true, Ordering::SeqCst);
    mirror.resize_local(local);
    resize_done.store(true, Ordering::SeqCst);
    mirror.resize_sent();
    feeder.join().unwrap();

    let server = Terminal::headless(server_size, TerminalConfig::default());
    server.feed(BYTES);
    server.resize(local);

    // Not vacuous: the feeder really stopped between the check and the parse, and the resize
    // could not land there (it waits for the sync lock the chunk holds).
    assert!(
        in_window.load(Ordering::SeqCst),
        "the hook window was never entered"
    );
    assert!(
        resize_started.load(Ordering::SeqCst),
        "the resize never started inside the window"
    );
    assert!(
        !landed_in_window.load(Ordering::SeqCst),
        "resize_local landed between the check and the parse of a chunk"
    );
    let verdict = mirror.sized(local.cols, local.rows);
    if landed_in_window.load(Ordering::SeqCst) {
        // The chunk was parsed at the new size: only a replay can make the engines the same.
        assert_eq!(
            verdict,
            SizedVerdict::Resync,
            "bytes parsed at another size were confirmed"
        );
    } else {
        // The resize waited for the chunk: it was parsed at the server's size, then reflowed.
        assert_eq!(verdict, SizedVerdict::Confirmed);
        assert_eq!(text(&mirror), text(&server));
    }
}
