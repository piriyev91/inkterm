// The emerald maze (docs/specs/maze-game.md): a first-person view ray traced per pixel in a grid
// of unit wall cells. Walls are polished emerald marble with gold veins; the floor is dark and
// reflective with a faint emerald grid; the sky is black with faint stars. The exit is a gold
// light with soft shadows (4 shadow rays to an area light). One reflection bounce. No hardware
// ray tracing: walls are found by a DDA walk through the maze texture.
//
// Entry points: `vs_full` (one full-screen triangle), `fs_maze` (the scene, drawn into a target
// that may be smaller than the window) and `fs_blit` / `fs_blit_srgb` (scale that target onto
// the window).

struct Maze {
    // Size of the scene target (xy) and of the window (zw) in pixels.
    res: vec4<f32>,
    // Eye position (xyz) and cells per side (w).
    cam: vec4<f32>,
    // Yaw (x) and pitch (y) in radians, unused (zw).
    view: vec4<f32>,
    // Exit light centre (xyz) and strength (w, 0.4..1).
    exit: vec4<f32>,
    // Mini map in window pixels: left (x), top (y), side (z; 0 = hidden), player dot radius (w).
    map: vec4<f32>,
    // Veil: share of the scene darkened under menus (x, 0..1), unused (yzw).
    fx: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Maze;
@group(0) @binding(1) var cells: texture_2d<f32>;

const GOLD: vec3<f32> = vec3<f32>(1.0, 0.76, 0.36);
const FAR: f32 = 1e9;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> VsOut {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VsOut;
    o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

fn cell_at(c: vec2<f32>) -> f32 {
    let n = u.cam.w;
    if (c.x < 0.0 || c.y < 0.0 || c.x >= n || c.y >= n) {
        return 1.0;
    }
    return textureLoad(cells, vec2<i32>(c), 0).r;
}

struct Hit {
    t: f32,
    n: vec3<f32>,
    cell: vec2<f32>,
}

// The first wall the ray meets between heights 0 and 1, or `t = FAR`.
fn wall(ro: vec3<f32>, rd: vec3<f32>) -> Hit {
    var h: Hit;
    h.t = FAR;
    h.n = vec3<f32>(0.0);
    var p = floor(ro.xz);
    h.cell = p;
    let d = rd.xz;
    let s = vec2<f32>(select(1.0, -1.0, d.x < 0.0), select(1.0, -1.0, d.y < 0.0));
    let dd = 1.0 / max(abs(d), vec2<f32>(1e-5));
    var sd = (s * (p - ro.xz) + s * 0.5 + 0.5) * dd;
    var t = 0.0;
    var m = vec2<f32>(0.0);
    for (var i = 0; i < 96; i++) {
        if (cell_at(p) > 0.5) {
            let y = ro.y + rd.y * t;
            if (y < 0.0 || y > 1.0) {
                return h;
            }
            h.t = t;
            h.n = vec3<f32>(-m.x * s.x, 0.0, -m.y * s.y);
            h.cell = p;
            return h;
        }
        if (sd.x < sd.y) {
            t = sd.x;
            sd.x += dd.x;
            p.x += s.x;
            m = vec2<f32>(1.0, 0.0);
        } else {
            t = sd.y;
            sd.y += dd.y;
            p.y += s.y;
            m = vec2<f32>(0.0, 1.0);
        }
        if (t > 48.0) {
            break;
        }
    }
    return h;
}

fn sphere(ro: vec3<f32>, rd: vec3<f32>, c: vec3<f32>, r: f32) -> f32 {
    let oc = ro - c;
    let b = dot(oc, rd);
    let h = b * b - dot(oc, oc) + r * r;
    if (h < 0.0) {
        return FAR;
    }
    let t = -b - sqrt(h);
    return select(FAR, t, t > 1e-3);
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), f.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), f.x),
        f.y,
    );
}

fn fbm(p0: vec2<f32>) -> f32 {
    var p = p0;
    var s = 0.0;
    var a = 0.5;
    for (var i = 0; i < 3; i++) {
        s += a * noise(p);
        p *= 2.0;
        a *= 0.5;
    }
    return s;
}

// Share of four points on the exit light (radius 0.12) that `p` sees.
fn shadow(p: vec3<f32>, n: vec3<f32>) -> f32 {
    var s = 0.0;
    for (var i = 0; i < 4; i++) {
        let a = f32(i) * 1.5708 + 0.4;
        let q = u.exit.xyz + vec3<f32>(cos(a), (f32(i) - 1.5) * 0.06, sin(a)) * 0.12;
        let l = q - p;
        let d = length(l);
        if (wall(p + n * 2e-3, l / d).t >= d) {
            s += 1.0;
        }
    }
    return s * 0.25;
}

struct Lit {
    dif: vec3<f32>,
    spec: vec3<f32>,
}

// The exit light (soft shadow, gold highlight) and a lantern at the eye.
fn light(p: vec3<f32>, n: vec3<f32>, v: vec3<f32>, ao: f32, pw: f32) -> Lit {
    var o: Lit;
    let l0 = u.exit.xyz - p;
    let d = length(l0);
    let l = l0 / d;
    var ai = 4.0 * u.exit.w / (1.0 + d * d * 0.3);
    if (ai > 0.02) {
        ai *= shadow(p, n);
    } else {
        ai = 0.0;
    }
    o.dif = vec3<f32>(1.0, 0.86, 0.55) * max(dot(n, l), 0.0) * ai;
    o.spec = GOLD * pow(max(dot(n, normalize(l + v)), 0.0), pw) * ai;
    let lp0 = u.cam.xyz - p;
    let dp = length(lp0);
    let lp = lp0 / max(dp, 1e-4);
    let bi = 1.1 / (1.0 + dp * dp * 0.5) * ao;
    o.dif += vec3<f32>(0.8, 0.9, 0.85) * max(dot(n, lp), 0.0) * bi;
    o.spec += GOLD * pow(max(dot(n, normalize(lp + v)), 0.0), pw) * bi * 0.6;
    o.dif += vec3<f32>(0.05, 0.07, 0.06) * ao;
    return o;
}

// Darkening of a corner within 0.4 cells of a wall on that side.
fn corner(near_wall: bool, dist: f32) -> f32 {
    return select(1.0, mix(0.45, 1.0, smoothstep(0.0, 0.4, dist)), near_wall);
}

@fragment
fn fs_maze(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let res = u.res.xy;
    let px = vec2<f32>(frag.x, res.y - frag.y);
    let uv = (px * 2.0 - res) / res.y;
    let yaw = u.view.x;
    let pitch = u.view.y;
    let f = vec3<f32>(cos(pitch) * sin(yaw), sin(pitch), cos(pitch) * cos(yaw));
    let r = normalize(vec3<f32>(f.z, 0.0, -f.x));
    let up = cross(f, r);
    var ro = u.cam.xyz;
    var rd = normalize(f + uv.x * r * 0.85 + uv.y * up * 0.85);
    var col = vec3<f32>(0.0);
    var thr = vec3<f32>(1.0);
    for (var b = 0; b < 2; b++) {
        let hw = wall(ro, rd);
        var n = vec3<f32>(0.0, 1.0, 0.0);
        let tf = select(FAR, -ro.y / rd.y, rd.y < -1e-4);
        let ts = sphere(ro, rd, u.exit.xyz, 0.15);
        var t = min(hw.t, min(tf, ts));
        var c = vec3<f32>(0.0);
        var go_on = false;
        var refl = vec3<f32>(0.0);
        if (t >= FAR * 0.5) {
            // Black night sky with faint stars.
            let star = step(0.997, hash(floor(rd.xz / (rd.y + 0.2) * 60.0)));
            c = star * vec3<f32>(0.6) * clamp(rd.y * 3.0, 0.0, 1.0);
            t = 30.0;
        } else if (ts <= t) {
            c = vec3<f32>(1.0, 0.9, 0.6) * 3.0 * u.exit.w;
        } else {
            let p = ro + rd * t;
            if (hw.t <= t) {
                n = hw.n;
                let tg = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.x) > 0.5);
                let uu = dot(p, tg);
                let fu = fract(uu);
                let m1 = fbm(vec2<f32>(uu, p.y) * 1.3);
                var vein = 1.0 - abs(sin((uu * 0.7 + p.y * 1.3 + m1 * 2.4) * 3.7));
                vein = smoothstep(0.9, 0.995, vein) * smoothstep(0.25, 0.6, fbm(vec2<f32>(uu, p.y) * 0.8 + 7.0));
                var alb = mix(vec3<f32>(0.015, 0.11, 0.07), vec3<f32>(0.04, 0.22, 0.145), m1);
                alb = mix(alb, vec3<f32>(0.5, 0.36, 0.13), vein);
                var ao = mix(0.4, 1.0, smoothstep(0.0, 0.45, p.y)) * mix(0.7, 1.0, smoothstep(0.0, 0.12, 1.0 - p.y));
                let oc = hw.cell + n.xz;
                ao *= corner(cell_at(oc - tg.xz) > 0.5, fu);
                ao *= corner(cell_at(oc + tg.xz) > 0.5, 1.0 - fu);
                let li = light(p, n, -rd, ao, mix(40.0, 90.0, vein));
                c = alb * li.dif * ao + li.spec * mix(0.35, 1.6, vein) * ao;
                let fr = 0.05 + 0.45 * pow(1.0 - max(dot(-rd, n), 0.0), 5.0);
                refl = mix(vec3<f32>(0.55, 0.85, 0.7), GOLD, vein) * fr * ao;
                go_on = true;
            } else {
                let g = abs(fract(p.xz) - 0.5);
                let e = 0.5 - max(g.x, g.y);
                let cc = floor(p.xz);
                let ff = fract(p.xz);
                var ao = 1.0;
                ao *= corner(cell_at(cc + vec2<f32>(-1.0, 0.0)) > 0.5, ff.x);
                ao *= corner(cell_at(cc + vec2<f32>(1.0, 0.0)) > 0.5, 1.0 - ff.x);
                ao *= corner(cell_at(cc + vec2<f32>(0.0, -1.0)) > 0.5, ff.y);
                ao *= corner(cell_at(cc + vec2<f32>(0.0, 1.0)) > 0.5, 1.0 - ff.y);
                let li = light(p, n, -rd, ao, 30.0);
                c = (vec3<f32>(0.003, 0.006, 0.005) + vec3<f32>(0.06, 0.08, 0.07) * li.dif) * ao
                    + vec3<f32>(0.05, 0.8, 0.45) * exp(-e * 90.0) * 0.2;
                let fr = 0.2 + 0.6 * pow(1.0 - max(dot(-rd, n), 0.0), 3.0);
                refl = fr * vec3<f32>(0.9, 1.0, 0.95);
                go_on = true;
            }
        }
        if (b == 0) {
            // Glow around the exit light in the air.
            let oc = u.exit.xyz - ro;
            let tc = dot(oc, rd);
            if (tc > 0.0 && tc < t + 0.3) {
                let dd = length(oc - rd * tc);
                c += GOLD * u.exit.w * (0.035 / (dd * dd * 30.0 + 1.0) + exp(-dd * 9.0) * 0.12);
            }
        }
        c = mix(c, vec3<f32>(0.0), 1.0 - exp(-t * 0.08));
        col += thr * c;
        if (!go_on) {
            break;
        }
        thr *= refl * exp(-t * 0.08);
        ro = ro + rd * t + n * 2e-3;
        rd = reflect(rd, n);
    }
    col = 1.0 - exp(-col * 1.4);
    col = pow(col, vec3<f32>(0.85));
    col *= 1.0 - 0.25 * dot(uv * 0.5, uv * 0.5);
    return vec4<f32>(col, 1.0);
}

// The scene target, its sampler and the overlay (window-sized, premultiplied display values).
@group(0) @binding(2) var scene: texture_2d<f32>;
@group(0) @binding(3) var scene_sampler: sampler;
@group(0) @binding(4) var overlay: texture_2d<f32>;

// The mini map over the scene at window pixel `px`: walls emerald, passages black at 85%, the
// exit gold, the player a cream dot; the colour unchanged outside the map. Seen from above with
// +x to the right and +z up, so it is not a mirror image of the view (facing +z, the view's
// right is +x).
fn map_cell(q: vec2<f32>, n: f32) -> vec2<f32> {
    return floor(vec2<f32>(q.x, 1.0 - q.y) * n);
}

fn map_point(xz: vec2<f32>, n: f32) -> vec2<f32> {
    return vec2<f32>(xz.x / n, 1.0 - xz.y / n);
}

fn mini_map(px: vec2<f32>, c: vec3<f32>) -> vec3<f32> {
    let side = u.map.z;
    let q = (px - u.map.xy) / side;
    if (side <= 0.0 || q.x < 0.0 || q.y < 0.0 || q.x >= 1.0 || q.y >= 1.0) {
        return c;
    }
    let n = u.cam.w;
    let cell = map_cell(q, n);
    var m = vec3<f32>(0.0);
    if (cell_at(cell) > 0.5) {
        m = vec3<f32>(0.051, 0.29, 0.2);
    }
    if (all(cell == vec2<f32>(n - 2.0))) {
        m = vec3<f32>(1.0, 0.85, 0.54);
    }
    var out = mix(c, m, 0.85);
    let player = u.map.xy + map_point(u.cam.xz, n) * side;
    let d = length(px - player);
    out = mix(out, vec3<f32>(0.9, 0.82, 0.63), clamp(u.map.w - d + 0.5, 0.0, 1.0));
    return out;
}

fn compose(px: vec2<f32>, uv: vec2<f32>) -> vec3<f32> {
    var c = textureSampleLevel(scene, scene_sampler, uv, 0.0).rgb;
    c = mini_map(px, c) * (1.0 - u.fx.x);
    let o = textureLoad(overlay, vec2<i32>(px), 0);
    return c * (1.0 - o.a) + o.rgb;
}

// Onto a non-sRGB window: the values are already display values.
@fragment
fn fs_blit(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(compose(in.pos.xy, in.uv), 1.0);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// Onto an sRGB window: decoded so the hardware's encoding gives back the display values.
@fragment
fn fs_blit_srgb(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(to_linear(compose(in.pos.xy, in.uv)), 1.0);
}
