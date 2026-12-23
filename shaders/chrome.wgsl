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
    @location(3) misc: vec4<f32>,  // kind (0 rect, 1 glyph), lit (0 no, 1 lit, 2 shade), corner radius px, atlas layer
};

struct ChromeVs {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec4<f32>,
    @location(2) @interpolate(flat) rect: vec4<f32>,
    @location(3) @interpolate(flat) misc: vec4<f32>,
    // Rectangles: light floor (background luminance, required ratio; ratio 0 = none); shade
    // rectangles use the ratio alone (adaptive colour). Glyphs ignore it.
    @location(4) @interpolate(flat) fl: vec2<f32>,
};

// Relative luminance weights (linear RGB, WCAG).
const CHROME_LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

// Light scalar of a lit rectangle with a floor (night status marks, the selected accent): the
// lamp light `lb` of the element, raised to the lowest value at which its colour reaches
// `ratio` against the lit background (`bg_y` unlit, times `lb`). Mirrors
// `inkterm_render::chrome::floor_light`.
fn contrast_floor_light(lb: f32, bg_y: f32, mark: vec3<f32>, ratio: f32) -> f32 {
    let lc = dot(u.light_col.rgb, CHROME_LUMA);
    let ym = dot(mark, CHROME_LUMA) * lc;
    let need = (ratio * (lb * bg_y * lc + 0.05) - 0.05) / max(ym, 1e-6);
    return clamp(max(lb, need), 0.0, 1.0);
}

// Share of the sheet that is dark at `px` (shade rectangles, the weather): 1 outside the
// lamp's cone and with the lamp off, 0 inside it, a soft edge between; 1 everywhere in
// daylight (no lamp, `light_col.w` 0). Only the lamp's own term counts, not the ambient light.
fn chrome_shade(px: vec2<f32>) -> f32 {
    if (u.light_col.w < 0.5) {
        return 1.0;
    }
    let share = (lamp_light(px, 1.0) - u.lamp1.x) / max(u.lamp1.y, 1e-4);
    return 1.0 - smoothstep(0.08, 0.35, share);
}

// Relative luminance of the lit sheet at `px` behind a shade rectangle: pass B's paper albedo
// with the focused sheet's lamp light (floored, vignette), the night `L^2` and the dim-paper
// tint; no texture, washes or ink.
fn sheet_luminance(px: vec2<f32>) -> f32 {
    let ls = floored(lamp_light(px, 1.0) * vignette(px));
    let k = 1.0 - u.shade.x * shadow_share(ls);
    if (u.scene.x > 0.5) {
        return luminance(scene_sharp(px, light_rgb(px) * ls, k));
    }
    let lp = select(ls, ls * ls, u.strike_n.w > 0.5);
    var albedo = u.paper.rgb * k;
    if (u.bottom.w > 0.5) {
        let m = clamp(1.0 - ls, 0.0, 1.0);
        albedo = albedo * vec3<f32>(1.0 + 0.10 * m, 1.0, 1.0 - 0.20 * m);
    }
    return dot(albedo * light_rgb(px) * lp, CHROME_LUMA);
}

// How many times the paper's tone `c` is (the sidebar, the tab bar, a pill), 0 for any other
// colour: only these grounds carry the picture and darken in the shadow, never a mark or ink.
fn paper_factor(c: vec3<f32>) -> f32 {
    let f = luminance(c) / max(luminance(u.paper.rgb), 1e-5);
    let off = abs(c - f * u.paper.rgb);
    return select(0.0, f, f > 0.3 && f < 2.2 && max(off.r, max(off.g, off.b)) < 0.004);
}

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
    out.fl = inst.uv.xy;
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
    var shade = 1.0;
    if (in.misc.y > 1.5) {
        shade = chrome_shade(px);
        if (in.fl.y > 0.0) {
            colour = contrast_shift(colour, in.col.a, sheet_luminance(px), in.fl.y);
        }
    } else if (in.misc.y > 0.5) {
        // Lit chrome (the tab bar paper) is lit with dim 1.0: over an unfocused (dimmed) sheet
        // the bar stays at full light on purpose, it is window chrome, not pane content.
        let l = floored(lamp_light(px, 1.0) * vignette(px));
        // Night scheme (SPEC 2.2, D307): lit rectangles are lit by `L^2`; lit glyphs stay linear.
        // With a picture the sheet is lit linearly, and so are they.
        let night_rect = u.strike_n.w > 0.5 && in.misc.x < 0.5;
        let scene = u.scene.x > 0.5;
        var lb = l;
        if (night_rect && !scene) {
            lb = l * l;
        }
        var mm = lb;
        if (night_rect && in.fl.y > 0.0) {
            // Floored element (night marks, D296 follow-up): never darker than the contrast needs.
            mm = contrast_floor_light(lb, in.fl.x, in.col.rgb, in.fl.y);
        }
        let factor = select(0.0, paper_factor(in.col.rgb), in.misc.x < 0.5 && (scene || u.shade.y > 0.0));
        if (factor > 0.0) {
            let k = 1.0 - u.shade.y * shadow_share(l);
            if (scene) {
                colour = scene_calm(px, light_rgb(px) * lb, k) * factor;
            } else {
                colour = colour * light_rgb(px) * lb * k;
            }
        } else {
            colour = colour * light_rgb(px) * mm;
        }
    } else if (in.misc.x < 0.5 && in.fl.y > 0.0) {
        // Unlit rectangle with a contrast ratio (the lamp game's bullets): shown everywhere,
        // moved lighter or darker against the lit paper behind it. Glyphs carry atlas
        // coordinates in that slot, so only rectangles.
        colour = contrast_shift(colour, in.col.a, sheet_luminance(px), in.fl.y);
    }
    let a = in.col.a * cov * shade;
    return vec4<f32>(finish(colour, px) * a, a);
}
