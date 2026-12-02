//! What the opaque pass of the chunks costs the GPU, measured without one: the meshes of the
//! chunks a client holds at render distance 8 around the spawn, as the game meshes them, drawn
//! by a small software rasteriser into a depth buffer at `FILL_WIDTH` x `FILL_HEIGHT`. `cargo
//! test` skips it; run it in release:
//!
//! ```sh
//! BENCH_LABEL=fill cargo test -p client --release bench_fill -- --ignored --nocapture
//! ```
//!
//! It writes `<label>-fill.json` into `BENCH_OUT` (default `target/bench`): for each view, the
//! triangles held, in the frustum and facing the camera, and the fragments per pixel of the
//! picture: all of them (what the GPU shades when no fragment can be rejected before its shader
//! runs), and those that pass the depth test when they are drawn near chunks first, far first
//! and in a shuffled order (what it shades when the depth test runs before the shader), the
//! pixels covered (what it shades after a depth prepass), and the share of the fragments that
//! belong to a texture with holes (leaves, plants, glass), which only a shader can cut.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use serde_json::{json, Value};
use shared::world::ChunkMap;
use shared::CHUNK_SIZE;

use super::bench::{tiles, write_results};
use super::meshing::{generate_lit_chunk_mesh, BlockLooks};

const SEED: u32 = 42;
/// The render distance of the owner's reports, horizontal and vertical.
const RENDER_DISTANCE: i32 = 8;
/// The picture, of the window's shape (2256x1422 in the owner's reports).
const FILL_WIDTH: usize = 400;
const FILL_HEIGHT: usize = 252;
/// The vertical field of view of the reports, and Bevy's near plane.
const FOV_DEGREES: f32 = 90.;
const NEAR: f32 = 0.1;

/// The triangles of a chunk, in world space, each with whether its texture has holes.
struct ChunkTriangles {
    center: Vec3,
    triangles: Vec<([Vec3; 3], bool)>,
}

/// The chunks of a cube of `RENDER_DISTANCE` around `center` in the world of `seed`, generated
/// on every core.
pub(super) fn generate(center: IVec3, seed: u32) -> ChunkMap {
    let mut positions = Vec::new();
    let r = RENDER_DISTANCE;
    for x in -r..=r {
        for y in -r..=r {
            for z in -r..=r {
                positions.push(center + IVec3::new(x, y, z));
            }
        }
    }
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

/// The textures, by index of `tiles`, that have a texel not wholly opaque.
fn textures_with_holes(tiles: &HashMap<String, u32>) -> HashSet<u32> {
    let folder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/graphics/base_textures/blocks");
    tiles
        .iter()
        .filter(|(name, _)| {
            image::open(folder.join(format!("{name}.png")))
                .map(|image| image.to_rgba8().pixels().any(|pixel| pixel.0[3] < u8::MAX))
                .unwrap_or(false)
        })
        .map(|(_, index)| *index)
        .collect()
}

/// The solid faces of every chunk of `world`, meshed as the game does.
fn mesh_all(world: &ChunkMap, looks: &BlockLooks, holes: &HashSet<u32>) -> Vec<ChunkTriangles> {
    let positions: Vec<IVec3> = world.chunk_positions().collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        let workers: Vec<_> = positions
            .chunks(positions.len().div_ceil(threads))
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|pos| {
                            let response =
                                generate_lit_chunk_mesh(world, world.chunk(*pos)?, pos, looks);
                            let mesh = response.solid_mesh?;
                            let origin = (*pos * CHUNK_SIZE).as_vec3();
                            let Some(VertexAttributeValues::Float32x3(positions)) =
                                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                            else {
                                return None;
                            };
                            let Some(VertexAttributeValues::Unorm16x2(tiles)) =
                                mesh.attribute(Mesh::ATTRIBUTE_UV_1)
                            else {
                                return None;
                            };
                            let indices: Vec<usize> = match mesh.indices()? {
                                Indices::U16(i) => i.iter().map(|i| *i as usize).collect(),
                                Indices::U32(i) => i.iter().map(|i| *i as usize).collect(),
                            };
                            let triangles = indices
                                .as_chunks::<3>()
                                .0
                                .iter()
                                .map(|t| {
                                    let at = |i: usize| Vec3::from(positions[t[i]]) + origin;
                                    let hole = holes.contains(&(tiles[t[0]][0] as u32));
                                    ([at(0), at(1), at(2)], hole)
                                })
                                .collect();
                            Some(ChunkTriangles {
                                center: origin + Vec3::splat(CHUNK_SIZE as f32 / 2.),
                                triangles,
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap())
            .collect()
    })
}

/// A camera: where it is and where it looks.
struct View {
    name: &'static str,
    eye: Vec3,
    yaw: f32,
    pitch: f32,
}

/// A triangle on the screen: its corners in pixels, with `1 / w`, and whether it has holes.
struct ScreenTriangle {
    corners: [Vec3; 3],
    hole: bool,
}

/// The triangles of `chunk` that the camera of `view_proj` sees the front of, clipped to the
/// near plane, on the screen; and how many were in the frustum, and of those facing it.
fn project(
    chunk: &ChunkTriangles,
    eye: Vec3,
    view_proj: &Mat4,
    in_frustum: &mut usize,
    facing: &mut usize,
) -> Vec<ScreenTriangle> {
    let mut out = Vec::new();
    for (corners, hole) in &chunk.triangles {
        let clip = corners.map(|c| *view_proj * c.extend(1.));
        // Outside one plane of the frustum: not drawn
        let outside = |f: &dyn Fn(Vec4) -> bool| clip.iter().all(|c| f(*c));
        if outside(&|c| c.x > c.w)
            || outside(&|c| c.x < -c.w)
            || outside(&|c| c.y > c.w)
            || outside(&|c| c.y < -c.w)
            || outside(&|c| c.w < NEAR)
        {
            continue;
        }
        *in_frustum += 1;
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        if normal.dot(eye - corners[0]) <= 0. {
            continue;
        }
        *facing += 1;
        // Clipped to the near plane (w >= NEAR)
        let mut polygon: Vec<Vec4> = Vec::with_capacity(4);
        for i in 0..3 {
            let (a, b) = (clip[i], clip[(i + 1) % 3]);
            let (da, db) = (a.w - NEAR, b.w - NEAR);
            if da >= 0. {
                polygon.push(a);
            }
            if (da >= 0.) != (db >= 0.) {
                polygon.push(a + (b - a) * (da / (da - db)));
            }
        }
        let screen: Vec<Vec3> = polygon
            .iter()
            .map(|c| {
                let ndc = c.truncate() / c.w;
                Vec3::new(
                    (ndc.x * 0.5 + 0.5) * FILL_WIDTH as f32,
                    (0.5 - ndc.y * 0.5) * FILL_HEIGHT as f32,
                    1. / c.w,
                )
            })
            .collect();
        for i in 1..screen.len().saturating_sub(1) {
            out.push(ScreenTriangle {
                corners: [screen[0], screen[i], screen[i + 1]],
                hole: *hole,
            });
        }
    }
    out
}

/// Calls `fragment` with each pixel the triangle covers and its `1 / w` there.
fn rasterise(triangle: &ScreenTriangle, mut fragment: impl FnMut(usize, f32)) {
    let [a, b, c] = triangle.corners;
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1e-9 {
        return;
    }
    let min_x = a.x.min(b.x).min(c.x).floor().max(0.) as usize;
    let max_x = (a.x.max(b.x).max(c.x).ceil() as usize).min(FILL_WIDTH);
    let min_y = a.y.min(b.y).min(c.y).floor().max(0.) as usize;
    let max_y = (a.y.max(b.y).max(c.y).ceil() as usize).min(FILL_HEIGHT);
    let edge = |p: Vec3, q: Vec3, x: f32, y: f32| (q.x - p.x) * (y - p.y) - (q.y - p.y) * (x - p.x);
    for y in min_y..max_y {
        for x in min_x..max_x {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let w0 = edge(b, c, px, py) / area;
            let w1 = edge(c, a, px, py) / area;
            let w2 = edge(a, b, px, py) / area;
            // Half-open on one side, so that the pixels of a shared edge count once
            let inside = |w: f32| w > 0. || (w == 0. && area > 0.);
            if inside(w0) && inside(w1) && inside(w2) {
                fragment(y * FILL_WIDTH + x, w0 * a.z + w1 * b.z + w2 * c.z);
            }
        }
    }
}

/// The fragments that pass the depth test when the chunks are drawn in `order`, each with an
/// early depth test.
fn passed(chunks: &[Vec<ScreenTriangle>], order: &[usize]) -> u64 {
    let mut depth = vec![0f32; FILL_WIDTH * FILL_HEIGHT];
    let mut passed = 0;
    for &chunk in order {
        for triangle in &chunks[chunk] {
            rasterise(triangle, |pixel, inverse_w| {
                if inverse_w > depth[pixel] {
                    depth[pixel] = inverse_w;
                    passed += 1;
                }
            });
        }
    }
    passed
}

fn measure(chunks: &[ChunkTriangles], view: &View) -> Value {
    let rotation = Quat::from_euler(EulerRot::YXZ, view.yaw, view.pitch, 0.);
    let camera = Mat4::from_rotation_translation(rotation, view.eye);
    let aspect = FILL_WIDTH as f32 / FILL_HEIGHT as f32;
    let projection = Mat4::perspective_rh(FOV_DEGREES.to_radians(), aspect, NEAR, 10_000.);
    let view_proj = projection * camera.inverse();

    let (mut in_frustum, mut facing) = (0, 0);
    let total: usize = chunks.iter().map(|c| c.triangles.len()).sum();
    let screen: Vec<Vec<ScreenTriangle>> = chunks
        .iter()
        .map(|chunk| project(chunk, view.eye, &view_proj, &mut in_frustum, &mut facing))
        .collect();

    let pixels = (FILL_WIDTH * FILL_HEIGHT) as f64;
    let mut fragments = 0u64;
    let mut hole_fragments = 0u64;
    let mut covered = vec![false; FILL_WIDTH * FILL_HEIGHT];
    for triangle in screen.iter().flatten() {
        rasterise(triangle, |pixel, _| {
            fragments += 1;
            hole_fragments += triangle.hole as u64;
            covered[pixel] = true;
        });
    }
    let covered = covered.iter().filter(|c| **c).count() as u64;

    let mut near_first: Vec<usize> = (0..chunks.len()).collect();
    near_first.sort_by(|a, b| {
        let d = |i: usize| chunks[i].center.distance_squared(view.eye);
        d(*a).total_cmp(&d(*b))
    });
    let far_first: Vec<usize> = near_first.iter().rev().copied().collect();
    // A fixed shuffle: the order of the chunks in Bevy's bins follows no distance
    let mut shuffled: Vec<usize> = (0..chunks.len()).collect();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for i in (1..shuffled.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        shuffled.swap(i, (state % (i as u64 + 1)) as usize);
    }
    let per_pixel = |n: u64| (n as f64 / pixels * 100.).round() / 100.;
    let result = json!({
        "view": view.name,
        "eye": [view.eye.x, view.eye.y, view.eye.z],
        "triangles": total,
        "triangles_in_frustum": in_frustum,
        "triangles_facing": facing,
        "fragments_per_pixel": per_pixel(fragments),
        "shaded_per_pixel_near_first": per_pixel(passed(&screen, &near_first)),
        "shaded_per_pixel_shuffled": per_pixel(passed(&screen, &shuffled)),
        "shaded_per_pixel_far_first": per_pixel(passed(&screen, &far_first)),
        "covered_share": per_pixel(covered),
        "fragments_with_holes_share": (hole_fragments as f64 / fragments.max(1) as f64 * 100.).round() / 100.,
    });
    println!("{result}");
    result
}

#[test]
#[ignore = "benchmark: run it in release with --ignored"]
fn bench_fill() {
    let tiles = tiles();
    let looks = BlockLooks::new(&tiles);
    let holes = textures_with_holes(&tiles);
    let spawn = server::WorldGenerator::new(SEED).spawn_position();
    let center = spawn.as_ivec3().div_euclid(IVec3::splat(CHUNK_SIZE));
    let world = generate(center, SEED);
    let chunks = mesh_all(&world, &looks, &holes);
    let triangles: usize = chunks.iter().map(|c| c.triangles.len()).sum();
    println!(
        "{} chunks, {} with faces, {triangles} triangles, spawn at {spawn}",
        world.chunk_positions().count(),
        chunks.len()
    );
    let eye = spawn + Vec3::Y * 1.6;
    let mut views = Vec::new();
    for (i, yaw) in [0f32, 90., 180., 270.].into_iter().enumerate() {
        let names = ["ground_n", "ground_w", "ground_s", "ground_e"];
        views.push(View {
            name: names[i],
            eye,
            yaw: yaw.to_radians(),
            pitch: -0.1,
        });
    }
    views.push(View {
        name: "flying_y96",
        eye: eye.with_y(96.),
        yaw: 0.8,
        pitch: -0.5,
    });
    views.push(View {
        name: "low_y73",
        eye: eye.with_y(eye.y.max(73.)),
        yaw: 2.3,
        pitch: -0.2,
    });
    views.push(View {
        name: "looking_down",
        eye: eye + Vec3::Y * 4.,
        yaw: 0.,
        pitch: -1.2,
    });
    let results: Vec<Value> = views.iter().map(|view| measure(&chunks, view)).collect();
    write_results(
        "fill",
        json!({
            "resolution": [FILL_WIDTH, FILL_HEIGHT],
            "render_distance": RENDER_DISTANCE,
            "chunks": world.chunk_positions().count(),
            "chunks_with_faces": chunks.len(),
            "triangles": triangles,
            "views": results,
        }),
    );
}
