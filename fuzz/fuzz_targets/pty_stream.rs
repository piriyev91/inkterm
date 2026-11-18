//! T-FUZZ 1: PTY byte stream into the pre-parser and the core, with interleaved resizes.
//!
//! Input is the raw byte stream. `FF FE rows cols` resizes the grid and `FF FD` ends a feed
//! chunk (so sequences are split at arbitrary points). `FF` never occurs in valid UTF-8 or in
//! the escape sequences the seeds use, so plain streams are valid seeds.
#![no_main]

use inkterm_term::images::ImageLimits;
use inkterm_term::{ImageConfig, Snapshot, TermSize, Terminal, TerminalConfig};
use libfuzzer_sys::fuzz_target;

fn config() -> TerminalConfig {
    // Small limits keep one execution fast; the code paths are the production ones.
    TerminalConfig {
        scrollback: 200,
        images: ImageConfig {
            limits: ImageLimits::from_config(1 << 20, 2048, 8, 64, false),
            ..ImageConfig::default()
        },
        ..TerminalConfig::default()
    }
}

fuzz_target!(|data: &[u8]| {
    let term = Terminal::headless(TermSize::new(24, 80), config());
    let mut snap = Snapshot::default();
    let mut rest = data;
    while !rest.is_empty() {
        let Some(at) = rest.windows(2).position(|w| w[0] == 0xFF && (w[1] == 0xFE || w[1] == 0xFD))
        else {
            term.feed(rest);
            break;
        };
        term.feed(&rest[..at]);
        let marker = rest[at + 1];
        rest = &rest[at + 2..];
        if marker == 0xFE {
            if let [rows, cols, tail @ ..] = rest {
                term.resize(TermSize::new(u16::from(*rows % 120), u16::from(*cols % 200)));
                rest = tail;
            }
        }
        // Touch the read side between chunks, as the renderer does.
        let _ = term.snapshot_into(&mut snap);
    }
    let _ = term.wait_images(std::time::Duration::from_millis(50));
    let _ = term.snapshot_into(&mut snap);
    let _ = term.take_pty_output();
    let _ = term.take_events();
});
