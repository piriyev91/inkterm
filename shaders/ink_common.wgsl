// Shared ink model (SPEC 3.5), prepended to `pass_a.wgsl` (rows) and `fall.wgsl` (falling
// glyphs) at build time so both draw a glyph with the same perturbation: flags, the pass A
// globals, the hash noise, the per-glyph offset/rotation and the density x ribbon alpha.

struct Globals {
    // x: target width px, y: target height px, z: 1 / atlas size, w: unused
    viewport: vec4<f32>,
    // density_min, density_max, offset_x px, offset_y px
    style_a: vec4<f32>,
    // rotation (radians), ribbon strength, ink darkness, density strength for exempt glyphs
    style_b: vec4<f32>,
    // bold density factor, faint density factor, ribbon feature size px, unused
    style_c: vec4<f32>,
};

const FLAG_EXEMPT: u32 = 1u;     // geometry-critical: no offset/rotation, density at 30%
const FLAG_BOLD: u32 = 2u;
const FLAG_FAINT: u32 = 4u;
const FLAG_SOLID: u32 = 8u;      // full coverage, no atlas sample
const FLAG_MARK: u32 = 16u;      // selection mark: plain wash added as it is, alpha 0 (D338)
const FLAG_PLAIN: u32 = 32u;     // no ink model at all (washes)
const FLAG_COLOR: u32 = 64u;     // sample the colour atlas (emoji), not tinted
const LAYER_SHIFT: u32 = 16u;    // atlas layer in flags bits 16..24

fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// Uniform random in 0..1 from a seed and a salt.
fn rnd(seed: u32, salt: u32) -> f32 {
    return f32(pcg(seed ^ (salt * 0x9E3779B9u)) & 0xFFFFFFu) / 16777215.0;
}

fn value_noise(p: vec2<f32>, seed: u32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let k = f * f * (3.0 - 2.0 * f);
    let ix = u32(i32(i.x) & 0xFFFF);
    let iy = u32(i32(i.y) & 0xFFFF);
    let a = rnd(seed, ix * 92837u + iy * 689287u + 11u);
    let b = rnd(seed, (ix + 1u) * 92837u + iy * 689287u + 11u);
    let c = rnd(seed, ix * 92837u + (iy + 1u) * 689287u + 11u);
    let d = rnd(seed, (ix + 1u) * 92837u + (iy + 1u) * 689287u + 11u);
    return mix(mix(a, b, k.x), mix(c, d, k.x), k.y);
}

// Per-glyph jitter of a vertex position `p` about the cell centre: rotation, then offset
// (geometry-critical and plain instances are left alone).
fn ink_jitter(p_in: vec2<f32>, centre: vec2<f32>, seed: u32, flags: u32, g: Globals) -> vec2<f32> {
    var p = p_in;
    if ((flags & (FLAG_EXEMPT | FLAG_PLAIN)) == 0u) {
        let angle = (rnd(seed, 3u) * 2.0 - 1.0) * g.style_b.x;
        let cs = cos(angle);
        let sn = sin(angle);
        let d = p - centre;
        p = centre + vec2<f32>(d.x * cs - d.y * sn, d.x * sn + d.y * cs);
        p = p + vec2<f32>((rnd(seed, 1u) * 2.0 - 1.0) * g.style_a.z, (rnd(seed, 2u) * 2.0 - 1.0) * g.style_a.w);
    }
    return p;
}

// Alpha of an ink glyph fragment: coverage x density x ribbon x darkness x `alpha`.
fn ink_alpha(coverage: f32, local: vec2<f32>, seed: u32, flags: u32, alpha: f32, g: Globals) -> f32 {
    // Density: per glyph, from the seed.
    var density = mix(g.style_a.x, g.style_a.y, rnd(seed, 4u));
    if ((flags & FLAG_EXEMPT) != 0u) {
        density = 1.0 - (1.0 - density) * g.style_b.w;
    }
    if ((flags & FLAG_BOLD) != 0u) {
        density = min(density * g.style_c.x, 1.0);
    }
    if ((flags & FLAG_FAINT) != 0u) {
        density = density * g.style_c.y;
    }
    // Ribbon texture: alpha noise inside the glyph, anchored to the glyph.
    let n = value_noise(local / g.style_c.z, seed) * 0.6
        + value_noise(local / (g.style_c.z * 0.45), seed ^ 0x5bd1e995u) * 0.4;
    let ribbon = 1.0 - g.style_b.y * n;
    var ribbon_k = ribbon;
    var dark = g.style_b.z;
    if ((flags & FLAG_COLOR) != 0u) {
        // Colour emoji take only the density perturbation (SPEC 3.7).
        ribbon_k = 1.0;
        dark = 1.0;
    }
    return clamp(coverage * density * ribbon_k * dark * alpha, 0.0, 1.0);
}
