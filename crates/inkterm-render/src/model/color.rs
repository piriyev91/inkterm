//! Colour math in linear light: sRGB transfer, relative luminance, WCAG contrast, OKLab.

/// A linear-light RGB triple, each channel nominally in `0..=1`.
pub type Rgb = [f32; 3];

/// sRGB-encoded channel (`0..=1`) to linear light.
#[must_use]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light channel to sRGB encoding (`0..=1`).
#[must_use]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// `0xRRGGBB` (sRGB) to linear RGB.
#[must_use]
pub fn hex(rgb: u32) -> Rgb {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b)]
}

/// 8-bit sRGB components to linear RGB.
#[must_use]
pub fn srgb8(r: u8, g: u8, b: u8) -> Rgb {
    hex(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b))
}

/// Relative luminance (Rec. 709 / WCAG weights) of a linear colour.
#[must_use]
pub fn luminance(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// WCAG contrast ratio of two luminances, order independent.
#[must_use]
pub fn contrast(y1: f32, y2: f32) -> f32 {
    let (hi, lo) = if y1 >= y2 { (y1, y2) } else { (y2, y1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Channel-wise product.
#[must_use]
pub fn mul(a: Rgb, b: Rgb) -> Rgb {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}

/// Scalar product.
#[must_use]
pub fn scale(a: Rgb, s: f32) -> Rgb {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Linear interpolation `a + (b - a) * t`.
#[must_use]
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// OKLab coordinates `[L, a, b]`.
pub type Lab = [f32; 3];

/// Linear sRGB to OKLab (Bjorn Ottosson's reference matrices).
#[must_use]
pub fn linear_to_oklab(c: Rgb) -> Lab {
    let l = 0.412_221_47 * c[0] + 0.536_332_55 * c[1] + 0.051_445_99 * c[2];
    let m = 0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2];
    let s = 0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2];
    let (l, m, s) = (l.max(0.0).cbrt(), m.max(0.0).cbrt(), s.max(0.0).cbrt());
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab to linear sRGB, clamped to `0..=1`.
#[must_use]
pub fn oklab_to_linear(lab: Lab) -> Rgb {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        (4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s).clamp(0.0, 1.0),
        (-1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s).clamp(0.0, 1.0),
        (-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_luminances() {
        // SPEC 3.5 worked numbers: paper Y about 0.72, ink Y about 0.007, glow Y about 0.50.
        assert!((luminance(hex(0xEA_DB_D0)) - 0.727).abs() < 0.005);
        assert!((luminance(hex(0x1A_12_10)) - 0.0069).abs() < 0.0005);
        assert!((luminance(hex(0xCD_B9_A6)) - 0.504).abs() < 0.005);
    }

    #[test]
    fn oklab_round_trip() {
        for c in [
            hex(0x8E_2B_22),
            hex(0x24_40_6E),
            hex(0xCD_B9_A6),
            [0.5, 0.5, 0.5],
        ] {
            let back = oklab_to_linear(linear_to_oklab(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-3, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn srgb_round_trip() {
        for i in 0..=255u8 {
            let v = f32::from(i) / 255.0;
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-4);
        }
    }
}
