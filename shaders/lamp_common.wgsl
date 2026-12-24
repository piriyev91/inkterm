// Shared lamp field (SPEC 3.3), prepended to pass B (and the shaders built on it) and to pass A:
// the `Post` uniform layout and `lamp_f` / `lamp_light` / `vignette`, mirrors of
// `inkterm_render::model::lamp`. Each shader declares its own `u: Post` binding.

// One figure of the composite (FR-MARK-5): a region of the figure atlas drawn over the paper of one
// pane. Mirrors `stroke::FigBox` (64 B).
struct FigBox {
    dst: vec4<f32>,        // box origin x, y and size w, h in window device px
    src: vec4<f32>,        // atlas region origin x, y and size w, h in px (same size as dst)
    colour: vec4<f32>,     // linear rgb, alpha factor
    params: vec4<f32>,     // pane slot (-1 none), soft right edge: whole left of y, gone at z (window px x; both 0: none), unused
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
    clip: vec4<f32>,       // fixture glow clip: left x, right x (px), fixture deferred (1: drawn by `fs_fixture` above the falling glyphs, 0: here), turn of the fixture (rad, clockwise)
    sel: vec4<f32>,        // selection highlighter rgb (linear), its mix with the paper (D338)
    right: vec4<f32>,      // ready-made theme (docs/specs/ready-themes.md): light on the right of the lamp rgb, effect (0 none, 1 grid, 2 scan lines, 3 stars, 4 halftone dots)
    body: vec4<f32>,       // its fixture body rgb, 0 = no theme, 1 = theme, 2 = theme with two lights
    scene: vec4<f32>,      // the theme's picture: drawn (0/1), strength, calm behind text, strength of the effects
    scene_uv: vec4<f32>,   // window px to picture coordinates: scale x, y, offset x, y
    shade: vec4<f32>,      // `background.shadow`: darkening of the sheet and of lit chrome where the lamp does not reach, the light it starts and ends at
    fig: array<FigBox, 12>, // figures: the wanderer, the result marks (FR-MARK-5), the AI actors (D358)
    fig_count: vec4<u32>,  // figures in use (entries 0 .. count), unused x3
    // Per pane, 6 vec4: sheet rect (x0, y0, x1, y1), grid (origin x, y, cell w, h), info (cols,
    // rows, ink-state map row offset, pane id), corner radii (tl, tr, br, bl px), desk-facing
    // sides (left, top, right, bottom as 0/1), extra (multiplier of the sheet's lamp term: 1 focused,
    // `lamp.unfocused_dim` otherwise; unused x3).
    panes: array<vec4<f32>, 96>,
    strikes: array<vec4<f32>, 32>, // col, row, density, pane id (SPEC 3.5 strike animation)
};

const READING_RADIUS_SCALE: f32 = 2.5;
const BOTTOM_READING_HEIGHT_SCALE: f32 = 2.5;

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

// The light colour at `p`: one, or two that meet above the lamp (theme with two lights).
fn light_rgb(p: vec2<f32>) -> vec3<f32> {
    if (u.body.w < 1.5) {
        return u.light_col.rgb;
    }
    let x = mix(u.pose_a.x, u.pose_b.x, u.lamp3.w);
    let r = 0.28 * u.window.x;
    return mix(u.light_col.rgb, u.right.rgb, smoothstep(-r, r, p.x - x));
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

