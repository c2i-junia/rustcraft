//! The gravity crystals and their fields: which gravity pulls a body, and where its body goes
//! when the gravity turns (`docs/rfcs/2026-12-04-gravity-crystals-design.md`).
//!
//! A crystal in the cell `c` is held by the block it faces, and pulls toward it. Its field is the
//! cells 4 or fewer away from `c` across the pull (9×9 cells), and 0 to 3 cells away from `c`
//! against it (4 deep, its own layer included): a point is in it by the cell it is in. The
//! client and the server both run these rules, so they look only at the crystals `ChunkMap`
//! indexes near the point, and break every tie in a fixed order.

use bevy::math::{bounding::Aabb3d, IVec3, Vec3, Vec3Swizzles};

use super::signal::{facing, state, SignalKind};
use super::{global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, ChunkMap};
use crate::gravity::{Gravity, Pull};

/// How far a field reaches across the pull, from its crystal's cell: 9×9 cells.
pub const FIELD_RADIUS: i32 = 4;
/// How many layers of cells a field holds, from its crystal's own away from the block holding
/// it.
pub const FIELD_DEPTH: i32 = 4;
// `ChunkMap::may_have_crystals_near` looks for crystals less than a chunk away
const _: () = assert!(FIELD_RADIUS < crate::CHUNK_SIZE && FIELD_DEPTH < crate::CHUNK_SIZE);
/// How far a body is nudged at most to find room for itself when its gravity turns.
pub const NUDGE: f32 = 0.6;
/// In how many steps, each tried along the new up then both ways along the two other axes.
pub const NUDGE_STEPS: i32 = 6;

/// A gravity crystal of the world, as `ChunkMap` indexes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crystal {
    pub cell: IVec3,
    /// Toward the block that holds it.
    pub pull: Gravity,
    /// Out while it receives a signal: then it has no field.
    pub lit: bool,
}

impl Crystal {
    /// The crystal `block` is, at `cell`, if it is one.
    pub fn of_block(cell: IVec3, block: &BlockData) -> Option<Self> {
        let Some(SignalKind::GravityCrystal { lit }) = block.id.signal_kind() else {
            return None;
        };
        let pull = Gravity::from_pull(facing(block))?;
        Some(Self { cell, pull, lit })
    }

    /// The block of a crystal held by the block a `pull` away from it, `lit` or out: as one
    /// placed against that block's face.
    pub fn block(pull: Gravity, lit: bool) -> BlockData {
        let id = if lit {
            BlockId::GravityCrystal
        } else {
            BlockId::GravityCrystalOut
        };
        let (direction, level) = match pull {
            Gravity::Down => (BlockDirection::Front, state::DOWN),
            Gravity::Up => (BlockDirection::Front, state::UP),
            _ => (
                BlockDirection::toward(pull.pull()).unwrap_or(BlockDirection::Front),
                0,
            ),
        };
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    }

    /// Whether `point` is in its field, lit or not.
    pub fn holds(&self, point: Vec3) -> bool {
        in_field(self.cell, self.pull, point)
    }
}

/// Whether `point` is in the field of a crystal at `cell` pulling along `pull`: by the cell it
/// is in, 4 or fewer cells from `cell` across the pull, 0 to 3 against it.
pub fn in_field(cell: IVec3, pull: Gravity, point: Vec3) -> bool {
    let offset = cell - point.floor().as_ivec3();
    let step = pull.pull();
    let depth = offset.dot(step);
    let across = (offset - step * depth).abs().max_element();
    (0..FIELD_DEPTH).contains(&depth) && across <= FIELD_RADIUS
}

/// The crystals, lit or out, whose field may hold `point`: those within `FIELD_RADIUS` cells of
/// its cell on every axis, from the chunks that reach that far only.
pub fn crystals_near(map: &ChunkMap, point: Vec3) -> impl Iterator<Item = Crystal> + '_ {
    let cell = point.floor().as_ivec3();
    let (low, high) = (cell - FIELD_RADIUS, cell + FIELD_RADIUS);
    // no chunk to look up far from every crystal: an empty range
    let (first, last) = if map.may_have_crystals_near(cell) {
        (
            global_block_to_chunk_pos(&low),
            global_block_to_chunk_pos(&high),
        )
    } else {
        (IVec3::ONE, IVec3::ZERO)
    };
    (first.x..=last.x)
        .flat_map(move |x| {
            (first.y..=last.y)
                .flat_map(move |y| (first.z..=last.z).map(move |z| IVec3::new(x, y, z)))
        })
        .flat_map(|chunk_pos| map.crystals_of_chunk(chunk_pos).iter().copied())
        .filter(move |crystal| crystal.cell.cmpge(low).all() && crystal.cell.cmple(high).all())
}

/// What pulls a body whose centre is at `point` and whose gravity is `current`, by order of
/// precedence: a lit crystal's field, whole (`crystal_gravity`); else the field of a body, a
/// rounded cube such as a sky islet (`Bodies::pull`: toward its dominant face, with its
/// strength fading out to its reach); else the zone it is in (`Zones::pull`, which may weigh
/// nothing); else the world's at its height (`ChunkMap::world_pull`: down, whole, or lighter in
/// the vault).
pub fn select_pull(map: &ChunkMap, point: Vec3, current: Gravity) -> Pull {
    if let Some(gravity) = crystal_gravity(map, point, current) {
        return Pull::full(gravity);
    }
    if let Some(pull) = map.bodies().pull(point, current) {
        return pull;
    }
    map.zones()
        .pull(point, current)
        .unwrap_or_else(|| map.world_pull_at(point, current))
}

/// The gravity of `select_pull`: that of the crystals, else of the bodies, else of the zones,
/// else `Down`.
pub fn select_gravity(map: &ChunkMap, point: Vec3, current: Gravity) -> Gravity {
    select_pull(map, point, current).gravity
}

/// The gravity of the crystals for a body whose centre is at `point` and whose gravity is
/// `current`: `current` while a lit crystal pulling that way holds `point` in its field; else
/// that of the nearest lit crystal whose field holds it, by the distance from `point` to the
/// centre of its cell, the lowest cell by x, then y, then z, among those as near; none out of
/// every lit field.
fn crystal_gravity(map: &ChunkMap, point: Vec3, current: Gravity) -> Option<Gravity> {
    let mut nearest: Option<(f32, Crystal)> = None;
    for crystal in crystals_near(map, point) {
        if !crystal.lit || !crystal.holds(point) {
            continue;
        }
        if crystal.pull == current {
            return Some(current);
        }
        let distance = (point - (crystal.cell.as_vec3() + 0.5)).length_squared();
        let nearer = nearest.is_none_or(|(best, best_crystal)| {
            distance
                .total_cmp(&best)
                .then_with(|| crystal.cell.to_array().cmp(&best_crystal.cell.to_array()))
                .is_lt()
        });
        if nearer {
            nearest = Some((distance, crystal));
        }
    }
    nearest.map(|(_, crystal)| crystal.pull)
}

/// What pulls a small body centred at `centre`, of half size `half_size`, that does not turn
/// with it: a dropped item, an arrow, a mob. That of the nearest lit field holding its centre,
/// with no sticky rule; that of a body's field (`Bodies::pull`, its current gravity taken as
/// down), else of its zone outside every field (`Zones::pull`), else the world's at its height
/// (`ChunkMap::world_pull`); and the world's whole in a liquid, which flows to the world's down
/// as for a player.
pub fn body_pull(map: &ChunkMap, centre: Vec3, half_size: Vec3) -> Pull {
    let pull = if !map.may_have_crystals_near(centre.floor().as_ivec3())
        && map.zones().is_empty()
        && !map.bodies().may_reach(centre)
    {
        map.world_pull(centre.y)
    } else {
        select_pull(map, centre, Gravity::Down)
    };
    if pull == Pull::WORLD || map.touches_liquid(&Aabb3d::new(centre, half_size)) {
        Pull::WORLD
    } else {
        pull
    }
}

/// The gravity of `body_pull`.
pub fn body_gravity(map: &ChunkMap, centre: Vec3, half_size: Vec3) -> Gravity {
    body_pull(map, centre, half_size).gravity
}

/// Where the body `width` wide and `height` high, centred at `position`, goes when its gravity
/// turns from `from` to `to`: `None` if it has no room there, and the turn is refused.
///
/// A quarter turn keeps its feet where they are, a half turn its centre. If its box, along the
/// new gravity, collides there, it is nudged by up to `NUDGE`, in `NUDGE_STEPS` steps, each
/// along the new up, then both ways along each of the two other axes. A place is taken only if
/// `select_gravity` there, with `to` as the current gravity, keeps `to`: else the gravity would
/// turn back at the next step, at a field's edge.
pub fn reanchor(
    map: &ChunkMap,
    position: Vec3,
    from: Gravity,
    to: Gravity,
    width: f32,
    height: f32,
) -> Option<Vec3> {
    reanchor_where(map, position, from, to, width, height, |place| {
        select_gravity(map, place, to)
    })
}

/// `reanchor`, the gravity a place would choose given by `chosen` instead of `select_gravity`:
/// for a body that knows more of where it is, as a player in a liquid.
pub fn reanchor_where(
    map: &ChunkMap,
    position: Vec3,
    from: Gravity,
    to: Gravity,
    width: f32,
    height: f32,
    chosen: impl Fn(Vec3) -> Gravity,
) -> Option<Vec3> {
    if from == to {
        return Some(position);
    }
    let half_height = height / 2.0;
    let base = if to == from.opposite() {
        position
    } else {
        position - from.up() * half_height + to.up() * half_height
    };
    let half_size = to.half_size(width, height);
    let up = to.up();
    let axis = to.pull().abs().as_vec3();
    // the two other axes, in a fixed order
    let across = [axis.zxy(), axis.yzx()];
    let nudges = (1..=NUDGE_STEPS).flat_map(move |n| {
        let s = NUDGE * n as f32 / NUDGE_STEPS as f32;
        [
            up * s,
            across[0] * s,
            -across[0] * s,
            across[1] * s,
            -across[1] * s,
        ]
    });
    std::iter::once(Vec3::ZERO)
        .chain(nudges)
        .map(|nudge| base + nudge)
        .find(|&place| {
            !map.check_collision_box(&Aabb3d::new(place, half_size)) && chosen(place) == to
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 0.6;
    const HEIGHT: f32 = 1.8;

    /// A crystal block held by the block a `pull` away from it.
    fn crystal_block(pull: Gravity, lit: bool) -> BlockData {
        let id = if lit {
            BlockId::GravityCrystal
        } else {
            BlockId::GravityCrystalOut
        };
        let (direction, level) = match pull {
            Gravity::Down => (BlockDirection::Front, state::DOWN),
            Gravity::Up => (BlockDirection::Front, state::UP),
            _ => (BlockDirection::toward(pull.pull()).unwrap(), 0),
        };
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    }

    fn empty() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(31))
    }

    fn put(map: &mut ChunkMap, cell: IVec3, pull: Gravity, lit: bool) {
        map.set_block(cell, crystal_block(pull, lit));
    }

    fn centre(cell: IVec3) -> Vec3 {
        cell.as_vec3() + 0.5
    }

    #[test]
    fn a_crystal_block_reads_as_its_pull_and_its_light() {
        for pull in Gravity::ALL {
            for lit in [true, false] {
                let cell = IVec3::new(1, 2, 3);
                assert_eq!(
                    Crystal::of_block(cell, &crystal_block(pull, lit)),
                    Some(Crystal { cell, pull, lit }),
                    "{pull:?}"
                );
            }
        }
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        assert_eq!(Crystal::of_block(IVec3::ZERO, &stone), None);
    }

    #[test]
    fn the_field_is_nine_by_nine_across_and_four_deep_from_its_own_layer() {
        // held by the block at x = 17: pulls east
        let cell = IVec3::new(16, 22, 12);
        let pull = Gravity::East;
        assert!(in_field(cell, pull, Vec3::new(16.5, 22.5, 12.5)));
        assert!(in_field(cell, pull, Vec3::new(13.2, 18.1, 16.9)), "corner");
        assert!(in_field(cell, pull, Vec3::new(13.0, 26.99, 8.0)), "edges");
        assert!(
            !in_field(cell, pull, Vec3::new(12.9, 22.5, 12.5)),
            "too deep"
        );
        assert!(
            !in_field(cell, pull, Vec3::new(17.5, 22.5, 12.5)),
            "support"
        );
        assert!(
            !in_field(cell, pull, Vec3::new(15.5, 27.2, 12.5)),
            "too far"
        );
        assert!(
            !in_field(cell, pull, Vec3::new(15.5, 22.5, 7.99)),
            "too far"
        );
        // the same shape in every direction
        for pull in Gravity::ALL {
            let up = -pull.pull();
            let side = if pull.pull().x == 0 {
                IVec3::X
            } else {
                IVec3::Y
            };
            let at = |depth: i32, across: i32| centre(cell + up * depth + side * across);
            assert!(in_field(cell, pull, at(0, 0)), "{pull:?}");
            assert!(in_field(cell, pull, at(3, 4)), "{pull:?}");
            assert!(in_field(cell, pull, at(3, -4)), "{pull:?}");
            assert!(!in_field(cell, pull, at(4, 0)), "{pull:?}");
            assert!(!in_field(cell, pull, at(-1, 0)), "{pull:?}");
            assert!(!in_field(cell, pull, at(0, 5)), "{pull:?}");
            assert!(!in_field(cell, pull, at(0, -5)), "{pull:?}");
        }
    }

    #[test]
    fn crystals_near_a_point_come_from_the_chunks_around_it_only() {
        let mut map = empty();
        // across a chunk border from the point
        put(&mut map, IVec3::new(-2, 5, 5), Gravity::West, true);
        put(&mut map, IVec3::new(2, 5, 5), Gravity::East, false);
        put(&mut map, IVec3::new(9, 5, 5), Gravity::East, true);
        let mut near: Vec<IVec3> = crystals_near(&map, Vec3::new(0.5, 5.5, 5.5))
            .map(|crystal| crystal.cell)
            .collect();
        near.sort_by_key(|cell| cell.to_array());
        assert_eq!(near, vec![IVec3::new(-2, 5, 5), IVec3::new(2, 5, 5)]);
    }

    #[test]
    fn a_lit_field_weighs_whole_in_a_weightless_zone_and_the_zone_nothing_out_of_it() {
        use crate::world::{Zone, ZoneGravity, Zones};
        let mut map = empty();
        put(&mut map, IVec3::new(9, 5, 5), Gravity::East, true);
        map.set_zones(Zones::new(vec![Zone {
            centre: bevy::math::IVec2::ZERO,
            radius: 64,
            bottom: -16,
            top: 31,
            gravity: Some(ZoneGravity::Weightless),
            reach: false,
            look: None,
        }]));
        let in_field = Vec3::new(8.5, 5.5, 5.5);
        assert_eq!(
            select_pull(&map, in_field, Gravity::Down),
            Pull::full(Gravity::East)
        );
        let out = Vec3::new(0.5, 5.5, 5.5);
        for current in Gravity::ALL {
            let pull = select_pull(&map, out, current);
            assert_eq!(pull.gravity, current);
            assert_eq!(pull.weight, 0.0);
        }
        // a small body as a player, but in a liquid, which weighs as in the world
        let pull = body_pull(&map, out, Vec3::splat(0.1));
        assert_eq!((pull.gravity, pull.weight), (Gravity::Down, 0.0));
        map.set_block(out.floor().as_ivec3(), crate::world::liquid::WATER.at(0));
        assert_eq!(body_pull(&map, out, Vec3::splat(0.1)), Pull::WORLD);
    }

    /// A wall at x = 10 and a ceiling at y = 10, a crystal on each: a point at (8.5, 8.5, 5.5) is
    /// in both fields, as near each crystal.
    fn wall_and_ceiling() -> ChunkMap {
        let mut map = empty();
        map.fill_box(IVec3::new(10, 0, 0), IVec3::new(10, 19, 19), BlockId::Stone);
        map.fill_box(IVec3::new(0, 10, 0), IVec3::new(9, 10, 19), BlockId::Stone);
        put(&mut map, IVec3::new(9, 5, 5), Gravity::East, true);
        put(&mut map, IVec3::new(5, 9, 5), Gravity::Up, true);
        map
    }

    #[test]
    fn the_gravity_sticks_to_a_field_pulling_its_way_else_the_nearest_else_down() {
        let map = wall_and_ceiling();
        // in both fields, nearer the wall's crystal (5 away squared) than the ceiling's (13)
        let both = Vec3::new(8.5, 7.5, 5.5);
        assert_eq!(select_gravity(&map, both, Gravity::East), Gravity::East);
        assert_eq!(select_gravity(&map, both, Gravity::Up), Gravity::Up);
        assert_eq!(select_gravity(&map, both, Gravity::Down), Gravity::East);
        assert_eq!(select_gravity(&map, both, Gravity::North), Gravity::East);
        assert_eq!(
            select_gravity(&map, Vec3::new(1.5, 1.5, 1.5), Gravity::East),
            Gravity::Down
        );
    }

    #[test]
    fn a_crystal_out_has_no_field() {
        let mut map = wall_and_ceiling();
        put(&mut map, IVec3::new(9, 5, 5), Gravity::East, false);
        let both = Vec3::new(8.5, 8.5, 5.5);
        assert_eq!(select_gravity(&map, both, Gravity::East), Gravity::Up);
        assert_eq!(select_gravity(&map, both, Gravity::Down), Gravity::Up);
        put(&mut map, IVec3::new(5, 9, 5), Gravity::Up, false);
        assert_eq!(select_gravity(&map, both, Gravity::Up), Gravity::Down);
    }

    #[test]
    fn crystals_as_near_are_told_apart_by_their_cells_whatever_their_order() {
        let west = (IVec3::new(4, 1, 5), Gravity::West);
        let east = (IVec3::new(6, 1, 5), Gravity::East);
        let between = Vec3::new(5.5, 1.5, 5.5);
        for order in [[west, east], [east, west]] {
            let mut map = empty();
            for (cell, pull) in order {
                put(&mut map, cell, pull, true);
            }
            assert_eq!(select_gravity(&map, between, Gravity::Down), Gravity::West);
            assert_eq!(select_gravity(&map, between, Gravity::East), Gravity::East);
        }
        // across a chunk border too
        let below = (IVec3::new(15, 15, 5), Gravity::West);
        let above = (IVec3::new(15, 17, 5), Gravity::East);
        for order in [[below, above], [above, below]] {
            let mut map = empty();
            for (cell, pull) in order {
                put(&mut map, cell, pull, true);
            }
            let between = Vec3::new(15.5, 16.5, 4.5);
            assert_eq!(select_gravity(&map, between, Gravity::Down), Gravity::West);
        }
    }

    /// The floor's top at y = 1 (stone at y = 0), and a wall from x = 10 on.
    fn floor_and_wall() -> ChunkMap {
        let mut map = empty();
        map.fill_box(IVec3::new(-5, 0, -5), IVec3::new(15, 0, 15), BlockId::Stone);
        map.fill_box(
            IVec3::new(10, 1, -5),
            IVec3::new(15, 10, 15),
            BlockId::Stone,
        );
        map
    }

    fn assert_near(a: Vec3, b: Vec3) {
        assert!((a - b).abs().max_element() < 1e-4, "{a} vs {b}");
    }

    #[test]
    fn a_quarter_turn_off_a_wall_onto_the_floor_keeps_the_feet_and_makes_room() {
        let map = floor_and_wall();
        // standing on the wall, feet against it, its head 1.8 west of it
        let on_wall = Vec3::new(10.0 - 0.9 - 0.001, 2.5, 5.5);
        let placed = reanchor(&map, on_wall, Gravity::East, Gravity::Down, WIDTH, HEIGHT);
        // the feet stay at x = 9.999, so the box stands in the wall: nudged west by 0.3
        assert_near(placed.unwrap(), Vec3::new(9.999 - 0.3, 3.4, 5.5));
        let room = Aabb3d::new(placed.unwrap(), Gravity::Down.half_size(WIDTH, HEIGHT));
        assert!(!map.check_collision_box(&room));
    }

    #[test]
    fn a_half_turn_under_a_ceiling_keeps_the_centre() {
        let mut map = floor_and_wall();
        // a ceiling at y = 3, and a crystal under it
        map.fill_box(IVec3::new(-5, 3, -5), IVec3::new(9, 3, 15), BlockId::Stone);
        put(&mut map, IVec3::new(5, 2, 5), Gravity::Up, true);
        let standing = Vec3::new(5.5, 1.901, 5.5);
        assert_eq!(
            reanchor(&map, standing, Gravity::Down, Gravity::Up, WIDTH, HEIGHT),
            Some(standing)
        );
    }

    #[test]
    fn a_turn_without_room_is_refused() {
        let mut map = floor_and_wall();
        // a tunnel a block high and wide, along x at y = 1, z = 5
        map.fill_box(IVec3::new(-5, 2, -5), IVec3::new(9, 2, 15), BlockId::Stone);
        map.fill_box(IVec3::new(-5, 1, 4), IVec3::new(9, 1, 4), BlockId::Stone);
        map.fill_box(IVec3::new(-5, 1, 6), IVec3::new(9, 1, 6), BlockId::Stone);
        // lying along it, pulled east toward the wall at its end
        let lying = Vec3::new(10.0 - 0.9 - 0.001, 1.5, 5.5);
        assert_eq!(
            reanchor(&map, lying, Gravity::East, Gravity::Down, WIDTH, HEIGHT),
            None
        );
    }

    #[test]
    fn a_turn_that_would_leave_the_field_is_refused_and_one_inside_it_is_taken() {
        let mut map = floor_and_wall();
        // on the wall, holding the cells x = 6 to 9
        put(&mut map, IVec3::new(9, 1, 5), Gravity::East, true);
        // walking east on the floor into its field by 0.2: the feet kept, the centre would be
        // 0.9 back west, out of the field, and turn back down at once
        let at_edge = Vec3::new(6.2, 1.901, 5.5);
        assert_eq!(select_gravity(&map, at_edge, Gravity::Down), Gravity::East);
        assert_eq!(
            reanchor(&map, at_edge, Gravity::Down, Gravity::East, WIDTH, HEIGHT),
            None
        );
        // deeper in, the body lies along the floor, nudged out of it, and stays in the field
        let inside = Vec3::new(8.5, 1.901, 5.5);
        let placed = reanchor(&map, inside, Gravity::Down, Gravity::East, WIDTH, HEIGHT);
        assert_near(placed.unwrap(), Vec3::new(7.6, 1.301, 5.5));
        assert_eq!(
            select_gravity(&map, placed.unwrap(), Gravity::East),
            Gravity::East
        );
    }

    #[test]
    fn no_turn_is_no_move() {
        let map = floor_and_wall();
        let at = Vec3::new(1.5, 1.901, 1.5);
        assert_eq!(
            reanchor(&map, at, Gravity::Down, Gravity::Down, WIDTH, HEIGHT),
            Some(at)
        );
    }

    #[test]
    fn a_crystal_is_found_wherever_it_is_after_others_came_and_went() {
        let mut map = empty();
        let near = |map: &ChunkMap, cell: IVec3| {
            crystals_near(map, centre(cell))
                .map(|crystal| crystal.cell)
                .collect::<Vec<_>>()
        };
        let (a, b) = (IVec3::new(-10, -10, -10), IVec3::new(25, 25, 25));
        assert!(near(&map, a).is_empty());
        put(&mut map, a, Gravity::Down, true);
        put(&mut map, b, Gravity::Down, true);
        assert_eq!(near(&map, a), vec![a]);
        assert_eq!(near(&map, b), vec![b]);
        // far from both, between them
        assert!(near(&map, IVec3::splat(8)).is_empty());
        // the one that stays, and one beyond where the others were, as blocks change
        map.remove_block(a);
        assert!(near(&map, a).is_empty());
        assert_eq!(near(&map, b), vec![b]);
        let c = IVec3::new(-14, 28, 3);
        put(&mut map, c, Gravity::Up, false);
        assert_eq!(near(&map, c), vec![c]);
        // across a chunk's border
        let d = IVec3::new(16, 0, 0);
        put(&mut map, d, Gravity::Down, true);
        assert_eq!(near(&map, d - IVec3::X * FIELD_RADIUS), vec![d]);
        // as chunks come and go
        let chunk_pos = global_block_to_chunk_pos(&b);
        let chunk = map.remove_chunk(chunk_pos).unwrap();
        assert!(near(&map, b).is_empty());
        assert_eq!(near(&map, c), vec![c]);
        map.insert_chunk(chunk_pos, chunk);
        assert_eq!(near(&map, b), vec![b]);
        // and so does the shortcut of the bodies far from every crystal
        let held = centre(b + IVec3::Y);
        assert_eq!(
            body_pull(&map, held, Vec3::splat(0.3)),
            Pull::full(Gravity::Down)
        );
        map.remove_block(b);
        map.remove_block(c);
        assert_eq!(body_pull(&map, held, Vec3::splat(0.3)), Pull::WORLD);
    }

    #[test]
    #[ignore = "benchmark: run it in release with --ignored"]
    fn bench_body_pull() {
        use std::hint::black_box;
        use std::time::Instant;
        // a loaded islet's crystal in one corner, the bodies in the far one
        let mut map = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(47));
        put(&mut map, IVec3::splat(-8), Gravity::Down, true);
        let points: Vec<Vec3> = (0..10_000)
            .map(|i| {
                Vec3::new(
                    16.5 + (i % 30) as f32,
                    16.3 + (i / 30 % 30) as f32,
                    16.7 + (i / 900) as f32 * 2.5,
                )
            })
            .collect();
        let half = Vec3::new(0.3, 0.9, 0.3);
        let run = || {
            for &point in &points {
                black_box(body_pull(&map, black_box(point), half));
            }
        };
        run();
        let rounds = 50;
        let start = Instant::now();
        for _ in 0..rounds {
            run();
        }
        let each = start.elapsed().as_secs_f64() * 1e3 / rounds as f64;
        println!(
            "body_pull, {} bodies far from a crystal: {each:.3} ms",
            points.len()
        );
    }
}
