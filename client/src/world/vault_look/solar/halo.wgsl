// The air around a ball of the solar system (`HaloMaterial` in `ball.rs`), seen past its limb:
// the far side of a shell around it, added to the sky, as bright as the line of sight goes near
// the ball and the sun lights it there.

#import bevy_pbr::{
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
}

struct Halo {
    // The middle and the radius of the ball
    centre: vec4<f32>,
    // Toward the sun, and how bright it is on screen
    sun: vec4<f32>,
    // The colour of its air, and how much of the halo is drawn
    air: vec4<f32>,
    // In how many blocks its air thins by e, how far the shell is, against the radius, and how
    // many times farther than it is the halo is drawn
    thin: vec4<f32>,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> halo: Halo;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
}

@vertex
fn vertex(@location(0) position: vec3<f32>) -> VertexOutput {
    let at = halo.centre.xyz + position * halo.centre.w * halo.thin.y;
    var out: VertexOutput;
    out.world_position = at;
    out.position = position_world_to_clip(at);
    out.position.z /= halo.thin.z;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.world_position - view.world_position);
    let to = halo.centre.xyz - view.world_position;
    // Where the line of sight goes nearest the ball, before the camera
    let nearest = dir * max(dot(to, dir), 0.0) - to;
    let high = (length(nearest) - halo.centre.w) / halo.thin.x;
    // none where the shell ends
    let end = halo.centre.w * (halo.thin.y - 1.0) / halo.thin.x;
    let dense = exp(-max(high, 0.0)) - exp(-end);
    let sun_up = dot(normalize(nearest), halo.sun.xyz);
    let lit = smoothstep(-0.3, 0.35, sun_up);
    // redder where the sun is low, and lit from behind toward it
    let low = mix(vec3(1.25, 0.5, 0.22), halo.air.rgb, smoothstep(-0.12, 0.22, sun_up));
    let toward = pow(max(dot(dir, halo.sun.xyz), 0.0), 12.0);
    let light = halo.sun.w * halo.air.w * max(dense, 0.0) * lit * (0.5 + 1.6 * toward);
    return vec4(low * light, 0.0);
}
