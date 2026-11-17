// Image layer of pass A (SPEC 5.6, FR-IMG-4): one textured quad per placement into the
// image target (linear, premultiplied). Pass B multiplies it by the lamp light like paper;
// no ink perturbation is applied here.

struct Globals {
    // x: target width px, y: target height px, z, w: unused
    viewport: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
// Premultiplied alpha, sRGB-encoded colour (Rgba8Unorm, decoded below).
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct Instance {
    @location(0) rect: vec4<f32>,  // x, y, w, h in px
    @location(1) uv: vec4<f32>,    // u0, v0, u1, v1 in 0..1
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = inst.rect.xy + corner * inst.rect.zw;
    var out: VsOut;
    out.pos = vec4<f32>(p.x / g.viewport.x * 2.0 - 1.0, 1.0 - p.y / g.viewport.y * 2.0, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner);
    return out;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = textureSampleLevel(tex, samp, in.uv, 0.0);
    if (t.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    // Un-premultiply, decode, premultiply again: the blend needs linear premultiplied.
    let lin = srgb_to_linear(clamp(t.rgb / t.a, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(lin * t.a, t.a);
}

// Clears a layer inside the instance rectangle (replace blend).
@fragment
fn fs_clear(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
