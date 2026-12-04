//! Sleeping in a bed (`decor::BED_HEAD`). The server lies a player down in the bed it clicked, at
//! night or in a thunderstorm (`server::world::home`): the player is then held in it, its eyes on
//! the pillow, the others see it lying there, and its screen goes dark while it sleeps
//! (`slept_ms`). It gets up beside the bed with the jump or the sneak key, once its bed is gone,
//! and when the server wakes it: hurt, dead, or the night slept away. The client predicts the
//! keys and the time asleep, the server repeats them; it alone lies the player down and wakes it.

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::{
    gravity::Gravity,
    messages::{NetworkAction, PlayerFrameInput},
    players::{movement::MovementOutcome, Player},
    world::{
        decor::{bed_head_step, bed_other_half, BED_HEAD, BED_HEIGHT},
        BlockDirection, ChunkMap,
    },
};

/// How long the last of the players must have slept before the night passes, in ms of input:
/// their screens are dark by then (`FALL_ASLEEP_MS`).
pub const SLEEP_MS: u32 = 2500;
/// How long the screen of a player takes to go dark as it falls asleep, in ms.
pub const FALL_ASLEEP_MS: u32 = 2000;
/// How far toward the head board from the middle of the head of a bed the eyes of a sleeper are,
/// on the pillow.
const PILLOW_FROM_MIDDLE: f32 = 0.25;
/// How high above the mattress the eyes of a sleeper are, its head on the pillow.
const PILLOW_EYES: f32 = 0.2;
/// Room left between a player who gets up and the blocks around it.
const CONTACT_GAP: f32 = 1e-3;

/// The bed a player lies in. Part of the `MovementState`, which the server sends: the others see
/// the player lying, and its client how long it has slept. Not saved: a player who joins is up.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Rest {
    /// The cell of the foot of the bed, which a click on either half makes the player's home.
    pub foot: IVec3,
    /// The cell of its head, where the pillow is: the foot itself for a bedroll alone, as those
    /// of older worlds.
    pub head: IVec3,
    /// How the bed is turned (`BlockData::direction`): its head is `bed_head_step` from its foot.
    pub direction: BlockDirection,
    /// How long the player has slept, in ms of its inputs.
    pub slept_ms: u32,
}

impl Rest {
    /// The bed one of whose halves is at `pos`, if there is one.
    pub fn of_bed(world: &ChunkMap, pos: IVec3) -> Option<Self> {
        let block = *world.get_block(pos)?;
        if !block.id.is_bedroll() {
            return None;
        }
        let other = bed_other_half(pos, &block, |at| world.get_block(at).copied());
        let (foot, head) = match other {
            Some(other) if block.level & BED_HEAD != 0 => (other, pos),
            Some(other) => (pos, other),
            None => (pos, pos),
        };
        Some(Self {
            foot,
            head,
            direction: block.direction,
            slept_ms: 0,
        })
    }

    /// The way from the feet of the sleeper to its head, along the bed.
    pub fn toward_head(&self) -> Vec3 {
        bed_head_step(self.direction).as_vec3()
    }

    /// Where the eyes of the sleeper are: on the pillow of the head of the bed.
    pub fn eyes(&self) -> Vec3 {
        self.head.as_vec3()
            + Vec3::new(0.5, BED_HEIGHT + PILLOW_EYES, 0.5)
            + self.toward_head() * PILLOW_FROM_MIDDLE
    }

    /// The heading of the sleeper, as `riding::Riding::heading`: where its head points.
    pub fn heading(&self) -> f32 {
        let toward = self.toward_head();
        toward.x.atan2(toward.z)
    }

    /// Whether the bed is still there, both its halves.
    fn is_there(&self, world: &ChunkMap) -> bool {
        [self.foot, self.head].into_iter().all(|at| {
            world
                .get_block(at)
                .is_some_and(|block| block.id.is_bedroll())
        })
    }
}

/// The centre of the box of a player `height` high lying in the bed `rest`: standing on its
/// head, a box out of the blocks, which the player keeps if it leaves the game asleep. Its eyes
/// are not there but on the pillow (`Rest::eyes`).
pub fn lying_centre(rest: &Rest, height: f32) -> Vec3 {
    rest.head.as_vec3() + Vec3::new(0.5, BED_HEIGHT + height / 2.0 + CONTACT_GAP, 0.5)
}

/// How dark the screen of a player is who has slept `slept_ms`, from 0 to 1.
pub fn darkness(slept_ms: u32) -> f32 {
    (slept_ms as f32 / FALL_ASLEEP_MS as f32).min(1.0)
}

/// Lies `player` down in the bed `rest`, from now. A rider, a dead player or one whose gravity
/// is not the world's does not.
pub fn lie_down(player: &mut Player, rest: Rest) -> bool {
    if player.riding.is_some() || player.is_dead() || player.gravity != Gravity::Down {
        return false;
    }
    player.sitting = None;
    player.sleeping = Some(Rest {
        slept_ms: 0,
        ..rest
    });
    player.position = lying_centre(&rest, player.height);
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    player.on_ground = true;
    player.is_flying = false;
    player.is_sprinting = false;
    player.is_sneaking = false;
    player.is_swimming = false;
    player.is_gliding = false;
    true
}

/// Gets `player` up from its bed: on the floor beside it where there is room, the sides first,
/// then beyond its foot or its head, else on the bed.
pub fn get_up(player: &mut Player, world: &ChunkMap) {
    let Some(rest) = player.sleeping.take() else {
        return;
    };
    let half = Vec3::new(player.width, player.height, player.width) / 2.0;
    let along = bed_head_step(rest.direction);
    let side = IVec3::new(-along.z, 0, along.x);
    let cells = [
        rest.foot + side,
        rest.foot - side,
        rest.head + side,
        rest.head - side,
        rest.foot - along,
        rest.head + along,
    ];
    let standing = |cell: IVec3| cell.as_vec3() + Vec3::new(0.5, half.y + CONTACT_GAP, 0.5);
    let free = |cell: IVec3| !world.check_collision_box(&Aabb3d::new(standing(cell), half));
    let floor = |cell: IVec3| world.get_block(cell - IVec3::Y).is_some();
    let spot = cells
        .into_iter()
        .find(|&cell| free(cell) && floor(cell))
        .or_else(|| cells.into_iter().find(|&cell| free(cell)))
        .map_or_else(
            || rest.foot.as_vec3() + Vec3::new(0.5, BED_HEIGHT + half.y + CONTACT_GAP, 0.5),
            standing,
        );
    player.position = spot;
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    player.on_ground = false;
}

/// One input of a sleeper: it gets up with the jump or the sneak key, or once its bed is gone;
/// else it stays in the bed, looking where it likes, and sleeps on.
pub fn simulate_sleeping(
    player: &mut Player,
    world: &ChunkMap,
    action: &PlayerFrameInput,
) -> MovementOutcome {
    player.camera_transform = action.camera;
    player.is_flying = false;
    player.is_sprinting = false;
    player.is_sneaking = false;
    player.is_swimming = false;
    player.is_gliding = false;
    let Some(mut rest) = player.sleeping else {
        return MovementOutcome::default();
    };
    let leaves = action.is_pressed(NetworkAction::JumpOrFlyUp)
        || action.is_pressed(NetworkAction::SneakOrFlyDown);
    if leaves || !rest.is_there(world) {
        get_up(player, world);
        return MovementOutcome::default();
    }
    let delta_ms = action.delta_ms.min(super::movement::MAX_FRAME_DELTA_MS) as u32;
    rest.slept_ms = rest.slept_ms.saturating_add(delta_ms);
    player.sleeping = Some(rest);
    player.position = lying_centre(&rest, player.height);
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    player.on_ground = true;
    MovementOutcome::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockId};
    use bevy::prelude::Transform;

    /// A floor of stone, and a bed of two blocks whose foot is at the origin, turned to
    /// `direction`.
    fn bedroom(direction: BlockDirection) -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        world.fill_box(IVec3::new(-8, -4, -8), IVec3::new(8, -1, 8), BlockId::Stone);
        let foot = BlockData::new(BlockId::Bedroll, direction);
        world.set_block(IVec3::ZERO, foot);
        world.set_block(
            bed_head_step(direction),
            BlockData {
                level: BED_HEAD,
                ..foot
            },
        );
        world
    }

    fn input(actions: &[NetworkAction]) -> PlayerFrameInput {
        PlayerFrameInput {
            inputs: actions.iter().cloned().collect(),
            delta_ms: 50,
            ..Default::default()
        }
    }

    fn sleeper() -> Player {
        Player::new(
            1,
            "sleeper".into(),
            Vec3::new(0.5, 1.0, 3.5),
            Transform::default(),
        )
    }

    #[test]
    fn either_half_of_a_bed_gives_the_same_rest_its_eyes_on_the_pillow_of_its_head() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let world = bedroom(direction);
            let head = bed_head_step(direction);
            let rest = Rest::of_bed(&world, IVec3::ZERO).unwrap();
            assert_eq!(Rest::of_bed(&world, head), Some(rest), "{direction:?}");
            assert_eq!((rest.foot, rest.head), (IVec3::ZERO, head));
            assert_eq!(rest.toward_head(), head.as_vec3());
            let eyes = rest.eyes();
            assert_eq!(eyes.floor().as_ivec3(), head, "{direction:?}");
            assert!(eyes.y > BED_HEIGHT, "{eyes}");
            // the heading turns +Z toward the head
            let heading = rest.heading();
            let toward = Vec3::new(heading.sin(), 0.0, heading.cos());
            assert!(toward.distance(head.as_vec3()) < 1e-5, "{direction:?}");
        }
        // a bedroll alone is a bed of one block
        let mut world = bedroom(BlockDirection::Front);
        world.remove_block(bed_head_step(BlockDirection::Front));
        let rest = Rest::of_bed(&world, IVec3::ZERO).unwrap();
        assert_eq!((rest.foot, rest.head), (IVec3::ZERO, IVec3::ZERO));
        assert_eq!(Rest::of_bed(&world, IVec3::new(5, 0, 5)), None);
    }

    #[test]
    fn a_sleeper_stays_in_its_bed_and_sleeps_on_until_it_jumps_out_beside_it() {
        let world = bedroom(BlockDirection::Back);
        let mut player = sleeper();
        let rest = Rest::of_bed(&world, IVec3::ZERO).unwrap();
        assert!(lie_down(&mut player, rest));
        let lying = player.position;
        for _ in 0..10 {
            simulate_sleeping(&mut player, &world, &input(&[NetworkAction::MoveForward]));
        }
        assert_eq!(player.position, lying);
        assert_eq!(player.sleeping.unwrap().slept_ms, 500);
        assert_eq!(darkness(500), 0.25);
        assert_eq!(darkness(FALL_ASLEEP_MS * 3), 1.0);

        simulate_sleeping(&mut player, &world, &input(&[NetworkAction::JumpOrFlyUp]));
        assert_eq!(player.sleeping, None);
        // beside the foot, on the floor, out of the bed
        let cell = player.position.floor().as_ivec3();
        assert_eq!(cell.y, 0);
        assert_eq!((cell.x.abs(), cell.z), (1, 0), "{}", player.position);
    }

    #[test]
    fn a_sleeper_gets_up_with_the_sneak_key_or_once_its_bed_is_broken() {
        let mut world = bedroom(BlockDirection::Front);
        let mut player = sleeper();
        lie_down(&mut player, Rest::of_bed(&world, IVec3::ZERO).unwrap());
        simulate_sleeping(
            &mut player,
            &world,
            &input(&[NetworkAction::SneakOrFlyDown]),
        );
        assert_eq!(player.sleeping, None);

        lie_down(&mut player, Rest::of_bed(&world, IVec3::ZERO).unwrap());
        world.remove_block(bed_head_step(BlockDirection::Front));
        simulate_sleeping(&mut player, &world, &input(&[]));
        assert_eq!(player.sleeping, None);
    }

    #[test]
    fn a_sleeper_walled_in_gets_up_on_its_bed() {
        let mut world = bedroom(BlockDirection::Front);
        world.fill_box(IVec3::new(-2, 0, -3), IVec3::new(2, 2, 2), BlockId::Stone);
        let foot = BlockData::new(BlockId::Bedroll, BlockDirection::Front);
        world.set_block(IVec3::ZERO, foot);
        world.set_block(
            IVec3::Z,
            BlockData {
                level: BED_HEAD,
                ..foot
            },
        );
        world.remove_block(IVec3::Y);
        world.remove_block(IVec3::new(0, 2, 0));
        let mut player = sleeper();
        lie_down(&mut player, Rest::of_bed(&world, IVec3::ZERO).unwrap());
        get_up(&mut player, &world);
        assert!(player.position.y > BED_HEIGHT, "{}", player.position);
        let cell = player.position.floor().as_ivec3();
        assert_eq!((cell.x, cell.z), (0, 0));
    }
}
