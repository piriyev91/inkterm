//! T-FUZZ 6: configuration parser (TOML text into the schema, with diagnostics).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = inkterm_config::parse(text, None);
    }
});
