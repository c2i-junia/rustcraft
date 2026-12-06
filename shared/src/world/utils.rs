use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use bevy::math::{IVec3, Vec3};

use crate::CHUNK_SIZE;

pub fn block_to_chunk_coord(x: i32) -> i32 {
    x.div_euclid(CHUNK_SIZE)
}

pub fn block_vec3_to_chunk_v3_coord(v: Vec3) -> Vec3 {
    Vec3::new(
        block_to_chunk_coord(v.x.floor() as i32) as f32,
        block_to_chunk_coord(v.y.floor() as i32) as f32,
        block_to_chunk_coord(v.z.floor() as i32) as f32,
    )
}

pub fn world_position_to_chunk_position(v: Vec3) -> IVec3 {
    IVec3::new(
        block_to_chunk_coord(v.x.floor() as i32),
        block_to_chunk_coord(v.y.floor() as i32),
        block_to_chunk_coord(v.z.floor() as i32),
    )
}

pub fn to_global_pos(chunk_pos: &IVec3, local_block_pos: &IVec3) -> IVec3 {
    *chunk_pos * CHUNK_SIZE + *local_block_pos
}

pub fn to_local_pos(global_block_pos: &IVec3) -> IVec3 {
    global_block_pos.rem_euclid(IVec3::splat(CHUNK_SIZE))
}

pub fn global_block_to_chunk_pos(global_block_pos: &IVec3) -> IVec3 {
    IVec3::new(
        block_to_chunk_coord(global_block_pos.x),
        block_to_chunk_coord(global_block_pos.y),
        block_to_chunk_coord(global_block_pos.z),
    )
}

/// How many chunks apart two chunks are, along the axis where they are farthest apart: the
/// chunks within `d` of a chunk form a cube of side `2d + 1` around it.
pub fn chunk_distance(a: IVec3, b: IVec3) -> i32 {
    (a - b).abs().max_element()
}

/// How far above and below its player a render distance reaches, at most, in chunks: the ground
/// lies within a few chunks of height, so a larger render distance only reaches farther along x
/// and z. The chunks within 8 reach 128 blocks above and below the player. In the columns of a
/// sky well, a shaft seen from top to bottom, the reach goes as far up and down as along x and z
/// (`ChunkReach::wells`).
pub const MAX_VERTICAL_RENDER_DISTANCE: i32 = 8;

/// How far above and below its player the render distance `distance` reaches, in chunks.
pub fn vertical_render_distance(distance: i32) -> i32 {
    distance.min(MAX_VERTICAL_RENDER_DISTANCE)
}

/// Whether `chunk` is within `horizontal` chunks of `center` along x and z, and within
/// `vertical` chunks along y.
pub fn chunk_in_reach(chunk: IVec3, center: IVec3, horizontal: i32, vertical: i32) -> bool {
    let gap = (chunk - center).abs();
    gap.x.max(gap.z) <= horizontal && gap.y <= vertical
}

/// Whether `chunk` is within the render distance `distance` of the chunk `center`.
pub fn within_render_distance(chunk: IVec3, center: IVec3, distance: i32) -> bool {
    chunk_in_reach(chunk, center, distance, vertical_render_distance(distance))
}

/// The offsets from its centre of the chunks within the render distance `distance`, nearest
/// first. Each distance is computed once: there are 70 000 of them at 32.
pub fn render_distance_offsets(distance: i32) -> Arc<[IVec3]> {
    static OFFSETS: LazyLock<Mutex<HashMap<i32, Arc<[IVec3]>>>> = LazyLock::new(Default::default);
    let mut offsets = OFFSETS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    offsets
        .entry(distance)
        .or_insert_with(|| {
            let vertical = vertical_render_distance(distance);
            let mut chunks: Vec<IVec3> = (-distance..=distance)
                .flat_map(|x| {
                    (-vertical..=vertical)
                        .flat_map(move |y| (-distance..=distance).map(move |z| IVec3::new(x, y, z)))
                })
                .collect();
            chunks.sort_by_key(|c| c.length_squared());
            chunks.into()
        })
        .clone()
}

/// The directions along x and z a player's travel is rounded to (`ChunkReach::heading`), 45°
/// apart: heading `h` is the angle `h * 45°` from +x toward +z.
pub const HEADINGS: u8 = 8;

/// The chunks around a player within this distance come first whatever its heading: the player
/// must never see a hole next to it.
pub const HEADING_NEAR: i32 = 3;

/// How much the heading weighs in the order of the chunks (`heading_offsets`): a chunk's
/// distance is scaled by `1 - HEADING_LEAD * cos`, the cosine of the angle between its offset
/// and the heading, so that a chunk straight ahead comes with those twice nearer across the
/// heading, and one behind with those 1.5 times farther.
pub const HEADING_LEAD: f32 = 0.5;

/// The unit vector along x and z of the heading `heading` (`HEADINGS`).
pub fn heading_direction(heading: u8) -> bevy::math::Vec2 {
    let angle = f32::from(heading % HEADINGS) * std::f32::consts::TAU / f32::from(HEADINGS);
    bevy::math::Vec2::new(angle.cos(), angle.sin())
}

/// The offsets of `render_distance_offsets(distance)`, in the order a player travelling along
/// `heading` needs them: those within `HEADING_NEAR` first, nearest first, then the others by
/// their distance scaled for the heading (`HEADING_LEAD`), the nearest first at equal weight.
/// The same chunks, in another order; with no heading, `render_distance_offsets`'. Each
/// distance and heading is sorted once.
pub fn heading_offsets(distance: i32, heading: Option<u8>) -> Arc<[IVec3]> {
    let Some(heading) = heading else {
        return render_distance_offsets(distance);
    };
    static OFFSETS: LazyLock<Mutex<HashMap<(i32, u8), Arc<[IVec3]>>>> =
        LazyLock::new(Default::default);
    let key = (distance, heading % HEADINGS);
    if let Some(offsets) = OFFSETS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&key)
    {
        return offsets.clone();
    }
    // sorted outside the lock: 130 000 offsets at 31
    let mut chunks = render_distance_offsets(distance).to_vec();
    // stable: at equal weight, the order of `render_distance_offsets`, nearest first
    let direction = Some(heading_direction(key.1));
    chunks.sort_by_cached_key(|c| heading_key_along(*c, direction));
    let chunks: Arc<[IVec3]> = chunks.into();
    OFFSETS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(key)
        .or_insert(chunks)
        .clone()
}

/// The weight of the offset `c` in the order of `heading_offsets(_, heading)`, which it sorts
/// by: with no heading, its square length, the order of `render_distance_offsets`.
pub fn heading_key(c: IVec3, heading: Option<u8>) -> (bool, u32) {
    heading_key_along(c, heading.map(heading_direction))
}

/// `heading_key`, with the unit vector of the heading (`heading_direction`), if any.
pub fn heading_key_along(c: IVec3, direction: Option<bevy::math::Vec2>) -> (bool, u32) {
    let near = c.abs().max_element() <= HEADING_NEAR;
    let Some(direction) = direction.filter(|_| !near) else {
        return (false, c.length_squared() as u32);
    };
    let length = c.as_vec3().length();
    let along = (c.x as f32 * direction.x + c.z as f32 * direction.y) / length;
    (true, (length * (1.0 - HEADING_LEAD * along) * 256.0) as u32)
}

/// The heading (`HEADINGS`) of a move by `moved` along x and z at `speed` blocks a second, given
/// the heading `was` before: none under 8 blocks a second (walking, a sprint on foot: the order
/// matters little), kept down to 6, and past 200, a teleport. A heading is kept until the move
/// turns more than 22.5° + 11.25° away from it, so that a course along the border of two
/// headings does not switch between them (each switch walks the chunks of the reach again).
pub fn heading_of(moved: bevy::math::Vec2, speed: f32, was: Option<u8>) -> Option<u8> {
    let least = if was.is_some() { 6.0 } else { 8.0 };
    if !(least..=200.0).contains(&speed) || moved == bevy::math::Vec2::ZERO {
        return None;
    }
    let step = std::f32::consts::TAU / f32::from(HEADINGS);
    let angle = moved.y.atan2(moved.x).rem_euclid(std::f32::consts::TAU);
    if let Some(was) = was {
        let off = (angle - f32::from(was) * step + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        if off.abs() <= 0.75 * step {
            return Some(was);
        }
    }
    Some(((angle / step).round() as u32 % u32::from(HEADINGS)) as u8)
}

pub const SIX_OFFSETS: [IVec3; 6] = [
    IVec3::new(1, 0, 0),
    IVec3::new(-1, 0, 0),
    IVec3::new(0, 1, 0),
    IVec3::new(0, -1, 0),
    IVec3::new(0, 0, 1),
    IVec3::new(0, 0, -1),
];

/// The `splitmix64` finaliser: a bijective mixing of 64 bits, good enough that consecutive
/// inputs give unrelated outputs.
pub fn splitmix64(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec2;

    #[test]
    fn a_heading_orders_the_same_chunks_the_near_ones_first_then_those_ahead() {
        let plain = render_distance_offsets(12);
        // east, +x
        let east = heading_offsets(12, Some(0));
        assert_eq!(heading_offsets(12, None), plain);
        let mut sorted = east.to_vec();
        sorted.sort_by_key(|c| c.to_array());
        let mut all = plain.to_vec();
        all.sort_by_key(|c| c.to_array());
        assert_eq!(sorted, all, "the same chunks");
        // the neighbourhood first, in the plain order
        let near = plain
            .iter()
            .filter(|c| c.abs().max_element() <= HEADING_NEAR)
            .count();
        assert!(east[..near]
            .iter()
            .all(|c| c.abs().max_element() <= HEADING_NEAR));
        assert_eq!(east[0], IVec3::ZERO);
        let at = |chunk: IVec3| east.iter().position(|&c| c == chunk).unwrap();
        // ahead before beside, beside before behind, at the same distance
        assert!(at(IVec3::new(8, 0, 0)) < at(IVec3::new(0, 0, 8)));
        assert!(at(IVec3::new(0, 0, 8)) < at(IVec3::new(-8, 0, 0)));
        // twice as far ahead comes about with beside
        assert!(at(IVec3::new(12, 0, 0)) < at(IVec3::new(0, 0, 7)));
        assert!(at(IVec3::new(-4, 0, 0)) > at(IVec3::new(0, 0, 4)));
    }

    #[test]
    fn a_heading_is_the_rounded_direction_of_a_fast_move_and_holds_across_a_border() {
        assert_eq!(heading_of(Vec2::new(20.0, 0.0), 40.0, None), Some(0));
        assert_eq!(heading_of(Vec2::new(0.0, 20.0), 40.0, None), Some(2));
        assert_eq!(heading_of(Vec2::new(-1.0, -1.0), 40.0, None), Some(5));
        // a walk has none, nor a teleport
        assert_eq!(heading_of(Vec2::new(3.0, 0.0), 5.0, None), None);
        assert_eq!(heading_of(Vec2::new(900.0, 0.0), 1800.0, Some(0)), None);
        // slowing to 7 keeps it, to 5 loses it
        assert_eq!(heading_of(Vec2::new(1.0, 0.0), 7.0, Some(0)), Some(0));
        assert_eq!(heading_of(Vec2::new(1.0, 0.0), 5.0, Some(0)), None);
        // 30° off east is still east once east, 40° is northeast
        let at = |degrees: f32| Vec2::from_angle(degrees.to_radians());
        assert_eq!(heading_of(at(30.0), 40.0, Some(0)), Some(0));
        assert_eq!(heading_of(at(30.0), 40.0, None), Some(1));
        assert_eq!(heading_of(at(40.0), 40.0, Some(0)), Some(1));
        assert_eq!(heading_of(at(-30.0), 40.0, Some(0)), Some(0));
        assert!((heading_direction(2) - Vec2::Y).length() < 1e-6);
    }

    #[test]
    fn splitmix64_matches_the_reference_vector() {
        // first output of the reference splitmix64 generator seeded with 0
        assert_eq!(splitmix64(0), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn block_to_chunk_coord_handles_boundaries() {
        let cases = [
            (-33, -3),
            (-17, -2),
            (-16, -1),
            (-1, -1),
            (0, 0),
            (1, 0),
            (15, 0),
            (16, 1),
            (31, 1),
            (32, 2),
        ];
        for (block, chunk) in cases {
            assert_eq!(block_to_chunk_coord(block), chunk, "block {block}");
        }
    }

    #[test]
    fn to_local_pos_wraps_into_chunk_range() {
        let cases = [(-17, 15), (-16, 0), (-1, 15), (0, 0), (15, 15), (16, 0)];
        for (global, local) in cases {
            assert_eq!(
                to_local_pos(&IVec3::new(global, global, global)),
                IVec3::splat(local),
                "global {global}"
            );
        }
    }

    #[test]
    fn to_global_pos_combines_chunk_and_local() {
        assert_eq!(
            to_global_pos(&IVec3::new(0, 0, 0), &IVec3::new(3, 4, 5)),
            IVec3::new(3, 4, 5)
        );
        assert_eq!(
            to_global_pos(&IVec3::new(1, -1, 2), &IVec3::new(0, 15, 7)),
            IVec3::new(16, -1, 39)
        );
        assert_eq!(
            to_global_pos(&IVec3::new(-2, -1, -1), &IVec3::new(15, 0, 15)),
            IVec3::new(-17, -16, -1)
        );
    }

    #[test]
    fn global_block_to_chunk_pos_per_axis() {
        assert_eq!(
            global_block_to_chunk_pos(&IVec3::new(-17, 0, 16)),
            IVec3::new(-2, 0, 1)
        );
        assert_eq!(
            global_block_to_chunk_pos(&IVec3::new(15, -1, -16)),
            IVec3::new(0, -1, -1)
        );
    }

    #[test]
    fn a_render_distance_reaches_as_far_along_x_and_z_but_at_most_8_along_y() {
        for distance in [1, 3, 8, 12] {
            let offsets = render_distance_offsets(distance);
            let vertical = distance.min(8);
            let side = 2 * distance + 1;
            assert_eq!(offsets.len() as i32, side * side * (2 * vertical + 1));
            assert!(offsets
                .iter()
                .all(|&c| within_render_distance(c, IVec3::ZERO, distance)));
            assert!(offsets.contains(&IVec3::new(distance, vertical, -distance)));
            assert!(!within_render_distance(
                IVec3::new(0, vertical + 1, 0),
                IVec3::ZERO,
                distance
            ));
            assert!(!within_render_distance(
                IVec3::new(distance + 1, 0, 0),
                IVec3::ZERO,
                distance
            ));
            assert!(offsets
                .windows(2)
                .all(|pair| pair[0].length_squared() <= pair[1].length_squared()));
        }
        assert_eq!(render_distance_offsets(2)[0], IVec3::ZERO);
    }

    #[test]
    fn chunk_distance_is_the_largest_gap_along_an_axis() {
        assert_eq!(chunk_distance(IVec3::ZERO, IVec3::ZERO), 0);
        assert_eq!(chunk_distance(IVec3::ZERO, IVec3::new(-3, 0, 0)), 3);
        assert_eq!(chunk_distance(IVec3::ZERO, IVec3::new(0, 2, 0)), 2);
        assert_eq!(chunk_distance(IVec3::new(1, 1, 1), IVec3::new(-1, 3, 0)), 2);
        assert_eq!(
            chunk_distance(IVec3::new(5, -2, 4), IVec3::new(4, -1, 3)),
            1
        );
    }

    #[test]
    fn global_local_round_trip() {
        for x in (-40..=40).step_by(3) {
            for y in (-40..=40).step_by(7) {
                for z in (-40..=40).step_by(5) {
                    let p = IVec3::new(x, y, z);
                    let chunk = global_block_to_chunk_pos(&p);
                    let local = to_local_pos(&p);
                    assert!(
                        local.cmpge(IVec3::ZERO).all()
                            && local.cmplt(IVec3::splat(CHUNK_SIZE)).all()
                    );
                    assert_eq!(to_global_pos(&chunk, &local), p);
                }
            }
        }
    }

    #[test]
    fn world_position_to_chunk_position_positive_and_integer() {
        assert_eq!(
            world_position_to_chunk_position(Vec3::new(0.0, 0.0, 0.0)),
            IVec3::ZERO
        );
        assert_eq!(
            world_position_to_chunk_position(Vec3::new(15.9, 16.0, 31.5)),
            IVec3::new(0, 1, 1)
        );
        assert_eq!(
            world_position_to_chunk_position(Vec3::new(-16.0, -17.0, -1.0)),
            IVec3::new(-1, -2, -1)
        );
    }

    #[test]
    fn world_position_to_chunk_position_negative_fractions() {
        assert_eq!(
            world_position_to_chunk_position(Vec3::new(-0.5, -0.5, -0.5)),
            IVec3::splat(-1)
        );
        assert_eq!(
            world_position_to_chunk_position(Vec3::new(-16.5, -15.5, -0.1)),
            IVec3::new(-2, -1, -1)
        );
    }
}
