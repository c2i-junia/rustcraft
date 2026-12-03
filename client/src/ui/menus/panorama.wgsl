// The panorama behind the main menu (`panorama.rs`): the cubemap seen by a camera turned `yaw`
// about the vertical and `pitch` about its right, darkened by `brightness`, over the whole node.

#import bevy_ui::ui_vertex_output::UiVertexOutput

struct PanoramaSettings {
    yaw: f32,
    pitch: f32,
    // The tangent of half the vertical field of view
    tan_half_fov: f32,
    brightness: f32,
}

@group(1) @binding(0) var<uniform> settings: PanoramaSettings;
@group(1) @binding(1) var cubemap: texture_cube<f32>;
@group(1) @binding(2) var cubemap_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    // The direction of the pixel for a camera that looks to -Z, up +Y
    let aspect = in.size.x / in.size.y;
    var d = vec3(
        (in.uv.x * 2.0 - 1.0) * settings.tan_half_fov * aspect,
        (1.0 - in.uv.y * 2.0) * settings.tan_half_fov,
        -1.0,
    );
    // Turned about X by the pitch, then about Y by the yaw
    let cp = cos(settings.pitch);
    let sp = sin(settings.pitch);
    d = vec3(d.x, d.y * cp - d.z * sp, d.y * sp + d.z * cp);
    let cy = cos(settings.yaw);
    let sy = sin(settings.yaw);
    d = vec3(d.x * cy + d.z * sy, d.y, -d.x * sy + d.z * cy);
    // The faces are laid out as for Bevy's skybox, which samples the cube with z negated
    let colour = textureSample(cubemap, cubemap_sampler, d * vec3(1.0, 1.0, -1.0));
    return vec4(colour.rgb * settings.brightness, 1.0);
}
