//! T-FUZZ 4: iTerm2 OSC 1337 (`File=`, `MultipartFile=`, `FilePart=`, `FileEnd`).
//!
//! The input is a list of OSC payloads (the bytes after `1337;`) separated by `FF`, fed in
//! order to one assembler so multipart transfers are covered. Finished images are decoded.
#![no_main]

use inkterm_term::images::ImageLimits;
use inkterm_term::images::decode::decode_encoded;
use inkterm_term::images::iterm::Assembler;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let limits = ImageLimits::from_config(1 << 20, 2048, 8, 64, false);
    let mut asm = Assembler::new(limits);
    for payload in data.split(|b| *b == 0xFF) {
        if let Ok(Some(image)) = asm.feed(payload) {
            let _ = image.args.cell_span(100, 100, 8, 16, 80, 24);
            let _ = decode_encoded(&image.data, &limits);
        }
    }
});
