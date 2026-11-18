//! T-FUZZ 3: sixel decoder. The first two input bytes are the DCS parameters P1 and P2, the
//! third is the split point (not data), the rest is the sixel data, fed in two chunks.
#![no_main]

use inkterm_term::images::ImageLimits;
use inkterm_term::images::sixel::SixelDecoder;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let [p1, p2, split, body @ ..] = data else { return };
    let limits = ImageLimits::from_config(1 << 20, 2048, 8, 64, false);
    let mut decoder = SixelDecoder::new(limits, u32::from(*p1 % 10), u32::from(*p2 % 3));
    let (a, b) = body.split_at(usize::from(*split) % (body.len() + 1));
    if decoder.feed(a).is_err() || decoder.feed(b).is_err() {
        return;
    }
    let _ = decoder.finish();
});
