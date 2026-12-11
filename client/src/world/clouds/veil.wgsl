// The sea of clouds of a veil (`veil.rs`, `veil_render.rs`): a triangle over the screen whose
// rays march through the clouds up to the depth of the opaque world. The clouds are a height
// field: the masses (a low noise turned around the well, the gyre), the heads on them (a
// billowing noise rolled by a flow map), the tongues of mist against the rock (from the
// distance to it in the field of the well); under them, an underside with lobes hanging from
// it, higher under the valleys, where the clouds are thinner. A ray first looks for
// the envelope by large steps, then integrates small ones, lit by the sun or the moon through
// the thickness of the clouds above the step. The colour comes premultiplied by how much the
// clouds hide what is behind; the depth written is that of where they hide most of it, so that
// what the transmissive and transparent passes draw behind stays under them.
// `docs/rfcs/living-veil.md` says what it is for.
//
// With `SHADE_MAP`, the same clouds make the shade map of the sea instead (`shade_map`): how
// thick they are along the light over each column, which the chunks under the veil are lit by
// (`chunk.wgsl`) and the rays of light under it are marched through (`shafts`).

#import bevy_render::view::View
#import bevy_render::globals::Globals

// Keep in sync with `VeilParams`
struct VeilParams {
    area: vec4<f32>,
    heights: vec4<f32>,
    gyre: vec4<f32>,
    flow: vec4<f32>,
    light: vec4<f32>,
    sun: vec4<f32>,
    sky_top: vec4<f32>,
    sky_under: vec4<f32>,
    fog_color: vec4<f32>,
    fog: vec4<f32>,
    steps: vec4<u32>,
    shade: vec4<f32>,
    rays: vec4<f32>,
    bubble: vec4<f32>,
}

#ifndef SHADE_MAP
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> globals: Globals;
#endif
@group(0) @binding(2) var<uniform> veil: VeilParams;
@group(0) @binding(3) var noise_texture: texture_2d<f32>;
@group(0) @binding(4) var noise_sampler: sampler;
#ifndef SHADE_MAP
@group(0) @binding(5) var cube_texture: texture_3d<f32>;
@group(0) @binding(6) var cube_sampler: sampler;
#endif
@group(0) @binding(7) var field_texture: texture_2d<f32>;
@group(0) @binding(8) var field_sampler: sampler;
#ifndef SHADE_MAP
#ifdef MULTISAMPLED
@group(0) @binding(9) var depth_texture: texture_depth_multisampled_2d;
#else
@group(0) @binding(9) var depth_texture: texture_depth_2d;
#endif
// The shade map of the sea, if it has one (`veil.shade.x`)
@group(0) @binding(10) var shade_texture: texture_2d<f32>;
#endif

// How dense the clouds are, per block
const DENSITY: f32 = 0.2;
// How far the masses rise over the veil's top and sink under it, in blocks, and how high their
// heads billow
const MASS_HIGH: f32 = 6.0;
const MASS_LOW: f32 = -19.0;
const HEADS: f32 = 28.0;
// How high the tongues of mist climb the rock, and how fast they fall off away from it
const TONGUE: f32 = 20.0;
const TONGUE_REACH: f32 = 10.0;
// The size of the stretches of wall the tongues climb more or less, in blocks a texture
const TONGUE_SCALE: f32 = 300.0;
// The haze over the clouds far off: where it starts and is most, in blocks, how much it
// hides then, and how bright it is under the physical sky, from the light of the sky
const HAZE_START: f32 = 250.0;
const HAZE_END: f32 = 1400.0;
const HAZE_MOST: f32 = 0.65;
const HAZE_SKY: f32 = 1.6;
// The farthest end of a fog that hides all, in water, in lava or in the sea
const SHORT_FOG: f32 = 16.0;
// Where the sea starts fading out toward the end of the chunks shown, as a part of the way to it
const SHOWN_FADE: f32 = 0.8;
// How dense the mist of the tongues is, as a part of the clouds'
const MIST: f32 = 0.22;
// The size of the masses and of the heads, in blocks a texture
const MASS_SCALE: f32 = 420.0;
const HEAD_SCALE: f32 = 140.0;
const HEAD_FINE_SCALE: f32 = 55.0;
// The size of the eroding noise, in blocks a texture, and how far from the eye it erodes
const EROSION_SCALE: f32 = 22.0;
const EROSION_NEAR: f32 = 160.0;
const EROSION_FAR: f32 = 260.0;
// The underside of the clouds: how far over the veil's bottom it rises under the valleys, how
// low the rounded lobes under it hang, in blocks, and their size, in blocks a texture
const UNDER_RISE: f32 = 8.0;
const LOBES: f32 = 14.0;
const LOBE_SCALE: f32 = 300.0;
// How thick the clouds are at least, from their base (without the heads) down to their
// underside, in blocks: the underside rises under the valleys only as far as leaves that much,
// so that the sea has no thin spot to see through, from over it nor from under it
const LEAST_DEPTH: f32 = 30.0;
// How much denser than at their faces the clouds are deep in them, `CORE_FROM` to `CORE_ALL`
// blocks from both their top and their underside, where neither the erosion nor the light of
// their faces is seen: past their eroded faces, nothing shows through them
const CORE: f32 = 1.5;
const CORE_FROM: f32 = 6.0;
const CORE_ALL: f32 = 14.0;
// How far the light of the sky and the sun comes down into the clouds, in blocks: their
// underside is the brighter the thinner they are over it
const SEEP: f32 = 18.0;
// How deep under their top the clouds start to look as their underside does, and from how
// deep they look all so: grey, lit through the clouds over them. Over it, lit as their tops.
// Deep enough that the tops seen from above keep their look
const DEEP_FROM: f32 = 12.0;
const DEEP_ALL: f32 = 26.0;
// How far over the underside its lobes shape the clouds' light, in blocks
const LOBE_REACH: f32 = 10.0;
// The faint glow of the depths through the bottom of the valleys at night
const NIGHT_GLOW: vec3<f32> = vec3(0.10, 0.75, 0.60);
// How little of what is behind the clouds lets through where their depth is written
const COVERED: f32 = 0.3;

struct Drawn {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

struct Ray {
    origin: vec3<f32>,
    dir: vec3<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}

fn rotate(p: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2(c * p.x - s * p.y, s * p.x + c * p.y);
}

fn noise(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(noise_texture, noise_sampler, uv, 0.0);
}

// The field of the well at the column `xz`: how much of the sea there is, the distance to the
// rock, the height of the rock.
fn field(xz: vec2<f32>) -> vec3<f32> {
    let uv = (xz - veil.area.xy) / veil.area.zw;
    let f = textureSampleLevel(field_texture, field_sampler, uv, 0.0);
    return vec3(f.r, f.g * veil.heights.w, veil.heights.y + f.b * 255.0);
}

// The masses at `xz`, turned around the well with the gyre: from 0 in the valleys to 1 on
// the masses.
fn cover_at(xz: vec2<f32>) -> f32 {
    let q = rotate(xz - veil.gyre.xy, -veil.gyre.w);
    let mass = noise(q / MASS_SCALE + vec2(0.37, 0.11)).b;
    return smoothstep(0.3, 0.72, mass);
}

// The heads at `xz`: a billowing noise turned faster near the middle of the well than at its
// walls, in two phases half a cycle apart, each faded in and out so that neither wraps around
// while seen.
fn billow_at(xz: vec2<f32>) -> f32 {
    let p = xz - veil.gyre.xy;
    let r = length(p);
    let radius = max(veil.gyre.z, 1.0);
    let spin = 2.0 * sin(3.14159 * clamp(r, 0.0, radius) / radius) / max(r, 24.0);
    let cycle = veil.flow.y;
    let a = veil.flow.x;
    let b = fract(a + 0.5);
    let weight = 1.0 - abs(2.0 * a - 1.0);
    let qa = rotate(p, -spin * a * cycle) + vec2(13.0, 7.0);
    let qb = rotate(p, -spin * b * cycle) + vec2(-29.0, 41.0);
    let ga = noise(qa / HEAD_SCALE).g * 0.65 + noise(qa / HEAD_FINE_SCALE + 0.5).g * 0.35;
    let gb = noise(qb / HEAD_SCALE).g * 0.65 + noise(qb / HEAD_FINE_SCALE + 0.5).g * 0.35;
    return mix(gb, ga, weight);
}

// How high the tongues of mist climb at `xz`, `distance` from the rock: more on some stretches
// of the wall than others, which turn with the gyre.
fn tongues(xz: vec2<f32>, distance: f32) -> f32 {
    let q = rotate(xz - veil.gyre.xy, -veil.gyre.w);
    let stretch = noise(q / TONGUE_SCALE + vec2(0.61, 0.27)).r;
    return TONGUE * exp(-distance / TONGUE_REACH) * (0.35 + 0.65 * smoothstep(0.3, 0.75, stretch));
}

struct Envelope {
    // The top of the clouds, the heads on the masses and the tongues, and the height over which
    // they are the thin mist of a tongue
    top: f32,
    mist: f32,
    // how much of the sea there is (`field`)
    sea: f32,
    // the underside of the clouds
    under: f32,
}

// The base of the clouds at `xz`, without the heads: cheaper, for the search and the light. In
// `z`, how much of it the tongues raised.
fn base_at(xz: vec2<f32>) -> vec3<f32> {
    let f = field(xz);
    let cover = cover_at(xz);
    let tongue = tongues(xz, f.y) * f.x;
    let base = veil.heights.x + mix(MASS_LOW, MASS_HIGH, cover) + tongue;
    // Out of the sea, the clouds sink under its bottom
    return vec3(mix(veil.heights.y - 8.0, base, f.x), cover * f.x, tongue);
}

// The underside of the clouds at `xz`, `base` (`base_at`) their base there: on the veil's
// bottom under the masses, higher under the valleys, the clouds thinner there, and lobes
// hanging from it that turn with the gyre; never less than `LEAST_DEPTH` under their base.
fn under_at(xz: vec2<f32>, base: vec3<f32>) -> f32 {
    let q = rotate(xz - veil.gyre.xy, -veil.gyre.w);
    let lobe = smoothstep(0.32, 0.72, noise(q / LOBE_SCALE + vec2(0.83, 0.19)).r);
    let under = veil.heights.y + UNDER_RISE * (1.0 - base.y) + LOBES * (1.0 - lobe);
    return min(under, base.x - LEAST_DEPTH);
}

fn envelope(xz: vec2<f32>) -> Envelope {
    let base = base_at(xz);
    let heads = HEADS * (0.25 + 0.75 * base.y) * pow(billow_at(xz), 1.6) * step(0.01, base.y);
    let top = base.x + heads;
    return Envelope(top, top - base.z, field(xz).x, under_at(xz, base));
}

// The clouds part around the player's camera (`VeilParams::bubble`), in a bubble taller than
// wide whose ragged edge swirls slowly. It only shows where it meets them: nothing parts while
// the player is away from the clouds, and only around them as they go through.
const BUBBLE_RADIUS: f32 = 9.0;
const BUBBLE_STRETCH: f32 = 1.5;
// How far `p` is from the middle of the bubble, in its radii: under 1 inside
fn bubble(p: vec3<f32>) -> f32 {
    let d = p - veil.bubble.xyz;
    return length(vec3(d.x, d.y / BUBBLE_STRETCH, d.z)) / BUBBLE_RADIUS;
}
// How much of the clouds the bubble leaves at `p`: none in it, all out of it
fn unparted(p: vec3<f32>) -> f32 {
    if veil.bubble.w <= 0.0 {
        return 1.0;
    }
    let b = bubble(p);
    if b > 1.6 {
        return 1.0;
    }
    let d = p.xz - veil.bubble.xz;
    let q = rotate(d, veil.gyre.w * 6.0) / 9.0 + vec2(0.41, 0.93) + p.y / 37.0;
    let ragged = 0.85 + 0.35 * noise(q).r;
    return smoothstep(ragged * 0.8, ragged * 1.1, b);
}

// How dense the clouds are at `p` in `env`, without the erosion near the eye: softly from
// their top down and from their underside up, the tongues a thin mist.
fn cloud_density(p: vec3<f32>, env: Envelope) -> f32 {
    return smoothstep(0.0, 3.5, env.top - p.y) * smoothstep(0.0, 3.0, p.y - env.under)
        * mix(1.0, MIST, smoothstep(env.mist, env.mist + 4.0, p.y)) * DENSITY * unparted(p);
}

// The highest the clouds can be at `xz` given their base: the heads at their tallest.
fn ceiling_at(base: vec3<f32>) -> f32 {
    return base.x + HEADS * (0.25 + 0.75 * base.y) + 4.0;
}

// The thickness of cloud `w` blocks long around `s` blocks from `p` toward the light `l`, from
// the base of the clouds there and a part of their heads.
fn light_tap(p: vec3<f32>, l: vec3<f32>, s: f32, w: f32) -> f32 {
    let q = p + l * s;
    let b = base_at(q.xz);
    let thick = b.x + HEADS * (0.25 + 0.75 * b.y) * 0.4 - q.y;
    return DENSITY * w * smoothstep(0.0, 6.0, thick);
}

fn hg(mu: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(1.0 + g2 - 2.0 * g * mu, 1.5);
}

// A strong lobe forward and a weak one back.
fn phase(mu: f32, g: f32) -> f32 {
    return mix(hg(mu, g), hg(mu, -0.2), 0.3);
}

// How much light reaches `p` past the rock, toward the light: the heights of the rock in the
// field, marched at growing steps; soft, the more the farther the rock.
fn rock_shadow(p: vec3<f32>) -> f32 {
    let l = veil.light.xyz;
    if l.y <= 0.02 {
        return 1.0;
    }
    var shade = 0.0;
    for (var i = 1; i <= 12; i++) {
        let s = f32(i * i) * 1.6;
        let q = p + l * s;
        if q.y > veil.heights.z + 260.0 {
            break;
        }
        let rock = field(q.xz).z;
        shade = max(shade, (rock - q.y) / (2.0 + s * 0.08));
    }
    return 1.0 - smoothstep(0.0, 1.0, shade);
}

#ifdef SHADE_MAP
// The side of the shade map, in texels: `SHADE_MAP_SIZE`
const SHADE_MAP_SIZE: f32 = 128.0;
// How many steps the light is marched through the clouds over a column, from the veil's bottom
// up to this far over its top, where the heads end
const SHADE_STEPS: i32 = 12;
const SHADE_OVER: f32 = 36.0;

// The shade map, a texel per column of the field: in red, how thick the clouds are along the
// light from the veil's bottom up through the sea (their optical depth, without the erosion
// near the eye); in green, how much of the light the rock lets reach the sea's top there
// (`rock_shadow`).
@fragment
fn shade_map(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let xz = veil.area.xy + position.xy / SHADE_MAP_SIZE * veil.area.zw;
    let l = veil.light.xyz;
    let rise = max(l.y, 0.05);
    let bottom = veil.heights.y;
    let dy = (veil.heights.x + SHADE_OVER - bottom) / f32(SHADE_STEPS);
    var tau = 0.0;
    for (var i = 0; i < SHADE_STEPS; i++) {
        let y = bottom + (f32(i) + 0.5) * dy;
        let p = vec3(xz.x + l.x * (y - bottom) / rise, y, xz.y + l.z * (y - bottom) / rise);
        tau += cloud_density(p, envelope(p.xz)) * dy / rise;
    }
    let up = (veil.heights.x - bottom) / rise;
    let top = vec3(xz.x + l.x * up, veil.heights.x, xz.y + l.z * up);
    return vec4(tau, rock_shadow(top), 0.0, 1.0);
}
#else
// How far under the veil the rays of light are marched, in blocks
const RAYS_REACH: f32 = 160.0;

// How much of the light of the sun reaches `p` through the sea, from its shade map: from the
// thickness of the clouds over it, all where they are thin, down to `veil.shade.z` where they
// are thick, as much as the patches show (none at night: the even light), times the shade of
// the rock. Under the veil, all the clouds are over `p`; in them, the part over it. 1 over the
// sea, and without a shade map. `veil_sun` in `chunk.wgsl` is the same.
fn sun_through(p: vec3<f32>) -> f32 {
    if veil.shade.y <= 0.0 || p.y > veil.heights.z {
        return 1.0;
    }
    let l = veil.light.xyz;
    let q = p.xz + l.xz * (max(veil.heights.y - p.y, 0.0) / max(l.y, 0.05));
    let uv = (q - veil.area.xy) / veil.area.zw;
    // past the field, the light comes through the rock around the well
    var map = vec2(1e3, 0.0);
    if all(uv >= vec2(0.0)) && all(uv <= vec2(1.0)) {
        map = textureSampleLevel(shade_texture, field_sampler, uv, 0.0).rg;
    }
    let over = clamp((veil.heights.x - p.y) / max(veil.heights.x - veil.heights.y, 1.0), 0.0, 1.0);
    let thin = 1.0 - smoothstep(veil.shade.x, veil.shade.y, map.x * over);
    return mix(veil.shade.z, 1.0, thin * veil.shade.w) * mix(1.0, map.y, over);
}

// The colour of the underside of the clouds at `p`, seen from under it: the grey of the sky's
// light on it, and the light of the sun or the moon that comes through the clouds, from
// `UNDERSIDE_DIM` where they are thick to `UNDERSIDE_LIT` where they are thin (`sun_through`,
// half of it without a shade map). Both are the more where the clouds are thin over `p`
// (`thick` blocks of them), the more on the flanks of the lobes than under them, and the sun's
// on the flanks turned toward it, the more the lower it is. `n` is the normal of the underside
// (`under_normal`).
const UNDERSIDE_DIM: f32 = 0.07;
const UNDERSIDE_LIT: f32 = 0.45;
fn underside(p: vec3<f32>, n: vec3<f32>, thick: f32) -> vec3<f32> {
    var through = 0.5;
    if veil.shade.y > 0.0 {
        through = clamp((sun_through(p) - veil.shade.z) / max(1.0 - veil.shade.z, 1e-3), 0.0, 1.0);
    }
    let thin = exp(-max(thick, 0.0) / SEEP);
    // 0 under a lobe, 1 on an upright flank
    let side = clamp(1.0 + n.y, 0.0, 1.0);
    let sunward = max(dot(normalize(n.xz + 1e-4), normalize(veil.light.xz + 1e-4)), 0.0) * side;
    let grey = dot(veil.sky_under.rgb, vec3(0.3, 0.59, 0.11)) * 1.3
        * (0.4 + 0.6 * side + 0.5 * thin);
    return vec3(grey) + veil.sun.rgb * veil.light.w * mix(UNDERSIDE_DIM, UNDERSIDE_LIT, through)
        * (0.25 + 1.3 * thin + sunward * (0.9 + 1.5 * (1.0 - veil.light.y)));
}

// The underside of the clouds at `xz` (`under_at`).
fn under_here(xz: vec2<f32>) -> f32 {
    return under_at(xz, base_at(xz));
}

// The normal of the underside of the clouds at `xz`, down and out of them.
fn under_normal(xz: vec2<f32>) -> vec3<f32> {
    let e = 3.0;
    return normalize(vec3(
        under_here(xz + vec2(e, 0.0)) - under_here(xz - vec2(e, 0.0)),
        -2.0 * e,
        under_here(xz + vec2(0.0, e)) - under_here(xz - vec2(0.0, e)),
    ));
}

// The light of the sun the haze under the sea scatters toward the eye along `ray`, up to the
// world `scene` blocks away, the veil's bottom or `RAYS_REACH`: rays of light where it comes
// through the thin parts of the clouds, the even light left under the thick ones scattering
// none, so that the haze is not milky. None over the veil, nor without the sun.
fn shafts(ray: Ray, scene: f32, jitter: f32) -> vec3<f32> {
    let steps = u32(veil.rays.x);
    let l = veil.light.xyz;
    // fading out as the eye nears the veil's bottom, not at once on it
    let under = 1.0 - smoothstep(veil.heights.y - 8.0, veil.heights.y, ray.origin.y);
    if steps == 0u || veil.shade.y <= 0.0 || veil.shade.w <= 0.0 || l.y < 0.05 || under <= 0.0 {
        return vec3(0.0);
    }
    var far = min(scene, RAYS_REACH);
    if ray.dir.y > 1e-4 {
        far = min(far, (veil.heights.y - ray.origin.y) / ray.dir.y);
    }
    let ds = far / f32(steps);
    var lit = 0.0;
    for (var i = 0u; i < steps; i++) {
        let p = ray.origin + ray.dir * ((f32(i) + jitter) * ds);
        lit += max(sun_through(p) - veil.shade.z, 0.0);
    }
    // the forward lobe alone: shafts toward the sun, not a milk looking down
    return veil.sun.rgb * veil.light.w * veil.rays.y * hg(dot(ray.dir, l), 0.6) * lit * ds * under;
}

// A number in [0, 1) for the pixel, the same each frame without TAA, scattered over the
// frames with it.
fn dither(pixel: vec2<f32>) -> f32 {
    var at = pixel;
    if (veil.steps.w & 2u) != 0u {
        at += 5.588238 * f32(globals.frame_count % 64u);
    }
    return fract(52.9829189 * fract(dot(at, vec2(0.06711056, 0.00583715))));
}

// How much the chunks' fog hides what is `distance` away: 0 without fog.
fn chunk_fog(distance: f32) -> f32 {
    if veil.fog_color.w < 0.5 {
        return 0.0;
    }
    if veil.fog_color.w > 1.5 {
        // the physical sky's: the chunks fade into the sky (`chunk.wgsl`)
        return smoothstep(veil.fog.x, veil.fog.y, distance);
    }
    return clamp((distance - veil.fog.x) / max(veil.fog.y - veil.fog.x, 1e-3), 0.0, 1.0);
}

// How far along the ground the chunks are shown, in blocks, 0 if it is not known: no farther than
// the render distance, nor than the end of the fog that hides them. The rock around the sea ends
// there, so a sea beyond it would float in the sky.
fn shown_reach() -> f32 {
    var reach = veil.fog.z;
    if veil.fog_color.w > 0.5 && veil.fog.y > SHORT_FOG {
        reach = select(veil.fog.y, min(reach, veil.fog.y), reach > 0.0);
    }
    return reach;
}

// How much of the sea `across` blocks away along the ground has faded out toward the end of the
// chunks shown.
fn far_fade(across: f32) -> f32 {
    let reach = shown_reach();
    if reach <= 0.0 {
        return 0.0;
    }
    return smoothstep(reach * SHOWN_FADE, reach, across);
}

// The point of the view at `ndc` and depth `depth`, in the world.
fn world_at(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let p = view.world_from_clip * vec4(ndc, depth, 1.0);
    return p.xyz / p.w;
}

// The depth of the point `t` along `ray`, as the view's.
fn depth_at(ray: Ray, t: f32) -> f32 {
    let clip = view.clip_from_world * vec4(ray.origin + ray.dir * t, 1.0);
    return clip.z / clip.w;
}

// Where `ray` enters and leaves the box from `lo` to `hi`, if it does.
fn box_span(ray: Ray, lo: vec3<f32>, hi: vec3<f32>) -> vec2<f32> {
    let inv = 1.0 / select(ray.dir, vec3(1e-6), abs(ray.dir) < vec3(1e-6));
    let a = (lo - ray.origin) * inv;
    let b = (hi - ray.origin) * inv;
    let near = min(a, b);
    let far = max(a, b);
    return vec2(max(max(near.x, near.y), max(near.z, 0.0)), min(min(far.x, far.y), far.z));
}

@fragment
fn fragment(@builtin(position) position: vec4<f32>) -> Drawn {
    let pixel = vec2<i32>(position.xy);
#ifdef MULTISAMPLED
    let depth = textureLoad(depth_texture, pixel, 0);
#else
    let depth = textureLoad(depth_texture, pixel, 0);
#endif
    let uv = (position.xy - view.viewport.xy) / view.viewport.zw;
    let ndc = vec2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let origin = view.world_position;
    let ray = Ray(origin, normalize(world_at(ndc, 1.0) - origin));
    // How far the opaque world is along the ray, and how much of the clouds behind it show:
    // the world drawn in the fog is the fog's colour, as the sky behind it, so the clouds show
    // through it as much as it is fogged. A sea seen from far above needs it, its masses being
    // farther than the chunks the fog ends with
    let fogged = veil.fog_color.w > 0.5;
    var scene = 1e6;
    var through = 1.0;
    if depth > 0.0 {
        scene = length(world_at(ndc, depth) - origin);
        through = chunk_fog(scene);
    }
    let lo = vec3(veil.area.x, veil.heights.y, veil.area.y);
    let hi = vec3(veil.area.x + veil.area.z, veil.heights.z, veil.area.y + veil.area.w);
    let span = box_span(ray, lo, hi);
    var end = select(min(span.y, scene), span.y, through > 0.001);
    // (nothing of the sea shows past the end of the chunks shown)
    let across = length(ray.dir.xz);
    let reach = shown_reach();
    if reach > 0.0 {
        end = min(end, reach / max(across, 1e-4));
    }
    let jitter = dither(position.xy);
    // The rays of light under the sea, in front of it
    let rays = shafts(ray, scene, jitter);
    if span.x >= end {
        if any(rays > vec3(0.0)) {
            return Drawn(vec4(rays, 0.0), depth);
        }
        discard;
    }

    // The envelope, by large steps over the ceiling of the heads
    var t = span.x + jitter * 2.0;
    var before = span.x;
    var found = false;
    for (var i = 0u; i < veil.steps.y; i++) {
        if t > end {
            break;
        }
        let p = ray.origin + ray.dir * t;
        let gap = p.y - ceiling_at(base_at(p.xz));
        if gap < 0.0 {
            found = true;
            break;
        }
        before = t;
        t += clamp(gap * 0.6, 1.0, 10.0 + t * 0.03);
    }
    if !found && before < end {
        // the search ran out of steps before the end: march what is left
        found = true;
    }
    if !found {
        if any(rays > vec3(0.0)) {
            return Drawn(vec4(rays, 0.0), depth);
        }
        discard;
    }

    // The volume, from just before the envelope
    let entry = before;
    t = entry + jitter * (1.5 + entry * 0.006);
    let l = veil.light.xyz;
    let mu = dot(ray.dir, l);
    let shaping = veil.light.w;
    let night = veil.sun.w;
    // The shadow of the rock and the slope of the clouds where the ray enters them
    let at_entry = ray.origin + ray.dir * (entry + 2.0);
    // (the rock hidden by the fog casts none)
    let shadow = mix(1.0, rock_shadow(at_entry), shaping * (1.0 - chunk_fog(entry)));
    let e = 2.0;
    let normal = normalize(vec3(
        envelope(at_entry.xz - vec2(e, 0.0)).top - envelope(at_entry.xz + vec2(e, 0.0)).top,
        2.0 * e,
        envelope(at_entry.xz - vec2(0.0, e)).top - envelope(at_entry.xz + vec2(0.0, e)).top,
    ));
    // The warm light the lit walls throw back on the clouds near them
    let out_from = normalize(at_entry.xz - veil.gyre.xy + 1e-3);
    let wall_lit = max(0.0, dot(out_from, -normalize(l.xz + 1e-4)))
        * smoothstep(0.35, 0.8, length(at_entry.xz - veil.gyre.xy) / max(veil.gyre.z, 1.0));
    let bounce = veil.sun.rgb * vec3(0.35, 0.28, 0.22) * 0.28 * wall_lit * shaping;
    let erode = (veil.steps.w & 1u) != 0u;
    let taps = veil.steps.z;

    // How far the eye is under the underside of the clouds, softly over a few blocks: only the
    // haze of the sky and the erosion of the underside follow it, never the clouds' colour,
    // so that nothing flips as the eye goes through
    let beneath = 1.0 - smoothstep(-4.0, 4.0, ray.origin.y - under_here(ray.origin.xz));
    // the normal of the underside where the ray first meets the clouds
    var lobe = vec3(0.0, -1.0, 0.0);
    var transmittance = 1.0;
    var light = vec3(0.0);
    var last = vec3(0.0);
    var last_density = 0.0;
    // The steps in the clouds are counted, those through the air between them are not, up to
    // a few times as many: a ray over a valley still reaches the clouds beyond it
    var dense = 0u;
    // How far the clouds hide most of what is behind, if they do
    var covered = -1.0;
    for (var k = 0u; k < veil.steps.x * 4u; k++) {
        if t > end || transmittance < 0.02 || dense >= veil.steps.x {
            break;
        }
        let p = ray.origin + ray.dir * t;
        var ds = 1.5 + t * 0.006;
        if dense > 8u {
            ds *= 1.4;
        }
        let env = envelope(p.xz);
        let inside = env.top - p.y;
        let over = p.y - env.under;
        if inside < -1.0 {
            // Over the clouds: on toward them, by half the height above them at least
            t += clamp(-inside * 0.5, ds, 12.0 + t * 0.02);
            continue;
        }
        if over < -1.0 {
            // Under them: on toward them, by half the way up or down to their underside, were
            // it flat
            t += clamp(-over * 0.5 / max(abs(ray.dir.y), 0.05), ds, 40.0 + t * 0.05);
            continue;
        }
        let left = unparted(p);
        if left <= 0.0 {
            // In the bubble: on through it, the steps not counted
            t += clamp((0.7 - bubble(p)) * BUBBLE_RADIUS, ds, 20.0);
            continue;
        }
        if dense == 0u {
            lobe = under_normal(p.xz);
        }
        dense++;
        var density = smoothstep(0.0, 3.5, inside) * smoothstep(0.0, 3.0, over);
        if erode && t < EROSION_FAR {
            let worn = 1.0 - textureSampleLevel(cube_texture, cube_sampler,
                p / EROSION_SCALE + vec3(0.0, veil.flow.w, 0.0), 0.0).r;
            let near = 1.0 - smoothstep(EROSION_NEAR, EROSION_FAR, t);
            // near their top, and near their underside seen from under it
            let edge = max(1.0 - smoothstep(0.0, 10.0, inside),
                (1.0 - smoothstep(0.0, 10.0, over)) * beneath);
            density -= worn * near * edge * 1.1;
        }
        // denser deep in them, past their faces
        density *= 1.0 + CORE * smoothstep(CORE_FROM, CORE_ALL, min(inside, over));
        // the tongues are a thin mist over the clouds they rise from
        density *= mix(1.0, MIST, smoothstep(env.mist, env.mist + 4.0, p.y));
        density = clamp(density, 0.0, 1.0 + CORE) * DENSITY * left;
        // A soft contact with the rock in front, and behind it only what its fog lets through
        if t < scene {
            density *= smoothstep(0.0, 3.0, scene - t);
        } else {
            density *= through;
        }
        if density > 0.001 {
            // The thickness of cloud toward the light
            var tau = DENSITY * max(inside, 0.0) * 0.35;
            if taps >= 3u && transmittance > 0.25 {
                tau += light_tap(p, l, 4.0, 8.0) + light_tap(p, l, 12.0, 12.0)
                    + light_tap(p, l, 30.0, 20.0);
            } else {
                tau += DENSITY * max(inside, 0.0) * 1.5;
            }
            // Light scattered several times: each octave less dimmed and less forward
            var scattered = 0.0;
            var a = 1.0;
            var b = 1.0;
            var g = 0.75;
            for (var o = 0; o < 3; o++) {
                scattered += a * exp(-b * tau) * phase(mu, g);
                a *= 0.5;
                b *= 0.5;
                g *= 0.5;
            }
            // The edges facing away from the light are darker
            let powder = mix(1.0 - 0.55 * exp(-0.3 * max(inside, 0.0)), 1.0, smoothstep(0.2, 0.9, mu));
            let high = clamp((p.y - (env.top - 30.0)) / 30.0, 0.0, 1.0);
            let sky = mix(veil.sky_under.rgb, veil.sky_top.rgb, 0.5 + 0.5 * normal.y) * (0.35 + 0.65 * high);
            var c = veil.sun.rgb * shadow * scattered * powder * 0.8 * shaping + sky * 0.85
                + bounce * (0.4 + 0.6 * high);
            // the depths glow faintly through the bottom of the valleys at night
            c += NIGHT_GLOW * 0.035 * night * (1.0 - smoothstep(0.0, 10.0, over)) * env.sea
                * (0.5 + 0.5 * sin(globals.time * 0.25 + noise(p.xz / 600.0).r * 12.0));
            // a warmer light at the edge of the shadows
            let edge = shadow * (1.0 - shadow) * 4.0;
            c = mix(c, c * vec3(1.15, 0.95, 0.8), edge * 0.5 * shaping);
            // Deep in the clouds, and under their top looked up at, as their underside:
            // grey, lit through them, the brighter the thinner they are over it, shaped by its
            // lobes near it. By where the step is and which way the ray goes, never by where
            // the eye is: the same clouds from under them, in them and over them. (Over them,
            // what is under the tops is behind them)
            let near_under = 1.0 - smoothstep(0.0, LOBE_REACH, over);
            // how high the step is in the clouds, from their underside (0) to their top (1)
            let height = over / max(over + inside, 1.0);
            let deep = max(smoothstep(DEEP_FROM, DEEP_ALL, inside),
                (1.0 - smoothstep(0.6, 0.95, height)) * smoothstep(-0.35, 0.0, ray.dir.y));
            if deep > 0.0 {
                let n = normalize(mix(vec3(0.0, -1.0, 0.0), lobe, near_under));
                c = mix(c, underside(p, n, inside), deep);
            }
            let alpha = 1.0 - exp(-density * ds);
            light += transmittance * alpha * c;
            transmittance *= 1.0 - alpha;
            if covered < 0.0 && transmittance < COVERED {
                covered = t;
            }
            last = c;
            last_density = density;
        }
        t += ds;
    }
    // Out of steps inside the clouds, short of the rock: the rest is as thick as the last
    // step, so that a thin mist stays thin however far the rock is behind it
    if dense >= veil.steps.x && t < end && ray.dir.y < 0.0 {
        let front = 1.0 - exp(-last_density * max(min(end, scene) - t, 0.0));
        light += transmittance * front * last;
        transmittance *= 1.0 - front;
        let behind = (1.0 - exp(-last_density * max(end - max(t, scene), 0.0))) * through;
        light += transmittance * behind * last;
        transmittance *= 1.0 - behind;
        if covered < 0.0 && transmittance < COVERED {
            covered = t;
        }
    }
    // (under the veil, its underside is not in the haze of the sky)
    if fogged && beneath < 1.0 {
        var fog = 0.0;
        var color = veil.fog_color.rgb;
        if veil.fog.y <= SHORT_FOG {
            // In water, in lava or in the sea itself, the fog hides all
            fog = clamp((entry - veil.fog.x) / max(veil.fog.y - veil.fog.x, 1e-3), 0.0, 1.0);
        } else {
            // A haze of its own, whatever the render distance: the sea shows farther than
            // the chunks, as the clouds of the sky do
            fog = smoothstep(HAZE_START, HAZE_END, entry) * HAZE_MOST;
            if veil.fog_color.w > 1.5 {
                // the fog's colour is the old sky's: the physical sky's is about its light
                color = veil.sky_top.rgb * HAZE_SKY;
            }
        }
        light = mix(light, color * (1.0 - transmittance), fog * (1.0 - beneath));
    }
    // Toward the end of the chunks shown, the sea fades out into what is behind it
    let shown = 1.0 - far_fade(entry * across);
    // The depth of the sea where it hides most of what is behind, if in front of the world and
    // not mostly faded out
    var written = depth;
    if covered >= 0.0 && far_fade(covered * across) < 0.5 {
        written = max(depth, depth_at(ray, covered));
    }
    return Drawn(vec4(light * shown + rays, (1.0 - transmittance) * shown), written);
}
#endif
