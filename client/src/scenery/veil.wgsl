// The veil of a portal film seen from inside (`scenery/veil.rs`): while the local player stands
// in the film of a portal, the screen swirls in its colour and style, thick at the edges and
// thin in the middle so that the view and the interface over it stay readable, as strong as
// `intensity`. Drawn over the world and under the interface, premultiplied. Keep the styles in
// sync with `FilmStyle`, as `film.wgsl`.

#import bevy_ui::ui_vertex_output::UiVertexOutput

struct VeilParams {
    // linear RGB, and the intensity in w, from 0 to 1
    color: vec4<f32>,
    // the time in seconds (still with the motion reduced), the style, 1 for the full look
    // (with the shaders) and 0 for the light one, the swirl's turn
    t: f32,
    style: u32,
    full: f32,
    swirl: f32,
}

@group(1) @binding(0) var<uniform> veil: VeilParams;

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

fn spectrum(x: f32) -> vec3<f32> {
    return clamp(abs(fract(x + vec3(0.0, 0.6667, 0.3333)) * 6.0 - 3.0) - 1.0, vec3(0.0), vec3(1.0));
}

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let strength = clamp(veil.color.w, 0.0, 1.0);
    if strength <= 0.0 {
        return vec4(0.0);
    }
    let col = veil.color.rgb;
    let t = veil.t;
    var oct = 2;
    if veil.full > 0.5 {
        oct = 4;
    }
    // From the middle of the screen, the height 1
    let aspect = in.size.x / max(in.size.y, 1.0);
    let p = vec2((in.uv.x - 0.5) * aspect, 0.5 - in.uv.y) * 2.0;
    let r = length(p);
    // The swirl: the angle turns more toward the middle, as the strength grows
    let a = atan2(p.y, p.x) + veil.swirl * (1.2 / (0.35 + r)) * strength;
    let s = vec2(cos(a), sin(a)) * r;
    var flow = fbm(s * 1.6 + vec2(t * 0.25, -t * 0.4), oct);
    var tint = col;
    var glow = 0.0;
    switch veil.style {
        case EMBER: {
            // heat rising
            flow = fbm(s * 1.4 + vec2(0.0, -t * 1.1) + flow, oct);
            tint = mix(col * 0.5, vec3(1.0, 0.78, 0.4), smoothstep(0.7, 1.0, flow));
        }
        case FROST: {
            // cold creeping in from the edges, crystals
            let crack = abs(fract(fbm(s * 3.0, oct) * 4.0) - 0.5);
            glow = smoothstep(0.08, 0.0, crack) * 0.8;
            tint = mix(col, vec3(1.0), 0.45);
        }
        case AURORA: {
            let band = sin(s.x * 2.5 + flow * 3.0 + t * 0.6);
            glow = smoothstep(0.6, 1.0, band) * 0.7;
        }
        case VERDANT: {
            flow = fbm(s * 1.1 + vec2(t * 0.15, t * 0.1) + flow, oct);
        }
        case PRISM: {
            tint = mix(col, spectrum(flow * 1.5 + t * 0.1 + r * 0.3), 0.6);
        }
        case ABYSS: {
            // a dark well, its stars falling inward
            tint = col * 0.6;
            let stars = smoothstep(0.985, 1.0, noise(s * 18.0 + vec2(0.0, t * 0.8)));
            glow = stars * 1.5;
        }
        case STORM: {
            let flash = smoothstep(0.92, 1.0, noise(vec2(t * 3.0, 0.5)));
            let arc = smoothstep(0.04, 0.0, abs(fbm(s * 2.2 + t * 0.8, oct) - 0.5));
            glow = arc * (0.6 + flash);
        }
        case GOLD: {
            let sparkle = smoothstep(0.97, 1.0, noise(s * 14.0 + t * 0.6));
            glow = sparkle * 1.4;
            tint = mix(col, vec3(1.0, 0.92, 0.6), 0.3);
        }
        default: {}
    }
    // Thick at the edges, thin in the middle: the view and the interface stay readable
    let edge = smoothstep(0.25, 1.35, r);
    let amount = strength * (0.18 + 0.62 * edge) * (0.55 + 0.45 * flow) + strength * glow * edge;
    let light = tint * (0.6 + 0.8 * flow) + vec3(glow);
    let alpha = clamp(amount, 0.0, 0.85);
    return vec4(light * alpha, alpha);
}
