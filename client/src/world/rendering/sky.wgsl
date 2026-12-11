// The sky of the atmosphere, the physical sky of the shaders (`shaders.rs`), read
// from its environment map, under the overcast of the weather (`overcast.rs`): the chunks fade
// into it, the water reflects it, and the horizon skirt hides the ground of the planet with it.
// A material that imports this binds `WeatherShading` at 107.

#define_import_path rustcraft::sky

#import bevy_pbr::mesh_view_bindings::{view, light_probes}
#ifdef ENVIRONMENT_MAP
#ifdef MULTIPLE_LIGHT_PROBES_IN_ARRAY
#import bevy_pbr::mesh_view_bindings::{specular_environment_maps, environment_map_sampler}
#else
#import bevy_pbr::mesh_view_bindings::{specular_environment_map, environment_map_sampler}
#endif
#endif

#import rustcraft::weather::{Weather, FLASH_COLOR}

// `WeatherShading` in `overcast.rs`
@group(#{MATERIAL_BIND_GROUP}) @binding(107) var<storage, read> weather: Weather;

// `v` turned by the quaternion `q`.
fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

// The physical sky toward `dir`, as the environment map of the atmosphere holds it, at the
// exposure of the view, however much it lights the world; `blur` from 0, sharp, to 1, the
// roughest of its mips. None without the map.
fn clear_sky_radiance(dir: vec3<f32>, blur: f32) -> vec3<f32> {
#ifdef ENVIRONMENT_MAP
    if light_probes.view_cubemap_index < 0 {
        return vec3(0.0);
    }
    var at = quat_rotate(light_probes.view_rotation, dir);
    // Cube maps are left-handed
    at.z = -at.z;
#ifdef MULTIPLE_LIGHT_PROBES_IN_ARRAY
    let index = light_probes.view_cubemap_index;
    let level = blur * f32(textureNumLevels(specular_environment_maps[index]) - 1u);
    let radiance = textureSampleLevel(
        specular_environment_maps[index], environment_map_sampler, at, level,
    ).rgb;
#else
    let level = blur * f32(light_probes.smallest_specular_mip_level_for_view);
    let radiance = textureSampleLevel(specular_environment_map, environment_map_sampler, at, level).rgb;
#endif
    return radiance * view.exposure;
#else
    return vec3(0.0);
#endif
}

// How bright a flash of lightning makes the overcast sky, on screen: a little all over, and
// most toward the flash in the clouds.
const FLASH_SKY: f32 = 0.05;
const FLASH_SKY_TOWARD: f32 = 0.55;

// The overcast sky toward `dir`, as seen on screen: lighter at the horizon, darker up high,
// and at sunrise and sunset, warm low toward the sun; lit by a flash of lightning, most toward
// it.
fn overcast_sky(dir: vec3<f32>) -> vec3<f32> {
    let up = smoothstep(0.0, 0.7, dir.y);
    let toward = max(dot(dir.xz / max(length(dir.xz), 1e-4), weather.sun.xy), 0.0);
    let glow = weather.glow.rgb * toward * toward * toward * (1.0 - smoothstep(-0.05, 0.45, dir.y));
    var sky = mix(weather.horizon.rgb, weather.zenith.rgb, up) + glow;
    if weather.flash > 0.0 {
        let lobe = pow(max(dot(dir, weather.flash_dir.xyz), 0.0), 8.0);
        sky += FLASH_COLOR * weather.flash * (FLASH_SKY + FLASH_SKY_TOWARD * lobe);
    }
    return sky;
}

// What the biomes around the camera multiply the sky toward `dir` by (`biome_look.rs`): the
// tint of their sky up high, and with that of their fog toward the horizon; exactly 1 where
// they tint nothing.
fn biome_sky_tint(dir: vec3<f32>) -> vec3<f32> {
    if weather.sky_tint.w == 0.0 {
        return vec3(1.0);
    }
    let up = smoothstep(0.0, 0.35, dir.y);
    return vec3(1.0) + mix(weather.haze_tint.rgb, weather.sky_tint.rgb, up);
}

// The sky toward `dir` as seen: the physical sky, under the overcast of the weather, tinted by
// the biomes around, behind the dust of a planet.
fn sky_radiance(dir: vec3<f32>, blur: f32) -> vec3<f32> {
    let sky = mix(clear_sky_radiance(dir, blur), overcast_sky(dir), weather.overcast)
        * biome_sky_tint(dir);
    let dust = dust_toward(dir);
    return mix(sky, dust.rgb, dust.a);
}

// The dust of the air of the planet around the camera toward `dir`, where nothing of the planet
// is: thick along the ground, thin overhead, brighter around the sun.
fn dust_toward(dir: vec3<f32>) -> vec4<f32> {
    if weather.dust.w <= 0.0 {
        return vec4(0.0);
    }
    let up = dot(dir, weather.dust_up.xyz);
    let thick = weather.dust.w * mix(1.0, 0.62, smoothstep(0.0, 0.8, up));
    let around = pow(max(dot(dir, weather.to_sun.xyz), 0.0), 10.0);
    let light = weather.dust.rgb * mix(1.0, 0.62, smoothstep(0.0, 0.9, up));
    return vec4(light * (1.0 + 0.9 * around), thick);
}

// `color` seen `distance` blocks off through that dust.
fn through_the_dust(color: vec3<f32>, distance: f32) -> vec3<f32> {
    return mix(color, weather.dust.rgb, weather.dust.w * (1.0 - exp(-distance / 420.0)));
}

// Whether the view has a sky to read: the environment map of the atmosphere.
fn has_sky() -> bool {
#ifdef ENVIRONMENT_MAP
    return light_probes.view_cubemap_index >= 0;
#else
    return false;
#endif
}

// `dir`, raised to just above the horizon, toward the same side, if it points under it: under
// the horizon, past the chunks, is the ground of the planet, which the horizon skirt hides.
// Straight down has no side: it takes one, rather than the zenith.
fn horizon_direction(dir: vec3<f32>) -> vec3<f32> {
    if dir.y >= 0.03 {
        return normalize(dir);
    }
    let flat = length(dir.xz);
    let side = select(vec2(1.0, 0.0), dir.xz / max(flat, 1e-6), flat > 1e-4);
    return normalize(vec3(side.x, 0.03, side.y));
}

// `horizon_direction` for a horizon `dip` (a sine) under the camera's horizontal: up the vault,
// the sky is drawn from higher in its air, and the ground of the planet starts lower.
fn horizon_direction_under(dir: vec3<f32>, dip: f32) -> vec3<f32> {
    if dip <= 0.0 {
        return horizon_direction(dir);
    }
    let lowest = 0.03 - dip;
    let at = normalize(dir);
    if at.y >= lowest {
        return at;
    }
    let flat = length(dir.xz);
    let side = select(vec2(1.0, 0.0), dir.xz / max(flat, 1e-6), flat > 1e-4);
    let across = sqrt(max(1.0 - lowest * lowest, 0.0));
    return vec3(side.x * across, lowest, side.y * across);
}

// The colour of the sky that hides the ground of the planet toward `dir`, for a horizon `dip`
// under the camera's horizontal (`horizon_direction_under`): the sky at the horizon, and up the
// vault, darker the farther under the horizon, where space shows past the edge of the world
// rather than the glow of the air along it, and read from a blurred mip, whose texels do not
// streak that thin glow.
fn sky_under_horizon(dir: vec3<f32>, dip: f32) -> vec3<f32> {
    if dip <= 0.0 {
        return sky_radiance(horizon_direction(dir), 0.0);
    }
    let up_the_vault = smoothstep(0.0, 0.1, dip);
    let sky = sky_radiance(horizon_direction_under(dir, dip), 0.4 * up_the_vault);
    let under = 0.03 - dip - normalize(dir).y;
    return sky * (1.0 - smoothstep(0.0, 0.15, under) * up_the_vault);
}
