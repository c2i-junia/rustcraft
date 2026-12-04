// The films of light of the portals of the mods (`scenery/films.rs`): a translucent sheet filling
// the opening of a portal, lit by itself and unfogged, animated, a look per style, with layers
// seen at depths behind it that move apart as the eye moves (parallax), and a glow where it
// meets its frame. Drawn premultiplied: the colour returned is the light it gives, the alpha
// how much of what lies behind it it hides. Keep the styles in sync with `FilmStyle`.

#import bevy_pbr::{forward_io::VertexOutput, mesh_view_bindings::{globals, view}}

struct FilmParams {
    // linear RGB, and a number of its own in w that shifts its noise
    color: vec4<f32>,
    // its centre, and 1 for the full look, 0 for the light one (without the shaders)
    centre: vec4<f32>,
    // the axes of its width and of its height, each with its half length in w, in blocks
    u_axis: vec4<f32>,
    v_axis: vec4<f32>,
    style: u32,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> film: FilmParams;

const EMBER: u32 = 0u;
const FROST: u32 = 1u;
const AURORA: u32 = 2u;
const VERDANT: u32 = 3u;
const PRISM: u32 = 4u;
const ABYSS: u32 = 5u;
const STORM: u32 = 6u;
const GOLD: u32 = 7u;

const TAU: f32 = 6.2831853;

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    let h = hash21(p);
    return vec2(h, hash21(p + h * 17.17 + 3.1));
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2(1.0, 0.0));
    let c = hash21(i + vec2(0.0, 1.0));
    let d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// From 0 to about 1.
fn fbm(p: vec2<f32>, octaves: i32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var q = p;
    for (var i = 0; i < octaves; i++) {
        sum += amp * noise(q);
        q = mat2x2<f32>(1.6, 1.2, -1.2, 1.6) * q + vec2(1.7, 9.2);
        amp *= 0.5;
    }
    return sum / (1.0 - pow(0.5, f32(octaves)));
}

// The nearest and second nearest distances to the points of a jittered grid, and the cell of
// the nearest.
struct Cells {
    f1: f32,
    f2: f32,
    cell: vec2<f32>,
}

fn voronoi(p: vec2<f32>, t: f32) -> Cells {
    let i = floor(p);
    let f = fract(p);
    var out = Cells(8.0, 8.0, vec2(0.0));
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let g = vec2(f32(x), f32(y));
            let h = hash22(i + g);
            let o = 0.5 + 0.4 * sin(t + TAU * h);
            let d = length(g + o - f);
            if d < out.f1 {
                out.f2 = out.f1;
                out.f1 = d;
                out.cell = i + g;
            } else if d < out.f2 {
                out.f2 = d;
            }
        }
    }
    return out;
}

// The light of a point drifting in each cell of `p` (cells of side 1): a bright core and a
// soft halo, of `size`, shown in a share `density` of the cells, twinkling.
fn motes(p: vec2<f32>, size: f32, density: f32, t: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let h = hash22(i);
    if h.x > density {
        return 0.0;
    }
    let at = 0.2 + 0.6 * hash22(i + 7.3);
    let d = length(f - at);
    let twinkle = 0.6 + 0.4 * sin(t * (2.0 + 3.0 * h.y) + h.x * 40.0);
    return (smoothstep(size, 0.0, d) + 0.35 * smoothstep(size * 4.0, 0.0, d)) * twinkle;
}

fn hue_shift(c: vec3<f32>, turns: f32) -> vec3<f32> {
    let k = vec3(0.57735);
    let a = turns * TAU;
    return c * cos(a) + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - cos(a));
}

fn spectrum(x: f32) -> vec3<f32> {
    return clamp(abs(fract(x + vec3(0.0, 0.6667, 0.3333)) * 6.0 - 3.0) - 1.0, vec3(0.0), vec3(1.0));
}

fn rotate(p: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
}

// What each style gives at `p` (blocks from the centre, y up), `q` (p over the half height),
// `slope` (how a point behind the film moves per block of depth), `t` (seconds): its colour and
// how much it hides, straight.
fn ember(p: vec2<f32>, q: vec2<f32>, slope: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let s = p * 0.9;
    let warp = vec2(fbm(s * 0.7 + vec2(0.0, -t * 0.5), oct), fbm(s * 0.7 + vec2(5.2, -t * 0.6), oct));
    let flow = fbm(s * 1.2 + warp * 1.6 + vec2(0.0, -t * 1.3), oct);
    let heat = flow + 0.3 * (1.0 - abs(q.x)) - 0.22 * q.y;
    // deep red embers, the colour of the film, and white-hot only at the hottest
    var c = mix(col * vec3(0.3, 0.06, 0.03), col * 1.1, smoothstep(0.3, 0.68, heat));
    c = mix(c, vec3(1.0, 0.78, 0.4) * 1.4, smoothstep(0.82, 1.05, heat));
    // a deeper fire behind, slower
    let deep = fbm((p + slope * 1.6) * 0.6 + vec2(3.0, -t * 0.7), oct);
    c += col * 0.35 * deep * deep;
    // sparks rising, and swaying
    var sparks = 0.0;
    for (var l = 0; l < 2; l++) {
        let d = 0.4 + f32(l) * 1.1;
        let sp = (p + slope * d) * (2.2 - f32(l) * 0.6) + vec2(sin(t * 0.7 + p.y) * 0.3, -t * (1.6 - f32(l) * 0.4));
        sparks += motes(sp, 0.07, 0.35, t * 3.0) / (1.0 + f32(l));
    }
    c += vec3(1.0, 0.72, 0.35) * sparks * 1.8;
    return vec4(c, 0.68 + 0.27 * smoothstep(0.3, 0.9, heat) + 0.2 * sparks);
}

fn frost(p: vec2<f32>, slope: vec2<f32>, view_xy: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let near = voronoi((p + slope * 0.3) * 1.5, t * 0.25);
    let far = voronoi((p + slope * 1.4) * 0.9 + 11.0, t * 0.15);
    let facet = hash21(near.cell);
    let lines = 1.0 - smoothstep(0.0, 0.07, near.f2 - near.f1);
    let far_lines = 1.0 - smoothstep(0.0, 0.1, far.f2 - far.f1);
    // each facet glints when the eye meets its angle
    let tilt = hash22(near.cell + 3.0) * 2.0 - 1.0;
    let glint = pow(max(0.0, sin(dot(view_xy, tilt) * 5.0 + facet * TAU + t * 0.6)), 14.0);
    let ice = mix(col, vec3(1.0), 0.55);
    var c = mix(col * 0.28, ice * 0.8, facet * 0.7);
    c += ice * far_lines * 0.35 + vec3(1.0) * lines * 0.75 + vec3(1.0) * glint * 1.6;
    let mist = fbm(p * 0.45 + vec2(t * 0.05, -t * 0.03), oct);
    c += ice * mist * 0.3;
    // snow motes falling slowly
    let snow = motes(p * 2.0 + vec2(sin(t * 0.4) * 0.5, t * 0.35), 0.06, 0.25, t);
    c += vec3(1.0) * snow;
    return vec4(c, 0.42 + 0.3 * lines + 0.25 * glint + 0.15 * facet + 0.2 * snow);
}

fn aurora(p: vec2<f32>, q: vec2<f32>, slope: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    var c = col * 0.08;
    var most = 0.0;
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        let at = p + slope * (0.3 + fi * 0.9);
        let bend = fbm(vec2(at.y * 0.3 - t * 0.12, fi * 3.1), oct) * 2.4;
        let band = sin(at.x * 0.8 + bend + t * (0.25 + 0.1 * fi) + fi * 2.1);
        let ribbon = smoothstep(0.55, 1.0, band);
        let streaks = 0.55 + 0.45 * noise(vec2(at.x * 7.0 + bend * 3.0, t * 0.6 + fi));
        let tint = hue_shift(col, -0.12 + 0.12 * fi);
        let height = 1.15 - 0.35 * q.y;
        c += tint * ribbon * streaks * height * (1.3 - 0.25 * fi);
        most = max(most, ribbon * streaks);
    }
    // a few far stars behind
    c += vec3(0.9, 0.95, 1.0) * motes((p + slope * 4.0) * 3.0, 0.05, 0.12, t) * 0.6;
    return vec4(c, 0.32 + 0.55 * most);
}

fn verdant(p: vec2<f32>, slope: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let flow = fbm(p * 0.7 + vec2(t * 0.12, t * 0.08) + fbm(p * 0.5 - t * 0.05, oct), oct);
    var c = mix(col * 0.25, col * 0.95, flow);
    // leaves turning as they drift, on two depths
    var leaves = 0.0;
    for (var l = 0; l < 2; l++) {
        let d = 0.3 + f32(l) * 1.2;
        let lp = (p + slope * d) * (1.2 - f32(l) * 0.35) + vec2(-t * 0.25, t * 0.18);
        let i = floor(lp);
        let h = hash22(i);
        if h.x < 0.45 {
            let local = rotate(fract(lp) - (0.3 + 0.4 * hash22(i + 5.0)), h.y * TAU + t * (0.6 + h.x));
            let leaf = smoothstep(0.32, 0.26, length(vec2(local.x * 2.3, local.y * 5.0)));
            let vein = smoothstep(0.03, 0.0, abs(local.y)) * leaf;
            leaves += (leaf * (0.6 + 0.4 * cos(t + h.y * 9.0)) + vein * 0.5) / (1.0 + f32(l) * 0.8);
        }
    }
    c = mix(c, mix(col, vec3(0.75, 1.0, 0.55), 0.35) * 1.2, clamp(leaves, 0.0, 1.0));
    // spores rising, glowing
    let spores = motes((p + slope * 0.8) * 2.4 + vec2(sin(t * 0.5 + p.y) * 0.4, -t * 0.45), 0.06, 0.3, t * 2.0);
    c += mix(col, vec3(1.0, 1.0, 0.7), 0.6) * spores * 1.6;
    return vec4(c, 0.58 + 0.25 * flow + 0.25 * clamp(leaves, 0.0, 1.0) + 0.2 * spores);
}

fn prism(p: vec2<f32>, q: vec2<f32>, view_xy: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let cells = voronoi(p * 0.9, t * 0.2);
    let shard = hash21(cells.cell);
    let edges = 1.0 - smoothstep(0.0, 0.06, cells.f2 - cells.f1);
    let r = length(q);
    let wobble = 0.15 * fbm(p * 1.1 + t * 0.1, oct);
    // each colour bent a little more than the last: the bands split as the eye moves
    let base = r * 1.3 - t * 0.18 + wobble + dot(view_xy, vec2(0.7, 0.45)) + shard * 0.35;
    let split = vec3(
        spectrum(base).r,
        spectrum(base + 0.04).g,
        spectrum(base + 0.08).b,
    );
    var c = mix(col * 0.9, split * 1.2, 0.6) * (0.55 + 0.45 * shard);
    c += vec3(1.0) * edges * 0.8;
    let sparkle = pow(max(0.0, sin(shard * 40.0 + t * 2.0 + dot(view_xy, vec2(6.0, 3.0)))), 24.0);
    c += vec3(1.0) * sparkle * 1.5;
    return vec4(c, 0.38 + 0.25 * edges + 0.15 * shard + 0.2 * sparkle);
}

fn abyss(p: vec2<f32>, q: vec2<f32>, slope: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let r = length(q);
    let a = atan2(q.y, q.x);
    // a slow vortex: arms winding into the centre
    let arms = 0.5 + 0.5 * sin(a * 3.0 + log(r + 0.05) * 5.0 + t * 0.6);
    let neb = fbm(rotate(p + slope * 3.0, t * 0.04) * 0.45 + 7.0, oct);
    var c = col * 0.04 + col * 0.5 * neb * neb * (0.6 + 0.6 * arms) * smoothstep(1.2, 0.1, r);
    // stars on three depths, the farthest the smallest
    for (var l = 0; l < 3; l++) {
        let d = 2.0 + f32(l) * 4.0;
        let sp = rotate(p + slope * d, t * (0.02 + 0.01 * f32(l))) * (2.0 + f32(l) * 1.5);
        c += mix(vec3(1.0), col, 0.3) * motes(sp, 0.05 / (1.0 + f32(l) * 0.5), 0.35, t) * (1.3 - 0.3 * f32(l));
    }
    // the heart of it, deep and bright
    c += mix(col, vec3(1.0), 0.4) * smoothstep(0.35, 0.0, r) * (0.5 + 0.3 * sin(t * 1.1));
    return vec4(c, 0.86);
}

fn storm(p: vec2<f32>, q: vec2<f32>, half: vec2<f32>, t: f32, oct: i32, col: vec3<f32>, seed: f32) -> vec4<f32> {
    let warp = vec2(fbm(p * 0.5 + vec2(t * 0.25, 0.0), oct), fbm(p * 0.5 + vec2(3.3, -t * 0.2), oct));
    let cloud = fbm(p * 0.8 + warp * 2.0 + vec2(-t * 0.35, 0.0), oct);
    // a flash now and then, flickering
    let beat = t * 0.65 + seed;
    let k = floor(beat);
    let since = fract(beat);
    let strikes = step(0.45, hash21(vec2(k, seed)));
    let flash = strikes * exp(-since * 7.0) * (0.6 + 0.4 * step(0.5, fract(since * 18.0)));
    // the bolt, jagged, down the film
    let x = (hash21(vec2(k, 3.0 + seed)) - 0.5) * half.x * 1.2 + (fbm(vec2(p.y * 2.5, k), oct) - 0.5) * 1.1;
    let d = abs(p.x - x);
    let bolt = smoothstep(0.07, 0.0, d) * flash;
    let glow = exp(-d * 2.5) * flash;
    let dark = mix(col * 0.12, mix(col, vec3(0.6, 0.65, 0.8), 0.5) * 0.6, cloud);
    var c = dark * (0.7 + 2.2 * flash * cloud) + vec3(1.0) * bolt * 3.0 + col * glow * 1.4;
    // a ripple of faint arcs crawling in the clouds
    let crawl = smoothstep(0.02, 0.0, abs(fbm(p * 1.6 + t * 0.4, oct) - 0.5)) * (0.3 + 0.7 * cloud);
    c += mix(col, vec3(1.0), 0.5) * crawl * 0.6;
    return vec4(c, 0.68 + 0.25 * cloud + 0.3 * flash);
}

fn gold(p: vec2<f32>, slope: vec2<f32>, t: f32, oct: i32, col: vec3<f32>) -> vec4<f32> {
    let shimmer = fbm(p * 0.8 + vec2(0.0, -t * 0.15), oct);
    var c = col * (0.18 + 0.35 * shimmer);
    var cover = 0.0;
    for (var l = 0; l < 2; l++) {
        let d = 0.25 + f32(l) * 1.0;
        let cp = (p + slope * d) * (1.7 - f32(l) * 0.4) + vec2(0.0, -t * (0.25 - 0.08 * f32(l)));
        let i = floor(cp);
        let h = hash22(i + f32(l) * 13.0);
        if h.x < 0.55 {
            let centre = 0.3 + 0.4 * hash22(i + 2.0);
            let spin = cos(t * (1.2 + h.y) + h.x * TAU);
            var local = fract(cp) - centre;
            local.x /= max(abs(spin), 0.12);
            let r = length(local);
            let disc = smoothstep(0.2, 0.17, r);
            let ring = smoothstep(0.025, 0.0, abs(r - 0.15));
            let glint = pow(max(spin, 0.0), 24.0);
            let face = mix(col, vec3(1.0, 0.92, 0.62), 0.45) * (0.45 + 0.55 * abs(spin));
            let fade = 1.0 / (1.0 + f32(l) * 0.7);
            c = mix(c, face + vec3(1.0, 0.95, 0.8) * ring * 0.6, disc * fade);
            c += vec3(1.0, 0.95, 0.75) * glint * disc * 2.0 * fade;
            cover = max(cover, disc * fade);
        }
    }
    c += mix(col, vec3(1.0), 0.5) * motes(p * 3.0 + vec2(0.0, -t * 0.5), 0.04, 0.2, t * 3.0) * 1.2;
    return vec4(c, 0.4 + 0.45 * cover + 0.15 * shimmer);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let full = film.centre.w > 0.5;
    let oct = select(2, 4, full);
    let t = globals.time + film.color.w * 37.0;
    let col = film.color.rgb;
    let u = film.u_axis.xyz;
    let v = film.v_axis.xyz;
    let n = normalize(cross(u, v));
    let rel = in.world_position.xyz - film.centre.xyz;
    let half = vec2(film.u_axis.w, film.v_axis.w);
    let p = vec2(dot(rel, u), dot(rel, v)) + film.color.w * 5.0;
    let local = vec2(dot(rel, u), dot(rel, v));
    let q = local / max(half.y, 0.5);
    // the way to the fragment in the frame of the film: a point `depth` blocks behind it is
    // seen where `slope * depth` moves it
    let to_frag = normalize(in.world_position.xyz - view.world_position);
    let tv = vec3(dot(to_frag, u), dot(to_frag, v), dot(to_frag, n));
    var slope = tv.xy / max(abs(tv.z), 0.35);
    if !full {
        slope = vec2(0.0);
    }

    var body: vec4<f32>;
    switch film.style {
        case EMBER: { body = ember(p, q, slope, t, oct, col); }
        case FROST: { body = frost(p, slope, tv.xy, t, oct, col); }
        case AURORA: { body = aurora(p, q, slope, t, oct, col); }
        case VERDANT: { body = verdant(p, slope, t, oct, col); }
        case PRISM: { body = prism(p, q, tv.xy, t, oct, col); }
        case ABYSS: { body = abyss(local, q, slope, t, oct, col); }
        case STORM: { body = storm(p, q, half, t, oct, col, film.color.w); }
        default: { body = gold(p, slope, t, oct, col); }
    }

    // a slow breath of the whole film
    let breath = 0.92 + 0.08 * sin(t * 1.3);
    // the glow where it meets its frame, white at the very edge
    let edge = max(min(half.x - abs(local.x), half.y - abs(local.y)), 0.0);
    let rim = exp(-edge * 3.5);
    let rim_light = mix(col, vec3(1.0), 0.35) * rim * 1.5 + vec3(1.0) * pow(rim, 6.0) * 0.8;
    // a swirl of light turning about the centre, beyond the style's own
    let r = length(q);
    let swirl = 0.5 + 0.5 * sin(atan2(q.y, q.x) * 2.0 - r * 4.0 + t * 1.1);
    let swirl_light = col * swirl * smoothstep(1.1, 0.2, r) * 0.18;

    // a player walking through sees it thin out instead of a wall of colour
    let plane = abs(dot(view.world_position - film.centre.xyz, n));
    let near = smoothstep(0.15, 1.2, plane);

    let alpha = clamp((body.a * breath + rim * 0.5) * near, 0.0, 0.95);
    let light = (body.rgb * breath + swirl_light) * alpha + rim_light * near;
    return vec4(light, alpha);
}
