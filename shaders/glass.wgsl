// Break (docs/specs/break-glass.md): the window as broken glass in a dark room. The camera stands in
// front of the window and sees the plane z = 0 exactly as the page, so a pane that is still whole
// looks like the window itself. Units: `inkterm_render::glass`.

struct Room {
    cam: mat4x4<f32>,
    sun: mat4x4<f32>,      // the lamp's view, for the shadow map
    eye: vec4<f32>,        // eye xyz, how far from the hit the cracks show
    size: vec4<f32>,       // window w, h, half width of the room, height of the floor
    hit: vec4<f32>,        // hit on the page x, y, points per unit, encode sRGB (0/1)
    lamp: vec4<f32>,       // lamp xyz, thickness of the glass
    aim: vec4<f32>,        // where the lamp points xyz, z of the wall
    wall_l: vec4<f32>,     // colour of the walls on the left and on the right
    wall_r: vec4<f32>,
    light_l: vec4<f32>,    // the lamp's colour on the left and on the right (largest part 1)
    light_r: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Room;
@group(0) @binding(1) var<storage, read> poses: array<vec4<f32>>; // 3 per part: middle, loose; turn; middle on the page, whole, seed
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_s: sampler;
@group(1) @binding(2) var sun_map: texture_depth_2d;
@group(1) @binding(3) var sun_s: sampler_comparison;

const SUN_PX: f32 = 2048.0;

fn turn(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn hash(p0: vec2<f32>) -> f32 {
    var p = fract(p0 * vec2<f32>(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), f.x);
    let b = mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), f.x);
    return mix(a, b, f.y);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(c, select(hi, c / 12.92, c <= vec3<f32>(0.04045)), g.hit.w > 0.5);
}

// The highlights roll off; everything the page can show stays as it is.
fn finish(c0: vec3<f32>, bright: f32) -> vec3<f32> {
    let c1 = max(c0, vec3<f32>(0.0));
    let c = clamp(mix(c1, 1.0 - exp(-c1), bright), vec3<f32>(0.0), vec3<f32>(1.0));
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(c, select(hi, c * 12.92, c <= vec3<f32>(0.0031308)), g.hit.w > 0.5);
}

fn roll(c: vec3<f32>) -> f32 {
    return smoothstep(0.6, 1.4, max(c.r, max(c.g, c.b)));
}

// Share of the lamp that reaches `p`, and the lamp's strength there without shadows.
fn lit(p: vec3<f32>, n: vec3<f32>, px: vec2<f32>) -> f32 {
    let s = g.sun * vec4<f32>(p + n * 2.5, 1.0);
    let c = vec3<f32>(s.x / s.w * 0.5 + 0.5, 0.5 - s.y / s.w * 0.5, s.z / s.w - 0.0012);
    let first = hash(px) * 6.2832;
    var sum = 0.0;
    for (var i = 0; i < 12; i++) {
        let r = sqrt((f32(i) + 0.5) / 12.0) * 3.4 / SUN_PX;
        let w = f32(i) * 2.4 + first;
        sum += textureSampleCompareLevel(sun_map, sun_s, c.xy + r * vec2<f32>(cos(w), sin(w)), c.z);
    }
    let out = any(c < vec3<f32>(0.0)) || any(c > vec3<f32>(1.0));
    return select(sum / 12.0, 1.0, out);
}

fn lamp(p: vec3<f32>) -> f32 {
    let d = g.lamp.xyz - p;
    let spot = smoothstep(0.55, 0.97, dot(normalize(-d), normalize(g.aim.xyz - g.lamp.xyz)));
    return spot * 760000.0 / dot(d, d);
}

// The lamp's colour: two lights meet in the middle.
fn light_at(x: f32) -> vec3<f32> {
    return mix(g.light_l.rgb, g.light_r.rgb, smoothstep(-0.3, 0.3, x / g.size.x));
}

// What the glass mirrors: a dark room with the lamp's long shade above and a bright window on the
// right. Hard borders: a polished plate mirrors sharply.
fn mirror(d: vec3<f32>, light: vec3<f32>) -> vec3<f32> {
    var c = mix(g.wall_l.rgb, g.wall_r.rgb, 0.5 + 0.5 * d.x) * mix(0.25, 1.3, smoothstep(-0.3, 0.9, d.y));
    let shade = abs(vec2<f32>(d.x + 0.42, d.y - 0.62));
    c += 5.0 * light * smoothstep(0.36, 0.33, shade.x) * smoothstep(0.075, 0.055, shade.y) * step(0.0, d.z);
    let w = abs(vec2<f32>(atan2(d.x, d.z), d.y) - vec2<f32>(1.05, 0.18));
    let pane = smoothstep(0.27, 0.255, w.x) * smoothstep(0.34, 0.325, w.y) * smoothstep(0.008, 0.014, min(w.x, w.y));
    // A row of tall panes behind the viewer, aslant: it slides over a piece as the piece turns.
    let u = d.x * 1.0 + d.y * 0.45;
    let row = smoothstep(0.0, 0.012, abs(fract(u * 2.6 + 0.2) - 0.5) - 0.27) * smoothstep(0.55, 0.50, abs(d.y - 0.1));
    let wall = max(g.wall_l.g + g.wall_l.r, g.wall_r.g + g.wall_r.r);
    c += mix(0.30, 1.0, smoothstep(0.03, 0.10, wall)) * vec3<f32>(1.15, 1.3, 1.45) * mix(vec3<f32>(1.0), light, 0.6) * row * step(0.0, d.z) * (0.75 + d.y);
    return c + vec3<f32>(1.5, 1.8, 2.1) * mix(vec3<f32>(1.0), light, 0.6) * pane * (0.7 + 0.9 * d.y);
}

// ---- the pieces ----

struct PieceOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) p: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) edge: vec3<f32>,       // distance to the rim, flaw (0/1), face (1 page, -1 back, 0 edge)
    @location(3) at: vec2<f32>,         // on the page
    @location(4) @interpolate(flat) state: vec3<f32>, // loose, whole, seed
};

fn piece(p: vec3<f32>, n: vec3<f32>, e: vec3<f32>) -> PieceOut {
    let i = u32(e.z) * 3u;
    let a = poses[i];
    let q = poses[i + 1u];
    let c = poses[i + 2u];
    var out: PieceOut;
    out.p = a.xyz + turn(q, p);
    out.n = turn(q, n);
    out.edge = vec3<f32>(e.xy, n.z);
    out.at = c.xy + vec2<f32>(p.x, -p.y);
    out.state = vec3<f32>(a.w, c.zw);
    out.clip = g.cam * vec4<f32>(out.p, 1.0);
    return out;
}

@vertex
fn vs_piece(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) e: vec3<f32>) -> PieceOut {
    return piece(p, n, e);
}

@vertex
fn vs_shadow(@location(0) p: vec3<f32>, @location(1) n: vec3<f32>, @location(2) e: vec3<f32>) -> @builtin(position) vec4<f32> {
    return g.sun * vec4<f32>(piece(p, n, e).p, 1.0);
}

// `c` over what is behind, `a` of it covered, `r` mirrored on top of both.
fn glass(c: vec3<f32>, a: f32, r: vec3<f32>, bright: f32) -> vec4<f32> {
    let top = clamp(max(r.r, max(r.g, r.b)), 0.0, 1.0);
    let all = 1.0 - (1.0 - a) * (1.0 - top);
    return vec4<f32>(finish((c * a + r) / max(all, 1e-4), bright) * all, all);
}

@fragment
fn fs_piece(in: PieceOut) -> @location(0) vec4<f32> {
    let loose = in.state.x;
    let seed = in.state.z;
    let face = in.edge.z;
    let d = in.edge.x;
    let flaw = in.edge.y > 0.5 && in.state.y > 0.5;
    let own = to_linear(textureSample(page, page_s, in.at / g.size.xy).rgb);
    let paper = to_linear(textureSampleBias(page, page_s, in.at / g.size.xy, 5.0).rgb);
    let inward = vec2<f32>(dpdx(d), -dpdy(d));
    let fine = smoothstep(0.7, 0.2, fwidth(d) / g.lamp.w); // an edge thinner than a pixel has no detail
    let view = normalize(g.eye.xyz - in.p);
    let l = normalize(g.lamp.xyz - in.p);
    var n = normalize(in.n);
    let r = distance(in.at, g.hit.xy);
    let seen = max(loose, smoothstep(0.0, 26.0, g.eye.w - r));
    if flaw && abs(face) < 0.5 {
        discard; // inside a piece there is no edge
    }
    if abs(face) < 0.5 && loose < 0.02 && dot(n, view) < 0.0 {
        discard; // two edges that still touch: only the one turned here
    }
    if seen <= 0.0 {
        return vec4<f32>(finish(own, 0.0), 1.0);
    }
    let outside = dot(n, view) >= 0.0;
    n = select(-n, n, outside);
    let shade = mix(1.0, lit(in.p, n, in.clip.xy), max(loose, 0.55 * seen));
    let sh = mix(0.35, 1.0, shade); // a pane lets light through
    let k = lamp(in.p);
    let light = light_at(in.p.x);
    let day = k * max(dot(n, l), 0.0) * sh;
    let pt = d * g.hit.z; // crack lines keep their width in points
    let rim = select(1.0, 0.0, flaw);
    // The arris: a hair of light where the edge meets the face, or a dark one, by its direction.
    let to_lamp = dot(inward / max(length(inward), 1e-5), normalize(vec2<f32>(-0.5, 0.86)));
    let hair = smoothstep(1.05, 0.35, pt) * rim;
    let gleam = smoothstep(-0.2, 0.9, -to_lamp);

    if abs(face) < 0.5 {
        // The edge is polished too: the light that ran inside the plate leaves here, deep green,
        // in streaks along the edge. The break is slightly hollow, so its normal turns across it.
        let across = d / g.lamp.w - 0.5;
        let slow = noise(in.at * 0.035 + seed * 9.0) - 0.5;
        let hollow = normalize(n + vec3<f32>(0.0, across * fine * 0.9 + slow * 0.8, across * fine * 0.7));
        let fresnel = 0.06 + 0.94 * pow(1.0 - max(dot(hollow, view), 0.0), 5.0);
        let streak = mix(0.2, smoothstep(0.16, 0.0, abs(across - slow * 0.7)), fine);
        let b = 0.25 + 0.9 * k * sh;
        let c = (vec3<f32>(0.007, 0.022, 0.017) + vec3<f32>(0.09, 0.20, 0.155) * streak * (0.4 + slow)) * b * mix(vec3<f32>(1.0), light, 0.3);
        let border = mix(0.12, smoothstep(0.42, 0.5, abs(across)), fine) * (0.25 + 0.75 * smoothstep(0.35, 0.7, noise(in.at * 0.05 + seed * 4.0)));
        let shine = mirror(reflect(-view, hollow), light) * fresnel * 2.2 + vec3<f32>(0.55, 0.72, 0.64) * border * 0.6 * b;
        return glass(c, 0.78, shine * rim, roll(shine));
    }

    // Both polished sides mirror, the far one a little off: the double image of a plate.
    let lean = (vec2<f32>(hash(vec2<f32>(seed, 0.37)), hash(vec2<f32>(seed, 0.71))) - 0.5) * 0.10;
    let m = normalize(n + vec3<f32>(lean, 0.0));
    let fresnel = 0.045 + 0.955 * pow(1.0 - max(dot(m, view), 0.0), 5.0);
    let env = mirror(reflect(-view, m), light) + 0.55 * mirror(reflect(-view, normalize(m + vec3<f32>(0.012, 0.016, 0.0))), light);
    let spark = light * pow(max(dot(m, normalize(l + view)), 0.0), 3000.0) * 12.0 * shade;
    var shine = (env * fresnel + spark) * mix(0.8 * seen, 1.0, loose);
    if !outside && face < 0.0 {
        // The far side seen through the plate: only its rim.
        return glass(vec3<f32>(0.02, 0.09, 0.065) * (0.3 + k * sh), hair * 0.7 * loose, vec3<f32>(0.0), 0.0);
    }
    var c = vec3<f32>(0.0);
    var a = 0.0;
    if face > 0.5 {
        // The page is a film on the glass. In the frame it is the window; in the air the paper lets
        // the room through and the ink stays.
        // Ink is darker than light paper and lighter than dark paper; the room tells which it is.
        let grey = vec3<f32>(0.2126, 0.7152, 0.0722);
        let light_paper = dot(g.wall_l.rgb + g.wall_r.rgb, grey) > 0.06;
        let off = dot(paper - own, grey) * select(-1.0, 1.0, light_paper);
        let ink = smoothstep(0.12, 0.45, off / (0.05 + dot(paper, grey)));
        c = mix(own * mix(1.0, 0.80 + 0.20 * sh, seen), own * (0.16 + 1.10 * day), loose);
        a = mix(1.0, mix(0.56, 0.92, ink), loose);
        if !outside {
            shine = vec3<f32>(0.0);
        }
    } else {
        // From behind: green tinted glass in front of the film.
        c = vec3<f32>(0.004, 0.016, 0.012) * (0.4 + day);
        a = 0.30;
    }
    // A thin plate is greener the longer the light runs in it: towards the rim.
    let deep = smoothstep(9.0, 0.0, pt) * 0.22 * rim * seen;
    c = mix(c, c * vec3<f32>(0.50, 0.80, 0.70), deep);
    let line = mix(vec3<f32>(0.010, 0.020, 0.017), vec3<f32>(0.80, 0.90, 0.86) * (0.35 + 0.65 * sh), gleam);
    let on = hair * seen * mix(0.62, 0.95, gleam);
    c = mix(c, line, on);
    a = max(a, on);
    // Where nothing was added the page's own colours pass unchanged.
    return glass(c, a, shine, roll(c + shine) * max(seen, loose));
}

// ---- the room behind the window ----

struct RoomOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,
};

@vertex
fn vs_room(@builtin(vertex_index) i: u32) -> RoomOut {
    var out: RoomOut;
    out.at = vec2<f32>(f32(i & 1u), f32(i >> 1u)) * 4.0 - 1.0;
    out.clip = vec4<f32>(out.at, 0.0, 1.0);
    return out;
}

struct Drawn {
    @location(0) colour: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

fn corner(on: bool, d: f32, reach: f32) -> f32 {
    return select(0.45 + 0.55 * smoothstep(0.0, reach, d), 1.0, on);
}

@fragment
fn fs_room(in: RoomOut) -> Drawn {
    let eye = g.eye.xyz;
    let d = normalize(vec3<f32>(in.at * g.size.xy * 0.5, -eye.z));
    let lo = vec3<f32>(-g.size.z, g.size.w, g.aim.w);
    let hi = vec3<f32>(g.size.z, 40.0 - g.size.w, 9000.0);
    let t3 = max((lo - eye) / d, (hi - eye) / d);
    let t = min(t3.x, min(t3.y, t3.z));
    let p = eye + d * t;
    var n = vec3<f32>(0.0, 0.0, 1.0);
    if t == t3.x {
        n = vec3<f32>(-sign(d.x), 0.0, 0.0);
    } else if t == t3.y {
        n = vec3<f32>(0.0, -sign(d.y), 0.0);
    }
    let l = normalize(g.lamp.xyz - p);
    let wall = mix(g.wall_l.rgb, g.wall_r.rgb, smoothstep(-0.35, 0.35, p.x / g.size.x));
    var a: vec3<f32>;
    if n.y > 0.0 {
        // Boards along the window.
        let grain = noise(p.xz * vec2<f32>(0.018, 0.42)) * 0.5 + noise(p.xz * vec2<f32>(0.05, 1.3)) * 0.3 + noise(p.xz * 0.9) * 0.2;
        let s = fract(p.z / 86.0);
        a = wall * mix(0.82, 1.75, grain) * (0.35 + 0.65 * smoothstep(0.0, 0.03, s) * smoothstep(1.0, 0.97, s));
    } else {
        var u = p.xy;
        if n.x != 0.0 {
            u = p.zy;
        } else if n.y != 0.0 {
            u = p.xz;
        }
        a = wall * (0.86 + 0.28 * noise(u * 0.6) * noise(u * 0.07 + 3.0));
    }
    let q = min(p - lo, hi - p);
    let ao = corner(n.x != 0.0, q.x, 150.0) * corner(n.y != 0.0, q.y, 150.0) * corner(n.z != 0.0, q.z, 170.0);
    let k = lamp(p) * max(dot(n, l), 0.0) * mix(0.50, 1.0, lit(p, n, in.clip.xy));
    let round = length((p.xy - vec2<f32>(40.0, -60.0)) * vec2<f32>(1.0, 1.25));
    let pool = select(0.75, smoothstep(620.0, 60.0, round), n.z > 0.0);
    var c = a * (0.12 * ao + 1.75 * k * mix(ao, 1.0, 0.5) * mix(0.35, 1.15, pool));
    if n.y > 0.0 {
        c += mirror(reflect(d, n), light_at(p.x)) * 0.10 * pow(1.0 - max(-d.y, 0.0), 3.0) * ao;
    }
    // Against bands in the dark.
    c += (hash(in.clip.xy) - 0.5) * 0.0025 * min(1.0, 20.0 * max(wall.r, max(wall.g, wall.b)));
    let z = g.cam * vec4<f32>(p, 1.0);
    var out: Drawn;
    out.colour = vec4<f32>(finish(c, roll(c)), 1.0);
    out.depth = z.z / z.w;
    return out;
}

// ---- the splinters ----

struct DustOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) p: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) @interpolate(flat) kind: f32,
};

@vertex
fn vs_dust(@builtin(vertex_index) i: u32, @location(0) at: vec4<f32>, @location(1) t: vec3<f32>) -> DustOut {
    var shape = array<vec2<f32>, 3>(vec2<f32>(-1.0, -0.6), vec2<f32>(1.0, -0.3), vec2<f32>(0.1, 1.0));
    let s = sin(t);
    let c = cos(t);
    let m = mat3x3<f32>(vec3<f32>(c.y, 0.0, -s.y), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(s.y, 0.0, c.y))
        * mat3x3<f32>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, c.x, s.x), vec3<f32>(0.0, -s.x, c.x))
        * mat3x3<f32>(vec3<f32>(c.z, s.z, 0.0), vec3<f32>(-s.z, c.z, 0.0), vec3<f32>(0.0, 0.0, 1.0));
    var out: DustOut;
    out.kind = fract(at.w * 7.31);
    out.p = at.xyz + m * vec3<f32>(shape[i] * at.w * 0.7 * vec2<f32>(1.0, 0.45 + out.kind), 0.0);
    out.n = m[2];
    out.clip = g.cam * vec4<f32>(out.p, 1.0);
    return out;
}

@fragment
fn fs_dust(in: DustOut) -> @location(0) vec4<f32> {
    let view = normalize(g.eye.xyz - in.p);
    let l = normalize(g.lamp.xyz - in.p);
    var n = normalize(in.n);
    if dot(n, view) < 0.0 {
        n = -n;
    }
    let k = lamp(in.p) * lit(in.p, vec3<f32>(0.0, 1.0, 0.0), in.clip.xy);
    let s = pow(max(dot(n, normalize(l + view)), 0.0), 22.0);
    let light = light_at(in.p.x);
    let c = vec3<f32>(0.03, 0.06, 0.05) * (0.3 + k) + mirror(reflect(-view, n), light) * 0.35 + light * s * 3.0 * k;
    return vec4<f32>(finish(c, roll(c)), 0.22 + 0.78 * min(1.0, s * 2.5));
}
