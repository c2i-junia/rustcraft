//! The birds over the veils: a veil with a `flock` (`Veil::flock`) has that many birds flying a
//! loop over its sea, in the cells of its well it covers, from `LOW` to `HIGH` blocks over its
//! top. They fly as boids, each kept apart from, aligned with and drawn to its neighbours,
//! wheeling around the middle of those cells, and turned back at their edges. A flock is one
//! entity, its birds small dark V drawn by one mesh rebuilt each frame; it is despawned while
//! the camera is farther than `SEEN` blocks from where it flies, and its flight is pure
//! (`Flock::step`), deterministic from its seed.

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
const SIGHT: f32 = 14.;
const ROOM: f32 = 3.;

/// How strongly a bird keeps its room, flies as its neighbours do, goes to their middle and to
/// the middle of the whole flock, flies the flock's way around the middle of the flight, keeps to
/// the height it likes, and steadies its climb.
const SEPARATION: f32 = 6.;
const ALIGNMENT: f32 = 1.2;
const COHESION: f32 = 0.25;
const GATHER: f32 = 0.05;
const WHEEL: f32 = 0.5;
const LEVEL: f32 = 0.08;
const STEADY: f32 = 1.;

/// How far ahead a bird looks for the edge of the flight, in seconds, and how hard it turns from
/// it.
const LOOK_AHEAD: f32 = 2.5;
const EDGE_TURN: f32 = 5.;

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
    /// The middle of the cells it covers, which the birds wheel around.
    middle: Vec2,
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
        let top = f32::from(veil.top);
        Some(Self {
            well: well.clone(),
            bottom,
            low: top + LOW,
            high: top + HIGH,
            middle,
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
    /// The seconds flown, which beat the wings.
    time: f32,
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
    /// the flight: a step that would take it out of the cells covered is not taken, and it
    /// turns back; it is kept between `low` and `high`.
    pub fn step(&mut self, secs: f32) {
        let steps = (secs / MAX_STEP).ceil().max(1.) as usize;
        let dt = secs / steps as f32;
        for _ in 0..steps {
            self.step_once(dt);
        }
        self.time += secs;
    }

    fn step_once(&mut self, dt: f32) {
        let flight = &self.flight;
        let before = self.birds.clone();
        let flock_middle = before.iter().map(|bird| bird.at).sum::<Vec3>() / before.len() as f32;
        let middle_height = (flight.low + flight.high) / 2.;
        // the flock wheels as one around the middle of the flight, its way where it is
        let from_middle = flock_middle.xz() - flight.middle;
        let around = Vec2::new(-from_middle.y, from_middle.x).normalize_or_zero() * FASTEST;
        let around = around.extend(0.).xzy();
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
            // a bird that strayed comes back to the flock
            push += (flock_middle - bird.at) * GATHER;
            // wheeling around the middle of the flight, as birds circling over a valley
            push += (around - bird.velocity.with_y(0.)) * WHEEL;
            push.y += (middle_height - bird.at.y) * LEVEL - bird.velocity.y * STEADY;
            // turning from the edge ahead
            if !flight.covers((bird.at + bird.velocity * LOOK_AHEAD).xz()) {
                let open = flight.open_heading(bird.at.xz(), bird.velocity.xz());
                push += (open * FASTEST - bird.velocity.xz()).extend(0.).xzy() * EDGE_TURN;
            }
            let mut velocity = bird.velocity + push * dt;
            let speed = velocity.length().clamp(SLOWEST, FASTEST);
            velocity = velocity.normalize_or(Vec3::X) * speed;
            let mut at = bird.at + velocity * dt;
            if !flight.covers(at.xz()) {
                // back the way it came, which is over the flight
                at = bird.at.with_y(at.y);
                velocity = Vec3::new(-velocity.x, velocity.y, -velocity.z);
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

/// Where the birds of the veil of `well` fly, and how many there are: none without a veil or
/// with a veil of no birds.
fn flight_of(well: &SkyWell) -> Option<(Flight, usize)> {
    let count = well.veil.as_ref()?.flock;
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
            .run_if(in_state(GameState::Game)),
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
            assert_eq!(flock.birds.len(), 30);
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
}
