//! What the movers (`world::movers`) do to a player, at the start of each of its inputs, at
//! the tick the input is simulated at (`PlayerFrameInput::sim_tick`): the client's prediction
//! and the server run it alike, so that a push is predicted, never corrected.
//!
//! For each mover, by id, that moved since the tick before:
//!
//! - one the player stands on carries it as far as it moved;
//! - one whose cells now meet the player's box slides it across into a gap when the box is in
//!   it but for its edge (`NUDGE_MARGIN`, the room a hole of one block leaves a player), and
//!   else pushes it ahead along the way it moves, just out of its cells, its velocity into the
//!   mover taken away: the player walks on, braked (`MOVER_BRAKE`) while pressed;
//! - a push that leaves the player in a block of the world or in another mover squeezes it:
//!   the server tells the mods (`MovementOutcome::squeezed`), which decide what becomes of it.
//!
//! A mover that stands still pushes nothing: a player left in one walks out of it, as out of a
//! block (`turned::Turned::collides`).

use bevy::math::{bounding::Aabb3d, Vec3, Vec3A};

use super::Player;
use crate::gravity::Gravity;
use crate::world::{ChunkMap, Mover, MoverId};

/// How much slower a player walks while a mover presses it.
pub const MOVER_BRAKE: f32 = 0.85;
/// How far into the edge of a gap a player's box may be and still be slid into it, rather than
/// pushed: a hole one block wide asks no tenth of a block of a player.
pub const NUDGE_MARGIN: f32 = 0.15;
/// The steps the slide into a gap is tried by.
const NUDGE_STEP: f32 = 0.01;
/// How far out of a mover's cells a push leaves a player: past the noise of the floats, not
/// touching them.
const SKIN: f32 = 1e-3;
/// How deep under the feet a mover is stood on.
const STAND_PROBE: f32 = 0.05;

/// What the movers did to a player in an input.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Push {
    /// Whether one pushed it.
    pub pressed: bool,
    /// The mover that pushed it into a block or into another mover.
    pub squeezed: Option<MoverId>,
}

/// Moves `player` as the movers of `world` do at `tick`, from where they were `span` ticks
/// before, the ticks the input lasts. Nothing for a world without movers.
pub fn push_by_movers(player: &mut Player, world: &ChunkMap, tick: u64, span: u64) -> Push {
    let movers = world.movers();
    let mut push = Push::default();
    if movers.is_empty() {
        return push;
    }
    let half = player.half_size();
    let (now, before) = (tick as f64, tick.saturating_sub(span.max(1)) as f64);
    for mover in movers.iter() {
        if !mover.present(now) {
            continue;
        }
        let at = mover.origin_at(now);
        let moved = if mover.present(before) {
            at - mover.origin_at(before)
        } else {
            Vec3::ZERO
        };
        if moved == Vec3::ZERO {
            continue;
        }
        // Carried by the one it stands on
        if player.on_ground
            && player.gravity == Gravity::Down
            && stands_on(mover, player.position, half, before)
        {
            let carried = player.position + moved;
            if !world.check_collision_box(&Aabb3d::new(carried, half)) {
                player.position = carried;
            }
        }
        if mover
            .overlapping(&Aabb3d::new(player.position, half), now)
            .is_empty()
        {
            continue;
        }
        if let Some(slid) = slide_into_gap(player.position, moved, |position| {
            let body = Aabb3d::new(position, half);
            !movers.overlaps(&body, tick) && !world.check_collision_box(&body)
        }) {
            player.position = slid;
            continue;
        }
        let way = moved.normalize();
        player.position = pushed_out(mover, player.position, half, way, now);
        let along = player.velocity.dot(way);
        if along < 0.0 {
            player.velocity -= way * along;
        }
        push.pressed = true;
        let body = Aabb3d::new(player.position, half);
        let others = movers
            .iter()
            .filter(|other| other.id != mover.id)
            .any(|other| other.overlap_volume(&body, now) > 0.0);
        if others || world.check_collision_box(&body) {
            push.squeezed = Some(mover.id);
        }
    }
    push
}

/// Where a body of `half` at `position` is drawn clear of `movers` at `tick`, a fraction of a
/// tick: out of each it is in, along the way it moves then. For the bodies drawn behind the
/// movers, the other players, which each client draws in the past: one a wall pushes is drawn
/// against it, as the server has it, not in it.
pub fn drawn_clear(
    movers: &crate::world::Movers,
    mut position: Vec3,
    half: Vec3,
    tick: f64,
) -> Vec3 {
    for mover in movers.iter() {
        if mover
            .overlapping(&Aabb3d::new(position, half), tick)
            .is_empty()
        {
            continue;
        }
        let moved = mover.origin_at(tick) - mover.origin_at(tick - 1.0);
        if moved == Vec3::ZERO {
            continue;
        }
        position = pushed_out(mover, position, half, moved.normalize(), tick);
    }
    position
}

/// Whether a box of `half` centred on `position` stands on a cell of `mover` at `tick`.
fn stands_on(mover: &Mover, position: Vec3, half: Vec3, tick: f64) -> bool {
    let feet = position.y - half.y;
    let probe = Aabb3d {
        min: Vec3A::new(position.x - half.x, feet - STAND_PROBE, position.z - half.z),
        max: Vec3A::new(position.x + half.x, feet + SKIN, position.z + half.z),
    };
    mover.overlap_volume(&probe, tick) > 0.0
}

/// Where a box at `position` is slid across the way a mover moves (`moved`), along
/// a level axis it does not move along, by the least that `free` accepts, within
/// `NUDGE_MARGIN`; none when no slide that short frees it.
fn slide_into_gap(position: Vec3, moved: Vec3, free: impl Fn(Vec3) -> bool) -> Option<Vec3> {
    let still = |part: f32| part.abs() <= moved.length() * 1e-4;
    let axes: Vec<Vec3> = [Vec3::X, Vec3::Z]
        .into_iter()
        .filter(|axis| still(moved.dot(*axis)))
        .collect();
    if axes.is_empty() {
        return None;
    }
    let steps = ((NUDGE_MARGIN + 2.0 * NUDGE_STEP) / NUDGE_STEP).round() as i32;
    for step in 1..=steps {
        let by = step as f32 * NUDGE_STEP;
        for axis in &axes {
            for side in [-1.0, 1.0] {
                let slid = position + *axis * (side * by);
                if free(slid) {
                    return Some(slid);
                }
            }
        }
    }
    None
}

/// Where a box of `half` at `position` is once pushed along `way` (a unit vector) just out of
/// the cells of `mover` at `tick`.
fn pushed_out(mover: &Mover, mut position: Vec3, half: Vec3, way: Vec3, tick: f64) -> Vec3 {
    // A few rounds: out of a cell, the box may meet another further along
    for _ in 0..4 {
        let body = Aabb3d::new(position, half);
        let cells = mover.overlapping(&body, tick);
        if cells.is_empty() {
            break;
        }
        let distance = cells
            .iter()
            .map(|cell| separation(&body, cell, way))
            .fold(0.0, f32::max);
        position += way * (distance + SKIN);
    }
    position
}

/// How far `body` goes along `way` (a unit vector) to leave `cell`: along the axis that frees
/// it soonest.
fn separation(body: &Aabb3d, cell: &Aabb3d, way: Vec3) -> f32 {
    (0..3)
        .filter_map(|axis| {
            let along = way[axis];
            if along.abs() < 1e-6 {
                return None;
            }
            let gap = if along > 0.0 {
                cell.max[axis] - body.min[axis]
            } else {
                cell.min[axis] - body.max[axis]
            };
            Some(gap / along)
        })
        .fold(f32::INFINITY, f32::min)
        .max(0.0)
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec3;

    use super::*;
    use crate::world::{BlockId, MoverCell, MoverKey};

    const START: u64 = 1000;

    /// A platform of stone at y 0 over x and z from -8 to 8, and a player standing in its
    /// middle at `x`, `z`.
    fn platform(x: f32, z: f32) -> (ChunkMap, Player) {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        world.fill_box(IVec3::new(-8, 0, -8), IVec3::new(8, 0, 8), BlockId::Stone);
        let mut player = Player::new(1, "me".into(), Vec3::ZERO, Default::default());
        player.position = Vec3::new(x, 1.0 + player.half_size().y, z);
        player.on_ground = true;
        (world, player)
    }

    /// A wall of stone two blocks high across x from -8 to 8 but for a hole one block wide at
    /// x 0, going south (+z) one block every 6 ticks from z -6.
    fn wall() -> crate::world::Mover {
        let cells = (-8..=8)
            .filter(|x| *x != 0)
            .flat_map(|x| {
                (1..=2).map(move |y| MoverCell {
                    at: IVec3::new(x, y, 0),
                    block: BlockId::Stone,
                })
            })
            .collect();
        crate::world::Mover::new(
            1,
            cells,
            vec![
                MoverKey {
                    tick: START,
                    origin: Vec3::new(0.0, 0.0, -6.0),
                },
                MoverKey {
                    tick: START + 6 * 14,
                    origin: Vec3::new(0.0, 0.0, 8.0),
                },
            ],
        )
    }

    fn run(world: &ChunkMap, player: &mut Player, ticks: std::ops::Range<u64>) -> Vec<Push> {
        ticks
            .map(|tick| push_by_movers(player, world, tick, 1))
            .collect()
    }

    #[test]
    fn a_wall_pushes_a_player_in_its_way_ahead_of_it_and_keeps_it_out_of_its_cells() {
        let (mut world, mut player) = platform(3.5, 0.5);
        world.movers_mut().set(wall());
        let start = player.position;
        let pushes = run(&world, &mut player, START..START + 50);
        assert!(pushes.iter().any(|push| push.pressed));
        assert!(player.position.z > start.z + 1.0, "at {}", player.position);
        assert_eq!(player.position.x, start.x, "pushed straight");
        let body = Aabb3d::new(player.position, player.half_size());
        assert!(!world.movers().overlaps(&body, START + 49));
    }

    #[test]
    fn a_player_in_the_hole_but_for_its_edge_is_slid_through_and_one_in_it_is_left_alone() {
        let (mut world, mut player) = platform(0.0, 0.5);
        let half = player.half_size();
        // Its box reaches a tenth of a block into the wall east of the hole
        player.position.x = 1.0 - half.x + 0.1;
        world.movers_mut().set(wall());
        let pushes = run(&world, &mut player, START..START + 84);
        assert!(pushes.iter().all(|push| !push.pressed));
        assert!(player.position.x + half.x <= 1.0, "slid into the hole");
        assert!(player.position.x + half.x > 0.97, "by the least it takes");
        assert!((player.position.z - 0.5).abs() < 1e-6, "not pushed");
    }

    #[test]
    fn a_wall_that_pushes_a_player_into_a_block_squeezes_it() {
        let (mut world, mut player) = platform(3.5, 0.5);
        world.fill_box(IVec3::new(-8, 1, 3), IVec3::new(8, 2, 3), BlockId::Stone);
        world.movers_mut().set(wall());
        let pushes = run(&world, &mut player, START..START + 84);
        assert!(pushes.iter().any(|push| push.squeezed == Some(1)));
    }

    #[test]
    fn a_platform_carries_who_stands_on_it() {
        let world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        let mut world = world;
        let mut player = Player::new(1, "me".into(), Vec3::ZERO, Default::default());
        player.position = Vec3::new(0.5, 1.0 + player.half_size().y, 0.5);
        player.on_ground = true;
        let raft = crate::world::Mover::new(
            2,
            vec![MoverCell {
                at: IVec3::ZERO,
                block: BlockId::Stone,
            }],
            vec![
                MoverKey {
                    tick: START,
                    origin: Vec3::ZERO,
                },
                MoverKey {
                    tick: START + 60,
                    origin: Vec3::new(0.0, 0.0, 3.0),
                },
            ],
        );
        world.movers_mut().set(raft);
        run(&world, &mut player, START..START + 31);
        let raft_at = world
            .movers()
            .get(2)
            .unwrap()
            .origin_at((START + 30) as f64);
        assert!(
            (player.position.z - (0.5 + raft_at.z)).abs() < 1e-3,
            "carried to {} with the raft at {raft_at}",
            player.position
        );
    }

    #[test]
    fn a_player_walking_against_a_coming_wall_is_held_out_of_it_and_braked() {
        use crate::messages::{NetworkAction, PlayerFrameInput};
        let (mut world, mut player) = platform(3.5, 6.5);
        world.movers_mut().set(wall());
        let mut pressed = false;
        // and on once it stopped
        for tick in START..START + 120 {
            let input = PlayerFrameInput {
                inputs: [NetworkAction::MoveForward].into_iter().collect(),
                delta_ms: 16,
                sim_tick: Some(tick),
                ..Default::default()
            };
            crate::players::movement::simulate_player_movement(&mut player, &world, &input);
            pressed |= player.mover_pressed;
            let body = Aabb3d::new(player.position, player.half_size());
            assert!(
                !world.movers().overlaps(&body, tick),
                "in the wall at tick {tick}, at {}",
                player.position
            );
        }
        assert!(pressed, "the wall reached it");
    }

    #[test]
    fn a_body_drawn_behind_a_wall_is_drawn_against_it() {
        let (mut world, player) = platform(3.5, 0.5);
        world.movers_mut().set(wall());
        let half = player.half_size();
        // the wall's slice is over z 0 to 1 half way between two ticks
        let tick = (START + 36) as f64 + 0.5;
        let drawn = drawn_clear(world.movers(), player.position, half, tick);
        assert!(drawn.z > player.position.z, "ahead of it: {drawn}");
        let body = Aabb3d::new(drawn, half);
        assert_eq!(
            world.movers().get(1).unwrap().overlap_volume(&body, tick),
            0.0
        );
        // one in its hole is left where it is
        let in_hole = Vec3::new(0.5, player.position.y, 0.5);
        assert_eq!(drawn_clear(world.movers(), in_hole, half, tick), in_hole);
    }

    #[test]
    fn a_still_mover_pushes_nothing() {
        let (mut world, mut player) = platform(3.5, -5.5);
        let mut still = wall();
        still.path.truncate(1);
        world.movers_mut().set(still);
        let before = player.position;
        let pushes = run(&world, &mut player, START..START + 20);
        assert!(pushes.iter().all(|push| !push.pressed));
        assert_eq!(player.position, before);
    }
}
