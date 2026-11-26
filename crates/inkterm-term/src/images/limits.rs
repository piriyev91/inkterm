//! Image limits (SPEC 8 SEC-5/SEC-6, section 7 `[images]`) and the error type shared by all
//! image parsers.

/// Hard cap of the kitty/iTerm2/sixel payload in bytes regardless of the pixel limit.
const MAX_PAYLOAD_CAP: u64 = 1 << 30;

/// Limits of the image layer, taken from the `[images]` config section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ImageLimits {
    /// Pixels per image (`images.max_pixels`, 1..268435456).
    pub max_pixels: u64,
    /// Width and height per image (`images.max_dimension`, 1..65535).
    pub max_dimension: u32,
    /// Pixel memory per pane in bytes (`images.memory_limit_mb`, 0..4096 MiB). 0 stores
    /// nothing: every insert is refused.
    pub memory_limit: usize,
    /// Sixel colour registers (`images.sixel_color_registers`, 2..1024, SPEC 4.8).
    pub sixel_color_registers: u16,
    /// Kitty `t=f/t/s` media (`images.kitty_file_transfer`, off by default).
    pub kitty_file_transfer: bool,
}

impl Default for ImageLimits {
    fn default() -> Self {
        Self {
            max_pixels: 64 * 1024 * 1024,
            max_dimension: 16384,
            memory_limit: 320 * 1024 * 1024,
            sixel_color_registers: 256,
            kitty_file_transfer: false,
        }
    }
}

impl ImageLimits {
    /// Builds limits from config values (MiB for the memory limit), clamping to the
    /// documented ranges.
    pub fn from_config(
        max_pixels: u64,
        max_dimension: u32,
        memory_limit_mb: u32,
        sixel_color_registers: u16,
        kitty_file_transfer: bool,
    ) -> Self {
        Self {
            max_pixels: max_pixels.clamp(1, 268_435_456),
            max_dimension: max_dimension.clamp(1, 65535),
            memory_limit: (memory_limit_mb.min(4096) as usize) * 1024 * 1024,
            sixel_color_registers: sixel_color_registers.clamp(2, 1024),
            kitty_file_transfer,
        }
    }

    /// Largest RGBA8 buffer an image may need.
    pub fn max_rgba_bytes(&self) -> u64 {
        self.max_pixels.saturating_mul(4)
    }

    /// Largest payload (decoded base64, inflated zlib, file size) accepted for one image:
    /// pixel limit x 4 bytes, capped at 1 GiB.
    pub fn max_payload_bytes(&self) -> usize {
        usize::try_from(self.max_rgba_bytes().min(MAX_PAYLOAD_CAP)).unwrap_or(usize::MAX)
    }

    /// Checks pixel dimensions against the limits. Runs before any buffer is allocated.
    pub fn check_dims(&self, width: u32, height: u32) -> Result<(), ImageError> {
        if width == 0 || height == 0 {
            return Err(ImageError::Invalid);
        }
        if width > self.max_dimension || height > self.max_dimension {
            return Err(ImageError::TooLarge);
        }
        if u64::from(width) * u64::from(height) > self.max_pixels {
            return Err(ImageError::TooLarge);
        }
        Ok(())
    }
}

/// Why an image operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// Over a pixel, dimension, payload or memory limit.
    TooLarge,
    /// Malformed data or parameters.
    Invalid,
    /// Valid but not implemented or not allowed (animation, placeholders, file transfer).
    Unsupported,
    /// The referenced image or file does not exist.
    NotFound,
    /// The decoder did not finish within the timeout.
    Timeout,
    /// The pane's image queue is full (too many commands or too many decoded bytes waiting).
    Busy,
}

impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "image over limit",
            Self::Invalid => "invalid image data",
            Self::Unsupported => "unsupported image feature",
            Self::NotFound => "image not found",
            Self::Timeout => "image decode timed out",
            Self::Busy => "image queue full",
        })
    }
}

impl std::error::Error for ImageError {}
