// GPU stroke layer (FR-MARK-5): capsule coverage, separable box blur, glow combine.
//
// Every pass and every draw reads one `Params` slot of a dynamic-offset uniform buffer. All
// coordinates are device px of the figure region (the work area at the top-left of the scratch
// targets); the combine pass renders into the figure atlas with the viewport on the region.
//
// Fill layer (WP1c): a fill is two draws. `vs_fan`/`fs_none` draw its triangle fan into the
// stencil only (bits 0..6 winding, bit 7 reserved for a clip); `vs_box`/`fs_fill` then cover its
// bounding box where the winding is non-zero. Source-over strokes use `vs_cov`/`fs_over`.

struct Params {
    region: vec4<f32>,  // atlas region: x, y, w, h (px); combine only
    work: vec4<f32>,    // work area w, h (px)
    blur: vec4<f32>,    // direction x, y, radius px, unused
    glow: vec4<f32>,    // glow strength g, unused x3
    colour: vec4<f32>,  // per-draw premultiplied linear RGBA (source-over capsules and fills)
    bbox: vec4<f32>,    // fill cover box: x0, y0, x1, y1 (px)
    fan: vec4<f32>,     // fill fan apex x, y (px), unused x2
};

@group(0) @binding(0) var<uniform> u: Params;
@group(0) @binding(1) var src_a: texture_2d<f32>;
@group(0) @binding(2) var src_b: texture_2d<f32>;

struct CovOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) hw_alpha: vec2<f32>,
};

// Instance: segment a, b (px), half width (px), alpha. A quad (4 vertices) grown by hw + 1 px.
@vertex
fn vs_cov(
    @builtin(vertex_index) vi: u32,
    @location(0) a: vec2<f32>,
    @location(1) b: vec2<f32>,
    @location(2) hw_alpha: vec2<f32>,
) -> CovOut {
    let grow = hw_alpha.x + 1.0;
    let lo = min(a, b) - vec2<f32>(grow);
    let hi = max(a, b) + vec2<f32>(grow);
    let t = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = mix(lo, hi, t);
    var o: CovOut;
    o.pos = vec4<f32>(p.x / u.work.x * 2.0 - 1.0, 1.0 - p.y / u.work.y * 2.0, 0.0, 1.0);
    o.a = a;
    o.b = b;
    o.hw_alpha = hw_alpha;
    return o;
}

// Capsule distance minus the half width, 1 px analytic AA, times the instance alpha.
fn capsule_cov(in: CovOut) -> f32 {
    let p = in.pos.xy;
    let pa = p - in.a;
    let ba = in.b - in.a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1.0e-8), 0.0, 1.0);
    let d = length(pa - ba * h) - in.hw_alpha.x;
    return clamp(0.5 - d, 0.0, 1.0) * in.hw_alpha.y;
}

// Premultiplied white (c, c, c, c), so `Max` blending never double-counts overlapping joins
// (the wanderer's runs).
@fragment
fn fs_cov(in: CovOut) -> @location(0) vec4<f32> {
    return vec4<f32>(capsule_cov(in));
}

// Source-over capsule (Lottie figures, D230): the draw's premultiplied colour times coverage.
@fragment
fn fs_over(in: CovOut) -> @location(0) vec4<f32> {
    return u.colour * capsule_cov(in);
}

fn to_clip(p: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(p.x / u.work.x * 2.0 - 1.0, 1.0 - p.y / u.work.y * 2.0, 0.0, 1.0);
}

// One triangle (apex, p_i, p_i+1) per instance; `b` and `c` are two instance-stepped views of
// the fan buffer one vertex apart.
@vertex
fn vs_fan(
    @builtin(vertex_index) vi: u32,
    @location(0) b: vec2<f32>,
    @location(1) c: vec2<f32>,
) -> @builtin(position) vec4<f32> {
    var p = u.fan.xy;
    if (vi == 1u) {
        p = b;
    } else if (vi == 2u) {
        p = c;
    }
    return to_clip(p);
}

// The stencil pass writes no colour.
@fragment
fn fs_none() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

// The cover quad of a fill (its bounding box).
@vertex
fn vs_box(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let t = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    return to_clip(mix(u.bbox.xy, u.bbox.zw, t));
}

@fragment
fn fs_fill() -> @location(0) vec4<f32> {
    return u.colour;
}

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    // One oversized triangle.
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

// One separable pass of a box of radius r (px): tap weight clamp(r + 0.5 - |k|, 0, 1), edges
// clamped to the work area, normalised by the weight sum.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(pos.xy);
    let lim = vec2<i32>(u.work.xy) - vec2<i32>(1);
    let dir = vec2<i32>(i32(u.blur.x), i32(u.blur.y));
    let r = u.blur.z;
    let taps = min(i32(floor(r + 0.5)), 32);
    var sum = 0.0;
    var wsum = 0.0;
    for (var k = -taps; k <= taps; k++) {
        let w = clamp(r + 0.5 - abs(f32(k)), 0.0, 1.0);
        let q = clamp(c + dir * k, vec2<i32>(0), lim);
        sum += w * textureLoad(src_a, q, 0).r;
        wsum += w;
    }
    return vec4<f32>(sum / max(wsum, 1.0e-6));
}

// With glow: out = a + g * blur(a) * (1 - a), stored premultiplied white into the atlas region.
// Without glow the coverage target (premultiplied RGBA: white runs or source-over colour) is
// copied unchanged.
@fragment
fn fs_combine(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(pos.xy - u.region.xy);
    if (u.glow.x > 0.0) {
        let a = textureLoad(src_a, c, 0).r;
        let v = a + u.glow.x * textureLoad(src_b, c, 0).r * (1.0 - a);
        return vec4<f32>(clamp(v, 0.0, 1.0));
    }
    return textureLoad(src_a, c, 0);
}
