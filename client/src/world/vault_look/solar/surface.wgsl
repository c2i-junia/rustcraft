// How the ground of a ball of the solar system is lit and seen through its air and its clouds
// (`Ball` in `ball.rs`): the same for the ball drawn from space (`ball.wgsl`) and for the globe
// under the vault once it bends as the ball does (`globe.wgsl`), so that nothing shows where one
// takes over from the other.

#define_import_path rustcraft::ball

#import rustcraft::sky::quat_rotate

struct Ball {
    // Its middle in the map, as the camera sees it, and its radius
    centre: vec4<f32>,
    // Toward the sun, and how bright on screen the light of the sun is
    sun: vec4<f32>,
    // The turn from the axes of the map to those its ground is painted in
    turn: vec4<f32>,
    // The turn of its clouds over its ground
    clouds: vec4<f32>,
    // The colour of its air lit by the sun, and how thick it is
    air: vec4<f32>,
    // The colour laid over it from afar without the physical sky, and how much of it
    haze: vec4<f32>,
    // How far the chunks shown around the camera reach, aside and up and down, where its ground
    // sinks under theirs, and by how much
    chunks: vec2<f32>,
    inset: f32,
    // Within this distance of the camera nothing is drawn
    near: f32,
    // How bright what no sun lights is
    ambient: f32,
    // How thick its clouds are drawn
    cloudy: f32,
    // How much of it the clouds of the world hide from the ground
    hidden: f32,
    // How many times farther it is drawn than it is, for the air of the world to lie before it
    farther: f32,
    // How bright the light the other balls give its night is, and where from
    shine: vec4<f32>,
    // How much of the ground of the globe is already painted as the ball's, and how much of it
    // already stands at its heights (`globe.wgsl`)
    blend: f32,
    // The angle a texel of its maps spans
    texel: f32,
    // How thick the dust of its air lies before the camera in it
    dust: f32,
    raised: f32,
}

// `v` in the axes of the map, from those of the ground of `ball`.
fn to_map(ball: Ball, v: vec3<f32>) -> vec3<f32> {
    return quat_rotate(vec4(-ball.turn.xyz, ball.turn.w), v);
}

const UNBENT: vec4<f32> = vec4(0.0, 0.0, 0.0, 1.0);

// Where in its maps the ground of `ball` is that is drawn toward `up` in the map, turned there
// by `bend` from where the ball has it.
fn painted_at(ball: Ball, bend: vec4<f32>, up: vec3<f32>) -> vec3<f32> {
    return quat_rotate(ball.turn, quat_rotate(vec4(-bend.xyz, bend.w), up));
}

// The light the ground of `ball` sends to the eye: `up` its way from the middle, `to_eye` the
// way to the camera, both in the map, `bend` as `painted_at` takes it, and `footprint` the angle
// a pixel spans in its maps.
fn ball_light(
    ball: Ball,
    ground_map: texture_cube<f32>,
    height_map: texture_cube<f32>,
    cloud_map: texture_cube<f32>,
    cube_sampler: sampler,
    up: vec3<f32>,
    to_eye: vec3<f32>,
    bend: vec4<f32>,
    footprint: f32,
) -> vec3<f32> {
    let sun = ball.sun.xyz;
    let p = painted_at(ball, bend, up);
    let level = max(log2(footprint / ball.texel), 0.0);
    let ground = textureSampleLevel(ground_map, cube_sampler, p, level);

    // The slope of the ground, from its height on either side
    let aside = select(vec3(0.0, 1.0, 0.0), vec3(1.0, 0.0, 0.0), abs(p.y) > 0.9);
    let t1 = normalize(cross(p, aside));
    let t2 = cross(p, t1);
    let e = max(ball.texel, footprint);
    let rise = vec2(
        textureSampleLevel(height_map, cube_sampler, p + t1 * e, level).r
            - textureSampleLevel(height_map, cube_sampler, p - t1 * e, level).r,
        textureSampleLevel(height_map, cube_sampler, p + t2 * e, level).r
            - textureSampleLevel(height_map, cube_sampler, p - t2 * e, level).r,
    ) / (2.0 * e * ball.centre.w);
    let normal = quat_rotate(bend, to_map(ball, normalize(p - t1 * rise.x - t2 * rise.y)));

    // The day fades over a band where there is air, and is cut short where there is none
    let air = ball.air.w;
    let sun_up = dot(up, sun);
    let day = smoothstep(mix(-0.03, -0.1, air), mix(0.05, 0.16, air), sun_up);
    let warm = mix(
        vec3(1.0),
        mix(vec3(1.0, 0.48, 0.22), vec3(1.0), smoothstep(0.0, 0.32, sun_up)),
        air,
    );
    let sunlight = ball.sun.w * day * warm;
    let shine = ball.shine.w * max(dot(normal, ball.shine.xyz), 0.0);
    var color = ground.rgb * (sunlight * max(dot(normal, sun), 0.0) + ball.ambient + shine);

    // The sun on the sea
    if ground.a > 0.01 {
        let facing = max(dot(up, normalize(sun + to_eye)), 0.0);
        let glint = 0.22 * pow(facing, 60.0) + 0.6 * pow(facing, 700.0);
        color += sunlight * ground.a * glint * vec3(1.0, 0.93, 0.8);
    }

    if ball.cloudy > 0.0 {
        let over = quat_rotate(ball.clouds, p);
        // The shadow they cast, as far aside as the sun is low
        let slant = (sun - up * sun_up) * 0.012 / max(sun_up, 0.25);
        let shadowing = quat_rotate(ball.clouds, painted_at(ball, bend, up + slant));
        let shadow = textureSampleLevel(cloud_map, cube_sampler, shadowing, level).r;
        color *= 1.0 - 0.55 * shadow * ball.cloudy * day;
        let cover = textureSampleLevel(cloud_map, cube_sampler, over, level).r;
        // thicker toward the sun than away from it
        let thin = textureSampleLevel(
            cloud_map, cube_sampler,
            quat_rotate(ball.clouds, painted_at(ball, bend, up + (sun - up * sun_up) * 0.006)),
            level,
        ).r;
        let body = clamp(1.0 + 0.9 * (cover - thin), 0.6, 1.3);
        let lit = sunlight * (0.12 + 0.6 * max(sun_up, 0.0)) * body + ball.ambient * 0.8;
        color = mix(color, vec3(0.6, 0.62, 0.66) * lit, cover * 0.92 * ball.cloudy);
    }

    if air > 0.0 {
        // Its air, thicker the more aside one looks through it
        let facing = max(dot(up, to_eye), 0.0);
        let depth = 1.0 - exp(-0.055 * air * (1.0 / (facing + 0.05) - 0.75));
        let glow = mix(vec3(1.0, 0.55, 0.3), vec3(1.0), smoothstep(-0.1, 0.14, sun_up));
        let lit = smoothstep(-0.18, 0.3, sun_up);
        color = mix(color, ball.air.rgb * ball.sun.w * glow * lit, depth);
    }
    return color;
}
