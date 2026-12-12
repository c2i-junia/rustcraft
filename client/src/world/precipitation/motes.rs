//! The particles that float in the air of the biomes around the camera (`AmbientParticles`,
//! `biome_look`): how many to draw now, for the pass of the rain (`render.rs`,
//! `precipitation.wgsl`), which places and moves them as its drops. As many as the share of the
//! columns around that have them, so that they come and go a few at a time across a border;
//! those of another kind only once the ones before them are gone.
//!
//! They fly over the ground under the crowns of the trees (`OcclusionMap::under_leaves`), never
//! under a roof, in a cave nor in the water. The map of that ground is made and kept only while
//! there are some: a world whose biomes have none costs nothing.

use bevy::prelude::*;
use shared::world::AmbientParticles;

use super::occlusion::{write_heights, OcclusionMap};
use crate::portal::PortalCamera;
use crate::world::biome_look::BiomeAir;
use crate::world::celestial::{smoothstep, sun_height};
use crate::world::time::ClientTime;
use crate::world::under_veil::{sky_tick, UnderVeil};
use crate::world::weather::ClientWeather;
use crate::world::{BlockChanged, ChunkLoadEvent, ClientWorldMap, GraphicsSettings};

/// Seconds for the particles to go most of the way to as many as a new place has.
const EASE_SECS: f32 = 1.5;

/// How many particles of `kind` are around the camera where every column has them, in the box
/// `precipitation.wgsl` holds them in.
fn count(kind: AmbientParticles) -> f32 {
    match kind {
        AmbientParticles::None => 0.,
        AmbientParticles::Fireflies => 90.,
        AmbientParticles::Pollen => 260.,
        AmbientParticles::FallingLeaves => 160.,
        AmbientParticles::Petals => 260.,
        AmbientParticles::Sand => 1_000.,
        AmbientParticles::SnowDust => 900.,
        AmbientParticles::Spores => 260.,
        AmbientParticles::Ash => 500.,
    }
}

/// How much of the particles of `kind` there is with the sun at `sun_height`, under as much
/// `rain`: the fireflies come out at night, the pollen shows in the sun, and the rain keeps both
/// down.
fn at_hour(kind: AmbientParticles, sun_height: f32, rain: f32) -> f32 {
    match kind {
        AmbientParticles::Fireflies => smoothstep(0.1, -0.1, sun_height) * (1. - rain),
        AmbientParticles::Pollen => smoothstep(-0.05, 0.15, sun_height) * (1. - rain),
        _ => 1.,
    }
}

/// The particles around the camera.
#[derive(Resource, Default)]
pub struct Motes {
    kind: AmbientParticles,
    /// How many of them there are, from 0 to 1, eased.
    level: f32,
    /// The ground they fly over, while there are some.
    ground: Option<OcclusionMap>,
}

impl Motes {
    /// The ground they fly over, their kind and how many there are; `None` without any.
    pub fn shown(&self) -> Option<(&OcclusionMap, AmbientParticles, f32)> {
        let ground = self.ground.as_ref()?;
        (self.level > 0.).then(|| (ground, self.kind, count(self.kind) * self.level))
    }

    /// The particles `secs` seconds later, on the way to `wanted`, their kind and how many.
    fn ease(&mut self, (kind, level): (AmbientParticles, f32), secs: f32) {
        if self.level <= 0. {
            self.kind = kind;
        }
        let target = if self.kind == kind { level } else { 0. };
        self.level += (target - self.level) * (1. - (-secs / EASE_SECS).exp());
        if (self.level - target).abs() < 1e-2 {
            self.level = target;
        }
    }
}

/// Brings the particles on toward those of the biomes around the camera, and keeps the map of
/// the ground they fly over.
#[allow(clippy::too_many_arguments)]
pub fn motes_system(
    time: Res<Time>,
    clock: Option<Res<ClientTime>>,
    under_veil: Option<Res<UnderVeil>>,
    air: Option<Res<BiomeAir>>,
    weather: Res<ClientWeather>,
    graphics: Res<GraphicsSettings>,
    world_map: Res<ClientWorldMap>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut chunk_loads: MessageReader<ChunkLoadEvent>,
    mut block_changes: MessageReader<BlockChanged>,
    mut motes: ResMut<Motes>,
    mut images: ResMut<Assets<Image>>,
    mut writes: Local<Vec<(i32, i32, f32)>>,
) {
    // the biome of a column is that of its surface: not what is under a veil
    let wanted = air
        .as_deref()
        .and_then(|air| air.target.particles)
        .filter(|_| graphics.effects)
        .map_or((AmbientParticles::None, 0.), |(kind, share)| {
            let tick = sky_tick(clock.map_or(0, |clock| clock.0), under_veil.as_deref());
            let hour = at_hour(kind, sun_height(tick), weather.precipitation());
            (kind, share * hour * weather.open())
        });
    if wanted.1 <= 0. && motes.ground.is_none() {
        return;
    }
    let motes = &mut *motes;
    motes.ease(wanted, time.delta_secs());
    if motes.level <= 0. && wanted.1 <= 0. {
        *motes = Motes::default();
        return;
    }
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    let ground = motes
        .ground
        .get_or_insert_with(|| OcclusionMap::under_leaves(&mut images));
    let loads = chunk_loads.read().map(|load| match *load {
        ChunkLoadEvent::Loaded(chunk) | ChunkLoadEvent::Unloaded { chunk, .. } => chunk,
    });
    let changes = block_changes.read().map(|change| change.position);
    writes.clear();
    ground.update(
        &world_map.blocks,
        camera.translation(),
        loads,
        changes,
        &mut writes,
    );
    write_heights(&mut images, &ground.image, &writes);
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [AmbientParticles; 8] = [
        AmbientParticles::Fireflies,
        AmbientParticles::Pollen,
        AmbientParticles::FallingLeaves,
        AmbientParticles::Petals,
        AmbientParticles::Sand,
        AmbientParticles::SnowDust,
        AmbientParticles::Spores,
        AmbientParticles::Ash,
    ];

    #[test]
    fn the_shader_knows_each_kind_by_its_number() {
        let source = include_str!("precipitation.wgsl");
        for kind in KINDS {
            let name: String = format!("{kind:?}")
                .chars()
                .flat_map(|c| {
                    [
                        c.is_uppercase().then_some('_'),
                        Some(c.to_ascii_uppercase()),
                    ]
                })
                .flatten()
                .collect();
            let declared = format!("const MOTE{name}: u32 = {}u;", kind as u32);
            assert!(source.contains(&declared), "no {declared:?} in the shader");
        }
    }

    #[test]
    fn particles_of_another_kind_come_once_those_before_them_are_gone() {
        let mut motes = Motes::default();
        for _ in 0..1_000 {
            motes.ease((AmbientParticles::Sand, 0.5), 0.016);
        }
        assert_eq!((motes.kind, motes.level), (AmbientParticles::Sand, 0.5));
        let mut before = motes.level;
        while motes.kind == AmbientParticles::Sand {
            motes.ease((AmbientParticles::Ash, 1.), 0.016);
            if motes.kind == AmbientParticles::Sand {
                assert!(motes.level < before, "fewer and fewer");
                before = motes.level;
            }
        }
        // the first of the new ones, not all at once
        assert!(motes.level < 0.1, "{}", motes.level);
    }

    /// A client in a world whose biomes have the particles `kind` on `share` of the columns.
    fn app(kind: AmbientParticles, share: f32) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .add_message::<ChunkLoadEvent>()
            .add_message::<BlockChanged>()
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(50),
            ))
            .insert_resource(ClientTime(shared::NOON_IN_DAY))
            .init_resource::<ClientWeather>()
            .init_resource::<GraphicsSettings>()
            .init_resource::<ClientWorldMap>()
            .init_resource::<Motes>()
            .add_systems(Update, motes_system);
        let mut air = BiomeAir::default();
        air.target.particles = Some((kind, share));
        app.insert_resource(air);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::IDENTITY));
        app
    }

    fn shown_after(app: &mut App, frames: usize) -> f32 {
        for _ in 0..frames {
            app.update();
        }
        let motes = app.world().resource::<Motes>();
        motes.shown().map_or(0., |(_, _, count)| count)
    }

    #[test]
    fn the_particles_come_a_few_at_a_time_up_to_the_share_of_the_columns_and_go_for_good() {
        let mut app = app(AmbientParticles::SnowDust, 0.5);
        let first = shown_after(&mut app, 3);
        let all = shown_after(&mut app, 400);
        assert!(first > 0. && first < 0.5 * all, "{first} then {all}");
        assert_eq!(all, 0.5 * count(AmbientParticles::SnowDust));
        // out of the biome, nothing is left of them, nor of their map
        app.world_mut().resource_mut::<BiomeAir>().target = default();
        assert_eq!(shown_after(&mut app, 400), 0.);
        assert!(app.world().resource::<Motes>().ground.is_none());
    }

    #[test]
    fn the_fireflies_come_out_at_night_only() {
        let mut app = app(AmbientParticles::Fireflies, 1.);
        assert_eq!(shown_after(&mut app, 20), 0.);
        assert!(app.world().resource::<Motes>().ground.is_none());
        app.insert_resource(ClientTime(shared::MIDNIGHT_IN_DAY));
        assert!(shown_after(&mut app, 20) > 0.);
    }

    #[test]
    fn without_the_effects_there_are_no_particles() {
        let mut app = app(AmbientParticles::Ash, 1.);
        app.world_mut().resource_mut::<GraphicsSettings>().effects = false;
        assert_eq!(shown_after(&mut app, 20), 0.);
    }
}
