//! Flying blocks: blocks a disaster tears off and throws. Only their launch travels the network;
//! the server and every client fly them the same way from it, one step per world tick, in the
//! disaster's field. The server decides where one lands (a block placed, an item, or nothing);
//! a client hides its cube when it lands in its own world.

use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::{ActiveDisasters, DisasterId, STEP};
use crate::world::{BlockId, BlockTransparency, ChunkMap};

/// The gravity of a flying block, in blocks per second squared.
pub const GRAVITY: f32 = 28.0;
/// How fast a carried block takes the speed of the air around it, per second.
const CARRY_GRIP: f32 = 1.4;
/// How fast a floating block takes the speed of the water, per second.
const FLOAT_GRIP: f32 = 2.5;
/// The longest a block flies, in world ticks: then it drops where it is.
pub const LIFETIME_STEPS: u32 = 30 * 20;

/// How a block flies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DebrisMode {
    /// In the air of the disaster: whirled by the tornado.
    Carried,
    /// Thrown: a volcanic bomb, a block of a blast.
    Ballistic,
    /// Carried along the surface of the water.
    Floating,
}

/// A block thrown by a disaster.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DebrisLaunch {
    /// Its number among those of its disaster.
    pub id: u32,
    pub disaster: DisasterId,
    pub block: BlockId,
    pub from: Vec3,
    pub velocity: Vec3,
    /// Its axis of tumbling times its speed of turn, in radians per second.
    pub spin: Vec3,
    /// The server's real-time tick it was launched at: its steps are the world ticks from it.
    pub tick: u64,
    pub mode: DebrisMode,
}

/// A flying block on its way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    pub position: Vec3,
    pub velocity: Vec3,
    /// The steps flown.
    pub steps: u32,
}

/// The end of a flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    /// It came down on a solid top, in the free cell `IVec3`.
    Rest(IVec3),
    /// It hit a wall or a side, or fell into a liquid, the cell before it given.
    Crash(IVec3),
    /// It flew too long or out of the loaded world.
    Lost,
}

impl Flight {
    pub fn of(launch: &DebrisLaunch) -> Self {
        Self {
            position: launch.from,
            velocity: launch.velocity,
            steps: 0,
        }
    }

    /// The real-time tick of its step `steps`.
    pub fn tick(launch: &DebrisLaunch, steps: u32) -> u64 {
        launch.tick + u64::from(steps) * crate::constants::WORLD_TICK_RATIO
    }

    /// Flies one world tick in the disasters' fields, and says where it landed if it did.
    pub fn step(
        &mut self,
        launch: &DebrisLaunch,
        world: &ChunkMap,
        disasters: &ActiveDisasters,
    ) -> Option<Landing> {
        let tick = Self::tick(launch, self.steps) as f64;
        match launch.mode {
            DebrisMode::Carried => {
                let wind = disasters.wind_at(self.position, tick);
                self.velocity += (wind - self.velocity) * (CARRY_GRIP * STEP).min(1.0);
                self.velocity.y -= GRAVITY * STEP;
            }
            DebrisMode::Ballistic => {
                self.velocity.y -= GRAVITY * STEP;
                self.velocity *= 1.0 - 0.05 * STEP;
            }
            DebrisMode::Floating => {
                let current = disasters.wind_at(self.position, tick);
                let surface = disasters
                    .list
                    .iter()
                    .filter_map(|disaster| disaster.water.as_ref())
                    .find_map(|water| water.surface_at(self.position.x, self.position.z));
                match surface {
                    Some(surface) => {
                        let horizontal = Vec3::new(current.x, 0.0, current.z);
                        let flat = Vec3::new(self.velocity.x, 0.0, self.velocity.z);
                        let flat = flat + (horizontal - flat) * (FLOAT_GRIP * STEP).min(1.0);
                        let rise = (surface - 0.3 - self.position.y) * 4.0;
                        self.velocity = Vec3::new(flat.x, rise.clamp(-8.0, 8.0), flat.z);
                    }
                    None => self.velocity.y -= GRAVITY * STEP,
                }
            }
        }
        let before = self.position;
        self.position += self.velocity * STEP;
        self.steps += 1;
        let cell = self.position.floor().as_ivec3();
        let previous = before.floor().as_ivec3();
        match world.get_block(cell).map(|block| block.id.get_visibility()) {
            Some(BlockTransparency::Solid) => {
                let below = previous - IVec3::Y;
                if cell == below || (cell.y < previous.y && self.velocity.y < 0.0) {
                    return Some(Landing::Rest(previous));
                }
                return Some(Landing::Crash(previous));
            }
            Some(BlockTransparency::Liquid) if launch.mode != DebrisMode::Floating => {
                return Some(Landing::Crash(previous));
            }
            _ => {}
        }
        let below = world.get_block(cell - IVec3::Y);
        if self.velocity.y <= 0.0
            && launch.mode != DebrisMode::Floating
            && below.is_some_and(|block| block.id.get_visibility() == BlockTransparency::Solid)
            && self.position.y - cell.y as f32 <= 0.05
        {
            return Some(Landing::Rest(cell));
        }
        if self.steps >= LIFETIME_STEPS || self.position.y < world.floor() as f32 - 8.0 {
            return Some(Landing::Lost);
        }
        if !world.is_chunk_loaded(crate::world::global_block_to_chunk_pos(&cell)) {
            return Some(Landing::Lost);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor_world() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-20, 0, -20), IVec3::new(20, 40, 20));
        world.fill_box(
            IVec3::new(-20, 10, -20),
            IVec3::new(20, 10, 20),
            BlockId::Stone,
        );
        world
    }

    #[test]
    fn a_thrown_block_lands_on_the_floor() {
        let world = floor_world();
        let launch = DebrisLaunch {
            id: 1,
            disaster: DisasterId(1),
            block: BlockId::Dirt,
            from: Vec3::new(0.5, 20.0, 0.5),
            velocity: Vec3::new(3.0, 8.0, 0.0),
            spin: Vec3::X,
            tick: 0,
            mode: DebrisMode::Ballistic,
        };
        let mut flight = Flight::of(&launch);
        let disasters = ActiveDisasters::default();
        let landing = (0..200)
            .find_map(|_| flight.step(&launch, &world, &disasters))
            .expect("it never landed");
        let Landing::Rest(cell) = landing else {
            panic!("it did not come to rest: {landing:?}");
        };
        assert_eq!(cell.y, 11);
        assert!(cell.x > 0, "it did not fly the way it was thrown");
    }
}
