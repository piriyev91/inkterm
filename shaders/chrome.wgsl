// Chrome layer (SPEC 3.9): rounded rectangles and text glyphs of the tab bar, search pill,
// banner and quick bar, drawn in window coordinates after pass B, alpha blended into the
// output. Appended to `pass_b.wgsl` at build time: it shares the `Post` block, `lamp_light`,
// `vignette`, `floored`, `rounded_rect_sdf` and `finish`, so lit elements follow the lamp
// exactly like the sheets and everything gets the same dim, encoding and dither.
// Glyphs use the coverage atlas `.r` channel only: colour emoji render as a mask in the text
// colour. The result is blended in the output's encoded space when the format is not sRGB
// (hardware sRGB formats blend in linear light).

@group(1) @binding(0) var chrome_atlas: texture_2d_array<f32>;
@group(1) @binding(1) var chrome_sampler: sampler;

struct ChromeIn {
    @location(0) rect: vec4<f32>,  // x, y, w, h px
    @location(1) uv: vec4<f32>,    // u0, v0, u1, v1 in atlas texels (glyphs)
    @location(2) col: vec4<f32>,   // linear rgb, straight alpha
    @location(3) misc: vec4<f32>,  // kind (0 rect, 1 glyph), lit (0/1), corner radius px, atlas layer
};

struct ChromeVs {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) @interpolate(flat) rect: vec4<f32>,
    @location(3) @interpolate(flat) misc: vec4<f32>,
};

@vertex
fn vs_chrome(@builtin(vertex_index) vi: u32, inst: ChromeIn) -> ChromeVs {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    var origin = inst.rect.xy;
    var size = inst.rect.zw;
    if (inst.misc.x < 0.5) {
        // One px of margin for the anti-aliased edge.
        origin = origin - vec2<f32>(1.0);
        size = size + vec2<f32>(2.0);
    }
    let p = origin + corner * size;
    var out: ChromeVs;
    out.pos = vec4<f32>(p.x / u.window.x * 2.0 - 1.0, 1.0 - p.y / u.window.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner) * u.hdr.z;
    out.col = inst.col;
    out.rect = inst.rect;
    out.misc = inst.misc;
    return out;
}

@fragment
fn fs_chrome(in: ChromeVs) -> @location(0) vec4<f32> {
    let px = in.pos.xy;
    var cov = 1.0;
    if (in.misc.x < 0.5) {
        let r = vec4<f32>(in.rect.xy, in.rect.xy + in.rect.zw);
        cov = clamp(0.5 - rounded_rect_sdf(px, r, in.misc.z), 0.0, 1.0);
    } else {
        cov = textureSampleLevel(chrome_atlas, chrome_sampler, in.uv, i32(in.misc.w), 0.0).r;
    }
    var colour = in.col.rgb;
    if (in.misc.y > 0.5) {
        // Lit chrome (the tab bar paper) is lit with dim 1.0: over an unfocused (dimmed) sheet
        // the bar stays at full light on purpose, it is window chrome, not pane content.
        let l = floored(lamp_light(px, 1.0) * vignette(px));
        colour = colour * u.light_col.rgb * l;
        // Night scheme (SPEC 2.2, D307): lit rectangles are lit by `L^2`; lit glyphs stay linear.
        if (u.strike_n.w > 0.5 && in.misc.x < 0.5) {
            colour = colour * l;
        }
    }
    let a = in.col.a * cov;
    return vec4<f32>(finish(colour, px) * a, a);
}
