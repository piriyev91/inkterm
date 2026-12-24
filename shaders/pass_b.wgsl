// Pass B - post-process to the output (SPEC 5.6): paper albedo + procedural texture, washes,
// lamp field (SPEC 3.3), vignette, flicker, per-cell dark or emissive ink from the ink-state
// map (SPEC 3.5), desk, type-guide dots, final dim multiplier and dither (SPEC 3.2). One draw
// per window: every pane sheet is found per pixel in the pane table, the lamp is evaluated in
// window coordinates so its light crosses the dividers.
//
// `lamp_f` / `lamp_light` / `vignette` (shaders/lamp_common.wgsl, prepended) mirror
// `inkterm_render::model::lamp` exactly, and `emissive_for` mirrors `model::look::emissive_for`.

@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var wash_tex: texture_2d<f32>;
@group(0) @binding(2) var ink_tex: texture_2d<f32>;
@group(0) @binding(3) var ink_state: texture_2d<f32>;
// Image layers (premultiplied linear): below the text (z < 0) and above it (z >= 0); a 1 x 1
// stand-in while the matching bit of hdr.w is 0.
@group(0) @binding(4) var img_tex: texture_2d<f32>;
@group(0) @binding(5) var img_above_tex: texture_2d<f32>;
// Figure atlas (FR-MARK-5, FR-WAN-6): premultiplied white coverage, one region per figure, read only
// inside the `dst` of a `FigBox` of the pane's own slot; a 1 x 1 transparent stand-in while no
// figure runs. No sampler.
@group(0) @binding(6) var figure_tex: texture_2d<f32>;

// The theme's picture (docs/specs/ready-themes.md FR-RT-7): layer 0 is lit by the lamp, layer 1
// shines by itself. The soft one is its small blurred copy, drawn behind text. Stand-ins while
// `scene.x` is 0.
@group(0) @binding(7) var scene_tex: texture_2d_array<f32>;
@group(0) @binding(8) var soft_tex: texture_2d_array<f32>;
@group(0) @binding(9) var scene_sampler: sampler;
// Where the text is, one texel per cell, stacked like `ink_state` (`Content::text_mask`).
@group(0) @binding(10) var text_mask: texture_2d<f32>;

const EMISSIVE_HUE_SHIFT: f32 = 0.5;
const EMISSIVE_MIN_Y: f32 = 0.45;
const WASH_STRENGTH: f32 = 0.55;
const EDGE_DARKEN: f32 = 0.85;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    // One triangle covering the target.
    let x = f32((vi << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(vi & 2u) * 2.0 - 1.0;
    var out: VsOut;
    out.pos = vec4<f32>(x, y, 0.0, 1.0);
    return out;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn to_oklab(c: vec3<f32>) -> vec3<f32> {
    let l = 0.41222147 * c.r + 0.53633255 * c.g + 0.05144599 * c.b;
    let m = 0.2119035 * c.r + 0.6806995 * c.g + 0.10739696 * c.b;
    let s = 0.08830246 * c.r + 0.28171885 * c.g + 0.6299787 * c.b;
    let lms = pow(max(vec3<f32>(l, m, s), vec3<f32>(0.0)), vec3<f32>(1.0 / 3.0));
    return vec3<f32>(
        0.21045426 * lms.x + 0.7936178 * lms.y - 0.004072047 * lms.z,
        1.9779985 * lms.x - 2.4285922 * lms.y + 0.4505937 * lms.z,
        0.025904037 * lms.x + 0.78277177 * lms.y - 0.80867577 * lms.z);
}

fn from_oklab(lab: vec3<f32>) -> vec3<f32> {
    let l = lab.x + 0.39633778 * lab.y + 0.21580376 * lab.z;
    let m = lab.x - 0.105561346 * lab.y - 0.06385417 * lab.z;
    let s = lab.x - 0.08948418 * lab.y - 1.2914855 * lab.z;
    let lms = vec3<f32>(l * l * l, m * m * m, s * s * s);
    return clamp(vec3<f32>(
        4.0767417 * lms.x - 3.3077116 * lms.y + 0.23096994 * lms.z,
        -1.268438 * lms.x + 2.6097574 * lms.y - 0.34131938 * lms.z,
        -0.0041960863 * lms.x - 0.7034186 * lms.y + 1.7076147 * lms.z), vec3<f32>(0.0), vec3<f32>(1.0));
}

// Linear value of sRGB #CDB9A6.
const CREAM: vec3<f32> = vec3<f32>(0.6104956, 0.4851499, 0.3813261);

fn emissive_for(ink: vec3<f32>) -> vec3<f32> {
    let cream = to_oklab(CREAM);
    let il = to_oklab(ink);
    var lab = vec3<f32>(cream.x, cream.y + EMISSIVE_HUE_SHIFT * il.y, cream.z + EMISSIVE_HUE_SHIFT * il.z);
    if (u.glow.x > 0.0) {
        // Explicit luminance: bisection on OKLab L (model::look::emissive_for_y).
        var lo = 0.0;
        var hi = 1.0;
        for (var i = 0u; i < 20u; i++) {
            let mid = 0.5 * (lo + hi);
            if (luminance(from_oklab(vec3<f32>(mid, lab.y, lab.z))) < u.glow.x) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return from_oklab(vec3<f32>(hi, lab.y, lab.z));
    }
    var rgb = from_oklab(lab);
    for (var i = 0; i < 8; i++) {
        if (luminance(rgb) >= EMISSIVE_MIN_Y) {
            break;
        }
        lab.x += 0.02;
        rgb = from_oklab(lab);
    }
    return rgb;
}

// Relative luminance below which a lighter colour gives more contrast than a darker one.
// Mirrors `inkterm_render::chrome::CONTRAST_KNEE`.
const CONTRAST_KNEE: f32 = 0.1791288;
// Contrast of a selected cell against the paper around it (D338).
const SELECTION_CONTRAST: f32 = 1.5;
// Red a selection span adds to the wash layer (D338); mirrors `content::SELECTION_MARK`.
const SELECTION_MARK: f32 = -2.0;

// The adaptive colour of the rain and the selection (D338): `c` seen at opacity `a_in` over a
// background of luminance `bg` keeps its hue and moves lighter on a background darker than the
// knee (scaled up until a channel is full, then towards white), darker on a lighter one
// (scaled down), by the least that gives `ratio`. A colour that has the ratio is unchanged.
// Mirrors `inkterm_render::chrome::contrast_shift`; the chrome layer (appended) uses it too.
fn contrast_shift(c: vec3<f32>, a_in: f32, bg: f32, ratio: f32) -> vec3<f32> {
    let y = luminance(c);
    let a = clamp(a_in, 0.5, 1.0);
    let seen = a * y + (1.0 - a) * bg;
    if (max(seen, bg) + 0.05 >= ratio * (min(seen, bg) + 0.05)) {
        return c;
    }
    if (bg < CONTRAST_KNEE) {
        let goal = min(ratio * (bg + 0.05) - 0.05, 1.0);
        let need = min((goal - (1.0 - a) * bg) / a, 1.0);
        let top = max(max(c.r, c.g), max(c.b, 1e-4));
        let full = c / top;
        let y_full = y / top;
        if (need <= y_full) {
            return c * (need / max(y, 1e-4));
        }
        let t = clamp((need - y_full) / max(1.0 - y_full, 1e-4), 0.0, 1.0);
        return mix(full, vec3<f32>(1.0), t);
    }
    let goal = max((bg + 0.05) / ratio - 0.05, 0.0);
    let need = max((goal - (1.0 - a) * bg) / a, 0.0);
    return c * min(need / max(y, 1e-4), 1.0);
}

// A selected cell (D338): the highlighter mixed into `albedo` (the cell with its washes) like
// a wash (multiplied in by day, over the dark paper at night; no mix while the rows draw the
// selection in reverse video), lit by `lit_p`, then moved lighter or darker (hue kept) until
// it has `SELECTION_CONTRAST` against the plain paper there (`plain`, no washes).
fn selected_paper(albedo: vec3<f32>, plain: vec3<f32>, lit_p: vec3<f32>, night: bool) -> vec3<f32> {
    let k = u.sel.w;
    var hl = albedo * ((1.0 - k) + k * u.sel.rgb);
    if (night) {
        hl = albedo * (1.0 - k) + k * u.sel.rgb;
    }
    return contrast_shift(hl * lit_p, 1.0, luminance(plain * lit_p), SELECTION_CONTRAST);
}

// Soft light floor of the bottom model on sheets: (L^8 + floor^8)^(1/8) (SPEC 3.3.2 with exponent 8).
fn floored(l: f32) -> f32 {
    let f = u.bottom.y;
    if (f <= 0.0) {
        return l;
    }
    let l2 = l * l;
    let f2 = f * f;
    let l4 = l2 * l2;
    let f4 = f2 * f2;
    return sqrt(sqrt(sqrt(l4 * l4 + f4 * f4)));
}

// Share of the shadow at light `ls`: 1 where the lamp does not reach, 0 in its light.
fn shadow_share(ls: f32) -> f32 {
    return 1.0 - smoothstep(u.shade.z, u.shade.w, ls);
}

// The picture's two layers under the light `lit`, darkened by `k`, over the flat paper by the
// picture's strength.
fn scene_sum(lit_layer: vec3<f32>, glow: vec3<f32>, lit: vec3<f32>, k: f32) -> vec3<f32> {
    return (mix(u.paper.rgb, lit_layer, u.scene.y) * lit + glow * u.scene.y) * k;
}

fn scene_uv(px: vec2<f32>) -> vec2<f32> {
    return px * u.scene_uv.xy + u.scene_uv.zw;
}

fn scene_sharp(px: vec2<f32>, lit: vec3<f32>, k: f32) -> vec3<f32> {
    let uv = scene_uv(px);
    return scene_sum(textureSampleLevel(scene_tex, scene_sampler, uv, 0, 0.0).rgb,
        textureSampleLevel(scene_tex, scene_sampler, uv, 1, 0.0).rgb, lit, k);
}

// The picture behind text: soft, and never brighter (dark theme) or darker (light theme) than
// the flat paper there, so the inks' contrast on the flat paper holds (FR-RT-9).
fn scene_calm(px: vec2<f32>, lit: vec3<f32>, k: f32) -> vec3<f32> {
    let uv = scene_uv(px);
    let a = textureSampleLevel(soft_tex, scene_sampler, uv, 0, 0.0).rgb;
    let glow = textureSampleLevel(soft_tex, scene_sampler, uv, 1, 0.0).rgb;
    // No brighter than the output can show, so the luminance is the one seen.
    var s = min((a * lit + glow) * k, vec3<f32>(1.0));
    let flat_paper = u.paper.rgb * lit * k;
    let c = luminance(flat_paper);
    let y = luminance(s);
    let knee = 0.6 * c;
    if (u.strike_n.w < 0.5) {
        s = mix(s, vec3<f32>(1.0), clamp((c - y) / max(1.0 - y, 1e-4), 0.0, 1.0));
    } else if (y > knee) {
        let room = max(0.4 * c, 1e-6);
        let to = knee + room * (1.0 - exp(-(y - knee) / room));
        // The more a colour is dimmed the more it takes the paper's: dim yellow reads as olive.
        s = mix(flat_paper * (to / max(c, 1e-6)), s * (to / y), 0.45 + 0.55 * to / y);
    }
    return mix(flat_paper, s, u.scene.y);
}

fn mask_texel(cell: vec2<f32>, info: vec4<f32>) -> f32 {
    let c = clamp(cell, vec2<f32>(0.0), info.xy - 1.0);
    return textureLoad(text_mask, vec2<i32>(i32(c.x), i32(c.y + info.z)), 0).r;
}

// How much of the calm background the text at `px` needs: 1 on and beside it, 0 far from it.
fn text_near(px: vec2<f32>, grid: vec4<f32>, info: vec4<f32>) -> f32 {
    let g = (px - grid.xy) / grid.zw - 0.5;
    let at = clamp(g, vec2<f32>(0.0), info.xy - 1.0);
    let i = floor(at);
    let f = at - i;
    let m = mix(
        mix(mask_texel(i, info), mask_texel(i + vec2<f32>(1.0, 0.0), info), f.x),
        mix(mask_texel(i + vec2<f32>(0.0, 1.0), info), mask_texel(i + vec2<f32>(1.0, 1.0), info), f.x),
        f.y);
    // Outside the grid the edge cells' value fades within three cells.
    let away = max(abs(g - at) - 0.5, vec2<f32>(0.0));
    return clamp(m / 0.68, 0.0, 1.0) * clamp(1.0 - max(away.x / 3.0, away.y / 1.5), 0.0, 1.0);
}

fn pill_sdf(p: vec2<f32>, c: vec2<f32>, half_w: f32, r: f32) -> f32 {
    let q = vec2<f32>(max(abs(p.x - c.x) - (half_w - r), 0.0), p.y - c.y);
    return length(q) - r;
}

// The pixel in the fixture's own frame: turned back about its centre while the lamp leans.
fn fixture_px(px: vec2<f32>) -> vec2<f32> {
    if (u.clip.w == 0.0) {
        return px;
    }
    let c = u.fixture.xy;
    let s = sin(u.clip.w);
    let k = cos(u.clip.w);
    let d = px - c;
    return c + vec2<f32>(d.x * k + d.y * s, d.y * k - d.x * s);
}

// Fixture colours (linear): body #1B1411.
const FIXTURE_BODY: vec3<f32> = vec3<f32>(0.010960094, 0.0069954102, 0.0056053917);

fn fixture_body() -> vec3<f32> {
    if (u.body.w > 0.5) {
        return u.body.rgb;
    }
    return FIXTURE_BODY;
}

// The colour of the fixture's dot nearest to `fp`: a lamp with two lights shows both.
fn dot_rgb(fp: vec2<f32>) -> vec3<f32> {
    if (u.body.w > 1.5 && fp.x > u.fixture.x) {
        return u.right.rgb;
    }
    return u.amber.rgb;
}

// Effects of the ready-made themes; `model::ready::Effect`.
const EFFECT_GRID: f32 = 1.0;
const EFFECT_SCAN: f32 = 2.0;
const EFFECT_STARS: f32 = 3.0;
const EFFECT_DOTS: f32 = 4.0;
// Linear value of #16161A, the halftone's ink.
const DOT_INK: vec3<f32> = vec3<f32>(0.0080232, 0.0080232, 0.0103298);
const DOT_PITCH_PT: f32 = 5.0;
const DOT_ALPHA: f32 = 0.24;
// Linear value of #BEDCFF.
const GRID_LINE: vec3<f32> = vec3<f32>(0.5149177, 0.7156935, 1.0);
const SCAN_PT: f32 = 3.0;
const SCAN_DARKEN: f32 = 0.65;
const STAR_CELL_PT: f32 = 30.0;

// Strength of the drafting grid at `q` (points in the sheet): a 1 pt line every 20 pt, a
// stronger one every 100 pt.
fn grid_line(q: vec2<f32>) -> f32 {
    let small = q - 20.0 * floor(q / 20.0);
    let large = q - 100.0 * floor(q / 100.0);
    if (min(large.x, large.y) < 1.0) {
        return 0.07;
    }
    return select(0.0, 0.028, min(small.x, small.y) < 1.0);
}

// Light of the star at `q` (points in the sheet at `origin`), black where there is none. One star
// in about half of the cells; none within a character of any ink, so a star never reads as a dot.
fn star(q: vec2<f32>, origin: vec2<f32>, cell: vec2<f32>) -> vec3<f32> {
    let id = floor(q / STAR_CELL_PT);
    let v = hash2(id + vec2<f32>(11.0, 53.0));
    if (v < 0.5) {
        return vec3<f32>(0.0);
    }
    let at = vec2<f32>(hash2(id + vec2<f32>(201.0, 7.0)), hash2(id + vec2<f32>(5.0, 307.0)));
    let c = (id + 0.1 + 0.8 * at) * STAR_CELL_PT;
    let b = 2.0 * v - 1.0;
    let r = 0.45 + 0.75 * b * b;
    let cov = clamp((r - length(q - c)) * u.window.z + 0.5, 0.0, 1.0);
    if (cov <= 0.0) {
        return vec3<f32>(0.0);
    }
    let centre = origin + c * u.window.z;
    for (var j = -4; j <= 4; j++) {
        for (var i = -10; i <= 10; i++) {
            let p = centre + vec2<f32>(f32(i) * cell.x, f32(j) * cell.y) * 0.125;
            if (textureLoad(ink_tex, vec2<i32>(max(p, vec2<f32>(0.0))), 0).a > 0.0) {
                return vec3<f32>(0.0);
            }
        }
    }
    let warm = hash2(id + vec2<f32>(77.0, 19.0)) > 0.75;
    let col = select(vec3<f32>(0.79, 0.81, 1.0), vec3<f32>(1.0, 0.81, 0.53), warm);
    return col * cov * (0.12 + 0.88 * b * b);
}

fn hash2(p: vec2<f32>) -> f32 {
    var x = u32(i32(p.x) & 0xFFFF) * 73856093u ^ u32(i32(p.y) & 0xFFFF) * 19349663u;
    x = x * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x & 0xFFFFFFu) / 16777215.0;
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let k = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, k.x), mix(c, d, k.x), k.y) * 2.0 - 1.0;
}

// Paper texture in points, anchored to the sheet: 4-octave fBm stretched 3:1 horizontally
// (+-2.5% luminance) plus fine grain (+-1%), both scaled by `paper.texture`.
fn paper_texture(q: vec2<f32>) -> f32 {
    var p = vec2<f32>(q.x / 3.0, q.y) / 7.0;
    var amp = 0.5;
    var sum = 0.0;
    var norm = 0.0;
    for (var i = 0; i < 4; i++) {
        sum += amp * vnoise(p + vec2<f32>(f32(i) * 17.3, f32(i) * 5.1));
        norm += amp;
        amp *= 0.5;
        p *= 2.03;
    }
    let fibre = sum / norm * 0.025 * 1.6;
    let grain = vnoise(q / 0.6 + vec2<f32>(91.0, 37.0)) * 0.010;
    return (clamp(fibre, -0.025, 0.025) + grain) * u.paper.w;
}

fn rounded_rect_sdf(p: vec2<f32>, r: vec4<f32>, radius: f32) -> f32 {
    let c = (r.xy + r.zw) * 0.5;
    let half = (r.zw - r.xy) * 0.5;
    let q = abs(p - c) - half + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// Rounded rectangle with one radius per corner (tl, tr, br, bl).
fn rounded_rect_sdf4(p: vec2<f32>, r: vec4<f32>, radii: vec4<f32>) -> f32 {
    let c = (r.xy + r.zw) * 0.5;
    let half = (r.zw - r.xy) * 0.5;
    var radius = radii.x;
    if (p.x > c.x) {
        radius = select(radii.y, radii.z, p.y > c.y);
    } else {
        radius = select(radii.x, radii.w, p.y > c.y);
    }
    let q = abs(p - c) - half + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, x <= vec3<f32>(0.0031308));
}

// Final dim multiplier, sRGB encoding and (when `dither_on`) dither.
fn finish_with(colour_in: vec3<f32>, px: vec2<f32>, dither_on: bool) -> vec3<f32> {
    let colour = colour_in * u.fin.x;
    if (u.fin.z > 0.5) {
        var s = linear_to_srgb(colour);
        if (dither_on) {
            // Interleaved gradient noise: +-0.5 LSB ordered dither.
            let n = fract(52.9829189 * fract(0.06711056 * px.x + 0.00583715 * px.y)) - 0.5;
            s = s + vec3<f32>(n / 255.0);
        }
        return s;
    }
    return colour;
}

// Final dim multiplier, sRGB encoding and the window's dither setting.
fn finish(colour_in: vec3<f32>, px: vec2<f32>) -> vec3<f32> {
    return finish_with(colour_in, px, u.fin.y > 0.5);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.pos.xy;
    let ip = vec2<i32>(px);
    // The sheet under this pixel: the pane with the largest coverage; `sdf` is the distance
    // to the nearest sheet (desk shadow).
    let pane_n = i32(u.hdr.x);
    var pane = -1;
    var sheet_cov = 0.0;
    var sdf = 1.0e9;
    for (var i = 0; i < pane_n; i++) {
        let s = rounded_rect_sdf4(px, u.panes[i * 6], u.panes[i * 6 + 3]);
        sdf = min(sdf, s);
        let c = clamp(0.5 - s, 0.0, 1.0);
        if (c > sheet_cov) {
            sheet_cov = c;
            pane = i;
        }
    }

    // Light: the desk sees the full lamp, an unfocused sheet its lamp term times `unfocused_dim`
    // (ambient untouched, so the contrast floors hold).
    let vig = vignette(px);
    var pane_dim = 1.0;
    if (pane >= 0) {
        pane_dim = u.panes[pane * 6 + 5].x;
    }
    let light_s = lamp_light(px, pane_dim) * vig;
    var light = light_s;
    if (pane >= 0 && sheet_cov < 1.0 && pane_dim != 1.0) {
        light = lamp_light(px, 1.0) * vig;
    }
    let light_c = light_rgb(px);
    var lit = light_c * light;

    // Desk.
    var colour = u.desk.rgb * lit;
    if (u.bottom.x > 0.5) {
        // Bottom model: dark desk with a faint spill of the lit paper and a contact shadow
        // around the sheet (SPEC 3.3.2).
        let dist = max(sdf, 0.0);
        let shadow = 1.0 - 0.55 * exp(-dist / (7.0 * u.window.z));
        colour = (u.desk.rgb + 0.045 * light * u.paper.rgb * light_c) * shadow;
    }

    if (pane >= 0) {
        let rect = u.panes[pane * 6];
        let grid = u.panes[pane * 6 + 1];
        let info = u.panes[pane * 6 + 2];
        let ls = floored(light_s);
        // Night scheme (SPEC 2.1, D307): paper, washes and lit chrome are lit by L^2, ink, images
        // and the fall stay linear (`lit`).
        let night = u.strike_n.w > 0.5;
        // A picture is lit linearly, like ink.
        let scene = u.scene.x > 0.5;
        let lp = select(ls, ls * ls, night && !scene);
        let lit_p = light_c * lp;
        lit = light_c * ls;
        let q = (px - rect.xy) / u.window.z;
        let k_shade = 1.0 - u.shade.x * shadow_share(ls);
        let texture = 1.0 + paper_texture(q);
        var near = 0.0;
        if (scene || u.right.w == EFFECT_DOTS) {
            near = text_near(px, grid, info);
        }
        var albedo = u.paper.rgb * texture * k_shade;
        if (scene) {
            var seen = scene_sharp(px, lit_p, k_shade);
            let calm = near * u.scene.z;
            if (calm > 0.0) {
                seen = mix(seen, scene_calm(px, lit_p, k_shade), calm);
            }
            albedo = seen * texture / max(lit_p, vec3<f32>(1e-3));
        }
        if (u.hdr.y > 0.0) {
            // Darker 1 px edge only on the sides that face desk: the others are pushed away.
            let e = u.panes[pane * 6 + 4];
            let ext = vec4<f32>(
                rect.x - (1.0 - e.x) * 1.0e4,
                rect.y - (1.0 - e.y) * 1.0e4,
                rect.z + (1.0 - e.z) * 1.0e4,
                rect.w + (1.0 - e.w) * 1.0e4);
            if (rounded_rect_sdf4(px, ext, u.panes[pane * 6 + 3]) > -u.hdr.y) {
                albedo = albedo * EDGE_DARKEN;
            }
        }
        if (u.right.w == EFFECT_GRID) {
            albedo = mix(albedo, GRID_LINE, grid_line(q) * u.scene.w);
        }
        if (u.right.w == EFFECT_DOTS) {
            // Halftone: the darker the paper, the larger the dots; none beside a letter.
            let row = floor(q.y / DOT_PITCH_PT);
            let x = q.x / DOT_PITCH_PT + 0.5 * (row - 2.0 * floor(row / 2.0));
            let d = length(vec2<f32>(fract(x), fract(q.y / DOT_PITCH_PT)) - 0.5) * DOT_PITCH_PT;
            let dark = 1.0 - smoothstep(u.bottom.y - 0.02, u.bottom.y + 0.13, ls);
            let r = 1.5 * dark * (1.0 - near) * u.scene.w;
            if (r > 0.05 && u.light_col.w > 0.5) {
                albedo = mix(albedo, DOT_INK, DOT_ALPHA * clamp((r - d) * u.window.z + 0.5, 0.0, 1.0));
            }
        }
        var tint = vec3<f32>(1.0);
        if (u.bottom.w > 0.5) {
            // Dim-paper warm tint, paper only (SPEC 3.3.2): paper and images, not ink.
            let m = clamp(1.0 - ls, 0.0, 1.0);
            tint = vec3<f32>(1.0 + 0.10 * m, 1.0, 1.0 - 0.20 * m);
            albedo = albedo * tint;
        }
        let layers = u32(u.hdr.w + 0.5);
        if ((layers & 1u) != 0u) {
            // Images replace the paper albedo (FR-IMG-4), so washes (selection, search) and
            // the lamp act on them like on paper: source * lit(p) incl. the tint.
            // Night: divided by `ls` so that the `L^2` paper term leaves it lit by `L`, like ink.
            let k_img = select(1.0, 1.0 / max(ls, 1e-3), night && !scene);
            let im = textureLoad(img_tex, ip, 0);
            albedo = albedo * (1.0 - im.a) + im.rgb * tint * k_img;
        }
        let plain = albedo;
        var wash = textureLoad(wash_tex, ip, 0);
        // The selection mark (D338): taken off again; the highlighter is drawn below.
        let selected = wash.r < -0.5;
        if (selected) {
            wash.r = wash.r - SELECTION_MARK;
        }
        if (night) {
            // Night washes composite over the dark paper (SPEC 2.3, D309); a multiply cannot
            // lighten it.
            albedo = albedo * (1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb;
        } else {
            albedo = albedo * ((1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb);
        }
        var paper = albedo * lit_p;
        if (selected) {
            paper = selected_paper(albedo, plain, lit_p, night);
        }
        if (u.right.w == EFFECT_STARS && u.light_col.w > 0.5) {
            paper += star(q, rect.xy, grid.zw) * (1.0 - smoothstep(u.bottom.y + 0.04, u.bottom.y + 0.25, ls)) * u.scene.w;
        }
        // Figures (the wanderer, the result marks): unlit, above the paper and below the ink, in
        // index order. The atlas texel is premultiplied; the colour and the fade come from the box.
        for (var i = 0u; i < u.fig_count.x; i++) {
            let f = u.fig[i];
            if (i32(f.params.x) != pane) {
                continue;
            }
            let q = ip - vec2<i32>(i32(f.dst.x), i32(f.dst.y));
            if (q.x >= 0 && q.y >= 0 && q.x < i32(f.dst.z) && q.y < i32(f.dst.w)) {
                let t = textureLoad(figure_tex, vec2<i32>(i32(f.src.x), i32(f.src.y)) + q, 0);
                var alpha = f.colour.a;
                if (f.params.z > f.params.y) {
                    alpha *= clamp((f.params.z - px.x) / (f.params.z - f.params.y), 0.0, 1.0);
                }
                paper = paper * (1.0 - t.a * alpha) + f.colour.rgb * t.rgb * alpha;
            }
        }

        var ink = textureLoad(ink_tex, ip, 0);
        if (ink.a > 0.0) {
            let col = clamp(floor((px.x - grid.x) / grid.z), 0.0, info.x - 1.0);
            let row = clamp(floor((px.y - grid.y) / grid.w), 0.0, info.y - 1.0);
            // Strike animation: freshly printed cells fade their density in.
            var k = 1.0;
            let n = i32(u.strike_n.x);
            for (var i = 0; i < n; i++) {
                let s = u.strikes[i];
                if (s.x == col && s.y == row && s.w == info.w) {
                    k = s.z;
                }
            }
            ink = ink * k;
            let state = textureLoad(ink_state, vec2<i32>(i32(col), i32(row + info.z)), 0).r;
            if (state > 0.5 && u.glow.w > 0.5) {
                let ink_colour = ink.rgb / max(ink.a, 1e-4);
                paper = paper * (1.0 - ink.a) + emissive_for(ink_colour) * ink.a;
            } else {
                paper = paper * (1.0 - ink.a) + ink.rgb * lit;
            }
        }
        if ((layers & 2u) != 0u) {
            // Kitty z >= 0: above the text, lit like paper, no ink perturbation.
            let im = textureLoad(img_above_tex, ip, 0);
            paper = paper * (1.0 - im.a) + im.rgb * lit * tint;
        }
        if (u.right.w == EFFECT_SCAN && q.y - SCAN_PT * floor(q.y / SCAN_PT) < 1.0) {
            paper = paper * SCAN_DARKEN;
        }
        colour = mix(colour, paper, sheet_cov);
    }

    // Type-guide dots: small emissive amber lights with a soft halo.
    if (u.fin.w > 0.5) {
        let r = u.amber.w;
        let d1 = length(px - u.dots.xy);
        let d2 = length(px - u.dots.zw);
        let d = min(d1, d2);
        let core = clamp(r + 0.5 - d, 0.0, 1.0);
        let halo = 0.10 * exp(-(d * d) / (4.0 * r * r));
        colour = mix(colour, u.amber.rgb, core) + u.amber.rgb * halo * (1.0 - core);
    }

    // Bottom-model fixture (SPEC 3.3.3): flat dark pill, two emissive amber dots with a
    // glow clipped to the bottom padding.
    if (u.fixture.w > 0.5 && u.clip.z < 0.5) {
        let fs = u.fixture.z;
        let c = u.fixture.xy;
        let fp = fixture_px(px);
        let body = pill_sdf(fp, c, fs, fs / 3.0);
        colour = mix(colour, fixture_body(), clamp(0.5 - body, 0.0, 1.0));
        let r = 0.113 * fs;
        let d = min(length(fp - (c - vec2<f32>(0.333 * fs, 0.0))), length(fp - (c + vec2<f32>(0.333 * fs, 0.0))));
        if (px.y >= u.fixture2.x && px.y <= u.fixture2.y && px.x >= u.clip.x && px.x <= u.clip.y) {
            // CSS box-shadow of the dot, blur radius 0.4 fs (Gaussian sigma = half of it) at
            // 90% opacity: the blurred disc of radius r peaks at 1 - exp(-r^2 / 2 sigma^2).
            let sigma = 0.2 * fs;
            let k = 2.0 * sigma * sigma;
            let glow = 0.9 * (1.0 - exp(-(r * r) / k)) * exp(-(d * d) / k) * u.fixture2.w;
            colour = mix(colour, dot_rgb(fp), clamp(glow, 0.0, 1.0));
        }
        colour = mix(colour, dot_rgb(fp), clamp(r + 0.5 - d, 0.0, 1.0));
    }

    return vec4<f32>(finish(colour, px), 1.0);
}

// The fixture as its own layer (premultiplied, linear): used while letters fall, so they land
// behind it (the main pass skips it when `clip.z` is set). Same body, glow and dots as `fs_main`,
// composed as three overs: body, dot glow, dots.
@fragment
fn fs_fixture(in: VsOut) -> @location(0) vec4<f32> {
    if (u.fixture.w < 0.5 || u.clip.z < 0.5) {
        return vec4<f32>(0.0);
    }
    let px = in.pos.xy;
    let fs = u.fixture.z;
    let c = u.fixture.xy;
    let fp = fixture_px(px);
    let body = pill_sdf(fp, c, fs, fs / 3.0);
    let r = 0.113 * fs;
    let d = min(length(fp - (c - vec2<f32>(0.333 * fs, 0.0))), length(fp - (c + vec2<f32>(0.333 * fs, 0.0))));
    var col = vec3<f32>(0.0);
    var a = 0.0;
    let cb = clamp(0.5 - body, 0.0, 1.0);
    col = fixture_body() * cb;
    a = cb;
    if (px.y >= u.fixture2.x && px.y <= u.fixture2.y && px.x >= u.clip.x && px.x <= u.clip.y) {
        let sigma = 0.2 * fs;
        let k = 2.0 * sigma * sigma;
        let glow = clamp(0.9 * (1.0 - exp(-(r * r) / k)) * exp(-(d * d) / k) * u.fixture2.w, 0.0, 1.0);
        col = dot_rgb(fp) * glow + col * (1.0 - glow);
        a = glow + a * (1.0 - glow);
    }
    let core = clamp(r + 0.5 - d, 0.0, 1.0);
    col = dot_rgb(fp) * core + col * (1.0 - core);
    a = core + a * (1.0 - core);
    if (a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(finish(col / a, px) * a, a);
}
