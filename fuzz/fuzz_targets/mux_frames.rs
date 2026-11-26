//! T-SS-FUZZ: session server frame decoder and control JSON (D-SS-16, AC-3.1).
#![no_main]

use inkterm_mux_proto::{DataFrame, Decoder, FrameType, decode_control};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The first byte picks the read size, so the same input exercises many split points.
    let Some((&first, rest)) = data.split_first() else {
        return;
    };
    let mut decoder = Decoder::new();
    for piece in rest.chunks(1 + usize::from(first)) {
        decoder.push(piece);
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    assert!(frame.payload.len() <= frame.ty.cap());
                    if frame.ty == FrameType::Control {
                        if let Ok(incoming) = decode_control(&frame.payload) {
                            let _ = format!("{incoming:?}");
                        }
                    } else if let Ok(typed) = DataFrame::from_frame(&frame) {
                        let _ = typed.to_frame();
                    }
                }
                Ok(None) | Err(_) => break,
            }
        }
    }
    let _ = decoder.finish();
    // The one-shot form and the bare JSON path take the raw input too.
    let _ = inkterm_mux_proto::decode_frame(rest);
    let _ = decode_control(rest);
});
