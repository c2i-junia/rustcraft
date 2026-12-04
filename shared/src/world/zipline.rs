//! The ziplines: cables strung between two zipline posts (`BlockId::ZiplinePost`), which a
//! player hangs from and slides along (`players::zipline`). A cable is strung by a zipline cable
//! used on a post then on another (`players::blocks`), within `ZIPLINE_REACH` and in sight of it.
//!
//! The world holds them as it holds the portals (`ChunkMap::ziplines`): whole, whatever chunks
//! are loaded. The server saves them in `world.ron`, takes away those whose post is gone and
//! tells every client of every change (`ServerToClientMessage::Ziplines`); a client predicts the
//! cable its player strings until then.

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::{BlockId, ChunkMap};

/// The longest a zipline may be, from the top of a post to the top of the other, in blocks.
pub const ZIPLINE_REACH: f32 = 48.0;
/// The shortest a zipline may be: room for a body between the posts (`ZIPLINE_END_CLEAR`).
pub const ZIPLINE_SHORTEST: f32 = 3.0;
/// How high on its post, from the bottom of its cell, a cable is tied, near its top.
pub const ZIPLINE_TIE_HEIGHT: f32 = 0.9;
/// How far from the top of a post a player hanging from its cable stops: its body clears the
/// post.
pub const ZIPLINE_END_CLEAR: f32 = 0.8;
/// The step of the line of sight between the two tops of a cable, and the half size of the box
/// tested at each step: each box touches the next one.
const SIGHT_STEP: f32 = 0.1;

/// Where the cable of a zipline is tied on the post at `post`.
pub fn tie_point(post: IVec3) -> Vec3 {
    post.as_vec3() + Vec3::new(0.5, ZIPLINE_TIE_HEIGHT, 0.5)
}

/// A cable strung between the posts at `a` and `b`, `a` the lower of the two by (x, y, z), so
/// that a cable has one way of being written.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Zipline {
    pub a: IVec3,
    pub b: IVec3,
}

impl Zipline {
    /// The cable between the posts at `p` and `q`, in either order.
    pub fn new(p: IVec3, q: IVec3) -> Self {
        if p.to_array() <= q.to_array() {
            Self { a: p, b: q }
        } else {
            Self { a: q, b: p }
        }
    }

    /// Where the cable starts, on the post `a`, and ends, on `b`.
    pub fn ends(&self) -> (Vec3, Vec3) {
        (tie_point(self.a), tie_point(self.b))
    }

    /// The length of the cable, from tie to tie.
    pub fn length(&self) -> f32 {
        let (a, b) = self.ends();
        a.distance(b)
    }

    /// The way along the cable from `a` to `b`, of length 1.
    pub fn direction(&self) -> Vec3 {
        let (a, b) = self.ends();
        (b - a).normalize_or_zero()
    }

    /// The point `along` blocks from the tie on `a` toward `b`.
    pub fn point(&self, along: f32) -> Vec3 {
        let (a, _) = self.ends();
        a + self.direction() * along
    }

    /// The part of the cable a body hangs from, away from the posts (`ZIPLINE_END_CLEAR`): its
    /// first and last `along`.
    pub fn hangs(&self) -> (f32, f32) {
        (ZIPLINE_END_CLEAR, self.length() - ZIPLINE_END_CLEAR)
    }

    /// Whether the cable is tied to the post at `post`.
    pub fn has_post(&self, post: IVec3) -> bool {
        self.a == post || self.b == post
    }

    /// The `along` of the point of the cable nearest `point`, within the part a body hangs
    /// from, and how far from `point` it is.
    pub fn nearest(&self, point: Vec3) -> (f32, f32) {
        let (a, _) = self.ends();
        let (first, last) = self.hangs();
        let along = (point - a).dot(self.direction()).clamp(first, last);
        (along, self.point(along).distance(point))
    }
}

/// The ziplines of a world, ordered by their posts, and whether they changed since the server
/// last told the clients (`take_changed`).
#[derive(Default, Clone, Debug)]
pub struct Ziplines {
    lines: Vec<Zipline>,
    changed: bool,
}

impl Ziplines {
    pub fn iter(&self) -> impl Iterator<Item = &Zipline> {
        self.lines.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn contains(&self, line: &Zipline) -> bool {
        self.position(line).is_ok()
    }

    fn position(&self, line: &Zipline) -> Result<usize, usize> {
        self.lines
            .binary_search_by_key(&(line.a.to_array(), line.b.to_array()), |l| {
                (l.a.to_array(), l.b.to_array())
            })
    }

    /// Strings `line`; false if it already was.
    pub fn insert(&mut self, line: Zipline) -> bool {
        match self.position(&line) {
            Ok(_) => false,
            Err(index) => {
                self.lines.insert(index, line);
                self.changed = true;
                true
            }
        }
    }

    /// Takes away the cables tied to the post at `post`, and returns them.
    pub fn remove_post(&mut self, post: IVec3) -> Vec<Zipline> {
        let (gone, kept) = self.lines.iter().partition(|line| line.has_post(post));
        self.lines = kept;
        self.changed |= !gone.is_empty();
        gone
    }

    /// The ziplines become `lines`, as the server tells a client.
    pub fn replace(&mut self, lines: Vec<Zipline>) {
        self.lines = lines;
        self.lines.sort_by_key(|l| (l.a.to_array(), l.b.to_array()));
        self.lines.dedup();
        self.changed = true;
    }

    /// Whether they changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Has them told again, to correct a client's prediction.
    pub fn touch(&mut self) {
        self.changed = true;
    }

    /// The cable nearest `point` within `reach`, and the `along` of its nearest point. Of two
    /// as near, the first in their order: the client and the server find the same.
    pub fn nearest(&self, point: Vec3, reach: f32) -> Option<(Zipline, f32)> {
        let mut best: Option<(Zipline, f32, f32)> = None;
        for line in &self.lines {
            let (along, distance) = line.nearest(point);
            if distance <= reach && best.is_none_or(|(_, _, nearest)| distance < nearest) {
                best = Some((*line, along, distance));
            }
        }
        best.map(|(line, along, _)| (line, along))
    }
}

/// Why a cable cannot be strung between two posts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRefusal {
    /// One of the two blocks is no zipline post.
    NotAPost,
    /// The two posts are one, or too near (`ZIPLINE_SHORTEST`).
    TooNear,
    /// Further apart than `ZIPLINE_REACH`.
    TooFar,
    /// A block stands between their tops.
    NotInSight,
    /// They already hold a cable.
    Linked,
}

/// Whether nothing a player cannot walk through stands on the straight line from the top of
/// the post at `a` to that of `b`, but the two posts.
pub fn in_sight(world_map: &ChunkMap, a: IVec3, b: IVec3) -> bool {
    let (from, to) = (tie_point(a), tie_point(b));
    let steps = (from.distance(to) / SIGHT_STEP).ceil().max(1.0) as u32;
    (0..=steps).all(|step| {
        let point = from.lerp(to, step as f32 / steps as f32);
        let probe = Aabb3d::new(point, Vec3::splat(SIGHT_STEP / 2.0));
        !world_map.check_collision_box_except(&probe, |cell| cell == a || cell == b)
    })
}

/// The cable that may be strung from the post at `from` to the one at `to`: both zipline
/// posts, `ZIPLINE_SHORTEST` to `ZIPLINE_REACH` apart, in sight of each other, not yet linked.
pub fn may_link(world_map: &ChunkMap, from: IVec3, to: IVec3) -> Result<Zipline, LinkRefusal> {
    let is_post = |cell| world_map.get_block(cell).map(|b| b.id) == Some(BlockId::ZiplinePost);
    if !is_post(from) || !is_post(to) {
        return Err(LinkRefusal::NotAPost);
    }
    let line = Zipline::new(from, to);
    let length = line.length();
    if length < ZIPLINE_SHORTEST {
        return Err(LinkRefusal::TooNear);
    }
    if length > ZIPLINE_REACH {
        return Err(LinkRefusal::TooFar);
    }
    if world_map.ziplines().contains(&line) {
        return Err(LinkRefusal::Linked);
    }
    if !in_sight(world_map, from, to) {
        return Err(LinkRefusal::NotInSight);
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection};

    /// Stone ground at y = 60 over x and z in -8..=63, with a post at each of `posts`.
    fn world_with_posts(posts: &[IVec3]) -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 48, -16), IVec3::new(79, 95, 15));
        world.fill_box(
            IVec3::new(-8, 60, -8),
            IVec3::new(63, 60, 8),
            BlockId::Stone,
        );
        for post in posts {
            world.set_block(
                *post,
                BlockData::new(BlockId::ZiplinePost, BlockDirection::Front),
            );
        }
        world
    }

    #[test]
    fn a_cable_links_two_posts_in_sight_within_reach_once() {
        let (a, b) = (IVec3::new(0, 61, 0), IVec3::new(40, 61, 0));
        let world = world_with_posts(&[a, b]);
        let line = may_link(&world, b, a).expect("in reach and in sight");
        assert_eq!(line, Zipline::new(a, b));
        assert_eq!((line.a, line.b), (a, b));
        assert!((line.length() - 40.0).abs() < 1e-4);
        let mut world = world;
        assert!(world.ziplines_mut().insert(line));
        assert!(!world.ziplines_mut().insert(Zipline::new(b, a)));
        assert_eq!(may_link(&world, a, b), Err(LinkRefusal::Linked));
    }

    #[test]
    fn a_cable_reaches_48_blocks_no_further() {
        let a = IVec3::new(0, 61, 0);
        let (near, far) = (IVec3::new(48, 61, 0), IVec3::new(49, 61, 0));
        let world = world_with_posts(&[a, near, far]);
        assert!(may_link(&world, a, near).is_ok());
        assert_eq!(may_link(&world, a, far), Err(LinkRefusal::TooFar));
        // Up a slope, the length counts the rise
        let high = IVec3::new(47, 71, 0);
        let mut world = world;
        world.set_block(
            high,
            BlockData::new(BlockId::ZiplinePost, BlockDirection::Front),
        );
        assert_eq!(may_link(&world, a, high), Err(LinkRefusal::TooFar));
        assert_eq!(may_link(&world, a, a), Err(LinkRefusal::TooNear));
    }

    #[test]
    fn a_cable_needs_two_posts_in_sight_of_each_other() {
        let (a, b) = (IVec3::new(0, 61, 0), IVec3::new(20, 61, 0));
        let mut world = world_with_posts(&[a, b]);
        assert_eq!(
            may_link(&world, a, IVec3::new(20, 62, 0)),
            Err(LinkRefusal::NotAPost)
        );
        // A block under the line does not hide it, one on it does
        world.set_block(
            IVec3::new(10, 60, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        world.set_block(
            IVec3::new(10, 61, 1),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert!(may_link(&world, a, b).is_ok());
        world.set_block(
            IVec3::new(10, 61, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        assert_eq!(may_link(&world, a, b), Err(LinkRefusal::NotInSight));
    }

    #[test]
    fn the_nearest_cable_is_found_within_reach_away_from_the_posts() {
        let mut lines = Ziplines::default();
        let low = Zipline::new(IVec3::new(0, 61, 0), IVec3::new(20, 61, 0));
        let high = Zipline::new(IVec3::new(0, 65, 0), IVec3::new(20, 65, 0));
        lines.insert(high);
        lines.insert(low);
        let (line, along) = lines.nearest(Vec3::new(5.5, 61.0, 0.5), 1.0).unwrap();
        assert_eq!(line, low);
        assert!((along - 5.0).abs() < 1e-4, "{along}");
        // Past the end, the nearest point a body hangs from is short of the post
        let (_, along) = lines.nearest(Vec3::new(30.0, 61.9, 0.5), 20.0).unwrap();
        assert!((along - (20.0 - ZIPLINE_END_CLEAR)).abs() < 1e-4, "{along}");
        assert_eq!(lines.nearest(Vec3::new(5.5, 63.4, 3.0), 1.0), None);
        assert_eq!(lines.remove_post(IVec3::new(20, 61, 0)), vec![low]);
        assert!(lines.take_changed());
        assert!(!lines.contains(&low) && lines.contains(&high));
    }
}
