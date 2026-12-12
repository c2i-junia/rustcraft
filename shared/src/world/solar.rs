//! The solar system over the world (`docs/rfcs/solar-system.md`): the Earth as a ball, the moon
//! and the planets on their orbits around it, and the frames one moves in.
//!
//! The blocks of a chunk map do not move, so a planet's blocks lie at a fixed place of the map,
//! its home, and what moves is the frame of that home. A point of the map lies in one `Frame`,
//! told by its coordinates alone:
//!
//! - `Frame::Earth`: the world, flat, up to its `ceiling`;
//! - `Frame::Planet`: around the home of a planet, as far as its domain;
//! - `Frame::Space`: the open space, a ball of the map high over the homes, where the Earth
//!   stands still at `centre`, and the planets pass by on their orbits, with no block there.
//!
//! Going from a frame to another (`Solar::crossing`) is a jump of the map from a point to the
//! one that is the same place of space at that time, keeping the motion seen from there: with
//! the sky drawn from `Solar::view`, nothing is seen of it. Only the Earth's frame is turned:
//! its flat land is wrapped around the ball (`Solar::view`), so one who comes back over another
//! side of the Earth comes down on other land, its down the ball's middle.
//!
//! Time is the world's clock, in ticks and parts of a tick: the moon keeps the pace of the sun.

use std::f32::consts::{PI, TAU};

use bevy::math::{IVec2, IVec3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::world::{BlockId, Body, SEA_LEVEL};
use crate::{CHUNK_SIZE, TICKS_PER_SECOND, WORLD_TICK_RATIO};

/// How far past the field of a planet its domain goes: one comes into its frame that far from
/// its ground, where none of its chunks shows yet.
const DOMAIN_MARGIN: f32 = 120.0;
/// How much farther than where one comes into a frame one must go to leave it, so that nobody
/// goes to and fro at its edge.
const HYSTERESIS: f32 = 16.0;
/// How far past its domain the map around a home is still its frame: a crossing too late by a
/// tick or a few is still the crossing of that planet.
const SLACK: f32 = 64.0;
/// The side of a square of the land whose travellers share a same Earth (`Solar::anchor_of`).
pub const ANCHOR: i32 = 2048;
/// How far the ground of a planet may rise over its body (rims, dunes, spires).
pub const RELIEF: f32 = 32.0;
/// The fastest a vehicle goes in the open space, in blocks per second; among the asteroids and
/// in the air, `MAX_VEHICLE_SPEED`.
pub const SPACE_SPEED: f32 = 120.0;
/// How hard one who goes too fast for where it is is braked, in blocks per second squared
/// (`Solar::eased`).
const EASING: f32 = 60.0;
/// How far over the Earth's frame the open space slows one down for it.
const EARTH_APPROACH: f32 = 240.0;
/// The push back inward past the edge of the open space (`Solar::push_back`): what it gains per
/// block, its most, in blocks per second squared, and the speed inward from which it stops.
pub const EDGE_PUSH: f32 = 0.2;
const EDGE_MOST: f32 = 80.0;
const EDGE_SPEED: f32 = 20.0;
/// How far over the floor of the open space its edge starts: a traveller at `SPACE_SPEED` is
/// stopped before the heights of the planets' homes, which are another place.
const FLOOR_MARGIN: f32 = 400.0;
/// How far from the place a traveller was last seen at `crossing_between` takes it to have
/// crossed.
const CROSSED_NEAR: f32 = 200.0;

/// The time of the planets at a real-time tick: that of the server's world, and parts of a tick
/// of it. Kept by the map (`ChunkMap::planet_clock`) and sent when it changes, so that the
/// client finds the planets where the server does, at the tick it simulates or draws.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanetClock {
    /// The day stands still at this tick of the world.
    Still(u64),
    /// The day goes: the time is `(tick + shift) / WORLD_TICK_RATIO`.
    Running { shift: i64 },
}

impl Default for PlanetClock {
    fn default() -> Self {
        Self::Running { shift: 0 }
    }
}

impl PlanetClock {
    /// The clock of a world whose world tick `world` runs at the real-time tick `tick`.
    pub fn running(world: u64, tick: u64) -> Self {
        Self::Running {
            shift: world as i64 * WORLD_TICK_RATIO as i64 - tick as i64,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }

    /// The time at the real-time tick `tick`, or at a part of one.
    pub fn at(&self, tick: f64) -> f64 {
        match *self {
            Self::Still(world) => world as f64,
            Self::Running { shift } => (tick + shift as f64) / WORLD_TICK_RATIO as f64,
        }
    }
}

/// A circle around the Earth: its `radius` in blocks, the `axis` it turns around (a unit, the
/// right-hand way), the ticks of a turn, and the share of a turn it has made at tick 0.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub radius: f32,
    pub axis: Vec3,
    pub period: i64,
    pub phase: f32,
}

impl Orbit {
    /// Where on it one is at `time`, from the middle of the Earth.
    pub fn at(&self, time: f64) -> Vec3 {
        self.turned(time) * (Vec3::Z * self.radius)
    }

    /// How fast one goes on it at `time`, in blocks per second of a running clock.
    pub fn velocity(&self, time: f64) -> Vec3 {
        let rate = TAU * TICKS_PER_SECOND as f32 / self.period as f32;
        self.axis.cross(self.at(time)) * rate
    }

    fn turned(&self, time: f64) -> Quat {
        let turns = (time / self.period as f64).rem_euclid(1.0) as f32 + self.phase;
        Quat::from_rotation_arc(Vec3::X, self.axis) * Quat::from_rotation_x(turns * TAU)
    }
}

/// How the surface of a planet is painted from afar.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    /// Bowls with raised rims (the moon).
    Craters,
    /// Long dunes and canyons.
    Dunes,
    /// Cracked plates.
    Cracks,
}

/// A planet, or the moon: its body where its blocks are, and its orbit.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Planet {
    /// Its name: `planet.<id>` in the languages.
    pub id: String,
    /// Its ball and its gravity, at its home.
    pub body: Body,
    pub orbit: Orbit,
    /// The density of the air on its ground (1 the Earth's), thinning to none at the end of its
    /// field.
    pub air: f32,
    /// The blocks whose map colours paint it from afar: its ground, its patches, its poles.
    pub ground: BlockId,
    pub patches: BlockId,
    pub poles: BlockId,
    pub terrain: Terrain,
}

impl Planet {
    /// How far from its middle its frame goes.
    pub fn domain(&self) -> f32 {
        self.body.reach() + DOMAIN_MARGIN
    }

    /// The density of its air at `point`, near its home.
    pub fn air_at(&self, point: Vec3) -> f32 {
        let high = self.body.norm(point) - self.body.half;
        let thick = self.body.reach() - self.body.half;
        self.air * (1.0 - high / thick).clamp(0.0, 1.0)
    }
}

/// A ring of asteroids around the Earth: between two distances from its middle, and within
/// `half_width` of the plane across `axis` (a unit).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Belt {
    pub inner: f32,
    pub outer: f32,
    pub half_width: f32,
    pub axis: Vec3,
}

impl Belt {
    /// Whether a ball of radius `margin` around `from`, from the middle of the Earth, may hold
    /// some of it.
    pub fn near(&self, from: Vec3, margin: f32) -> bool {
        let aside = from.dot(self.axis);
        let out = (from - self.axis * aside).length();
        aside.abs() <= self.half_width + margin
            && out >= self.inner - margin
            && out <= self.outer + margin
    }
}

/// Which frame a point of the map lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Frame {
    Earth,
    Space,
    /// Around the planet of that rank in `Solar::planets`.
    Planet(usize),
}

/// The solar system of a world, as a worldgen pack declares it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Solar {
    /// The radius of the ball of the Earth at the level of the sea.
    pub earth: f32,
    /// The height over which one leaves the world for the open space, and the one under which
    /// the sky is the one everybody sees from the ground: between them, it turns (`view`).
    pub ceiling: i32,
    pub sky: i32,
    /// The middle of the Earth in the open space, in the map.
    pub centre: Vec3,
    /// How far from it the open space goes.
    pub edge: f32,
    /// The height of the map over which the open space is.
    pub floor: i32,
    pub planets: Vec<Planet>,
    pub belt: Option<Belt>,
}

/// Where a point of the map is in space: its place in the coordinates of the open space, and
/// how the axes of its frame are turned there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub at: Vec3,
    pub turn: Quat,
}

impl View {
    /// Where the point `place` of the open space is seen from `eye`, a point of the map whose
    /// view this is.
    pub fn seen(&self, eye: Vec3, place: Vec3) -> Vec3 {
        eye + self.turn.inverse() * (place - self.at)
    }

    /// A direction of space, in the frame of the point.
    pub fn direction(&self, way: Vec3) -> Vec3 {
        self.turn.inverse() * way
    }
}

/// The jump from a frame to another: what was at `from` goes to `to`, turned by `turn`, and
/// `boost` is added to its velocity, turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub from: Vec3,
    pub to: Vec3,
    pub turn: Quat,
    pub boost: Vec3,
}

impl Crossing {
    pub fn point(&self, at: Vec3) -> Vec3 {
        self.to + self.turn * (at - self.from)
    }

    pub fn velocity(&self, velocity: Vec3) -> Vec3 {
        self.turn * velocity + self.boost
    }

    /// The way back.
    pub fn inverse(&self) -> Self {
        let turn = self.turn.inverse();
        Self {
            from: self.to,
            to: self.from,
            turn,
            boost: turn * -self.boost,
        }
    }
}

impl Solar {
    /// Why this system does not hold together, if it does not: a number that is none, frames
    /// that meet, a planet whose orbit leaves the open space or goes through the Earth.
    pub fn check(&self) -> Result<(), String> {
        let sound = |numbers: &[f32]| numbers.iter().all(|n| n.is_finite());
        if !sound(&[self.earth, self.edge]) || !self.centre.is_finite() || self.earth < 100.0 {
            return Err("its Earth is no ball".into());
        }
        if self.sky >= self.ceiling - 50 || self.ceiling <= SEA_LEVEL {
            return Err(format!(
                "its ceiling {} is not well over its sky {}",
                self.ceiling, self.sky
            ));
        }
        let floor = self.floor as f32;
        if self.centre.y - self.shell() <= floor {
            return Err(format!("its Earth is under its open space, at {floor}"));
        }
        for (rank, planet) in self.planets.iter().enumerate() {
            let told = |why: &str| Err(format!("its planet {} {why}", planet.id));
            let orbit = planet.orbit;
            if !sound(&[orbit.radius, orbit.phase, planet.air]) || orbit.period < 1 {
                return told("has no orbit");
            }
            let size = planet.domain() + SLACK;
            let home = planet.body.middle();
            if home.y + size >= floor || home.y - size <= self.ceiling as f32 + HYSTERESIS {
                return told("has its home out of the heights between the ceiling and the space");
            }
            if orbit.radius + size > self.edge || orbit.radius - size < self.shell() {
                return told("goes out of the open space, or through the Earth");
            }
            // the lowest it goes on a circle across its axis
            let lowest = orbit.radius * (1.0 - orbit.axis.y * orbit.axis.y).max(0.0).sqrt();
            if self.centre.y - lowest - size <= floor {
                return told("goes under the open space");
            }
            for other in &self.planets[rank + 1..] {
                let apart = size + other.domain() + SLACK;
                if other.body.middle().distance(home) < apart {
                    return told(&format!("has its home in that of {}", other.id));
                }
                if (other.orbit.radius - orbit.radius).abs() < apart {
                    return told(&format!("may meet {} on its orbit", other.id));
                }
            }
        }
        Ok(())
    }

    /// The frame the point `at` of the map lies in.
    pub fn frame_of(&self, at: Vec3) -> Frame {
        if at.y >= self.floor as f32 {
            return Frame::Space;
        }
        let home = self.planets.iter().position(|planet| {
            let reach = planet.domain() + SLACK;
            planet.body.middle().distance_squared(at) < reach * reach
        });
        home.map_or(Frame::Earth, Frame::Planet)
    }

    pub fn planet(&self, frame: Frame) -> Option<&Planet> {
        match frame {
            Frame::Planet(rank) => self.planets.get(rank),
            _ => None,
        }
    }

    /// The middle of a planet in the open space at `time`.
    pub fn place(&self, planet: &Planet, time: f64) -> Vec3 {
        self.centre + planet.orbit.at(time)
    }

    /// The square of the land around the column `(x, z)`, that the Earth is wrapped from for
    /// who leaves it there: its middle is the top of the ball. A traveller keeps it until it
    /// leaves the Earth again.
    pub fn anchor_of(x: f32, z: f32) -> IVec2 {
        (Vec2::new(x, z) / ANCHOR as f32).round().as_ivec2()
    }

    /// The way from the middle of the Earth to the column `(x, z)` for a traveller of `anchor`:
    /// the land is wrapped around the ball from the top, a block of the sea a block of the ball.
    pub fn way_to_column(&self, column: Vec2, anchor: IVec2) -> Vec3 {
        self.wrapped(column, anchor, 1.0) * Vec3::Y
    }

    /// The column under the way `way` (a unit) from the middle of the Earth: the other way
    /// round.
    pub fn column_under(&self, way: Vec3, anchor: IVec2) -> Vec2 {
        let aside = Vec2::new(way.x, way.z);
        let angle = aside.length().atan2(way.y);
        let toward = aside.try_normalize().unwrap_or(Vec2::X);
        (anchor * ANCHOR).as_vec2() + toward * (angle * self.earth)
    }

    /// How the land at `column` is turned on the ball, `share` of the whole way.
    fn wrapped(&self, column: Vec2, anchor: IVec2, share: f32) -> Quat {
        let aside = column - (anchor * ANCHOR).as_vec2();
        let Some(toward) = aside.try_normalize() else {
            return Quat::IDENTITY;
        };
        // what lies toward +x leans toward +x: a turn around -z
        let axis = Vec3::new(toward.y, 0.0, -toward.x);
        Quat::from_axis_angle(axis, aside.length() / self.earth * share)
    }

    /// How much of its turn on the ball the sky of the Earth at the height `y` has made: none up
    /// to `sky`, all of it from a little under the ceiling.
    pub fn wrapping(&self, y: f32) -> f32 {
        let (low, high) = (self.sky as f32, self.ceiling as f32 - 50.0);
        let t = ((y - low) / (high - low)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Where the point `at` of the map is in space at `time`, for a traveller of `anchor`. From
    /// the ground, all see the sky from the top of the ball; climbing, it turns until it is the
    /// one over that land.
    pub fn view(&self, at: Vec3, time: f64, anchor: IVec2) -> View {
        match self.frame_of(at) {
            Frame::Space => View {
                at,
                turn: Quat::IDENTITY,
            },
            Frame::Planet(rank) => {
                let planet = &self.planets[rank];
                View {
                    at: self.place(planet, time) + at - planet.body.middle(),
                    turn: Quat::IDENTITY,
                }
            }
            Frame::Earth => {
                let turn = self.wrapped(Vec2::new(at.x, at.z), anchor, self.wrapping(at.y));
                let high = self.earth + at.y - SEA_LEVEL as f32;
                View {
                    at: self.centre + turn * (Vec3::Y * high),
                    turn,
                }
            }
        }
    }

    /// The distance from the middle of the Earth at which its frame ends.
    fn shell(&self) -> f32 {
        self.earth + (self.ceiling - SEA_LEVEL) as f32
    }

    /// The jump to another frame that a traveller at `at` makes at `time`, if it left its own.
    /// `running` is whether the clock goes: in a world whose day stands still, so do the
    /// planets. `anchor` is its Earth, the one of the land under it while it is under the
    /// heights where the sky turns: changed any higher, the sky would jump.
    pub fn crossing(
        &self,
        at: Vec3,
        time: f64,
        running: bool,
        anchor: &mut IVec2,
    ) -> Option<Crossing> {
        let speed = |planet: &Planet| {
            if running {
                planet.orbit.velocity(time)
            } else {
                Vec3::ZERO
            }
        };
        match self.frame_of(at) {
            Frame::Earth => {
                let column = Vec2::new(at.x, at.z);
                // or teleported up there from afar
                let far = || column.distance((*anchor * ANCHOR).as_vec2()) > PI * self.earth;
                if at.y <= self.sky as f32 || far() {
                    *anchor = Self::anchor_of(at.x, at.z);
                }
                if at.y < self.ceiling as f32 + HYSTERESIS {
                    return None;
                }
                // whoever was higher (the old asteroids) leaves from the ceiling too
                let height = self.shell() + HYSTERESIS;
                let turn = self.wrapped(column, *anchor, 1.0);
                Some(Crossing {
                    from: at,
                    to: self.centre + turn * (Vec3::Y * height),
                    turn,
                    boost: Vec3::ZERO,
                })
            }
            Frame::Planet(rank) => {
                let planet = &self.planets[rank];
                let out = at - planet.body.middle();
                if out.length() < planet.domain() + HYSTERESIS {
                    return None;
                }
                Some(Crossing {
                    from: at,
                    to: self.place(planet, time) + out,
                    turn: Quat::IDENTITY,
                    boost: speed(planet),
                })
            }
            Frame::Space => {
                let out = at - self.centre;
                if out.length() < self.shell() {
                    let way = out.normalize_or(Vec3::Y);
                    let column = self.column_under(way, *anchor);
                    let turn = self.wrapped(column, *anchor, 1.0).inverse();
                    let y = SEA_LEVEL as f32 + out.length().max(self.earth) - self.earth;
                    return Some(Crossing {
                        from: at,
                        to: Vec3::new(column.x, y, column.y),
                        turn,
                        boost: Vec3::ZERO,
                    });
                }
                let planet = self.planets.iter().find(|planet| {
                    let domain = planet.domain();
                    self.place(planet, time).distance_squared(at) < domain * domain
                })?;
                Some(Crossing {
                    from: at,
                    to: planet.body.middle() + at - self.place(planet, time),
                    turn: Quat::IDENTITY,
                    boost: -speed(planet),
                })
            }
        }
    }

    /// The crossing by which a traveller seen about to be at `before` is at `after`, in another
    /// frame, at `time`, as one who was told only of the two places finds it: none where no
    /// crossing leads there, but a teleport.
    pub fn crossing_between(
        &self,
        before: Vec3,
        after: Vec3,
        time: f64,
        running: bool,
    ) -> Option<Crossing> {
        let speed = |planet: &Planet| {
            if running {
                planet.orbit.velocity(time)
            } else {
                Vec3::ZERO
            }
        };
        // the turn of the land under the way `out` from the middle of the Earth
        let turned = |out: Vec3| Quat::from_rotation_arc(Vec3::Y, out.normalize_or(Vec3::Y));
        let (from, turn, boost) = match (self.frame_of(before), self.frame_of(after)) {
            (Frame::Planet(rank), Frame::Space) => {
                let planet = &self.planets[rank];
                let from = planet.body.middle() + (after - self.place(planet, time));
                (from, Quat::IDENTITY, speed(planet))
            }
            (Frame::Space, Frame::Planet(rank)) => {
                let planet = &self.planets[rank];
                let from = self.place(planet, time) + (after - planet.body.middle());
                (from, Quat::IDENTITY, -speed(planet))
            }
            (Frame::Earth, Frame::Space) => {
                let out = after - self.centre;
                let y = SEA_LEVEL as f32 + out.length() - self.earth;
                (before.with_y(y), turned(out), Vec3::ZERO)
            }
            (Frame::Space, Frame::Earth) => {
                let out = before - self.centre;
                let high = self.earth + after.y - SEA_LEVEL as f32;
                let from = self.centre + out.normalize_or(Vec3::Y) * high;
                (from, turned(out).inverse(), Vec3::ZERO)
            }
            _ => return None,
        };
        // one leaves the Earth, and comes to it, at its ceiling
        let earth = [(from, before), (after, after)]
            .into_iter()
            .find(|(_, at)| self.frame_of(*at) == Frame::Earth);
        let near = from.distance(before) < CROSSED_NEAR
            && earth.is_none_or(|(at, _)| (at.y - self.ceiling as f32).abs() < CROSSED_NEAR);
        near.then_some(Crossing {
            from,
            to: after,
            turn,
            boost,
        })
    }

    /// The push back inward, in blocks per second squared, on what goes at `velocity` at `at`
    /// past the edge of the open space: the sphere around the Earth, and the floor under it.
    pub fn push_back(&self, at: Vec3, velocity: Vec3) -> Vec3 {
        if self.frame_of(at) != Frame::Space {
            return Vec3::ZERO;
        }
        let out = at - self.centre;
        let push = |way: Vec3, past: f32| {
            if past <= 0.0 || velocity.dot(way) <= -EDGE_SPEED {
                return Vec3::ZERO;
            }
            -way * (past * EDGE_PUSH).min(EDGE_MOST)
        };
        push(out.normalize_or(Vec3::Y), out.length() - self.edge)
            + push(Vec3::NEG_Y, self.floor as f32 + FLOOR_MARGIN - at.y)
    }

    /// `velocity` at `at` after `delta` seconds, brought down toward `speed_limit` where it is
    /// over it.
    pub fn eased(&self, at: Vec3, velocity: Vec3, slow: f32, delta: f32) -> Vec3 {
        let speed = velocity.length();
        let limit = self.speed_limit(at, slow);
        if speed <= limit {
            return velocity;
        }
        velocity * ((speed - EASING * delta).max(limit) / speed)
    }

    /// The density of the air at `at`, where a planet has some; none out of the planets' homes.
    pub fn planet_air(&self, at: Vec3) -> Option<f32> {
        let planet = self.planet(self.frame_of(at))?;
        Some(planet.air_at(at))
    }

    /// Whether nothing was ever generated in the chunk at `chunk` (in chunks): open space far
    /// from the asteroids, or the space around a planet. A ship flies through it without
    /// waiting for it.
    pub fn is_open(&self, chunk: IVec3) -> bool {
        let size = CHUNK_SIZE as f32;
        let middle = (chunk.as_vec3() + 0.5) * size;
        let half_diagonal = size * 0.5 * 3f32.sqrt();
        match self.frame_of(middle) {
            Frame::Earth => middle.y > self.ceiling as f32 - size,
            Frame::Space => self
                .belt
                .is_none_or(|belt| !belt.near(middle - self.centre, half_diagonal + 32.0)),
            Frame::Planet(rank) => {
                let body = &self.planets[rank].body;
                body.middle().distance(middle) > body.half + RELIEF + half_diagonal
            }
        }
    }

    /// The fastest a vehicle goes at `at`: `slow` in the world, near a planet's ground and among
    /// the asteroids, whose chunks must load in time, and `SPACE_SPEED` in the open.
    pub fn speed_limit(&self, at: Vec3, slow: f32) -> f32 {
        let room = match self.frame_of(at) {
            Frame::Earth => 0.0,
            Frame::Space => {
                let out = at - self.centre;
                let earth = ((out.length() - self.shell()) / EARTH_APPROACH).clamp(0.0, 1.0);
                match &self.belt {
                    Some(belt) if belt.near(out, 64.0) => 0.0,
                    Some(belt) if belt.near(out, 192.0) => earth * 0.5,
                    _ => earth,
                }
            }
            Frame::Planet(rank) => {
                let planet = &self.planets[rank];
                let high = planet.body.middle().distance(at) - planet.body.reach();
                (high / DOMAIN_MARGIN).clamp(0.0, 1.0)
            }
        };
        slow + (SPACE_SPEED - slow).max(0.0) * room
    }
}

/// The orbit of a moon that shares the path of the sun across the sky (`sky_axis`), full on the
/// first day, and that falls behind it by a turn every `days` days: its phases are those of a
/// moon lit by the sun.
pub fn moon_orbit(radius: f32, days: u32) -> Orbit {
    let day = crate::DAY_DURATION_IN_TICKS as f64;
    let days = f64::from(days.max(2));
    Orbit {
        radius,
        axis: sky_axis(),
        period: (day * days / (days - 1.0)).round() as i64,
        phase: 0.5,
    }
}

/// How far the path of the sun leans toward -X.
pub const SKY_TILT_DEGREES: f32 = 30.0;

/// The axis the sky turns around: the sun is at `Z` at tick 0.
pub fn sky_axis() -> Vec3 {
    Quat::from_rotation_z(SKY_TILT_DEGREES * PI / 180.0) * Vec3::X
}

/// A solar system for the tests of what lives in it: the Earth, a moon going by and another
/// planet afar, with a ring between them.
#[doc(hidden)]
pub fn test_system() -> Solar {
    let planet = |id: &str, centre: IVec3, half: f32, orbit: Orbit| Planet {
        id: id.into(),
        body: Body {
            centre,
            half,
            strength: 0.4,
            round: true,
        },
        orbit,
        air: 0.0,
        ground: BlockId::Stone,
        patches: BlockId::Stone,
        poles: BlockId::Ice,
        terrain: Terrain::Craters,
    };
    Solar {
        earth: 1600.0,
        ceiling: 1600,
        sky: 400,
        centre: Vec3::new(0.0, 10_450.0, 0.0),
        edge: 12_800.0,
        floor: 4800,
        planets: vec![
            planet(
                "moon",
                IVec3::new(258, 4200, -757),
                192.0,
                moon_orbit(5200.0, 8),
            ),
            planet(
                "far",
                IVec3::new(-4000, 4100, 3000),
                240.0,
                Orbit {
                    radius: 7600.0,
                    axis: Vec3::Y,
                    period: 48_000,
                    phase: 0.2,
                },
            ),
        ],
        belt: Some(Belt {
            inner: 3700.0,
            outer: 4500.0,
            half_width: 250.0,
            axis: Vec3::Z,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE_DAY: f64 = crate::DAY_DURATION_IN_TICKS as f64;

    fn solar() -> Solar {
        test_system()
    }

    /// Where `at` is in space, exactly.
    fn in_space(solar: &Solar, at: Vec3, time: f64, anchor: IVec2) -> Vec3 {
        solar.view(at, time, anchor).at
    }

    #[test]
    fn a_system_whose_frames_meet_is_refused() {
        assert_eq!(solar().check(), Ok(()));
        let refused = |change: fn(&mut Solar)| {
            let mut changed = solar();
            change(&mut changed);
            changed.check().is_err()
        };
        assert!(refused(|solar| solar.planets[1].body.centre.y = 4700));
        assert!(refused(
            |solar| solar.planets[1].body.centre = solar.planets[0].body.centre
        ));
        assert!(refused(|solar| solar.planets[0].orbit.radius = 1700.0));
        assert!(refused(|solar| solar.planets[0].orbit.radius = 7500.0));
        assert!(refused(|solar| solar.planets[0].orbit.period = 0));
        assert!(refused(|solar| solar.planets[0].orbit.radius = f32::NAN));
        assert!(refused(|solar| solar.floor = 9000));
    }

    #[test]
    fn a_crossing_leads_to_the_same_place_of_space_and_is_not_undone_at_once() {
        let solar = solar();
        let time = 7_300.25;
        let moon = solar.planets[0].clone();
        let around = |distance: f32| moon.body.middle() + Vec3::new(0.6, 0.0, 0.8) * distance;
        let toward =
            |distance: f32| solar.place(&moon, time) + Vec3::new(0.48, -0.6, 0.64) * distance;
        for at in [
            Vec3::new(700.0, 1620.0, -900.0),
            around(moon.domain() + 20.0),
            toward(moon.domain() - 2.0),
            solar.centre + Vec3::new(0.6, 0.8, 0.0) * (solar.shell() - 2.0),
            solar.centre + Vec3::new(0.0, -0.8, 0.6) * (solar.shell() - 2.0),
        ] {
            let mut anchor = IVec2::ZERO;
            let crossing = solar
                .crossing(at, time, true, &mut anchor)
                .unwrap_or_else(|| panic!("{at} stays"));
            let after = crossing.point(at);
            assert_ne!(solar.frame_of(at), solar.frame_of(after), "{at}");
            let (before_there, after_there) = (
                in_space(&solar, at, time, anchor),
                in_space(&solar, after, time, anchor),
            );
            assert!(
                before_there.distance(after_there) < 5.0,
                "{at}: {before_there} then {after_there}"
            );
            let again = solar.crossing(after, time, true, &mut anchor);
            assert_eq!(again, None, "{at} comes back at once");
        }
    }

    #[test]
    fn the_stars_stand_still_through_every_crossing() {
        let solar = solar();
        let mut anchor = IVec2::ZERO;
        let star = Vec3::new(0.3, 0.9, -0.2).normalize();
        for at in [
            Vec3::new(-900.0, 1620.0, 400.0),
            solar.centre + Vec3::new(1.0, -0.3, 0.4).normalize() * (solar.shell() - 1.0),
        ] {
            let crossing = solar.crossing(at, 0.0, true, &mut anchor).expect("crosses");
            let before = solar.view(at, 0.0, anchor).direction(star);
            let after = solar.view(crossing.point(at), 0.0, anchor).direction(star);
            // what turned with the traveller sees it at the same place
            assert!((crossing.turn * before).distance(after) < 0.01, "{at}");
        }
    }

    #[test]
    fn the_land_left_straight_up_is_the_land_one_comes_back_to() {
        let solar = solar();
        for column in [
            Vec2::new(12.0, -40.0),
            Vec2::new(900.0, 1000.0),
            Vec2::new(-20_300.0, 9_700.0),
        ] {
            let mut anchor = IVec2::ZERO;
            let up = Vec3::new(column.x, 1617.0, column.y);
            let out = solar.crossing(up, 0.0, true, &mut anchor).unwrap();
            let out = out.point(up);
            let down = out - (out - solar.centre).normalize() * 40.0;
            let back = solar.crossing(down, 0.0, true, &mut anchor).unwrap();
            let back = back.point(down);
            let back = Vec2::new(back.x, back.z);
            assert!(back.distance(column) < 1.0, "{column} then {back}");
        }
    }

    /// The bug caught: the sky jumping as one leaves the Earth far from where it took off, its
    /// Earth wrapped anew from the land under it there.
    #[test]
    fn the_sky_goes_on_turning_smoothly_from_the_ground_to_the_open_space() {
        let solar = solar();
        let star = Vec3::new(0.4, 0.2, 0.7).normalize();
        let mut anchor = IVec2::ZERO;
        let mut at = Vec3::new(900.0, 70.0, 300.0);
        let mut seen = solar.view(at, 0.0, anchor).direction(star);
        loop {
            // it goes 3000 blocks aside as it climbs
            at += Vec3::new(2.0, 1.0, 0.0);
            let crossing = solar.crossing(at, 0.0, true, &mut anchor);
            let now = solar.view(at, 0.0, anchor).direction(star);
            assert!(now.distance(seen) < 0.02, "the sky jumps at {at}");
            seen = now;
            let Some(crossing) = crossing else { continue };
            let after = solar.view(crossing.point(at), 0.0, anchor).direction(star);
            assert!((crossing.turn * now).distance(after) < 0.01);
            break;
        }
    }

    #[test]
    fn a_crossing_is_found_again_from_where_it_led() {
        let solar = solar();
        let time = 7_300.25;
        let moon = solar.planets[0].clone();
        let out = Vec3::new(0.48, -0.6, 0.64);
        for at in [
            Vec3::new(700.0, 1620.0, -900.0),
            moon.body.middle() + out * (moon.domain() + 20.0),
            solar.place(&moon, time) + out * (moon.domain() - 2.0),
            solar.centre + out * (solar.shell() - 2.0),
        ] {
            let mut anchor = IVec2::ZERO;
            let made = solar.crossing(at, time, true, &mut anchor).unwrap();
            let after = made.point(at);
            let found = solar.crossing_between(at, after, time, true);
            let found = found.unwrap_or_else(|| panic!("{at} not found"));
            let beside = at + Vec3::new(3.0, -2.0, 4.0);
            assert!(found.point(beside).distance(made.point(beside)) < 5.0);
            assert!(found.turn.angle_between(made.turn) < 0.01, "{at}");
            assert!(found.boost.distance(made.boost) < 0.01, "{at}");
            let back = found.inverse();
            assert!(back.point(found.point(beside)).distance(beside) < 0.01);
            let going = Vec3::new(30.0, -8.0, 12.0);
            assert!(back.velocity(found.velocity(going)).distance(going) < 0.01);
            // a teleport is none
            let middle = match solar.frame_of(after) {
                Frame::Space => solar.centre,
                _ => after + Vec3::Y,
            };
            let away = after + (after - middle).normalize() * 500.0;
            assert_eq!(solar.crossing_between(away, at, time, true), None);
        }
    }

    #[test]
    fn past_the_edge_one_is_brought_back_without_being_thrown() {
        let solar = solar();
        let mut at = solar.centre + Vec3::X * (solar.edge - 10.0);
        let mut velocity = Vec3::X * SPACE_SPEED;
        let delta = 1.0 / 60.0;
        let mut farthest: f32 = 0.0;
        for _ in 0..60 * 120 {
            velocity += solar.push_back(at, velocity) * delta;
            at += velocity * delta;
            farthest = farthest.max(at.distance(solar.centre));
        }
        assert!(farthest < solar.edge + 600.0, "as far as {farthest}");
        assert!(at.distance(solar.centre) < solar.edge);
        assert!(velocity.length() < 30.0, "thrown back at {velocity}");
    }

    #[test]
    fn the_clock_of_the_planets_is_the_worlds_and_goes_between_its_ticks() {
        // the world tick 500 ran at the real-time tick 3000
        let clock = PlanetClock::running(500, 3000);
        assert_eq!(clock.at(3000.0), 500.0);
        assert_eq!(clock.at(3003.0), 501.0);
        assert!((clock.at(3001.5) - 500.5).abs() < 1e-9);
        assert_eq!(clock, PlanetClock::running(501, 3003), "it does not change");
        assert_eq!(PlanetClock::Still(77).at(9.0), 77.0);
    }

    #[test]
    fn falling_toward_the_earth_from_any_side_is_falling_down() {
        let solar = solar();
        let mut anchor = IVec2::new(2, -1);
        for way in [Vec3::Y, Vec3::X, Vec3::NEG_Z, Vec3::new(0.2, -0.9, 0.3)] {
            let way = way.normalize();
            let at = solar.centre + way * (solar.shell() - 1.0);
            let crossing = solar.crossing(at, 0.0, true, &mut anchor).unwrap();
            let fall = crossing.velocity(-way * 50.0);
            assert!(fall.distance(Vec3::NEG_Y * 50.0) < 0.1, "{way}: {fall}");
        }
    }

    #[test]
    fn one_who_lands_on_a_moving_planet_goes_along_with_it() {
        let solar = solar();
        let time = 31_000.5;
        let moon = &solar.planets[0];
        let mut anchor = IVec2::ZERO;
        let still = solar.place(moon, time) + Vec3::X * (moon.domain() - 1.0);
        let crossing = solar.crossing(still, time, true, &mut anchor).unwrap();
        let orbital = moon.orbit.velocity(time);
        assert!(orbital.length() > 5.0);
        assert!(crossing.velocity(orbital).length() < 0.01, "at rest on it");
        // the velocity is the way it goes
        let second = TICKS_PER_SECOND as f64;
        let moved = solar.place(moon, time + second * 0.5) - solar.place(moon, time - second * 0.5);
        assert!(moved.distance(orbital) < 0.1, "{moved} for {orbital}");
        // in a world whose day stands still, it does not move
        let crossing = solar.crossing(still, time, false, &mut anchor).unwrap();
        assert_eq!(crossing.boost, Vec3::ZERO);
    }

    #[test]
    fn the_moon_is_full_on_the_first_day_and_new_halfway_through_its_days() {
        let orbit = moon_orbit(5200.0, 8);
        let sun = |time: f64| {
            let turns = (time / ONE_DAY).fract() as f32;
            Quat::from_axis_angle(sky_axis(), turns * TAU)
                * Quat::from_rotation_arc(Vec3::X, sky_axis())
                * Vec3::Z
        };
        let facing = |time: f64| orbit.at(time).normalize().dot(sun(time));
        assert!(facing(0.0) < -0.999, "full");
        assert!(facing(4.0 * ONE_DAY) > 0.999, "new");
        assert!(facing(8.0 * ONE_DAY) < -0.999, "full again");
    }

    #[test]
    fn from_the_ground_everybody_sees_the_same_sky() {
        let solar = solar();
        let here = solar.view(Vec3::new(0.0, 70.0, 0.0), 0.0, IVec2::ZERO);
        let there = solar.view(Vec3::new(40_000.0, 70.0, -900.0), 0.0, IVec2::ZERO);
        assert_eq!(here, there);
    }

    #[test]
    fn a_ship_waits_for_the_chunks_of_the_asteroids_and_of_the_planets_only() {
        let solar = solar();
        let chunk = |at: Vec3| (at / CHUNK_SIZE as f32).floor().as_ivec3();
        let open = |at: Vec3| solar.is_open(chunk(at));
        let moon = solar.planets[0].body.middle();
        assert!(open(solar.centre + Vec3::X * 3300.0));
        assert!(!open(solar.centre + Vec3::X * 4100.0), "in the ring");
        assert!(!open(moon + Vec3::X * 190.0), "its ground");
        assert!(open(moon + Vec3::X * 300.0));
        assert!(!open(Vec3::new(0.0, 100.0, 0.0)), "the world");
        // and never goes fast there
        let slow = 60.0;
        assert_eq!(solar.speed_limit(moon + Vec3::X * 200.0, slow), slow);
        assert_eq!(
            solar.speed_limit(solar.centre + Vec3::X * 4100.0, slow),
            slow
        );
        assert!(solar.speed_limit(solar.centre + Vec3::X * 3300.0, slow) > slow);
    }
}
