//! The world as a player under its gravity sees it: turned so that its up is +Y
//! (`Gravity::to_local`). The movement (`movement::simulate_player_movement`) turns the
//! position and the velocity of the player into this frame, runs its algorithms there, and asks
//! the world through a `Turned`, which takes each cell and box it is asked of back to the world.
//! Under `Gravity::Down` the frame is the world's, and each query is the world's own.

use std::sync::LazyLock;

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};

use super::{
    collision::{check_box_collision, check_player_collision, is_player_in_liquid},
    Player,
};
use crate::{
    gravity::Gravity,
    world::{BlockData, BlockId, ChunkMap, Portals},
};

/// The portals a turned player sees: none. Their cells are plain walls for it, it does not go
/// through them (left out of the first version of the gravity crystals).
static NO_PORTALS: LazyLock<Portals> = LazyLock::new(Portals::default);

/// `map` in the frame of a body under `gravity`. Positions and cells given to it are in that
/// frame; the box of the player lies along the gravity (`Player::half_size`).
#[derive(Clone, Copy)]
pub struct Turned<'a> {
    pub map: &'a ChunkMap,
    pub gravity: Gravity,
    /// The tick the movers of the world (`world::movers`) stand at for the body, which walls
    /// it like blocks; none leaves them out.
    tick: Option<u64>,
}

impl<'a> Turned<'a> {
    pub fn new(map: &'a ChunkMap, gravity: Gravity) -> Self {
        Self {
            map,
            gravity,
            tick: None,
        }
    }

    /// This view with the movers of the world where they stand at `tick`
    /// (`PlayerFrameInput::sim_tick`): a body walks against them as against blocks, and out of
    /// one it is in.
    pub fn at_tick(self, tick: Option<u64>) -> Self {
        Self { tick, ..self }
    }

    /// Whether a box of `half` would meet the movers at `candidate` of the world, for a body
    /// centred on `position` of the world: it may get out of one it is in, not deeper.
    fn meets_movers(&self, candidate: Vec3, position: Vec3, half: Vec3) -> bool {
        let Some(tick) = self.tick else {
            return false;
        };
        let movers = self.map.movers();
        if movers.is_empty() {
            return false;
        }
        let into = movers.overlap_volume(&Aabb3d::new(candidate, half), tick);
        into > 0.0 && into > movers.overlap_volume(&Aabb3d::new(position, half), tick) + 1e-6
    }

    fn is_down(&self) -> bool {
        self.gravity == Gravity::Down
    }

    /// The point of the world at `local`. Exact: swaps and sign flips.
    pub fn to_world(&self, local: Vec3) -> Vec3 {
        self.gravity.to_world(local)
    }

    /// The point of the frame at `world`, the inverse of `to_world`.
    pub fn to_local(&self, world: Vec3) -> Vec3 {
        self.gravity.to_local(world)
    }

    /// Turns the position and the velocity of `player`, and the anchor of its chain
    /// (`grapple::Rope`), from the world into the frame.
    pub fn enter(&self, player: &mut Player) {
        player.position = self.to_local(player.position);
        player.velocity = self.to_local(player.velocity);
        if let Some(rope) = &mut player.footwork.rope {
            rope.anchor = self.to_local(rope.anchor);
        }
    }

    /// Turns the position and the velocity of `player`, and the anchor of its chain, from the
    /// frame back into the world.
    pub fn leave(&self, player: &mut Player) {
        player.position = self.to_world(player.position);
        player.velocity = self.to_world(player.velocity);
        if let Some(rope) = &mut player.footwork.rope {
            rope.anchor = self.to_world(rope.anchor);
        }
    }

    /// The block in the cell `cell` of the frame.
    pub fn get_block(&self, cell: IVec3) -> Option<&'a BlockData> {
        if self.is_down() {
            return self.map.get_block(cell);
        }
        self.map.get_block(self.gravity.cell_to_world(cell))
    }

    /// The portals of the world, under `Gravity::Down`; none for a turned player.
    pub fn portals(&self) -> &'a Portals {
        if self.is_down() {
            self.map.portals()
        } else {
            &NO_PORTALS
        }
    }

    /// `check_player_collision` for `player`, whose position is in the frame, centred on
    /// `candidate` of the frame.
    pub fn collides(&self, candidate: &Vec3, player: &Player) -> bool {
        let (candidate, position) = (self.to_world(*candidate), self.to_world(player.position));
        let blocked = if self.is_down() {
            check_player_collision(&candidate, player, self.map)
        } else {
            check_box_collision(&candidate, position, player.half_size(), &[], self.map)
        };
        blocked || self.meets_movers(candidate, position, player.half_size())
    }

    /// Whether `hitbox`, a box of the frame, collides with a block
    /// (`ChunkMap::check_collision_box`).
    pub fn check_collision_box(&self, hitbox: &Aabb3d) -> bool {
        let world = if self.is_down() {
            *hitbox
        } else {
            let (a, b) = (
                self.to_world(hitbox.min.into()),
                self.to_world(hitbox.max.into()),
            );
            Aabb3d {
                min: a.min(b).into(),
                max: a.max(b).into(),
            }
        };
        self.map.check_collision_box(&world)
            || self
                .tick
                .is_some_and(|tick| self.map.movers().overlaps(&world, tick))
    }

    /// `is_player_in_liquid` for `player` at `position` of the frame.
    pub fn in_liquid(&self, position: &Vec3, player: &Player) -> bool {
        is_player_in_liquid(&self.to_world(*position), player, self.map)
    }

    /// Whether the box of `player`, whose position is in the frame, touches falling water.
    pub fn in_falling_water(&self, player: &Player) -> bool {
        let body = Aabb3d::new(self.to_world(player.position), player.half_size());
        self.map.touches_falling_water(&body)
    }

    /// Whether the box of `player`, whose position is in the frame, touches a block of `id`.
    pub fn touches_block(&self, player: &Player, id: BlockId) -> bool {
        let body = Aabb3d::new(self.to_world(player.position), player.half_size());
        self.map.touches_block(&body, id)
    }

    /// The push of the running conveyor under `feet`, a point of the frame, in the frame
    /// (`logistics::conveyor_push`). A conveyor carries what stands on top of it in the world:
    /// nothing under another gravity.
    pub fn conveyor_push(&self, feet: Vec3) -> Vec3 {
        if self.is_down() {
            crate::world::logistics::conveyor_push(self.map, feet)
        } else {
            Vec3::ZERO
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockDirection;

    #[test]
    fn a_player_turned_into_its_frame_and_back_is_exactly_where_it_was() {
        let world = ChunkMap::default();
        let mut player = Player::default();
        for gravity in Gravity::ALL {
            player.gravity = gravity;
            player.position = Vec3::new(12.345_678, -67.891_23, 0.1);
            player.velocity = Vec3::new(-3.3, 0.7, 1e-7);
            let turned = Turned::new(&world, gravity);
            turned.enter(&mut player);
            // Up in the frame is against the pull
            assert_eq!(
                gravity.to_world(Vec3::Y),
                -gravity.pull().as_vec3(),
                "{gravity:?}"
            );
            turned.leave(&mut player);
            assert_eq!(player.position, Vec3::new(12.345_678, -67.891_23, 0.1));
            assert_eq!(player.velocity, Vec3::new(-3.3, 0.7, 1e-7));
        }
    }

    #[test]
    fn a_turned_view_asks_the_world_cell_and_box_of_the_frame() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        // A stone on the east of the origin cell: the floor under a player pulled east
        world.set_block(
            IVec3::X,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let east = Turned::new(&world, Gravity::East);
        let below = east.gravity.cell_to_local(IVec3::ZERO) - IVec3::Y;
        assert_eq!(east.gravity.cell_to_world(below), IVec3::X);
        assert_eq!(
            east.get_block(below).map(|block| block.id),
            Some(BlockId::Stone)
        );

        let mut player = Player {
            gravity: Gravity::East,
            ..Player::default()
        };
        player.position = Vec3::new(1.0 - 0.9 - 0.01, 0.5, 0.5);
        east.enter(&mut player);
        assert!(!east.collides(&player.position, &player));
        let lower = player.position - Vec3::Y * 0.02;
        assert!(east.collides(&lower, &player));
        assert!(east
            .portals()
            .pass(Vec3::ZERO, Vec3::X, player.passer(), Vec3::ZERO)
            .is_none());
    }
}
