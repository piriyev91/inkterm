//! Stable per-glyph ink seed (SPEC 3.5): `seed = hash(absolute_line_id, column, codepoint,
//! attrs)`. A cell that does not change never changes its look.

fn mix64(mut x: u64) -> u64 {
    // splitmix64 finaliser.
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// 32-bit seed of one cell.
#[must_use]
pub fn cell_seed(line_id: u64, column: u32, codepoint: u32, attrs: u32) -> u32 {
    let mut h = mix64(line_id ^ 0x9E37_79B9_7F4A_7C15);
    h = mix64(h ^ u64::from(column));
    h = mix64(h ^ (u64::from(codepoint) << 16) ^ u64::from(attrs));
    (h >> 32) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_and_distinct() {
        assert_eq!(
            cell_seed(7, 3, 'a' as u32, 0),
            cell_seed(7, 3, 'a' as u32, 0)
        );
        assert_ne!(
            cell_seed(7, 3, 'a' as u32, 0),
            cell_seed(7, 4, 'a' as u32, 0)
        );
        assert_ne!(
            cell_seed(7, 3, 'a' as u32, 0),
            cell_seed(8, 3, 'a' as u32, 0)
        );
        assert_ne!(
            cell_seed(7, 3, 'a' as u32, 0),
            cell_seed(7, 3, 'b' as u32, 0)
        );
        assert_ne!(
            cell_seed(7, 3, 'a' as u32, 0),
            cell_seed(7, 3, 'a' as u32, 1)
        );
    }
}
