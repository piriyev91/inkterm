// Pass A - content (SPEC 5.6): washes (A1) and ink (A2) into offscreen linear, premultiplied
// targets. Ink perturbation of SPEC 3.5 is applied here per glyph instance from its seed;
// edge bleed is baked into the atlas at rasterisation time.

@group(0) @binding(0) var<uniform> g: Globals;
// Coverage atlas (text, procedural glyphs) and RGBA atlas (colour emoji), one layer per page.
@group(0) @binding(1) var atlas: texture_2d_array<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var color_atlas: texture_2d_array<f32>;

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

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let local = corner * inst.rect.zw;
    let seed = inst.info.x;
    let flags = inst.info.y;
    let centre = vec2<f32>(bitcast<f32>(inst.info.z), bitcast<f32>(inst.info.w));
    let p = ink_jitter(inst.rect.xy + local, centre, seed, flags, g);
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
    let a = ink_alpha(coverage, in.local, in.seed, in.flags, in.color.a, g);
    return vec4<f32>(rgb * a, a);
}
