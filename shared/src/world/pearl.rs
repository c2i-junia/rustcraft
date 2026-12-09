//! The rift pearls: thrown by a right click (`players::blocks`), a pearl flies in a curve, goes
//! through the portals as a dropped item does, and where it hits a block, a mob or a player, its
//! thrower comes, on top of the block hit and never inside one, for a little damage. The flight
//! is here, shared, as the bedwars' rift pearl first flew it; the server flies the pearls
//! (`MobKind::ThrownPearl`, `server::mob::pearl`) and the clients see them as mobs.

use bevy::math::{bounding::Aabb3d, bounding::IntersectsVolume, IVec3, Vec3, Vec3A};
use serde::{Deserialize, Serialize};

use super::{portal::Passer, BlockHitbox, BlockTransparency, ChunkMap};
use crate::{messages::PlayerId, TICKS_PER_SECOND};

/// The speed a pearl leaves the hand at, in blocks/s: 1.5 blocks a tick, as Minecraft's.
pub const PEARL_SPEED: f32 = 30.0;
/// The pull on a pearl in flight, in blocks/s²: 0.03 blocks a tick, a tick.
pub const PEARL_GRAVITY: f32 = -12.0;
/// What a pearl keeps of its speed over a tick of flight.
const PEARL_DRAG: f32 = 0.99;
/// How long a pearl flies before it is lost, in real-time ticks: the server flies the pearls at
/// the real-time rate (`REALTIME_TICKS_PER_SECOND`), as the players move.
pub const PEARL_LIFE_TICKS: u32 = 10 * crate::REALTIME_TICKS_PER_SECOND as u32;
/// The points of health a pearl takes from its thrower where it lands, by default
/// (`WorldRules::rift_pearl_damage`).
pub const PEARL_DAMAGE: u32 = 5;
/// How long a player waits between two pearls, in ticks, by default
/// (`WorldRules::rift_pearl_cooldown`).
pub const PEARL_COOLDOWN_TICKS: u32 = TICKS_PER_SECOND as u32;
/// How long a pearl leaves its thrower alone, in real-time ticks: it flies out of its box in
/// 250 ms.
pub const THROWER_SAFE_TICKS: u32 = 5 * crate::WORLD_TICK_RATIO as u32;
/// The half size of a pearl's box, in blocks.
pub const PEARL_HALF: f32 = 0.125;
/// The longest move of a pearl tested at once, in blocks.
const PEARL_STEP: f32 = 0.1;
/// How far a box is moved at most, up, down or back, to find room for the thrower, in blocks.
const ROOM_SEARCH: f32 = 1.5;
/// The step of that search, in blocks.
const ROOM_STEP: f32 = 0.125;
/// Room left between the thrower's box and the blocks around it, in blocks.
const ROOM_MARGIN: f32 = 1e-3;

/// What a pearl in flight carries: who threw it, and how long it has flown. Neither saved nor
/// sent (`ServerMob::pearl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PearlFlight {
    pub thrower: PlayerId,
    pub ticks: u32,
}

/// A pearl a player threw, from its input (`ActionsOutcome::pearl`): the server makes it fly
/// from the thrower's eyes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PearlThrow {
    /// Where the thrower looks, of length 1.
    pub direction: Vec3,
    /// The velocity of the thrower, which the pearl keeps.
    pub carried: Vec3,
}

impl PearlThrow {
    /// The velocity the pearl leaves the hand at.
    pub fn velocity(&self) -> Vec3 {
        self.direction * PEARL_SPEED + self.carried
    }
}

/// What a pearl hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PearlHit {
    /// The face of `cell` whose outward normal is `normal`.
    Block { cell: IVec3, normal: IVec3 },
    /// A mob or a player, by its place among the bodies given to `fly`.
    Body(usize),
}

/// What a step of a pearl's flight ends in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PearlStep {
    /// It flies on.
    Flying,
    /// It flies on out of a portal it went through: the clients draw it there at once
    /// (`ServerMob::passes`).
    Passed,
    /// It hit something at `at`, the last point of its way outside what it hit.
    Landed { at: Vec3, hit: PearlHit },
}

/// Whether the point `at` is in the hitbox of a block: the liquids and the blocks with no
/// hitbox let a pearl through.
pub fn is_in_block(chunks: &ChunkMap, at: Vec3) -> bool {
    let cell = at.floor();
    let Some(block) = chunks.get_block(cell.as_ivec3()) else {
        return false;
    };
    if block.id.get_visibility() == BlockTransparency::Liquid {
        return false;
    }
    match block.get_hitbox() {
        BlockHitbox::None => false,
        BlockHitbox::FullBlock => true,
        BlockHitbox::Aabb(hitbox) => {
            let inside = Vec3A::from(at - cell);
            inside.cmpge(hitbox.min).all() && inside.cmple(hitbox.max).all()
        }
    }
}

/// The face of the cell `cell` a point going from `from`, outside it, to inside it went in by:
/// its outward normal. The face of the axis the point crossed last, as a ray enters a box.
fn entry_normal(cell: IVec3, from: Vec3, to: Vec3) -> IVec3 {
    let moved = to - from;
    let mut best = (f32::NEG_INFINITY, IVec3::Y);
    for axis in 0..3 {
        if moved[axis].abs() < 1e-6 {
            continue;
        }
        let (plane, outward) = if moved[axis] > 0.0 {
            (cell[axis] as f32, -1)
        } else {
            (cell[axis] as f32 + 1.0, 1)
        };
        let t = (plane - from[axis]) / moved[axis];
        if t > best.0 {
            let mut normal = IVec3::ZERO;
            normal[axis] = outward;
            best = (t, normal);
        }
    }
    best.1
}

/// One step of the flight of a pearl at `position` going at `velocity`, over `delta` seconds,
/// pulled by `pull` (`PEARL_GRAVITY` down, or along a gravity crystal's field): it falls, slows
/// with the air, goes through the open portals it goes into (`Portals::pass`), and stops at the
/// first of `bodies` its box touches or the first block whose hitbox its centre enters, tested
/// every `PEARL_STEP` at most.
pub fn fly(
    position: &mut Vec3,
    velocity: &mut Vec3,
    pull: Vec3,
    delta: f32,
    chunks: &ChunkMap,
    bodies: &[Aabb3d],
) -> PearlStep {
    let start = *position;
    let moved = *velocity * delta + pull * (delta * delta / 2.0);
    *velocity += pull * delta;
    *velocity *= PEARL_DRAG.powf(delta * TICKS_PER_SECOND as f32);
    let half = Vec3::splat(PEARL_HALF);
    let steps = (moved.length() / PEARL_STEP).ceil().max(1.0) as u32;
    let mut before = start;
    for step in 1..=steps {
        let at = start + moved * (step as f32 / steps as f32);
        // Through a portal first: its wall is blocks
        let passer = Passer::new(half, None);
        if let Some(passage) = chunks.portals().pass(before, at, passer, *velocity) {
            *position = passage.position;
            *velocity = passage.velocity;
            return PearlStep::Passed;
        }
        let body = Aabb3d::new(at, half);
        if let Some(index) = bodies.iter().position(|target| body.intersects(target)) {
            *position = at;
            return PearlStep::Landed {
                at,
                hit: PearlHit::Body(index),
            };
        }
        if is_in_block(chunks, at) {
            let cell = at.floor().as_ivec3();
            *position = before;
            return PearlStep::Landed {
                at: before,
                hit: PearlHit::Block {
                    cell,
                    normal: entry_normal(cell, before, at),
                },
            };
        }
        before = at;
    }
    *position = before;
    PearlStep::Flying
}

/// Where the centre of a box of half size `half`, the thrower's, comes when a pearl lands at
/// `at` on `hit`: its feet on top of a block hit from above, its head under a block hit from
/// below, its side against a wall, its feet where a pearl hit a body. Then the nearest room
/// around, up first, never inside a block. `None` when there is none within `ROOM_SEARCH`.
pub fn landing_spot(chunks: &ChunkMap, at: Vec3, hit: PearlHit, half: Vec3) -> Option<Vec3> {
    let (wished, back) = match hit {
        PearlHit::Block { cell, normal } if normal == IVec3::Y => (
            Vec3::new(at.x, cell.y as f32 + 1.0 + half.y + ROOM_MARGIN, at.z),
            Vec3::ZERO,
        ),
        PearlHit::Block { cell, normal } if normal == IVec3::NEG_Y => (
            Vec3::new(at.x, cell.y as f32 - half.y - ROOM_MARGIN, at.z),
            Vec3::ZERO,
        ),
        PearlHit::Block { normal, .. } => {
            let out = normal.as_vec3();
            (
                at + out * (half.x + ROOM_MARGIN) + Vec3::Y * (half.y - PEARL_HALF),
                out,
            )
        }
        PearlHit::Body(_) => (at + Vec3::Y * half.y, Vec3::ZERO),
    };
    let fits = |centre: Vec3| {
        let room = Aabb3d::new(centre, half);
        chunks.is_chunk_loaded(super::utils::world_position_to_chunk_position(centre))
            && !chunks.check_collision_box(&room)
    };
    let reach = (ROOM_SEARCH / ROOM_STEP) as i32;
    // Up first, then down, then each a little further back from a wall
    let rises = (0..=reach).flat_map(|k| [k, -k]).skip(1);
    for away in 0..=reach / 2 {
        let from = wished + back * (away as f32 * ROOM_STEP);
        let candidates = std::iter::once(0).chain(rises.clone());
        for rise in candidates {
            let centre = from + Vec3::Y * (rise as f32 * ROOM_STEP);
            if fits(centre) {
                return Some(centre);
            }
        }
        if back == Vec3::ZERO {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockId;

    /// A floor with its top at y = 1, a wall across x = 12 from y = 1 to 6, and a ceiling at
    /// y = 8 over x in -4..=4.
    fn world() -> ChunkMap {
        let mut map =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 31, 31));
        map.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(31, 0, 31),
            BlockId::Stone,
        );
        map.fill_box(IVec3::new(12, 1, -5), IVec3::new(12, 6, 5), BlockId::Stone);
        map.fill_box(IVec3::new(-4, 8, -4), IVec3::new(4, 8, 4), BlockId::Stone);
        map
    }

    /// The half size of a player's box.
    fn player_half() -> Vec3 {
        Vec3::new(0.4, 0.9, 0.4)
    }

    /// Flies a pearl thrown from `from` at `velocity` until it lands, at most `ticks` ticks.
    fn throw(
        map: &ChunkMap,
        from: Vec3,
        velocity: Vec3,
        bodies: &[Aabb3d],
        ticks: u32,
    ) -> Option<(Vec3, PearlHit)> {
        let (mut at, mut velocity) = (from, velocity);
        let delta = 1.0 / TICKS_PER_SECOND as f32;
        let pull = Vec3::Y * PEARL_GRAVITY;
        for _ in 0..ticks {
            if let PearlStep::Landed { at, hit } =
                fly(&mut at, &mut velocity, pull, delta, map, bodies)
            {
                return Some((at, hit));
            }
        }
        None
    }

    fn box_is_free(map: &ChunkMap, centre: Vec3, half: Vec3) -> bool {
        !map.check_collision_box(&Aabb3d::new(centre, half))
    }

    #[test]
    fn a_pearl_falls_in_a_curve_and_slows() {
        let map = ChunkMap::with_loaded_region(IVec3::splat(-64), IVec3::splat(63));
        let (mut at, mut velocity) = (Vec3::ZERO, Vec3::X * PEARL_SPEED);
        let delta = 1.0 / TICKS_PER_SECOND as f32;
        for _ in 0..TICKS_PER_SECOND {
            let step = fly(
                &mut at,
                &mut velocity,
                Vec3::Y * PEARL_GRAVITY,
                delta,
                &map,
                &[],
            );
            assert_eq!(step, PearlStep::Flying);
        }
        // Over a second: about 28 blocks ahead, as the air slows it, and 6 below
        assert!((25.0..30.0).contains(&at.x), "{at}");
        assert!((-7.0..-5.0).contains(&at.y), "{at}");
        assert!(velocity.x < PEARL_SPEED * 0.9, "{velocity}");
    }

    #[test]
    fn a_pearl_on_the_ground_puts_the_feet_on_top_of_the_block() {
        let map = world();
        let (at, hit) = throw(
            &map,
            Vec3::new(0.5, 3.0, 0.5),
            Vec3::new(8.0, 2.0, 0.0),
            &[],
            60,
        )
        .expect("it lands");
        let PearlHit::Block { cell, normal } = hit else {
            panic!("{hit:?}");
        };
        assert_eq!((cell.y, normal), (0, IVec3::Y));
        let centre = landing_spot(&map, at, hit, player_half()).unwrap();
        let feet = centre.y - player_half().y;
        assert!((1.0..1.01).contains(&feet), "{centre}");
        assert!(box_is_free(&map, centre, player_half()));
    }

    #[test]
    fn a_pearl_into_a_wall_puts_the_thrower_against_it_not_inside() {
        let map = world();
        let (at, hit) = throw(
            &map,
            Vec3::new(0.5, 3.0, 0.5),
            Vec3::X * PEARL_SPEED,
            &[],
            20,
        )
        .expect("it lands");
        assert_eq!(
            hit,
            PearlHit::Block {
                cell: IVec3::new(12, at.y.floor() as i32, 0),
                normal: IVec3::NEG_X
            }
        );
        let centre = landing_spot(&map, at, hit, player_half()).unwrap();
        assert!(centre.x + player_half().x <= 12.0, "{centre}");
        assert!(centre.x > 11.0, "{centre}");
        assert!(box_is_free(&map, centre, player_half()));
    }

    #[test]
    fn a_pearl_on_a_ceiling_puts_the_head_under_it() {
        let map = world();
        let (at, hit) = throw(
            &map,
            Vec3::new(0.5, 3.0, 0.5),
            Vec3::Y * PEARL_SPEED,
            &[],
            20,
        )
        .expect("it lands");
        assert_eq!(
            hit,
            PearlHit::Block {
                cell: IVec3::new(0, 8, 0),
                normal: IVec3::NEG_Y
            }
        );
        let centre = landing_spot(&map, at, hit, player_half()).unwrap();
        let head = centre.y + player_half().y;
        assert!((7.98..=8.0).contains(&head), "{centre}");
        assert!(box_is_free(&map, centre, player_half()));
    }

    #[test]
    fn a_pearl_on_a_low_ceiling_finds_room_below_it() {
        // A gap of one block and a half between the floor and a ceiling: no room for a
        // player's head under it, but room enough lower, its feet on the floor
        let mut map = world();
        map.fill_box(IVec3::new(-4, 3, 6), IVec3::new(4, 3, 10), BlockId::Stone);
        let hit = PearlHit::Block {
            cell: IVec3::new(0, 3, 8),
            normal: IVec3::NEG_Y,
        };
        let half = Vec3::new(0.4, 0.7, 0.4);
        let centre = landing_spot(&map, Vec3::new(0.5, 2.9, 8.5), hit, half).unwrap();
        assert!(box_is_free(&map, centre, half), "{centre}");
        assert!(
            centre.y - half.y >= 1.0 && centre.y + half.y <= 3.0,
            "{centre}"
        );
        // A player, 1.8 tall, fits nowhere in a gap of 1: nothing
        map.fill_box(IVec3::new(-4, 2, 6), IVec3::new(4, 2, 10), BlockId::Stone);
        let hit = PearlHit::Block {
            cell: IVec3::new(0, 2, 8),
            normal: IVec3::NEG_Y,
        };
        let spot = landing_spot(&map, Vec3::new(0.5, 1.9, 8.5), hit, player_half());
        assert!(
            spot.is_none_or(|c| box_is_free(&map, c, player_half())),
            "{spot:?}"
        );
    }

    #[test]
    fn a_pearl_on_a_mob_puts_the_feet_where_it_hit() {
        let map = world();
        let mob = Aabb3d::new(Vec3::new(6.5, 1.8, 0.5), Vec3::new(0.35, 0.8, 0.35));
        let (at, hit) = throw(
            &map,
            Vec3::new(0.5, 2.6, 0.5),
            Vec3::X * PEARL_SPEED,
            &[mob],
            20,
        )
        .expect("it hits");
        assert_eq!(hit, PearlHit::Body(0));
        assert!((5.9..6.3).contains(&at.x), "{at}");
        let centre = landing_spot(&map, at, hit, player_half()).unwrap();
        assert!(box_is_free(&map, centre, player_half()));
        assert!((centre.y - player_half().y - at.y).abs() < 0.2, "{centre}");
    }

    #[test]
    fn a_pearl_goes_through_water_and_plants() {
        let mut map = world();
        map.fill_box(IVec3::new(4, 1, -2), IVec3::new(6, 4, 2), BlockId::Water);
        let (_, hit) = throw(
            &map,
            Vec3::new(0.5, 3.0, 0.5),
            Vec3::X * PEARL_SPEED,
            &[],
            20,
        )
        .expect("it lands");
        assert!(
            matches!(hit, PearlHit::Block { cell, .. } if cell.x == 12),
            "{hit:?}"
        );
    }

    #[test]
    fn a_pearl_flies_through_a_portal_pair() {
        use crate::world::{FaceDirection, Portal, PortalColor};
        // A wall facing south at z = -4 with the blue portal, x in 0..2; the wall at x = 12,
        // facing west, with the orange one, z in 0..2: north into the blue is west out of the
        // orange
        let mut map = world();
        map.fill_box(IVec3::new(-3, 1, -4), IVec3::new(4, 5, -4), BlockId::Stone);
        let portal = |color, anchor, face| Portal {
            owner: 1,
            color,
            anchor,
            face,
            up: FaceDirection::PlusY,
        };
        let thrown = |map: &ChunkMap| {
            throw(map, Vec3::new(1.0, 2.0, 0.5), Vec3::NEG_Z * 10.0, &[], 60).expect("it lands")
        };
        // Without the portals, it hits the wall to the north
        let (_, hit) = thrown(&map);
        assert!(
            matches!(hit, PearlHit::Block { cell, .. } if cell.z == -4),
            "{hit:?}"
        );
        map.portals_mut().insert(portal(
            PortalColor::Blue,
            IVec3::new(0, 1, -4),
            FaceDirection::PlusZ,
        ));
        map.portals_mut().insert(portal(
            PortalColor::Orange,
            IVec3::new(12, 1, 0),
            FaceDirection::MinusX,
        ));
        // With them, it comes out of the wall to the east, flying west
        let (at, hit) = thrown(&map);
        assert!(at.x < 12.0 && at.x > 4.0, "{at} {hit:?}");
        assert!((-1.0..3.0).contains(&at.z), "{at} {hit:?}");
        let centre = landing_spot(&map, at, hit, player_half()).unwrap();
        assert!(box_is_free(&map, centre, player_half()));
    }
}
