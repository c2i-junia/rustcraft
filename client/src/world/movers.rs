//! The movers (`shared::world::movers`) drawn: each is a mesh of its cells, drawn with the
//! chunk material, placed where its path puts it at the tick the local player is drawn at (the
//! tick of its last step less the share of the next not run yet, `smoothing::StepBack`), so
//! that a player pushed by one is drawn against it, never in it nor apart. The other players,
//! drawn in the past, are drawn clear of them (`pushing::drawn_clear`).

use std::collections::HashMap;

use bevy::prelude::*;
use shared::players::pushing::drawn_clear;
use shared::world::{MoverCell, MoverId};

use crate::network::buffered_client::PlayerTickInputsBuffer;
use crate::player::interpolation::{interpolate_remote_players, RemoteMotion};
use crate::player::sim_clock::SimClock;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};
use crate::world::lighting::{Light, MAX_LIGHT};
use crate::world::meshing::{item_light, mover_mesh};
use crate::world::{ClientWorldMap, GlobalMaterial, MaterialResource};

/// The entity drawing each mover, and the cells its mesh was made of.
#[derive(Resource, Default)]
struct MoverBodies(HashMap<MoverId, (Entity, Vec<MoverCell>)>);

/// The real-time tick of the server the local player is drawn at: that of its last step, less
/// the share of the next step not run yet. None until the server acknowledged an input.
fn drawn_tick(inputs: &PlayerTickInputsBuffer, clock: Option<&SimClock>) -> Option<f64> {
    let last = inputs.sim_tick(inputs.last_seq)? as f64;
    let alpha = clock.map_or(1.0, |clock| f64::from(clock.alpha()));
    Some(last - 1.0 + alpha)
}

/// Draws each mover present at the drawn tick where it is then, its mesh made again when its
/// cells change, and takes away those gone or not there yet.
fn draw_movers(
    mut commands: Commands,
    mut bodies: ResMut<MoverBodies>,
    world: Res<ClientWorldMap>,
    inputs: Res<PlayerTickInputsBuffer>,
    clock: Option<Res<SimClock>>,
    materials: Res<MaterialResource>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut transforms: Query<&mut Transform>,
) {
    let movers = world.blocks.movers();
    let tick = drawn_tick(&inputs, clock.as_deref());
    let shown: Vec<_> = match tick {
        Some(tick) => movers
            .iter()
            .filter(|mover| mover.present(tick))
            .map(|mover| (mover, mover.origin_at(tick), mover.cells_at(tick)))
            .collect(),
        None => Vec::new(),
    };
    bodies.0.retain(|id, (entity, _)| {
        let kept = shown.iter().any(|(mover, ..)| mover.id == *id);
        if !kept {
            commands.entity(*entity).despawn();
        }
        kept
    });
    let (Some(looks), Some(material)) = (
        materials.blocks.as_ref().map(|blocks| &blocks.looks),
        materials.chunk_materials.get(&GlobalMaterial::Blocks),
    ) else {
        return;
    };
    for (mover, origin, cells) in shown {
        if let Some((entity, drawn)) = bodies.0.get(&mover.id) {
            if drawn.as_slice() == cells {
                if let Ok(mut transform) = transforms.get_mut(*entity) {
                    transform.translation = origin;
                }
                continue;
            }
            commands.entity(*entity).despawn();
            bodies.0.remove(&mover.id);
        }
        // Under the open sky, as the walls of the games are
        let open_sky = Light {
            sky: MAX_LIGHT,
            block: 0,
        };
        let Some(mesh) = mover_mesh(cells, looks, item_light(open_sky)) else {
            continue;
        };
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(origin),
                DespawnOnExit(GameState::Game),
                Name::new(format!("Mover {}", mover.id)),
            ))
            .id();
        bodies.0.insert(mover.id, (entity, cells.to_vec()));
    }
}

/// Draws the other players, which are drawn in the past, clear of the movers drawn now: one a
/// wall pushes is drawn against it, not in it.
fn draw_others_clear(
    world: Res<ClientWorldMap>,
    inputs: Res<PlayerTickInputsBuffer>,
    clock: Option<Res<SimClock>>,
    mut others: Query<
        (&mut Transform, Option<&shared::players::Player>),
        (With<RemoteMotion>, Without<CurrentPlayerMarker>),
    >,
) {
    let movers = world.blocks.movers();
    let Some(tick) = drawn_tick(&inputs, clock.as_deref()).filter(|_| !movers.is_empty()) else {
        return;
    };
    for (mut transform, player) in &mut others {
        let half = player.map_or_else(
            || shared::players::Player::default().half_size(),
            |player| player.half_size(),
        );
        let drawn = drawn_clear(movers, transform.translation, half, tick);
        if drawn != transform.translation {
            transform.translation = drawn;
        }
    }
}

/// Forgets the movers drawn, whose entities went with the game.
fn forget_movers(mut bodies: ResMut<MoverBodies>) {
    bodies.0.clear();
}

pub fn movers_plugin(app: &mut App) {
    app.init_resource::<MoverBodies>()
        .add_systems(OnExit(GameState::Game), forget_movers)
        .add_systems(
            Update,
            (
                draw_movers
                    .after(GameSet::Reconciliation)
                    .before(GameSet::Camera),
                draw_others_clear.after(interpolate_remote_players),
            )
                .run_if(in_state(GameState::Game)),
        );
}
