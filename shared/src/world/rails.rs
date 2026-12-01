//! The rails and the minecarts that roll on them.
//!
//! A rail is a block of the signal (`SignalKind::Rail`), so that it falls with the block it lies
//! on and a powered rail follows the power it receives; its shape is in the low bits of its
//! `BlockData::level` (`RailShape`), and a powered rail that receives the signal has
//! `POWERED` set too. The shape is chosen when the rail is placed (`place_rail`): it joins the
//! rails beside it that still have a free end, climbs to a rail a block up, and turns the
//! neighbours it joins toward itself. A powered rail is never curved.
//!
//! A minecart follows the rails (`roll`): each rail is a segment between the middles of the two
//! edges of its cell it joins, raised by a block at the high end of a slope; a curve is the
//! diagonal between its two edges. A minecart keeps its speed from one rail to the next, gathers
//! speed down a slope and loses it up one, is sped up by a powered rail that receives the signal
//! and braked by one that does not, and slows down by itself. Off the rails it falls and slides
//! to a stop (`slide`). The server moves the minecarts (`server::mob::minecart`).

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};

use super::signal::power_at;
use super::{BlockData, BlockDirection, BlockHitbox, BlockId, ChunkMap, SignalKind};

/// The bits of the level of a rail that hold its shape.
pub const SHAPE: u8 = 15;
/// The bit of the level of a powered rail that receives the signal.
pub const POWERED: u8 = 16;
/// How far along a line of powered rails the signal one receives reaches.
pub const POWER_REACH: usize = 8;

/// The fastest a minecart goes, in blocks/s.
pub const MAX_SPEED: f32 = 8.0;
/// How fast a minecart gathers speed down a slope, in blocks/s².
pub const SLOPE_PULL: f32 = 5.0;
/// How fast a powered rail that receives the signal speeds a minecart up, in blocks/s², and
/// the speed it starts one at that stands against a block.
pub const BOOST: f32 = 14.0;
pub const KICK: f32 = 2.0;
/// How fast a powered rail without the signal brakes a minecart, in blocks/s².
pub const BRAKE: f32 = 24.0;
/// The part of its speed a minecart loses each second, rolling by itself.
pub const FRICTION: f32 = 0.35;
/// Below this speed a minecart stops, in blocks/s.
pub const REST_SPEED: f32 = 0.05;
/// How fast a minecart off the rails stops sliding on the ground, in blocks/s².
pub const GROUND_FRICTION: f32 = 12.0;
/// The speed a furnace minecart pushes itself to, in blocks/s, and how fast it gets there.
pub const FURNACE_SPEED: f32 = 4.0;
pub const FURNACE_PULL: f32 = 6.0;
/// The ticks a furnace minecart runs for each tick a fuel burns in a furnace, and the most
/// it holds.
pub const FURNACE_FUEL_FACTOR: u32 = 2;
pub const MAX_FURNACE_FUEL: u32 = 32_000;
/// How fast a rider pushes its minecart the way it looks with the forward key, in blocks/s²,
/// and up to which speed.
pub const RIDER_PUSH: f32 = 3.0;
pub const RIDER_PUSH_SPEED: f32 = 4.0;
/// How fast a player walking into a minecart pushes it, in blocks/s², and up to which speed.
pub const WALK_PUSH: f32 = 10.0;
pub const WALK_PUSH_SPEED: f32 = 3.0;
const GRAVITY: f32 = crate::players::constants::GRAVITY;
/// How high above a rail a minecart off the rails is caught by it again, in blocks.
const CATCH_HEIGHT: f32 = 0.4;
/// Room left between a minecart and a block it lands on.
const CONTACT_GAP: f32 = 1e-3;
/// Longest move tested at once off the rails, in blocks.
const MAX_STEP: f32 = 0.4;

/// The shape of a rail, in the low bits of its level. North is -Z, east +X.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RailShape {
    NorthSouth,
    EastWest,
    /// Straight, its end toward the side named a block higher.
    AscendingEast,
    AscendingWest,
    AscendingNorth,
    AscendingSouth,
    /// Curved, joining the two sides named.
    SouthEast,
    SouthWest,
    NorthWest,
    NorthEast,
}

const NORTH: IVec3 = IVec3::NEG_Z;
const SOUTH: IVec3 = IVec3::Z;
const EAST: IVec3 = IVec3::X;
const WEST: IVec3 = IVec3::NEG_X;

/// One end of a rail: the horizontal side of its cell it reaches, and how high it is there, 0
/// or 1 block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End {
    pub side: IVec3,
    pub rise: i32,
}

impl RailShape {
    pub const ALL: [RailShape; 10] = [
        RailShape::NorthSouth,
        RailShape::EastWest,
        RailShape::AscendingEast,
        RailShape::AscendingWest,
        RailShape::AscendingNorth,
        RailShape::AscendingSouth,
        RailShape::SouthEast,
        RailShape::SouthWest,
        RailShape::NorthWest,
        RailShape::NorthEast,
    ];

    /// The shape a level holds; a level of no shape is a rail from north to south.
    pub fn of_level(level: u8) -> Self {
        Self::ALL
            .get(usize::from(level & SHAPE))
            .copied()
            .unwrap_or(RailShape::NorthSouth)
    }

    /// The bits of the level of this shape.
    pub fn level(self) -> u8 {
        self as u8
    }

    /// The two ends of a rail of this shape.
    pub fn ends(self) -> [End; 2] {
        let flat = |side| End { side, rise: 0 };
        let high = |side| End { side, rise: 1 };
        match self {
            RailShape::NorthSouth => [flat(NORTH), flat(SOUTH)],
            RailShape::EastWest => [flat(WEST), flat(EAST)],
            RailShape::AscendingEast => [flat(WEST), high(EAST)],
            RailShape::AscendingWest => [flat(EAST), high(WEST)],
            RailShape::AscendingNorth => [flat(SOUTH), high(NORTH)],
            RailShape::AscendingSouth => [flat(NORTH), high(SOUTH)],
            RailShape::SouthEast => [flat(SOUTH), flat(EAST)],
            RailShape::SouthWest => [flat(SOUTH), flat(WEST)],
            RailShape::NorthWest => [flat(NORTH), flat(WEST)],
            RailShape::NorthEast => [flat(NORTH), flat(EAST)],
        }
    }

    /// Whether it slopes.
    pub fn is_ascending(self) -> bool {
        self.ends().iter().any(|end| end.rise > 0)
    }

    /// Whether it turns.
    pub fn is_curve(self) -> bool {
        let [a, b] = self.ends();
        a.side != -b.side
    }

    /// The side its high end is toward, for a slope.
    pub fn rises_toward(self) -> Option<IVec3> {
        self.ends()
            .into_iter()
            .find(|end| end.rise > 0)
            .map(|end| end.side)
    }

    /// The shape that joins the sides `a` and `b`, a slope rising toward `rise` if it is one of
    /// them and they are opposite. `None` for a side twice.
    pub fn joining(a: IVec3, b: IVec3, rise: Option<IVec3>) -> Option<Self> {
        if a == b {
            return None;
        }
        if a == -b {
            let rising = rise.filter(|&side| side == a || side == b);
            return Some(match rising {
                Some(EAST) => RailShape::AscendingEast,
                Some(WEST) => RailShape::AscendingWest,
                Some(NORTH) => RailShape::AscendingNorth,
                Some(SOUTH) => RailShape::AscendingSouth,
                _ if a.x != 0 => RailShape::EastWest,
                _ => RailShape::NorthSouth,
            });
        }
        let has = |side| a == side || b == side;
        Some(match (has(NORTH), has(EAST)) {
            (false, true) => RailShape::SouthEast,
            (false, false) => RailShape::SouthWest,
            (true, false) => RailShape::NorthWest,
            (true, true) => RailShape::NorthEast,
        })
    }

    /// A straight rail along `side`, rising toward `rise` if that is `side` or its opposite.
    pub fn straight(side: IVec3, rise: Option<IVec3>) -> Self {
        Self::joining(side, -side, rise).expect("two opposite sides")
    }
}

/// Whether `block` is a rail, powered or not.
pub fn is_rail(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| matches!(block.id, BlockId::Rail | BlockId::PoweredRail))
}

/// The shape of the rail `block`.
pub fn shape(block: &BlockData) -> RailShape {
    RailShape::of_level(block.level)
}

/// The rail at `pos`, if there is one.
fn rail_at(world: &ChunkMap, pos: IVec3) -> Option<BlockData> {
    world.get_block(pos).copied().filter(|b| is_rail(Some(b)))
}

/// The cell of the rail that the end `end` of the rail at `pos` leads to, if a rail there leads
/// back to it: beside it, a block higher beyond a high end, or a block lower beyond a low end
/// where a slope comes down to it.
pub fn next_rail(world: &ChunkMap, pos: IVec3, end: End) -> Option<IVec3> {
    let beyond = pos + end.side + IVec3::Y * end.rise;
    [beyond, beyond - IVec3::Y]
        .into_iter()
        .find(|&at| rail_at(world, at).is_some_and(|rail| leads_to(&rail, at, pos)))
}

/// Whether the rail `rail` at `at` has an end that leads to the cell `pos`.
fn leads_to(rail: &BlockData, at: IVec3, pos: IVec3) -> bool {
    shape(rail).ends().into_iter().any(|end| {
        let beyond = at + end.side + IVec3::Y * end.rise;
        beyond == pos || beyond - IVec3::Y == pos
    })
}

/// The rails the rail at `pos` is joined to, by its ends.
fn joined_ends(world: &ChunkMap, pos: IVec3, rail: &BlockData) -> Vec<End> {
    shape(rail)
        .ends()
        .into_iter()
        .filter(|&end| next_rail(world, pos, end).is_some())
        .collect()
}

/// A rail beside `pos` toward the horizontal `side`: its cell and how much higher it is, at the
/// same height first, then a block up, then a block down.
fn rail_beside(world: &ChunkMap, pos: IVec3, side: IVec3) -> Option<(IVec3, i32)> {
    [0, 1, -1].into_iter().find_map(|dy| {
        let at = pos + side + IVec3::Y * dy;
        rail_at(world, at).map(|_| (at, dy))
    })
}

/// Places a rail of `id` at `pos`, laid along `facing` when no rail beside it gives it a way:
/// it joins at most two rails beside it that lead to it or have a free end, turns those toward
/// itself, and climbs toward one a block up. Returns its level; the neighbours are changed in
/// `world`.
pub fn place_rail(world: &mut ChunkMap, pos: IVec3, id: BlockId, facing: IVec3) -> u8 {
    let curves = id == BlockId::Rail;
    // The rails beside that may join it, in the order north, south, west, east
    let mut joins: Vec<(IVec3, IVec3, i32)> = Vec::new();
    for side in [NORTH, SOUTH, WEST, EAST] {
        let Some((at, dy)) = rail_beside(world, pos, side) else {
            continue;
        };
        let rail = rail_at(world, at).expect("a rail beside");
        let toward_it = leads_to(&rail, at, pos);
        // a rail joined at both ends to others stays as it is
        let free = joined_ends(world, at, &rail).len() < 2;
        // a slope beside, which a rail joins only along it
        let along = shape(&rail)
            .rises_toward()
            .is_none_or(|rise| rise == side || rise == -side);
        if toward_it || (free && along) {
            joins.push((side, at, dy));
        }
    }
    let pick = |a: IVec3, b: IVec3| {
        let a = joins.iter().find(|j| j.0 == a).copied();
        let b = joins.iter().find(|j| j.0 == b).copied();
        a.zip(b)
    };
    let chosen: Vec<(IVec3, IVec3, i32)> =
        if let Some((a, b)) = pick(NORTH, SOUTH).or_else(|| pick(WEST, EAST)) {
            vec![a, b]
        } else if curves && joins.len() >= 2 {
            joins[..2].to_vec()
        } else if let Some(&first) = joins.first() {
            vec![first]
        } else {
            Vec::new()
        };
    let rise = chosen.iter().find(|j| j.2 > 0).map(|j| j.0);
    let own = match chosen.as_slice() {
        [a, b] => RailShape::joining(a.0, b.0, rise).expect("two sides"),
        [a] => RailShape::straight(a.0, rise),
        _ => {
            let side = if facing.x.abs() > facing.z.abs() {
                EAST
            } else {
                NORTH
            };
            RailShape::straight(side, None)
        }
    };
    world.set_block(
        pos,
        BlockData {
            level: own.level(),
            ..BlockData::new(id, BlockDirection::Front)
        },
    );
    // The neighbours joined turn toward it
    for (side, at, dy) in chosen {
        let Some(rail) = rail_at(world, at) else {
            continue;
        };
        if leads_to(&rail, at, pos) {
            continue;
        }
        let back = -side;
        // a rail a block lower climbs to it
        let rise = (dy < 0).then_some(back);
        let kept = joined_ends(world, at, &rail)
            .into_iter()
            .map(|end| end.side)
            .find(|&kept| kept != back);
        let turned = match kept {
            Some(kept) if kept == side => RailShape::straight(back, rise),
            Some(kept) if rail.id == BlockId::Rail && kept != -back => {
                RailShape::joining(kept, back, None).expect("two sides")
            }
            _ => RailShape::straight(back, rise),
        };
        let level = (rail.level & !SHAPE) | turned.level();
        world.set_block(at, BlockData { level, ..rail });
    }
    own.level()
}

/// Whether the powered rail at `pos` receives the signal: itself, or a powered rail it is
/// joined to along a straight line of them, within `POWER_REACH`.
pub fn rail_powered(world: &ChunkMap, pos: IVec3) -> bool {
    if power_at(world, pos) > 0 {
        return true;
    }
    let Some(rail) = rail_at(world, pos) else {
        return false;
    };
    shape(&rail).ends().into_iter().any(|end| {
        let (mut at, mut end) = (pos, end);
        for _ in 0..POWER_REACH {
            let Some(next) = next_rail(world, at, end) else {
                return false;
            };
            let Some(block) = rail_at(world, next).filter(|b| b.id == BlockId::PoweredRail) else {
                return false;
            };
            if power_at(world, next) > 0 {
                return true;
            }
            // on along the same way
            let onward = shape(&block)
                .ends()
                .into_iter()
                .find(|e| e.side == end.side);
            let Some(onward) = onward else {
                return false;
            };
            (at, end) = (next, onward);
        }
        false
    })
}

/// The level a powered rail at `pos` should have: its shape, and `POWERED` while it receives
/// the signal.
pub fn powered_level(world: &ChunkMap, pos: IVec3, block: &BlockData) -> u8 {
    let shape = block.level & SHAPE;
    if rail_powered(world, pos) {
        shape | POWERED
    } else {
        shape
    }
}

/// The two points of the rail at `cell` that a minecart's lowest point goes between: the
/// middles of the edges it joins, raised at the high end of a slope.
pub fn track(cell: IVec3, shape: RailShape) -> [Vec3; 2] {
    let centre = cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    shape
        .ends()
        .map(|end| centre + end.side.as_vec3() * 0.5 + Vec3::Y * end.rise as f32)
}

/// The cell of the rail a minecart whose lowest point is `foot` rolls on, if any: that of its
/// point, or the one below it, at the top of a slope.
pub fn rail_under(world: &ChunkMap, foot: Vec3) -> Option<IVec3> {
    let cell = (foot + Vec3::Y * 0.01).floor().as_ivec3();
    [cell, cell - IVec3::Y]
        .into_iter()
        .find(|&at| rail_at(world, at).is_some())
}

/// What moves a minecart beside the rails in a tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Drive {
    /// The horizontal way a furnace minecart with fuel pushes itself, else zero.
    pub engine: Vec3,
    /// The pull of its rider looking that way with the forward key, or of a player walking
    /// into it, in blocks/s², and up to which speed.
    pub push: Vec3,
    pub push_speed: f32,
}

/// Where a minecart is after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rolled {
    pub foot: Vec3,
    pub velocity: Vec3,
    /// The way its rail goes, along its motion, when on one.
    pub along: Option<Vec3>,
    pub on_ground: bool,
}

/// One tick of `delta` seconds of a minecart whose lowest point is `foot` and box of half size
/// `half`, going at `velocity`: along its rails, or off them.
pub fn roll(
    world: &ChunkMap,
    foot: Vec3,
    half: Vec3,
    velocity: Vec3,
    drive: Drive,
    delta: f32,
) -> Rolled {
    let Some(cell) = rail_under(world, foot) else {
        return slide(world, foot, half, velocity, drive, delta);
    };
    let rail = rail_at(world, cell).expect("a rail under it");
    let [a, b] = track(cell, shape(&rail));
    let length = a.distance(b);
    let dir = (b - a) / length;
    // Where it is along its rail, from `a`
    let mut t = (foot - a).dot(dir).clamp(0.0, length);
    let caught_from_air = (foot.y - (a + dir * t).y) > 0.05;
    let mut speed = velocity.dot(dir);
    // A minecart that rolled onto this rail keeps its speed along it
    let flat_velocity = velocity.length();
    if !caught_from_air && flat_velocity > 0.0 && speed.abs() > 0.3 * flat_velocity {
        speed = speed.signum() * flat_velocity;
    }

    // What speeds it up and slows it down
    speed += -SLOPE_PULL * dir.y * std::f32::consts::SQRT_2 * delta;
    if drive.engine != Vec3::ZERO {
        let way = drive.engine.dot(dir).signum();
        if way * speed < FURNACE_SPEED {
            speed += way * FURNACE_PULL * delta;
        }
    }
    let pull = drive.push.dot(dir);
    if pull != 0.0 && (speed * pull.signum()) < drive.push_speed {
        speed += pull * delta;
    }
    if rail.id == BlockId::PoweredRail {
        if rail.level & POWERED != 0 {
            if speed.abs() > REST_SPEED {
                speed += speed.signum() * BOOST * delta;
            } else if let Some(away) = kick(world, cell, &rail) {
                speed = KICK * away.dot(dir).signum();
            }
        } else {
            let braked = (speed.abs() - BRAKE * delta).max(0.0);
            speed = speed.signum() * braked;
        }
    }
    speed *= 1.0 - FRICTION * delta;
    speed = speed.clamp(-MAX_SPEED, MAX_SPEED);
    if speed.abs() < REST_SPEED && dir.y == 0.0 && drive == Drive::default() {
        speed = 0.0;
    }

    // Along the rails, from one to the next
    let (mut cell, mut a, mut dir, mut length) = (cell, a, dir, length);
    let mut left = speed * delta;
    for _ in 0..8 {
        let to = t + left;
        if (0.0..=length).contains(&to) {
            let foot = a + dir * to;
            let along = dir * speed.signum();
            return Rolled {
                foot,
                velocity: along * speed.abs(),
                along: Some(along),
                on_ground: true,
            };
        }
        let forward = to > length;
        let rail = rail_at(world, cell).expect("on a rail");
        let ends = shape(&rail).ends();
        let [end_a, end_b] = track(cell, shape(&rail));
        let (end, joint) = if forward {
            (ends[1], end_b)
        } else {
            (ends[0], end_a)
        };
        let over = if forward { to - length } else { -to };
        let Some(next) = next_rail(world, cell, end) else {
            // Off the end of the rails, on its way
            let out = dir * if forward { 1.0 } else { -1.0 };
            let foot = joint + out * over.min(0.5);
            return Rolled {
                foot,
                velocity: out * speed.abs(),
                along: None,
                on_ground: false,
            };
        };
        let next_rail = rail_at(world, next).expect("a rail next");
        let [na, nb] = track(next, shape(&next_rail));
        // its end at the joint is where it starts from
        let (from, to_end) = if na.distance(joint) <= nb.distance(joint) {
            (na, nb)
        } else {
            (nb, na)
        };
        cell = next;
        a = from;
        length = from.distance(to_end);
        dir = (to_end - from) / length;
        t = 0.0;
        left = over;
        // the speed now goes along the new rail, forward
        speed = speed.abs();
    }
    let along = dir * speed.signum();
    Rolled {
        foot: a + dir * t.clamp(0.0, length),
        velocity: along * speed.abs(),
        along: Some(along),
        on_ground: true,
    }
}

/// The way a powered rail at `cell` starts a minecart standing on it: away from a whole block
/// at one of its ends.
fn kick(world: &ChunkMap, cell: IVec3, rail: &BlockData) -> Option<Vec3> {
    let ends = shape(rail).ends();
    ends.into_iter().find_map(|end| {
        let block = world.get_block(cell + end.side + IVec3::Y * end.rise)?;
        matches!(block.get_hitbox(), BlockHitbox::FullBlock).then(|| -end.side.as_vec3())
    })
}

/// A tick of a minecart off the rails: it falls, slides to a stop on the ground, and is caught
/// by a rail it comes down on.
fn slide(
    world: &ChunkMap,
    foot: Vec3,
    half: Vec3,
    velocity: Vec3,
    drive: Drive,
    delta: f32,
) -> Rolled {
    let mut centre = foot + Vec3::Y * half.y;
    let mut velocity = velocity;
    velocity.y += GRAVITY * delta;
    velocity.y = velocity
        .y
        .max(-crate::players::constants::TERMINAL_VELOCITY);
    let blocked = |centre: Vec3| world.check_collision_box(&Aabb3d::new(centre, half));
    let mut on_ground = false;
    // Down first
    let fall = velocity.y * delta;
    let steps = (fall.abs() / MAX_STEP).ceil().max(1.0);
    for _ in 0..steps as u32 {
        let moved = centre + Vec3::Y * (fall / steps);
        // a rail it comes down on catches it
        let low = moved - Vec3::Y * half.y;
        if let Some(cell) = rail_under(world, low) {
            let rail = rail_at(world, cell).expect("a rail");
            let [a, b] = track(cell, shape(&rail));
            let dir = (b - a).normalize();
            let t = (low - a).dot(dir).clamp(0.0, a.distance(b));
            let on = a + dir * t;
            if low.y <= on.y + CATCH_HEIGHT && centre.y - half.y >= on.y - CATCH_HEIGHT {
                return Rolled {
                    foot: on,
                    velocity: velocity.with_y(0.0),
                    along: Some(dir),
                    on_ground: true,
                };
            }
        }
        if blocked(moved) {
            if fall < 0.0 {
                let floor = (moved.y - half.y).floor() + 1.0 + half.y + CONTACT_GAP;
                if floor <= centre.y && !blocked(centre.with_y(floor)) {
                    centre.y = floor;
                }
                on_ground = true;
            }
            velocity.y = 0.0;
            break;
        }
        centre = moved;
    }
    // Then along the ground, slowing down
    if on_ground {
        let flat = velocity.with_y(0.0);
        let slowed = (flat.length() - GROUND_FRICTION * delta).max(0.0);
        velocity = flat.normalize_or_zero() * slowed;
    }
    if drive.push != Vec3::ZERO && velocity.with_y(0.0).length() < drive.push_speed {
        velocity += drive.push.with_y(0.0) * delta;
    }
    for axis in [Vec3::X, Vec3::Z] {
        let along = velocity.dot(axis) * delta;
        if along == 0.0 {
            continue;
        }
        let steps = (along.abs() / MAX_STEP).ceil();
        for _ in 0..steps as u32 {
            let moved = centre + axis * (along / steps);
            if blocked(moved) {
                velocity *= Vec3::ONE - axis;
                break;
            }
            centre = moved;
        }
    }
    Rolled {
        foot: centre - Vec3::Y * half.y,
        velocity,
        along: None,
        on_ground,
    }
}

impl SignalKind {
    /// Whether it is a rail, powered or not.
    pub fn is_rail(self) -> bool {
        matches!(self, SignalKind::Rail { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A world of stone under y = 0.
    fn world() -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-32), IVec3::splat(31));
        world.fill_box(
            IVec3::new(-32, -8, -32),
            IVec3::new(31, -1, 31),
            BlockId::Stone,
        );
        world
    }

    fn lay(world: &mut ChunkMap, cells: &[IVec3], id: BlockId) {
        for &cell in cells {
            place_rail(world, cell, id, NORTH);
        }
    }

    fn shape_at(world: &ChunkMap, pos: IVec3) -> RailShape {
        shape(world.get_block(pos).unwrap())
    }

    #[test]
    fn every_shape_gives_back_its_level_and_its_ends_join_it_again() {
        for shape in RailShape::ALL {
            assert_eq!(RailShape::of_level(shape.level()), shape);
            let [a, b] = shape.ends();
            assert_eq!(
                RailShape::joining(a.side, b.side, shape.rises_toward()),
                Some(shape)
            );
        }
    }

    #[test]
    fn rails_laid_in_a_line_join_and_turn_a_corner_and_climb_a_block() {
        let mut world = world();
        let line: Vec<IVec3> = (0..4).map(|x| IVec3::new(x, 0, 0)).collect();
        lay(&mut world, &line, BlockId::Rail);
        for &cell in &line {
            assert_eq!(shape_at(&world, cell), RailShape::EastWest, "{cell}");
        }
        // a rail to the south of the last one makes it a curve
        lay(&mut world, &[IVec3::new(3, 0, 1)], BlockId::Rail);
        assert_eq!(shape_at(&world, IVec3::new(3, 0, 0)), RailShape::SouthWest);
        assert_eq!(shape_at(&world, IVec3::new(3, 0, 1)), RailShape::NorthSouth);
        // a block and a rail on it, a block up to the west: the first rail climbs to it
        world.set_block(
            IVec3::new(-1, 0, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        lay(&mut world, &[IVec3::new(-1, 1, 0)], BlockId::Rail);
        assert_eq!(
            shape_at(&world, IVec3::new(0, 0, 0)),
            RailShape::AscendingWest
        );
        assert_eq!(shape_at(&world, IVec3::new(-1, 1, 0)), RailShape::EastWest);
        assert_eq!(
            next_rail(
                &world,
                IVec3::new(0, 0, 0),
                RailShape::AscendingWest.ends()[1]
            ),
            Some(IVec3::new(-1, 1, 0))
        );
    }

    #[test]
    fn a_powered_rail_is_never_curved() {
        let mut world = world();
        lay(
            &mut world,
            &[IVec3::ZERO, IVec3::new(1, 0, 1)],
            BlockId::Rail,
        );
        lay(&mut world, &[IVec3::new(1, 0, 0)], BlockId::PoweredRail);
        assert!(!shape_at(&world, IVec3::new(1, 0, 0)).is_curve());
    }

    /// Rolls a minecart from the middle of `start` at `speed` along +X for `ticks`, and returns
    /// where its lowest point ends.
    fn run(world: &ChunkMap, start: IVec3, velocity: Vec3, ticks: u32) -> Rolled {
        let half = Vec3::new(0.49, 0.35, 0.49);
        let mut rolled = Rolled {
            foot: start.as_vec3() + Vec3::new(0.5, 0.0, 0.5),
            velocity,
            along: None,
            on_ground: true,
        };
        for _ in 0..ticks {
            rolled = roll(
                world,
                rolled.foot,
                half,
                rolled.velocity,
                Drive::default(),
                0.05,
            );
        }
        rolled
    }

    #[test]
    fn a_minecart_follows_a_curve_and_slows_down_by_itself() {
        let mut world = world();
        let mut cells: Vec<IVec3> = (0..10).map(|x| IVec3::new(x, 0, 0)).collect();
        cells.extend((1..10).map(|z| IVec3::new(9, 0, z)));
        lay(&mut world, &cells, BlockId::Rail);
        let rolled = run(&world, IVec3::ZERO, Vec3::X * 6.0, 80);
        // round the corner, toward +Z
        assert!(rolled.foot.z > 2.0, "{:?}", rolled.foot);
        assert!((rolled.foot.x - 9.5).abs() < 0.01, "{:?}", rolled.foot);
        assert!(rolled.velocity.length() < 6.0);
    }

    #[test]
    fn a_minecart_rolls_down_a_slope_and_off_the_end_of_the_rails() {
        let mut world = world();
        // stairs of stone going down to +X, a rail on each step
        for x in 0..4 {
            world.fill_box(
                IVec3::new(x, 0, -1),
                IVec3::new(x, 3 - x, 1),
                BlockId::Stone,
            );
        }
        let cells: Vec<IVec3> = (0..14).map(|x| IVec3::new(x, (4 - x).max(0), 0)).collect();
        lay(&mut world, &cells, BlockId::Rail);
        assert_eq!(
            shape_at(&world, IVec3::new(1, 3, 0)),
            RailShape::AscendingWest
        );
        let rolled = run(&world, IVec3::new(0, 4, 0), Vec3::X * 0.5, 60);
        assert!(rolled.foot.x > 6.0, "{:?}", rolled.foot);
        assert!(rolled.velocity.x > 2.0, "{:?}", rolled.velocity);
        // and off the end of the rails, it slides to a stop
        let stopped = run(&world, IVec3::new(0, 4, 0), Vec3::X * 0.5, 200);
        assert!(stopped.foot.x > 14.0, "{:?}", stopped.foot);
        assert_eq!(stopped.velocity.with_y(0.0), Vec3::ZERO);
    }

    #[test]
    fn a_powered_rail_speeds_up_with_the_signal_and_brakes_without() {
        let mut world = world();
        let cells: Vec<IVec3> = (0..20).map(|x| IVec3::new(x, 0, 0)).collect();
        lay(&mut world, &cells, BlockId::PoweredRail);
        let set_power = |world: &mut ChunkMap, on: bool| {
            for &cell in &cells {
                let block = *world.get_block(cell).unwrap();
                let level = if on {
                    block.level | POWERED
                } else {
                    block.level & !POWERED
                };
                world.set_block(cell, BlockData { level, ..block });
            }
        };
        set_power(&mut world, true);
        let fast = run(&world, IVec3::ZERO, Vec3::X * 1.0, 10);
        assert!(fast.velocity.x > 5.0, "{:?}", fast.velocity);
        set_power(&mut world, false);
        let braked = run(&world, IVec3::ZERO, Vec3::X * 6.0, 10);
        assert_eq!(braked.velocity, Vec3::ZERO);
    }

    #[test]
    fn a_powered_rail_receives_the_signal_along_a_line_of_them() {
        let mut world = world();
        let cells: Vec<IVec3> = (0..12).map(|x| IVec3::new(x, 0, 0)).collect();
        lay(&mut world, &cells, BlockId::PoweredRail);
        // a lever on, beside the first
        world.set_block(
            IVec3::new(0, 0, 1),
            BlockData {
                level: super::super::signal::state::ON,
                ..BlockData::new(BlockId::Lever, BlockDirection::Front)
            },
        );
        assert!(rail_powered(&world, IVec3::ZERO));
        assert!(rail_powered(&world, IVec3::new(POWER_REACH as i32, 0, 0)));
        assert!(!rail_powered(
            &world,
            IVec3::new(POWER_REACH as i32 + 1, 0, 0)
        ));
    }
}
