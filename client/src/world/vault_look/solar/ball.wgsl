// A ball of the solar system (`BallMaterial` in `ball.rs`), the Earth from space or a planet from
// anywhere: a ball of squares raised by its heights, its ground lit by `rustcraft::ball`. Where
// the chunks around the camera are shown, it sinks under them, and they cover it.

#import bevy_pbr::{
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
}
#import rustcraft::ball::{Ball, UNBENT, ball_light, to_map}
#import rustcraft::sky::{dust_toward, has_sky, sky_radiance, through_the_dust}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> ball: Ball;
@group(#{MATERIAL_BIND_GROUP}) @binding(101) var ground_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(102) var height_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(103) var cloud_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(104) var cube_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    // The way from the middle, in the axes of its ground
    @location(0) position: vec3<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    let up = to_map(ball, vertex.position);
    let height = textureSampleLevel(height_map, cube_sampler, vertex.position, 0.0).r;
    // Seen small, its mountains would make a pebble of it
    let apart = length(ball.centre.xyz - view.world_position) / ball.centre.w;
    let relief = 1.0 - 0.7 * smoothstep(4.0, 12.0, apart);
    var at = ball.centre.xyz + up * (ball.centre.w + height * relief);
    if ball.inset > 0.0 {
        // under the chunks shown, and up to its ground from their edge on
        let apart = abs(at - view.world_position);
        let edge = max(max(apart.x, apart.z) / ball.chunks.x, apart.y / ball.chunks.y);
        at -= up * ball.inset * (1.0 - smoothstep(0.8, 1.05, edge));
    }
    var out: VertexOutput;
    out.world_position = at;
    out.position = position_world_to_clip(at);
    out.position.z /= ball.farther;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let to = in.world_position - view.world_position;
    let distance = length(to);
    let out = in.world_position - ball.centre.xyz;
    let up = normalize(out);
    let along = length(dpdx(up)) * length(dpdy(up));
    if distance < ball.near {
        discard;
    }
    let dir = to / distance;
    var color = ball_light(
        ball, ground_map, height_map, cloud_map, cube_sampler, up, -dir, UNBENT, sqrt(along),
    );
    if ball.near > 0.0 {
        color = through_the_dust(color, distance);
    } else {
        // another ball, past all the dust of the one the camera is on
        let dust = dust_toward(dir);
        color = mix(color, dust.rgb, dust.a);
    }
    if has_sky() {
        if ball.hidden > 0.0 {
            color = mix(color, sky_radiance(dir, 0.0), ball.hidden);
        }
    } else {
        // the sky is before it: added to what it shows
        color = mix(color, ball.haze.rgb, ball.hidden) + ball.haze.rgb * ball.haze.w * (1.0 - ball.hidden);
    }
    return vec4(color, 1.0);
}
