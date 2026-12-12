//! The graphics settings of the Video tab besides the render distance and the biome blend, and
//! what they change: how the chunks are lit and shaded, and whether the sun casts shadows. With
//! them, the ambient light of the day and of the night. The shaders are drawn by `shaders.rs`.

use bevy::prelude::*;
use bevy::window::{PresentMode, PrimaryWindow};
use serde::{Deserialize, Serialize};

use crate::world::celestial::sun_height;
use crate::world::lightning::{flash_ambient, Lightning};
use crate::world::overcast::Overcast;
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::vault_look::solar::sky::SolarSky;
use crate::world::weather::ClientWeather;
use crate::world::{ChunkShading, GlobalMaterial, MaterialResource, WorldRenderRequestUpdateEvent};

use super::adaptive_quality::TargetFps;
use super::render::respawn_every_group;
use super::ChunkMaterial;
use crate::world::ClientWorldMap;

/// The graphics settings of the Video tab besides the render distance and the biome blend.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct GraphicsSettings {
    /// Whether the faces are lit smoothly, with ambient occlusion (`Lighting::smooth`).
    pub smooth_lighting: bool,
    /// From 0, Minecraft's "Moody", to 1, its "Bright": how much the dim light is brightened.
    pub brightness: f32,
    /// Whether the sun and the moon cast shadows.
    pub shadows: bool,
    /// Whether the plants sway in the wind, and the water ripples and reflects the light.
    pub effects: bool,
    /// How much of the shaders is drawn (`shaders.rs`).
    pub shaders: ShaderQuality,
    /// How the frames are presented to the screen (`VerticalSync`).
    pub vsync: VerticalSync,
    /// Whether the last minutes of the game's performance are recorded for a report
    /// (`perf_report`).
    pub perf_report: bool,
    /// Whether the game sends its measures to the hub each minute (`perf_report::telemetry`).
    pub telemetry: bool,
    /// Whether the game prepares in the background, while the player is in the menus, the world
    /// or the server they are likely to enter (`preload`).
    pub preload: bool,
    /// Whether the edges are smoothed with four samples a pixel where the shaders smooth them so
    /// (`Antialiasing::Msaa`: with the shaders off).
    pub msaa: Multisampling,
    /// The share of the window's width and height the world is drawn at, in percent, from
    /// `MIN_RENDER_SCALE` to 100; the picture is stretched to the window, and the interface is
    /// drawn over it at the window's own resolution (`render_scale.rs`).
    pub render_scale: u32,
    /// The frame rate the game lowers what it draws to hold, or off (`adaptive_quality.rs`).
    pub target_fps: TargetFps,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            smooth_lighting: true,
            brightness: 0.5,
            shadows: true,
            effects: true,
            shaders: ShaderQuality::default(),
            vsync: VerticalSync::default(),
            perf_report: false,
            telemetry: false,
            preload: true,
            msaa: Multisampling::default(),
            render_scale: 100,
            target_fps: TargetFps::default(),
        }
    }
}

/// The least render scale (`GraphicsSettings::render_scale`), in percent: a quarter of the
/// pixels.
pub const MIN_RENDER_SCALE: u32 = 50;

/// Whether the edges are smoothed with four samples a pixel (MSAA), where the shaders smooth
/// them so. Each sample is stored, its colour and its depth: on a large window, four times the
/// memory the GPU writes and reads for every pixel drawn, which an integrated GPU, sharing the
/// memory of the processor, pays the most for. Saved in `video.ron`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Multisampling {
    /// On, except on an integrated GPU: the default.
    #[default]
    Auto,
    /// Always on when the shaders are off.
    On,
    Off,
}

impl Multisampling {
    /// Every choice, in the order of the control.
    pub const ALL: [Multisampling; 3] =
        [Multisampling::Auto, Multisampling::On, Multisampling::Off];

    /// Whether the edges are smoothed so on a GPU that is `integrated` or not.
    pub fn enabled(self, integrated: bool) -> bool {
        match self {
            Multisampling::Auto => !integrated,
            Multisampling::On => true,
            Multisampling::Off => false,
        }
    }
}

/// How much of the shaders is drawn, from none, the look of the game before them, to all of
/// them at their best (`ShaderFeatures::of`). Saved in `video.ron`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Reflect)]
pub enum ShaderQuality {
    Off,
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl ShaderQuality {
    /// Every quality, from the least to the most.
    pub const ALL: [ShaderQuality; 5] = [
        ShaderQuality::Off,
        ShaderQuality::Low,
        ShaderQuality::Medium,
        ShaderQuality::High,
        ShaderQuality::Ultra,
    ];
}

/// How the frames are presented to the screen. With the vertical sync the game renders no more
/// frames than the screen shows, which spares the processor and the graphics card: a laptop
/// that renders as fast as it can heats until it is throttled. Saved in `video.ron`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VerticalSync {
    /// A file saved while there was an adaptive choice, which no longer exists, reads as on.
    #[default]
    #[serde(alias = "Adaptive")]
    On,
    Off,
}

impl VerticalSync {
    /// Every choice, in the order of the control.
    pub const ALL: [VerticalSync; 2] = [VerticalSync::On, VerticalSync::Off];

    /// The present mode of the window. Bevy falls back by itself when the surface does not
    /// support the one asked: `AutoVsync` goes to `FifoRelaxed` then `Fifo`, `AutoNoVsync` to
    /// `Immediate`, `Mailbox` then `Fifo` (bevy_render `view/window/mod.rs`, `present_mode`).
    pub fn present_mode(self) -> PresentMode {
        match self {
            VerticalSync::On => PresentMode::AutoVsync,
            VerticalSync::Off => PresentMode::AutoNoVsync,
        }
    }
}

/// Sets the present mode of the window to the chosen vertical sync, at the start and each time
/// the graphics settings change.
pub fn apply_vertical_sync_system(
    settings: Res<GraphicsSettings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    for mut window in &mut windows {
        let mode = settings.vsync.present_mode();
        if window.present_mode != mode {
            window.present_mode = mode;
        }
    }
}

impl GraphicsSettings {
    /// Sets the brightness, kept from 0 to 1.
    pub fn set_brightness(&mut self, brightness: f32) {
        if brightness.is_finite() {
            self.brightness = brightness.clamp(0., 1.);
        }
    }

    /// Sets the render scale, kept from `MIN_RENDER_SCALE` to 100 %.
    pub fn set_render_scale(&mut self, percent: u32) {
        self.render_scale = percent.clamp(MIN_RENDER_SCALE, 100);
    }
}

/// Shades the chunks as the settings say once they change, and meshes every chunk again when
/// the lighting goes from smooth to flat or back. When the shadows are turned on again, the
/// chunks are drawn into new entities: Bevy 0.19 never again draws the shadows of a mesh once
/// they were turned off.
pub fn apply_graphics_settings_system(
    settings: Res<GraphicsSettings>,
    mut applied: Local<Option<GraphicsSettings>>,
    materials: Res<MaterialResource>,
    mut chunk_materials: ResMut<Assets<ChunkMaterial>>,
    mut world_map: ResMut<ClientWorldMap>,
    mut ev_render: MessageWriter<WorldRenderRequestUpdateEvent>,
    mut commands: Commands,
) {
    if applied.as_ref() == Some(&*settings) {
        return;
    }
    for (material, liquid) in [
        (GlobalMaterial::Blocks, false),
        (GlobalMaterial::OpaqueBlocks, false),
        (GlobalMaterial::Liquids, true),
    ] {
        let Some(handle) = materials.chunk_materials.get(&material) else {
            // Shaded as the settings say when made
            continue;
        };
        let Some(current) = chunk_materials.get(handle).map(|m| m.extension.shading) else {
            continue;
        };
        // The night vision is the player's, the light of the dark the zone's, not a setting's
        let shading = ChunkShading {
            night_vision: current.night_vision,
            dark_light: current.dark_light,
            block_tint: current.block_tint,
            ..ChunkShading::new(&settings, liquid)
        };
        if current != shading {
            if let Some(mut material) = chunk_materials.get_mut(handle) {
                material.extension.shading = shading;
            }
        }
    }
    if applied.is_some_and(|before| !before.shadows && settings.shadows) {
        respawn_every_group(&mut world_map, &mut commands, &mut ev_render);
    } else if applied.is_some_and(|before| before.smooth_lighting != settings.smooth_lighting) {
        ev_render.write_batch(
            world_map
                .blocks
                .chunk_positions()
                .map(WorldRenderRequestUpdateEvent::ChunkToReload),
        );
    }
    *applied = Some(*settings);
}

/// Lights what is dark while the local player is under night vision
/// (`EffectKind::NightVision`), as `chunk.wgsl` reads `ChunkShading::night_vision`; it fades in
/// and out over a second, and flickers in its last seconds, as Minecraft's.
pub fn night_vision_system(
    time: Option<Res<Time>>,
    players: Query<&shared::players::Player, With<crate::player::CurrentPlayerMarker>>,
    materials: Option<Res<MaterialResource>>,
    chunk_materials: Option<ResMut<Assets<ChunkMaterial>>>,
    mut level: Local<f32>,
) {
    let (Some(materials), Some(mut chunk_materials)) = (materials, chunk_materials) else {
        return;
    };
    let effect = players.single().ok().and_then(|player| {
        player
            .effects
            .get(shared::players::effects::EffectKind::NightVision)
            .copied()
    });
    let wanted = match effect {
        None => 0.0,
        Some(effect) if effect.seconds_left() > NIGHT_VISION_FLICKER => 1.0,
        // Its last seconds flicker, so that it is not lost unawares
        Some(effect) => (effect.ticks_left / 5 % 2) as f32,
    };
    let step = time.map_or(1.0, |time| time.delta_secs() * 2.0);
    let now = if (*level - wanted).abs() <= step {
        wanted
    } else {
        *level + step * (wanted - *level).signum()
    };
    // Only a change: a change of the shading prepares every chunk drawn again
    let now = (now * 20.0).round() / 20.0;
    if now == *level {
        return;
    }
    *level = now;
    for material in [
        GlobalMaterial::Blocks,
        GlobalMaterial::OpaqueBlocks,
        GlobalMaterial::Liquids,
    ] {
        let Some(handle) = materials.chunk_materials.get(&material) else {
            continue;
        };
        if let Some(mut material) = chunk_materials.get_mut(handle) {
            material.extension.shading.night_vision = now;
        }
    }
}

/// The seconds of night vision left from which it flickers.
const NIGHT_VISION_FLICKER: u32 = 10;

/// The exposure of the camera without the shaders, `Exposure::BLENDER`.
const BASE_EV100: f32 = 9.7;

/// The brightness of the ambient light at noon, and at midnight.
const DAY_AMBIENT: f32 = 400.;
const NIGHT_AMBIENT: f32 = 60.;

/// How bright the full light of the blocks is, as an ambient light: a torch lights the walls
/// around it about as much as the sun and the sky light the ground at noon, by day or by night.
pub const BLOCK_LIGHT: f32 = DAY_AMBIENT * 2.;

/// The light of what neither the sky nor the blocks light, as an ambient light, at the darkest
/// level: the light of a cave, as bright by night as by day (#195). `CAVE_LIGHT` in `chunk.wgsl`.
pub const CAVE_LIGHT: f32 = DAY_AMBIENT;

/// Its colour, a little cold, `CAVE_LIGHT_COLOR` in `chunk.wgsl`.
pub const CAVE_LIGHT_COLOR: Vec3 = Vec3::new(0.85, 0.9, 1.0);

/// How much brighter the ambient light is under a veil (`UnderVeil`): the light of its clouds
/// fills the depths under it, which the sky over it lights only through them.
const UNDER_VEIL_AMBIENT: f32 = 0.7;

/// How much of the light of the day there is at `tick`: 1 while the sun is well up, 0 while it
/// is well under the horizon, and fading at dawn and at dusk.
pub fn daylight(tick: u64) -> f32 {
    daylight_under(sun_height(tick))
}

/// `daylight` with the sun at `height`, as the sine of its height.
fn daylight_under(height: f32) -> f32 {
    ((height + 0.1) / 0.35).clamp(0., 1.)
}

/// Dims the ambient light at night: the faces lit by the sky only are dark, if readable. Under
/// the clouds of the rain, it brightens as the sun dims, and a flash of lightning lights it up.
/// Under a veil, it is the light of noon, brighter (`UNDER_VEIL_AMBIENT`).
pub fn daylight_ambient_system(
    time: Res<ClientTime>,
    under_veil: Option<Res<UnderVeil>>,
    weather: Option<Res<ClientWeather>>,
    lightning: Option<Res<Lightning>>,
    solar: Option<Res<SolarSky>>,
    mut ambient: ResMut<GlobalAmbientLight>,
) {
    let tick = sky_tick(time.0, under_veil.as_deref());
    let solar = solar.and_then(|solar| solar.0);
    let height = solar.map_or(sun_height(tick), |sky| sky.height);
    let overcast = Overcast::current(weather.as_deref());
    let flash = lightning.map_or(0., |lightning| lightning.flash());
    let brightness = NIGHT_AMBIENT
        + (DAY_AMBIENT - NIGHT_AMBIENT) * daylight_under(height) * overcast.storm_light()
        + overcast.sky_light(height, false, BASE_EV100)
        + flash_ambient(flash, BASE_EV100);
    let under = under_veil.map_or(0., |under| under.0);
    let brightness =
        brightness * (1. + UNDER_VEIL_AMBIENT * under) * solar.map_or(1., |sky| sky.ambient());
    if (ambient.brightness - brightness).abs() > 0.5 {
        ambient.brightness = brightness;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ChunkRender;
    use bevy::ecs::message::Messages;
    use bevy::ecs::system::RunSystemOnce;
    use shared::world::WeatherKind;
    use shared::DAY_DURATION_IN_TICKS;

    #[test]
    fn each_vertical_sync_maps_to_its_present_mode() {
        assert_eq!(VerticalSync::On.present_mode(), PresentMode::AutoVsync);
        assert_eq!(VerticalSync::Off.present_mode(), PresentMode::AutoNoVsync);
        assert_eq!(VerticalSync::default(), VerticalSync::On);
    }

    #[test]
    fn the_vertical_sync_is_applied_to_the_window_and_follows_the_setting() {
        let mut app = App::new();
        app.init_resource::<GraphicsSettings>()
            .add_systems(Update, apply_vertical_sync_system);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    present_mode: PresentMode::Immediate,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        let mode = |app: &App| app.world().get::<Window>(window).unwrap().present_mode;
        assert_eq!(mode(&app), PresentMode::AutoVsync);
        for vsync in [VerticalSync::Off, VerticalSync::On] {
            app.world_mut().resource_mut::<GraphicsSettings>().vsync = vsync;
            app.update();
            assert_eq!(mode(&app), vsync.present_mode());
        }
    }

    #[test]
    fn turning_the_shadows_on_again_draws_the_chunks_into_new_entities() {
        let mut app = App::new();
        app.init_resource::<GraphicsSettings>()
            .init_resource::<MaterialResource>()
            .init_resource::<Assets<ChunkMaterial>>()
            .init_resource::<ClientWorldMap>()
            .add_message::<WorldRenderRequestUpdateEvent>()
            .add_systems(
                Update,
                (apply_graphics_settings_system, night_vision_system).chain(),
            );
        let entity = app.world_mut().spawn_empty().id();
        let mut render = ChunkRender::new();
        render.entities[0] = Some(entity);
        render.chunks.insert(IVec3::ZERO);
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .render
            .insert(IVec3::ZERO, render);
        let requests = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<WorldRenderRequestUpdateEvent>>()
                .drain()
                .count()
        };
        app.update();

        app.world_mut().resource_mut::<GraphicsSettings>().shadows = false;
        app.update();
        // Turned off, the shadows are only no longer drawn
        assert!(app.world().get_entity(entity).is_ok());
        assert_eq!(requests(&mut app), 0);

        app.world_mut().resource_mut::<GraphicsSettings>().shadows = true;
        app.update();
        assert!(app.world().get_entity(entity).is_err());
        let map = app.world().resource::<ClientWorldMap>();
        assert!(!map.render[&IVec3::ZERO].has_solid());
        assert_eq!(requests(&mut app), 1);
    }

    #[test]
    fn the_ambient_light_brightens_under_the_clouds_of_the_rain() {
        let ambient_at = |kind| {
            let mut world = World::new();
            world.insert_resource(ClientTime(DAY_DURATION_IN_TICKS * 3 / 4));
            world.insert_resource(ClientWeather::settled(kind));
            world.init_resource::<GlobalAmbientLight>();
            world.run_system_once(daylight_ambient_system).unwrap();
            world.resource::<GlobalAmbientLight>().brightness
        };
        assert_eq!(ambient_at(WeatherKind::Clear), DAY_AMBIENT);
        let rain = ambient_at(WeatherKind::Rain);
        let sky_light = Overcast::of(&ClientWeather::settled(WeatherKind::Rain)).sky_light(
            sun_height(DAY_DURATION_IN_TICKS * 3 / 4),
            false,
            BASE_EV100,
        );
        assert!(sky_light > 0.);
        assert_eq!(rain, DAY_AMBIENT + sky_light);
        // a storm lets less of it through
        assert!(ambient_at(WeatherKind::Thunder) < 0.8 * rain);
    }

    #[test]
    fn a_flash_of_lightning_lights_up_the_ambient_light() {
        use crate::world::lightning::{LiveStrike, Strike};
        let mut world = World::new();
        world.insert_resource(ClientTime(DAY_DURATION_IN_TICKS / 4));
        world.insert_resource(ClientWeather::settled(WeatherKind::Thunder));
        world.init_resource::<GlobalAmbientLight>();
        world.run_system_once(daylight_ambient_system).unwrap();
        let dark = world.resource::<GlobalAmbientLight>().brightness;
        let mut lightning = Lightning::default();
        let strike = Strike {
            at: IVec3::new(20, 64, 0),
            seed: 1,
        };
        lightning
            .strikes
            .push(LiveStrike::new(strike, Vec3::ZERO, 128.));
        lightning.advance(0.012);
        let flash = lightning.flash();
        world.insert_resource(lightning);
        world.run_system_once(daylight_ambient_system).unwrap();
        let lit = world.resource::<GlobalAmbientLight>().brightness;
        assert_eq!(lit, dark + flash_ambient(flash, BASE_EV100));
        assert!(lit > 3. * dark, "{dark} {lit}");
    }

    #[test]
    fn the_day_is_bright_the_night_dark_and_dawn_in_between() {
        let tick = |fraction: f64| (DAY_DURATION_IN_TICKS as f64 * fraction) as u64;
        assert_eq!(daylight(tick(0.75)), 1.);
        assert_eq!(daylight(tick(0.25)), 0.);
        let dawn = daylight(tick(0.0));
        assert!(0. < dawn && dawn < 1., "{dawn}");
    }
}
