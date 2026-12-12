// The globe (`GlobeLook` in `globe.rs`): the ground under the vault painted from the seed, a
// mesh of the world's columns at their heights, bent down around the camera that draws it, more
// as the camera climbs, onto a sphere of radius `1 / curvature` whose top is the sea under the
// camera. Lit as the chunks are, it fades into the sky at the horizon where its far edge would
// show, and wholly into it where the vault starts, where it is not yet seen.

#import bevy_pbr::{
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    mesh_functions,
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    view_transformations::position_world_to_clip,
}
#ifdef DISTANCE_FOG
#import bevy_pbr::mesh_view_bindings::fog
#endif
#import rustcraft::ball::{Ball, ball_light}
#import rustcraft::sky::{has_sky, quat_rotate, sky_under_horizon}

struct GlobeParams {
    // 1 / the radius of the sphere the ground is bent onto: 0, flat
    curvature: f32,
    // The height the sphere's radius is taken at: its top, under the camera
    datum: f32,
    // From 0, wholly the colour of the sky at the horizon, to 1, the ground as it is
    presence: f32,
    // The horizontal distances from the camera over which the far edge fades into the sky
    fade_start: f32,
    fade_end: f32,
    // How far under the camera's horizontal the horizon of the sky lies, as a sine
    // (`vault_look::VaultSky`)
    dip: f32,
    // From 0 at night, as dark as the world then, to 1 by day (`graphics::daylight`)
    daylight: f32,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> globe: GlobeParams;
// The ball of the Earth in a solar system, and its maps: the ground turns into it by `blend`
@group(#{MATERIAL_BIND_GROUP}) @binding(101) var<uniform> ball: Ball;
@group(#{MATERIAL_BIND_GROUP}) @binding(102) var ground_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(103) var height_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(104) var cloud_map: texture_cube<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(106) var cube_sampler: sampler;

// How bright the ground is at night, against the day: as the ambient light of the world then
// (`NIGHT_AMBIENT` against `DAY_AMBIENT` in `graphics.rs`)
const NIGHT: f32 = 0.15;

struct Bent {
    position: vec3<f32>,
    normal: vec3<f32>,
}

// The point `p` of the flat world and its normal `n`, bent onto the sphere: the column `s`
// blocks from the camera goes `s` blocks along the sphere from its top, at its height above
// the datum over the sphere.
fn bend(p: vec3<f32>, n: vec3<f32>) -> Bent {
    let d = p.xz - view.world_position.xz;
    let s = length(d);
    if globe.curvature <= 0.0 || s < 1e-3 {
        return Bent(p, n);
    }
    let angle = s * globe.curvature;
    let r = 1.0 / globe.curvature + (p.y - globe.datum);
    let away = d / s;
    let half = sin(angle * 0.5);
    let sin_a = sin(angle);
    let cos_a = cos(angle);
    // r (1 - cos) without the loss of a large radius
    let y = p.y - 2.0 * r * half * half;
    let xz = view.world_position.xz + away * (r * sin_a);
    // The normal turns away from the camera as much
    let along = dot(n.xz, away);
    let across = n.xz - away * along;
    let turned_along = along * cos_a + n.y * sin_a;
    let turned_up = n.y * cos_a - along * sin_a;
    let normal_xz = across + away * turned_along;
    return Bent(vec3(xz.x, y, xz.y), normalize(vec3(normal_xz.x, turned_up, normal_xz.y)));
}

// The turn that bends the ground `way` along the ball of the Earth from under the camera, toward
// `away`, to `angle` along the sphere of the globe, rounder or flatter than the ball.
fn bend_from_the_ball(away: vec2<f32>, way: f32, angle: f32) -> vec4<f32> {
    let half = (angle - way) * 0.5;
    return vec4(vec3(away.y, 0.0, -away.x) * sin(half), cos(half));
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let world = mesh_functions::mesh_position_local_to_world(
        world_from_local, vec4(vertex.position, 1.0),
    ).xyz;
    let normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex.instance_index);
    var bent = bend(world, normal);
    if ball.raised > 0.0 {
        let aside = world.xz - view.world_position.xz;
        let way = length(aside) / ball.centre.w;
        let away = aside / max(length(aside), 1e-3);
        let up = vec3(away.x * sin(way), cos(way), away.y * sin(way));
        let height = textureSampleLevel(
            height_map, cube_sampler, quat_rotate(ball.turn, up), 0.0,
        ).r;
        let on_the_ball = ball.centre.xyz + up * (ball.centre.w + height);
        bent.position = mix(bent.position, on_the_ball, ball.raised);
    }
    out.world_position = vec4(bent.position, 1.0);
    out.position = position_world_to_clip(bent.position);
    out.world_normal = bent.normal;
#ifdef VERTEX_COLORS
    out.color = vertex.color;
#endif
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = vertex.instance_index;
#endif
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4(out.color.rgb * mix(NIGHT, 1.0, globe.daylight), out.color.a);
    let to = in.world_position.xyz - view.world_position;
    // Where on the ball the ground drawn here is, as far along it as along the globe
    let radius = 1.0 / max(globe.curvature, 1e-6);
    let out_of_it = vec3(to.x, in.world_position.y - globe.datum + radius, to.z);
    let up = normalize(out_of_it);
    let across = length(to.xz);
    let angle = atan2(across, out_of_it.y);
    let bend = bend_from_the_ball(to.xz / max(across, 1e-3), angle * radius / ball.centre.w, angle);
    let at = quat_rotate(vec4(-bend.xyz, bend.w), up);
    let footprint = sqrt(length(dpdx(at)) * length(dpdy(at)));
    if ball.blend > 0.0 {
        let as_the_ball = ball_light(
            ball, ground_map, height_map, cloud_map, cube_sampler,
            up, -normalize(to), bend, footprint,
        );
        out.color = vec4(mix(out.color.rgb, as_the_ball, ball.blend), out.color.a);
    }
    let far = smoothstep(globe.fade_start, globe.fade_end, length(to.xz));
    let amount = max(1.0 - globe.presence, far);
    if amount > 0.0 {
        // The colour the horizon skirt and the chunks fade into
        var sky = out.color.rgb;
        if has_sky() {
            sky = sky_under_horizon(to, globe.dip);
        } else {
#ifdef DISTANCE_FOG
            sky = fog.base_color.rgb;
#endif
        }
        out.color = vec4(mix(out.color.rgb, sky, amount), 1.0);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
