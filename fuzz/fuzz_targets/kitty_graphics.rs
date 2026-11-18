//! T-FUZZ 2: kitty graphics parser (APC `G` payloads).
//!
//! The input is a list of APC payloads (the bytes after `G`) separated by `FF`, fed in order
//! to one assembler so chunked transfers are covered. Every accepted transmission is decoded
//! with small limits. File transfer stays off (the production default): the fuzzer must not
//! read the host's files.
#![no_main]

use inkterm_term::images::ImageLimits;
use inkterm_term::images::kitty::{Assembler, Command, Outcome};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = ImageLimits::from_config(1 << 20, 2048, 8, 64, false);
    let mut asm = Assembler::new(limits);
    for payload in data.split(|b| *b == 0xFF) {
        match asm.feed(payload) {
            Outcome::Command(Command::Transmit { data, .. } | Command::Query { data, .. }) => {
                let _ = data.decode(&limits);
            }
            Outcome::Reply(reply) => {
                let _ = reply.encode();
            }
            _ => {}
        }
    }
});
