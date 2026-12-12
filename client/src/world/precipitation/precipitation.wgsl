// The rain, the snow and the splashes, drawn by a pass of their own after the TAA
// (`precipitation/render.rs`). There is no mesh: each drop is placed and moved by the vertex
// shader from its index and the time, in a box around the camera that it wraps around, so that
// it stays put in the world as the camera moves. The occlusion map tells the height at which a
// column stops what falls (`occlusion.rs`), the climate map whether rain or snow falls on it,
// or nothing; above the snow line, whatever falls is snow.
//
// The vertices are, in order: six for each drop of rain, six for each flake of snow, twelve
// for each splash (a ring on the ground, and droplets thrown up), and six for each segment of
// the sheets of rain, cylinders around the eye on which the fine drops far off are drawn as a
// pattern that falls; then six for each particle of the biomes around (`motes.rs`), which
// floats in a box of its own. A drop beyond the part shown is folded into a point, which draws
// nothing.

#import bevy_render::view::View
#import bevy_render::globals::Globals
#import rustcraft::weather::Weather

// `PrecipitationParams` in `render.rs`
struct Params {
    rain: u32,
    snow: u32,
    splashes: u32,
    // The part of them shown
    level: f32,
    // How much more opaque the drops are drawn, for the qualities that draw fewer
    opacity: f32,
    sheets: u32,
    // How much of an eruption's ash falls: the flakes fall as ash, whatever the climate
    ash: f32,
    // The particles of the biomes shown, the last one fading in, and their kind, a `MOTE_…`
    motes: f32,
    mote_kind: u32,
}

// The colour of a flake of ash, as a share of the light of the sky
const ASH_FLAKE: vec3<f32> = vec3(0.42, 0.4, 0.38);

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> globals: Globals;
@group(0) @binding(2) var<storage, read> weather: Weather;
@group(0) @binding(3) var<uniform> params: Params;
// For each column around the camera, wrapped, the height at which what falls stops
@group(0) @binding(4) var occlusion: texture_2d<f32>;
// The climate map of `chunk.wgsl`: what falls on each column in blue, `PrecipitationKind`
@group(0) @binding(5) var climate_map: texture_2d<f32>;
#ifdef MULTISAMPLED
@group(0) @binding(6) var depth: texture_depth_multisampled_2d;
#else
@group(0) @binding(6) var depth: texture_depth_2d;
#endif
// For each column around the camera, as `occlusion`, the height of the ground under the crowns
@group(0) @binding(7) var ground: texture_2d<f32>;

// The values of `PrecipitationKind`, and what a sprite is
const RAIN: u32 = 0u;
const SNOW: u32 = 1u;
const NOTHING: u32 = 2u;
const SPLASH_RING: u32 = 3u;
const SPLASH_CROWN: u32 = 4u;
const SHEET: u32 = 5u;
const LEAF: u32 = 6u;
const GLOW: u32 = 7u;

// The particles of the biomes, `AmbientParticles` in `shared`
const MOTE_FIREFLIES: u32 = 1u;
const MOTE_POLLEN: u32 = 2u;
const MOTE_FALLING_LEAVES: u32 = 3u;
const MOTE_PETALS: u32 = 4u;
const MOTE_SAND: u32 = 5u;
const MOTE_SNOW_DUST: u32 = 6u;
const MOTE_SPORES: u32 = 7u;
const MOTE_ASH: u32 = 8u;

// `SNOW_LINE` of the generation, in `shared`: above it, what falls is snow, give or take
// `SNOW_BAND` blocks from a drop to the next
const SNOW_LINE: f32 = 122.0;
const SNOW_BAND: f32 = 4.0;
// The part of the wind the snow drifts with, `SNOW_DRIFT` in `overcast.rs`
const SNOW_DRIFT: f32 = 0.8;
// The height of `occlusion.rs` for a column not known yet, and less it for one with no block
const UNKNOWN: f32 = 1e6;

// A band of drops around the eye: the half width of its box, its height and how far it reaches
// under the eye; the distances from the eye over which it fades in, and out along the ground;
// how wide its drops are, in blocks, and how opaque.
struct Band {
    extent: vec3<f32>,
    fade: vec4<f32>,
    width: f32,
    alpha: f32,
}

// The share of the drops of rain near the eye
const RAIN_NEAR_SHARE: f32 = 0.4;

// The band of the drop of rain picked by `pick`: wide, soft and faint drops near the eye, and
// finer ones out to 24 blocks; the sheets hold those further.
fn rain_band(pick: f32) -> Band {
    if pick < RAIN_NEAR_SHARE {
        return Band(vec3(9.0, 16.0, 8.0), vec4(1.5, 4.0, 6.5, 9.0), 0.02, 0.2);
    }
    return Band(vec3(24.0, 28.0, 14.0), vec4(6.5, 9.0, 18.0, 24.0), 0.008, 0.45);
}

// The share of the drops of rain that falls, from rain to a storm: a storm is a downpour.
fn heaviness() -> f32 {
    return mix(0.7, 1.0, weather.storm);
}

// The band of the flake of snow picked by `pick`: big flakes near the eye, smaller further, and
// a haze of specks far off, out to 40 blocks.
fn snow_band(pick: f32) -> Band {
    if pick < 0.3 {
        return Band(vec3(8.0, 12.0, 6.0), vec4(0.6, 1.4, 5.5, 8.0), 0.07, 0.9);
    }
    if pick < 0.7 {
        return Band(vec3(20.0, 24.0, 12.0), vec4(5.5, 8.0, 15.0, 20.0), 0.06, 0.85);
    }
    return Band(vec3(40.0, 32.0, 18.0), vec4(15.0, 20.0, 32.0, 40.0), 0.05, 0.75);
}

// The splashes: how far from the eye, half of them, and the others; how long they live, in
// seconds
const SPLASH_NEAR: f32 = 8.0;
const SPLASH_REACH: f32 = 16.0;
const SPLASH_LIFE: f32 = 0.26;
// The thinnest a sprite is drawn, in pixels: thinner, it is drawn this wide and fainter
const MIN_PIXELS: f32 = 1.3;
// The sheets of rain: the segments of each, how far they reach above the eye and under it,
// the nearest and the furthest
const SHEET_SEGMENTS: u32 = 48u;
const SHEET_RISE: f32 = 36.0;
const SHEET_DEPTH: f32 = 40.0;
const SHEET_NEAR: f32 = 12.0;
const SHEET_FAR: f32 = 58.0;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // Across the sprite, and along it; for a crown, in blocks from its foot
    @location(0) uv: vec2<f32>,
    @location(1) world_y: f32,
    // The light of the sprite, and how opaque it is
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) kind: u32,
    // What shapes it: how soft it is, its age, a random number, and whether on water
    @location(4) @interpolate(flat) shape: vec4<f32>,
    // The height under which nothing of it is drawn
    @location(5) @interpolate(flat) stop: f32,
    // Where it is on the ground plane, for a sheet
    @location(6) world_xz: vec2<f32>,
}

// A hash of `n`, PCG's.
fn pcg(n: u32) -> u32 {
    let state = n * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// Four random numbers in [0, 1) for `seed`.
fn random4(seed: u32) -> vec4<f32> {
    let a = pcg(seed);
    let b = pcg(a);
    let c = pcg(b);
    let d = pcg(c);
    return vec4(f32(a >> 8u), f32(b >> 8u), f32(c >> 8u), f32(d >> 8u)) / 16777216.0;
}

// The corner of a quad of the vertex `vertex` of its six, from (-1, -1) to (1, 1).
fn corner_of(vertex: u32) -> vec2<f32> {
    var corners = array(
        vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0),
        vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
    );
    return corners[vertex];
}

// A vertex that draws nothing.
fn hidden() -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4(0.0, 0.0, 0.0, 1.0);
    out.color = vec4(0.0);
    out.kind = NOTHING;
    return out;
}

// `at`, moved by whole sizes of the box `size` from `low` into it.
fn wrap(at: vec3<f32>, low: vec3<f32>, size: vec3<f32>) -> vec3<f32> {
    let from_low = at - low;
    return low + from_low - size * floor(from_low / size);
}

// The texel of the column `column` on a map of `size` texels, wrapped around.
fn texel_of(column: vec2<f32>, size: vec2<u32>) -> vec2<i32> {
    let side = vec2<f32>(size);
    return vec2<i32>(column - side * floor(column / side));
}

// The height at which the column `column` stops what falls.
fn stop_height(column: vec2<f32>) -> f32 {
    return textureLoad(occlusion, texel_of(column, textureDimensions(occlusion)), 0).r;
}

// What falls on the column `column` out of the snow line: `RAIN`, `SNOW`, or `NOTHING`, also
// where the climate is not known yet.
fn column_kind(column: vec2<f32>) -> u32 {
    let climate = textureLoad(climate_map, texel_of(column, textureDimensions(climate_map)), 0);
    if climate.a == 0.0 {
        return NOTHING;
    }
    return u32(round(climate.b * 255.0));
}

// How much of a drop at `height`, which turns to snow at `line`, falls as snow.
fn snowiness(kind: u32, height: f32, line: f32) -> f32 {
    if kind == SNOW {
        return 1.0;
    }
    if kind == RAIN {
        return smoothstep(line - 1.5, line, height);
    }
    return 0.0;
}

// How far the wind has carried what falls, along the ground plane, and how fast it blows now,
// for what started at `at`: the drift of the wind, summed by the CPU frame after frame
// (`WindDrift`), swept to and fro by gusts in a storm. The gusts are the derivative of their
// sweep, so that nothing jumps; the sweep is bounded, so that the pace of what falls is the
// wind's of the moment whatever the time.
fn wind_drift(at: vec2<f32>, time: f32) -> vec4<f32> {
    let gusty = weather.wind.z;
    let phase = dot(at, vec2(0.031, 0.017));
    let slow = 0.53;
    let fast = 1.37;
    let gust = 1.0 + gusty * (0.45 * sin(slow * time + phase) + 0.25 * sin(fast * time + at.x * 0.07));
    let swept = -gusty * (0.45 * cos(slow * time + phase) / slow
        + 0.25 * cos(fast * time + at.x * 0.07) / fast);
    return vec4(weather.drift.xy + weather.wind.xy * swept, weather.wind.xy * gust);
}

// The light of what falls: the grey of the overcast, a little darker than the sky, as a drop
// shows the sky above it and the darker world below, a cool glimmer even at night, and the
// flashes of the lightning.
fn sky_light() -> vec3<f32> {
    let sky = mix(weather.horizon.rgb, weather.zenith.rgb, 0.4);
    return sky * 0.85 + vec3(0.032, 0.038, 0.052) + weather.flash * vec3(0.8, 0.82, 1.0);
}

// The width of a pixel at `dist` from the eye, in blocks.
fn pixel_size(dist: f32) -> f32 {
    return 2.0 * dist / (view.clip_from_view[1][1] * view.viewport.w);
}

fn clip(at: vec3<f32>) -> vec4<f32> {
    // Unjittered: the TAA is done with
    return view.unjittered_clip_from_world * vec4(at, 1.0);
}

// The drop of rain `drop`, at its corner `corner`: a streak along its fall, turned to face the
// eye around it.
fn rain(drop: u32, corner: vec2<f32>) -> VertexOutput {
    let shown = f32(params.rain) * params.level * heaviness();
    if f32(drop) >= shown {
        return hidden();
    }
    let r = random4(drop * 2u);
    let s = random4(drop * 2u + 1u);
    let band = rain_band(r.w);
    let near = r.w < RAIN_NEAR_SHARE;
    let extent = band.extent;
    let size = vec3(2.0 * extent.x, extent.y, 2.0 * extent.x);
    let time = globals.time;
    let speed = mix(12.0, 16.0, s.x);
    let start = r.xyz * size;
    let wind = wind_drift(start.xz, time);
    let eye = view.world_position;
    let low = eye - vec3(extent.x, extent.z, extent.x);
    let head = wrap(start + vec3(wind.x, -speed * time, wind.y), low, size);
    let axis = normalize(vec3(wind.z, -speed, wind.w));
    let streak_length = mix(0.6, 1.0, s.y);
    let centre = head - axis * streak_length * 0.5;

    let column = floor(head.xz);
    let kind = column_kind(column);
    let line = SNOW_LINE + (s.z - 0.5) * 2.0 * SNOW_BAND;
    var alpha = band.alpha * params.opacity * clamp(shown - f32(drop), 0.0, 1.0);
    alpha *= 1.0 - snowiness(kind, head.y, line);
    if kind != RAIN {
        alpha = 0.0;
    }
    let stop = stop_height(column);
    if head.y - axis.y * streak_length < stop {
        // Under the roof of its column, the drop has stopped
        alpha = 0.0;
    }
    let to_eye = eye - centre;
    let dist = max(length(to_eye), 0.01);
    let across = length(to_eye.xz);
    alpha *= smoothstep(band.fade.x, band.fade.y, dist)
        * (1.0 - smoothstep(band.fade.z, band.fade.w, across));
    // Faded in at the top of the box and out at its bottom
    let height = head.y - low.y;
    alpha *= smoothstep(0.0, 2.0, height) * (1.0 - smoothstep(extent.y - 3.0, extent.y, height));
    if alpha < 0.002 {
        return hidden();
    }

    var width = band.width;
    let thinnest = MIN_PIXELS * pixel_size(dist);
    if width < thinnest {
        // Fainter, but not as much as it is thinner: far off, the drops blur into each other
        alpha *= sqrt(width / thinnest);
        width = thinnest;
    }
    var side = cross(axis, to_eye / dist);
    if dot(side, side) < 1e-6 {
        side = vec3(1.0, 0.0, 0.0);
    }
    side = normalize(side);
    // The soft edge of a drop lies outside of its width
    let at = centre + side * corner.x * width + axis * corner.y * streak_length * 0.5;
    var out: VertexOutput;
    out.position = clip(at);
    out.uv = corner;
    out.world_y = at.y;
    out.color = vec4(sky_light() * mix(0.7, 1.1, s.w), alpha);
    out.kind = RAIN;
    out.shape = vec4(select(0.0, 1.0, near), 0.0, s.w, 0.0);
    out.stop = stop;
    return out;
}

// The flake of snow `flake`, at its corner `corner`: a soft round sprite facing the eye,
// drifting down with a lazy sway and a slow spin.
fn snow(flake: u32, corner: vec2<f32>) -> VertexOutput {
    let shown = f32(params.snow) * max(params.level, params.ash);
    // where more ash falls than snow, every flake is ash
    let ashen = select(0.0, 1.0, params.ash > params.level);
    if f32(flake) >= shown {
        return hidden();
    }
    let r = random4(flake * 2u + 0x9e3779b9u);
    let s = random4(flake * 2u + 0x7f4a7c15u);
    let band = snow_band(r.w);
    let near = r.w < 0.3;
    let extent = band.extent;
    let size = vec3(2.0 * extent.x, extent.y, 2.0 * extent.x);
    let time = globals.time;
    let speed = mix(1.0, 2.0, s.x);
    let start = r.xyz * size;
    let wind = wind_drift(start.xz, time) * SNOW_DRIFT;
    let sway = mix(0.2, 0.55, s.y);
    let pace = mix(0.6, 1.3, s.z);
    let phase = s.w * 6.2832;
    let swaying = sway * vec2(sin(pace * time + phase), cos(0.83 * pace * time + 1.7 * phase));
    let eye = view.world_position;
    let low = eye - vec3(extent.x, extent.z, extent.x);
    let at = wrap(
        start + vec3(wind.x + swaying.x, -speed * time, wind.y + swaying.y),
        low,
        size,
    );

    let column = floor(at.xz);
    let kind = column_kind(column);
    let line = SNOW_LINE + (s.x - 0.5) * 2.0 * SNOW_BAND;
    var alpha = min(band.alpha * params.opacity, 1.0) * clamp(shown - f32(flake), 0.0, 1.0);
    alpha *= max(snowiness(kind, at.y, line), ashen);
    let stop = stop_height(column);
    if at.y < stop {
        alpha = 0.0;
    }
    let to_eye = eye - at;
    let dist = max(length(to_eye), 0.01);
    let across = length(to_eye.xz);
    alpha *= smoothstep(band.fade.x, band.fade.y, dist)
        * (1.0 - smoothstep(band.fade.z, band.fade.w, across));
    let height = at.y - low.y;
    alpha *= smoothstep(0.0, 2.0, height) * (1.0 - smoothstep(extent.y - 3.0, extent.y, height));
    if alpha < 0.002 {
        return hidden();
    }

    var radius = band.width * mix(0.45, 1.0, r.x * r.y);
    let smallest = 0.5 * MIN_PIXELS * pixel_size(dist);
    if radius < smallest {
        alpha *= (radius * radius) / (smallest * smallest);
        radius = smallest;
    }
    let spin = (s.y - 0.5) * 1.6 * time + phase;
    let turned = vec2(
        corner.x * cos(spin) - corner.y * sin(spin),
        corner.x * sin(spin) + corner.y * cos(spin),
    );
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let position = at + (right * turned.x + up * turned.y) * radius;
    var out: VertexOutput;
    out.position = clip(position);
    out.uv = corner;
    out.world_y = position.y;
    out.color = vec4(sky_light() * mix(vec3(1.35), ASH_FLAKE, ashen), alpha);
    out.kind = SNOW;
    out.shape = vec4(select(0.35, 0.6, near), 0.0, s.w, 0.0);
    out.stop = stop;
    return out;
}

// The splash `index`, at its vertex `vertex` of twelve: a ring on the ground (the first six)
// and droplets thrown up (the next six), on a quad that faces the eye. Each splash pops up at a
// new place each time round.
fn splash(index: u32, vertex: u32) -> VertexOutput {
    let shown = f32(params.splashes) * params.level;
    if f32(index) >= shown {
        return hidden();
    }
    let r = random4(index * 2u + 0x2545f491u);
    let period = mix(0.3, 0.6, r.x);
    let round_trip = globals.time / period + r.y;
    let age = fract(round_trip) * period / SPLASH_LIFE;
    if age >= 1.0 {
        return hidden();
    }
    let s = random4(index * 7919u + u32(floor(round_trip)) * 104729u);
    let eye = view.world_position;
    let reach = select(SPLASH_REACH, SPLASH_NEAR, index % 2u == 0u);
    let low = eye.xz - reach;
    let side = 2.0 * reach;
    let place = low + fract((s.xy * side - low) / side) * side;
    let column = floor(place);
    let stop = stop_height(column);
    if column_kind(column) != RAIN || abs(stop) >= UNKNOWN
        || stop > SNOW_LINE - SNOW_BAND {
        return hidden();
    }
    let on_water = fract(stop) > 0.01;
    let foot = vec3(place.x, stop, place.y);
    let to_eye = eye - foot;
    let dist = max(length(to_eye), 0.01);
    var alpha = clamp(shown - f32(index), 0.0, 1.0)
        * (1.0 - smoothstep(0.6 * reach, reach, length(to_eye.xz)))
        * smoothstep(0.6, 1.5, dist);

    let corner = corner_of(vertex % 6u);
    var out: VertexOutput;
    out.shape = vec4(0.0, age, s.z, select(0.0, 1.0, on_water));
    out.stop = -UNKNOWN;
    if vertex < 6u {
        if on_water {
            return hidden();
        }
        // The ring, flat on the ground, a little above it
        let spread = 0.15;
        let at = foot + vec3(corner.x * spread, 0.015, corner.y * spread);
        out.position = clip(at);
        out.uv = corner;
        out.world_y = at.y;
        out.color = vec4(sky_light() * 1.3, 0.22 * alpha);
        out.kind = SPLASH_RING;
        return out;
    }
    // The droplets, on a quad standing on the ground, facing the eye
    let across = normalize(vec3(-to_eye.z, 0.0, to_eye.x) + vec3(1e-5, 0.0, 0.0));
    let half_width = select(0.24, 0.17, on_water);
    let height = select(0.3, 0.2, on_water);
    let uv = vec2(corner.x * half_width, (corner.y * 0.5 + 0.5) * height);
    let at = foot + across * uv.x + vec3(0.0, uv.y, 0.0);
    out.position = clip(at);
    out.uv = uv;
    out.world_y = at.y;
    out.color = vec4(sky_light() * 1.4, 0.9 * alpha);
    out.kind = SPLASH_CROWN;
    return out;
}

// The radius of the sheet `index` of `params.sheets`, from `SHEET_NEAR` to `SHEET_FAR`, each
// further by the same ratio.
fn sheet_radius(index: u32) -> f32 {
    let steps = max(f32(params.sheets) - 1.0, 1.0);
    return SHEET_NEAR * pow(SHEET_FAR / SHEET_NEAR, f32(index) / steps);
}

// The corner `corner` of the segment `segment` of the sheet `index`: a cylinder around the eye,
// from under it to above it. Its drops are drawn by the fragments (`sheet_cover`).
fn sheet(index: u32, segment: u32, corner: vec2<f32>) -> VertexOutput {
    if params.level <= 0.0 {
        return hidden();
    }
    let radius = sheet_radius(index);
    let angle = (f32(segment) + corner.x * 0.5 + 0.5) / f32(SHEET_SEGMENTS) * 6.2832;
    let eye = view.world_position;
    let height = mix(-SHEET_DEPTH, SHEET_RISE, corner.y * 0.5 + 0.5);
    let at = eye + vec3(cos(angle) * radius, height, sin(angle) * radius);
    // The further sheets hold more of the drops, as they stand for a deeper slice of the rain
    let depth = radius / SHEET_NEAR;
    var out: VertexOutput;
    out.position = clip(at);
    out.uv = vec2(angle, radius);
    out.world_y = at.y;
    out.world_xz = at.xz;
    out.color = vec4(
        sky_light(),
        params.level * heaviness() * params.opacity * mix(0.75, 1.0, depth / (SHEET_FAR / SHEET_NEAR)),
    );
    out.kind = SHEET;
    out.shape = vec4(f32(index), 0.0, 0.0, 0.0);
    out.stop = -UNKNOWN;
    return out;
}

// How the particles of a biome look and move: the half width of their box around the eye, its
// height and how far it reaches under the eye, as a `Band`; their half width, in blocks, the
// least and the most; how fast they come down, in blocks per second, the least and the most (they
// rise below 0); how much of the wind carries them (as `SNOW_DRIFT`, see `DRIFT_WRAP`), and how
// fast they blow along it whatever its strength; how wide they sway; how high over the ground
// they fly; how long they are drawn along their way, 0 for those as long as wide; how opaque they
// are, and the sprite they are drawn as.
struct Mote {
    extent: vec3<f32>,
    size: vec2<f32>,
    fall: vec2<f32>,
    wind: f32,
    blow: f32,
    sway: f32,
    rise: f32,
    streak: f32,
    alpha: f32,
    kind: u32,
}

fn mote_of(kind: u32) -> Mote {
    switch kind {
        case MOTE_FIREFLIES: {
            return Mote(vec3(20.0, 16.0, 8.0), vec2(0.1, 0.16), vec2(0.0), 0.0, 0.0, 1.4, 5.0, 0.0, 1.0, GLOW);
        }
        case MOTE_POLLEN: {
            return Mote(vec3(12.0, 12.0, 6.0), vec2(0.02, 0.036), vec2(-0.05, 0.12), 0.4, 0.0, 0.5, 8.0, 0.0, 0.9, SNOW);
        }
        case MOTE_FALLING_LEAVES: {
            return Mote(vec3(16.0, 18.0, 8.0), vec2(0.07, 0.11), vec2(0.5, 0.9), 0.8, 0.0, 0.7, 12.0, 0.0, 1.0, LEAF);
        }
        case MOTE_PETALS: {
            return Mote(vec3(16.0, 16.0, 7.0), vec2(0.04, 0.065), vec2(0.35, 0.65), 0.8, 0.3, 0.8, 12.0, 0.0, 1.0, LEAF);
        }
        case MOTE_SAND: {
            return Mote(vec3(16.0, 8.0, 5.0), vec2(0.02, 0.045), vec2(0.0, 0.25), 2.0, 5.0, 0.1, 4.0, 0.5, 0.8, RAIN);
        }
        case MOTE_SNOW_DUST: {
            return Mote(vec3(18.0, 12.0, 6.0), vec2(0.018, 0.04), vec2(0.15, 0.5), 2.0, 2.0, 0.4, 7.0, 0.0, 0.85, SNOW);
        }
        case MOTE_SPORES: {
            return Mote(vec3(12.0, 12.0, 6.0), vec2(0.03, 0.055), vec2(-0.16, 0.04), 0.2, 0.0, 0.6, 7.0, 0.0, 0.9, SNOW);
        }
        default: {
            return Mote(vec3(15.0, 16.0, 7.0), vec2(0.022, 0.05), vec2(0.35, 0.8), 0.8, 0.0, 0.4, 40.0, 0.0, 0.85, SNOW);
        }
    }
}

// The colour of a particle of `kind` picked by `pick`, in linear RGB, as a share of the light of
// the sky; of a firefly, its own light.
fn mote_color(kind: u32, pick: f32) -> vec3<f32> {
    switch kind {
        case MOTE_FIREFLIES: {
            return mix(vec3(0.75, 1.0, 0.22), vec3(1.0, 0.85, 0.25), pick);
        }
        case MOTE_POLLEN: {
            return vec3(2.2, 1.7, 0.6);
        }
        case MOTE_FALLING_LEAVES: {
            var leaves = array(
                vec3(0.85, 0.5, 0.06), vec3(0.8, 0.28, 0.04), vec3(0.6, 0.09, 0.03), vec3(0.33, 0.17, 0.06),
            );
            return leaves[u32(pick * 3.999)];
        }
        case MOTE_PETALS: {
            return mix(vec3(1.2, 0.5, 0.68), vec3(1.3, 0.95, 1.05), pick);
        }
        case MOTE_SAND: {
            return mix(vec3(0.8, 0.52, 0.26), vec3(1.9, 1.5, 0.95), pick);
        }
        case MOTE_SNOW_DUST: {
            return vec3(1.45);
        }
        case MOTE_SPORES: {
            return mix(vec3(0.55, 1.1, 0.85), vec3(0.9, 0.8, 1.2), pick);
        }
        default: {
            return ASH_FLAKE;
        }
    }
}

// The particle `index` of the biomes, at its corner `corner`: it floats over the ground under the
// crowns, in a box around the eye that it wraps around.
fn mote(index: u32, corner: vec2<f32>) -> VertexOutput {
    let kind = params.mote_kind;
    let look = mote_of(kind);
    let r = random4(index * 2u + 0x51ed270bu);
    let s = random4(index * 2u + 0x3c6ef372u);
    let time = globals.time;
    let extent = look.extent;
    let size = vec3(2.0 * extent.x, extent.y, 2.0 * extent.x);
    let eye = view.world_position;
    let low = eye - vec3(extent.x, extent.z, extent.x);
    let start = r.xyz * size;
    let phase = s.w * 6.2832;
    let pace = mix(0.5, 1.1, s.z);
    let swaying = look.sway * mix(0.5, 1.0, s.y) * vec3(
        sin(pace * time + phase),
        0.35 * sin(1.31 * pace * time + 2.3 * phase),
        cos(0.83 * pace * time + 1.7 * phase),
    );
    let speed = mix(look.fall.x, look.fall.y, s.x);
    let wind = wind_drift(start.xz, time) * look.wind;
    let along = weather.wind.xy / max(length(weather.wind.xy), 0.01) * look.blow * mix(0.7, 1.3, s.y);

    var at: vec3<f32>;
    var floor_height: f32;
    if kind == MOTE_FIREFLIES {
        // About a spot of its own over the ground
        at = wrap(vec3(start.x, 0.0, start.z), low, size);
        floor_height = textureLoad(ground, texel_of(floor(at.xz), textureDimensions(ground)), 0).r;
        at.y = floor_height + 0.8 + 2.4 * r.y * r.y;
        at += swaying;
    } else {
        let blown = along * time + wind.xy;
        at = wrap(start + vec3(blown.x, -speed * time, blown.y) + swaying, low, size);
        floor_height = textureLoad(ground, texel_of(floor(at.xz), textureDimensions(ground)), 0).r;
    }
    let over = at.y - floor_height;
    let crown = stop_height(floor(at.xz));
    let under_crown = crown > floor_height + 0.01 && crown < UNKNOWN;
    // Nothing under the ground or a roof, nor where the world is not loaded; the leaves come
    // from the crowns, not from above them
    if over < 0.0 || over > look.rise || crown >= UNKNOWN
        || (look.kind == LEAF && under_crown && at.y > crown) {
        return hidden();
    }

    var alpha = look.alpha * clamp(params.motes - f32(index), 0.0, 1.0);
    alpha *= smoothstep(0.0, 0.15, over) * (1.0 - smoothstep(0.6 * look.rise, look.rise, over));
    let to_eye = eye - at;
    let dist = max(length(to_eye), 0.01);
    alpha *= smoothstep(0.4, 1.2, dist)
        * (1.0 - smoothstep(0.7 * extent.x, extent.x, length(to_eye.xz)));
    if kind != MOTE_FIREFLIES {
        let height = at.y - low.y;
        alpha *= smoothstep(0.0, 1.5, height) * (1.0 - smoothstep(extent.y - 2.0, extent.y, height));
    }
    if kind == MOTE_SAND {
        // Blown in gusts, low over the ground
        let gust = sin(0.35 * at.x - 2.1 * time + 1.5 * sin(0.23 * at.z)) * sin(0.17 * at.z + 0.4 * time);
        alpha *= smoothstep(-0.5, 0.7, gust);
    }
    if alpha < 0.002 {
        return hidden();
    }

    var radius = mix(look.size.x, look.size.y, r.w);
    let smallest = 0.5 * MIN_PIXELS * pixel_size(dist);
    if radius < smallest {
        alpha *= radius / smallest;
        radius = smallest;
    }
    var light = sky_light();
    if under_crown && at.y < crown {
        light *= 0.6;
    }
    var color = mote_color(kind, s.x) * light;

    var position: vec3<f32>;
    if look.streak > 0.0 {
        let way = normalize(vec3(along.x + wind.z, -speed, along.y + wind.w));
        let side = normalize(cross(way, to_eye / dist) + vec3(0.0, 1e-5, 0.0));
        position = at + side * corner.x * radius + way * corner.y * look.streak * 0.5 * mix(0.4, 1.0, s.z);
    } else {
        let spin = (s.y - 0.5) * 2.4 * time + phase;
        var turned = corner;
        if look.kind == LEAF {
            // Tumbling, seen flat then by the edge
            let tumble = cos(1.7 * pace * time + 2.0 * phase);
            turned.x *= mix(0.25, 1.0, abs(tumble));
            color *= mix(0.75, 1.2, tumble * 0.5 + 0.5);
        }
        turned = vec2(
            turned.x * cos(spin) - turned.y * sin(spin),
            turned.x * sin(spin) + turned.y * cos(spin),
        );
        let right = view.world_from_view[0].xyz;
        let up = view.world_from_view[1].xyz;
        position = at + (right * turned.x + up * turned.y) * radius;
    }
    if kind == MOTE_FIREFLIES {
        // Lit by fits, its own light
        color = mote_color(kind, s.x);
        alpha *= smoothstep(-0.1, 0.8, sin(mix(0.9, 1.8, s.y) * time + 3.0 * phase));
    } else if kind == MOTE_SPORES {
        // A faint glimmer in the dark of the woods
        color += mote_color(kind, s.x) * 0.12;
    }
    var out: VertexOutput;
    out.position = clip(position);
    out.uv = corner;
    out.world_y = position.y;
    out.color = vec4(color, alpha);
    out.kind = look.kind;
    out.shape = vec4(0.6, 0.0, s.w, 0.0);
    out.stop = -UNKNOWN;
    return out;
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> VertexOutput {
    let rain_vertices = params.rain * 6u;
    if index < rain_vertices {
        return rain(index / 6u, corner_of(index % 6u));
    }
    let snow_index = index - rain_vertices;
    let snow_vertices = params.snow * 6u;
    if snow_index < snow_vertices {
        return snow(snow_index / 6u, corner_of(snow_index % 6u));
    }
    let splash_index = snow_index - snow_vertices;
    let splash_vertices = params.splashes * 12u;
    if splash_index < splash_vertices {
        return splash(splash_index / 12u, splash_index % 12u);
    }
    let sheet_index = splash_index - splash_vertices;
    let quad = sheet_index / 6u;
    let segments = params.sheets * SHEET_SEGMENTS;
    if quad >= segments {
        return mote(quad - segments, corner_of(sheet_index % 6u));
    }
    return sheet(quad / SHEET_SEGMENTS, quad % SHEET_SEGMENTS, corner_of(sheet_index % 6u));
}

// How much of the streak of a drop covers `uv`: soft across, its head round and its tail
// fading, as the eye smears a falling drop.
fn streak(uv: vec2<f32>, near: f32) -> f32 {
    let spread = mix(4.0, 2.5, near);
    let across = exp(-uv.x * uv.x * spread);
    let along = smoothstep(-1.0, 0.4, uv.y) * (1.0 - smoothstep(0.8, 1.0, uv.y));
    return across * along;
}

// How much of a flake covers `uv`: a soft disc with faint lobes, softer for the near ones,
// which are out of focus.
fn flake(uv: vec2<f32>, softness: f32, seed: f32) -> f32 {
    let dist = length(uv);
    let angle = atan2(uv.y, uv.x);
    let edge = 1.0 - 0.12 * (0.5 + 0.5 * cos(6.0 * angle + seed * 6.2832));
    return 1.0 - smoothstep(edge * (1.0 - softness), edge, dist);
}

// How much of the ring of a splash covers `uv` at `age`, from 0 to 1 of its life: a soft ring
// of water thrown out, gone by half of it.
fn ring(uv: vec2<f32>, age: f32) -> f32 {
    let spread = min(age * 2.0, 1.0);
    let radius = mix(0.2, 0.9, sqrt(spread));
    let width = mix(0.12, 0.25, spread);
    let off = (length(uv) - radius) / width;
    return exp(-off * off) * (1.0 - spread) * (1.0 - spread);
}

// How much of the droplets of a splash cover `uv` (in blocks from its foot) at `age`: a bright
// tick where the drop hits, a crown of water rising around it, and three to five droplets
// thrown up and out, falling back. `pixel` is how many blocks a pixel spans there,
// `length(fwidth(uv))`.
fn droplets(uv: vec2<f32>, pixel: f32, age: f32, seed: f32, on_water: bool) -> f32 {
    let time = age * SPLASH_LIFE;
    let scale = select(1.0, 0.7, on_water);
    var cover = 0.0;
    let count = 3u + u32(seed * 2.999);
    for (var k = 0u; k < count; k++) {
        let r = random4(u32(seed * 65536.0) + k * 31u);
        let angle = (f32(k) + r.x * 0.6) * 6.2832 / f32(count);
        let out_speed = mix(0.3, 0.6, r.y) * scale;
        let up_speed = mix(1.3, 2.3, r.z) * scale;
        let at = vec2(cos(angle) * out_speed * time, up_speed * time - 9.0 * time * time);
        if at.y < -0.005 {
            continue;
        }
        let radius = mix(0.014, 0.022, r.w) * scale * (1.0 - 0.4 * age);
        // At least a pixel wide, and fainter then
        let wide = max(radius, pixel);
        let dist = length(uv - at);
        cover += (1.0 - smoothstep(wide * 0.3, wide, dist)) * (radius * radius) / (wide * wide);
    }
    // At first, a crown of water rises around the drop
    let rise = (uv.y - 0.03 * scale) / (0.018 * scale);
    let crown = exp(-rise * rise)
        * (1.0 - smoothstep(0.04, 0.12 * scale, abs(uv.x)))
        * (1.0 - smoothstep(0.0, 0.3, age));
    let tick_size = max(0.025 * scale, 1.5 * pixel);
    let tick_at = vec2(uv.x * 2.0, uv.y - 0.02 * scale) / tick_size;
    let tick = exp(-dot(tick_at, tick_at)) * (1.0 - smoothstep(0.0, 0.12, age));
    return min(cover + 0.7 * crown + 1.5 * tick, 1.5);
}

// Four numbers from 0 to 1 for the column `cell` of the layer `layer` of a sheet.
fn cell_random(cell: f32, layer: u32) -> vec4<f32> {
    return random4(u32(i32(cell) + 1048576) * 4u + layer * 0x9e3779b9u);
}

// How much of a layer of the pattern of a sheet covers the point `across` (in blocks along the
// sheet, slanted with the fall) and `along` (in blocks up, fallen with the time): in columns
// `width` blocks apart, a streak each `period` blocks, at a place and pace of its own. `pixel`
// is how many blocks a pixel spans across: a streak thinner than that is drawn wider and
// fainter, and blurs into a veil far off.
fn sheet_layer(across: f32, along: f32, width: f32, period: f32, pixel: f32, layer: u32) -> f32 {
    let u = across / width;
    let cell = floor(u);
    let r = cell_random(cell, layer);
    let fall = along / (period * mix(0.8, 1.25, r.y)) + r.x;
    let place = fract(fall);
    let streak_length = mix(0.18, 0.3, r.z);
    let head = smoothstep(0.0, 0.04, place) * (1.0 - smoothstep(streak_length * 0.4, streak_length, place));
    // A streak is 0.01 block wide
    let core = 0.01 / width;
    let wide = max(core, 1.2 * pixel / width);
    let off = (fract(u) - mix(0.2, 0.8, r.w)) / wide;
    return exp(-off * off * 2.5) * head * sqrt(core / wide);
}

// How far apart the columns of a sheet at `radius` are, as close to `width` as whole columns
// around it allow, so that it closes without a seam.
fn columns(radius: f32, width: f32) -> f32 {
    let around = 6.2832 * radius;
    return around / round(around / width);
}

// How much of the sheet of rain covers its point at `world`, `angle` around the eye at
// `radius`: two layers of fine streaks falling, slanted by the wind and swept by its gusts,
// over a faint veil; nothing where the rain stops, nor where no rain falls. `pixel` is how many
// blocks a pixel spans around the eye there, `fwidth(angle * radius)`.
fn sheet_cover(world: vec3<f32>, angle: f32, radius: f32, pixel: f32, index: f32) -> f32 {
    let around = angle * radius;
    let column = floor(world.xz);
    if world.y < stop_height(column) || column_kind(column) != RAIN {
        return 0.0;
    }
    let time = globals.time;
    let wind = wind_drift(world.xz, time);
    let tangent = vec2(-sin(angle), cos(angle));
    let speed = 14.0;
    // Slanted by the mean wind: by the gusts, the slant would sway with the height, and the
    // streaks would curl
    let height = world.y - view.world_position.y;
    let slanted = around + height * dot(weather.wind.xy, tangent) / speed;
    let along = height + speed * time;
    let seed = u32(index) * 2u;
    var cover = sheet_layer(slanted, along, columns(radius, 0.31), 7.0, pixel, seed)
        + 0.8 * sheet_layer(slanted + 0.11, along * 1.07 + 3.0, columns(radius, 0.23), 9.0, pixel, seed + 1u);
    // The gusts sweep the sheets: thicker where they blow harder
    let gust = length(wind.zw) / max(length(weather.wind.xy), 0.01);
    cover *= mix(1.0, gust * gust, weather.wind.z);
    let veil = 0.035;
    // Faded out high above the eye, and under the snow line
    let fade = 1.0 - smoothstep(view.world_position.y + SHEET_RISE - 14.0, view.world_position.y + SHEET_RISE, world.y);
    let snowless = 1.0 - smoothstep(SNOW_LINE - SNOW_BAND, SNOW_LINE + SNOW_BAND, world.y);
    return (0.45 * cover + veil) * fade * snowless;
}

// How much of a leaf or a petal covers `uv`: a small pointed blade.
fn leaf(uv: vec2<f32>) -> f32 {
    let half_width = 0.62 * (1.0 - uv.y * uv.y);
    return 1.0 - smoothstep(half_width - 0.12, half_width + 0.02, abs(uv.x));
}

// How bright a firefly is at `uv`: a bright speck in a faint halo.
fn glow(uv: vec2<f32>) -> f32 {
    let dist = length(uv);
    return (2.5 * exp(-dist * dist * 40.0) + 0.22 * exp(-dist * dist * 5.0)) * (1.0 - smoothstep(0.7, 1.0, dist));
}

// Whether the world drawn hides the fragment at `position`.
fn behind_world(position: vec4<f32>) -> bool {
    let world = textureLoad(depth, vec2<i32>(position.xy), 0);
    // The depth is reversed: nearer is greater
    return position.z < world;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // How many blocks a pixel spans, for the splashes and for the sheets: derivatives are taken
    // in uniform control flow, before the kinds part ways (WebGPU refuses them after)
    let splash_pixel = length(fwidth(in.uv));
    let sheet_pixel = fwidth(in.uv.x * in.uv.y);
    if in.world_y < in.stop || behind_world(in.position) {
        discard;
    }
    var cover = 0.0;
    switch in.kind {
        case RAIN: {
            cover = streak(in.uv, in.shape.x);
        }
        case SNOW: {
            cover = flake(in.uv, in.shape.x, in.shape.z);
        }
        case SPLASH_RING: {
            cover = ring(in.uv, in.shape.y);
        }
        case SPLASH_CROWN: {
            cover = droplets(in.uv, splash_pixel, in.shape.y, in.shape.z, in.shape.w > 0.5);
        }
        case SHEET: {
            let world = vec3(in.world_xz.x, in.world_y, in.world_xz.y);
            cover = sheet_cover(world, in.uv.x, in.uv.y, sheet_pixel, in.shape.x);
        }
        case LEAF: {
            cover = leaf(in.uv);
        }
        case GLOW: {
            // A light, added to the frame
            return vec4(in.color.rgb * in.color.a * glow(in.uv), 0.0);
        }
        default: {
            discard;
        }
    }
    let alpha = min(in.color.a * cover, 1.0);
    if alpha < 0.001 {
        discard;
    }
    return vec4(in.color.rgb * alpha, alpha);
}
