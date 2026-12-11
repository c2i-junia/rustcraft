// The far bodies (`FarBodyMaterial` in `far_bodies.rs`): a body a pack declares, the Pâle,
// drawn as a smooth rounded cube under its surface, in the colour of its look block. Lit by the
// direction of the sun by night too, as a moon is: its faces turned to the sun bright, the
// others as dark as the light around. Opaque, it hides the sky and the stars behind it; the
// clouds of the rain hide it as they hide the sun, and with the shaders off it fades from far
// away into the colour behind the world, as the physical sky's air hazes it otherwise.

#import bevy_pbr::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
}
#import rustcraft::sky::{has_sky, sky_radiance}

struct FarBodyParams {
    // Toward the sun, and in `w` how bright the faces turned to it are
    sun: vec4<f32>,
    // The colour behind the world without the physical sky, and in `w` how much of it the air
    // lays over the body from far away
    behind: vec4<f32>,
    // How bright the faces turned from the sun are
    ambient: f32,
    // How bright the faces turned down are, lit by the sunlit ground under them
    groundshine: f32,
    // How much of it the clouds of the rain hide
    hidden: f32,
    // Within this distance of the camera nothing is drawn: the chunks are there
    near: f32,
    // In how many blocks the air hazes it as much as `behind.w` says
    haze_distance: f32,
}
@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> body: FarBodyParams;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let to = in.world_position.xyz - view.world_position;
    let distance = length(to);
    if distance < body.near {
        discard;
    }
    var albedo = vec3(0.6);
#ifdef VERTEX_COLORS
    albedo = in.color.rgb;
#endif
    // A terminator a little soft, as the craters along it would make it
    let normal = normalize(in.world_normal);
    let toward = dot(normal, body.sun.xyz);
    let lit = clamp((toward + 0.04) / 1.04, 0.0, 1.0);
    let below = max(-normal.y, 0.0);
    var color = albedo * (body.ambient + body.sun.w * lit + body.groundshine * below);
    let dir = to / distance;
    var behind = body.behind.rgb;
    var haze = 0.0;
    if has_sky() {
        behind = sky_radiance(dir, 0.0);
    } else {
        haze = body.behind.w * (1.0 - exp(-distance / body.haze_distance));
    }
    color = mix(color, behind, max(haze, body.hidden));
    return vec4(color, 1.0);
}
