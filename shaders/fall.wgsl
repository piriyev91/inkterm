// Clear-screen letter fall (FR-FX-4): the falling glyphs, drawn in pass B after the content
// composite and before the chrome. Appended to `ink_common.wgsl` and `pass_b.wgsl` at build
// time, so it shares the ink perturbation of pass A glyphs (offset, rotation, density, ribbon)
// and the lamp, vignette, floor and final dim of the sheet (`lamp_light`, `vignette`, `floored`,
// `finish_with`). Group 0 is the pass B block, group 1 the pass A globals and glyph atlases.
//
// Falling glyphs always take the lit-ink path (dark ink, or light ink in the night scheme): no
// emissive ink (the ink-state map describes cells, not moving glyphs) and no dither (ink on
// paper shows no banding). The output is
// blended premultiplied over the composited sheet; on a non-sRGB output the alpha is fitted so
// the encoded-space blend equals the linear one (see `fs_fall`).

@group(1) @binding(0) var<uniform> fg: Globals;
@group(1) @binding(1) var fall_atlas: texture_2d_array<f32>;
@group(1) @binding(2) var fall_sampler: sampler;
@group(1) @binding(3) var fall_color_atlas: texture_2d_array<f32>;

struct FallIn {
    @location(0) rect: vec4<f32>,   // glyph quad x, y, w, h in px, relative to the box centre
    @location(1) uv: vec4<f32>,     // u0, v0, u1, v1 in atlas texels
    @location(2) color: vec4<f32>,  // linear rgb, alpha
    @location(3) info: vec4<u32>,   // seed, flags, bits(cell centre x), bits(cell centre y) rel. to the box centre
    @location(4) xf: vec4<f32>,     // box centre x, y in window px, rotation rad, opacity
    @location(5) extra: vec4<f32>,  // pane slot in the pane table, unused x3
};

struct FallVs {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) seed: u32,
    @location(4) @interpolate(flat) flags: u32,
    @location(5) @interpolate(flat) opacity: f32,
    @location(6) @interpolate(flat) slot: u32,
};

@vertex
fn vs_fall(@builtin(vertex_index) vi: u32, inst: FallIn) -> FallVs {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let local = corner * inst.rect.zw;
    let seed = inst.info.x;
    let flags = inst.info.y;
    let cell_centre = vec2<f32>(bitcast<f32>(inst.info.z), bitcast<f32>(inst.info.w));
    // The glyph exactly as pass A would place it in its cell, then turned about the box centre.
    let q = ink_jitter(inst.rect.xy + local, cell_centre, seed, flags, fg);
    let cs = cos(inst.xf.z);
    let sn = sin(inst.xf.z);
    let p = inst.xf.xy + vec2<f32>(q.x * cs - q.y * sn, q.x * sn + q.y * cs);
    var out: FallVs;
    out.pos = vec4<f32>(p.x / u.window.x * 2.0 - 1.0, 1.0 - p.y / u.window.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner) * fg.viewport.z;
    out.local = local;
    out.color = inst.color;
    out.seed = seed;
    out.flags = flags;
    out.opacity = inst.xf.w;
    out.slot = u32(inst.extra.x);
    return out;
}

@fragment
fn fs_fall(in: FallVs) -> @location(0) vec4<f32> {
    let layer = i32((in.flags >> LAYER_SHIFT) & 0xFFu);
    var coverage = 1.0;
    var rgb = in.color.rgb;
    if ((in.flags & FLAG_COLOR) != 0u) {
        let c = textureSampleLevel(fall_color_atlas, fall_sampler, in.uv, layer, 0.0);
        coverage = c.a;
        rgb = c.rgb;
    } else if ((in.flags & FLAG_SOLID) == 0u) {
        coverage = textureSampleLevel(fall_atlas, fall_sampler, in.uv, layer, 0.0).r;
    }
    let a = ink_alpha(coverage, in.local, in.seed, in.flags, in.color.a, fg) * in.opacity;
    // The light of the sheet under the glyph (same terms as the sheet's ink in `fs_main`).
    let px = in.pos.xy;
    let dim = u.panes[in.slot * 6u + 5u].x;
    let l = floored(lamp_light(px, dim) * vignette(px));
    let lit = u.light_col.rgb * l;
    let ink = rgb * lit;
    let src = finish_with(ink, px, false);
    var alpha = a;
    if (u.fin.z > 0.5) {
        // The output is not sRGB: the blend below runs on encoded values, but the sheet's ink
        // is composed in linear light. Fit the one alpha whose encoded blend over the bare
        // paper (albedo x light, without texture or washes) equals the linear blend, so the
        // glyph edges match the ink of pass A.
        // Night scheme: the bare paper is lit by `L^2` like the sheet (SPEC 2.2); the glyph
        // stays linear.
        let night = u.strike_n.w > 0.5;
        let paper = u.paper.rgb * lit * select(1.0, l, night);
        let d_enc = finish_with(paper, px, false);
        let r_enc = finish_with(paper * (1.0 - a) + ink * a, px, false);
        let den = src - d_enc;
        let dd = dot(den, den);
        if (dd > 1.0e-4) {
            alpha = clamp(dot(r_enc - d_enc, den) / dd, 0.0, 1.0);
        }
    }
    return vec4<f32>(src * alpha, alpha);
}
