// Pass B - post-process to the output (SPEC 5.6): paper albedo + procedural texture, washes,
// lamp field (SPEC 3.3), vignette, flicker, per-cell dark or emissive ink from the ink-state
// map (SPEC 3.5), desk, type-guide dots, final dim multiplier and dither (SPEC 3.2). One draw
// per window: every pane sheet is found per pixel in the pane table, the lamp is evaluated in
// window coordinates so its light crosses the dividers.
//
// `lamp_f` / `lamp_light` / `vignette` mirror `inkterm_render::model::lamp` exactly, and
// `emissive_for` mirrors `model::look::emissive_for`.

// One figure of the composite (FR-MARK-5): a region of the figure atlas drawn over the paper of one
// pane. Mirrors `stroke::FigBox` (64 B).
struct FigBox {
    dst: vec4<f32>,        // box origin x, y and size w, h in window device px
    src: vec4<f32>,        // atlas region origin x, y and size w, h in px (same size as dst)
    colour: vec4<f32>,     // linear rgb, alpha factor
    params: vec4<f32>,     // pane slot (-1 none), unused x3
};

struct Post {
    window: vec4<f32>,     // width px, height px, scale, time s
    hdr: vec4<f32>,        // pane count, paper edge px (darker edge on desk-facing sides), 1 / atlas size, image layers (bit 0 below the text, bit 1 above it)
    paper: vec4<f32>,      // albedo rgb (linear), texture amplitude scale
    desk: vec4<f32>,       // desk rgb (linear), vignette strength
    light_col: vec4<f32>,  // light colour rgb, lamp on (0/1)
    lamp1: vec4<f32>,      // ambient, brightness * flicker, rx px (bottom model: h px), ry px (bottom: unused)
    lamp2: vec4<f32>,      // half angle rad, edge rad, core radius px, band half-height px (fan); bottom model: cos(ha - edge) (2 = none), cos(ha + edge) (-2 = none)
    lamp3: vec4<f32>,      // spill, below_ratio, tail, crossfade mix
    pose_a: vec4<f32>,     // origin x, origin y, cursor row centre y, reading (0/1)
    pose_b: vec4<f32>,
    centre: vec4<f32>,     // window centre x, y, half width, half height
    glow: vec4<f32>,       // emissive luminance override (0 = default), soft lamp (0/1), soft reach band px, emissive allowed (0/1)
    fin: vec4<f32>,        // final dim multiplier, dither (0/1), encode sRGB (0/1), dots on (0/1)
    dots: vec4<f32>,       // dot 1 x, y, dot 2 x, y (px)
    amber: vec4<f32>,      // amber rgb, dot radius px
    strike_n: vec4<f32>,   // number of strike cells, sin tilt, cos tilt (bottom model beam axis), unused
    bottom: vec4<f32>,     // bottom model (0/1), light floor, vignette radius factor, paper tint (0/1)
    fixture: vec4<f32>,    // fixture centre x, y (px), font size px, drawn (0/1)
    fixture2: vec4<f32>,   // bottom padding top y, bottom y (px), desk visible (0/1), flicker multiplier
    clip: vec4<f32>,       // fixture glow clip: left x, right x (px), fixture deferred (1: drawn by `fs_fixture` above the falling glyphs, 0: here), unused
    fig: array<FigBox, 8>, // figures: 0 the wanderer, 1..7 the result marks (FR-MARK-5)
    fig_count: vec4<u32>,  // figures in use (entries 0 .. count), unused x3
    // Per pane, 6 vec4: sheet rect (x0, y0, x1, y1), grid (origin x, y, cell w, h), info (cols,
    // rows, ink-state map row offset, pane id), corner radii (tl, tr, br, bl px), desk-facing
    // sides (left, top, right, bottom as 0/1), extra (multiplier of the sheet's lamp term: 1 focused,
    // `lamp.unfocused_dim` otherwise; unused x3).
    panes: array<vec4<f32>, 96>,
    strikes: array<vec4<f32>, 32>, // col, row, density, pane id (SPEC 3.5 strike animation)
};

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

const READING_RADIUS_SCALE: f32 = 2.5;
const BOTTOM_READING_HEIGHT_SCALE: f32 = 2.5;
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

// Bottom model (SPEC 3.3.2), mirror of `LampField::bottom_f`: E * (spill + (1 - spill) * cone * P)
// with E = (1 + r^2 / h^2)^-1.5 the illuminance of a source at height h (lamp1.z), cone the
// angular edge (fixed penumbra angle: the linear width grows with the distance) and
// P = cos^2(phi / 2) the beam profile. Reading mode: E alone with 2.5 h.
fn lamp_f_bottom(pose: vec4<f32>, p: vec2<f32>) -> f32 {
    let w = p - pose.xy;
    let r2 = dot(w, w);
    var h = u.lamp1.z;
    if (pose.w > 0.5) {
        h = h * BOTTOM_READING_HEIGHT_SCALE;
    }
    let q = 1.0 + r2 / (h * h);
    let e = 1.0 / (q * sqrt(q));
    if (pose.w > 0.5) {
        return e;
    }
    // Not atan2: Metal's atan2(|x|, -0.0) on the fixture's own row came back negative.
    // Beam axis: "up" turned by the tilt.
    let axis = vec2<f32>(u.strike_n.y, -u.strike_n.z);
    var cos_p = 1.0;
    if (r2 > 1e-12) {
        cos_p = clamp(dot(w, axis) / sqrt(r2), -1.0, 1.0);
    }
    // Early-out like the CPU model: acos only inside the penumbra.
    var cone = 1.0;
    if (cos_p < u.lamp2.z) {
        cone = 0.0;
        if (cos_p > u.lamp2.w) {
            cone = 1.0 - smoothstep(u.lamp2.x - u.lamp2.y, u.lamp2.x + u.lamp2.y, acos(cos_p));
        }
    }
    let profile = 0.5 * (1.0 + cos_p);
    return e * (u.lamp3.x + (1.0 - u.lamp3.x) * cone * profile);
}

fn lamp_f(pose: vec4<f32>, p: vec2<f32>) -> f32 {
    if (u.bottom.x > 0.5) {
        return lamp_f_bottom(pose, p);
    }
    let w = p - pose.xy;
    var shape = 1.0;
    var rx = u.lamp1.z;
    var ry_up = u.lamp1.w;
    var ry_down = u.lamp1.w * u.lamp3.y;
    let soft = u.glow.y > 0.5;
    if (pose.w > 0.5) {
        rx = rx * READING_RADIUS_SCALE;
        ry_up = ry_up * READING_RADIUS_SCALE;
        ry_down = ry_up;
    } else {
        // Angle from "up" (fan model, no tilt). Not atan2: see lamp_f_bottom.
        let len = length(w);
        let theta = acos(clamp(-w.y / max(len, 1e-6), -1.0, 1.0));
        let cone = 1.0 - smoothstep(u.lamp2.x - u.lamp2.y, u.lamp2.x + u.lamp2.y, theta);
        var core = 0.0;
        if (u.lamp2.z > 0.0 && (cone < 1.0 || soft)) {
            let q = len / u.lamp2.z;
            core = exp(-(q * q));
        }
        var band = 0.0;
        if (u.lamp2.w > 0.0 && (cone < 1.0 || soft)) {
            let q = (p.y - pose.z) / u.lamp2.w;
            band = exp(-(q * q));
        }
        if (soft) {
            // Smooth union (D55): no kink where two terms cross.
            shape = 1.0 - (1.0 - cone) * (1.0 - core) * (1.0 - band);
        } else {
            shape = max(cone, max(core, band));
        }
    }
    var ry = ry_down;
    if (soft) {
        // Reach blends from above to below over +-band (D55): no horizon ledge.
        ry = mix(ry_up, ry_down, smoothstep(-u.glow.z, u.glow.z, w.y));
    } else if (w.y < 0.0) {
        ry = ry_up;
    }
    let uu = vec2<f32>(w.x / rx, w.y / ry);
    let d2 = dot(uu, uu);
    let gauss = exp(-2.0 * d2);
    let rational = 1.0 / (1.0 + 4.0 * d2);
    let radial = mix(gauss, rational, u.lamp3.z);
    return radial * (u.lamp3.x + (1.0 - u.lamp3.x) * shape);
}

// `k` multiplies the lamp term only (unfocused panes: `lamp.unfocused_dim`); ambient stays.
fn lamp_light(p: vec2<f32>, k: f32) -> f32 {
    if (u.light_col.w < 0.5) {
        return 1.0;
    }
    var f = lamp_f(u.pose_a, p);
    if (u.lamp3.w > 0.0) {
        f = mix(f, lamp_f(u.pose_b, p), u.lamp3.w);
    }
    return u.lamp1.x + u.lamp1.y * k * f;
}

fn vignette(p: vec2<f32>) -> f32 {
    let q = (p - u.centre.xy) / u.centre.zw;
    return 1.0 - u.desk.w * smoothstep(0.55, 1.15, length(q) * u.bottom.z);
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

fn pill_sdf(p: vec2<f32>, c: vec2<f32>, half_w: f32, r: f32) -> f32 {
    let q = vec2<f32>(max(abs(p.x - c.x) - (half_w - r), 0.0), p.y - c.y);
    return length(q) - r;
}

// Fixture colours (linear): body #1B1411.
const FIXTURE_BODY: vec3<f32> = vec3<f32>(0.010960094, 0.0069954102, 0.0056053917);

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
    var lit = u.light_col.rgb * light;

    // Desk.
    var colour = u.desk.rgb * lit;
    if (u.bottom.x > 0.5) {
        // Bottom model: dark desk with a faint spill of the lit paper and a contact shadow
        // around the sheet (SPEC 3.3.2).
        let dist = max(sdf, 0.0);
        let shadow = 1.0 - 0.55 * exp(-dist / (7.0 * u.window.z));
        colour = (u.desk.rgb + 0.045 * light * u.paper.rgb * u.light_col.rgb) * shadow;
    }

    if (pane >= 0) {
        let rect = u.panes[pane * 6];
        let grid = u.panes[pane * 6 + 1];
        let info = u.panes[pane * 6 + 2];
        let ls = floored(light_s);
        // Night scheme (SPEC 2.1, D307): paper, washes and lit chrome are lit by L^2, ink, images
        // and the fall stay linear (`lit`).
        let night = u.strike_n.w > 0.5;
        let lp = select(ls, ls * ls, night);
        let lit_p = u.light_col.rgb * lp;
        lit = u.light_col.rgb * ls;
        let q = (px - rect.xy) / u.window.z;
        var albedo = u.paper.rgb * (1.0 + paper_texture(q));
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
            let k_img = select(1.0, 1.0 / max(ls, 1e-3), night);
            let im = textureLoad(img_tex, ip, 0);
            albedo = albedo * (1.0 - im.a) + im.rgb * tint * k_img;
        }
        let wash = textureLoad(wash_tex, ip, 0);
        if (night) {
            // Night washes composite over the dark paper (SPEC 2.3, D309); a multiply cannot
            // lighten it.
            albedo = albedo * (1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb;
        } else {
            albedo = albedo * ((1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb);
        }
        var paper = albedo * lit_p;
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
                paper = paper * (1.0 - t.a * f.colour.a) + f.colour.rgb * t.rgb * f.colour.a;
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
        let body = pill_sdf(px, c, fs, fs / 3.0);
        colour = mix(colour, FIXTURE_BODY, clamp(0.5 - body, 0.0, 1.0));
        let r = 0.113 * fs;
        let d = min(length(px - (c - vec2<f32>(0.333 * fs, 0.0))), length(px - (c + vec2<f32>(0.333 * fs, 0.0))));
        if (px.y >= u.fixture2.x && px.y <= u.fixture2.y && px.x >= u.clip.x && px.x <= u.clip.y) {
            // CSS box-shadow of the dot, blur radius 0.4 fs (Gaussian sigma = half of it) at
            // 90% opacity: the blurred disc of radius r peaks at 1 - exp(-r^2 / 2 sigma^2).
            let sigma = 0.2 * fs;
            let k = 2.0 * sigma * sigma;
            let glow = 0.9 * (1.0 - exp(-(r * r) / k)) * exp(-(d * d) / k) * u.fixture2.w;
            colour = mix(colour, u.amber.rgb, clamp(glow, 0.0, 1.0));
        }
        colour = mix(colour, u.amber.rgb, clamp(r + 0.5 - d, 0.0, 1.0));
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
    let body = pill_sdf(px, c, fs, fs / 3.0);
    let r = 0.113 * fs;
    let d = min(length(px - (c - vec2<f32>(0.333 * fs, 0.0))), length(px - (c + vec2<f32>(0.333 * fs, 0.0))));
    var col = vec3<f32>(0.0);
    var a = 0.0;
    let cb = clamp(0.5 - body, 0.0, 1.0);
    col = FIXTURE_BODY * cb;
    a = cb;
    if (px.y >= u.fixture2.x && px.y <= u.fixture2.y && px.x >= u.clip.x && px.x <= u.clip.y) {
        let sigma = 0.2 * fs;
        let k = 2.0 * sigma * sigma;
        let glow = clamp(0.9 * (1.0 - exp(-(r * r) / k)) * exp(-(d * d) / k) * u.fixture2.w, 0.0, 1.0);
        col = u.amber.rgb * glow + col * (1.0 - glow);
        a = glow + a * (1.0 - glow);
    }
    let core = clamp(r + 0.5 - d, 0.0, 1.0);
    col = u.amber.rgb * core + col * (1.0 - core);
    a = core + a * (1.0 - core);
    if (a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(finish(col / a, px) * a, a);
}
