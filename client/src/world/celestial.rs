use crate::player::CurrentPlayerMarker;
use crate::portal::{BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER};
use crate::shader_assets::{embed_shader, embedded_shader};
use crate::state::GameState;
use crate::world::overcast::Overcast;
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::vault_look::solar::sky::SolarSky;
use crate::world::vault_look::{horizon_dip, star_visibility, VaultRise};
use crate::world::weather::ClientWeather;
use crate::world::{GraphicsSettings, ShaderQuality};
use bevy::{
    asset::embedded_path,
    camera::visibility::{NoFrustumCulling, RenderLayers},
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use shared::DAY_DURATION_IN_TICKS;
use std::f32::consts::PI;

/// The anchor of the sun, the moon and the stars: rotating it moves them across the sky.
#[derive(Component)]
pub struct CelestialRoot;

/// The quad of the sun or of the moon, or the sphere of the stars.
#[derive(Component)]
pub struct CelestialBody;

/// The sun, drawn in the sky.
#[derive(Component)]
pub struct SunLight;

/// The moon, drawn in the sky opposite the sun.
#[derive(Component)]
pub struct MoonLight;

/// The stars, drawn all around the sky, which turn with it.
#[derive(Component)]
pub struct Stars;

/// The light of the sky: that of the sun by day and of the moon by night, from where it is.
/// One light, whose shadows are never turned off and on with the time of day: Bevy 0.19 no
/// longer draws the shadows of the meshes it had once drawn when they are turned on again.
#[derive(Component)]
pub struct SkyLight;

const SUN_ILLUMINANCE: f32 = 5000.;
const MOON_ILLUMINANCE: f32 = 500.;
const MOON_LIGHT_COLOR: Color = Color::srgb(0.788, 0.824, 0.871);
/// How high above the horizon the sun or the moon gives its full light, as the sine of its
/// height: lower, it fades out, to nothing on the horizon, where the other one takes over.
const HORIZON_FADE: f32 = 0.1;
/// How far the path of the sun and of the moon leans from the vertical, toward -X, as in the
/// shader packs: never right overhead, they cast shadows at noon too.
const PATH_TILT_DEGREES: f32 = 30.;
/// How far the sun, the moon and the stars are drawn from the player. Drawn on the far plane,
/// they are behind everything whatever this is; far, they are sorted behind the clouds. They
/// stand for directions, and seen from a portal camera thousands of blocks away they must be in
/// the same one: from 10 000 blocks away, they are off by 0.6°.
const CELESTIAL_DISTANCE: f32 = 1_000_000.;
/// The angular size of the square of the sun and of the moon, in radians: ten times as large
/// as the real ones, as games draw them.
const SUN_RADIUS: f32 = 0.045;
const MOON_RADIUS: f32 = 0.035;
/// How much brighter the sun, the moon and the stars are drawn with the physical sky, whose
/// tonemapping dims what is as bright as white.
const PHYSICAL_SKY_INTENSITY: f32 = 4.;
/// How many days the moon takes to wax and wane.
const MOON_CYCLE_DAYS: u64 = 8;

/// What `celestial.wgsl` draws: the sun, the moon or the stars, added to the sky behind them.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct CelestialMaterial {
    #[uniform(0)]
    pub params: CelestialParams,
}

/// `CelestialParams` in `celestial.wgsl`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct CelestialParams {
    /// `CelestialKind` as a number.
    pub kind: u32,
    /// From 0 to 1: the full moon at 0, the new moon at 0.5; for the sun, how black the sky
    /// behind it is.
    pub phase: f32,
    /// How much of the glow around the sun or the moon is drawn; for the stars, 1 where no moon
    /// is drawn opposite the sun, which else hides those behind it.
    pub glow: f32,
    /// How visible the body is, from 0 to 1.
    pub visibility: f32,
    /// How bright it is drawn.
    pub intensity: f32,
    /// How far under the camera's horizontal it still shows, as a sine: up the vault, the
    /// horizon lies lower (`vault_look::horizon_dip`).
    pub horizon: f32,
    /// The colour of the sun or of the moon.
    pub color: Vec4,
}

/// What a `CelestialMaterial` draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CelestialKind {
    Sun = 0,
    Moon = 1,
    Stars = 2,
}

impl Material for CelestialMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded_shader(embedded_path!("celestial.wgsl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded_shader(embedded_path!("celestial.wgsl"))
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    /// The stars first, then the sun and the moon, then whatever else is seen through: the
    /// transparent meshes are drawn from the farthest. A body is up to `CELESTIAL_DISTANCE`
    /// nearer than the camera along its view, behind it, and the bias outweighs that.
    fn depth_bias(&self) -> f32 {
        if self.params.kind == CelestialKind::Stars as u32 {
            -5. * CELESTIAL_DISTANCE
        } else {
            -3. * CELESTIAL_DISTANCE
        }
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
        ])?];
        // The sphere of the stars is seen from inside
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// Makes `CelestialMaterial` drawable.
pub fn celestial_material_plugin(app: &mut App) {
    embed_shader!(app, "celestial.wgsl");
    app.add_plugins(MaterialPlugin::<CelestialMaterial>::default());
}

/// Spawns the sun and the moon, opposite each other around an anchor that follows the player,
/// the stars around them and the light of the sky: rotating the anchor moves them all across
/// the sky. They are drawn so far away (`CELESTIAL_DISTANCE`) that every camera sees them in the
/// same direction, a portal camera standing far from the player included, and never culled.
pub fn setup_main_lighting(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CelestialMaterial>>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    graphics: Option<Res<GraphicsSettings>>,
) {
    let mut material = |kind: CelestialKind| {
        MeshMaterial3d(materials.add(CelestialMaterial {
            params: CelestialParams {
                kind: kind as u32,
                visibility: 1.,
                intensity: 1.,
                color: Vec4::ONE,
                ..default()
            },
        }))
    };
    // A quad facing the player, `CELESTIAL_DISTANCE` away along +Z of its body
    let mut body = |kind: CelestialKind, side: f32, transform: Transform| {
        let quad = meshes.add(Rectangle::new(side, side));
        let child = (
            Mesh3d(quad),
            material(kind),
            Transform::from_translation(Vec3::new(0., 0., CELESTIAL_DISTANCE))
                .looking_at(Vec3::ZERO, Vec3::Y),
            NotShadowCaster,
            NotShadowReceiver,
            // Far beyond the far plane the cameras cull with
            NoFrustumCulling,
            CelestialBody,
        );
        commands
            .spawn((transform, Visibility::default()))
            .with_child(child)
            .id()
    };
    // The quad of the sun spans its glow, 8 radii across; that of the moon 4
    let sun_light = body(
        CelestialKind::Sun,
        8. * SUN_RADIUS * CELESTIAL_DISTANCE,
        Transform::IDENTITY,
    );
    let moon_light = body(
        CelestialKind::Moon,
        4. * MOON_RADIUS * CELESTIAL_DISTANCE,
        Transform::from_rotation(Quat::from_rotation_y(PI)),
    );
    commands.entity(sun_light).insert(SunLight);
    commands.entity(moon_light).insert(MoonLight);
    let sphere = meshes.add(Sphere::new(CELESTIAL_DISTANCE).mesh().ico(4).unwrap());
    let stars = commands
        .spawn((
            Stars,
            CelestialBody,
            Mesh3d(sphere),
            material(CelestialKind::Stars),
            Transform::IDENTITY,
            NotShadowCaster,
            NotShadowReceiver,
            NoFrustumCulling,
        ))
        .id();
    let sky_light = commands
        .spawn((
            SkyLight,
            DirectionalLight {
                illuminance: SUN_ILLUMINANCE,
                shadow_maps_enabled: graphics.is_none_or(|graphics| graphics.shadows),
                ..default()
            },
            // A light shadows only the meshes of its layers: the body of the player in first
            // person, seen only through the portals, keeps its shadow, and so do the chunks only
            // the portals show, around a far twin, as the player sees them after crossing. Which
            // of these cast in which view is the meshing's (`render::shadow_role`): none of
            // them in the player's own. The faces the player's camera sees from behind cast
            // theirs as any (`render::SolidView`)
            RenderLayers::from_layers(&[0, BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER]),
            Transform::IDENTITY,
        ))
        .id();

    // Where the player stands (`update_celestial_bodies`), not a child of its body: the body
    // turns with its gravity, and the sky and its light would turn with it
    let at = player
        .single()
        .map_or(Vec3::ZERO, |player| player.translation);
    commands
        .spawn((
            CelestialRoot,
            DespawnOnExit(GameState::Game),
            Transform::from_translation(at),
            Visibility::default(),
        ))
        .add_children(&[sun_light, moon_light, stars, sky_light]);
}

/// How the sky is turned at the world clock `tick`: the sun is at `sky_rotation(tick) *
/// Vec3::Z` from the player, the moon opposite. It turns around X, on a path leaning toward -X.
pub fn sky_rotation(tick: u64) -> Quat {
    let normalized_time = (tick % DAY_DURATION_IN_TICKS) as f32 / DAY_DURATION_IN_TICKS as f32;
    Quat::from_rotation_z(PATH_TILT_DEGREES.to_radians())
        * Quat::from_rotation_x(normalized_time * 2.0 * PI)
}

/// How high the sun is at the world clock `tick`: highest at noon, 0 on the horizon, lowest at
/// midnight, as the sine of its height.
pub fn sun_height(tick: u64) -> f32 {
    (sky_rotation(tick) * Vec3::Z).y
}

/// 0 up to `from`, 1 from `to`, and a smooth curve between.
pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Turns the sky to the hour, and as the ground under the camera is on the ball of the Earth in a
/// solar system (`SolarSky`), and keeps it where the local player stands, so that the sun and the
/// moon stay at the same distance.
pub fn update_celestial_bodies(
    mut query: Query<&mut Transform, (With<CelestialRoot>, Without<CurrentPlayerMarker>)>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
    time: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    solar: Option<Res<SolarSky>>,
) {
    let turn = solar
        .and_then(|solar| solar.0)
        .map_or(Quat::IDENTITY, |sky| sky.turn);
    let at = player.single().ok().map(|player| player.translation);
    for mut tr in query.iter_mut() {
        tr.rotation = turn * sky_rotation(sky_tick(time.0, under_veil.as_deref()));
        if let Some(at) = at {
            tr.translation = at;
        }
    }
}

/// The phase of the moon on the day of the world clock `tick`, from 0 to 1: full on the
/// first day, new halfway through its cycle.
pub fn moon_phase(tick: u64) -> f32 {
    let day = tick / DAY_DURATION_IN_TICKS;
    (day % MOON_CYCLE_DAYS) as f32 / MOON_CYCLE_DAYS as f32
}

/// The colour of the sun at the height `height`, as the sine of its height: white high up,
/// orange then red as the air it shines through thickens near the horizon.
fn sun_color(height: f32) -> Vec3 {
    let low = 1. - smoothstep(0.0, 0.3, height);
    Vec3::new(1.0, 0.95, 0.86).lerp(Vec3::new(1.0, 0.45, 0.18), low)
}

/// The colour of the sun where there is no air.
const SPACE_SUN: Vec3 = Vec3::new(1.0, 0.98, 0.94);

/// Colours the sun, phases the moon and shows the stars at night, unless the clouds of the
/// rain hide them; up the vault, the stars by day too, and the three of them under the
/// camera's horizontal, down to the horizon seen from there. The physical sky of the shaders draws a glow of its own around the sun and
/// the moon. In a solar system the moon is a planet (`vault_look::solar::ball`), and none is
/// drawn here.
pub fn update_celestial_materials(
    time: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    weather: Option<Res<ClientWeather>>,
    graphics: Res<GraphicsSettings>,
    (rise, solar): (Option<Res<VaultRise>>, Option<Res<SolarSky>>),
    mut bodies: Query<(
        &MeshMaterial3d<CelestialMaterial>,
        Has<Stars>,
        Option<&mut Visibility>,
    )>,
    mut materials: ResMut<Assets<CelestialMaterial>>,
) {
    let tick = sky_tick(time.0, under_veil.as_deref());
    let solar = solar.and_then(|solar| solar.0);
    let height = solar.map_or(sun_height(tick), |sky| sky.height);
    let open = solar.map_or(0., |sky| sky.open);
    let physical_sky = graphics.shaders != ShaderQuality::Off;
    let visibility = Overcast::current(weather.as_deref()).celestial_visibility();
    let rise = rise.map_or(0., |rise| rise.0);
    for (handle, stars, shown) in &mut bodies {
        let Some(material) = materials.get(handle) else {
            continue;
        };
        let mut params = material.params;
        // The tonemapping of the physical sky dims what is as bright as white
        params.intensity = if physical_sky {
            PHYSICAL_SKY_INTENSITY
        } else {
            1.
        };
        params.visibility = visibility;
        params.horizon = horizon_dip(rise);
        if stars {
            // by day too up the vault
            params.visibility *= star_visibility(1. - smoothstep(-0.25, 0.05, height), rise);
            // and none through the dust of a planet by day
            params.visibility *= solar.map_or(1., |sky| 1. - sky.dusty());
            params.glow = if solar.is_some() { 1. } else { 0. };
            // Unseen by day, the sphere of the stars is not drawn at all: it spans the screen
            let wanted = if params.visibility > 0. {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if let Some(mut shown) = shown {
                shown.set_if_neq(wanted);
            }
        } else if params.kind == CelestialKind::Sun as u32 {
            params.color = sun_color(height).lerp(SPACE_SUN, open).extend(1.);
            params.phase = open;
            params.glow = if physical_sky { 0.3 } else { 1. };
        } else {
            if solar.is_some() {
                params.visibility = 0.;
            }
            params.color = Vec4::new(0.86, 0.9, 1.0, 1.0);
            params.phase = moon_phase(tick);
            params.glow = if physical_sky { 0.5 } else { 1. };
        }
        if params != material.params {
            if let Some(mut material) = materials.get_mut(handle) {
                material.params = params;
            }
        }
    }
}

/// The ticks of the world clock the light of the sky holds its direction: the sky turns at
/// each tick, by 0.015°, and the shadow map turned with it would move all the edges of the
/// shadows by a part of a texel 20 times a second, which reads as flickering. Held 2 s, the
/// light turns by 0.6° at a time, a step that moves a shadow little.
pub const LIGHT_STEP_TICKS: u64 = 40;

/// Where the light of the sky comes from at the world clock `tick`: the sky's turn
/// (`sky_rotation`) at the last step of `LIGHT_STEP_TICKS`.
pub fn light_rotation(tick: u64) -> Quat {
    sky_rotation(tick - tick % LIGHT_STEP_TICKS)
}

/// Lights the world from the sun while it is above the horizon, and from the moon otherwise,
/// fading out as either nears the horizon: a light from under the ground would light the faces
/// turned down through the ground. The clouds of the rain dim either. The shadows are drawn if
/// the settings say so. The light turns by steps (`light_rotation`), its brightness at once. In a
/// solar system, the light of the night comes from the planets that are lit (`SolarSky`), held by
/// steps as wide in `held_night`, and the sun fades behind the ball that hides it.
pub fn celestial_light_system(
    roots: Query<(&Transform, &Children), With<CelestialRoot>>,
    mut lights: Query<
        (&mut Transform, &mut DirectionalLight),
        (With<SkyLight>, Without<CelestialRoot>),
    >,
    graphics: Option<Res<GraphicsSettings>>,
    weather: Option<Res<ClientWeather>>,
    (time, under_veil): (Option<Res<ClientTime>>, Option<Res<UnderVeil>>),
    solar: Option<Res<SolarSky>>,
    mut held_night: Local<Vec3>,
) {
    let solar = solar.and_then(|solar| solar.0);
    if let Some(sky) = solar {
        let step = 2. * PI * LIGHT_STEP_TICKS as f32 / DAY_DURATION_IN_TICKS as f32;
        if held_night.distance(sky.night) > step {
            *held_night = sky.night;
        }
    }
    let shadows = graphics.is_none_or(|graphics| graphics.shadows);
    let through_clouds = Overcast::current(weather.as_deref()).sun();
    let turn = solar.map_or(Quat::IDENTITY, |sky| sky.turn);
    let held = time.map(|time| turn * light_rotation(sky_tick(time.0, under_veil.as_deref())));
    for (root, children) in &roots {
        for child in children {
            let Ok((mut transform, mut light)) = lights.get_mut(*child) else {
                continue;
            };
            // The sun is where the light it gives comes from, `Vec3::Z` of the anchor
            let sun_height = solar.map_or((root.rotation * Vec3::Z).y, |sky| sky.height);
            // turned back from the sky's turn of now to that of its step
            let step = held.map_or(Quat::IDENTITY, |held| root.rotation.inverse() * held);
            let (rotation, illuminance, color) = if sun_height >= 0. {
                (step, SUN_ILLUMINANCE, Color::WHITE)
            } else {
                let rotation = match solar {
                    Some(_) => {
                        root.rotation.inverse() * Quat::from_rotation_arc(Vec3::Z, *held_night)
                    }
                    None => step * Quat::from_rotation_y(PI),
                };
                let light = MOON_ILLUMINANCE * solar.map_or(1., |sky| sky.night_light);
                (rotation, light, MOON_LIGHT_COLOR)
            };
            let fade = (sun_height.abs() / HORIZON_FADE).clamp(0., 1.);
            transform.rotation = rotation;
            light.illuminance = illuminance * fade * fade * (3. - 2. * fade) * through_clouds;
            light.color = color;
            if light.shadow_maps_enabled != shadows {
                light.shadow_maps_enabled = shadows;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::vault_look::solar::sky::Sky;
    use crate::world::weather::ClientWeather;
    use bevy::ecs::system::RunSystemOnce;
    use shared::gravity::Gravity;
    use shared::world::WeatherKind;
    use shared::{MIDNIGHT_IN_DAY, NOON_IN_DAY};

    /// How high the sun is at noon, as the sine of its height: the tilt of its path keeps it from
    /// being right overhead.
    fn noon_sun_height() -> f32 {
        PATH_TILT_DEGREES.to_radians().cos()
    }

    /// The light of the sky at `tick`: where it shines toward, how bright it is and whether it
    /// casts shadows, with the shadows on in the settings if `shadows`.
    fn sky_light_at(tick: u64, shadows: bool) -> (Vec3, f32, bool) {
        let mut world = World::new();
        world.insert_resource(ClientTime(tick));
        world.insert_resource(GraphicsSettings {
            shadows,
            ..default()
        });
        let light = world
            .spawn((SkyLight, DirectionalLight::default(), Transform::IDENTITY))
            .id();
        let root = world
            .spawn((CelestialRoot, Transform::default()))
            .add_child(light)
            .id();
        world.run_system_once(update_celestial_bodies).unwrap();
        world.run_system_once(celestial_light_system).unwrap();
        let root = world.get::<Transform>(root).unwrap().rotation;
        let local = world.get::<Transform>(light).unwrap().rotation;
        let light = world.get::<DirectionalLight>(light).unwrap();
        (
            root * local * Vec3::NEG_Z,
            light.illuminance,
            light.shadow_maps_enabled,
        )
    }

    /// The bug caught: the shadows flickered, their map turned with the sky at each tick.
    #[test]
    fn the_light_of_the_sky_holds_between_its_steps_and_keeps_up_with_the_sun() {
        let start = NOON_IN_DAY - NOON_IN_DAY % LIGHT_STEP_TICKS;
        let held = sky_light_at(start, true).0;
        let step_angle = 2. * PI * LIGHT_STEP_TICKS as f32 / DAY_DURATION_IN_TICKS as f32;
        for tick in start..start + 2 * LIGHT_STEP_TICKS {
            let toward = sky_light_at(tick, true).0;
            // a tenth of what the sky turns in a tick: far above the rounding of the floats
            let still = toward.distance(held) < step_angle / LIGHT_STEP_TICKS as f32 / 10.;
            assert_eq!(still, tick < start + LIGHT_STEP_TICKS, "tick {tick}");
            // never more than a step behind the sun
            let from_the_sun = -(sky_rotation(tick) * Vec3::Z);
            assert!(
                toward.angle_between(from_the_sun) <= step_angle * 1.01,
                "tick {tick}"
            );
        }
    }

    /// The bugs caught: the shadows of a planet flickering by night, their map turned with the
    /// sky, or cast by day from where the sun is on the Earth.
    #[test]
    fn the_light_of_a_planet_holds_by_night_and_comes_from_its_sun_by_day() {
        let turn = Quat::from_rotation_x(1.1);
        let mut world = World::new();
        world.insert_resource(GraphicsSettings::default());
        let light = world
            .spawn((SkyLight, DirectionalLight::default(), Transform::IDENTITY))
            .id();
        let root = world
            .spawn((CelestialRoot, Transform::default()))
            .add_child(light)
            .id();
        let mut lights = IntoSystem::into_system(celestial_light_system);
        lights.initialize(&mut world);
        let mut from = |tick: u64, height: f32, night: Vec3| {
            world.insert_resource(ClientTime(tick));
            world.insert_resource(SolarSky(Some(Sky {
                turn,
                sun: turn * sky_rotation(tick) * Vec3::Z,
                height,
                open: 1.,
                night,
                night_light: 1.,
                dust: 0.,
                up: Vec3::Y,
                ground: Vec4::ZERO,
            })));
            world.run_system_once(update_celestial_bodies).unwrap();
            lights.run((), &mut world).unwrap();
            let root = world.get::<Transform>(root).unwrap().rotation;
            root * world.get::<Transform>(light).unwrap().rotation
        };
        let step_angle = 2. * PI * LIGHT_STEP_TICKS as f32 / DAY_DURATION_IN_TICKS as f32;
        let planet = Vec3::new(0.3, 0.8, 0.2).normalize();
        let held = from(0, -1., planet);
        assert!((held * Vec3::Z).distance(planet) < 1e-4);
        for tick in 1..2 * LIGHT_STEP_TICKS {
            // the planet going on its way, far slower than the sky
            let gone = Quat::from_rotation_z(1e-5 * tick as f32) * planet;
            let now = from(tick, -1., gone);
            for axis in [Vec3::X, Vec3::Z] {
                let moved = (now * axis).distance(held * axis);
                assert!(moved < step_angle / 100., "tick {tick}: {moved}");
            }
        }
        for tick in [1000, 9000] {
            let sun = turn * sky_rotation(tick) * Vec3::Z;
            let toward = from(tick, 1., planet) * Vec3::Z;
            assert!(toward.angle_between(sun) <= step_angle * 1.01, "{tick}");
        }
    }

    #[test]
    fn the_sky_shines_down_from_the_sun_by_day_and_the_moon_by_night() {
        let (toward, illuminance, shadows) = sky_light_at(NOON_IN_DAY, true);
        assert!((toward.y + noon_sun_height()).abs() < 1e-4, "{toward}");
        assert_eq!((illuminance, shadows), (SUN_ILLUMINANCE, true));
        let (toward, illuminance, shadows) = sky_light_at(MIDNIGHT_IN_DAY, true);
        assert!((toward.y + noon_sun_height()).abs() < 1e-4, "{toward}");
        assert_eq!((illuminance, shadows), (MOON_ILLUMINANCE, true));
        // Every hour, the light comes from above, if any
        for hour in 0..24 {
            let (toward, illuminance, _) = sky_light_at(DAY_DURATION_IN_TICKS * hour / 24, true);
            assert!(toward.y <= 0. || illuminance == 0., "hour {hour}: {toward}");
        }
        assert!(!sky_light_at(NOON_IN_DAY, false).2);
    }

    #[test]
    fn a_new_world_starts_in_full_daylight_soon_after_sunrise() {
        let (_, illuminance, _) = sky_light_at(shared::NEW_WORLD_TIME, true);
        assert_eq!(illuminance, SUN_ILLUMINANCE);
        assert!(sun_height(shared::NEW_WORLD_TIME) > 0.3);
        assert_eq!(crate::ui::menus::worlds::day_of(shared::NEW_WORLD_TIME), 1);
    }

    #[test]
    fn the_clouds_of_the_rain_dim_the_sun_and_the_moon() {
        for tick in [NOON_IN_DAY, MIDNIGHT_IN_DAY] {
            let (_, clear, _) = sky_light_at(tick, true);
            let mut world = World::new();
            world.insert_resource(ClientTime(tick));
            world.insert_resource(ClientWeather::settled(WeatherKind::Rain));
            let light = world
                .spawn((SkyLight, DirectionalLight::default(), Transform::IDENTITY))
                .id();
            world
                .spawn((CelestialRoot, Transform::default()))
                .add_child(light);
            world.run_system_once(update_celestial_bodies).unwrap();
            world.run_system_once(celestial_light_system).unwrap();
            let rain = world.get::<DirectionalLight>(light).unwrap().illuminance;
            let through_clouds = Overcast::of(&ClientWeather::settled(WeatherKind::Rain)).sun();
            assert!(through_clouds < 0.5);
            assert!(
                (rain - through_clouds * clear).abs() < 1e-3,
                "{tick}: {rain}"
            );
        }
    }

    /// The visibility of the sun, the moon and the stars at `tick` under `kind`.
    fn visibilities(tick: u64, kind: WeatherKind) -> [f32; 3] {
        let mut world = World::new();
        world.insert_resource(ClientTime(tick));
        world.insert_resource(ClientWeather::settled(kind));
        world.init_resource::<GraphicsSettings>();
        world.init_resource::<Assets<CelestialMaterial>>();
        let bodies = [
            CelestialKind::Sun,
            CelestialKind::Moon,
            CelestialKind::Stars,
        ]
        .map(|kind| {
            let material =
                world
                    .resource_mut::<Assets<CelestialMaterial>>()
                    .add(CelestialMaterial {
                        params: CelestialParams {
                            kind: kind as u32,
                            visibility: 1.,
                            ..default()
                        },
                    });
            let body = world.spawn(MeshMaterial3d(material.clone())).id();
            if kind == CelestialKind::Stars {
                world.entity_mut(body).insert(Stars);
            }
            material
        });
        world.run_system_once(update_celestial_materials).unwrap();
        let materials = world.resource::<Assets<CelestialMaterial>>();
        bodies.map(|body| materials.get(&body).unwrap().params.visibility)
    }

    #[test]
    fn the_sun_the_moon_and_the_stars_hide_behind_the_clouds_of_the_rain() {
        assert_eq!(visibilities(NOON_IN_DAY, WeatherKind::Clear)[..2], [1., 1.]);
        assert_eq!(visibilities(MIDNIGHT_IN_DAY, WeatherKind::Clear)[2], 1.);
        assert_eq!(visibilities(NOON_IN_DAY, WeatherKind::Rain), [0.; 3]);
        assert_eq!(visibilities(MIDNIGHT_IN_DAY, WeatherKind::Thunder), [0.; 3]);
    }

    #[test]
    fn the_light_fades_out_at_the_horizon() {
        // At sunrise, the sun is on the horizon
        let sunrise = (0..DAY_DURATION_IN_TICKS)
            .step_by(100)
            .min_by_key(|tick| {
                let (toward, _, _) = sky_light_at(*tick, true);
                (toward.y.abs() * 1e6) as u64
            })
            .unwrap();
        assert!(sky_light_at(sunrise, true).1 < SUN_ILLUMINANCE * 0.01);
    }

    /// Where the sun is drawn, relative to the player, at `tick`.
    fn sun_position_at(tick: u64) -> Vec3 {
        let mut app = App::new();
        app.insert_resource(ClientTime(tick))
            .add_systems(Update, update_celestial_bodies);
        let root = app
            .world_mut()
            .spawn((CelestialRoot, Transform::default()))
            .id();
        app.update();
        let rotation = app.world().get::<Transform>(root).unwrap().rotation;
        rotation * Vec3::new(0., 0., CELESTIAL_DISTANCE)
    }

    /// The sky follows where the player stands, not how its body is turned: upside down under a
    /// gravity crystal, the sun, the moon, the stars and the light of the sky stay where the
    /// hour puts them.
    #[test]
    fn the_sky_follows_the_player_without_turning_with_its_body() {
        let tick = 5 * DAY_DURATION_IN_TICKS + NOON_IN_DAY;
        let mut app = App::new();
        app.add_plugins(TransformPlugin)
            .insert_resource(ClientTime(tick))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<CelestialMaterial>>()
            .add_systems(Update, update_celestial_bodies);
        let at = Vec3::new(40., 70., -12.);
        let player = app
            .world_mut()
            .spawn((
                CurrentPlayerMarker {},
                Transform::from_translation(at).with_rotation(Gravity::Up.rotation()),
            ))
            .id();
        app.world_mut()
            .run_system_once(setup_main_lighting)
            .unwrap();
        app.update();
        // It moves on: the sky with it
        let at = at + Vec3::new(5., -3., 2.);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation = at;
        app.update();
        let world = app.world_mut();
        let sun = *world
            .query_filtered::<&GlobalTransform, With<SunLight>>()
            .single(world)
            .unwrap();
        let light = *world
            .query_filtered::<&GlobalTransform, With<SkyLight>>()
            .single(world)
            .unwrap();
        let toward_sun = sky_rotation(tick) * Vec3::Z;
        assert!(sun.translation().distance(at) < 1e-3, "{sun:?}");
        assert!(
            (sun.rotation() * Vec3::Z).distance(toward_sun) < 1e-4,
            "{sun:?}"
        );
        assert!(
            light.forward().as_vec3().distance(-toward_sun) < 1e-4,
            "{light:?}"
        );
    }

    #[test]
    fn the_sun_is_seen_in_the_same_direction_from_far_away() {
        // In the morning, from the player and from 10 000 blocks away, as through a portal
        let sun = Quat::from_rotation_x(PI / 4.0) * Vec3::new(0., 0., CELESTIAL_DISTANCE);
        let far = Vec3::new(10_000.0, 0.0, -3_000.0);
        let off = sun.angle_between(sun - far).to_degrees();
        assert!(off < 1.0, "{off}°");
    }

    /// And the chunks only the portals show (`PORTAL_CHUNKS_LAYER`): those around a far twin,
    /// whose shadows the portal cameras draw as the player sees them after crossing, and the
    /// faces the player's camera sees from behind (`TURNED_AWAY_LAYER`).
    #[test]
    fn the_sky_light_shadows_the_world_and_the_body_seen_only_through_the_portals() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CelestialMaterial>>();
        world.run_system_once(setup_main_lighting).unwrap();
        let mut lights = world.query_filtered::<Option<&RenderLayers>, With<SkyLight>>();
        let layers = lights.single(&world).unwrap().cloned().unwrap_or_default();
        for layer in [0, BODY_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER] {
            assert!(layers.intersects(&RenderLayers::layer(layer)), "{layer}");
        }
    }

    #[test]
    fn the_sun_the_moon_and_the_stars_are_never_culled_and_known_as_bodies() {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<CelestialMaterial>>();
        world.run_system_once(setup_main_lighting).unwrap();
        let mut bodies = world
            .query_filtered::<(), (With<Mesh3d>, With<CelestialBody>, With<NoFrustumCulling>)>();
        assert_eq!(bodies.iter(&world).count(), 3);
    }

    #[test]
    fn the_sun_is_at_its_highest_at_noon_and_lowest_at_midnight() {
        let noon = sun_position_at(5 * DAY_DURATION_IN_TICKS + NOON_IN_DAY);
        let highest = CELESTIAL_DISTANCE * noon_sun_height();
        assert!(
            (noon.y - highest).abs() < CELESTIAL_DISTANCE * 1e-5,
            "{noon}"
        );
        // Leaning toward -X, not right overhead
        assert!(noon.x < -CELESTIAL_DISTANCE * 0.4, "{noon}");
        let midnight = sun_position_at(5 * DAY_DURATION_IN_TICKS + MIDNIGHT_IN_DAY);
        assert!(
            (midnight.y + highest).abs() < CELESTIAL_DISTANCE * 1e-5,
            "{midnight}"
        );
        // An hour on either side of noon, it is lower
        for hour in [-1, 1] {
            let tick = (5 * DAY_DURATION_IN_TICKS + NOON_IN_DAY) as i64
                + hour * DAY_DURATION_IN_TICKS as i64 / 24;
            assert!(sun_position_at(tick as u64).y < noon.y - 1.);
        }
    }

    #[test]
    fn the_moon_waxes_and_wanes_over_its_cycle() {
        assert_eq!(moon_phase(NOON_IN_DAY), 0.);
        assert_eq!(moon_phase(4 * DAY_DURATION_IN_TICKS + 5), 0.5);
        assert_eq!(moon_phase(MOON_CYCLE_DAYS * DAY_DURATION_IN_TICKS), 0.);
    }

    #[test]
    fn the_sun_reddens_near_the_horizon() {
        let high = sun_color(noon_sun_height());
        let low = sun_color(0.02);
        assert!(high.z > 0.8, "{high}");
        assert!(low.z < 0.3 && low.x == 1., "{low}");
    }
}
