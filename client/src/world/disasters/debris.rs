//! The blocks a disaster throws, as a client draws them: each launch the server told of is flown
//! here by the same steps as on the server (`shared::world::disasters::debris`), at the server's
//! tick drawn, and drawn as a tumbling cube of its block's textures with the chunk material. A
//! block that lands in this client's world is hidden: the server's change of the block, if it
//! rests there, shows the rest.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::world::disasters::debris::{DebrisLaunch, Flight, Landing};
use shared::world::BlockId;
use shared::WORLD_TICK_RATIO;

use super::ClientDisasters;
use crate::state::GameState;
use crate::world::lighting::{Light, MAX_LIGHT};
use crate::world::meshing::{block_item_mesh, item_light};
use crate::world::{ClientWorldMap, GlobalMaterial, MaterialResource};

/// The most blocks drawn in flight, for every disaster together.
const MOST_SHOWN: usize = 1200;

struct Flying {
    launch: DebrisLaunch,
    flight: Flight,
    /// Where it was a step before `flight`, to draw it between the two.
    previous: Vec3,
    entity: Entity,
}

/// The blocks in flight, and the meshes of their blocks.
#[derive(Resource, Default)]
pub struct Flights {
    pending: Vec<DebrisLaunch>,
    flying: Vec<Flying>,
    meshes: HashMap<BlockId, Option<Handle<Mesh>>>,
    /// Where blocks came down since the sounds last heard them (`sound`).
    pub crashes: Vec<Vec3>,
}

impl Flights {
    pub fn add(&mut self, launches: Vec<DebrisLaunch>) {
        self.pending.extend(launches);
    }

    pub fn clear(&mut self, commands: &mut Commands) {
        for flying in self.flying.drain(..) {
            commands.entity(flying.entity).try_despawn();
        }
        self.pending.clear();
        self.crashes.clear();
    }
}

/// Flies the blocks thrown to the tick drawn, starts the new ones and ends those that landed.
#[allow(clippy::too_many_arguments)]
pub fn fly_debris(
    mut flights: ResMut<Flights>,
    disasters: Res<ClientDisasters>,
    world_map: Res<ClientWorldMap>,
    materials: Res<MaterialResource>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut transforms: Query<&mut Transform>,
    mut commands: Commands,
) {
    shared::perf_scope!("client.disasters.debris");
    let Some(tick) = disasters.tick else {
        return;
    };
    let flights = &mut *flights;
    // the new ones
    let material = materials
        .chunk_materials
        .get(&GlobalMaterial::Blocks)
        .cloned();
    for launch in std::mem::take(&mut flights.pending) {
        if flights.flying.len() >= MOST_SHOWN {
            break;
        }
        let Some(material) = material.clone() else {
            break;
        };
        let mesh = flights
            .meshes
            .entry(launch.block)
            .or_insert_with(|| {
                let looks = &materials.blocks.as_ref()?.looks;
                let open_sky = Light {
                    sky: MAX_LIGHT,
                    block: 0,
                };
                block_item_mesh(launch.block, looks, item_light(open_sky)).map(|m| meshes.add(m))
            })
            .clone();
        let Some(mesh) = mesh else {
            continue;
        };
        let entity = commands
            .spawn((
                Name::new("Flying block"),
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::from_translation(launch.from),
                DespawnOnExit(GameState::Game),
            ))
            .id();
        flights.flying.push(Flying {
            launch,
            flight: Flight::of(&launch),
            previous: launch.from,
            entity,
        });
    }
    // the flights, to the tick drawn
    let ratio = WORLD_TICK_RATIO as f64;
    let blocks = &world_map.blocks;
    let mut crashes = Vec::new();
    flights.flying.retain_mut(|flying| {
        let launch = &flying.launch;
        let shown = disasters
            .shown
            .iter()
            .any(|shown| shown.spec().id == launch.disaster && !shown.ended);
        let steps = ((tick - launch.tick as f64) / ratio).max(0.0);
        let mut landed = !shown;
        while !landed && f64::from(flying.flight.steps) < steps.floor() {
            flying.previous = flying.flight.position;
            match flying.flight.step(launch, blocks, &blocks.disasters) {
                Some(Landing::Rest(_) | Landing::Crash(_)) => {
                    crashes.push(flying.flight.position);
                    landed = true;
                }
                Some(Landing::Lost) => landed = true,
                None => {}
            }
        }
        if landed {
            commands.entity(flying.entity).try_despawn();
            return false;
        }
        let fraction = (steps - steps.floor()) as f32;
        let at = flying.previous.lerp(flying.flight.position, fraction);
        let seconds =
            ((tick - launch.tick as f64) / shared::REALTIME_TICKS_PER_SECOND as f64) as f32;
        if let Ok(mut transform) = transforms.get_mut(flying.entity) {
            transform.translation = at;
            transform.rotation = Quat::from_scaled_axis(launch.spin * seconds);
        }
        true
    });
    flights.crashes.extend(crashes);
}
