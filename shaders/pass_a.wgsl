// Pass A - content (SPEC 5.6): washes (A1) and ink (A2) into offscreen linear, premultiplied
// targets. Ink perturbation of SPEC 3.5 is applied here per glyph instance from its seed;
// edge bleed is baked into the atlas at rasterisation time.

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

@group(0) @binding(0) var<uniform> g: Globals;
// Coverage atlas (text, procedural glyphs) and RGBA atlas (colour emoji), one layer per page.
@group(0) @binding(1) var atlas: texture_2d_array<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var color_atlas: texture_2d_array<f32>;

const FLAG_EXEMPT: u32 = 1u;     // geometry-critical: no offset/rotation, density at 30%
const FLAG_BOLD: u32 = 2u;
const FLAG_FAINT: u32 = 4u;
const FLAG_SOLID: u32 = 8u;      // full coverage, no atlas sample
const FLAG_PLAIN: u32 = 32u;     // no ink model at all (washes)
const FLAG_COLOR: u32 = 64u;     // sample the colour atlas (emoji), not tinted
const LAYER_SHIFT: u32 = 16u;    // atlas layer in flags bits 16..24

struct Instance {
    @location(0) rect: vec4<f32>,    // x, y, w, h in px
    @location(1) uv: vec4<f32>,      // u0, v0, u1, v1 in atlas texels
    @location(2) color: vec4<f32>,   // linear rgb, alpha
    @location(3) info: vec4<u32>,    // seed, flags, bits(centre x), bits(centre y)
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) seed: u32,
    @location(4) @interpolate(flat) flags: u32,
};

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

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let local = corner * inst.rect.zw;
    var p = inst.rect.xy + local;
    let seed = inst.info.x;
    let flags = inst.info.y;
    if ((flags & (FLAG_EXEMPT | FLAG_PLAIN)) == 0u) {
        let centre = vec2<f32>(bitcast<f32>(inst.info.z), bitcast<f32>(inst.info.w));
        let angle = (rnd(seed, 3u) * 2.0 - 1.0) * g.style_b.x;
        let cs = cos(angle);
        let sn = sin(angle);
        let d = p - centre;
        p = centre + vec2<f32>(d.x * cs - d.y * sn, d.x * sn + d.y * cs);
        p = p + vec2<f32>((rnd(seed, 1u) * 2.0 - 1.0) * g.style_a.z, (rnd(seed, 2u) * 2.0 - 1.0) * g.style_a.w);
    }
    var out: VsOut;
    out.pos = vec4<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner) * g.viewport.z;
    out.local = local;
    out.color = inst.color;
    out.seed = seed;
    out.flags = flags;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let layer = i32((in.flags >> LAYER_SHIFT) & 0xFFu);
    var coverage = 1.0;
    var rgb = in.color.rgb;
    if ((in.flags & FLAG_COLOR) != 0u) {
        // Straight-alpha sRGB texture, sampled as linear.
        let c = textureSampleLevel(color_atlas, atlas_sampler, in.uv, layer, 0.0);
        coverage = c.a;
        rgb = c.rgb;
    } else if ((in.flags & FLAG_SOLID) == 0u) {
        coverage = textureSampleLevel(atlas, atlas_sampler, in.uv, layer, 0.0).r;
    }
    if ((in.flags & FLAG_PLAIN) != 0u) {
        let a = coverage * in.color.a;
        return vec4<f32>(rgb * a, a);
    }
    // Density: per glyph, from the seed.
    var density = mix(g.style_a.x, g.style_a.y, rnd(in.seed, 4u));
    if ((in.flags & FLAG_EXEMPT) != 0u) {
        density = 1.0 - (1.0 - density) * g.style_b.w;
    }
    if ((in.flags & FLAG_BOLD) != 0u) {
        density = min(density * g.style_c.x, 1.0);
    }
    if ((in.flags & FLAG_FAINT) != 0u) {
        density = density * g.style_c.y;
    }
    // Ribbon texture: alpha noise inside the glyph, anchored to the glyph.
    let n = value_noise(in.local / g.style_c.z, in.seed) * 0.6
        + value_noise(in.local / (g.style_c.z * 0.45), in.seed ^ 0x5bd1e995u) * 0.4;
    let ribbon = 1.0 - g.style_b.y * n;
    var ribbon_k = ribbon;
    var dark = g.style_b.z;
    if ((in.flags & FLAG_COLOR) != 0u) {
        // Colour emoji take only the density perturbation (SPEC 3.7).
        ribbon_k = 1.0;
        dark = 1.0;
    }
    let a = clamp(coverage * density * ribbon_k * dark * in.color.a, 0.0, 1.0);
    return vec4<f32>(rgb * a, a);
}
