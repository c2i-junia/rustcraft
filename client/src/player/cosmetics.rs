//! The cosmetics of the Workshop of the official network on the players
//! (`rustcraft_protocol::cosmetics`), as the server says each wears them
//! (`ServerToClientMessage::PlayerLooks`): a trail of motes left behind a player who moves, an
//! aura of motes rising around it, which flares when it wins a round, the feathers of the arrows
//! it shoots in their colour, and its title under its name (`labels`). Every player sees them,
//! its own included.
//!
//! A mote is a small cube that glows in its colour, drifts, slows and shrinks to nothing. The
//! Workshop's mannequin wears the same, on the layer of its picture (`mannequin_motes`).

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use rand::Rng;
use rustcraft_protocol::cosmetics::{cosmetic_of, Cosmetic};
use shared::messages::{LooksView, PlayerId};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::MobKind;

use crate::mob::Mob;
use crate::state::GameState;
use crate::ui::menus::round_results::RoundResults;

/// What each player of the server wears, by id; a player not here wears nothing.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct PlayerLooks(pub HashMap<PlayerId, LooksView>);

/// How far a player moves between two motes of its trail, in blocks, and the longest step that
/// is a walk, not a teleport.
const TRAIL_STEP: f32 = 0.3;
const TELEPORT: f32 = 4.0;
/// Seconds between two motes of an aura, and how far from the feet they rise.
const AURA_PERIOD: f32 = 0.1;
const AURA_RADIUS: f32 = 0.6;
/// The motes of an aura that flares on a win.
const FLARE_MOTES: usize = 40;
/// How far an arrow flies between two motes of its feathers.
const FEATHER_STEP: f32 = 0.5;

/// A colour of the catalogue, `0xRRGGBB`.
pub fn colour(rgb: u32) -> Color {
    Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A glowing cube that drifts at `velocity`, pulled by `gravity`, slowing, and shrinks from
/// `size` to nothing in `life` seconds.
#[derive(Component, Debug)]
pub struct Mote {
    velocity: Vec3,
    gravity: f32,
    age: f32,
    life: f32,
    size: f32,
}

/// The cube of the motes and their glowing materials, by colour, made as they are needed.
#[derive(Resource, Default)]
pub struct MoteAssets {
    mesh: Option<Handle<Mesh>>,
    materials: HashMap<u32, Handle<StandardMaterial>>,
}

impl MoteAssets {
    fn mesh(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.mesh
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone()
    }

    fn material(
        &mut self,
        rgb: u32,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        self.materials
            .entry(rgb)
            .or_insert_with(|| {
                let glow = colour(rgb);
                materials.add(StandardMaterial {
                    base_color: glow,
                    emissive: glow.to_linear() * 2.0,
                    unlit: true,
                    ..default()
                })
            })
            .clone()
    }
}

/// A mote to spawn: its colour, where, its velocity and its pull, its life and its size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoteSpec {
    pub rgb: u32,
    pub at: Vec3,
    pub velocity: Vec3,
    pub gravity: f32,
    pub life: f32,
    pub size: f32,
}

/// What spawns motes: the assets they share.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Motes<'w> {
    assets: ResMut<'w, MoteAssets>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
}

impl Motes<'_> {
    /// The cube of the motes, and the glowing material of `rgb`.
    pub fn cube(&mut self, rgb: u32) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        (
            self.assets.mesh(&mut self.meshes),
            self.assets.material(rgb, &mut self.materials),
        )
    }

    /// Spawns `spec`, drawn on `layers` (the world's when none).
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        spec: MoteSpec,
        layers: Option<&RenderLayers>,
    ) {
        let mesh = self.assets.mesh(&mut self.meshes);
        let material = self.assets.material(spec.rgb, &mut self.materials);
        let mut mote = commands.spawn((
            Mote {
                velocity: spec.velocity,
                gravity: spec.gravity,
                age: 0.0,
                life: spec.life,
                size: spec.size,
            },
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(spec.at).with_scale(Vec3::splat(spec.size)),
            NotShadowCaster,
            NotShadowReceiver,
            DespawnOnExit(GameState::Game),
        ));
        if let Some(layers) = layers {
            mote.insert(layers.clone());
        }
    }
}

/// Moves the motes, and takes away those whose life is over.
pub fn move_motes(
    time: Res<Time>,
    mut motes: Query<(Entity, &mut Mote, &mut Transform)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    for (entity, mut mote, mut transform) in &mut motes {
        mote.age += dt;
        if mote.age >= mote.life {
            commands.entity(entity).despawn();
            continue;
        }
        mote.velocity.y -= mote.gravity * dt;
        let velocity = mote.velocity;
        mote.velocity = velocity * (1.0 - 1.5 * dt).max(0.0);
        transform.translation += velocity * dt;
        let left = 1.0 - mote.age / mote.life;
        transform.scale = Vec3::splat(mote.size * left.sqrt());
    }
}

/// The motes a trail leaves at `feet`, by its look.
pub fn trail_motes(cosmetic: &Cosmetic, feet: Vec3, rng: &mut impl Rng) -> Vec<MoteSpec> {
    let [main, light] = cosmetic.colours;
    let jitter = |rng: &mut dyn rand::RngCore, spread: f32| {
        Vec3::new(
            rng.gen_range(-spread..spread),
            0.0,
            rng.gen_range(-spread..spread),
        )
    };
    let mote = |rgb, at, velocity, gravity, life, size| MoteSpec {
        rgb,
        at,
        velocity,
        gravity,
        life,
        size,
    };
    match cosmetic.id {
        // sparks that rise and flicker from orange to gold
        "trail_embers" => (0..2)
            .map(|n| {
                let rgb = if n == 0 { main } else { light };
                let up = Vec3::Y * rng.gen_range(0.6..1.2);
                mote(
                    rgb,
                    feet + jitter(rng, 0.2) + Vec3::Y * 0.1,
                    up + jitter(rng, 0.3),
                    0.0,
                    0.9,
                    0.08,
                )
            })
            .collect(),
        // flakes that fall slowly where the player walked
        "trail_frost" => (0..2)
            .map(|n| {
                let rgb = if n == 0 { main } else { light };
                let at = feet + jitter(rng, 0.25) + Vec3::Y * rng.gen_range(0.3..0.7);
                mote(rgb, at, jitter(rng, 0.15), 0.6, 1.4, 0.07)
            })
            .collect(),
        // wisps of ash that drift aside and linger
        "trail_ash" => vec![mote(
            if rng.gen_bool(0.5) { main } else { light },
            feet + jitter(rng, 0.2) + Vec3::Y * 0.15,
            jitter(rng, 0.5) + Vec3::Y * 0.25,
            0.0,
            1.6,
            0.11,
        )],
        // gold glints that stay where they were left
        _ => (0..2)
            .map(|n| {
                let rgb = if n == 0 { main } else { light };
                let at = feet + jitter(rng, 0.3) + Vec3::Y * rng.gen_range(0.05..0.5);
                mote(rgb, at, Vec3::ZERO, 0.0, 1.1, 0.06)
            })
            .collect(),
    }
}

/// A mote of an aura around `feet`, or a burst of them when it `flares`.
pub fn aura_motes(
    cosmetic: &Cosmetic,
    feet: Vec3,
    flares: bool,
    rng: &mut impl Rng,
) -> Vec<MoteSpec> {
    let [main, light] = cosmetic.colours;
    let count = if flares { FLARE_MOTES } else { 1 };
    (0..count)
        .map(|_| {
            let angle = rng.gen_range(0.0..TAU);
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            let rgb = if rng.gen_bool(0.6) { main } else { light };
            if flares {
                MoteSpec {
                    rgb,
                    at: feet + out * 0.3 + Vec3::Y * rng.gen_range(0.2..1.6),
                    velocity: out * rng.gen_range(1.5..3.0) + Vec3::Y * rng.gen_range(1.0..3.0),
                    gravity: 2.0,
                    life: 1.6,
                    size: 0.1,
                }
            } else {
                MoteSpec {
                    rgb,
                    at: feet + out * AURA_RADIUS + Vec3::Y * 0.1,
                    // they wind about the player as they rise
                    velocity: Vec3::new(-out.z, 0.0, out.x) * 0.4 + Vec3::Y * 0.7,
                    gravity: 0.0,
                    life: 1.3,
                    size: 0.06,
                }
            }
        })
        .collect()
}

/// The cosmetic a player wears of a kind, from its look.
fn worn(id: Option<&String>) -> Option<&'static Cosmetic> {
    cosmetic_of(id?)
}

/// Where each player was when its trail last left a mote, and when its aura last rose.
#[derive(Default)]
pub struct Worn {
    trail_from: HashMap<PlayerId, Vec3>,
    aura_wait: HashMap<PlayerId, f32>,
    /// The results whose winners' auras flared.
    flared: Option<Vec<String>>,
}

/// Leaves the trails of the players who move, raises their auras, and flares those of the
/// winners when the results of a round come.
pub fn draw_player_cosmetics(
    time: Res<Time>,
    looks: Res<PlayerLooks>,
    results: Option<Res<RoundResults>>,
    players: Query<(&Player, &GlobalTransform)>,
    mut state: Local<Worn>,
    mut motes: Motes,
    mut commands: Commands,
) {
    let mut rng = rand::thread_rng();
    let dt = time.delta_secs();
    let winners: Option<Vec<String>> = results.as_ref().and_then(|results| {
        let view = results.0.as_ref()?;
        Some(
            view.rows
                .iter()
                .filter(|row| row.placement == 1)
                .map(|row| row.name.clone())
                .collect(),
        )
    });
    let flare = winners.is_some() && winners != state.flared;
    state.flared = winners.clone();
    for (player, transform) in &players {
        let feet = transform.translation() - player.gravity.to_world(Vec3::Y * PLAYER_HEIGHT / 2.0);
        let Some(look) = looks.0.get(&player.id) else {
            continue;
        };
        if let Some(trail) = worn(look.trail.as_ref()) {
            let from = state.trail_from.entry(player.id).or_insert(feet);
            let moved = from.distance(feet);
            if moved > TELEPORT {
                *from = feet;
            } else if moved >= TRAIL_STEP {
                *from = feet;
                for spec in trail_motes(trail, feet, &mut rng) {
                    motes.spawn(&mut commands, spec, None);
                }
            }
        }
        if let Some(aura) = worn(look.aura.as_ref()) {
            let won = flare
                && winners
                    .as_ref()
                    .is_some_and(|names| names.contains(&player.name));
            let wait = state.aura_wait.entry(player.id).or_insert(0.0);
            *wait -= dt;
            if won || *wait <= 0.0 {
                *wait = AURA_PERIOD;
                for spec in aura_motes(aura, feet, won, &mut rng) {
                    motes.spawn(&mut commands, spec, None);
                }
            }
        }
    }
    state
        .trail_from
        .retain(|id, _| looks.0.get(id).is_some_and(|look| look.trail.is_some()));
}

/// The feathers of an arrow, in the colour of its shooter's: a cross of two small vanes at its
/// tail.
#[derive(Component)]
pub struct Fletching;

/// Where an arrow was when it last left a mote of its feathers.
#[derive(Component)]
pub struct FeatherFrom(Vec3);

/// The shooter's feathers, on the arrows shot by a player who wears some (the server names the
/// shooter, `ServerMob::owner`): the vanes at the tail, and a faint trail of motes while it flies.
pub fn draw_feathers(
    looks: Res<PlayerLooks>,
    players: Query<&Player>,
    mut arrows: Query<(Entity, &Mob, &Transform, Option<&mut FeatherFrom>)>,
    mut motes: Motes,
    mut commands: Commands,
) {
    for (entity, mob, transform, from) in &mut arrows {
        if mob.kind != MobKind::Arrow {
            continue;
        }
        let Some(owner) = mob.owner.as_deref() else {
            continue;
        };
        let feather = players
            .iter()
            .find(|player| player.name == owner)
            .and_then(|player| looks.0.get(&player.id))
            .and_then(|look| worn(look.feather.as_ref()));
        let Some(feather) = feather else {
            continue;
        };
        let at = transform.translation;
        match from {
            None => {
                let (mesh, material) = motes.cube(feather.colours[0]);
                commands.entity(entity).insert(FeatherFrom(at));
                // the tail is at the back of the arrow, which points along +Z
                for scale in [Vec3::new(0.02, 0.16, 0.22), Vec3::new(0.16, 0.02, 0.22)] {
                    commands.spawn((
                        Fletching,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(0.0, 0.0, -0.3).with_scale(scale),
                        NotShadowCaster,
                        ChildOf(entity),
                    ));
                }
            }
            Some(mut from) if from.0.distance(at) >= FEATHER_STEP => {
                from.0 = at;
                motes.spawn(
                    &mut commands,
                    MoteSpec {
                        rgb: feather.colours[1],
                        at,
                        velocity: Vec3::ZERO,
                        gravity: 0.0,
                        life: 0.5,
                        size: 0.05,
                    },
                    None,
                );
            }
            Some(_) => {}
        }
    }
}

/// Forgets what the players of an earlier session wore.
pub fn forget_looks(mut looks: ResMut<PlayerLooks>) {
    looks.0.clear();
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rustcraft_protocol::cosmetics::{CosmeticKind, COSMETICS};

    use super::*;

    #[test]
    fn every_trail_and_aura_leaves_motes_of_its_colours() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        for cosmetic in COSMETICS {
            let motes = match cosmetic.kind {
                CosmeticKind::Trail => trail_motes(cosmetic, Vec3::ZERO, &mut rng),
                CosmeticKind::Aura => aura_motes(cosmetic, Vec3::ZERO, false, &mut rng),
                _ => continue,
            };
            assert!(!motes.is_empty(), "{}", cosmetic.id);
            for mote in motes {
                assert!(cosmetic.colours.contains(&mote.rgb), "{}", cosmetic.id);
                assert!(mote.life > 0.0 && mote.size > 0.0);
            }
        }
        let aura = cosmetic_of("aura_hearth").unwrap();
        assert_eq!(
            aura_motes(aura, Vec3::ZERO, true, &mut rng).len(),
            FLARE_MOTES
        );
        assert_eq!(colour(0xFF6A1A), Color::srgb_u8(0xFF, 0x6A, 0x1A));
    }
}
