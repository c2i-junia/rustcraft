//! Probes A and B of the terrain study (`perf/terrain`): where the triangles of a large render
//! distance are, and how many a coarser level of detail would leave. `cargo test` skips them;
//! run them in release, one at a time, with no GPU work going on:
//!
//! ```sh
//! # the chunks a game holds: an N64 run of the rim bench, with the probe dumping them
//! RUN_ENV="RUSTCRAFT_PERF_DUMP=$PWD/target/bench/n64.dump" scripts/bench-rim/run.sh N64 BIN OUT
//! CENSUS_DUMP=$PWD/target/bench/n64.dump CENSUS_VIEW=OUT/probe.jsonl \
//! CENSUS_SAVE="$PWD/target/bench/base_nomobs/game/saves/Abyss test" BENCH_LABEL=census \
//!   cargo test -p client --release census_ -- --ignored --nocapture --test-threads 1
//! ```
//!
//! They take the box of chunks the game holds at render distance `CENSUS_RD` (64) around the
//! player of the save, mesh it as the game does (`chunk_faces` with `Merge::On`, smooth light,
//! the light outside the box guessed from the seed's terrain) and class every face the meshes
//! hold (`FaceObserver`). `census_rim` writes `<label>-census.json` and `census_lod`
//! `<label>-census-lod.json` into `BENCH_OUT`.
//!
//! The chunks are those of `CENSUS_DUMP` (`RUSTCRAFT_PERF_DUMP`), else those of the save, where
//! a missing chunk is air. The save is not what the game holds: in the owner's world it has
//! about 22 k lianas per group in the shaft that the client does not, 2.3 M triangles more.
//! With the dump the census meets the game's counts to 0.01 %.
//!
//! `CENSUS_VIEW` is a `probe.jsonl` of the perf probe (`RUSTCRAFT_PERF`): its last scene line
//! gives the view, the frustum and the window of the faces "in the frustum" and of the occlusion
//! emulation (A3); several, separated by `:`, are each emulated (the classes use the first).
//! `CENSUS_SHAFT=x,z` sets the centre of the shaft.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::math::primitives::{HalfSpace, ViewFrustum};
use bevy::math::DVec2;
use bevy::prelude::*;
use serde_json::{json, Value};
use shared::world::{BlockData, BlockDirection, BlockId, BlockTransparency, Chunk, ChunkMap};
use shared::CHUNK_SIZE;

use super::bench::{tiles, write_results};
use super::lighting::{LightVolume, TerrainPrior, TerrainSurfaces};
use super::meshing::{
    observed_chunk_faces, BlockLooks, FaceEvent, FaceObserver, Lighting, Merge, RectEvent, Unmerged,
};
use super::render::{group_distance, is_buried, Shading};
use crate::world::{group_chunks, group_of};

/// The vertical render distance at every horizontal one (`MAX_VERTICAL_RENDER_DISTANCE`).
const VERTICAL: i32 = 8;
/// What a face of the census is, by triangles: the first is a merged rectangle, the others the
/// reasons a face stays one square (`Unmerged`), in their order.
const KINDS: [&str; 8] = [
    "merged",
    "off",
    "inset",
    "turned",
    "cracked",
    "sloped_liquid",
    "sway",
    "uneven_light",
];
const RINGS: [&str; 4] = ["0-16", "16-32", "32-48", "48-64"];
const DIRECTIONS: [&str; 6] = ["+x", "-x", "+y", "-y", "+z", "-z"];
/// How far from the centre of the shaft a column belongs to it, in blocks.
const SHAFT_RADIUS: f32 = 240.;
/// How far below the surface of its column a face is "deep".
const DEEP: i32 = 8;

/// The terrain the light of the cells outside the loaded chunks is guessed from: the generated
/// terrain of the save's seed, as the game guesses it (without the pack's sky wells), or with
/// `CENSUS_PRIOR=none` nothing (every such cell lets light through).
static SURFACES: std::sync::OnceLock<Option<std::sync::Arc<TerrainSurfaces>>> =
    std::sync::OnceLock::new();

fn prior() -> TerrainPrior {
    TerrainPrior::new(SURFACES.get().cloned().flatten())
}

fn seed(save: &Path) -> u32 {
    let text = std::fs::read_to_string(save.join("world.ron")).expect("world.ron");
    let at = text.find("seed:").expect("a seed");
    text[at..]
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .unwrap()
        .parse()
        .unwrap()
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(8, |n| n.get())
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

// ---------------------------------------------------------------- the world and its box

/// The box of chunks the game holds around the player.
#[derive(Clone, Copy)]
struct ChunkBox {
    player: IVec3,
    min: IVec3,
    max: IVec3,
}

impl ChunkBox {
    fn contains(&self, chunk: IVec3) -> bool {
        chunk.cmpge(self.min).all() && chunk.cmple(self.max).all()
    }

    fn positions(&self) -> Vec<IVec3> {
        let mut positions = Vec::new();
        for x in self.min.x..=self.max.x {
            for z in self.min.z..=self.max.z {
                for y in self.min.y..=self.max.y {
                    positions.push(IVec3::new(x, y, z));
                }
            }
        }
        positions
    }

    /// The Chebyshev distance in chunks from the player's column, as a ring.
    fn ring(&self, chunk: IVec3) -> usize {
        let d = (chunk.x - self.player.x)
            .abs()
            .max((chunk.z - self.player.z).abs());
        (d / 16).min(3) as usize
    }
}

/// The save's player: its eye (the camera) and its chunk.
fn player(save: &Path) -> Vec3 {
    let players = save.join("players");
    let file = std::fs::read_dir(&players)
        .expect("the save's players")
        .flatten()
        .find(|f| f.path().extension().is_some_and(|e| e == "ron"))
        .expect("a player");
    let text = std::fs::read_to_string(file.path()).unwrap();
    // translation: (x, y, z) of camera_transform
    let at = text.find("translation").expect("a camera");
    let numbers: Vec<f32> = text[at..]
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .filter(|s| !s.is_empty())
        .take(3)
        .map(|s| s.parse().unwrap())
        .collect();
    Vec3::new(numbers[0], numbers[1], numbers[2])
}

/// The content of the game and of its packs, as the server installs it.
fn install_content() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content/rustcraft");
    let (content, ..) =
        shared::content::Content::load_packs(&base, Some(shared::content::content()))
            .expect("the content files");
    shared::content::install(content);
}

struct World {
    map: ChunkMap,
    bounds: ChunkBox,
    missing: Value,
}

/// The chunks of the box from the save, on every core. A chunk missing from the save is air
/// (the server would generate it): how many are, by layer, and how many have ground above them.
fn load(save: &Path, eye: Vec3, rd: i32) -> World {
    let player = (eye / CHUNK_SIZE as f32).floor().as_ivec3();
    let bounds = ChunkBox {
        player,
        min: player - IVec3::new(rd, VERTICAL, rd),
        max: player + IVec3::new(rd, VERTICAL, rd),
    };
    let dir = save.join("chunks");
    let positions = bounds.positions();
    let dumped = env_path("CENSUS_DUMP").map(|path| read_dump(&path));
    let next = AtomicUsize::new(0);
    let read: Vec<(IVec3, Option<Chunk>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads())
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let start = next.fetch_add(512, Ordering::Relaxed);
                        if start >= positions.len() {
                            break out;
                        }
                        for pos in &positions[start..(start + 512).min(positions.len())] {
                            let chunk = match &dumped {
                                Some(chunks) => chunks.get(pos).cloned(),
                                None => server::read_chunk(&dir, *pos),
                            };
                            out.push((*pos, chunk));
                        }
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    let mut map = ChunkMap::default();
    let mut missing_by_layer: HashMap<i32, usize> = HashMap::new();
    let mut missing = Vec::new();
    for (pos, chunk) in read {
        match chunk {
            Some(chunk) => map.insert_chunk(pos, chunk),
            None => {
                *missing_by_layer.entry(pos.y).or_default() += 1;
                missing.push(pos);
            }
        }
    }
    // a missing chunk under a chunk that holds blocks is under the ground
    let under_ground = missing
        .iter()
        .filter(|pos| {
            (pos.y + 1..=bounds.max.y).any(|y| {
                map.chunk(pos.with_y(y))
                    .is_some_and(|chunk| !chunk.is_empty())
            })
        })
        .count();
    for pos in &missing {
        map.insert_chunk(*pos, Chunk::new());
    }
    let mut layers: Vec<_> = missing_by_layer.into_iter().collect();
    layers.sort();
    let missing = json!({
        "total": missing.len(),
        "by_layer": layers.iter().map(|(y, n)| json!([y, n])).collect::<Vec<_>>(),
        "under_ground": under_ground,
    });
    println!("census: {} chunks read, missing {missing}", positions.len());
    World {
        map,
        bounds,
        missing,
    }
}

/// The chunks a game held, as the perf probe dumps them (`RUSTCRAFT_PERF_DUMP`).
fn read_dump(path: &Path) -> HashMap<IVec3, Chunk> {
    let bytes = std::fs::read(path).expect("the dump of CENSUS_DUMP");
    let mut chunks = HashMap::new();
    let mut at = 0;
    let int = |at: usize| i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    while at < bytes.len() {
        let pos = IVec3::new(int(at), int(at + 4), int(at + 8));
        let len = int(at + 12) as usize;
        let chunk: Chunk = shared::payload_to_game_message(&bytes[at + 16..at + 16 + len])
            .expect("a chunk of the dump");
        chunks.insert(pos, chunk);
        at += 16 + len;
    }
    chunks
}

/// The highest opaque block of each column of the box (`i32::MIN` for none).
struct Surface {
    min: IVec2,
    width: i32,
    heights: Vec<i32>,
}

impl Surface {
    fn new(world: &World) -> Self {
        let b = world.bounds;
        let size = CHUNK_SIZE;
        let min = IVec2::new(b.min.x, b.min.z) * size;
        let width = (b.max.z - b.min.z + 1) * size;
        let columns_x = b.max.x - b.min.x + 1;
        let slab = (size * width) as usize;
        let mut heights = vec![i32::MIN; slab * columns_x as usize];
        std::thread::scope(|scope| {
            for (i, part) in heights.chunks_mut(slab).enumerate() {
                let cx = b.min.x + i as i32;
                let map = &world.map;
                scope.spawn(move || {
                    for cz in b.min.z..=b.max.z {
                        for cy in (b.min.y..=b.max.y).rev() {
                            let Some(chunk) = map.chunk(IVec3::new(cx, cy, cz)) else {
                                continue;
                            };
                            if chunk.is_empty() {
                                continue;
                            }
                            for lx in 0..size {
                                for lz in 0..size {
                                    let cell = (lx * width + (cz - b.min.z) * size + lz) as usize;
                                    if part[cell] != i32::MIN {
                                        continue;
                                    }
                                    for ly in (0..size).rev() {
                                        let opaque = chunk.get(IVec3::new(lx, ly, lz)).is_some_and(
                                            |block| {
                                                block.id.get_visibility()
                                                    == BlockTransparency::Solid
                                            },
                                        );
                                        if opaque {
                                            part[cell] = cy * size + ly;
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
        });
        Self {
            min,
            width,
            heights,
        }
    }

    fn at(&self, x: i32, z: i32) -> i32 {
        let (dx, dz) = (x - self.min.x, z - self.min.y);
        if dx < 0 || dz < 0 || dz >= self.width {
            return i32::MIN;
        }
        self.heights
            .get((dx * self.width + dz) as usize)
            .copied()
            .unwrap_or(i32::MIN)
    }

    /// The centroid of the columns whose surface is below y 0: the shaft.
    fn shaft_centre(&self) -> Vec2 {
        let (mut sum, mut n) = (DVec2::ZERO, 0u64);
        for (i, h) in self.heights.iter().enumerate() {
            if *h < 0 {
                let (dx, dz) = (i as i32 / self.width, i as i32 % self.width);
                sum += DVec2::new((self.min.x + dx) as f64, (self.min.y + dz) as f64);
                n += 1;
            }
        }
        if n == 0 {
            return Vec2::splat(f32::NAN);
        }
        (sum / n as f64).as_vec2()
    }
}

// ---------------------------------------------------------------- the view

#[derive(Clone)]
struct View {
    name: String,
    eye: Vec3,
    forward: Vec3,
    clip_from_world: Mat4,
    frustum: Frustum,
    size: UVec2,
}

/// The view of the last scene line of a probe file.
fn view(path: &Path) -> View {
    let text = std::fs::read_to_string(path).expect("the probe file of CENSUS_VIEW");
    let (line, scene) = text
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find_map(|l| {
            let scene = l.get("scene")?.clone();
            scene.get("frustum")?.as_array()?;
            Some((l, scene))
        })
        .expect("a scene line with a frustum (a probe from perf/terrain)");
    let floats = |v: &Value| -> Vec<f32> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap() as f32)
            .collect()
    };
    let clip = floats(&scene["clip_from_world"]);
    let planes: Vec<Vec<f32>> = scene["frustum"]
        .as_array()
        .unwrap()
        .iter()
        .map(floats)
        .collect();
    let half_spaces = std::array::from_fn(|i| HalfSpace::new(Vec4::from_slice(&planes[i])));
    let camera = &scene["camera"];
    let window = line
        .get("window")
        .and_then(|w| w.as_array())
        .map(|w| UVec2::new(w[0].as_u64().unwrap() as u32, w[1].as_u64().unwrap() as u32))
        .unwrap_or(UVec2::new(1280, 720));
    View {
        name: path
            .parent()
            .and_then(|p| p.file_name())
            .map_or("view".into(), |n| n.to_string_lossy().into_owned()),
        eye: Vec3::from_slice(&floats(&camera[0])),
        forward: Vec3::from_slice(&floats(&camera[1])),
        clip_from_world: Mat4::from_cols_slice(&clip),
        frustum: Frustum(ViewFrustum { half_spaces }),
        size: window,
    }
}

// ---------------------------------------------------------------- the census of the faces

/// Triangles, all and in the frustum of the first view (per face).
#[derive(Default, Clone, Copy)]
struct Tally([u64; 2]);

impl Tally {
    fn add(&mut self, triangles: u64, in_frustum: bool) {
        self.0[0] += triangles;
        if in_frustum {
            self.0[1] += triangles;
        }
    }

    fn merge(&mut self, other: &Tally) {
        self.0[0] += other.0[0];
        self.0[1] += other.0[1];
    }
}

/// What the census keeps of the faces of a chunk.
#[derive(Clone, Copy)]
struct ChunkTally {
    triangles: u64,
    vertices: u64,
    /// By direction (`direction_index`), of the faces that have one.
    directions: [u64; 6],
    /// Of the solid faces only, the box they span: the mesh's own box.
    min: Vec3,
    max: Vec3,
}

impl Default for ChunkTally {
    fn default() -> Self {
        Self {
            triangles: 0,
            vertices: 0,
            directions: [0; 6],
            min: Vec3::MAX,
            max: Vec3::MIN,
        }
    }
}

/// The classes of the solid triangles; a triangle is in any number of them.
/// - dark: every corner has no light of the sky nor of a block;
/// - deep: its block is more than `DEEP` under the surface of its column;
/// - edge: the cell in front of it is in a chunk outside the box (never loaded);
/// - shaft: its column is within `SHAFT_RADIUS` of the shaft's centre;
/// - back_facing: the eye is behind its plane;
/// - bucket_cullable_64 / _16: its 64³ section (a group by 4 chunk layers) or its 16³ chunk lies
///   wholly behind the planes of its direction: a mesh per direction there would be skipped;
/// - no_normal: inside its block (a plant), never back-facing;
/// - bottom_layer: in the lowest layer of chunks of the box;
/// - partial_merged: a merge input whose corners are not all on its side (none expected).
const CLASSES: [&str; 12] = [
    "dark",
    "deep",
    "dark_and_deep",
    "edge",
    "shaft",
    "back_facing",
    "bucket_cullable_64",
    "bucket_cullable_16",
    "no_normal",
    "bottom_layer",
    "partial_merged",
    "liquid",
];
const DARK: usize = 0;
const DEEP_: usize = 1;
const DARK_AND_DEEP: usize = 2;
const EDGE: usize = 3;
const SHAFT: usize = 4;
const BACK: usize = 5;
const BUCKET_64: usize = 6;
const BUCKET_16: usize = 7;
const NO_NORMAL: usize = 8;
const BOTTOM: usize = 9;
const PARTIAL: usize = 10;
const LIQUID: usize = 11;

#[derive(Default, Clone)]
struct Census {
    kinds: [Tally; KINDS.len()],
    classes: [Tally; CLASSES.len()],
    rings: [Tally; 4],
    ring_shaft: [Tally; 4],
    directions: [Tally; 6],
    rects: u64,
    rect_area: u64,
    /// Rectangles by area: 1, 2-3, 4-15, 16-63, 64-256.
    rect_areas: [u64; 5],
    merged_faces: u64,
    chunks: HashMap<IVec3, ChunkTally>,
    /// Triangles of the faces that stay one square, by block and by whether they are in the
    /// shaft.
    by_block: HashMap<(BlockId, bool), Tally>,
    /// Triangles of the variants (`Merge`): solid, by ring.
    variants: HashMap<&'static str, [u64; 4]>,
    meshed_chunks: u64,
}

impl Census {
    fn merge(&mut self, other: Census) {
        for (ours, theirs) in [
            (&mut self.kinds[..], &other.kinds[..]),
            (&mut self.classes[..], &other.classes[..]),
            (&mut self.rings[..], &other.rings[..]),
            (&mut self.ring_shaft[..], &other.ring_shaft[..]),
            (&mut self.directions[..], &other.directions[..]),
        ] {
            for (a, b) in ours.iter_mut().zip(theirs) {
                a.merge(b);
            }
        }
        self.rects += other.rects;
        self.rect_area += other.rect_area;
        for (a, b) in self.rect_areas.iter_mut().zip(other.rect_areas) {
            *a += b;
        }
        self.merged_faces += other.merged_faces;
        self.meshed_chunks += other.meshed_chunks;
        self.chunks.extend(other.chunks);
        for (k, v) in other.by_block {
            self.by_block.entry(k).or_default().merge(&v);
        }
        for (k, v) in other.variants {
            let e = self.variants.entry(k).or_default();
            for (a, b) in e.iter_mut().zip(v) {
                *a += b;
            }
        }
    }
}

/// What every face is classed against.
struct Context<'a> {
    bounds: ChunkBox,
    surface: &'a Surface,
    shaft: Vec2,
    view: &'a View,
}

/// One face or rectangle, as the census classes it.
struct Item<'a> {
    chunk: IVec3,
    /// `KINDS` index, `None` for a liquid (blended) face.
    kind: Option<usize>,
    triangles: u64,
    vertices: u64,
    min: Vec3,
    max: Vec3,
    normal: Option<IVec3>,
    /// A point of its plane.
    plane: Vec3,
    /// The block it is of (a rectangle: the block at its centre).
    cell: IVec3,
    lights: &'a [[u8; 4]],
}

fn direction_index(n: IVec3) -> usize {
    match (n.x, n.y, n.z) {
        (1, _, _) => 0,
        (-1, _, _) => 1,
        (_, 1, _) => 2,
        (_, -1, _) => 3,
        (_, _, 1) => 4,
        _ => 5,
    }
}

/// Whether the box from `lo` to `hi` lies wholly behind every plane of the faces along `n`
/// inside it, seen from `eye`.
fn behind(n: IVec3, lo: Vec3, hi: Vec3, eye: Vec3) -> bool {
    let axis = n.abs().max_position();
    if n[axis] > 0 {
        eye[axis] <= lo[axis]
    } else {
        eye[axis] >= hi[axis]
    }
}

struct Observer<'a> {
    census: &'a mut Census,
    context: &'a Context<'a>,
    chunk: IVec3,
}

impl Observer<'_> {
    fn add(&mut self, item: Item) {
        let c = self.context;
        let census = &mut *self.census;
        let t = item.triangles;
        let in_frustum = c
            .view
            .frustum
            .intersects_obb_identity(&Aabb::from_min_max(item.min, item.max));
        let Some(kind) = item.kind else {
            census.classes[LIQUID].add(t, in_frustum);
            return;
        };
        census.kinds[kind].add(t, in_frustum);
        let entry = census.chunks.entry(item.chunk).or_default();
        entry.triangles += t;
        entry.vertices += item.vertices;
        entry.min = entry.min.min(item.min);
        entry.max = entry.max.max(item.max);
        if let Some(n) = item.normal {
            entry.directions[direction_index(n)] += t;
        }

        let dark = item.lights.iter().all(|l| l[0] == 0 && l[1] == 0);
        let deep = item.cell.y < c.surface.at(item.cell.x, item.cell.z).saturating_sub(DEEP);
        let shaft = item.cell.xz().as_vec2().distance(c.shaft) <= SHAFT_RADIUS;
        let ring = c.bounds.ring(item.chunk);
        let classes = &mut census.classes;
        let mut class = |i: usize, is: bool| {
            if is {
                classes[i].add(t, in_frustum);
            }
        };
        class(DARK, dark);
        class(DEEP_, deep);
        class(DARK_AND_DEEP, dark && deep);
        class(SHAFT, shaft);
        class(BOTTOM, item.chunk.y == c.bounds.min.y);
        class(NO_NORMAL, item.normal.is_none());
        census.rings[ring].add(t, in_frustum);
        if shaft {
            census.ring_shaft[ring].add(t, in_frustum);
        }
        let Some(n) = item.normal else {
            return;
        };
        census.directions[direction_index(n)].add(t, in_frustum);
        let front = item.cell + n;
        let front_chunk = front.div_euclid(IVec3::splat(CHUNK_SIZE));
        let eye = c.view.eye;
        let size = CHUNK_SIZE as f32;
        let chunk_lo = item.chunk.as_vec3() * size;
        let classes = &mut census.classes;
        if !c.bounds.contains(front_chunk) {
            classes[EDGE].add(t, in_frustum);
        }
        if n.as_vec3().dot(eye - item.plane) <= 0. {
            classes[BACK].add(t, in_frustum);
        }
        if behind(n, chunk_lo, chunk_lo + size, eye) {
            classes[BUCKET_16].add(t, in_frustum);
        }
        let group = column_group(item.chunk);
        let section_lo = Vec3::new(
            group.x as f32 * 64.,
            item.chunk.y.div_euclid(4) as f32 * 64.,
            group.y as f32 * 64.,
        );
        if behind(n, section_lo, section_lo + 64., eye) {
            classes[BUCKET_64].add(t, in_frustum);
        }
    }
}

impl FaceObserver for Observer<'_> {
    fn face(&mut self, face: &FaceEvent) {
        let kind = match face.unmerged {
            // a merge input: counted with its rectangle
            None => {
                self.census.merged_faces += 1;
                if !face.covers_side && !face.blended {
                    let t = face.triangles as u64;
                    self.census.classes[PARTIAL].add(t, false);
                }
                return;
            }
            Some(_) if face.blended => None,
            Some(reason) => Some(match reason {
                Unmerged::Off => 1,
                Unmerged::Inset => 2,
                Unmerged::Turned => 3,
                Unmerged::Cracked => 4,
                Unmerged::SlopedLiquid => 5,
                Unmerged::Sway => 6,
                Unmerged::UnevenLight => 7,
            }),
        };
        let lo = face.block.as_vec3();
        if kind.is_some() {
            let c = self.context;
            let in_frustum = c
                .view
                .frustum
                .intersects_obb_identity(&Aabb::from_min_max(lo, lo + 1.));
            let shaft = face.block.xz().as_vec2().distance(c.shaft) <= SHAFT_RADIUS;
            self.census
                .by_block
                .entry((face.block_id, shaft))
                .or_default()
                .add(face.triangles as u64, in_frustum);
        }
        let normal = face.side;
        let plane = lo + 0.5 + normal.map_or(Vec3::ZERO, |n| n.as_vec3() * 0.5);
        self.add(Item {
            chunk: self.chunk,
            kind,
            triangles: face.triangles as u64,
            vertices: face.vertices as u64,
            min: lo,
            max: lo + 1.,
            normal,
            plane,
            cell: face.block,
            lights: face.lights,
        });
    }

    fn rect(&mut self, rect: &RectEvent) {
        let area = rect.faces as u64;
        if !rect.liquid {
            self.census.rects += 1;
            self.census.rect_area += area;
            let bucket = match area {
                1 => 0,
                2..=3 => 1,
                4..=15 => 2,
                16..=63 => 3,
                _ => 4,
            };
            self.census.rect_areas[bucket] += 1;
        }
        let centre = ((rect.min + rect.max) / 2. - rect.normal.as_vec3() * 0.5)
            .floor()
            .as_ivec3();
        let lights = [rect.light; 4];
        self.add(Item {
            chunk: self.chunk,
            kind: (!rect.liquid).then_some(0),
            triangles: 2,
            vertices: 4,
            min: rect.min,
            max: rect.max,
            normal: Some(rect.normal),
            plane: rect.min,
            cell: centre,
            lights: &lights,
        });
    }
}

/// The chunks of `group` the game meshes (`chunks_to_mesh`).
fn chunks_to_mesh(map: &ChunkMap, bounds: ChunkBox, group: IVec3) -> Vec<IVec3> {
    group_chunks(group)
        .filter(|pos| bounds.contains(*pos))
        .filter(|pos| map.chunk(*pos).is_some_and(|c| !c.is_empty()) && !is_buried(map, *pos))
        .collect()
}

fn groups(bounds: ChunkBox) -> Vec<IVec3> {
    let lo = group_of(bounds.min);
    let hi = group_of(bounds.max);
    let mut groups = Vec::new();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                groups.push(IVec3::new(x, y, z));
            }
        }
    }
    groups
}

/// The column group of 4×4 chunk columns at every height of the chunk `c`: the render unit
/// before the groups became cubes (lot T3), which the probes were measured with.
fn column_group(c: IVec3) -> IVec2 {
    c.xz().div_euclid(IVec2::splat(4))
}

/// Meshes every group of `map` on every core, with `observe` the census of `Merge::On` and the
/// variants counted, as `chunks_to_mesh` and `spawn_meshing_tasks` do.
fn mesh_all(
    map: &ChunkMap,
    bounds: ChunkBox,
    looks: &BlockLooks,
    context: &Context,
    variants: &[(&'static str, Merge)],
) -> Census {
    let groups = groups(bounds);
    let next = AtomicUsize::new(0);
    let total = Mutex::new(Census::default());
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| {
                let mut census = Census::default();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(group) = groups.get(i) else {
                        break;
                    };
                    let chunks = chunks_to_mesh(map, bounds, *group);
                    if chunks.is_empty() {
                        continue;
                    }
                    let volume = LightVolume::of_chunks(map, &chunks, &mut prior());
                    // Shaded as the game shades it, for a player who stands still
                    let distance = group_distance(*group, &[bounds.player]);
                    let lighting = Shading::of(distance, None, false).lighting(&volume, true);
                    for chunk in &chunks {
                        census.meshed_chunks += 1;
                        let mut observer = Observer {
                            census: &mut census,
                            context,
                            chunk: *chunk,
                        };
                        let counts = observed_chunk_faces(
                            map,
                            *chunk,
                            looks,
                            lighting,
                            Merge::On,
                            &mut observer,
                        );
                        let ring = bounds.ring(*chunk);
                        if let Some(counts) = counts {
                            census.variants.entry("on").or_default()[ring] += counts[0] as u64;
                        }
                        for (name, merge) in variants {
                            let counts =
                                observed_chunk_faces(map, *chunk, looks, lighting, *merge, &mut ());
                            if let Some(counts) = counts {
                                census.variants.entry(name).or_default()[ring] += counts[0] as u64;
                            }
                        }
                    }
                }
                total.lock().unwrap().merge(census);
            });
        }
    });
    total.into_inner().unwrap()
}

// ---------------------------------------------------------------- A3: occlusion

/// The view depth (along `forward`) of what each pixel of `view` sees, `INFINITY` for the sky,
/// by a voxel walk through `map`: the opaque and the transparent blocks stop it (they write
/// depth), the decorations and the liquids do not. Also the chunk of each hit.
fn depth_image(map: &ChunkMap, bounds: ChunkBox, view: &View) -> (Vec<f32>, HashSet<IVec3>) {
    let (w, h) = (view.size.x as usize, view.size.y as usize);
    let world_from_clip = view.clip_from_world.inverse();
    let mut depth = vec![f32::INFINITY; w * h];
    let hits = Mutex::new(HashSet::new());
    let lo = (bounds.min * CHUNK_SIZE).as_vec3();
    let hi = ((bounds.max + 1) * CHUNK_SIZE).as_vec3();
    std::thread::scope(|scope| {
        let rows = h.div_ceil(threads());
        for (part, out) in depth.chunks_mut(rows * w).enumerate() {
            let hits = &hits;
            scope.spawn(move || {
                let mut seen = HashSet::new();
                let mut cache: Option<(IVec3, Option<&Chunk>)> = None;
                for (i, d) in out.iter_mut().enumerate() {
                    let (px, py) = (i % w, part * rows + i / w);
                    let ndc = Vec2::new(
                        (px as f32 + 0.5) / w as f32 * 2. - 1.,
                        1. - (py as f32 + 0.5) / h as f32 * 2.,
                    );
                    let far = world_from_clip.project_point3(ndc.extend(1e-4));
                    let dir = (far - view.eye).normalize();
                    if let Some((t, chunk)) = march(map, &mut cache, view.eye, dir, lo, hi) {
                        *d = t * dir.dot(view.forward);
                        seen.insert(chunk);
                    }
                }
                hits.lock().unwrap().extend(seen);
            });
        }
    });
    (depth, hits.into_inner().unwrap())
}

/// The distance along `dir` to the first block that stops a ray, and its chunk.
fn march<'a>(
    map: &'a ChunkMap,
    cache: &mut Option<(IVec3, Option<&'a Chunk>)>,
    origin: Vec3,
    dir: Vec3,
    lo: Vec3,
    hi: Vec3,
) -> Option<(f32, IVec3)> {
    let mut cell = origin.floor().as_ivec3();
    let step = dir.signum().as_ivec3();
    let inv = dir.recip().abs();
    let mut next = Vec3::from_array(std::array::from_fn(|a| {
        let edge = if dir[a] > 0. {
            cell[a] as f32 + 1.
        } else {
            cell[a] as f32
        };
        ((edge - origin[a]) / dir[a]).abs()
    }));
    let mut t = 0.;
    for _ in 0..8192 {
        let p = cell.as_vec3();
        if p.cmplt(lo).any() || p.cmpge(hi).any() {
            return None;
        }
        let chunk_pos = cell.div_euclid(IVec3::splat(CHUNK_SIZE));
        if cache.is_none_or(|(at, _)| at != chunk_pos) {
            *cache = Some((chunk_pos, map.chunk(chunk_pos)));
        }
        if let Some((_, Some(chunk))) = cache {
            let local = cell - chunk_pos * CHUNK_SIZE;
            let stops = chunk.get(local).is_some_and(|block| {
                matches!(
                    block.id.get_visibility(),
                    BlockTransparency::Solid | BlockTransparency::Transparent
                )
            });
            if stops {
                return Some((t, chunk_pos));
            }
        }
        let axis = if next.x < next.y && next.x < next.z {
            0
        } else if next.y < next.z {
            1
        } else {
            2
        };
        t = next[axis];
        next[axis] += inv[axis];
        cell[axis] += step[axis];
    }
    None
}

/// Bevy's depth pyramid of `depth` (`mip_generation`): its first level is the previous power of
/// two of the view's size, each texel the farthest of the pixels it covers, and each level the
/// farthest of the 2×2 texels under it. Depths are view distances here, not reversed z.
struct Pyramid {
    levels: Vec<(UVec2, Vec<f32>)>,
}

impl Pyramid {
    fn new(depth: &[f32], size: UVec2) -> Self {
        let prev = |x: u32| 1u32 << (31 - x.leading_zeros());
        let base = UVec2::new(prev(size.x), prev(size.y));
        let mut first = vec![0f32; (base.x * base.y) as usize];
        for ty in 0..base.y {
            let y0 = (ty as u64 * size.y as u64 / base.y as u64) as u32;
            let y1 = (((ty + 1) as u64 * size.y as u64).div_ceil(base.y as u64) as u32).min(size.y);
            for tx in 0..base.x {
                let x0 = (tx as u64 * size.x as u64 / base.x as u64) as u32;
                let x1 =
                    (((tx + 1) as u64 * size.x as u64).div_ceil(base.x as u64) as u32).min(size.x);
                let mut far = 0f32;
                for y in y0..y1 {
                    for x in x0..x1 {
                        far = far.max(depth[(y * size.x + x) as usize]);
                    }
                }
                first[(ty * base.x + tx) as usize] = far;
            }
        }
        let mut levels = vec![(base, first)];
        while levels.last().unwrap().0.max_element() > 1 {
            let (s, prev) = levels.last().unwrap();
            let n = UVec2::new((s.x / 2).max(1), (s.y / 2).max(1));
            let mut next = vec![0f32; (n.x * n.y) as usize];
            for y in 0..n.y {
                for x in 0..n.x {
                    let mut far = 0f32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((2 * x + dx).min(s.x - 1), (2 * y + dy).min(s.y - 1));
                        far = far.max(prev[(sy * s.x + sx) as usize]);
                    }
                    next[(y * n.x + x) as usize] = far;
                }
            }
            levels.push((n, next));
        }
        Self { levels }
    }

    /// Whether the box from `lo` to `hi` is hidden, as `mesh_preprocess.wgsl` tests it.
    fn occludes(&self, view: &View, lo: Vec3, hi: Vec3) -> bool {
        const NEAR: f32 = 0.04;
        let (mut uv_lo, mut uv_hi) = (Vec2::MAX, Vec2::MIN);
        let mut nearest = f32::INFINITY;
        for i in 0..8 {
            let p = Vec3::new(
                if i & 1 != 0 { hi.x } else { lo.x },
                if i & 2 != 0 { hi.y } else { lo.y },
                if i & 4 != 0 { hi.z } else { lo.z },
            );
            let d = (p - view.eye).dot(view.forward);
            if d <= NEAR {
                // the near plane clamps the box's depth: never hidden
                return false;
            }
            nearest = nearest.min(d);
            let ndc = view.clip_from_world.project_point3(p);
            let uv = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
            uv_lo = uv_lo.min(uv);
            uv_hi = uv_hi.max(uv);
        }
        let base = self.levels[0].0.as_vec2();
        let px = (uv_hi - uv_lo) * base;
        let level = (px.max_element().log2().ceil()).max(0.) as usize;
        let Some((size, texels)) = self.levels.get(level) else {
            return false;
        };
        let corner = (uv_lo.max(Vec2::ZERO) * size.as_vec2()).as_uvec2();
        let mut far = 0f32;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (x, y) = (corner.x + dx, corner.y + dy);
            if x >= size.x || y >= size.y {
                // out of the texture: no occluder
                return false;
            }
            far = far.max(texels[(y * size.x + x) as usize]);
        }
        nearest > far
    }
}

/// For each granularity, the triangles of the boxes in the frustum and those of the boxes the
/// depth pyramid hides, the boxes being the union of the meshes of their chunks.
fn occlusion(census: &Census, map: &ChunkMap, bounds: ChunkBox, view: &View) -> Value {
    let start = Instant::now();
    let (depth, hits) = depth_image(map, bounds, view);
    let pyramid = Pyramid::new(&depth, view.size);
    let sky = depth.iter().filter(|d| d.is_infinite()).count() as f64 / depth.len() as f64;
    // granularity: (name, the box key of a chunk)
    type Key = fn(IVec3) -> IVec3;
    let grains: [(&str, Key); 4] = [
        ("group", |c| {
            let g = column_group(c);
            IVec3::new(g.x, 0, g.y)
        }),
        ("64", |c| {
            let g = column_group(c);
            IVec3::new(g.x, c.y.div_euclid(4), g.y)
        }),
        ("32", |c| c.div_euclid(IVec3::splat(2))),
        ("16", |c| c),
    ];
    let mut out = serde_json::Map::new();
    for (name, key) in grains {
        let mut boxes: HashMap<IVec3, ChunkTally> = HashMap::new();
        for (chunk, t) in &census.chunks {
            if t.triangles == 0 {
                continue;
            }
            let b = boxes.entry(key(*chunk)).or_default();
            b.triangles += t.triangles;
            b.vertices += t.vertices;
            b.min = b.min.min(t.min);
            b.max = b.max.max(t.max);
            for (a, d) in b.directions.iter_mut().zip(t.directions) {
                *a += d;
            }
        }
        // the box of the section a box is: its whole extent, not its mesh's
        let extent = |b: &ChunkTally| -> (Vec3, Vec3) {
            let size = match name {
                "group" | "64" => 64.,
                "32" => 32.,
                _ => 16.,
            };
            let lo = (b.min / size).floor() * size;
            let lo = if name == "group" {
                lo.with_y((bounds.min.y * CHUNK_SIZE) as f32)
            } else {
                lo
            };
            let hi = if name == "group" {
                (lo + size).with_y(((bounds.max.y + 1) * CHUNK_SIZE) as f32)
            } else {
                lo + size
            };
            (lo, hi)
        };
        let normals = [
            IVec3::X,
            IVec3::NEG_X,
            IVec3::Y,
            IVec3::NEG_Y,
            IVec3::Z,
            IVec3::NEG_Z,
        ];
        let (mut in_frustum, mut culled, mut n_in, mut n_culled) = (0u64, 0u64, 0, 0);
        // the faces of a box hidden by a mesh per direction (face buckets), of those not culled
        let (mut bucket_culled, mut either) = (0u64, 0u64);
        for b in boxes.values() {
            if !view
                .frustum
                .intersects_obb_identity(&Aabb::from_min_max(b.min, b.max))
            {
                continue;
            }
            in_frustum += b.triangles;
            n_in += 1;
            if pyramid.occludes(view, b.min, b.max) {
                culled += b.triangles;
                n_culled += 1;
                either += b.triangles;
            } else {
                let (lo, hi) = extent(b);
                let hidden: u64 = normals
                    .iter()
                    .zip(b.directions)
                    .filter(|(n, _)| behind(**n, lo, hi, view.eye))
                    .map(|(_, t)| t)
                    .sum();
                bucket_culled += hidden;
                either += hidden;
            }
        }
        out.insert(
            name.into(),
            json!({
                "boxes": boxes.len(), "boxes_in_frustum": n_in, "boxes_culled": n_culled,
                "triangles_in_frustum": in_frustum, "triangles_culled": culled,
                "culled_share": culled as f64 / in_frustum.max(1) as f64,
                "bucket_culled_of_the_rest": bucket_culled,
                "occlusion_or_bucket_share": either as f64 / in_frustum.max(1) as f64,
            }),
        );
    }
    // the bound: chunks in the frustum that no ray reaches
    let (mut in_frustum, mut unreached) = (0u64, 0u64);
    for (chunk, t) in &census.chunks {
        if t.triangles == 0
            || !view
                .frustum
                .intersects_obb_identity(&Aabb::from_min_max(t.min, t.max))
        {
            continue;
        }
        in_frustum += t.triangles;
        if !hits.contains(chunk) {
            unreached += t.triangles;
        }
    }
    out.insert(
        "unreached_chunks_bound".into(),
        json!({"triangles_in_frustum": in_frustum, "triangles_unreached": unreached,
               "share": unreached as f64 / in_frustum.max(1) as f64}),
    );
    out.insert("sky_pixels".into(), json!(sky));
    out.insert("chunks_hit".into(), json!(hits.len()));
    out.insert("secs".into(), json!(start.elapsed().as_secs_f64()));
    Value::Object(out)
}

// ---------------------------------------------------------------- the report

fn share(part: u64, whole: u64) -> f64 {
    part as f64 / whole.max(1) as f64
}

fn tally_json(t: &Tally, solid: &Tally) -> Value {
    json!({
        "all": t.0[0], "in_frustum": t.0[1],
        "share_all": share(t.0[0], solid.0[0]), "share_in_frustum": share(t.0[1], solid.0[1]),
    })
}

/// Vertices per section (`key` of a chunk): the quantiles and the share over 65,536.
fn sections(census: &Census, key: fn(IVec3) -> IVec3) -> Value {
    let mut by: HashMap<IVec3, u64> = HashMap::new();
    for (chunk, t) in &census.chunks {
        *by.entry(key(*chunk)).or_default() += t.vertices;
    }
    let mut v: Vec<u64> = by.into_values().filter(|n| *n > 0).collect();
    v.sort();
    if v.is_empty() {
        return json!(null);
    }
    let q = |f: f64| v[((v.len() - 1) as f64 * f).round() as usize];
    let over = v.iter().filter(|n| **n > 65_536).count();
    json!({
        "sections": v.len(), "p50": q(0.5), "p90": q(0.9), "p99": q(0.99), "max": q(1.),
        "over_65536": over, "share_over_65536": over as f64 / v.len() as f64,
        "vertices_in_sections_over_65536": v.iter().filter(|n| **n > 65_536).sum::<u64>(),
    })
}

/// The triangles in the groups whose box (the group's columns, all the box's layers) is in the
/// frustum, as the perf probe counts them.
fn probe_in_frustum(census: &Census, bounds: ChunkBox, view: &View) -> (u64, u64) {
    let mut by: HashMap<IVec2, (u64, u64)> = HashMap::new();
    for (chunk, t) in &census.chunks {
        let e = by.entry(column_group(*chunk)).or_default();
        e.0 += t.triangles;
        e.1 += t.vertices;
    }
    let (mut tris, mut verts) = (0, 0);
    for (group, (t, v)) in by {
        let lo = Vec3::new(
            group.x as f32 * 64.,
            (bounds.min.y * CHUNK_SIZE) as f32,
            group.y as f32 * 64.,
        );
        let hi = Vec3::new(
            lo.x + 64.,
            ((bounds.max.y + 1) * CHUNK_SIZE) as f32,
            lo.z + 64.,
        );
        if view
            .frustum
            .intersects_obb_identity(&Aabb::from_min_max(lo, hi))
        {
            tris += t;
            verts += v;
        }
    }
    (tris, verts)
}

struct Setup {
    world: World,
    surface: Surface,
    shaft: Vec2,
    views: Vec<View>,
    looks: BlockLooks,
}

fn setup() -> Setup {
    let save = env_path("CENSUS_SAVE").expect("CENSUS_SAVE: the save folder");
    let rd: i32 = std::env::var("CENSUS_RD").map_or(64, |s| s.parse().unwrap());
    let views: Vec<View> = std::env::var("CENSUS_VIEW")
        .expect("CENSUS_VIEW: a probe.jsonl")
        .split(':')
        .map(|p| view(Path::new(p)))
        .collect();
    install_content();
    let surfaces = (std::env::var("CENSUS_PRIOR").as_deref() != Ok("none")).then(|| {
        let noises = std::sync::Arc::new(shared::world::TerrainNoises::new(seed(&save)));
        TerrainSurfaces::new(noises, std::sync::Arc::from([]))
    });
    SURFACES.set(surfaces).ok();
    let looks = BlockLooks::new(&tiles());
    let start = Instant::now();
    let world = load(&save, player(&save), rd);
    println!("census: loaded in {:.1} s", start.elapsed().as_secs_f64());
    let surface = Surface::new(&world);
    let shaft = match std::env::var("CENSUS_SHAFT") {
        Ok(s) => {
            let (x, z) = s.split_once(',').unwrap();
            Vec2::new(x.parse().unwrap(), z.parse().unwrap())
        }
        Err(_) => surface.shaft_centre(),
    };
    println!("census: shaft centre {shaft}");
    Setup {
        world,
        surface,
        shaft,
        views,
        looks,
    }
}

#[test]
#[ignore = "census: run it in release with --ignored, CENSUS_SAVE and CENSUS_VIEW set"]
fn census_rim() {
    let s = setup();
    let view = &s.views[0];
    let bounds = s.world.bounds;
    let context = Context {
        bounds,
        surface: &s.surface,
        shaft: s.shaft,
        view,
    };
    let start = Instant::now();
    let census = mesh_all(
        &s.world.map,
        bounds,
        &s.looks,
        &context,
        &[
            ("off", Merge::Off),
            ("ignore_light", Merge::IgnoreLight),
            ("dark_alike", Merge::DarkAlike),
            ("ignore_look", Merge::IgnoreLook),
            ("geometry_only", Merge::GeometryOnly),
        ],
    );
    let mesh_secs = start.elapsed().as_secs_f64();

    let mut solid = Tally::default();
    for k in &census.kinds {
        solid.merge(k);
    }
    let vertices: u64 = census.chunks.values().map(|t| t.vertices).sum();
    let (probe_tris, probe_verts) = probe_in_frustum(&census, bounds, view);
    let total_ok = (solid.0[0] as f64 / 78.7e6 - 1.).abs() <= 0.03;
    let frustum_ok = (probe_tris as f64 / 30.2e6 - 1.).abs() <= 0.05;
    let variant = |name: &str| {
        census
            .variants
            .get(name)
            .map_or(0, |v| v.iter().sum::<u64>())
    };
    let on = variant("on");
    let quads_on = on / 2;
    let kinds: serde_json::Map<String, Value> = KINDS
        .iter()
        .zip(&census.kinds)
        .map(|(name, t)| (name.to_string(), tally_json(t, &solid)))
        .collect();
    let named = |names: &[&str], ts: &[Tally]| -> serde_json::Map<String, Value> {
        names
            .iter()
            .zip(ts)
            .map(|(n, t)| (n.to_string(), tally_json(t, &solid)))
            .collect()
    };
    let views: serde_json::Map<String, Value> = s
        .views
        .iter()
        .map(|v| (v.name.clone(), occlusion(&census, &s.world.map, bounds, v)))
        .collect();
    let bytes_per_pass = probe_verts * 32 + probe_tris * 3 * 4;
    let mut by_layer: std::collections::BTreeMap<i32, [u64; 2]> = Default::default();
    for (chunk, t) in &census.chunks {
        let e = by_layer.entry(chunk.y).or_default();
        e[0] += t.triangles;
        e[1] += t.vertices;
    }
    let mut by_group: HashMap<IVec2, [u64; 2]> = HashMap::new();
    for (chunk, t) in &census.chunks {
        let e = by_group.entry(column_group(*chunk)).or_default();
        e[0] += t.triangles;
        e[1] += t.vertices;
    }
    let per_group: Vec<Value> = by_group
        .into_iter()
        .map(|(g, v)| json!([g.x, g.y, v[0], v[1]]))
        .collect();
    let mut by_block: Vec<_> = census.by_block.iter().collect();
    by_block.sort_by_key(|(_, t)| std::cmp::Reverse(t.0[0]));
    let by_block: Vec<Value> = by_block
        .iter()
        .take(40)
        .map(|((id, shaft), t)| json!([format!("{id:?}"), shaft, t.0[0], t.0[1]]))
        .collect();
    let layers: Vec<Value> = by_layer
        .into_iter()
        .map(|(y, v)| json!([y, v[0], v[1]]))
        .collect();
    let results = json!({
        "save": env_path("CENSUS_SAVE"),
        "box": {"player_chunk": bounds.player.to_array(), "min": bounds.min.to_array(), "max": bounds.max.to_array()},
        "missing_chunks": s.world.missing,
        "eye": view.eye.to_array(),
        "shaft_centre": s.shaft.to_array(),
        "meshed_chunks": census.meshed_chunks,
        "chunks_with_faces": census.chunks.values().filter(|t| t.triangles > 0).count(),
        "mesh_secs": mesh_secs,
        "calibration": {
            "solid_triangles": solid.0[0], "target": 78.7e6, "total_ok": total_ok,
            "solid_vertices": vertices,
            "in_frustum_by_group": probe_tris, "in_frustum_target": 30.2e6, "frustum_ok": frustum_ok,
            "in_frustum_vertices_by_group": probe_verts,
            "in_frustum_per_face": solid.0[1],
            "bytes_per_pass_by_group": bytes_per_pass,
        },
        "kinds": kinds,
        "single_faces_by_block": by_block,
        "classes": named(&CLASSES, &census.classes),
        "rings": named(&RINGS, &census.rings),
        "rings_shaft": named(&RINGS, &census.ring_shaft),
        "directions": named(&DIRECTIONS, &census.directions),
        "merge": {
            "rects": census.rects,
            "merged_faces": census.merged_faces,
            "mean_rect_area": census.rect_area as f64 / census.rects.max(1) as f64,
            "rect_areas_1_2-3_4-15_16-63_64-256": census.rect_areas,
            "triangles_by_variant": census.variants.iter().map(|(k, v)| (k.to_string(), json!({"total": v.iter().sum::<u64>(), "rings": v}))).collect::<serde_json::Map<_, _>>(),
            "light_broken_quads": quads_on.saturating_sub(variant("ignore_light") / 2),
            "light_broken_share_of_quads": share(quads_on.saturating_sub(variant("ignore_light") / 2), quads_on),
            "texture_broken_quads": quads_on.saturating_sub(variant("ignore_look") / 2),
            "texture_broken_share_of_quads": share(quads_on.saturating_sub(variant("ignore_look") / 2), quads_on),
            "geometry_only_share": share(variant("geometry_only"), on),
        },
        "layers": layers,
        "per_group": per_group,
        "sections_64": sections(&census, |c| { let g = column_group(c); IVec3::new(g.x, c.y.div_euclid(4), g.y) }),
        "sections_32": sections(&census, |c| c.div_euclid(IVec3::splat(2))),
        "groups": sections(&census, |c| { let g = column_group(c); IVec3::new(g.x, 0, g.y) }),
        "occlusion": views,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&results["calibration"]).unwrap()
    );
    write_results("census", results);
}

// ---------------------------------------------------------------- B: the level of detail

#[derive(Clone, Copy, Debug)]
enum Rule {
    Majority,
    TopVisible,
    Conservative,
}

/// Whether a block fills its cell for the coarse levels: the whole blocks drawn as cubes.
fn fills(block: &BlockData) -> bool {
    matches!(
        block.id.get_visibility(),
        BlockTransparency::Solid | BlockTransparency::Transparent
    )
}

/// The map of `map`'s box at `k` times coarser: coarse cell c holds the blocks k·c..k·c+k−1.
fn downsample(map: &ChunkMap, bounds: ChunkBox, k: i32, rule: Rule) -> (ChunkMap, ChunkBox) {
    let cmin = bounds.min.div_euclid(IVec3::splat(k));
    let cmax = bounds.max.div_euclid(IVec3::splat(k));
    let coarse_bounds = ChunkBox {
        player: bounds.player.div_euclid(IVec3::splat(k)),
        min: cmin,
        max: cmax,
    };
    let positions = coarse_bounds.positions();
    let next = AtomicUsize::new(0);
    let chunks: Vec<(IVec3, Chunk)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads())
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(cpos) = positions.get(i) else {
                            break out;
                        };
                        out.push((*cpos, coarse_chunk(map, *cpos, k, rule)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    let mut coarse = ChunkMap::default();
    for (pos, chunk) in chunks {
        coarse.insert_chunk(pos, chunk);
    }
    (coarse, coarse_bounds)
}

fn coarse_chunk(map: &ChunkMap, cpos: IVec3, k: i32, rule: Rule) -> Chunk {
    let size = CHUNK_SIZE;
    let mut out = Chunk::new();
    let n = (k * k * k) as usize;
    // the fine chunks under it: k³
    let fine0 = cpos * k;
    let all_uniform: Option<Option<BlockData>> = {
        let mut first: Option<Option<BlockData>> = None;
        let mut same = true;
        'outer: for dx in 0..k {
            for dy in 0..k {
                for dz in 0..k {
                    let u = map
                        .chunk(fine0 + IVec3::new(dx, dy, dz))
                        .map_or(Some(None), |c| c.uniform().map(|b| b.copied()));
                    match (u, first) {
                        (None, _) => {
                            same = false;
                            break 'outer;
                        }
                        (Some(b), None) => first = Some(b),
                        (Some(b), Some(f)) if b != f => {
                            same = false;
                            break 'outer;
                        }
                        _ => {}
                    }
                }
            }
        }
        if same {
            first
        } else {
            None
        }
    };
    if let Some(uniform) = all_uniform {
        let block =
            uniform.filter(|b| fills(b) || b.id.get_visibility() == BlockTransparency::Liquid);
        return match block {
            Some(b) => Chunk::filled(BlockData::new(b.id, BlockDirection::Front)),
            None => out,
        };
    }
    let mut cells: Vec<BlockData> = Vec::with_capacity(n);
    for cx in 0..size {
        for cy in 0..size {
            for cz in 0..size {
                let base = (cpos * size + IVec3::new(cx, cy, cz)) * k;
                cells.clear();
                let mut filled = 0usize;
                let mut top: Option<BlockId> = None;
                let mut liquids: Vec<BlockId> = Vec::new();
                for dy in (0..k).rev() {
                    for dx in 0..k {
                        for dz in 0..k {
                            let pos = base + IVec3::new(dx, dy, dz);
                            let Some(block) = map.get_block(pos) else {
                                continue;
                            };
                            if fills(block) {
                                filled += 1;
                                cells.push(*block);
                                if top.is_none() {
                                    let above = map.get_block(pos + IVec3::Y);
                                    if !above.is_some_and(fills) {
                                        top = Some(block.id);
                                    }
                                }
                            } else if block.id.get_visibility() == BlockTransparency::Liquid {
                                liquids.push(block.id);
                            }
                        }
                    }
                }
                let solid = match rule {
                    Rule::Majority | Rule::TopVisible => filled * 2 >= n,
                    Rule::Conservative => filled > 0,
                };
                let local = IVec3::new(cx, cy, cz);
                if solid {
                    let id = match (rule, top) {
                        (Rule::TopVisible, Some(id)) => id,
                        _ => most_common(cells.iter().map(|b| b.id)),
                    };
                    out.set(local, BlockData::new(id, BlockDirection::Front));
                } else if liquids.len() * 2 >= n - filled && !liquids.is_empty() {
                    let id = most_common(liquids.iter().copied());
                    out.set(local, BlockData::new(id, BlockDirection::Front));
                }
            }
        }
    }
    out
}

fn most_common(ids: impl Iterator<Item = BlockId>) -> BlockId {
    let mut counts: Vec<(BlockId, usize)> = Vec::new();
    for id in ids {
        match counts.iter_mut().find(|(i, _)| *i == id) {
            Some((_, n)) => *n += 1,
            None => counts.push((id, 1)),
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map_or(BlockId::Stone, |(id, _)| id)
}

/// Counts the solid triangles by ring of fine chunks, and by shaft or plain.
struct LodObserver<'a> {
    rings: &'a mut [[u64; 2]; 4],
    ring: usize,
    shaft: bool,
}

impl FaceObserver for LodObserver<'_> {
    fn face(&mut self, face: &FaceEvent) {
        if face.unmerged.is_some() && !face.blended {
            self.rings[self.ring][self.shaft as usize] += face.triangles as u64;
        }
    }
    fn rect(&mut self, rect: &RectEvent) {
        if !rect.liquid {
            self.rings[self.ring][self.shaft as usize] += 2;
        }
    }
}

/// The solid triangles of `map` by ring (of the fine chunks, from the coarse chunk's centre)
/// and by shaft or plain. With `only_ring`, each coarse chunk is meshed in a map of its own ring
/// alone, the rest air: the seams.
fn lod_triangles(
    map: &ChunkMap,
    bounds: ChunkBox,
    k: i32,
    fine: ChunkBox,
    shaft: Vec2,
    looks: &BlockLooks,
    isolated: bool,
) -> [[u64; 2]; 4] {
    let ring_of = |c: IVec3| {
        let centre = ((c * CHUNK_SIZE + CHUNK_SIZE / 2) * k).as_vec3();
        let chunk = (centre / CHUNK_SIZE as f32).floor().as_ivec3();
        (
            fine.ring(chunk),
            centre.xz().distance(shaft) <= SHAFT_RADIUS,
        )
    };
    // one map per ring when isolated
    let ring_maps: Vec<ChunkMap> = if isolated {
        (0..4)
            .map(|r| {
                let mut m = ChunkMap::default();
                for pos in map.chunk_positions() {
                    if ring_of(pos).0 == r {
                        m.insert_chunk(pos, map.chunk(pos).unwrap().clone());
                    }
                }
                m
            })
            .collect()
    } else {
        vec![]
    };
    let groups = groups(bounds);
    let next = AtomicUsize::new(0);
    let total = Mutex::new([[0u64; 2]; 4]);
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| {
                let mut rings = [[0u64; 2]; 4];
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(group) = groups.get(i) else {
                        break;
                    };
                    let chunks = chunks_to_mesh(map, bounds, *group);
                    if chunks.is_empty() {
                        continue;
                    }
                    let volume = LightVolume::of_chunks(map, &chunks, &mut prior());
                    let lighting = Lighting {
                        volume: &volume,
                        smooth: true,
                        merge_dark: false,
                    };
                    for chunk in chunks {
                        let (ring, shaft) = ring_of(chunk);
                        let m = if isolated { &ring_maps[ring] } else { map };
                        let mut observer = LodObserver {
                            rings: &mut rings,
                            ring,
                            shaft,
                        };
                        observed_chunk_faces(m, chunk, looks, lighting, Merge::On, &mut observer);
                    }
                }
                let mut t = total.lock().unwrap();
                for (a, b) in t.iter_mut().zip(rings) {
                    a[0] += b[0];
                    a[1] += b[1];
                }
            });
        }
    });
    total.into_inner().unwrap()
}

#[test]
#[ignore = "census: run it in release with --ignored, CENSUS_SAVE and CENSUS_VIEW set"]
fn census_lod() {
    let s = setup();
    let bounds = s.world.bounds;
    let start = Instant::now();
    let base = lod_triangles(&s.world.map, bounds, 1, bounds, s.shaft, &s.looks, false);
    println!(
        "census_lod: LOD 0 in {:.1} s: {base:?}",
        start.elapsed().as_secs_f64()
    );
    let mut levels = serde_json::Map::new();
    for k in [2, 4] {
        for rule in [Rule::Majority, Rule::TopVisible, Rule::Conservative] {
            let start = Instant::now();
            let (coarse, cb) = downsample(&s.world.map, bounds, k, rule);
            let tris = lod_triangles(&coarse, cb, k, bounds, s.shaft, &s.looks, false);
            let isolated = lod_triangles(&coarse, cb, k, bounds, s.shaft, &s.looks, true);
            let ratio = |r: usize, c: Option<usize>| {
                let (a, b) = match c {
                    Some(c) => (base[r][c], tris[r][c]),
                    None => (base[r][0] + base[r][1], tris[r][0] + tris[r][1]),
                };
                a as f64 / b.max(1) as f64
            };
            let rings: serde_json::Map<String, Value> = RINGS
                .iter()
                .enumerate()
                .map(|(r, name)| {
                    (
                        name.to_string(),
                        json!({
                            "lod0": base[r][0] + base[r][1],
                            "lod": tris[r][0] + tris[r][1],
                            "ratio": ratio(r, None),
                            "ratio_plain": ratio(r, Some(0)),
                            "ratio_shaft": ratio(r, Some(1)),
                            "isolated": isolated[r][0] + isolated[r][1],
                            "seam_share": (isolated[r][0] + isolated[r][1]) as f64 / (tris[r][0] + tris[r][1]).max(1) as f64 - 1.,
                        }),
                    )
                })
                .collect();
            println!(
                "census_lod: k {k} {rule:?} in {:.1} s: {tris:?}",
                start.elapsed().as_secs_f64()
            );
            levels.insert(format!("k{k}_{rule:?}"), Value::Object(rings));
        }
    }
    write_results(
        "census-lod",
        json!({
            "lod0": base,
            "shaft_centre": s.shaft.to_array(),
            "levels": levels,
            "note": "triangles are solid ones; rings by Chebyshev distance in fine chunks from the player's column; [plain, shaft]",
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sums the solid triangles each event says the mesh holds.
    #[derive(Default)]
    struct Count {
        solid: usize,
        liquid: usize,
        merge_inputs: usize,
        rect_faces: usize,
    }

    impl FaceObserver for Count {
        fn face(&mut self, face: &FaceEvent) {
            match (face.unmerged, face.blended) {
                (None, _) => self.merge_inputs += 1,
                (Some(_), false) => self.solid += face.triangles,
                (Some(_), true) => self.liquid += face.triangles,
            }
        }
        fn rect(&mut self, rect: &RectEvent) {
            self.rect_faces += rect.faces;
            if rect.liquid {
                self.liquid += 2;
            } else {
                self.solid += 2;
            }
        }
    }

    #[test]
    fn the_census_sees_every_triangle_of_the_mesh_in_every_variant() {
        let looks = BlockLooks::new(&tiles());
        let mut chunk = Chunk::new();
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for y in 0..4 {
                    chunk.set(
                        IVec3::new(x, y, z),
                        BlockData::new(BlockId::Stone, BlockDirection::Front),
                    );
                }
            }
        }
        let block = |id| BlockData::new(id, BlockDirection::Front);
        chunk.set(IVec3::new(3, 4, 3), block(BlockId::Dirt));
        chunk.set(
            IVec3::new(5, 4, 5),
            BlockData::new(BlockId::Furnace, BlockDirection::Left),
        );
        chunk.set(IVec3::new(7, 4, 7), block(BlockId::Grass));
        chunk.set(IVec3::new(9, 4, 9), block(BlockId::OakLeaves));
        chunk.set(IVec3::new(11, 4, 11), block(BlockId::Water));
        let mut map = ChunkMap::default();
        map.insert_chunk(IVec3::ZERO, chunk);
        let volume = LightVolume::of_chunks(&map, &[IVec3::ZERO], &mut TerrainPrior::new(None));
        let lighting = Lighting {
            volume: &volume,
            smooth: true,
            merge_dark: false,
        };
        for merge in [
            Merge::On,
            Merge::Off,
            Merge::IgnoreLight,
            Merge::DarkAlike,
            Merge::IgnoreLook,
            Merge::GeometryOnly,
        ] {
            let mut count = Count::default();
            let counts =
                observed_chunk_faces(&map, IVec3::ZERO, &looks, lighting, merge, &mut count)
                    .unwrap();
            let unobserved =
                observed_chunk_faces(&map, IVec3::ZERO, &looks, lighting, merge, &mut ()).unwrap();
            assert_eq!(
                counts, unobserved,
                "{merge:?}: the observer changes the mesh"
            );
            assert_eq!(count.solid, counts[0], "{merge:?}: solid triangles");
            assert_eq!(count.liquid, counts[2], "{merge:?}: liquid triangles");
            assert_eq!(
                count.merge_inputs, count.rect_faces,
                "{merge:?}: merged faces"
            );
        }
    }
}
