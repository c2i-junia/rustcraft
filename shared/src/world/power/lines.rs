//! The overhead lines of electricity (`docs/rfcs/electricity.md`, "Carrying"): a line strung
//! between two power poles (`BlockId::PowerPole`) by a wire spool used on one then on the other
//! (`players::blocks`), within `LINE_REACH` of each other and in sight, at most
//! `MAX_LINES_PER_POLE` on a pole. A line conducts as a face would: the networks flood across it
//! (`net`). The world holds them as it holds the ziplines (`ChunkMap::power_lines`): whole,
//! whatever chunks are loaded.
//!
//! And the lines of sight between electrical blocks: what a line or an arc of a Tesla coil may
//! cross (`clear_path`).

use std::collections::HashMap;

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};
use serde::{Deserialize, Serialize};

use crate::world::{BlockId, ChunkMap};

/// The longest a line may be, from the tie of a pole to that of the other, in blocks.
pub const LINE_REACH: f32 = 32.0;
/// The most lines a pole holds.
pub const MAX_LINES_PER_POLE: usize = 4;
/// How high on its pole, from the bottom of its cell, a line is tied: on the post, under the
/// crossarm whose insulators hang there.
pub const LINE_TIE_HEIGHT: f32 = 10.0 / 16.0;

/// How far a sight moves at each step, as a zipline's (`zipline::in_sight`).
const SIGHT_STEP: f32 = 0.1;

/// Where a line is tied on the pole at `pole`.
pub fn tie_point(pole: IVec3) -> Vec3 {
    pole.as_vec3() + Vec3::new(0.5, LINE_TIE_HEIGHT, 0.5)
}

/// An overhead line between the power poles `a` and `b`, `a` the lower of the two by (x, y, z),
/// so that a line has one way of being written.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PowerLine {
    pub a: IVec3,
    pub b: IVec3,
}

impl PowerLine {
    /// The line between the poles at `p` and `q`, in either order.
    pub fn new(p: IVec3, q: IVec3) -> Self {
        if p.to_array() <= q.to_array() {
            Self { a: p, b: q }
        } else {
            Self { a: q, b: p }
        }
    }

    /// Where the line is tied on the pole `a`, and on `b`.
    pub fn ends(&self) -> (Vec3, Vec3) {
        (tie_point(self.a), tie_point(self.b))
    }

    /// The length of the line, from tie to tie.
    pub fn length(&self) -> f32 {
        let (a, b) = self.ends();
        a.distance(b)
    }

    /// Whether the line is tied to the pole at `pole`.
    pub fn has_pole(&self, pole: IVec3) -> bool {
        self.a == pole || self.b == pole
    }

    fn key(&self) -> ([i32; 3], [i32; 3]) {
        (self.a.to_array(), self.b.to_array())
    }
}

/// The overhead lines of a world, ordered by their poles; whether they changed since the server
/// last told the clients (`take_changed`); and a count of their changes (`version`), by which
/// the networks know to flood again across the lines strung or cut.
#[derive(Default, Clone, Debug)]
pub struct PowerLines {
    lines: Vec<PowerLine>,
    /// The other end of each line of each pole, in the order of the lines.
    by_pole: HashMap<IVec3, Vec<IVec3>>,
    changed: bool,
    version: u64,
}

impl PowerLines {
    pub fn iter(&self) -> impl Iterator<Item = &PowerLine> {
        self.lines.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn contains(&self, line: &PowerLine) -> bool {
        self.position(line).is_ok()
    }

    fn position(&self, line: &PowerLine) -> Result<usize, usize> {
        self.lines.binary_search_by_key(&line.key(), PowerLine::key)
    }

    /// The poles the lines of the pole at `pole` lead to.
    pub fn of_pole(&self, pole: IVec3) -> impl Iterator<Item = IVec3> + '_ {
        self.by_pole.get(&pole).into_iter().flatten().copied()
    }

    /// How many times they changed: a line strung or cut, or all of them told again.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Strings `line`; false if it already was.
    pub fn insert(&mut self, line: PowerLine) -> bool {
        match self.position(&line) {
            Ok(_) => false,
            Err(index) => {
                self.lines.insert(index, line);
                self.changed();
                true
            }
        }
    }

    /// Takes `line` down; false if it was not strung.
    pub fn remove(&mut self, line: &PowerLine) -> bool {
        match self.position(line) {
            Ok(index) => {
                self.lines.remove(index);
                self.changed();
                true
            }
            Err(_) => false,
        }
    }

    /// Takes away the lines tied to the pole at `pole`, and returns them.
    pub fn remove_pole(&mut self, pole: IVec3) -> Vec<PowerLine> {
        let (gone, kept): (Vec<PowerLine>, Vec<PowerLine>) =
            self.lines.iter().partition(|line| line.has_pole(pole));
        if !gone.is_empty() {
            self.lines = kept;
            self.changed();
        }
        gone
    }

    /// The lines become `lines`, as the server loads them or tells a client.
    pub fn replace(&mut self, lines: Vec<PowerLine>) {
        self.lines = lines;
        self.lines.sort_by_key(PowerLine::key);
        self.lines.dedup();
        self.changed();
    }

    /// Whether they changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Has them told again, to correct a client's prediction: no line changed.
    pub fn touch(&mut self) {
        self.changed = true;
    }

    /// After a change: the index of the poles made again, and the change counted.
    fn changed(&mut self) {
        self.by_pole.clear();
        for line in &self.lines {
            self.by_pole.entry(line.a).or_default().push(line.b);
            self.by_pole.entry(line.b).or_default().push(line.a);
        }
        self.changed = true;
        self.version = self.version.wrapping_add(1);
    }
}

/// Why a line cannot be strung between two poles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineRefusal {
    /// One of the two blocks is no power pole.
    NotAPole,
    /// The two poles are one, or touch by a face, through which they conduct already.
    TooNear,
    /// Further apart than `LINE_REACH`.
    TooFar,
    /// One of the two holds `MAX_LINES_PER_POLE` lines already.
    PoleFull,
    /// A block stands between their ties.
    NotInSight,
}

/// The line a wire spool may act on between the poles at `from` and `to`: both power poles,
/// apart but `LINE_REACH` at most, in sight of each other, each with room for a line. A line
/// already strung between them is not refused: the spool takes it down.
pub fn may_link(world: &ChunkMap, from: IVec3, to: IVec3) -> Result<PowerLine, LineRefusal> {
    let is_pole = |cell| world.get_block(cell).map(|b| b.id) == Some(BlockId::PowerPole);
    if !is_pole(from) || !is_pole(to) {
        return Err(LineRefusal::NotAPole);
    }
    if (to - from).abs().element_sum() <= 1 {
        return Err(LineRefusal::TooNear);
    }
    let line = PowerLine::new(from, to);
    let lines = world.power_lines();
    if lines.contains(&line) {
        return Ok(line);
    }
    if line.length() > LINE_REACH {
        return Err(LineRefusal::TooFar);
    }
    if [from, to]
        .into_iter()
        .any(|pole| lines.of_pole(pole).count() >= MAX_LINES_PER_POLE)
    {
        return Err(LineRefusal::PoleFull);
    }
    let (a, b) = line.ends();
    if !clear_path(world, a, b, |cell| cell == from || cell == to) {
        return Err(LineRefusal::NotInSight);
    }
    Ok(line)
}

/// Whether nothing a player cannot walk through stands on the straight line from `from` to
/// `to`, but the cells `except` passes over: a zipline's sight (`zipline::in_sight`), between
/// any two points.
pub fn clear_path(world: &ChunkMap, from: Vec3, to: Vec3, except: impl Fn(IVec3) -> bool) -> bool {
    let steps = (from.distance(to) / SIGHT_STEP).ceil().max(1.0) as u32;
    (0..=steps).all(|step| {
        let point = from.lerp(to, step as f32 / steps as f32);
        let probe = Aabb3d::new(point, Vec3::splat(SIGHT_STEP / 2.0));
        !world.check_collision_box_except(&probe, &except)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection, BlockId};

    #[test]
    fn a_path_is_clear_over_air_and_cut_by_a_wall_but_not_by_a_cell_let_through() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        let (from, to) = (Vec3::new(0.5, 1.5, 0.5), Vec3::new(6.5, 1.5, 0.5));
        assert!(clear_path(&world, from, to, |_| false));
        let wall = IVec3::new(3, 1, 0);
        world.set_block(wall, BlockData::new(BlockId::Stone, BlockDirection::Front));
        assert!(!clear_path(&world, from, to, |_| false));
        assert!(clear_path(&world, from, to, |cell| cell == wall));
    }

    /// Stone ground under y = 0 over x in -8..64 and z in -8..=8, with a pole at each of
    /// `poles`.
    fn world_with_poles(poles: &[IVec3]) -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(79, 15, 15));
        world.fill_box(
            IVec3::new(-8, -1, -8),
            IVec3::new(63, -1, 8),
            BlockId::Stone,
        );
        for &pole in poles {
            put_pole(&mut world, pole);
        }
        world
    }

    fn put_pole(world: &mut ChunkMap, pole: IVec3) {
        world.set_block(
            pole,
            BlockData::new(BlockId::PowerPole, BlockDirection::Front),
        );
    }

    #[test]
    fn a_line_is_one_whichever_its_order_and_each_change_counts() {
        let (a, b, c) = (IVec3::ZERO, IVec3::new(10, 0, 0), IVec3::new(0, 0, 10));
        let mut lines = PowerLines::default();
        assert!(lines.insert(PowerLine::new(b, a)));
        assert!(!lines.insert(PowerLine::new(a, b)), "twice the same line");
        assert!(lines.insert(PowerLine::new(a, c)));
        let version = lines.version();
        assert!(lines.take_changed());
        assert_eq!(lines.of_pole(a).collect::<Vec<_>>().len(), 2);
        assert_eq!(lines.of_pole(b).collect::<Vec<_>>(), vec![a]);

        // telling them again changes no line
        lines.touch();
        assert!(lines.take_changed());
        assert_eq!(lines.version(), version);
        assert!(!lines.remove(&PowerLine::new(b, c)));
        assert_eq!(lines.version(), version);

        assert_eq!(lines.remove_pole(b), vec![PowerLine::new(a, b)]);
        assert!(lines.version() > version);
        assert_eq!(lines.of_pole(b).count(), 0);
        assert_eq!(lines.of_pole(a).collect::<Vec<_>>(), vec![c]);
        assert!(lines.remove(&PowerLine::new(c, a)));
        assert!(lines.is_empty() && lines.of_pole(a).count() == 0);
    }

    #[test]
    fn a_line_beyond_reach_or_out_of_sight_is_refused() {
        let a = IVec3::ZERO;
        let reach = LINE_REACH.floor() as i32;
        let (near, far) = (IVec3::new(reach, 0, 0), IVec3::new(reach, 0, 2));
        // off the line to `near`, which it would hide
        let b = IVec3::new(reach / 2, 0, 4);
        let mut world = world_with_poles(&[a, near, far, b]);
        assert_eq!(may_link(&world, near, a), Ok(PowerLine::new(a, near)));
        assert!(PowerLine::new(a, far).length() > LINE_REACH);
        assert_eq!(may_link(&world, a, far), Err(LineRefusal::TooFar));
        // to itself, to a pole it touches, to what is no pole
        assert_eq!(may_link(&world, a, a), Err(LineRefusal::TooNear));
        let touching = a - IVec3::X;
        put_pole(&mut world, touching);
        assert_eq!(may_link(&world, a, touching), Err(LineRefusal::TooNear));
        assert_eq!(
            may_link(&world, a, IVec3::new(4, 0, 4)),
            Err(LineRefusal::NotAPole)
        );

        // a block beside or above the line does not hide it, one on it does
        let middle = IVec3::new(reach / 4, 0, 2);
        for beside in [middle + IVec3::Z, middle + IVec3::Y] {
            world.set_block(
                beside,
                BlockData::new(BlockId::Stone, BlockDirection::Front),
            );
        }
        assert!(may_link(&world, a, b).is_ok());
        world.set_block(
            middle,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert_eq!(may_link(&world, a, b), Err(LineRefusal::NotInSight));
    }

    #[test]
    fn a_fifth_line_on_a_pole_is_refused() {
        let hub = IVec3::ZERO;
        let most = MAX_LINES_PER_POLE as i32;
        // a fan of poles, each in sight of the hub
        let around: Vec<IVec3> = (0..=most).map(|i| IVec3::new(8, 0, 2 * i - most)).collect();
        let mut world = world_with_poles(&around);
        put_pole(&mut world, hub);
        for &pole in &around[..MAX_LINES_PER_POLE] {
            let line = may_link(&world, hub, pole).expect("room on the hub");
            assert!(world.power_lines_mut().insert(line));
        }
        let last = around[MAX_LINES_PER_POLE];
        assert_eq!(may_link(&world, hub, last), Err(LineRefusal::PoleFull));
        // full on either end
        let other = IVec3::new(-8, 0, 0);
        put_pole(&mut world, other);
        assert_eq!(may_link(&world, other, hub), Err(LineRefusal::PoleFull));
        // a line of the hub is still the spool's to take down
        assert!(may_link(&world, around[0], hub).is_ok());

        let first = PowerLine::new(hub, around[0]);
        assert!(world.power_lines_mut().remove(&first));
        assert!(may_link(&world, hub, last).is_ok());
    }
}
