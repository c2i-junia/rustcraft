//! Bodies: rounded cubes of the world with a gravity of their own, walkable on all six faces
//! (`docs/rfcs/space-floating.md`, section 2). The sky islets are the first of them: a few
//! rounded cubes of stone floating at the clouds' height, placed by the seed of the world alone
//! (`SkyIslets`), so that the client and the server know them without a message, as the wind
//! rivers and the lair.
//!
//! A body is the superellipsoid `|x|⁴ + |y|⁴ + |z|⁴ < h⁴` around the centre of its centre cell,
//! `h` its half size. Its field reaches `REACH_SCALE × h` in the same norm: there the gravity
//! pulls toward the face of the dominant axis of the point from the centre, with the body's
//! strength, full up to `h + 1` and falling linearly to nothing at the reach. A body keeps its
//! current face while that face's axis is at least `STICKY` of the dominant one, so that it does
//! not turn to and fro along an edge. Only arithmetic and square roots: the client and the server
//! compute it bit for bit alike.
//!
//! A worldgen pack may declare bodies of its own (`DeclaredBody`, `docs/rfcs/space-rising.md`,
//! section 2): the server asks them at load and sends them at login, and the engine never makes
//! their blocks.

use std::sync::{Arc, Mutex};

use bevy::math::{IVec2, IVec3, Vec3, Vec3Swizzles};
use bevy_platform::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::gravity::{Gravity, Pull};
use crate::world::{splitmix64, BlockId, Solar, TerrainNoises, SEA_LEVEL};
use crate::CHUNK_SIZE;

/// How far a body's field reaches, in its norm, for its half size.
pub const REACH_SCALE: f32 = 1.6;
/// The share of the dominant axis of a point from a body's centre that the axis of its current
/// face must keep for it to keep that face: below it, the dominant face takes it.
pub const STICKY: f32 = 0.8;

/// A rounded cube with a gravity of its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// The cell at its centre: its middle is the body's.
    pub centre: IVec3,
    /// Its half size, in blocks: the cells whose centres are nearer than it in its norm are in
    /// it.
    pub half: f32,
    /// The share of the world's gravity it pulls with at full weight.
    pub strength: f32,
    /// Whether it is a ball, `|x|² + |y|² + |z|² < h²` (a planet, `world::solar`), and not a
    /// rounded cube: its norm is then the distance.
    #[serde(default)]
    pub round: bool,
}

/// A body a worldgen pack declares (the mod API's `body`), with its look: the block whose map
/// colour paints it from afar. The pack's `generate` makes its blocks, never the engine.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DeclaredBody {
    pub body: Body,
    pub look: BlockId,
}

/// The fourth power of `v`.
fn fourth(v: f32) -> f32 {
    let square = v * v;
    square * square
}

/// `|x|⁴ + |y|⁴ + |z|⁴`.
fn norm4(v: Vec3) -> f32 {
    fourth(v.x) + fourth(v.y) + fourth(v.z)
}

impl Body {
    /// The middle of its centre cell.
    pub fn middle(&self) -> Vec3 {
        self.centre.as_vec3() + 0.5
    }

    /// How far its field reaches, in its norm.
    pub fn reach(&self) -> f32 {
        REACH_SCALE * self.half
    }

    /// How far `point` lies from its middle, in its norm: `h` on its surface.
    pub fn norm(&self, point: Vec3) -> f32 {
        let from = point - self.middle();
        if self.round {
            return from.length();
        }
        norm4(from).sqrt().sqrt()
    }

    /// Whether a point at `from` from its middle lies nearer than `radius`, in its norm.
    fn within(&self, from: Vec3, radius: f32) -> bool {
        if self.round {
            from.length_squared() < radius * radius
        } else {
            norm4(from) < fourth(radius)
        }
    }

    /// Whether the cell `cell` is in it: its centre nearer than `half`.
    pub fn holds_cell(&self, cell: IVec3) -> bool {
        self.within((cell - self.centre).as_vec3(), self.half)
    }

    /// Whether its field holds `point`.
    pub fn reaches(&self, point: Vec3) -> bool {
        self.within(point - self.middle(), self.reach())
    }

    /// The weight of a body whose centre is at `point`, if its field holds it: its strength up
    /// to `half + 1`, falling linearly to 0 at the reach.
    pub fn weight_at(&self, point: Vec3) -> Option<f32> {
        if !self.reaches(point) {
            return None;
        }
        let full = self.half + 1.0;
        let fade = ((self.reach() - self.norm(point)) / (self.reach() - full)).clamp(0.0, 1.0);
        Some(self.strength * fade)
    }

    /// The face a body centred at `point` whose gravity is `current` is pulled toward: `current`
    /// while it pulls toward the middle along an axis at least `STICKY` of the dominant one
    /// (an exact tie among them included); else toward the middle along the dominant axis, the
    /// first of y, x, z among those as large.
    pub fn gravity_at(&self, point: Vec3, current: Gravity) -> Gravity {
        let from = point - self.middle();
        let along = from.abs();
        let dominant = along.max_element();
        if dominant == 0.0 {
            return current;
        }
        let pull = current.pull().as_vec3();
        let axis = pull.abs().dot(along);
        if pull.dot(from) < 0.0 && axis >= STICKY * dominant {
            return current;
        }
        let toward = |step: IVec3, d: f32| {
            Gravity::from_pull(if d > 0.0 { -step } else { step }).unwrap_or(current)
        };
        if along.y == dominant {
            toward(IVec3::Y, from.y)
        } else if along.x == dominant {
            toward(IVec3::X, from.x)
        } else {
            toward(IVec3::Z, from.z)
        }
    }

    /// What pulls a body centred at `point` whose gravity is `current`, if its field holds it.
    pub fn pull_at(&self, point: Vec3, current: Gravity) -> Option<Pull> {
        let weight = self.weight_at(point)?;
        Some(Pull {
            gravity: self.gravity_at(point, current),
            weight,
        })
    }

    /// What pulls a vehicle centred at `point`, if its field holds it: toward the nearest point
    /// of its rounded cube, in a free direction (`docs/rfcs/space-living.md`, 5.1), the length
    /// its weight there (`weight_at`). The direction is against the gradient of
    /// `|x|⁴ + |y|⁴ + |z|⁴`: straight at a face's middle, between two faces over an edge, so
    /// that a ship turns smoothly over it; toward the middle of a ball. None at the very middle.
    pub fn free_pull_at(&self, point: Vec3) -> Option<Vec3> {
        let weight = self.weight_at(point)?;
        let from = point - self.middle();
        let gradient = if self.round { from } else { from * from * from };
        let toward = -gradient.try_normalize()?;
        Some(toward * weight)
    }

    /// The lowest cell of it in the column `(x, z)`, if it has some there.
    pub fn lowest_cell(&self, x: i32, z: i32) -> Option<i32> {
        let (dx, dz) = ((x - self.centre.x) as f32, (z - self.centre.z) as f32);
        if self.round {
            let left = self.half * self.half - dx * dx - dz * dz;
            // the largest k with k² < left
            return (left > 0.0).then(|| self.centre.y - (left.sqrt().ceil() as i32 - 1));
        }
        let left = fourth(self.half) - fourth(dx) - fourth(dz);
        if left <= 0.0 {
            return None;
        }
        // the largest k with k⁴ < left
        let mut k = left.sqrt().sqrt().floor();
        while k > 0.0 && fourth(k) >= left {
            k -= 1.0;
        }
        Some(self.centre.y - k as i32)
    }

    /// The cells it may hold, from the lowest corner to the highest, both included.
    pub fn cell_bounds(&self) -> (IVec3, IVec3) {
        let half = self.half.ceil() as i32;
        (self.centre - half, self.centre + half)
    }
}

/// The bodies of a world, as `ChunkMap` holds them: some given one by one (the tests), those
/// the worldgen packs declare (`with_declared`), and the sky islets of its seed. None until the
/// server or the client sets them.
#[derive(Clone, Default)]
pub struct Bodies {
    given: Arc<[Body]>,
    declared: Arc<[DeclaredBody]>,
    /// The solar system, whose planets are bodies too, at their homes (`world::solar`).
    solar: Option<Arc<Solar>>,
    islets: Option<Arc<SkyIslets>>,
}

impl std::fmt::Debug for Bodies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Bodies({} given, {} declared, islets: {})",
            self.given.len(),
            self.declared.len(),
            self.islets.is_some()
        )
    }
}

impl Bodies {
    /// The bodies `given`, and no islet.
    pub fn new(given: Vec<Body>) -> Self {
        Self {
            given: given.into(),
            ..Self::default()
        }
    }

    /// The sky islets `islets`.
    pub fn of_islets(islets: Arc<SkyIslets>) -> Self {
        Self {
            islets: Some(islets),
            ..Self::default()
        }
    }

    /// These bodies, with `declared` in place of those the packs declared before.
    pub fn with_declared(self, declared: Vec<DeclaredBody>) -> Self {
        Self {
            declared: declared.into(),
            ..self
        }
    }

    /// These bodies, with the planets of `solar` in place of those there were.
    pub fn with_solar(self, solar: Option<Solar>) -> Self {
        Self {
            solar: solar.map(Arc::new),
            ..self
        }
    }

    pub fn solar(&self) -> Option<&Arc<Solar>> {
        self.solar.as_ref()
    }

    pub fn islets(&self) -> Option<&Arc<SkyIslets>> {
        self.islets.as_ref()
    }

    /// The bodies the worldgen packs declared, in their order, with their looks.
    pub fn declared(&self) -> &[DeclaredBody] {
        &self.declared
    }

    /// The bodies given, declared and the planets, in that order: those not drawn from the seed.
    fn listed(&self) -> impl Iterator<Item = &Body> {
        self.given
            .iter()
            .chain(self.declared.iter().map(|declared| &declared.body))
            .chain(
                self.solar
                    .iter()
                    .flat_map(|solar| solar.planets.iter().map(|planet| &planet.body)),
            )
    }

    /// Whether some body's field may hold `point`: false for most points at once, the
    /// islets' only between the heights of their fields.
    pub fn may_reach(&self, point: Vec3) -> bool {
        self.listed().any(|body| body.reaches(point))
            || self.islets.is_some() && islet_heights().contains(&(point.y.floor() as i32))
    }

    /// The body whose field holds `point`, if any: the first given, then the first declared,
    /// then the islet of its region. The islets' fields never meet (`SkyIslets`).
    pub fn reaching(&self, point: Vec3) -> Option<Body> {
        if let Some(body) = self.listed().find(|body| body.reaches(point)) {
            return Some(*body);
        }
        if !self.may_reach(point) {
            return None;
        }
        let islets = self.islets.as_ref()?;
        let column = point.floor().as_ivec3();
        let body = islets.islet(region_of(column.x, column.z))?.body;
        body.reaches(point).then_some(body)
    }

    /// What pulls a body centred at `point` whose gravity is `current`, if a body's field holds
    /// it (`Body::pull_at`).
    pub fn pull(&self, point: Vec3, current: Gravity) -> Option<Pull> {
        self.reaching(point)?.pull_at(point, current)
    }

    /// What pulls a vehicle centred at `point`, if a body's field holds it: toward that body's
    /// rounded cube in a free direction, as long as its weight there (`Body::free_pull_at`).
    pub fn free_pull(&self, point: Vec3) -> Option<Vec3> {
        self.reaching(point)?.free_pull_at(point)
    }

    /// The bodies that may have a cell or a field in the columns from `min` to `max` (x and z,
    /// both included), in a fixed order.
    pub fn near(&self, min: IVec2, max: IVec2) -> Vec<Body> {
        let mut near: Vec<Body> = self
            .listed()
            .filter(|body| {
                let reach = body.reach().ceil() as i32;
                let centre = body.centre.xz();
                (centre + reach).cmpge(min).all() && (centre - reach).cmple(max).all()
            })
            .copied()
            .collect();
        if let Some(islets) = &self.islets {
            near.extend(islets.near(min, max).into_iter().map(|islet| islet.body));
        }
        near
    }

    /// The lowest cell of a body in the column `(x, z)`, if one has a cell there: its shadow,
    /// which the light of the sky passes (`client::world::rendering::lighting`).
    pub fn lowest_cell(&self, x: i32, z: i32) -> Option<i32> {
        let column = IVec2::new(x, z);
        self.near(column, column)
            .iter()
            .filter_map(|body| body.lowest_cell(x, z))
            .min()
    }

    /// The boxes of chunks, lowest and highest corners, that hold the cells of the bodies whose
    /// columns lie within `horizontal` chunks of the chunk column `center`, along x and z, their
    /// decorations included (`ISLET_ABOVE`, `ISLET_BELOW`), in a fixed order.
    pub fn chunk_boxes_near(&self, center: IVec2, horizontal: i32) -> Vec<(IVec3, IVec3)> {
        let min = (center - horizontal) * CHUNK_SIZE;
        let max = (center + horizontal + 1) * CHUNK_SIZE - 1;
        self.near(min, max)
            .iter()
            .map(|body| {
                let (low, high) = body.cell_bounds();
                let (low, high) = (low - IVec3::Y * ISLET_BELOW, high + IVec3::Y * ISLET_ABOVE);
                let chunk = |cell: IVec3| cell.div_euclid(IVec3::splat(CHUNK_SIZE));
                (chunk(low), chunk(high))
            })
            .filter(|(low, high)| {
                (high.xz() - center).cmpge(IVec2::splat(-horizontal)).all()
                    && (low.xz() - center).cmple(IVec2::splat(horizontal)).all()
            })
            .collect()
    }
}

/// The side of a region of the sky, in blocks: each holds one islet at most. A multiple of the
/// chunks' side, so that a chunk lies in one region.
pub const REGION: i32 = 320;
const _: () = assert!(REGION % CHUNK_SIZE == 0);
/// How far inside its region an islet's centre is, at least: more than the widest field, so that
/// no field leaves its region and a point needs the islet of its own region only.
const INSET: i32 = 48;
/// The share of the regions that hold an islet, in percent.
const CHANCE: u64 = 50;
/// The half sizes of the islets, in blocks, both included.
pub const SMALLEST: i32 = 8;
pub const LARGEST: i32 = 18;
/// The top of the clouds the client draws (`client::world::clouds`, `ALTITUDE + THICKNESS`),
/// which checks it at compile time: the islets float above them.
pub const CLOUDS_TOP: i32 = 196;
/// How many blocks of air there are at least between the top of the clouds and the lowest cell
/// of an islet.
pub const CLOUDS_MARGIN: i32 = 4;
/// The lowest an islet of half size `half` is drawn: its lowest cell `CLOUDS_MARGIN` above the
/// clouds.
pub const fn lowest_centre(half: i32) -> i32 {
    CLOUDS_TOP + CLOUDS_MARGIN + half
}
/// How much higher than its lowest an islet's centre may be drawn.
pub const DRAWN_SPAN: i32 = 40;
/// The lowest centre of any islet.
pub const LOWEST_CENTRE: i32 = lowest_centre(SMALLEST);
/// An islet whose field would come nearer the ground under it than `CLEARANCE` is raised; one
/// that would be raised above `HIGHEST_CENTRE` is not made. Its highest cells stay within
/// `BODY_VERTICAL_REACH` of the sea (a test checks it).
pub const HIGHEST_CENTRE: i32 = lowest_centre(LARGEST) + DRAWN_SPAN + 20;
const CLEARANCE: i32 = 32;
/// The ground under a field is read every this many blocks.
const GROUND_STEP: i32 = 8;
/// The share of the world's gravity an islet pulls with.
pub const STRENGTH: f32 = 0.5;
/// How far, in blocks, from the column of the origin, where the players spawn, an islet's field
/// stays at least.
pub const SPAWN_CLEAR: f32 = 192.0;
/// How far above its body an islet's trees rise, and how far under it its vines hang, at most.
pub const ISLET_ABOVE: i32 = 8;
pub const ISLET_BELOW: i32 = 4;
const SALT: u64 = 0x15_1e75;

/// The heights the fields of the islets lie between, both included.
fn islet_heights() -> std::ops::RangeInclusive<i32> {
    let reach = (REACH_SCALE * LARGEST as f32).ceil() as i32;
    LOWEST_CENTRE - reach..=HIGHEST_CENTRE + reach + 1
}

/// Whether the cells of an islet, its decorations included, may lie between the heights
/// `bottom` and `top`, both included.
pub fn islet_cells_meet(bottom: i32, top: i32) -> bool {
    top >= LOWEST_CENTRE - LARGEST - ISLET_BELOW && bottom <= HIGHEST_CENTRE + LARGEST + ISLET_ABOVE
}

/// The region of the column `(x, z)`.
pub fn region_of(x: i32, z: i32) -> IVec2 {
    IVec2::new(x, z).div_euclid(IVec2::splat(REGION))
}

/// An islet of the sky: its body, and the key its decorations are drawn from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Islet {
    pub body: Body,
    pub key: u64,
}

/// The sky islets of a world: a pure function of its seed and of the ground its noises make,
/// each region's worked out once when first asked and kept.
pub struct SkyIslets {
    seed: u32,
    terrain: Arc<TerrainNoises>,
    regions: Mutex<HashMap<IVec2, Option<Islet>>>,
}

impl SkyIslets {
    /// The islets of the world of `seed`, whose ground `terrain` makes.
    pub fn new(seed: u32, terrain: Arc<TerrainNoises>) -> Self {
        Self {
            seed,
            terrain,
            regions: Mutex::default(),
        }
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// The islet of `region`, if it holds one.
    pub fn islet(&self, region: IVec2) -> Option<Islet> {
        let lock = || {
            self.regions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        };
        if let Some(islet) = lock().get(&region) {
            return *islet;
        }
        // Worked out without the lock: another thread may do the same meanwhile
        let islet = self.draw(region);
        lock().insert(region, islet);
        islet
    }

    /// The islets of the regions that meet the columns from `min` to `max`, both included.
    pub fn near(&self, min: IVec2, max: IVec2) -> Vec<Islet> {
        let (first, last) = (region_of(min.x, min.y), region_of(max.x, max.y));
        (first.x..=last.x)
            .flat_map(|x| (first.y..=last.y).map(move |z| IVec2::new(x, z)))
            .filter_map(|region| self.islet(region))
            .collect()
    }

    /// The islet of `region`, drawn from the seed: in one region of two, its centre `INSET`
    /// inside it, none whose field comes within `SPAWN_CLEAR` of the origin's column, raised
    /// clear of the ground under its field.
    fn draw(&self, region: IVec2) -> Option<Islet> {
        let key = splitmix64(
            splitmix64(u64::from(self.seed) ^ SALT)
                ^ (region.x as u32 as u64)
                ^ ((region.y as u32 as u64) << 32),
        );
        let mut next = {
            let mut state = key;
            move || {
                state = splitmix64(state);
                state
            }
        };
        let mut draw = |count: i32| (next() >> 33) as i32 % count;
        if (draw(100) as u64) >= CHANCE {
            return None;
        }
        let span = REGION - 2 * INSET;
        let column = region * REGION + INSET + IVec2::new(draw(span), draw(span));
        let half = SMALLEST + draw(LARGEST - SMALLEST + 1);
        let drawn = lowest_centre(half) + draw(DRAWN_SPAN + 1);
        let reach = (REACH_SCALE * half as f32).ceil() as i32;
        if column.as_vec2().length() - reach as f32 <= SPAWN_CLEAR {
            return None;
        }
        // the highest ground under the field, the sea's surface over the sea floor
        let mut ground = SEA_LEVEL;
        for dx in (-reach..=reach).step_by(GROUND_STEP as usize) {
            for dz in (-reach..=reach).step_by(GROUND_STEP as usize) {
                let at = column + IVec2::new(dx, dz);
                ground = ground.max(self.terrain.column_shape(at.x, at.y).height);
            }
        }
        let y = drawn.max(ground + CLEARANCE + reach);
        if y > HIGHEST_CENTRE {
            return None;
        }
        Some(Islet {
            body: Body {
                centre: IVec3::new(column.x, y, column.y),
                half: half as f32,
                strength: STRENGTH,
                round: false,
            },
            key,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BODY_VERTICAL_REACH;

    fn body() -> Body {
        Body {
            centre: IVec3::new(10, 200, -30),
            half: 12.0,
            strength: STRENGTH,
            round: false,
        }
    }

    /// The middle of `body` plus `offset`.
    fn at(body: &Body, offset: Vec3) -> Vec3 {
        body.middle() + offset
    }

    #[test]
    fn the_dominant_face_pulls_toward_the_middle() {
        let body = body();
        let h = body.half;
        for (offset, face) in [
            (Vec3::new(1.0, h, -2.0), Gravity::Down),
            (Vec3::new(1.0, -h, 2.0), Gravity::Up),
            (Vec3::new(h, 3.0, 2.0), Gravity::West),
            (Vec3::new(-h, -3.0, 2.0), Gravity::East),
            (Vec3::new(2.0, 3.0, h), Gravity::North),
            (Vec3::new(2.0, 3.0, -h), Gravity::South),
        ] {
            // from any current gravity whose axis is not near as large
            for current in Gravity::ALL {
                let pull = body.pull_at(at(&body, offset), current).unwrap();
                assert_eq!(pull.gravity, face, "{offset} from {current:?}");
            }
        }
    }

    /// The bug caught: a vehicle over an edge of a body pulled toward one face, then snapped to
    /// the next (`docs/rfcs/space-living.md`, 5.1), or a vehicle over a face pulled askew.
    #[test]
    fn a_vehicle_is_pulled_straight_at_a_face_and_turns_smoothly_over_an_edge() {
        let body = body();
        let h = body.half;
        let top = at(&body, Vec3::new(0.0, h + 2.0, 0.0));
        let over_top = body.free_pull_at(top).unwrap();
        assert!(
            over_top.normalize().abs_diff_eq(Vec3::NEG_Y, 1e-5),
            "{over_top}"
        );
        let weight = body.weight_at(top).unwrap();
        assert!(
            (over_top.length() - weight).abs() < 1e-5,
            "as heavy as a player"
        );
        // walking the pull from over the top face to over the east face, along the edge
        let mut last = Vec3::NEG_Y;
        for step in 0..=20 {
            let angle = std::f32::consts::FRAC_PI_2 * step as f32 / 20.0;
            let offset = Vec3::new(angle.sin(), angle.cos(), 0.0) * (h + 3.0);
            let pull = body.free_pull_at(at(&body, offset)).unwrap().normalize();
            assert!(pull.dot(offset) < 0.0, "toward the body at {offset}");
            assert!(
                pull.dot(last) > 0.9,
                "no snap at {offset}: {last} -> {pull}"
            );
            last = pull;
        }
        assert!(
            last.abs_diff_eq(Vec3::NEG_X, 1e-5),
            "over the east face: {last}"
        );
        let far = at(&body, Vec3::Y * body.reach() * 1.01);
        assert!(body.free_pull_at(far).is_none(), "out of its field");
        let bodies = Bodies::new(vec![body]);
        assert_eq!(bodies.free_pull(far), None);
        assert!(bodies
            .free_pull(at(&body, Vec3::new(0.0, h + 2.0, 0.0)))
            .is_some());
    }

    #[test]
    fn an_exact_tie_keeps_the_current_face_and_a_near_one_too() {
        let body = body();
        let edge = at(&body, Vec3::new(9.0, 9.0, 0.0));
        assert_eq!(body.gravity_at(edge, Gravity::Down), Gravity::Down);
        assert_eq!(body.gravity_at(edge, Gravity::West), Gravity::West);
        // clearly past the edge, the dominant face takes it
        let past = at(&body, Vec3::new(9.0, 9.0 * STICKY - 0.5, 0.0));
        assert_eq!(body.gravity_at(past, Gravity::Down), Gravity::West);
        // a face that does not pull toward the middle is never kept
        assert_eq!(body.gravity_at(edge, Gravity::Up), Gravity::Down);
        assert_eq!(body.gravity_at(edge, Gravity::North), Gravity::Down);
    }

    #[test]
    fn the_weight_is_full_up_to_the_surface_and_falls_to_nothing_at_the_reach() {
        let body = body();
        let full = body.strength;
        for direction in [Vec3::Y, Vec3::NEG_X, Vec3::new(1.0, 1.0, 1.0).normalize()] {
            // inside and on the surface, a body standing there included
            for norm in [0.5, body.half / 2.0, body.half, body.half + 1.0 - 1e-3] {
                let point = at(&body, direction * norm / body.norm(at(&body, direction)));
                assert_eq!(body.weight_at(point), Some(full), "{direction} {norm}");
            }
            let toward = |norm: f32| {
                body.weight_at(at(
                    &body,
                    direction * norm / body.norm(at(&body, direction)),
                ))
            };
            // lighter and lighter going out
            let steps: Vec<f32> = (0..=10)
                .map(|i| {
                    body.half + 1.0 + (body.reach() - body.half - 1.0) * i as f32 / 10.0 - 1e-3
                })
                .collect();
            let weights: Vec<f32> = steps.iter().map(|&n| toward(n).unwrap()).collect();
            assert!(weights.windows(2).all(|w| w[1] < w[0]), "{weights:?}");
            assert!(*weights.last().unwrap() < 0.01 * full);
            // nothing beyond the reach
            assert_eq!(toward(body.reach() + 1e-2), None);
        }
    }

    #[test]
    fn the_cells_of_a_body_are_a_rounded_cube_and_its_columns_end_at_their_lowest_cell() {
        let body = body();
        assert!(body.holds_cell(body.centre));
        let h = body.half as i32;
        assert!(body.holds_cell(body.centre + IVec3::Y * (h - 1)));
        assert!(!body.holds_cell(body.centre + IVec3::Y * h));
        // its corners are rounded off
        assert!(!body.holds_cell(body.centre + IVec3::splat(h - 1)));
        for dx in -h..=h {
            for dz in -h..=h {
                let (x, z) = (body.centre.x + dx, body.centre.z + dz);
                let lowest = body.lowest_cell(x, z);
                let cells: Vec<i32> = (body.centre.y - h..=body.centre.y + h)
                    .filter(|&y| body.holds_cell(IVec3::new(x, y, z)))
                    .collect();
                assert_eq!(lowest, cells.first().copied(), "{dx} {dz}");
            }
        }
    }

    fn islets(seed: u32) -> SkyIslets {
        SkyIslets::new(seed, Arc::new(TerrainNoises::new(seed)))
    }

    /// The regions around the origin, 6 by 6.
    fn regions() -> impl Iterator<Item = IVec2> {
        (-3..3).flat_map(|x| (-3..3).map(move |z| IVec2::new(x, z)))
    }

    #[test]
    fn the_same_seed_gives_the_same_islets_and_another_seed_others() {
        let (a, b, other) = (islets(42), islets(42), islets(43));
        let of = |islets: &SkyIslets| regions().map(|r| islets.islet(r)).collect::<Vec<_>>();
        assert_eq!(of(&a), of(&b));
        assert_ne!(of(&a), of(&other));
        // asked again, from the regions kept
        assert_eq!(of(&a), of(&a));
        assert!(of(&a).iter().any(Option::is_some), "some region holds one");
        assert!(of(&a).iter().any(Option::is_none), "not every region");
    }

    #[test]
    fn every_islet_lies_in_its_region_clear_of_the_spawn_and_of_the_ground_with_its_heart_inside() {
        for seed in [1, 7, 42] {
            let islets = islets(seed);
            let terrain = TerrainNoises::new(seed);
            for region in regions() {
                let Some(islet) = islets.islet(region) else {
                    continue;
                };
                let body = islet.body;
                assert!(body.holds_cell(body.centre), "its heart");
                assert!((SMALLEST..=LARGEST).contains(&(body.half as i32)));
                assert!(body.centre.y <= HIGHEST_CENTRE);
                // above the clouds, with a margin of air, and within reach of the sea's surface
                let low = body.lowest_cell(body.centre.x, body.centre.z).unwrap();
                assert!(low >= CLOUDS_TOP + CLOUDS_MARGIN, "{seed} {region} {low}");
                let top = body.cell_bounds().1.y + ISLET_ABOVE;
                assert!(
                    top.div_euclid(CHUNK_SIZE) - SEA_LEVEL.div_euclid(CHUNK_SIZE)
                        <= BODY_VERTICAL_REACH
                );
                let reach = body.reach().ceil() as i32;
                // its field stays in its region, so a point asks its own region only
                for corner in [IVec2::splat(-reach), IVec2::splat(reach)] {
                    let column = body.centre.xz() + corner;
                    assert_eq!(region_of(column.x, column.y), region);
                }
                assert!(body.centre.xz().as_vec2().length() - body.reach() > SPAWN_CLEAR);
                // the ground under its field, as far as the field goes, lies well under it
                for dx in (-reach..=reach).step_by(3) {
                    for dz in (-reach..=reach).step_by(3) {
                        let column = body.centre.xz() + IVec2::new(dx, dz);
                        let ground = terrain.column_shape(column.x, column.y).height;
                        let point =
                            Vec3::new(column.x as f32, ground as f32 + 2.0, column.y as f32);
                        assert!(!body.reaches(point), "{seed} {region} {dx} {dz}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_islet_floats_above_the_clouds_and_within_the_vertical_reach_of_the_sea() {
        for half in SMALLEST..=LARGEST {
            let body = Body {
                centre: IVec3::new(0, lowest_centre(half), 0),
                half: half as f32,
                strength: STRENGTH,
                round: false,
            };
            let low = body.lowest_cell(0, 0).unwrap();
            assert!(low - ISLET_BELOW > CLOUDS_TOP, "{half}: its vines too");
        }
        let top = HIGHEST_CENTRE + LARGEST + ISLET_ABOVE;
        assert!(
            top.div_euclid(CHUNK_SIZE) - SEA_LEVEL.div_euclid(CHUNK_SIZE) <= BODY_VERTICAL_REACH
        );
    }

    #[test]
    fn declared_bodies_pull_beside_the_islets_and_a_new_list_replaces_the_old() {
        let islets = Arc::new(islets(42));
        let islet = regions()
            .find_map(|r| islets.islet(r))
            .expect("an islet")
            .body;
        let moon = Body {
            centre: IVec3::new(800, 4200, -300),
            half: 192.0,
            strength: 0.4,
            round: false,
        };
        let declared = |body| DeclaredBody {
            body,
            look: BlockId::Stone,
        };
        let bodies = Bodies::of_islets(islets).with_declared(vec![declared(moon)]);
        let over = |body: Body| body.middle() + Vec3::Y * (body.half + 0.5);
        // both pull, each where its field reaches
        assert_eq!(bodies.reaching(over(moon)), Some(moon));
        assert!(bodies.may_reach(over(moon)));
        assert_eq!(bodies.reaching(over(islet)), Some(islet));
        assert_eq!(bodies.declared(), &[declared(moon)]);
        let column = moon.centre.xz();
        assert!(bodies.near(column, column).contains(&moon));
        assert_eq!(
            bodies.lowest_cell(column.x, column.y),
            moon.lowest_cell(column.x, column.y)
        );
        // declared again, the old ones are gone, the islets kept
        let again = bodies.with_declared(Vec::new());
        assert_eq!(again.reaching(over(moon)), None);
        assert!(!again.may_reach(over(moon)));
        assert_eq!(again.reaching(over(islet)), Some(islet));
    }

    #[test]
    fn a_point_finds_the_islet_of_its_region_and_none_out_of_the_fields() {
        let islets = Arc::new(islets(42));
        let bodies = Bodies::of_islets(islets.clone());
        let islet = regions().find_map(|r| islets.islet(r)).expect("an islet");
        let body = islet.body;
        let over = body.middle() + Vec3::Y * (body.half + 0.5);
        assert_eq!(bodies.reaching(over), Some(body));
        assert_eq!(
            bodies.pull(over, Gravity::Down).map(|p| p.gravity),
            Some(Gravity::Down)
        );
        // under the clouds, and far above, none
        assert_eq!(bodies.reaching(body.middle().with_y(100.0)), None);
        assert!(!bodies.may_reach(body.middle().with_y(100.0)));
        assert_eq!(bodies.reaching(body.middle().with_y(400.0)), None);
        // its shadow
        assert_eq!(
            bodies.lowest_cell(body.centre.x, body.centre.z),
            body.lowest_cell(body.centre.x, body.centre.z)
        );
    }
}
