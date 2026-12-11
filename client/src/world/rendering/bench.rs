//! Benchmarks of the chunk meshes, on terrain made by the world generator. `cargo test` skips
//! them; run them in release, one at a time:
//!
//! ```sh
//! BENCH_LABEL=baseline cargo test -p client --release bench_ -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Each bench writes `<label>-<bench>.json` into `BENCH_OUT` (default `target/bench`).
//! `bench_drawing` draws with the GPU, or with lavapipe when `BENCH_ADAPTER=lavapipe`, and saves
//! its screenshots next to its results.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use web_time::{Duration, Instant};

use bevy::{
    app::{AppLabel, SubApps},
    asset::{RenderAssetUsages, UnapprovedPathMode},
    audio::AudioPlugin,
    camera::RenderTarget,
    ecs::system::RunSystemOnce,
    gilrs::GilrsPlugin,
    log::LogPlugin,
    mesh::Indices,
    pbr::wireframe::{WireframeConfig, WireframePlugin},
    prelude::*,
    render::{
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::{
            Extent3d, PollType, TextureDimension, TextureFormat, TextureUsages, WgpuFeatures,
        },
        renderer::RenderDevice,
        settings::{RenderCreation, WgpuSettings},
        view::screenshot::{Screenshot, ScreenshotCaptured},
        RenderApp, RenderPlugin,
    },
    tasks::{block_on, AsyncComputeTaskPool, ComputeTaskPool, TaskPool, TaskPoolBuilder},
    window::ExitCondition,
    winit::WinitPlugin,
};
use serde_json::{json, Value};
use shared::world::{
    render_distance_offsets, within_render_distance, BlockData, BlockDirection, BlockId, Chunk,
    ChunkMap, ItemId, TerrainNoises, SIX_OFFSETS,
};
use shared::{GameFolderPaths, CHUNK_SIZE};

use super::meshing::{generate_chunk_mesh, generate_lit_chunk_mesh, BlockLooks, ChunkMeshResponse};
use super::render::{
    ask_for_loads, lets_the_sky_down_as_before, show_mesh, spawn_meshing_tasks, GroupToMesh,
    Shading, WaitingChunks,
};
use super::shaders::shaders_plugin;
use crate::camera::SKY_COLOR;
use crate::constants::TEXTURE_PATH_BASE;
use crate::state::{PreLoadingCompletion, TexturePath};
use crate::world::celestial::{celestial_light_system, CelestialRoot, SkyLight};
use crate::world::{
    chunk_material_plugin, create_all_atlases, fill_climate_map, group_of, setup_materials,
    AtlasHandles, BiomeBlend, ChunkLoadEvent, ChunkMaterial, GraphicsSettings, MaterialResource,
    RenderDistance, ShaderQuality,
};
use bevy::camera::primitives::Aabb;

const SEED: u32 = 42;
/// The chunk layers of every scene: heights 0 to 95, the ground and what grows on it.
const LAYERS: std::ops::Range<i32> = 0..6;
/// How many times each chunk is meshed; the first round only warms the caches up.
const ROUNDS: usize = 6;
/// How many times one chunk is meshed again, as when a block is broken.
const REMESHES: usize = 60;

/// A square of chunks, `2 * radius + 1` on a side, around the world column `center` (in
/// blocks), over the `LAYERS`.
struct Scene {
    name: &'static str,
    center: (i32, i32),
    radius: i32,
}

/// One scene per kind of terrain, at columns whose biome `generation` pins for the seed.
const SCENES: [Scene; 5] = [
    Scene {
        name: "plains",
        center: (0, 0),
        radius: 4,
    },
    Scene {
        name: "forest",
        center: (-1500, -1278),
        radius: 4,
    },
    Scene {
        name: "mountains",
        center: (-1500, -1056),
        radius: 4,
    },
    Scene {
        name: "desert",
        center: (-1500, -723),
        radius: 4,
    },
    Scene {
        name: "ocean",
        center: (-1463, -1352),
        radius: 4,
    },
];

/// The scene drawn by `bench_drawing`: mountains, seen from far.
const DRAWN_SCENE: Scene = Scene {
    name: "mountains",
    center: (-1500, -1056),
    radius: 8,
};

impl Scene {
    fn center_chunk(&self) -> IVec3 {
        IVec3::new(self.center.0, 0, self.center.1).div_euclid(IVec3::splat(CHUNK_SIZE))
    }

    fn chunk_positions(&self) -> Vec<IVec3> {
        let center = self.center_chunk();
        let mut positions = Vec::new();
        for x in -self.radius..=self.radius {
            for z in -self.radius..=self.radius {
                for y in LAYERS {
                    positions.push(IVec3::new(center.x + x, y, center.z + z));
                }
            }
        }
        positions
    }

    /// The chunks of the scene, generated on every core.
    fn generate(&self) -> ChunkMap {
        self.generate_seeded(SEED)
    }

    /// The chunks of the scene in the world of `seed`.
    fn generate_seeded(&self, seed: u32) -> ChunkMap {
        let positions = self.chunk_positions();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
        let generator = &server::WorldGenerator::new(seed);
        let chunks: Vec<_> = std::thread::scope(|scope| {
            let workers: Vec<_> = positions
                .chunks(positions.len().div_ceil(threads))
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .map(|pos| (*pos, generator.generate_chunk(*pos)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().unwrap())
                .collect()
        });
        let mut world = ChunkMap::default();
        for (pos, chunk) in chunks {
            world.insert_chunk(pos, chunk);
        }
        world
    }

    /// The chunk of the ground at the centre of the scene: the highest one that has blocks.
    fn surface_chunk(&self, world: &ChunkMap) -> IVec3 {
        let center = self.center_chunk();
        LAYERS
            .rev()
            .map(|y| center.with_y(y))
            .find(|pos| world.chunk(*pos).is_some_and(|chunk| !chunk.is_empty()))
            .expect("the scene has ground")
    }
}

/// An index for each block texture of the game, as the mesher only reads their indices.
pub(super) fn tiles() -> HashMap<String, u32> {
    let folder = shared::paths::source_assets().join("graphics/base_textures/blocks");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(|file| Some(file.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort();
    names.into_iter().zip(0..).collect()
}

/// What the meshes of a scene take on the GPU.
#[derive(Default)]
struct MeshStats {
    meshes: usize,
    vertices: usize,
    triangles: usize,
    bytes: usize,
    /// The bytes of the solid meshes, with the standard attributes and packed.
    solid_bytes: usize,
    packed_solid_bytes: usize,
    /// Of the positions, normals, UVs, colours and indices, in order: equal for equal meshes.
    checksum: DefaultHasher,
}

impl MeshStats {
    fn add(&mut self, response: &ChunkMeshResponse) {
        if let Some((mesh, _)) = &response.solid_packed {
            self.packed_solid_bytes += mesh.get_vertex_buffer_size()
                + mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
        }
        if let Some(mesh) = &response.solid_mesh {
            self.solid_bytes += mesh.get_vertex_buffer_size()
                + mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
        }
        for mesh in [&response.solid_mesh, &response.liquid_mesh]
            .into_iter()
            .flatten()
        {
            self.meshes += 1;
            self.vertices += mesh.count_vertices();
            let (indices, index_bytes) = match mesh.indices() {
                Some(Indices::U32(indices)) => (indices.len(), indices.len() * 4),
                Some(Indices::U16(indices)) => (indices.len(), indices.len() * 2),
                None => (0, 0),
            };
            self.triangles += indices / 3;
            for attribute in [
                Mesh::ATTRIBUTE_POSITION,
                Mesh::ATTRIBUTE_NORMAL,
                Mesh::ATTRIBUTE_UV_0,
                Mesh::ATTRIBUTE_COLOR,
            ] {
                if let Some(values) = mesh.attribute(attribute) {
                    values.get_bytes().hash(&mut self.checksum);
                }
            }
            if let Some(indices) = mesh.indices() {
                indices
                    .iter()
                    .for_each(|index| index.hash(&mut self.checksum));
            }
            self.bytes += index_bytes
                + mesh
                    .attributes()
                    .map(|(_, values)| values.get_bytes().len())
                    .sum::<usize>();
        }
    }

    fn json(&self) -> Value {
        json!({
            "meshes": self.meshes,
            "vertices": self.vertices,
            "triangles": self.triangles,
            "bytes": self.bytes,
            "solid_bytes": self.solid_bytes,
            "packed_solid_bytes": self.packed_solid_bytes,
            "checksum": format!("{:016x}", self.checksum.finish()),
        })
    }
}

/// Mean, quantiles and extremes of durations in milliseconds.
fn summary(mut samples: Vec<f64>) -> Value {
    samples.sort_by(f64::total_cmp);
    let quantile = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    json!({
        "n": samples.len(),
        "mean": samples.iter().sum::<f64>() / samples.len() as f64,
        "min": samples[0],
        "p50": quantile(0.5),
        "p95": quantile(0.95),
        "max": samples[samples.len() - 1],
    })
}

/// `positions` gathered by their group, as the game meshes them.
fn by_group(positions: &[IVec3]) -> Vec<GroupToMesh> {
    let mut groups: Vec<GroupToMesh> = Vec::new();
    for pos in positions {
        let group = group_of(*pos);
        match groups.iter_mut().find(|(g, _, _, _)| *g == group) {
            Some((_, chunks, _, _)) => chunks.push(*pos),
            None => groups.push((group, vec![*pos], Shading::Near, 0)),
        }
    }
    groups
}

fn millis(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1e3
}

fn output_dir() -> PathBuf {
    let dir = std::env::var_os("BENCH_OUT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/bench"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn label() -> String {
    std::env::var("BENCH_LABEL").unwrap_or_else(|_| "current".into())
}

pub(super) fn write_results(bench: &str, results: Value) {
    let path = output_dir().join(format!("{}-{bench}.json", label()));
    std::fs::write(&path, serde_json::to_string_pretty(&results).unwrap()).unwrap();
    println!("{bench}: wrote {}", path.display());
}

#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_meshing() {
    let looks = Arc::new(BlockLooks::new(&tiles()));
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut scenes = Vec::new();

    for scene in &SCENES {
        let world = scene.generate();
        let positions = scene.chunk_positions();

        // One chunk after the other on this thread: the cost of each chunk
        let mut stats = MeshStats::default();
        let mut per_chunk = Vec::new();
        let mut sequential = Vec::new();
        for round in 0..ROUNDS {
            let start = Instant::now();
            for pos in &positions {
                let chunk_start = Instant::now();
                let response = generate_chunk_mesh(&world, world.chunk(*pos).unwrap(), pos, &looks);
                if round > 0 {
                    per_chunk.push(millis(chunk_start));
                } else {
                    stats.add(&response);
                }
                black_box(response);
            }
            if round > 0 {
                sequential.push(millis(start));
            }
        }

        // As in the game when the world arrives: every chunk asked for at once, meshed on the
        // task pool while the main thread goes on
        let mut load_main_thread = Vec::new();
        let mut load_total = Vec::new();
        for round in 0..ROUNDS {
            let start = Instant::now();
            let tasks = spawn_meshing_tasks(
                &world,
                world.portals(),
                &looks,
                by_group(&positions),
                (None, true, false),
                |_| true,
            );
            let main_thread = millis(start);
            for task in tasks {
                black_box(block_on(task.thread));
            }
            if round > 0 {
                load_main_thread.push(main_thread);
                load_total.push(millis(start));
            }
        }

        // A block broken at the centre of the scene: its chunk is meshed again
        let surface = scene.surface_chunk(&world);
        let mut remesh_main_thread = Vec::new();
        let mut remesh_total = Vec::new();
        for _ in 0..REMESHES {
            let start = Instant::now();
            let group = group_of(surface);
            let tasks = spawn_meshing_tasks(
                &world,
                world.portals(),
                &looks,
                by_group(&positions)
                    .into_iter()
                    .filter(|(g, _, _, _)| *g == group)
                    .collect(),
                (None, true, true),
                |_| true,
            );
            remesh_main_thread.push(millis(start));
            for task in tasks {
                black_box(block_on(task.thread));
            }
            remesh_total.push(millis(start));
        }

        println!(
            "{}: {} chunks, {} vertices, {:.1} ms per round",
            scene.name,
            positions.len(),
            stats.vertices,
            sequential.iter().sum::<f64>() / sequential.len() as f64
        );
        scenes.push(json!({
            "name": scene.name,
            "chunks": positions.len(),
            "mesh": stats.json(),
            "per_chunk_ms": summary(per_chunk),
            "sequential_ms": summary(sequential),
            "load_main_thread_ms": summary(load_main_thread),
            "load_total_ms": summary(load_total),
            "remesh_main_thread_ms": summary(remesh_main_thread),
            "remesh_total_ms": summary(remesh_total),
        }));
    }

    write_results(
        "meshing",
        json!({
            "label": label(),
            "threads": AsyncComputeTaskPool::get().thread_num(),
            "scenes": scenes,
        }),
    );
}

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 900;

/// The frames of a flight at 40 blocks a second, 150 blocks high, through the chunks the server
/// sends at the render distance 32, nearest first, 160 a tick (what the bench machine's server
/// generates), or diving and climbing between 100 and 200 high, or straight down into the Abyss
/// and up again, between 150 and -235 high (the owner's dive, DV32 of the rim bench): the time
/// the meshing takes in each frame to see which groups it may mesh
/// (`client.meshing.requests`: the chunks that came, then `WaitingChunks::ready`). Every two
/// seconds the client stops for a quarter of a second, and the chunks sent meanwhile come in
/// one frame, as after a hitch. Over the plains the chunks under the player are stone, which
/// stops the sky; over the Abyss every chunk is air. Its checksum is of the groups found ready,
/// frame by frame: a change that only goes faster keeps it.
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_waiting_chunks() {
    const DISTANCE: i32 = 32;
    const FRAMES: u32 = 1200;
    const FRAME: Duration = Duration::from_micros(16_667);
    const SENT_PER_TICK: usize = 160;
    // the compute pool of the game on a machine of 16 threads, which looks at the waits
    ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(8).build());
    let offsets = render_distance_offsets(DISTANCE);
    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
    let mut results = serde_json::Map::new();
    for (scene, ground, diving, forward) in [
        ("plains", Some(4), None, true),
        ("abyss", None, None, true),
        ("plains-diving", Some(4), Some((200.0, 100.0)), true),
        ("abyss-diving", None, Some((150.0, -235.0)), false),
    ] {
        let chunk_at = |pos: IVec3| match ground {
            Some(top) if pos.y < top => Chunk::filled(stone),
            _ => Chunk::new(),
        };
        // Diving, it goes down from the first height to the second and back up at 40 blocks a
        // second
        let player_at = |frame: u32| {
            let seconds = frame as f32 / 60.0;
            let x = if forward { seconds * 40.0 } else { 0.0 };
            let y = match diving {
                Some((high, low)) => {
                    let span = high - low;
                    let phase = (seconds * 40.0) % (2.0 * span);
                    high - if phase < span {
                        phase
                    } else {
                        2.0 * span - phase
                    }
                }
                None => 150.0,
            };
            IVec3::new(x as i32, y as i32, 0).div_euclid(IVec3::splat(CHUNK_SIZE))
        };
        let mut blocks = ChunkMap::default();
        let mut loaded: HashSet<IVec3> = HashSet::new();
        let mut groups: HashMap<IVec3, u32> = HashMap::new();
        for offset in offsets.iter() {
            let pos = player_at(0) + *offset;
            blocks.insert_chunk(pos, chunk_at(pos));
            loaded.insert(pos);
            *groups.entry(group_of(pos)).or_default() += 1;
        }
        let mut waiting = WaitingChunks::default();
        let mut requested = bevy::platform::collections::HashSet::with_hasher(Default::default());
        let mut loads = Vec::new();
        let mut checksum = DefaultHasher::new();
        let (mut frames, mut loads_ms) = (Vec::new(), Vec::new());
        let (mut arrived, mut ready_groups) = (0, 0);
        let start = Instant::now();
        for frame in 0..FRAMES {
            let now = start + FRAME * frame;
            let player = player_at(frame);
            if frame % 3 == 0 {
                // The server's tick: the chunks left behind go, the nearest missing come
                let gone: Vec<IVec3> = loaded
                    .iter()
                    .filter(|pos| !within_render_distance(**pos, player, DISTANCE))
                    .copied()
                    .collect();
                for pos in gone {
                    let sky_as_before = lets_the_sky_down_as_before(&blocks, pos);
                    blocks.remove_chunk(pos);
                    loaded.remove(&pos);
                    let group = groups.get_mut(&group_of(pos)).unwrap();
                    *group -= 1;
                    if *group == 0 {
                        groups.remove(&group_of(pos));
                    }
                    loads.push(ChunkLoadEvent::Unloaded {
                        chunk: pos,
                        sky_as_before,
                    });
                }
                let missing = offsets
                    .iter()
                    .map(|offset| player + *offset)
                    .filter(|pos| !loaded.contains(pos))
                    .take(SENT_PER_TICK)
                    .collect::<Vec<_>>();
                for pos in missing {
                    blocks.insert_chunk(pos, chunk_at(pos));
                    loaded.insert(pos);
                    *groups.entry(group_of(pos)).or_default() += 1;
                    loads.push(ChunkLoadEvent::Loaded(pos));
                    requested.insert(pos);
                    requested.extend(SIX_OFFSETS.iter().map(|offset| pos + *offset));
                    arrived += 1;
                }
            }
            // A hitch: the client does not run for a quarter of a second
            if frame % 120 >= 105 {
                continue;
            }
            let began = Instant::now();
            ask_for_loads(
                &mut waiting,
                &mut requested,
                &blocks,
                loads.iter(),
                now,
                |_| true,
            );
            loads_ms.push(millis(began));
            let asked = requested
                .drain()
                .filter(|pos| groups.contains_key(&group_of(*pos)))
                .collect::<Vec<_>>();
            let ready: HashSet<IVec3> = waiting
                .ready(&blocks, &[(player, DISTANCE)], asked.into_iter(), now)
                .into_iter()
                .map(group_of)
                .collect();
            frames.push(millis(began));
            loads.clear();
            let mut ready = ready.into_iter().collect::<Vec<_>>();
            ready.sort_by_key(|group| (group.x, group.y, group.z));
            ready_groups += ready.len();
            (frame, ready).hash(&mut checksum);
        }
        let total: f64 = frames.iter().sum();
        println!(
            "{scene}: {arrived} chunks came, {ready_groups} groups ready, {total:.1} ms in all \
             ({:.1} for the loads), {:.3} ms a frame, longest {:.2} ms, checksum {:016x}",
            loads_ms.iter().sum::<f64>(),
            total / frames.len() as f64,
            frames.iter().copied().fold(0.0, f64::max),
            checksum.finish()
        );
        results.insert(
            scene.into(),
            json!({
                "frames": summary(frames),
                "loads": summary(loads_ms),
                "total_ms": total,
                "chunks_arrived": arrived,
                "groups_ready": ready_groups,
                "checksum": format!("{:016x}", checksum.finish()),
            }),
        );
    }
    write_results("waiting", Value::Object(results));
}

/// The size of the drawings: `WIDTH` by `HEIGHT`, or `BENCH_RES`, as `2560x1440`.
fn resolution() -> (u32, u32) {
    std::env::var("BENCH_RES")
        .ok()
        .and_then(|res| {
            let (width, height) = res.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
        .unwrap_or((WIDTH, HEIGHT))
}
/// The frames that loading the textures or capturing the screen may take.
const MAX_FRAMES: usize = 500;

/// A headless app that draws the game's chunks into an image, with the game's materials, light
/// and sky.
struct Drawing {
    apps: SubApps,
    target: Handle<Image>,
}

impl Drawing {
    fn new(lavapipe: bool) -> Self {
        Self::with_shaders(lavapipe, ShaderQuality::Off)
    }

    /// A drawing app with the shaders of `quality`.
    fn with_shaders(lavapipe: bool, quality: ShaderQuality) -> Self {
        let data = shared::paths::source_assets();
        let mut app = App::new();
        app.add_plugins((
            DefaultPlugins
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin {
                    file_path: data.to_string_lossy().into_owned(),
                    unapproved_path_mode: UnapprovedPathMode::Allow,
                    // A benchmark watches no files, even in a `dev` build: it would only time the watchers
                    watch_for_changes_override: Some(false),
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                        force_fallback_adapter: lavapipe,
                        features: WgpuFeatures::POLYGON_MODE_LINE,
                        ..default()
                    })),
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                // One frame after the other, so that a frame is timed from its update to the
                // end of its drawing, and the render world can be read
                .disable::<PipelinedRenderingPlugin>()
                .disable::<WinitPlugin>()
                .disable::<AudioPlugin>()
                .disable::<GilrsPlugin>()
                .disable::<LogPlugin>(),
            WireframePlugin::default(),
            chunk_material_plugin,
        ))
        .insert_resource(GraphicsSettings {
            shaders: quality,
            // `BENCH_STILL`: nothing sways, so that two pictures drawn at different times match
            effects: std::env::var_os("BENCH_STILL").is_none(),
            ..default()
        })
        .add_plugins(shaders_plugin)
        .init_resource::<RenderDistance>()
        // The light of the sky as the game sets it in each frame, which the shaders brighten
        .add_systems(Update, celestial_light_system)
        .insert_resource(MaterialResource::default())
        .insert_resource(AtlasHandles::<BlockId>::default())
        .insert_resource(AtlasHandles::<ItemId>::default())
        .insert_resource(PreLoadingCompletion {
            textures_loaded: false,
        })
        .insert_resource(TexturePath {
            path: TEXTURE_PATH_BASE.to_string(),
        })
        .insert_resource(GameFolderPaths {
            game_folder_path: data.clone(),
            assets_folder_path: data,
        })
        // As in `world_plugin`
        .insert_resource(GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 400.0,
            ..default()
        });
        app.finish();
        app.cleanup();

        let mut drawing = Self {
            apps: std::mem::take(app.sub_apps_mut()),
            target: Handle::default(),
        };
        drawing
            .world_mut()
            .run_system_once(setup_materials)
            .unwrap();
        for _ in 0..MAX_FRAMES {
            drawing.apps.update();
            drawing
                .world_mut()
                .run_system_once(create_all_atlases)
                .unwrap();
            if drawing
                .world()
                .resource::<PreLoadingCompletion>()
                .textures_loaded
            {
                break;
            }
        }
        assert!(
            drawing
                .world()
                .resource::<PreLoadingCompletion>()
                .textures_loaded,
            "the textures did not load"
        );

        let mut target = Image::new_fill(
            Extent3d {
                width: resolution().0,
                height: resolution().1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
        drawing.target = drawing
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(target);
        let target = RenderTarget::Image(drawing.target.clone().into());
        drawing.world_mut().spawn((
            Camera3d::default(),
            Camera {
                clear_color: ClearColorConfig::Custom(SKY_COLOR),
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                fov: f32::to_radians(60.0),
                ..default()
            }),
            target,
        ));
        // The sun of the morning, as `setup_main_lighting` makes it. `BENCH_LIGHTS=game` lights
        // the world with the light of the sky of the game, which `celestial_light_system` sets
        // from where the sun is around its anchor; `none` draws no shadows at all.
        let lights = std::env::var("BENCH_LIGHTS").unwrap_or_default();
        let sun = Quat::from_euler(EulerRot::YXZ, 0.7, -0.8, 0.);
        let light = |illuminance| DirectionalLight {
            illuminance,
            shadow_maps_enabled: lights != "none",
            ..default()
        };
        if lights == "game" {
            let world = drawing.world_mut();
            let sky_light = world
                .spawn((SkyLight, light(5000.), Transform::IDENTITY))
                .id();
            world
                .spawn((CelestialRoot, Transform::from_rotation(sun)))
                .add_child(sky_light);
            world.run_system_once(celestial_light_system).unwrap();
        } else {
            drawing
                .world_mut()
                .spawn((light(5000.), Transform::from_rotation(sun)));
        }
        drawing
    }

    fn world(&self) -> &World {
        self.apps.main.world()
    }

    fn world_mut(&mut self) -> &mut World {
        self.apps.main.world_mut()
    }

    /// Meshes every chunk of `world` and shows it, as `world_render_system` does, instead of the
    /// chunks shown before.
    fn show(&mut self, world: &ChunkMap) -> MeshStats {
        self.show_seeded(world, SEED)
    }

    /// `show` for chunks of the world of `seed`.
    fn show_seeded(&mut self, world: &ChunkMap, seed: u32) -> MeshStats {
        let shown: Vec<Entity> = self
            .world_mut()
            .query_filtered::<Entity, With<MeshMaterial3d<ChunkMaterial>>>()
            .iter(self.world())
            .collect();
        for entity in shown {
            self.world_mut().despawn(entity);
        }
        let looks = self
            .world()
            .resource::<MaterialResource>()
            .blocks
            .as_ref()
            .unwrap()
            .looks
            .clone();
        // The grass and the leaves take the colours of the climate, as in the game
        let columns: Vec<IVec2> = world
            .chunk_positions()
            .map(|pos| pos.xz())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        self.world_mut()
            .run_system_once(
                move |materials: Res<MaterialResource>, mut images: ResMut<Assets<Image>>| {
                    if let Some(mut map) = images.get_mut(&materials.climate_map) {
                        fill_climate_map(
                            &mut map,
                            &TerrainNoises::new(seed),
                            &columns,
                            BiomeBlend::default(),
                        );
                    }
                },
            )
            .unwrap();
        let mut stats = MeshStats::default();
        let mut responses: Vec<_> = world
            .chunk_positions()
            .map(|pos| {
                let response =
                    generate_lit_chunk_mesh(world, world.chunk(pos).unwrap(), &pos, &looks);
                stats.add(&response);
                (pos, response)
            })
            .collect();
        self.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      materials: Res<MaterialResource>| {
                    use super::render::ShadowRole;
                    use crate::world::GlobalMaterial;
                    for (pos, response) in responses.drain(..) {
                        let mut show = |mesh: Option<(Mesh, Option<Aabb>)>, role| {
                            show_mesh(
                                &mut None,
                                mesh,
                                role,
                                pos * CHUNK_SIZE,
                                &materials,
                                &mut commands,
                                &mut meshes,
                            )
                        };
                        // Packed, as the game draws them, unless BENCH_UNPACKED is set: the
                        // pictures of both are to be the same
                        let solid = (GlobalMaterial::Blocks, ShadowRole::Own, None);
                        if std::env::var_os("BENCH_UNPACKED").is_some() {
                            show(response.solid_mesh.map(|mesh| (mesh, None)), solid);
                        } else {
                            let packed =
                                response.solid_packed.map(|(mesh, aabb)| (mesh, Some(aabb)));
                            show(packed, solid);
                        }
                        let liquid = (GlobalMaterial::Liquids, ShadowRole::None, None);
                        show(response.liquid_mesh.map(|mesh| (mesh, None)), liquid);
                    }
                },
            )
            .unwrap();
        stats
    }

    fn render_world(&self) -> &World {
        self.apps.sub_apps[&RenderApp.intern()].world()
    }

    fn place_camera(&mut self, transform: Transform) {
        let mut cameras = self
            .world_mut()
            .query_filtered::<&mut Transform, With<Camera3d>>();
        *cameras.single_mut(self.world_mut()).unwrap() = transform;
    }

    /// Draws a frame and waits until the GPU is done with it.
    fn frame(&mut self) {
        self.apps.update();
        let device: &RenderDevice = self.render_world().resource();
        device.poll(PollType::wait_indefinitely()).unwrap();
    }

    fn screenshot(&mut self, path: &Path) {
        let shot = Arc::new(Mutex::new(None));
        let captured = shot.clone();
        let target = self.target.clone();
        self.world_mut().spawn(Screenshot::image(target)).observe(
            move |screenshot: On<ScreenshotCaptured>| {
                *captured.lock().unwrap() = Some(screenshot.image.clone());
            },
        );
        for _ in 0..MAX_FRAMES {
            self.frame();
            if let Some(image) = shot.lock().unwrap().take() {
                image
                    .try_into_dynamic()
                    .unwrap()
                    .to_rgb8()
                    .save(path)
                    .unwrap();
                return;
            }
        }
        panic!("the screenshot was never captured");
    }
}

#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_drawing() {
    let lavapipe = std::env::var("BENCH_ADAPTER").is_ok_and(|adapter| adapter == "lavapipe");
    let adapter = if lavapipe { "lavapipe" } else { "gpu" };
    let frames: usize = std::env::var("BENCH_FRAMES")
        .ok()
        .and_then(|frames| frames.parse().ok())
        .unwrap_or(if lavapipe { 40 } else { 400 });

    let mut drawing = Drawing::new(lavapipe);
    let adapter_name = drawing
        .render_world()
        .resource::<bevy::render::renderer::RenderAdapterInfo>()
        .name
        .clone();
    let world = DRAWN_SCENE.generate();
    let stats = drawing.show(&world);

    let center = DRAWN_SCENE.center_chunk() * CHUNK_SIZE + IVec3::splat(CHUNK_SIZE / 2);
    let ground = world.get_height_ground(center.as_vec3()) as f32;
    let eye = Vec3::new(center.x as f32, ground + 24., center.z as f32);
    // A full turn over the measured frames, looking a bit down
    let turn = |frame: usize, of: usize| {
        let yaw = std::f32::consts::TAU * frame as f32 / of as f32;
        Transform::from_translation(eye).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            yaw,
            -0.3,
            0.,
        ))
    };

    for frame in 0..30 {
        drawing.place_camera(turn(frame, 30));
        drawing.frame();
    }
    let mut frame_ms = Vec::new();
    for frame in 0..frames {
        drawing.place_camera(turn(frame, frames));
        let start = Instant::now();
        drawing.frame();
        frame_ms.push(millis(start));
    }

    let prefix = format!("{}-{adapter}", label());
    drawing.place_camera(turn(1, 8));
    drawing.screenshot(&output_dir().join(format!("{prefix}-view.png")));
    // Close to a slope, with the edges of every triangle drawn
    drawing.world_mut().insert_resource(WireframeConfig {
        global: true,
        default_color: Color::BLACK,
        ..default()
    });
    drawing.place_camera(
        Transform::from_translation(eye + Vec3::new(-6., -8., 10.))
            .with_rotation(Quat::from_euler(EulerRot::YXZ, 0.9, -0.5, 0.)),
    );
    drawing.screenshot(&output_dir().join(format!("{prefix}-wireframe.png")));

    println!(
        "{adapter} ({adapter_name}): {} vertices, {:.2} ms per frame",
        stats.vertices,
        frame_ms.iter().sum::<f64>() / frame_ms.len() as f64
    );
    write_results(
        &format!("drawing-{adapter}"),
        json!({
            "label": label(),
            "adapter": adapter_name,
            "resolution": resolution(),
            "scene": DRAWN_SCENE.name,
            "chunks": world.chunk_positions().count(),
            "mesh": stats.json(),
            "frame_ms": summary(frame_ms),
        }),
    );
}

#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_minimap() {
    use crate::ui::hud::minimap::colors::MinimapColors;
    use crate::ui::hud::minimap::compose::{compose, compose_world, MAP_SIZE};
    use crate::ui::hud::minimap::surface::MinimapSurface;
    use crate::ui::hud::minimap::ZOOMS;

    let colors = MinimapColors::of(BlockId::ENGINE.map(|id| (id, [id.index() as u8; 3])));
    let mut pixels = vec![0; (MAP_SIZE * MAP_SIZE * 4) as usize];
    let mut scenes = Vec::new();
    for scene in &SCENES {
        let world = scene.generate();
        let center = scene.center_chunk().xz();
        let columns = (2 * scene.radius + 1).pow(2) as usize;

        // Every column of the scene scanned, as when the world arrives, and one column alone
        let mut scan_all = Vec::new();
        let mut scan_column = Vec::new();
        let mut surface = MinimapSurface::default();
        for _ in 0..ROUNDS {
            surface = MinimapSurface::of(&world);
            let start = Instant::now();
            surface.scan_dirty(&world, center, i32::MAX, columns);
            scan_all.push(millis(start));
            let mut one = MinimapSurface::of(&world);
            let start = Instant::now();
            one.scan_dirty(&world, center, i32::MAX, 1);
            scan_column.push(millis(start));
        }

        // The image drawn again, as when the player steps onto another block
        let mut drawn = serde_json::Map::new();
        for zoom in ZOOMS {
            let mut samples = Vec::new();
            for _ in 0..REMESHES {
                let start = Instant::now();
                compose(
                    &surface,
                    &colors,
                    IVec2::new(scene.center.0, scene.center.1),
                    zoom,
                    &mut pixels,
                );
                samples.push(millis(start));
                black_box(&pixels);
            }
            drawn.insert(format!("zoom_{zoom}"), summary(samples));
        }

        // The whole surface drawn for the world map, as while it is open
        let (min, max) = surface.bounds().unwrap();
        let size = (max - min + IVec2::ONE) * CHUNK_SIZE;
        let mut world_pixels = vec![0; (size.x * size.y * 4) as usize];
        let mut world_map = Vec::new();
        for _ in 0..REMESHES {
            let start = Instant::now();
            compose_world(
                &surface,
                &colors,
                min * CHUNK_SIZE,
                size.x as u32,
                &mut world_pixels,
            );
            world_map.push(millis(start));
            black_box(&world_pixels);
        }
        scenes.push(json!({
            "scene": scene.name,
            "columns": columns,
            "scan_all_ms": summary(scan_all),
            "scan_one_column_ms": summary(scan_column),
            "compose_ms": drawn,
            "world_map_px": [size.x, size.y],
            "compose_world_ms": summary(world_map),
        }));
    }
    let results = json!({ "scenes": scenes });
    println!("{}", serde_json::to_string_pretty(&results).unwrap());
    write_results("minimap", results);
}

/// A room carved in stone, lit by a torch on its floor and by the sky through a shaft in a
/// corner of its roof, seen from inside: `render_lighting` draws it.
fn lit_room() -> ChunkMap {
    let mut world = ChunkMap::default();
    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
            }
        }
    }
    for x in -CHUNK_SIZE..2 * CHUNK_SIZE {
        for z in -CHUNK_SIZE..2 * CHUNK_SIZE {
            for y in -CHUNK_SIZE..CHUNK_SIZE {
                let room = (1..15).contains(&x) && (3..10).contains(&y) && (1..15).contains(&z);
                let shaft = (12..14).contains(&x) && y >= 10 && (12..14).contains(&z);
                if !room && !shaft {
                    world.set_block(IVec3::new(x, y, z), stone);
                }
            }
        }
    }
    world.set_block(
        IVec3::new(4, 3, 9),
        BlockData::new(BlockId::Torch, BlockDirection::Front),
    );
    world
}

#[test]
#[ignore = "draws a picture: run it in release with --ignored"]
fn render_lighting() {
    let mut drawing = Drawing::new(false);
    let mut room = lit_room();
    drawing.show(&room);
    let views = [
        ("torch", Vec3::new(2., 7.5, 2.), Vec3::new(10., 4., 12.)),
        ("shaft", Vec3::new(9., 9.5, 9.), Vec3::new(12., 3., 12.)),
    ];
    for (name, eye, target) in views {
        drawing.place_camera(Transform::from_translation(eye).looking_at(target, Vec3::Y));
        drawing.screenshot(&output_dir().join(format!("{}-lighting-{name}.png", label())));
    }
    // Without the torch, the room is dark but under the shaft
    room.remove_block(IVec3::new(4, 3, 9));
    drawing.show(&room);
    let (_, eye, target) = views[0];
    drawing.place_camera(Transform::from_translation(eye).looking_at(target, Vec3::Y));
    drawing.screenshot(&output_dir().join(format!("{}-lighting-dark.png", label())));
}

/// The time the GPU takes to draw a whole frame, shadows and passes with no timing of their
/// own included: a timestamp before the render graph and one after it.
#[derive(Resource)]
struct GpuFrameTimer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    readback: wgpu::Buffer,
    period_ns: f32,
}

impl GpuFrameTimer {
    fn new(device: &RenderDevice, queue: &bevy::render::renderer::RenderQueue) -> Self {
        let device = device.wgpu_device();
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("gpu_frame_timer"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolved: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu_frame_timer_resolved"),
                size: 16,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("gpu_frame_timer_readback"),
                size: 16,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            period_ns: queue.get_timestamp_period(),
        }
    }

    /// An empty pass that writes the timestamp `index`.
    fn stamp(&self, encoder: &mut wgpu::CommandEncoder, index: u32) {
        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("gpu_frame_timer"),
            timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
                query_set: &self.queries,
                beginning_of_pass_write_index: Some(index),
                end_of_pass_write_index: None,
            }),
        });
    }
}

/// Sent with the first commands of the frame rather than at once, so that the GPU does not
/// wait for the CPU to record them in the time.
fn start_gpu_frame_timer(
    timer: Res<GpuFrameTimer>,
    device: Res<RenderDevice>,
    mut pending: ResMut<bevy::render::renderer::PendingCommandBuffers>,
) {
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    timer.stamp(&mut encoder, 0);
    pending.push([encoder.finish()]);
}

fn end_gpu_frame_timer(
    timer: Res<GpuFrameTimer>,
    device: Res<RenderDevice>,
    queue: Res<bevy::render::renderer::RenderQueue>,
) {
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    timer.stamp(&mut encoder, 1);
    encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolved, 0);
    encoder.copy_buffer_to_buffer(&timer.resolved, 0, &timer.readback, 0, 16);
    queue.submit([encoder.finish()]);
}

/// Times the frames of `app` on the GPU from now on, with `gpu_frame_ms`.
pub(crate) fn time_gpu_frames(render_app: &mut SubApp) {
    use bevy::render::renderer::{RenderGraph, RenderGraphSystems, RenderQueue};
    use bevy::render::{Render, RenderSystems};
    let world = render_app.world_mut();
    let timer = GpuFrameTimer::new(
        world.resource::<RenderDevice>(),
        world.resource::<RenderQueue>(),
    );
    world.insert_resource(timer);
    // Started before the first work of the frame on the GPU, which comes before the render
    // graph: Bevy filters the environment map of the sky in the `Render` schedule, its commands
    // queued ahead of the graph's (as `perf_report::timing` does)
    render_app
        .add_systems(
            Render,
            start_gpu_frame_timer
                .after(RenderSystems::PrepareBindGroups)
                .before(bevy::pbr::generate::downsampling_system)
                .before(RenderSystems::Render),
        )
        .add_systems(
            RenderGraph,
            end_gpu_frame_timer.after(RenderGraphSystems::Submit),
        );
}

/// The time the GPU took to draw the last frame of the render world `world`, in ms
/// (`time_gpu_frames`).
pub(crate) fn gpu_frame_ms(world: &World) -> f64 {
    let timer = world.resource::<GpuFrameTimer>();
    let device = world.resource::<RenderDevice>();
    let slice = timer.readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let range = slice.get_mapped_range();
    let stamp = |at: usize| u64::from_le_bytes(range[at..at + 8].try_into().unwrap());
    let stamps = [stamp(0), stamp(8)];
    drop(range);
    timer.readback.unmap();
    stamps[1].saturating_sub(stamps[0]) as f64 * timer.period_ns as f64 / 1e6
}

/// The times the GPU took to draw the frames, in ms, as `record_gpu_frames` records them.
pub(crate) static GPU_FRAMES_MS: Mutex<Vec<f64>> = Mutex::new(Vec::new());

/// Times every frame of the render app `render_app` on the GPU into `GPU_FRAMES_MS`, waiting
/// for the GPU at the end of each: for a client whose render app runs on a thread of its own.
pub(crate) fn record_gpu_frames(render_app: &mut SubApp) {
    use bevy::render::renderer::RenderGraph;
    time_gpu_frames(render_app);
    render_app.add_systems(
        RenderGraph,
        (|world: &World| GPU_FRAMES_MS.lock().unwrap().push(gpu_frame_ms(world)))
            .after(end_gpu_frame_timer),
    );
}

impl Drawing {
    /// Times the frames on the GPU from now on, with `gpu_frame_ms`.
    fn time_gpu_frames(&mut self) {
        time_gpu_frames(self.apps.sub_apps.get_mut(&RenderApp.intern()).unwrap());
    }

    /// The time the GPU took to draw the last frame, in ms.
    fn gpu_frame_ms(&self) -> f64 {
        gpu_frame_ms(self.render_world())
    }
}

/// The lake of `e2e::shaders`, in the world of seed 1, drawn by `bench_shaders`.
const LAKE_SCENE: Scene = Scene {
    name: "lake",
    center: (-64, -176),
    radius: 10,
};

/// What each quality of the shaders costs (`shaders.rs`): the lake drawn in a full turn of the
/// camera, the frame timed on the GPU from start to end, and from its update to the end of its
/// drawing, with the time of the passes that the GPU times. Writes
/// `<label>-shaders-gpu.json`; `BENCH_RES=2560x1440` sets the resolution.
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_shaders() {
    let frames: usize = std::env::var("BENCH_FRAMES")
        .ok()
        .and_then(|frames| frames.parse().ok())
        .unwrap_or(360);
    let world = LAKE_SCENE.generate_seeded(1);
    let mut results = serde_json::Map::new();
    for quality in ShaderQuality::ALL {
        let mut drawing = Drawing::with_shaders(false, quality);
        drawing.time_gpu_frames();
        drawing.show_seeded(&world, 1);
        let center = LAKE_SCENE.center_chunk() * CHUNK_SIZE + IVec3::splat(CHUNK_SIZE / 2);
        let eye = Vec3::new(center.x as f32, 92., center.z as f32);
        let turn = |frame: usize, of: usize| {
            let yaw = std::f32::consts::TAU * frame as f32 / of as f32;
            Transform::from_translation(eye).with_rotation(Quat::from_euler(
                EulerRot::YXZ,
                yaw,
                -0.25,
                0.,
            ))
        };
        // Long enough for every pipeline, the atmosphere and TAA to settle
        for frame in 0..60 {
            drawing.place_camera(turn(frame, 60));
            drawing.frame();
        }
        let mut frame_ms = Vec::new();
        let mut gpu_ms = Vec::new();
        let mut passes = std::collections::BTreeMap::<String, (f64, u32)>::new();
        for frame in 0..frames {
            drawing.place_camera(turn(frame, frames));
            let start = Instant::now();
            drawing.frame();
            frame_ms.push(millis(start));
            gpu_ms.push(drawing.gpu_frame_ms());
            let store = drawing
                .world()
                .resource::<bevy::diagnostic::DiagnosticsStore>();
            for diagnostic in store.iter() {
                let path = diagnostic.path().as_str();
                if let (Some(pass), Some(value)) =
                    (path.strip_suffix("/elapsed_gpu"), diagnostic.value())
                {
                    let entry = passes
                        .entry(pass.trim_start_matches("render/").to_string())
                        .or_default();
                    entry.0 += value;
                    entry.1 += 1;
                }
            }
        }
        let name = format!("{quality:?}").to_lowercase();
        drawing.place_camera(turn(1, 8));
        drawing.screenshot(&output_dir().join(format!("{}-shaders-{name}.png", label())));
        let passes: serde_json::Map<String, Value> = passes
            .into_iter()
            .map(|(pass, (sum, n))| (pass, json!(sum / n as f64)))
            .collect();
        let gpu = summary(gpu_ms);
        println!(
            "{name}: {:.2} ms of GPU per frame (p50)",
            gpu["p50"].as_f64().unwrap()
        );
        results.insert(
            name.to_string(),
            json!({ "frame_ms": summary(frame_ms), "gpu_frame_ms": gpu, "gpu_passes": passes }),
        );
    }
    write_results(
        "shaders-gpu",
        json!({
            "label": label(),
            "resolution": resolution(),
            "scene": LAKE_SCENE.name,
            "results": results,
        }),
    );
}

/// What the opaque pass costs the GPU with each way of drawing the chunks: the chunks a client
/// holds at render distance 8 around the spawn (`fill::generate`), meshed by group as the game
/// does, drawn with the shaders off in a turn of the camera at the eye of the spawn, with
/// `main_opaque_pass_3d` timed on the GPU. The variants: every face with the material that cuts
/// holes (`all_cutout`, as before `CUTOUT_BUCKET`) or only the faces of `CUTOUT_BUCKET`
/// (`split`), each with 4x MSAA or without. `BENCH_ADAPTER=lavapipe` draws with lavapipe, whose
/// times are of the CPU's rasteriser: only their ratios mean something. Writes
/// `<label>-opaque-pass.json` and a picture of each variant.
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_opaque_pass() {
    use super::meshing::{bucket_material, GroupMeshes, CUTOUT_BUCKET};
    use super::render::ShadowRole;
    use crate::world::{group_origin, GlobalMaterial};

    // SAFETY: a benchmark runs alone
    unsafe { std::env::set_var("RUSTCRAFT_GPU_TIMINGS", "1") };
    let lavapipe = std::env::var("BENCH_ADAPTER").is_ok_and(|adapter| adapter == "lavapipe");
    let frames: usize = std::env::var("BENCH_FRAMES")
        .ok()
        .and_then(|frames| frames.parse().ok())
        .unwrap_or(if lavapipe { 16 } else { 240 });
    AsyncComputeTaskPool::get_or_init(TaskPool::default);
    let mut drawing = Drawing::new(lavapipe);
    drawing.time_gpu_frames();
    let spawn = server::WorldGenerator::new(SEED).spawn_position();
    let center = spawn.as_ivec3().div_euclid(IVec3::splat(CHUNK_SIZE));
    let world = super::fill::generate(center, SEED);
    let looks = drawing
        .world()
        .resource::<MaterialResource>()
        .blocks
        .as_ref()
        .unwrap()
        .looks
        .clone();
    let positions: Vec<IVec3> = world.chunk_positions().collect();
    let tasks = spawn_meshing_tasks(
        &world,
        world.portals(),
        &looks,
        by_group(&positions),
        (None, true, false),
        |_| true,
    );
    let mut meshes: Vec<(IVec3, GroupMeshes)> = Vec::new();
    for task in tasks {
        let groups = task.groups.clone();
        meshes.extend(groups.into_iter().zip(block_on(task.thread)));
    }
    let triangles: usize = meshes.iter().map(|(_, g)| g.solid_triangles()).sum();
    let cutout_triangles: usize = meshes
        .iter()
        .map(|(_, g)| g.bucket_triangles()[CUTOUT_BUCKET] as usize)
        .sum();
    println!(
        "{} chunks, {} groups, {triangles} solid triangles, {cutout_triangles} with holes",
        positions.len(),
        meshes.len()
    );

    let eye = spawn + Vec3::Y * 1.6;
    let turn = |frame: usize, of: usize| {
        let yaw = std::f32::consts::TAU * frame as f32 / of as f32;
        Transform::from_translation(eye).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            yaw,
            -0.15,
            0.,
        ))
    };
    let mut results = serde_json::Map::new();
    for (name, split, msaa) in [
        ("all_cutout_msaa4", false, Msaa::Sample4),
        ("split_msaa4", true, Msaa::Sample4),
        ("all_cutout_no_msaa", false, Msaa::Off),
        ("split_no_msaa", true, Msaa::Off),
    ] {
        let shown: Vec<Entity> = drawing
            .world_mut()
            .query_filtered::<Entity, With<MeshMaterial3d<ChunkMaterial>>>()
            .iter(drawing.world())
            .collect();
        for entity in shown {
            drawing.world_mut().despawn(entity);
        }
        let to_show: Vec<(IVec3, Vec<Option<(Mesh, Aabb)>>)> = meshes
            .iter()
            .map(|(group, meshes)| (*group, meshes.solid.to_vec()))
            .collect();
        drawing
            .world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut assets: ResMut<Assets<Mesh>>,
                      materials: Res<MaterialResource>| {
                    for (group, buckets) in to_show.iter().cloned() {
                        for (bucket, mesh) in buckets.into_iter().enumerate() {
                            let material = if split {
                                bucket_material(bucket)
                            } else {
                                GlobalMaterial::Blocks
                            };
                            show_mesh(
                                &mut None,
                                mesh.map(|(mesh, aabb)| (mesh, Some(aabb))),
                                (material, ShadowRole::Own, None),
                                group_origin(group),
                                &materials,
                                &mut commands,
                                &mut assets,
                            );
                        }
                    }
                },
            )
            .unwrap();
        let camera = drawing
            .world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .single(drawing.world())
            .unwrap();
        drawing.world_mut().entity_mut(camera).insert(msaa);
        for frame in 0..8 {
            drawing.place_camera(turn(frame, 8));
            drawing.frame();
        }
        let mut gpu_ms = Vec::new();
        let mut opaque_ms = Vec::new();
        for frame in 0..frames {
            drawing.place_camera(turn(frame, frames));
            drawing.frame();
            gpu_ms.push(drawing.gpu_frame_ms());
            let store = drawing
                .world()
                .resource::<bevy::diagnostic::DiagnosticsStore>();
            for diagnostic in store.iter() {
                if diagnostic.path().as_str() == "render/main_opaque_pass_3d/elapsed_gpu" {
                    opaque_ms.extend(diagnostic.value());
                }
            }
        }
        drawing.place_camera(turn(1, 8));
        drawing.screenshot(&output_dir().join(format!("{}-opaque-{name}.png", label())));
        let gpu = summary(gpu_ms);
        let opaque = if opaque_ms.is_empty() {
            Value::Null
        } else {
            summary(opaque_ms)
        };
        println!(
            "{name}: frame {:.2} ms of GPU (p50), opaque pass {}",
            gpu["p50"].as_f64().unwrap(),
            opaque["mean"]
        );
        results.insert(
            name.to_string(),
            json!({ "gpu_frame_ms": gpu, "opaque_pass_ms": opaque }),
        );
    }
    write_results(
        "opaque-pass",
        json!({
            "label": label(),
            "adapter": if lavapipe { "lavapipe" } else { "gpu" },
            "resolution": resolution(),
            "chunks": positions.len(),
            "groups": meshes.len(),
            "solid_triangles": triangles,
            "cutout_triangles": cutout_triangles,
            "results": results,
        }),
    );
}

/// Rocks of stone floating in the air of the chunks from -2 to 2 on each axis, a few blocks to a
/// dozen across, as the asteroids of the Void, the deepest holding a cave.
fn floating_rocks() -> ChunkMap {
    let mut world = ChunkMap::default();
    for x in -2..=2 {
        for y in -2..=2 {
            for z in -2..=2 {
                world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
            }
        }
    }
    let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
    let rocks = [
        (IVec3::new(0, 0, 0), 9),
        (IVec3::new(-20, 14, 6), 6),
        (IVec3::new(18, -16, -12), 11),
        (IVec3::new(4, 24, -22), 5),
        (IVec3::new(-24, -20, 20), 8),
        (IVec3::new(26, 6, 24), 7),
    ];
    for (centre, radius) in rocks {
        for x in -radius..=radius {
            for y in -radius..=radius {
                for z in -radius..=radius {
                    let at = IVec3::new(x, y, z);
                    let distance = at.as_vec3().length();
                    if distance <= radius as f32 && distance > radius as f32 * 0.4 {
                        world.set_block(centre + at, stone);
                    }
                }
            }
        }
    }
    world
}

/// The time the light of a chunk takes over floating rocks (`LightVolume::of_chunks`, which the
/// meshing works out for each group), under the sky as on the ground and in the Void, where the
/// sky shines from every side (`light_from_every_side`).
#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_light_of_the_void() {
    use super::lighting::{LightVolume, TerrainPrior};
    let mut world = floating_rocks();
    let chunks: Vec<IVec3> = (-1..=1)
        .flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| IVec3::new(x, y, z))))
        .collect();
    let mut results = Vec::new();
    for (name, vault) in [
        ("under the sky", None),
        ("in the void", shared::world::Vault::new(-400, -300)),
    ] {
        world.set_vault(vault);
        let mut samples = Vec::new();
        for _ in 0..ROUNDS * 4 {
            let start = Instant::now();
            for chunk in &chunks {
                black_box(LightVolume::of_chunks(
                    &world,
                    &[*chunk],
                    &mut TerrainPrior::new(None),
                ));
            }
            samples.push(millis(start) / chunks.len() as f64);
        }
        println!(
            "{name}: {:.3} ms a chunk",
            samples.iter().sum::<f64>() / samples.len() as f64
        );
        results.push(json!({ "name": name, "per_chunk_ms": summary(samples) }));
    }
    write_results(
        "light_of_the_void",
        json!({ "label": label(), "scenes": results }),
    );
}
