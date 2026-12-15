// Pass A - content (SPEC 5.6): washes (A1) and ink (A2) into offscreen linear, premultiplied
// targets. Ink perturbation of SPEC 3.5 is applied here per glyph instance from its seed;
// edge bleed is baked into the atlas at rasterisation time. With `ink.lit_clean` (style_c.w)
// the perturbation fades out by the lamp's light at the glyph centre: glyphs in the light are
// drawn clean, and the atlas holds sharp glyphs that are blurred here by the bleed
// (viewport.w) times the shadow.

@group(0) @binding(0) var<uniform> g: Globals;
// Coverage atlas (text, procedural glyphs) and RGBA atlas (colour emoji), one layer per page.
@group(0) @binding(1) var atlas: texture_2d_array<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var color_atlas: texture_2d_array<f32>;
// The pass B uniform (lamp field of the frame), read by `ink.lit_clean`.
@group(0) @binding(4) var<uniform> u: Post;

// `ink.lit_clean`: light at the glyph centre where the perturbation starts to fade, and where
// the glyph is fully clean (sheet light `light * vignette`, unfloored).
const LIT_CLEAN_LO: f32 = 0.45;
const LIT_CLEAN_HI: f32 = 0.85;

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
    // `ink.lit_clean` cleanliness of the glyph: 1 in the light, 0 in the shadow.
    @location(5) @interpolate(flat) clean: f32,
};

// Cleanliness of a glyph centred on `centre` (0 without `ink.lit_clean`).
fn lit_clean(centre: vec2<f32>, flags: u32) -> f32 {
    if (g.style_c.w < 0.5 || (flags & (FLAG_PLAIN | FLAG_COLOR)) != 0u) {
        return 0.0;
    }
    let l = lamp_light(centre, 1.0) * vignette(centre);
    return smoothstep(LIT_CLEAN_LO, LIT_CLEAN_HI, l);
}

// Coverage at `uv` blurred by `radius` px: a 3x3 Gaussian (sigma = radius) on the sharp
// padded glyph, the shader twin of the baked `text::blur`.
fn blurred_coverage(uv: vec2<f32>, layer: i32, radius: f32) -> f32 {
    let t = g.viewport.z;
    let d = radius * 1.2;
    let wc = 1.0;
    let w1 = exp(-(d * d) / (2.0 * radius * radius));
    let w2 = w1 * w1;
    var acc = textureSampleLevel(atlas, atlas_sampler, uv, layer, 0.0).r * wc;
    var sum = wc;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            if (i == 0 && j == 0) {
                continue;
            }
            var w = w1;
            if (i != 0 && j != 0) {
                w = w2;
            }
            let o = vec2<f32>(f32(i), f32(j)) * d * t;
            acc += textureSampleLevel(atlas, atlas_sampler, uv + o, layer, 0.0).r * w;
            sum += w;
        }
    }
    return acc / sum;
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let local = corner * inst.rect.zw;
    let seed = inst.info.x;
    let flags = inst.info.y;
    let centre = vec2<f32>(bitcast<f32>(inst.info.z), bitcast<f32>(inst.info.w));
    let clean = lit_clean(centre, flags);
    let p = mix(ink_jitter(inst.rect.xy + local, centre, seed, flags, g), inst.rect.xy + local, clean);
    var out: VsOut;
    out.pos = vec4<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner) * g.viewport.z;
    out.local = local;
    out.color = inst.color;
    out.seed = seed;
    out.flags = flags;
    out.clean = clean;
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
        let radius = g.viewport.w * (1.0 - in.clean);
        if (radius > 0.05 && (in.flags & FLAG_EXEMPT) == 0u) {
            coverage = blurred_coverage(in.uv, layer, radius);
        } else {
            coverage = textureSampleLevel(atlas, atlas_sampler, in.uv, layer, 0.0).r;
        }
    }
    if ((in.flags & FLAG_MARK) != 0u) {
        // The selection mark (D338): added to the wash layer as it is, alpha 0, so the washes
        // under it stay and pass B finds it.
        return vec4<f32>(rgb * coverage, 0.0);
    }
    if ((in.flags & FLAG_PLAIN) != 0u) {
        let a = coverage * in.color.a;
        return vec4<f32>(rgb * a, a);
    }
    var a = ink_alpha(coverage, in.local, in.seed, in.flags, in.color.a, g);
    if (in.clean > 0.0) {
        // The clean style: full density, no ribbon (darkness and bold/faint stay).
        var gc = g;
        gc.style_a = vec4<f32>(1.0, 1.0, 0.0, 0.0);
        gc.style_b.y = 0.0;
        a = mix(a, ink_alpha(coverage, in.local, in.seed, in.flags, in.color.a, gc), in.clean);
    }
    return vec4<f32>(rgb * a, a);
}
