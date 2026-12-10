// The volumes of the disasters, drawn by a pass of their own after the TAA (`volumes.rs`): one
// triangle over the screen, and for each pixel a march through each volume its ray crosses, the
// nearest first. A volume is a shape (its `kind`) filled with noise that turns and rises with
// the clock: the funnel of a tornado twisted about its leaning axis, the dust whirling at its
// foot, the wall cloud it hangs from, the rain behind it; the column of an eruption widening
// into its umbrella, glowing at its root, and the burning clouds rolling down its slopes. They
// are lit as the clouds of the sky around them, from the side of the sun or the moon through
// themselves, darker underneath, by the flashes of lightning, and give their own glow; then faded
// into the haze with their distance, and hidden by the world in front of them.

#import bevy_render::view::View

// `Volume` in `volumes.rs`
struct Volume {
    base: vec3<f32>,
    kind: u32,
    color: vec3<f32>,
    density: f32,
    emission: vec3<f32>,
    height: f32,
    // radius at the foot, radius at the top, spin (radians a second), seed
    radii: vec4<f32>,
    // top offset along x and z, rise speed, nothing
    extra: vec4<f32>,
    // bounding cylinder: middle x, middle z, radius, nothing
    bound: vec4<f32>,
}

// `VolumeParams` in `volumes.rs`
struct Params {
    // toward the sun or the moon, how much it shapes
    light: vec4<f32>,
    // the colour of a white cloud of the sky now, how overcast the sky is
    white: vec4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    // seconds, flash, glow brightness, nothing
    misc: vec4<f32>,
    // volumes, steps, light steps, octaves
    counts: vec4<u32>,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> volumes: array<Volume>;
#ifdef MULTISAMPLED
@group(0) @binding(3) var depth: texture_depth_multisampled_2d;
#else
@group(0) @binding(3) var depth: texture_depth_2d;
#endif

const FUNNEL: u32 = 0u;
const SKIRT: u32 = 1u;
const WALL_CLOUD: u32 = 2u;
const RAIN_SHAFT: u32 = 3u;
const COLUMN: u32 = 4u;
const BILLOW: u32 = 5u;

// `MOST_VOLUMES`
const MOST: u32 = 32u;

// The farthest end of a fog that hides all: in water, in lava
const SHORT_FOG: f32 = 64.0;
// The haze of their own the volumes fade into, whatever the render distance and the rain: they
// show far beyond the chunks, as the clouds of the sky do
const HAZE_START: f32 = 250.0;
const HAZE_END: f32 = 1400.0;
const HAZE_MOST: f32 = 0.75;
// The colour of the flash of lightning on a white cloud
const FLASH: vec3<f32> = vec3(0.75, 0.78, 1.0);
// How much the light leans forward through the volumes (Henyey-Greenstein)
const FORWARD: f32 = 0.35;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VertexOutput;
    out.position = vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    return out;
}

// --- Noise ------------------------------------------------------------------------------------

fn hash(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// From 0 to 1, of `octaves` octaves
fn fbm(p: vec3<f32>, octaves: u32) -> f32 {
    var sum = 0.0;
    var amplitude = 0.5;
    var total = 0.0;
    var q = p;
    for (var i = 0u; i < octaves; i++) {
        sum += amplitude * noise(q);
        total += amplitude;
        q = q * 2.03 + vec3(1.7, 9.2, 3.1);
        amplitude *= 0.5;
    }
    return sum / max(total, 1e-4);
}

fn rotate(v: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2(c * v.x - s * v.y, s * v.x + c * v.y);
}

// --- Shapes -----------------------------------------------------------------------------------

// What a volume holds at a point: how much of the light it stops per block, how much it glows,
// and how high in it the point is, from 0 to 1
struct Sample {
    density: f32,
    glow: f32,
    up: f32,
}

// The volume `v` at the world point `p`, its noise of `octaves` octaves.
fn sample_volume(v: Volume, p: vec3<f32>, octaves: u32) -> Sample {
    var out = Sample(0.0, 0.0, 0.0);
    // Around its foot, for the precision of the noise far from the origin
    let q = p - v.base;
    let t = q.y / v.height;
    if t < 0.0 || t > 1.0 {
        return out;
    }
    out.up = t;
    let time = params.misc.x;
    let seed = vec3(v.radii.w * 7.31, v.radii.w * 3.17, v.radii.w * 5.43);
    switch v.kind {
        case FUNNEL: {
            // Its axis leans from the foot toward the top, the more the higher
            let offset = q.xz - v.extra.xy * (t * t);
            // narrowing to a point at its foot
            let tip = 0.4 + 0.6 * smoothstep(0.0, 0.12, t);
            let radius = mix(v.radii.x, v.radii.y, pow(t, 2.2)) * tip;
            let dist = length(offset);
            if dist > radius * 1.35 {
                return out;
            }
            // Bands wound about the axis, turning
            let spun = rotate(offset, v.radii.z * time + q.y * 0.07);
            let cell = vec3(spun.x * 0.16, q.y * 0.045 - time * 0.35, spun.y * 0.16);
            let n = fbm(cell + seed, octaves);
            let edge = radius * (0.7 + 0.6 * n);
            let body = smoothstep(edge, edge * 0.55, dist);
            let ends = smoothstep(0.0, 0.06, t) * smoothstep(1.0, 0.8, t);
            out.density = v.density * body * ends * (0.55 + 0.9 * n);
        }
        case SKIRT: {
            // A cloud of dust and wreckage, thickest low and around the funnel
            let dist = length(q.xz);
            let outer = v.radii.y * (0.6 + 0.5 * t);
            if dist > outer {
                return out;
            }
            let spun = rotate(q.xz, v.radii.z * time);
            let cell = vec3(spun.x * 0.11, (q.y - time * v.extra.z) * 0.11, spun.y * 0.11);
            let n = fbm(cell + seed, octaves);
            let ring = smoothstep(v.radii.x * 0.3, v.radii.x * 1.2, dist);
            let ragged = dist + (n - 0.5) * outer * 0.5;
            let body = ring * smoothstep(outer, outer * 0.35, ragged) * pow(1.0 - t, 1.5);
            out.density = v.density * body * max(n * 1.7 - 0.3, 0.0);
        }
        case WALL_CLOUD: {
            // A broad lowered cloud, lower in its middle, its underside ragged, slowly turning
            let dist = length(q.xz);
            let radius = v.radii.x;
            if dist > radius {
                return out;
            }
            let spun = rotate(q.xz, v.radii.z * time);
            let n = fbm(vec3(spun.x * 0.025, q.y * 0.07, spun.y * 0.025) + seed, octaves);
            let under = 0.55 * smoothstep(radius * 0.15, radius, dist) + 0.3 * (n - 0.5);
            let over = 0.68 + 0.25 * n - 0.3 * smoothstep(radius * 0.5, radius, dist);
            let ragged = dist + (n - 0.5) * radius * 0.45;
            let body = smoothstep(under, under + 0.18, t) * smoothstep(over, over - 0.2, t)
                * smoothstep(radius, radius * 0.55, ragged);
            out.density = v.density * body * (0.35 + 1.3 * n);
        }
        case RAIN_SHAFT: {
            // Streaks of rain falling, slanted by the wind
            let dist = length(q.xz - v.extra.xy * t);
            let radius = v.radii.x;
            if dist > radius {
                return out;
            }
            // a curtain hanging from the cloud, ragged at its edges, in falling streaks
            let shape = fbm(vec3(q.x * 0.03, q.y * 0.01, q.z * 0.03) + seed, 2u);
            let ragged = dist + (shape - 0.5) * radius * 0.9;
            let streaks = noise(vec3(q.x * 0.09, q.y * 0.01 + time * v.extra.z * 0.01, q.z * 0.09) + seed);
            let body = smoothstep(radius, radius * 0.2, ragged) * smoothstep(1.0, 0.65, t);
            out.density = v.density * body * (0.35 + streaks);
        }
        case COLUMN: {
            // A plume rising from the crater, widening into its umbrella, drifting at the top
            let umbrella = smoothstep(0.7, 0.9, t);
            let radius = mix(mix(v.radii.x, v.radii.y, sqrt(t)), v.radii.y * 2.4, umbrella);
            let offset = q.xz - v.extra.xy * (t * t);
            let dist = length(offset);
            if dist > radius * 1.3 {
                return out;
            }
            let rise = q.y - time * v.extra.z;
            let n = fbm(vec3(offset.x * 0.05, rise * 0.05, offset.y * 0.05) + seed, octaves);
            let edge = radius * (0.65 + 0.65 * n);
            // the umbrella's top is rounded, its underside flat
            let top = smoothstep(1.0, 0.86 + 0.08 * n, t);
            let body = smoothstep(edge, edge * 0.45, dist) * top;
            out.density = v.density * body * (0.45 + n);
            out.glow = exp(-q.y / max(v.height * 0.025, 4.0)) * (0.4 + 1.2 * n);
        }
        case BILLOW: {
            // A burning cloud rolling on the ground: a squat dome boiling up
            let shape = vec3(q.x / v.radii.x, q.y / v.height, q.z / v.radii.x);
            let rise = q.y - time * v.extra.z;
            let n = fbm(vec3(q.x * 0.08, rise * 0.08, q.z * 0.08) + seed, octaves);
            let extent = length(shape) + 0.45 * (n - 0.5);
            let body = smoothstep(1.0, 0.55, extent);
            out.density = v.density * body * (0.5 + n);
            out.glow = exp(-q.y / 3.0) * n;
        }
        default: {}
    }
    return out;
}

// --- Rays -------------------------------------------------------------------------------------

// Where the ray from `origin` along `dir` enters and leaves the upright cylinder of `v`, if it
// does (`x < y`).
fn span_of(v: Volume, origin: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
    let miss = vec2(1.0, 0.0);
    let oc = origin.xz - v.bound.xy;
    let radius = v.bound.z;
    let a = dot(dir.xz, dir.xz);
    let b = dot(oc, dir.xz);
    let c = dot(oc, oc) - radius * radius;
    var near = 0.0;
    var far = 1e9;
    if a > 1e-8 {
        let h = b * b - a * c;
        if h < 0.0 {
            return miss;
        }
        let s = sqrt(h);
        near = (-b - s) / a;
        far = (-b + s) / a;
    } else if c > 0.0 {
        return miss;
    }
    let low = v.base.y;
    let high = v.base.y + v.height;
    if abs(dir.y) > 1e-6 {
        let ta = (low - origin.y) / dir.y;
        let tb = (high - origin.y) / dir.y;
        near = max(near, min(ta, tb));
        far = min(far, max(ta, tb));
    } else if origin.y < low || origin.y > high {
        return miss;
    }
    return vec2(max(near, 0.0), far);
}

// How much of the light reaches `p` in `v` through the volume itself.
fn light_through(v: Volume, p: vec3<f32>, up: f32) -> f32 {
    let steps = params.counts.z;
    if steps == 0u {
        // Guessed: the higher in the volume, the more light
        return mix(0.4, 1.0, up);
    }
    let toward = params.light.xyz;
    let stride = clamp(v.height * 0.07, 2.0, 10.0);
    var optical = 0.0;
    for (var i = 1u; i <= steps; i++) {
        let got = sample_volume(v, p + toward * stride * (f32(i) - 0.5), 2u);
        optical += got.density * stride;
    }
    return exp(-optical);
}

fn phase(cosine: f32) -> f32 {
    let g = FORWARD;
    let k = 1.0 + g * g - 2.0 * g * cosine;
    return (1.0 - g * g) / (k * sqrt(k));
}

// How much the chunks' fog hides what is `dist` away: 0 without fog.
fn chunk_fog(dist: f32) -> f32 {
    if params.fog_color.w < 0.5 {
        return 0.0;
    }
    if params.fog_color.w > 1.5 {
        return smoothstep(params.fog.x, params.fog.y, dist);
    }
    return clamp((dist - params.fog.x) / max(params.fog.y - params.fog.x, 1e-3), 0.0, 1.0);
}

// How much the haze hides a volume `dist` away: it fades into what is behind it, the sky or
// the world already fogged. A short fog hides all.
fn haze(dist: f32) -> f32 {
    if params.fog_color.w < 0.5 {
        return 0.0;
    }
    if params.fog.y <= SHORT_FOG {
        return clamp((dist - params.fog.x) / max(params.fog.y - params.fog.x, 1e-3), 0.0, 1.0);
    }
    return smoothstep(HAZE_START, HAZE_END, dist) * HAZE_MOST;
}

fn world_at(ndc: vec2<f32>, z: f32) -> vec3<f32> {
    let p = view.world_from_clip * vec4(ndc, z, 1.0);
    return p.xyz / p.w;
}

// Interleaved gradient noise: a different start for neighbouring pixels, so that the steps blur
// into a fine grain rather than bands.
fn dither(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let z = textureLoad(depth, pixel, 0);
    let uv = (position.xy - view.viewport.xy) / view.viewport.zw;
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let origin = view.world_position;
    let dir = normalize(world_at(ndc, 1.0) - origin);
    // How far the world is, and how much of what lies behind it shows through its fog
    var scene = 1e9;
    var through = 1.0;
    if z > 0.0 {
        scene = length(world_at(ndc, z) - origin);
        through = chunk_fog(scene);
    }

    // The volumes the ray crosses, nearest first
    var spans: array<vec3<f32>, MOST>;
    var crossed = 0u;
    let count = min(params.counts.x, MOST);
    for (var i = 0u; i < count; i++) {
        let span = span_of(volumes[i], origin, dir);
        if span.x >= span.y || (span.x > scene && through < 0.001) {
            continue;
        }
        var at = crossed;
        while at > 0u && spans[at - 1u].x > span.x {
            spans[at] = spans[at - 1u];
            at -= 1u;
        }
        spans[at] = vec3(span, f32(i));
        crossed += 1u;
    }
    if crossed == 0u {
        return vec4(0.0);
    }

    let jitter = dither(position.xy);
    let steps = max(params.counts.y, 1u);
    let octaves = params.counts.w;
    let toward = params.light.xyz;
    let overcast = params.white.w;
    // the light of the side of the sun, less under the overcast, brighter against it
    let direct = params.light.w * (1.0 - 0.8 * overcast) * 0.5 * phase(dot(dir, toward));
    let ambient = 0.5 + 0.2 * overcast;
    let flash = FLASH * params.misc.y * 0.6;
    var light = vec3(0.0);
    var transmittance = 1.0;
    for (var k = 0u; k < crossed; k++) {
        let v = volumes[u32(spans[k].z)];
        let near = spans[k].x;
        let far = spans[k].y;
        let dt = (far - near) / f32(steps);
        var gathered = vec3(0.0);
        var passed = 1.0;
        for (var s = 0u; s < steps; s++) {
            let t = near + dt * (f32(s) + jitter);
            // what lies behind the world shows only as much as its fog lets it
            let behind = select(1.0, through, t > scene);
            if behind < 0.001 {
                break;
            }
            let p = origin + dir * t;
            let got = sample_volume(v, p, octaves);
            if got.density <= 1e-4 {
                continue;
            }
            let shade = light_through(v, p, got.up);
            let lit = ambient * mix(0.55, 1.0, got.up) + direct * shade;
            var color = v.color * (params.white.rgb * lit + flash);
            let absorbed = 1.0 - exp(-got.density * dt);
            color *= absorbed;
            // the glow shows where there is matter to glow
            color += v.emission * got.glow * params.misc.z * min(got.density * dt * 4.0, 1.0);
            gathered += passed * color * behind;
            passed *= mix(1.0, 1.0 - absorbed, behind);
            if passed < 0.01 {
                break;
            }
        }
        // The haze between the eye and the volume
        let mist = haze(near);
        gathered *= 1.0 - mist;
        passed = mix(passed, 1.0, mist);
        light += transmittance * gathered;
        transmittance *= passed;
        if transmittance < 0.01 {
            break;
        }
    }
    return vec4(light, 1.0 - transmittance);
}
