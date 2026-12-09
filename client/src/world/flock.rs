//! The birds over the veils: a veil with a `flock` (`Veil::flock`) has that many birds flying a
//! loop over its sea, in the cells of its well it covers, from `LOW` to `HIGH` blocks over its
//! top. They fly as boids, each kept apart from, aligned with and drawn to its neighbours: one
//! ball of birds that wheels around its own middle, one way then the other, while it roams in a
//! slow loop over the flight, and that steers clear of the edges of those cells (the wall, the
//! needles) before it meets them. A flock is one entity, its birds small dark V drawn by one
//! mesh rebuilt each frame; it is despawned while the camera is farther than `SEEN` blocks from
//! where it flies, and its flight is pure (`Flock::step`), deterministic from its seed.

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::NoFrustumCulling,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use shared::world::{splitmix64, SkyWell, Veil, SKY_WELL_STEP};

use crate::portal::PortalCamera;
use crate::state::{GameSet, GameState};
use crate::world::WorldSkyWells;

/// How far over the veil's top the birds fly, in blocks, at the least and at the most.
pub const LOW: f32 = 20.;
pub const HIGH: f32 = 110.;

/// How far from where a flock flies the camera sees it, in blocks: beyond, it is despawned.
pub const SEEN: f32 = 256.;

/// How fast a bird flies, in blocks a second, at the least and at the most.
const SLOWEST: f32 = 6.;
const FASTEST: f32 = 11.;

/// How far a bird sees its neighbours, and how near it lets them come, in blocks.
const SIGHT: f32 = 20.;
const ROOM: f32 = 5.;

/// How strongly a bird keeps its room, flies as its neighbours do, goes to their middle, to the
/// middle of the whole flock and to the point the flock roams around (at most `GATHER_MOST`
/// blocks a second² for the last), wheels around the flock's middle, keeps to the height it
/// likes, and steadies its climb.
const SEPARATION: f32 = 10.;
const ALIGNMENT: f32 = 1.;
const COHESION: f32 = 0.35;
const GATHER: f32 = 0.08;
const ROAM_PULL: f32 = 0.06;
const GATHER_MOST: f32 = 4.;
const WHEEL: f32 = 0.35;
const LEVEL: f32 = 0.08;
const STEADY: f32 = 1.;

/// How fast the point the flock roams around goes round the middle of the flight, in blocks a
/// second, and how far from that middle, a share of the mean distance of the cells from it.
const ROAM: f32 = 3.;
const ROAM_RADIUS: f32 = 0.6;

/// How long the flock wheels one way and then the other, in seconds.
const WHEEL_PERIOD: f32 = 40.;

/// How far ahead a bird looks for the edge of the flight, in seconds, and how hard it turns from
/// it.
const LOOK_AHEAD: f32 = 2.5;
const EDGE_TURN: f32 = 5.;

/// How far around it a bird keeps clear of the edge of the flight, in blocks, and how hard it
/// steers away from an edge that near.
const CLEARANCE: f32 = 10.;
const AVOID: f32 = 3.;

/// How far from its first bird the others start, in blocks.
const START_SPREAD: f32 = 12.;

/// How far from the camera, toward the middle of the flight, a flock starts, in blocks: where a
/// player who comes to the veil looks.
const MEET: f32 = 80.;

/// The longest step of the flight, in seconds: a long frame is flown in several.
const MAX_STEP: f32 = 0.05;

/// Half the span of a bird's wings, and the length of its body, in blocks.
const HALF_SPAN: f32 = 1.;
const LENGTH: f32 = 0.7;

/// How fast the wings beat, in radians a second, and how high they rise and fall, in blocks.
const BEAT: f32 = 11.;
const BEAT_HEIGHT: f32 = 0.3;

/// The colour of the birds, near black.
const COLOR: Color = Color::srgb(0.08, 0.08, 0.09);

/// A bird: where it is and its velocity, in blocks and blocks a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bird {
    pub at: Vec3,
    pub velocity: Vec3,
}

/// Where the birds of a veil fly: over the cells of its well whose surface is under the veil's
/// bottom, from `LOW` to `HIGH` blocks over its top.
#[derive(Clone, Debug)]
pub struct Flight {
    well: SkyWell,
    bottom: i32,
    pub low: f32,
    pub high: f32,
    /// The middle of the cells it covers, which the birds roam around.
    middle: Vec2,
    /// How far from `middle` the point the flock gathers at roams.
    roam: f32,
    /// The cells it covers, as columns of their middle.
    cells: Vec<Vec2>,
}

impl Flight {
    /// The flight over the veil of `well`; none without a veil, or a veil over no cell.
    pub fn of(well: &SkyWell) -> Option<Self> {
        let veil: &Veil = well.veil.as_ref()?;
        let bottom = i32::from(veil.bottom);
        let half = SKY_WELL_STEP as f32 / 2.;
        let cells: Vec<Vec2> = (0..well.size.x)
            .flat_map(|cx| (0..well.size.y).map(move |cz| IVec2::new(cx, cz)))
            .map(|cell| well.min + cell * SKY_WELL_STEP)
            .filter(|at| well.surface(at.x, at.y).is_some_and(|s| s < bottom))
            .map(|at| at.as_vec2() + half)
            .collect();
        if cells.is_empty() {
            return None;
        }
        let middle = cells.iter().sum::<Vec2>() / cells.len() as f32;
        let spread =
            cells.iter().map(|cell| cell.distance(middle)).sum::<f32>() / cells.len() as f32;
        let top = f32::from(veil.top);
        Some(Self {
            well: well.clone(),
            bottom,
            low: top + LOW,
            high: top + HIGH,
            middle,
            roam: spread * ROAM_RADIUS,
            cells,
        })
    }

    /// Whether the column of `at` is over a cell the flight covers.
    pub fn covers(&self, at: Vec2) -> bool {
        let column = at.floor().as_ivec2();
        self.well
            .surface(column.x, column.y)
            .is_some_and(|surface| surface < self.bottom)
    }

    /// Whether `at` is where the birds may be: over a cell covered, between `low` and `high`.
    pub fn holds(&self, at: Vec3) -> bool {
        self.covers(at.xz()) && (self.low..=self.high).contains(&at.y)
    }

    /// The heading nearest to `velocity`'s along which a bird at `at` still flies over the
    /// flight `LOOK_AHEAD` seconds on: turning a little more each time, to either side; back
    /// the way it came if none.
    fn open_heading(&self, at: Vec2, velocity: Vec2) -> Vec2 {
        let heading = velocity.normalize_or(Vec2::X);
        let ahead = velocity.length().max(SLOWEST) * LOOK_AHEAD;
        (1..=7)
            .flat_map(|turn| [1., -1.].map(|side| side * turn as f32 * std::f32::consts::PI / 8.))
            .map(|angle| Vec2::from_angle(angle).rotate(heading))
            .find(|open| self.covers(at + *open * ahead))
            .unwrap_or(-heading)
    }

    /// The point the flock gathers at after `secs` seconds from `phase`: going round `middle`
    /// at `ROAM` blocks a second, `roam` from it, or the middle of the cell covered nearest to
    /// that, at the middle height.
    fn roaming(&self, phase: f32, secs: f32) -> Vec3 {
        let angle = phase + secs * ROAM / self.roam.max(1.);
        let point = self.middle + Vec2::from_angle(angle) * self.roam;
        let cell = if self.covers(point) {
            point
        } else {
            *self
                .cells
                .iter()
                .min_by(|a, b| {
                    a.distance_squared(point)
                        .total_cmp(&b.distance_squared(point))
                })
                .expect("a flight covers a cell")
        };
        Vec3::new(cell.x, (self.low + self.high) / 2., cell.y)
    }

    /// The push away from the edges of the flight within `CLEARANCE` of the column `at`: from
    /// each of 8 directions where a column at half or all of it is not covered, harder nearer.
    fn clearance(&self, at: Vec2) -> Vec2 {
        let mut push = Vec2::ZERO;
        for k in 0..8 {
            let away = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4);
            for (reach, weight) in [(CLEARANCE / 2., 1.), (CLEARANCE, 0.5)] {
                if !self.covers(at + away * reach) {
                    push -= away * weight;
                    break;
                }
            }
        }
        push
    }

    /// How far `at` is from the box the flight lies in.
    fn distance(&self, at: Vec3) -> f32 {
        let min = self.well.min.as_vec2();
        let max = min + (self.well.size * SKY_WELL_STEP).as_vec2();
        let min = Vec3::new(min.x, self.low, min.y);
        let max = Vec3::new(max.x, self.high, max.y);
        at.distance(at.clamp(min, max))
    }
}

/// A number in `[0, 1)` from the state `rng`, which it moves on.
fn unit(rng: &mut u64) -> f32 {
    *rng = splitmix64(*rng);
    (*rng >> 40) as f32 / (1u64 << 24) as f32
}

/// A number in `[-1, 1)` from `rng`.
fn signed(rng: &mut u64) -> f32 {
    2. * unit(rng) - 1.
}

/// The birds of a veil and where they fly.
#[derive(Component, Clone, Debug)]
pub struct Flock {
    pub birds: Vec<Bird>,
    pub flight: Flight,
    /// The seconds flown, which beat the wings, move the point the flock roams around and turn
    /// its wheeling.
    time: f32,
    /// Where on its loop the roaming starts, and when the wheeling turns, in radians.
    phase: f32,
}

impl Flock {
    /// `count` birds over `flight`, all from `seed`, around the cell it covers nearest to a
    /// point `MEET` blocks from `eye` toward its middle: met by a camera at `eye`.
    pub fn new(flight: Flight, count: usize, seed: u64, eye: Vec2) -> Self {
        let mut rng = splitmix64(seed);
        let toward = flight.middle - eye;
        let meeting = eye + toward.normalize_or_zero() * toward.length().min(MEET);
        let cell = *flight
            .cells
            .iter()
            .min_by(|a, b| {
                a.distance_squared(meeting)
                    .total_cmp(&b.distance_squared(meeting))
            })
            .expect("a flight covers a cell");
        let height = flight.low + (flight.high - flight.low) * (0.3 + 0.4 * unit(&mut rng));
        let first = Vec3::new(cell.x, height, cell.y);
        let phase = unit(&mut rng) * std::f32::consts::TAU;
        let birds = (0..count)
            .map(|_| {
                // within the spread, over a cell covered
                let at = (0..8)
                    .map(|_| {
                        let offset =
                            Vec3::new(signed(&mut rng), signed(&mut rng), signed(&mut rng));
                        first + offset * START_SPREAD
                    })
                    .find(|at| flight.holds(*at))
                    .unwrap_or(first);
                let heading = unit(&mut rng) * std::f32::consts::TAU;
                let velocity = Vec3::new(heading.cos(), 0., heading.sin()) * SLOWEST;
                Bird { at, velocity }
            })
            .collect();
        Self {
            birds,
            flight,
            time: 0.,
            phase,
        }
    }

    /// The flock of `well`, from `seed`, met from the middle of its flight: none without a veil
    /// or with a veil of no birds.
    #[cfg(test)]
    pub fn of(well: &SkyWell, seed: u64) -> Option<Self> {
        let (flight, count) = flight_of(well)?;
        let middle = flight.middle;
        Some(Self::new(flight, count, seed, middle))
    }

    /// Flies the birds for `secs` seconds, in steps of at most `MAX_STEP`. A bird never leaves
    /// the flight: a step that would take it out of the cells covered turns along the edge, or
    /// is not taken and the bird turns back; it is kept between `low` and `high`.
    pub fn step(&mut self, secs: f32) {
        let steps = (secs / MAX_STEP).ceil().max(1.) as usize;
        let dt = secs / steps as f32;
        for _ in 0..steps {
            self.step_once(dt);
            self.time += dt;
        }
    }

    fn step_once(&mut self, dt: f32) {
        let flight = &self.flight;
        let before = self.birds.clone();
        let flock_middle = before.iter().map(|bird| bird.at).sum::<Vec3>() / before.len() as f32;
        let middle_height = (flight.low + flight.high) / 2.;
        let roaming = flight.roaming(self.phase, self.time);
        // the flock wheels around its own middle, one way, then slowly the other
        let wheel = (self.time * std::f32::consts::TAU / WHEEL_PERIOD + self.phase).sin();
        for (i, bird) in self.birds.iter_mut().enumerate() {
            let (mut apart, mut heading, mut centre, mut seen) =
                (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0);
            for (j, other) in before.iter().enumerate() {
                let offset = bird.at - other.at;
                let distance = offset.length();
                if j == i || distance > SIGHT {
                    continue;
                }
                if distance < ROOM {
                    apart += offset / distance.max(0.1).powi(2);
                }
                heading += other.velocity;
                centre += other.at;
                seen += 1;
            }
            let mut push = apart * SEPARATION;
            if seen > 0 {
                let seen = seen as f32;
                push += (heading / seen - bird.velocity) * ALIGNMENT;
                push += (centre / seen - bird.at) * COHESION;
            }
            // a bird that strayed comes back to the flock, and the flock to where it roams
            push += (flock_middle - bird.at) * GATHER;
            push += ((roaming - bird.at) * ROAM_PULL).clamp_length_max(GATHER_MOST);
            // wheeling around the flock's middle, as starlings over a reed bed
            let out = bird.at.xz() - flock_middle.xz();
            let around = Vec2::new(-out.y, out.x).normalize_or_zero() * FASTEST * wheel;
            push += (around - bird.velocity.xz()).extend(0.).xzy() * WHEEL * wheel.abs();
            push.y += (middle_height - bird.at.y) * LEVEL - bird.velocity.y * STEADY;
            // steering clear of the edges around, and turning from the edge ahead
            push += (flight.clearance(bird.at.xz()) * AVOID * FASTEST)
                .extend(0.)
                .xzy();
            if !flight.covers((bird.at + bird.velocity * LOOK_AHEAD).xz()) {
                let open = flight.open_heading(bird.at.xz(), bird.velocity.xz());
                push += (open * FASTEST - bird.velocity.xz()).extend(0.).xzy() * EDGE_TURN;
            }
            let mut velocity = bird.velocity + push * dt;
            let speed = velocity.length().clamp(SLOWEST, FASTEST);
            velocity = velocity.normalize_or(Vec3::X) * speed;
            let mut at = bird.at + velocity * dt;
            if !flight.covers(at.xz()) {
                // along the edge, turning as little as it can, or back the way it came, which
                // is over the flight: never held against the edge
                let along = [1., -1., 2., -2., 3., -3.]
                    .map(|turn| turn * std::f32::consts::FRAC_PI_4)
                    .into_iter()
                    .map(|angle| {
                        let flat = Vec2::from_angle(angle).rotate(velocity.xz());
                        Vec3::new(flat.x, velocity.y, flat.y)
                    })
                    .find(|turned| flight.covers((bird.at + *turned * dt).xz()));
                velocity = along.unwrap_or(Vec3::new(-velocity.x, velocity.y, -velocity.z));
                at = match along {
                    Some(turned) => bird.at + turned * dt,
                    None => bird.at.with_y(at.y),
                };
            }
            if at.y < flight.low || at.y > flight.high {
                at.y = at.y.clamp(flight.low, flight.high);
                velocity.y = 0.;
            }
            *bird = Bird { at, velocity };
        }
    }
}

/// The vertices of the birds of `flock`: four for each, its beak, the tips of its wings and its
/// tail, its wings beating.
fn bird_vertices(flock: &Flock) -> Vec<[f32; 3]> {
    let mut vertices = Vec::with_capacity(flock.birds.len() * 4);
    for (i, bird) in flock.birds.iter().enumerate() {
        let forward = bird.velocity.normalize_or(Vec3::X);
        let side = forward.cross(Vec3::Y).normalize_or(Vec3::Z);
        let beat = (flock.time * BEAT + i as f32 * 1.7).sin() * BEAT_HEIGHT;
        let wing =
            |sign: f32| bird.at - forward * LENGTH * 0.8 + side * HALF_SPAN * sign + Vec3::Y * beat;
        vertices.extend(
            [
                bird.at + forward * LENGTH * 0.6,
                wing(-1.),
                bird.at - forward * LENGTH * 0.3,
                wing(1.),
            ]
            .map(|v| v.to_array()),
        );
    }
    vertices
}

/// The mesh of `count` birds, two triangles each, a V from the beak to each wing tip and back
/// to the tail, its vertices placed by `bird_vertices`.
fn birds_mesh(flock: &Flock) -> Mesh {
    let count = flock.birds.len() as u32;
    let indices = (0..count)
        .flat_map(|bird| [0, 1, 2, 0, 2, 3].map(|i| bird * 4 + i))
        .collect();
    let vertices = bird_vertices(flock);
    let normals = vec![[0., 1., 0.]; vertices.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// Where the birds of the veil of `well` fly, and how many there are (at most
/// `Veil::MOST_BIRDS`, as the server already cuts them): none without a veil or with a veil of
/// no birds.
fn flight_of(well: &SkyWell) -> Option<(Flight, usize)> {
    let count = well.veil.as_ref()?.flock.min(Veil::MOST_BIRDS);
    if count == 0 {
        return None;
    }
    Some((Flight::of(well)?, usize::from(count)))
}

/// Which well of the world a flock flies over.
#[derive(Component)]
struct FlockOf(usize);

/// The birds of the veils, flown while in game.
pub fn flock_plugin(app: &mut App) {
    app.add_systems(
        Update,
        flock_system
            .after(GameSet::Camera)
            .run_if(in_state(GameState::Game))
            .run_if(crate::features::feature_enabled(
                shared::features::ids::ABYSS,
            )),
    );
}

/// The seed of the flock of the well of index `index` whose first cell is at `min`.
fn seed_of(index: usize, min: IVec2) -> u64 {
    splitmix64(0xB1_4D5 ^ index as u64 ^ ((min.x as u32 as u64) << 32 | min.y as u32 as u64))
}

/// Spawns the flock of each well with a veil of birds while the camera is within `SEEN` of its
/// flight and despawns it beyond, all of them again when the wells change, and flies them. The
/// flights are found once for the wells.
#[allow(clippy::too_many_arguments)]
fn flock_system(
    wells: Option<Res<WorldSkyWells>>,
    mut flights: Local<Vec<Option<(Flight, usize)>>>,
    time: Res<Time>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut flocks: Query<(Entity, &FlockOf, &mut Flock, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut material: Local<Option<Handle<StandardMaterial>>>,
    mut commands: Commands,
) {
    let changed = wells.as_ref().is_none_or(|wells| wells.is_changed());
    let eye = cameras.iter().next().map(GlobalTransform::translation);
    let mut flown = Vec::new();
    for (entity, of, mut flock, mesh) in &mut flocks {
        let seen = eye.is_some_and(|eye| flock.flight.distance(eye) <= SEEN);
        if changed || !seen {
            commands.entity(entity).despawn();
            continue;
        }
        flown.push(of.0);
        flock.step(time.delta_secs());
        if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, bird_vertices(&flock));
        }
    }
    if changed {
        *flights = wells
            .iter()
            .flat_map(|wells| wells.0.iter())
            .map(flight_of)
            .collect();
    }
    let (Some(wells), Some(eye)) = (wells, eye) else {
        return;
    };
    for (index, (well, flight)) in wells.0.iter().zip(flights.iter()).enumerate() {
        let Some((flight, count)) = flight else {
            continue;
        };
        if (!changed && flown.contains(&index)) || flight.distance(eye) > SEEN {
            continue;
        }
        let flock = Flock::new(flight.clone(), *count, seed_of(index, well.min), eye.xz());
        let material = material
            .get_or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color: COLOR,
                    unlit: true,
                    cull_mode: None,
                    ..default()
                })
            })
            .clone();
        commands.spawn((
            Name::new("Flock"),
            FlockOf(index),
            Mesh3d(meshes.add(birds_mesh(&flock))),
            MeshMaterial3d(material),
            flock,
            Transform::IDENTITY,
            Visibility::default(),
            // its birds move every frame, out of the bounds its mesh had when spawned
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            DespawnOnExit(GameState::Game),
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use bevy::state::app::StatesPlugin;

    const VEIL: Veil = Veil {
        top: -40,
        bottom: -90,
        flock: 30,
    };

    /// A well of 12 by 12 cells from `(-48, 16)` lowered under the veil's bottom in a ring, a
    /// cell lowered alone in a corner, one lowered over the bottom only, and the rest kept.
    fn well(veil: Option<Veil>) -> SkyWell {
        let size = 12;
        let mut surfaces = vec![SkyWell::KEEP; (size * size) as usize];
        for cx in 0..size {
            for cz in 0..size {
                let r = Vec2::new(cx as f32 - 5.5, cz as f32 - 5.5).length();
                if (2.0..5.5).contains(&r) {
                    surfaces[(cx * size + cz) as usize] = -200;
                }
            }
        }
        surfaces[0] = -150;
        surfaces[(size * size - 1) as usize] = -60;
        SkyWell {
            zones: Vec::new(),
            min: IVec2::new(-48, 16),
            size: IVec2::splat(size),
            surfaces,
            veil,
        }
    }

    #[test]
    fn a_bird_stays_over_the_veil_in_the_well() {
        let well = well(Some(VEIL));
        let top = f32::from(VEIL.top);
        for seed in 0..12u64 {
            let mut flock = Flock::of(&well, splitmix64(seed)).unwrap();
            assert_eq!(flock.birds.len(), usize::from(VEIL.flock));
            // random starts: anywhere over the flight, in any direction
            let mut rng = seed;
            for bird in &mut flock.birds {
                let cell =
                    flock.flight.cells[(unit(&mut rng) * flock.flight.cells.len() as f32) as usize];
                let offset = Vec2::new(signed(&mut rng), signed(&mut rng)) * 3.9;
                let y = top + LOW + (HIGH - LOW) * unit(&mut rng);
                bird.at = Vec3::new(cell.x + offset.x, y, cell.y + offset.y);
                bird.velocity =
                    Vec3::new(signed(&mut rng), signed(&mut rng), signed(&mut rng)) * FASTEST;
            }
            for step in 0..1000 {
                // frames of every length, a long one now and then
                let secs = if step % 97 == 0 {
                    0.4
                } else {
                    1. / 30. + 0.02 * unit(&mut rng)
                };
                flock.step(secs);
                for bird in &flock.birds {
                    let column = bird.at.xz().floor().as_ivec2();
                    let surface = well.surface(column.x, column.y);
                    assert!(
                        surface.is_some_and(|s| s < i32::from(VEIL.bottom)),
                        "seed {seed}, step {step}: {bird:?} over {surface:?}"
                    );
                    assert!(
                        ((top + 20.)..=(top + 110.)).contains(&bird.at.y),
                        "seed {seed}, step {step}: {bird:?}"
                    );
                }
            }
            // they fly, a flock
            let middle = flock.birds.iter().map(|b| b.at).sum::<Vec3>() / 30.;
            let near = flock
                .birds
                .iter()
                .filter(|b| b.at.distance(middle) < 40.)
                .count();
            assert!(near > 15, "seed {seed}: {near} near the middle");
        }
    }

    #[test]
    fn a_flock_flies_the_same_from_the_same_seed() {
        let fly = |seed| {
            let mut flock = Flock::of(&well(Some(VEIL)), seed).unwrap();
            for _ in 0..200 {
                flock.step(1. / 60.);
            }
            flock.birds
        };
        assert_eq!(fly(7), fly(7));
        assert_ne!(fly(7), fly(8));
    }

    #[test]
    fn a_flock_has_at_most_the_most_birds_of_a_veil() {
        let many = Veil {
            flock: u16::MAX,
            ..VEIL
        };
        let flock = Flock::of(&well(Some(many)), 1).unwrap();
        assert_eq!(flock.birds.len(), usize::from(Veil::MOST_BIRDS));
    }

    #[test]
    fn no_birds_without_a_veil_or_with_a_veil_of_none() {
        assert!(Flock::of(&well(None), 1).is_none());
        let none = Veil { flock: 0, ..VEIL };
        assert!(Flock::of(&well(Some(none)), 1).is_none());
        // nor over a veil that covers no cell
        let mut kept = well(Some(VEIL));
        kept.surfaces.fill(SkyWell::KEEP);
        assert!(Flock::of(&kept, 1).is_none());
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .insert_state(GameState::Game)
            .add_systems(Update, flock_system);
        app
    }

    fn flocks(app: &mut App) -> Vec<usize> {
        app.world_mut()
            .query::<&Flock>()
            .iter(app.world())
            .map(|flock| flock.birds.len())
            .collect()
    }

    #[test]
    fn a_flock_is_drawn_near_its_veil_only() {
        let mut app = app();
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                GlobalTransform::from_translation(Vec3::new(0., 0., 64.)),
            ))
            .id();
        let bare = SkyWell {
            min: IVec2::new(4000, 0),
            ..well(None)
        };
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(VEIL)), bare])));
        app.update();
        app.update();
        assert_eq!(flocks(&mut app), [30]);
        // its birds move, one mesh for them all
        let before = app
            .world_mut()
            .query::<&Flock>()
            .single(app.world())
            .unwrap()
            .birds
            .clone();
        app.update();
        let after = app
            .world_mut()
            .query::<&Flock>()
            .single(app.world())
            .unwrap()
            .birds
            .clone();
        assert_ne!(before, after);
        assert_eq!(
            app.world_mut().query::<&Mesh3d>().iter(app.world()).count(),
            1
        );
        // gone 260 blocks out, back within reach
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            GlobalTransform::from_translation(Vec3::new(0., 0., 112. + 260.));
        app.update();
        app.update();
        assert!(flocks(&mut app).is_empty());
        *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
            GlobalTransform::from_translation(Vec3::new(0., 300., 64.));
        app.update();
        app.update();
        assert_eq!(flocks(&mut app), [30]);
        // and none once the veil has no birds
        let none = Veil { flock: 0, ..VEIL };
        app.insert_resource(WorldSkyWells(Arc::from(vec![well(Some(none))])));
        app.update();
        app.update();
        assert!(flocks(&mut app).is_empty());
    }

    /// A shaft 49 cells wide lowered under the veil, but for six needles, of `flock` birds.
    fn shaft(flock: u16) -> SkyWell {
        let size = 52;
        let needles = [
            (5., 2., 3.2),
            (-11., -1., 2.),
            (1., -12., 2.),
            (13., 9., 1.5),
            (-8., 12., 1.8),
            (14., -6., 1.4),
        ];
        let mut surfaces = vec![SkyWell::KEEP; (size * size) as usize];
        for cx in 0..size {
            for cz in 0..size {
                let at = Vec2::new(cx as f32 - 25.5, cz as f32 - 25.5);
                let clear = needles
                    .iter()
                    .all(|&(x, z, r)| at.distance(Vec2::new(x, z)) > r);
                if at.length() < 24.5 && clear {
                    surfaces[(cx * size + cz) as usize] = -250;
                }
            }
        }
        SkyWell {
            zones: Vec::new(),
            min: IVec2::new(-208, -208),
            size: IVec2::splat(size),
            surfaces,
            veil: Some(Veil { flock, ..VEIL }),
        }
    }

    #[test]
    fn a_flock_flies_as_one_ball_that_roams_and_is_never_held_at_an_edge() {
        for seed in 0..2u64 {
            let (flight, count) = flight_of(&shaft(60)).unwrap();
            // met from the lip, as a player does
            let mut flock = Flock::new(flight, count, splitmix64(seed), Vec2::new(0., 190.));
            let mut rng = seed;
            let mut before: Vec<Vec3> = flock.birds.iter().map(|bird| bird.at).collect();
            let mut middles = Vec::new();
            for window in 0..60 {
                // 2 seconds of frames of every length
                let mut flown = 0.;
                while flown < 2. {
                    let secs = 1. / 30. + 0.02 * unit(&mut rng);
                    flock.step(secs);
                    flown += secs;
                }
                let now: Vec<Vec3> = flock.birds.iter().map(|bird| bird.at).collect();
                let middle = now.iter().sum::<Vec3>() / count as f32;
                // no bird held in place against a needle or the wall, once out of the burst
                // of the start
                for (bird, (a, b)) in before.iter().zip(&now).enumerate() {
                    assert!(
                        window < 2 || a.xz().distance(b.xz()) > 3.,
                        "seed {seed}, window {window}: bird {bird} held at {b}"
                    );
                }
                // one ball, not a stream: the birds near their middle
                if window >= 5 {
                    let spread =
                        now.iter().map(|at| at.distance(middle)).sum::<f32>() / count as f32;
                    assert!(
                        spread < 15.,
                        "seed {seed}, window {window}: spread {spread}"
                    );
                }
                middles.push(middle);
                before = now;
            }
            // and it roams over the shaft, not on one spot
            let far = middles
                .iter()
                .map(|a| {
                    middles
                        .iter()
                        .map(|b| a.xz().distance(b.xz()))
                        .fold(0., f32::max)
                })
                .fold(0., f32::max);
            assert!(far > 100., "seed {seed}: it roams {far} blocks across");
        }
    }
}
