// Pass B - post-process to the output (SPEC 5.6): paper albedo + procedural texture, washes,
// lamp field (SPEC 3.3), vignette, flicker, per-cell dark or emissive ink from the ink-state
// map (SPEC 3.5), desk, type-guide dots, final dim multiplier and dither (SPEC 3.2).
//
// `lamp_f` / `lamp_light` / `vignette` mirror `inkterm_render::model::lamp` exactly, and
// `emissive_for` mirrors `model::look::emissive_for`.

struct Post {
    window: vec4<f32>,     // width px, height px, scale, time s
    sheet: vec4<f32>,      // x0, y0, x1, y1 px
    grid: vec4<f32>,       // origin x, origin y, cell w, cell h (px)
    grid2: vec4<f32>,      // cols, rows, corner radius px, paper edge px
    paper: vec4<f32>,      // albedo rgb (linear), texture amplitude scale
    desk: vec4<f32>,       // desk rgb (linear), vignette strength
    light_col: vec4<f32>,  // light colour rgb, lamp on (0/1)
    lamp1: vec4<f32>,      // ambient, brightness * flicker, rx px, ry px
    lamp2: vec4<f32>,      // half angle rad, edge rad, core radius px, band half-height px
    lamp3: vec4<f32>,      // spill, below_ratio, tail, crossfade mix
    pose_a: vec4<f32>,     // origin x, origin y, cursor row centre y, reading (0/1)
    pose_b: vec4<f32>,
    centre: vec4<f32>,     // window centre x, y, half width, half height
    glow: vec4<f32>,       // unused rgb, emissive allowed (0/1)
    fin: vec4<f32>,        // final dim multiplier, dither (0/1), encode sRGB (0/1), dots on (0/1)
    dots: vec4<f32>,       // dot 1 x, y, dot 2 x, y (px)
    amber: vec4<f32>,      // amber rgb, dot radius px
};

@group(0) @binding(0) var<uniform> u: Post;
@group(0) @binding(1) var wash_tex: texture_2d<f32>;
@group(0) @binding(2) var ink_tex: texture_2d<f32>;
@group(0) @binding(3) var ink_state: texture_2d<f32>;

const READING_RADIUS_SCALE: f32 = 2.5;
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

fn lamp_f(pose: vec4<f32>, p: vec2<f32>) -> f32 {
    let w = p - pose.xy;
    var shape = 1.0;
    var rx = u.lamp1.z;
    var ry_up = u.lamp1.w;
    var ry_down = u.lamp1.w * u.lamp3.y;
    if (pose.w > 0.5) {
        rx = rx * READING_RADIUS_SCALE;
        ry_up = ry_up * READING_RADIUS_SCALE;
        ry_down = ry_up;
    } else {
        let theta = atan2(abs(w.x), -w.y);
        let cone = 1.0 - smoothstep(u.lamp2.x - u.lamp2.y, u.lamp2.x + u.lamp2.y, theta);
        var core = 0.0;
        if (u.lamp2.z > 0.0) {
            let q = length(w) / u.lamp2.z;
            core = exp(-(q * q));
        }
        var band = 0.0;
        if (u.lamp2.w > 0.0) {
            let q = (p.y - pose.z) / u.lamp2.w;
            band = exp(-(q * q));
        }
        shape = max(cone, max(core, band));
    }
    var ry = ry_down;
    if (w.y < 0.0) {
        ry = ry_up;
    }
    let uu = vec2<f32>(w.x / rx, w.y / ry);
    let d2 = dot(uu, uu);
    let gauss = exp(-2.0 * d2);
    let rational = 1.0 / (1.0 + 4.0 * d2);
    let radial = mix(gauss, rational, u.lamp3.z);
    return radial * (u.lamp3.x + (1.0 - u.lamp3.x) * shape);
}

fn lamp_light(p: vec2<f32>) -> f32 {
    if (u.light_col.w < 0.5) {
        return 1.0;
    }
    var f = lamp_f(u.pose_a, p);
    if (u.lamp3.w > 0.0) {
        f = mix(f, lamp_f(u.pose_b, p), u.lamp3.w);
    }
    return u.lamp1.x + u.lamp1.y * f;
}

fn vignette(p: vec2<f32>) -> f32 {
    let q = (p - u.centre.xy) / u.centre.zw;
    return 1.0 - u.desk.w * smoothstep(0.55, 1.15, length(q));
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

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, x <= vec3<f32>(0.0031308));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let px = in.pos.xy;
    let ip = vec2<i32>(px);
    let light = lamp_light(px) * vignette(px);
    let lit = u.light_col.rgb * light;

    // Desk.
    var colour = u.desk.rgb * lit;

    let sdf = rounded_rect_sdf(px, u.sheet, u.grid2.z);
    let sheet_cov = clamp(0.5 - sdf, 0.0, 1.0);
    if (sheet_cov > 0.0) {
        let q = (px - u.sheet.xy) / u.window.z;
        var albedo = u.paper.rgb * (1.0 + paper_texture(q));
        if (sdf > -u.grid2.w) {
            albedo = albedo * EDGE_DARKEN;
        }
        let wash = textureLoad(wash_tex, ip, 0);
        albedo = albedo * ((1.0 - WASH_STRENGTH * wash.a) + WASH_STRENGTH * wash.rgb);
        var paper = albedo * lit;

        let ink = textureLoad(ink_tex, ip, 0);
        if (ink.a > 0.0) {
            let col = clamp(floor((px.x - u.grid.x) / u.grid.z), 0.0, u.grid2.x - 1.0);
            let row = clamp(floor((px.y - u.grid.y) / u.grid.w), 0.0, u.grid2.y - 1.0);
            let state = textureLoad(ink_state, vec2<i32>(i32(col), i32(row)), 0).r;
            if (state > 0.5 && u.glow.w > 0.5) {
                let ink_colour = ink.rgb / max(ink.a, 1e-4);
                paper = paper * (1.0 - ink.a) + emissive_for(ink_colour) * ink.a;
            } else {
                paper = paper * (1.0 - ink.a) + ink.rgb * lit;
            }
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

    colour = colour * u.fin.x;

    if (u.fin.z > 0.5) {
        var s = linear_to_srgb(colour);
        if (u.fin.y > 0.5) {
            // Interleaved gradient noise: +-0.5 LSB ordered dither.
            let n = fract(52.9829189 * fract(0.06711056 * px.x + 0.00583715 * px.y)) - 0.5;
            s = s + vec3<f32>(n / 255.0);
        }
        return vec4<f32>(s, 1.0);
    }
    return vec4<f32>(colour, 1.0);
}
