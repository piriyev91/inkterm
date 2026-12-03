//! Shared helpers of the GPU integration tests (D135).

/// Name of the environment switch that skips the pixel comparisons.
pub const SKIP_PIXELS_VAR: &str = "INKTERM_SKIP_PIXEL_GOLDENS";

/// `true` when `INKTERM_SKIP_PIXEL_GOLDENS=1`: a test that compares rendered pixels with a
/// golden image, the CPU model or fixed colours returns at once (CI on hosted runners, where
/// pixel output differs from the reference machine, D111). Logic checks never call this.
/// Prints the skip message; call it before the GPU is opened.
pub fn skip_pixel_goldens() -> bool {
    if std::env::var(SKIP_PIXELS_VAR).is_ok_and(|v| v == "1") {
        eprintln!("skipped ({SKIP_PIXELS_VAR}): pixel comparison");
        true
    } else {
        false
    }
}
