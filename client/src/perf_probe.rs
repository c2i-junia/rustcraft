//! A probe for the performance study (`study/perf`), on only when `RUSTCRAFT_PERF` names a file:
//! it plays the world `RUSTCRAFT_PERF_WORLD` from the main menu, writes a JSON line of frame
//! times, render diagnostics and scene counts every second into the file, and once the chunks
//! have settled measures `RUSTCRAFT_PERF_MEASURE` seconds (default 20), takes a screenshot next
//! to the file and quits.
//!
//! `RUSTCRAFT_PERF_SETTLE=S` starts the measure S seconds after reaching the game instead of
//! once the chunks have settled; `RUSTCRAFT_PERF_DEADLINE=S` writes a summary with
//! `"completed": false` and quits when no measure has ended S seconds after the launch (a join
//! that never gets in). The lines also carry the in-process server's loop times
//! (`server::perf`) and the mobs on both sides. The connections dropped are in the log
//! ("connecting to it again"): the session replaces the client in the frame it drops, unseen here.
//!
//! `RUSTCRAFT_PRESENT` (`immediate`, `mailbox`, `fifo`, default `immediate`) and
//! `RUSTCRAFT_WINDOW` (`WxH`) set the window; `RUSTCRAFT_PERF_HIDE=liquid` hides the liquid
//! meshes and `RUSTCRAFT_PERF_HIDE=solid` the solid ones.
//!
//! `RUSTCRAFT_PERF_SNAP=yaw,pitch` turns the camera there at once when the measure ends and
//! takes the screenshot of that very frame: the first view of it, drawn while the frame before
//! showed another (what occlusion culling must not drop).

use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::window::{PresentMode, PrimaryWindow, WindowResolution};
use serde_json::json;
use shared::world::world_position_to_chunk_position;

use crate::state::GameState;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::menus::MenuState;
use crate::world::rendering::render::{MESHES_SHOWN, MESHES_STARTED};
use crate::world::{group_origin, liquid_group_origin, ClientWorldMap, MaterialResource};

/// The render thread's time stamps of a frame: its start, before the render graph, after it.
static RENDER_TIMES: Mutex<Vec<[f64; 3]>> = Mutex::new(Vec::new());
static RENDER_START: Mutex<Option<Instant>> = Mutex::new(None);
static RENDER_GRAPH: Mutex<Option<Instant>> = Mutex::new(None);

pub fn enabled() -> bool {
    std::env::var_os("RUSTCRAFT_PERF").is_some()
}

/// The window the probe asks for.
pub fn window(window: &mut Window) {
    window.present_mode = match std::env::var("RUSTCRAFT_PRESENT").as_deref() {
        Ok("fifo") => PresentMode::Fifo,
        Ok("mailbox") => PresentMode::Mailbox,
        _ => PresentMode::Immediate,
    };
    if let Ok(size) = std::env::var("RUSTCRAFT_WINDOW") {
        if let Some((w, h)) = size.split_once('x') {
            window.resolution = WindowResolution::new(w.parse().unwrap(), h.parse().unwrap());
        }
    }
}

#[derive(Resource)]
struct Probe {
    out: std::fs::File,
    path: std::path::PathBuf,
    started: Instant,
    last_frame: Option<Instant>,
    main_start: Option<Instant>,
    /// Frame times, main-thread times of this second (ms).
    frames: Vec<f64>,
    mains: Vec<f64>,
    /// Over the measure window.
    measure_frames: Vec<f64>,
    measure_mains: Vec<f64>,
    measure_render: Vec<[f64; 3]>,
    measure_gpu: Vec<f64>,
    passes: std::collections::BTreeMap<String, (f64, u32)>,
    last_tick: Instant,
    menu_frames: u32,
    last_change: Option<(usize, usize, Instant)>,
    phase: Phase,
    measure_secs: f64,
    measure_start_meshes: (usize, usize),
    in_game_at: Option<f64>,
    /// Over the measure window: the server's loop runs (ms, ticks) and its mob messages, bytes.
    measure_server: Vec<(f64, u32)>,
    measure_mob_messages: u64,
    measure_mob_bytes: u64,
    measure_motion_messages: u64,
    measure_motion_bytes: u64,
    measure_start_chunks: usize,
    client_mobs: usize,
    /// Whether the screenshot of `RUSTCRAFT_PERF_SNAP` was taken.
    snapped: bool,
}

#[derive(PartialEq, Debug, Clone, Copy)]
enum Phase {
    Menu,
    Loading,
    Measuring(f64),
    Done(f64),
}

pub fn plugin(app: &mut App) {
    let path = std::path::PathBuf::from(std::env::var("RUSTCRAFT_PERF").unwrap());
    let out = std::fs::File::create(&path).expect("the probe's file");
    app.add_plugins((RenderDiagnosticsPlugin, GpuRingPlugin));
    app.insert_resource(Probe {
        out,
        path,
        started: Instant::now(),
        last_frame: None,
        main_start: None,
        frames: Vec::new(),
        mains: Vec::new(),
        measure_frames: Vec::new(),
        measure_mains: Vec::new(),
        measure_render: Vec::new(),
        measure_gpu: Vec::new(),
        passes: Default::default(),
        last_tick: Instant::now(),
        menu_frames: 0,
        last_change: None,
        phase: Phase::Menu,
        measure_secs: std::env::var("RUSTCRAFT_PERF_MEASURE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(20.),
        measure_start_meshes: (0, 0),
        in_game_at: None,
        measure_server: Vec::new(),
        measure_mob_messages: 0,
        measure_mob_bytes: 0,
        measure_motion_messages: 0,
        measure_motion_bytes: 0,
        measure_start_chunks: 0,
        client_mobs: 0,
        snapped: false,
    });
    app.add_systems(First, frame_start);
    app.add_systems(
        Update,
        (
            look.before(crate::camera::camera_control_system),
            raise_render_distance,
            walk,
        ),
    );
    app.add_systems(Last, archetypes.after(frame_end));
    app.add_systems(Last, (count_mobs, frame_end).chain());
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            (
                (|| *RENDER_START.lock().unwrap() = Some(Instant::now()))
                    .in_set(RenderSystems::ExtractCommands),
                (|| *RENDER_GRAPH.lock().unwrap() = Some(Instant::now()))
                    .after(RenderSystems::PrepareBindGroups)
                    .before(RenderSystems::Render),
                (|| {
                    let now = Instant::now();
                    let start = RENDER_START.lock().unwrap().take();
                    let graph = RENDER_GRAPH.lock().unwrap().take();
                    if let (Some(start), Some(graph)) = (start, graph) {
                        let ms = |a: Instant, b: Instant| (b - a).as_secs_f64() * 1e3;
                        RENDER_TIMES.lock().unwrap().push([
                            ms(start, graph),
                            ms(graph, now),
                            ms(start, now),
                        ]);
                    }
                })
                .after(RenderSystems::Render)
                .before(RenderSystems::Cleanup),
            ),
        );
    }
}

fn frame_start(mut probe: ResMut<Probe>) {
    let now = Instant::now();
    if let Some(last) = probe.last_frame {
        let ms = (now - last).as_secs_f64() * 1e3;
        probe.frames.push(ms);
        if matches!(probe.phase, Phase::Measuring(_)) {
            probe.measure_frames.push(ms);
        }
    }
    probe.last_frame = Some(now);
    probe.main_start = Some(now);
}

fn stats(values: &[f64]) -> serde_json::Value {
    if values.is_empty() {
        return json!(null);
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let p = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    json!({
        "n": v.len(),
        "mean": v.iter().sum::<f64>() / v.len() as f64,
        "p50": p(0.5), "p95": p(0.95), "p99": p(0.99), "max": p(1.0),
    })
}

fn rss_mib() -> (f64, f64) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim().trim_end_matches(" kB").parse::<f64>().ok())
            .map_or(0., |kib| kib / 1024.)
    };
    (field("VmRSS:"), field("VmHWM:"))
}

#[allow(clippy::too_many_arguments)]
fn frame_end(
    mut probe: ResMut<Probe>,
    (game, menu, mut selected, mut next_game, mut next_menu): (
        Res<State<GameState>>,
        Option<Res<State<MenuState>>>,
        ResMut<SelectedWorld>,
        ResMut<NextState<GameState>>,
        ResMut<NextState<MenuState>>,
    ),
    map: Option<Res<ClientWorldMap>>,
    store: Res<DiagnosticsStore>,
    adapter: Option<Res<RenderAdapterInfo>>,
    window: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&GlobalTransform, &Frustum, &Camera), With<Camera3d>>,
    meshes: Query<(Entity, Has<bevy::light::NotShadowCaster>, Option<&Aabb>), With<Mesh3d>>,
    lights: Query<&bevy::light::CascadeShadowConfig>,
    materials: Option<Res<MaterialResource>>,
    material_of: Query<&MeshMaterial3d<crate::world::ChunkMaterial>>,
    mut visibility: Query<&mut Visibility>,
    entities: Query<Entity>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let now = Instant::now();
    if let Some(start) = probe.main_start {
        let ms = (now - start).as_secs_f64() * 1e3;
        probe.mains.push(ms);
        if matches!(probe.phase, Phase::Measuring(_)) {
            probe.measure_mains.push(ms);
        }
    }
    let t = probe.started.elapsed().as_secs_f64();
    // pass timings, every frame of the measure
    if matches!(probe.phase, Phase::Measuring(_)) {
        for d in store.iter() {
            let path = d.path().as_str();
            if path.starts_with("render/") {
                if let Some(v) = d.value() {
                    let e = probe.passes.entry(path.to_string()).or_default();
                    e.0 += v;
                    e.1 += 1;
                }
            }
        }
    }
    // Start the world from the main menu
    if probe.phase == Phase::Menu {
        if menu.is_some_and(|m| *m.get() == MenuState::Main) {
            probe.menu_frames += 1;
        }
        if probe.menu_frames == 30 {
            if let Some(adapter) = &adapter {
                let line = json!({"adapter": format!("{:?}", adapter.0)});
                probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
            }
            let name = std::env::var("RUSTCRAFT_PERF_WORLD").unwrap_or("Abyss test".into());
            let mut c = commands.reborrow();
            crate::ui::menus::worlds::start_world(
                &name,
                &mut selected,
                &mut c,
                &mut next_game,
                &mut next_menu,
            );
            probe.phase = Phase::Loading;
            let line = json!({"join_started_at": probe.started.elapsed().as_secs_f64()});
            probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
        }
    }
    if *game.get() == GameState::Game && probe.in_game_at.is_none() {
        probe.in_game_at = Some(t);
    }

    if probe.last_tick.elapsed().as_secs_f64() < 1. {
        return;
    }
    probe.last_tick = now;
    let shown = MESHES_SHOWN.load(std::sync::atomic::Ordering::Relaxed);
    let started = MESHES_STARTED.load(std::sync::atomic::Ordering::Relaxed);
    let settle = env_secs("RUSTCRAFT_PERF_SETTLE");
    let deadline = env_secs("RUSTCRAFT_PERF_DEADLINE");
    // The census of the chunks and of the scene goes through every terrain entity, several ms
    // at RD 64 outside `main_ms` but inside the frame: during the measure it is taken only on
    // its last tick, or it would be a spike of the frame once a second (lot T7)
    let census = match probe.phase {
        Phase::Measuring(since) => {
            t - since >= probe.measure_secs || deadline.is_some_and(|d| t >= d)
        }
        _ => true,
    };
    let chunks = map
        .as_ref()
        .filter(|_| census)
        .map_or(0, |m| m.blocks.chunk_positions().count());

    // hide meshes as asked
    if let (Ok(hide), Some(materials)) = (std::env::var("RUSTCRAFT_PERF_HIDE"), &materials) {
        let wanted = match hide.as_str() {
            "liquid" => materials
                .chunk_materials
                .get(&crate::world::GlobalMaterial::Liquids),
            _ => materials
                .chunk_materials
                .get(&crate::world::GlobalMaterial::Blocks),
        };
        if let Some(wanted) = wanted {
            for (entity, _, _) in &meshes {
                if material_of.get(entity).is_ok_and(|m| m.0 == *wanted) {
                    if let Ok(mut v) = visibility.get_mut(entity) {
                        *v = Visibility::Hidden;
                    }
                }
            }
        }
    }

    // scene counts
    let mut scene = json!(null);
    if let Some(map) = map.as_ref().filter(|_| census) {
        let camera = cameras.iter().find(|(_, _, c)| c.is_active && c.order == 0);
        let (mut tri, mut vert, mut tri_vis, mut vert_vis) =
            ([0usize; 2], [0usize; 2], [0usize; 2], [0usize; 2]);
        let (mut ents, mut ents_vis) = ([0usize; 2], [0usize; 2]);
        let mut casters = 0usize;
        let mut caster_tris = 0usize;
        // The box Bevy culls the mesh of `e` by, placed from `origin`, or else `size` from there
        let visible = |e: Entity, origin: Vec3, size: Vec3| {
            let aabb = match meshes.get(e) {
                Ok((_, _, Some(aabb))) => Aabb {
                    center: aabb.center + bevy::math::Vec3A::from(origin),
                    half_extents: aabb.half_extents,
                },
                _ => Aabb::from_min_max(origin, origin + size),
            };
            camera.is_some_and(|(_, f, _)| f.intersects_obb_identity(&aabb))
        };
        // The bucket entities the player's camera sees from behind (`SolidView`), and those
        // of them in the frustum
        let (mut away, mut away_vis) = (0usize, 0usize);
        // Each group with solid faces: x, y, z, whether its box is in the frustum, then the
        // triangles of each bucket, for the study of the buckets (lot T7)
        let mut buckets: Vec<Vec<i64>> = Vec::new();
        for (group, render) in &map.render {
            let origin = group_origin(*group).as_vec3();
            if !render.has_solid() {
                continue;
            }
            tri[0] += render.triangles[0];
            vert[0] += render.vertices[0];
            let mut seen = false;
            let mut casts = false;
            for (bucket, e) in render.entities.iter().enumerate() {
                let Some(e) = *e else {
                    continue;
                };
                ents[0] += 1;
                let turned = render.view.layer(bucket) == Some(crate::portal::TURNED_AWAY_LAYER);
                away += turned as usize;
                if visible(e, origin, Vec3::splat(32.)) {
                    ents_vis[0] += 1;
                    away_vis += turned as usize;
                    seen = true;
                }
                if meshes.get(e).is_ok_and(|(_, not, _)| !not) {
                    casters += 1;
                    casts = true;
                }
            }
            let in_frustum = camera.is_some_and(|(_, f, _)| {
                f.intersects_obb_identity(&Aabb::from_min_max(origin, origin + Vec3::splat(32.)))
            });
            // In the summary only: tens of thousands of rows a second would slow the join
            let summary = matches!(probe.phase, Phase::Measuring(_));
            buckets.extend(summary.then(|| {
                [group.x, group.y, group.z, in_frustum as i32]
                    .into_iter()
                    .map(i64::from)
                    .chain(render.bucket_triangles.iter().map(|t| i64::from(*t)))
                    .collect::<Vec<_>>()
            }));
            if seen {
                tri_vis[0] += render.triangles[0];
                vert_vis[0] += render.vertices[0];
            }
            if casts {
                caster_tris += render.triangles[0];
            }
        }
        for (liquids, render) in &map.liquids {
            let Some(e) = render.entity else {
                continue;
            };
            let origin = liquid_group_origin(*liquids).as_vec3();
            let (t, v) = render
                .groups
                .iter()
                .filter_map(|g| map.render.get(g))
                .fold((0, 0), |(t, v), r| (t + r.triangles[1], v + r.vertices[1]));
            ents[1] += 1;
            tri[1] += t;
            vert[1] += v;
            if visible(e, origin, Vec3::new(64., 512., 64.)) {
                ents_vis[1] += 1;
                tri_vis[1] += t;
                vert_vis[1] += v;
            }
        }
        let (cam_pos, cam_fwd) = camera.map_or((Vec3::ZERO, Vec3::ZERO), |(g, _, _)| {
            (g.translation(), *g.forward())
        });
        // the view the census (world/rendering/census.rs) culls against, column-major
        let clip_from_world =
            camera.map(|(g, _, c)| (c.clip_from_view() * g.to_matrix().inverse()).to_cols_array());
        let frustum = camera.map(|(_, f, _)| f.0.half_spaces.map(|h| h.normal_d().to_array()));
        scene = json!({
            "chunks": chunks,
            "groups": map.render.len(),
            "chunk_y_range": map.blocks.chunk_positions().fold((i32::MAX, i32::MIN), |a, c| (a.0.min(c.y), a.1.max(c.y))),
            "player_chunk": world_position_to_chunk_position(cam_pos).to_array(),
            "entities_solid_liquid": ents,
            "entities_in_frustum": ents_vis,
            "entities_turned_away": [away, away_vis],
            "triangles": tri,
            "vertices": vert,
            "triangles_in_frustum": tri_vis,
            "vertices_in_frustum": vert_vis,
            "shadow_casting_chunk_entities": casters,
            "shadow_caster_triangles": caster_tris,
            "mesh3d_entities": meshes.iter().count(),
            "all_entities": entities.iter().count(),
            "cascades": lights.iter().map(|c| c.bounds.len()).collect::<Vec<_>>(),
            "camera": [cam_pos.to_array(), cam_fwd.to_array()],
            "clip_from_world": clip_from_world,
            "frustum": frustum,
            "group_buckets": buckets,
        });
    }
    let render_times: Vec<[f64; 3]> = std::mem::take(&mut *RENDER_TIMES.lock().unwrap());
    let col = |i: usize| render_times.iter().map(|r| r[i]).collect::<Vec<_>>();
    if matches!(probe.phase, Phase::Measuring(_)) {
        probe.measure_render.extend(render_times.iter().copied());
    }
    let gpu_frames: Vec<f64> = std::mem::take(&mut *GPU_FRAMES.lock().unwrap());
    if matches!(probe.phase, Phase::Measuring(_)) {
        probe.measure_gpu.extend(gpu_frames.iter().copied());
    }
    let server = server::perf::take();
    if matches!(probe.phase, Phase::Measuring(_)) {
        probe.measure_server.extend(server.runs.iter().copied());
        probe.measure_mob_messages += server.mob_messages;
        probe.measure_mob_bytes += server.mob_bytes;
        probe.measure_motion_messages += server.motion_messages;
        probe.measure_motion_bytes += server.motion_bytes;
    }
    let frames = std::mem::take(&mut probe.frames);
    let mains = std::mem::take(&mut probe.mains);
    let (rss, peak) = rss_mib();
    let res = window
        .single()
        .map(|w| (w.physical_width(), w.physical_height()))
        .ok();
    let line = json!({
        "t": t,
        "phase": format!("{:?}", probe.phase),
        "state": format!("{:?}", game.get()),
        "frame_ms": stats(&frames),
        "main_ms": stats(&mains),
        "gpu_frame_ms": stats(&gpu_frames),
        "ring": RING_COUNTS.iter().map(|c| c.load(std::sync::atomic::Ordering::Relaxed)).collect::<Vec<_>>(),
        "render_prepare_ms": stats(&col(0)),
        "render_graph_ms": stats(&col(1)),
        "render_total_ms": stats(&col(2)),
        "meshes_started": started,
        "meshes_shown": shown,
        "rss_mib": rss, "peak_mib": peak,
        "window": res,
        "scene": scene,
        "server": server_stats(
            &server.runs,
            MobTraffic {
                messages: server.mob_messages,
                bytes: server.mob_bytes,
                motion_messages: server.motion_messages,
                motion_bytes: server.motion_bytes,
            },
            1.,
        ),
        "server_mobs": server.mobs,
        "server_awake_mobs": server.awake_mobs,
        "server_bytes_sent_per_s": server.bytes_sent_per_second,
        "client_mobs": probe.client_mobs,
    });
    probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();

    // phases
    if deadline.is_some_and(|d| t >= d)
        && matches!(
            probe.phase,
            Phase::Menu | Phase::Loading | Phase::Measuring(_)
        )
    {
        let line = json!({
            "summary": true,
            "completed": false,
            "in_game_at": probe.in_game_at,
            "chunks": chunks,
            "client_mobs": probe.client_mobs,
            "server_mobs": server.mobs,
        "server_awake_mobs": server.awake_mobs,
            "rss_mib": rss,
        });
        probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
        probe.phase = Phase::Done(t);
    } else if let (Some(settle), Some(in_game), Phase::Loading) =
        (settle, probe.in_game_at, probe.phase)
    {
        if t - in_game >= settle {
            probe.phase = Phase::Measuring(t);
            probe.measure_start_meshes = (started, shown);
            probe.measure_start_chunks = chunks;
            let line = json!({"settled_at": t, "in_game_at": in_game});
            probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
        }
    } else if settle.is_none() && *game.get() == GameState::Game && probe.phase == Phase::Loading {
        let key = (chunks, shown);
        match probe.last_change {
            Some((c, s, at)) if (c, s) == key => {
                if at.elapsed().as_secs_f64() > stable_secs() {
                    probe.phase = Phase::Measuring(t);
                    probe.measure_start_meshes = (started, shown);
                    probe.measure_start_chunks = chunks;
                    let in_game = probe.in_game_at.unwrap_or(0.);
                    let line = json!({"settled_at": t - stable_secs(), "in_game_at": in_game});
                    probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
                }
            }
            _ => probe.last_change = Some((chunks, shown, now)),
        }
    } else if let Phase::Measuring(since) = probe.phase {
        if t - since >= probe.measure_secs {
            let render = probe.measure_render.clone();
            let colr = |i: usize| render.iter().map(|r| r[i]).collect::<Vec<_>>();
            let passes: serde_json::Map<String, serde_json::Value> = probe
                .passes
                .iter()
                .map(|(k, (s, n))| (k.clone(), json!(s / *n as f64)))
                .collect();
            let line = json!({
                    "summary": true,
                    "completed": true,
                    "in_game_at": probe.in_game_at,
                    "measure_s": t - since,
                    "chunks_at_start": probe.measure_start_chunks,
                    "chunks": chunks,
                    "client_mobs": probe.client_mobs,
                    "server_mobs": server.mobs,
            "server_awake_mobs": server.awake_mobs,
                    "server_bytes_sent_per_s": server.bytes_sent_per_second,
                    "server": server_stats(
                        &probe.measure_server,
                        MobTraffic {
                            messages: probe.measure_mob_messages,
                            bytes: probe.measure_mob_bytes,
                            motion_messages: probe.measure_motion_messages,
                            motion_bytes: probe.measure_motion_bytes,
                        },
                        t - since,
                    ),
                    "frame_ms": stats(&probe.measure_frames),
                    "main_ms": stats(&probe.measure_mains),
                    "gpu_frame_ms": stats(&probe.measure_gpu),
                    "render_prepare_ms": stats(&colr(0)),
                    "render_graph_ms": stats(&colr(1)),
                    "render_total_ms": stats(&colr(2)),
                    "meshes_started_during": started - probe.measure_start_meshes.0,
                    "meshes_shown_during": shown - probe.measure_start_meshes.1,
                    "passes": passes,
                    "scene": scene,
                    // the solid triangles and vertices of each group, for the census
                    "groups": map.as_ref().map(|m| m.render.iter().map(|(g, r)| {
                        [g.x as i64, g.y as i64, g.z as i64, r.triangles[0] as i64, r.vertices[0] as i64]
                    }).collect::<Vec<_>>()),
                    "rss_mib": rss,
                    "group_blocks": map.as_ref().and_then(|m| group_blocks(m)),
                });
            probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
            if let (Some(map), Some(path)) = (&map, std::env::var_os("RUSTCRAFT_PERF_DUMP")) {
                dump_chunks(map, std::path::Path::new(&path));
            }
            if std::env::var_os("RUSTCRAFT_PERF_SNAP").is_none() {
                let shot = probe.path.with_extension("png");
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(shot));
            }
            probe.phase = Phase::Done(t);
        }
    } else if let Phase::Done(since) = probe.phase {
        // the frame after the measure: `look` turned the camera before it was placed
        if !probe.snapped && std::env::var_os("RUSTCRAFT_PERF_SNAP").is_some() {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(probe.path.with_extension("png")));
            probe.snapped = true;
        }
        if t - since > 3. {
            exit.write(AppExit::Success);
        }
    }
}

/// `RUSTCRAFT_PERF_DUMP=FILE`: every chunk the client holds, written into FILE once the measure
/// ends, for the census (`world/rendering/census.rs`, `CENSUS_DUMP`): for each, its position as
/// three little-endian i32, the length of its bytes as a u32, and its bytes (the chunk as a
/// game message: bincode, then lz4).
fn dump_chunks(map: &ClientWorldMap, path: &std::path::Path) {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).expect("the dump file"));
    for pos in map.blocks.chunk_positions() {
        let bytes = shared::game_message_to_payload(map.blocks.chunk(pos).unwrap());
        for v in pos.to_array() {
            out.write_all(&v.to_le_bytes()).unwrap();
        }
        out.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
        out.write_all(&bytes).unwrap();
    }
}

/// `RUSTCRAFT_PERF_GROUP=x,y,z`: the blocks of the chunks of that group the client holds, by
/// kind, and its chunks, to check the census against.
fn group_blocks(map: &ClientWorldMap) -> Option<serde_json::Value> {
    let group = std::env::var("RUSTCRAFT_PERF_GROUP").ok()?;
    let mut parts = group.split(',').map(|part| part.parse().ok());
    let group = IVec3::new(parts.next()??, parts.next()??, parts.next()??);
    let render = map.render.get(&group)?;
    let mut counts: std::collections::BTreeMap<String, u64> = Default::default();
    for chunk_pos in &render.chunks {
        let Some(chunk) = map.blocks.chunk(*chunk_pos) else {
            *counts.entry("<not loaded>".into()).or_default() += 1;
            continue;
        };
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    if let Some(b) = chunk.get(IVec3::new(x, y, z)) {
                        *counts.entry(format!("{:?}", b.id)).or_default() += 1;
                    }
                }
            }
        }
    }
    Some(json!({"group": group.to_array(), "chunks": render.chunks.len(), "blocks": counts}))
}

/// The server's loop over `secs` seconds: its work per tick (all runs, ticking or not, over the
/// ticks), the time of the runs that ticked, the share of the time it worked, the ticks a second
/// and the mob messages and bytes per tick, in all and on the unreliable channel of the motions.
/// Null without a server (or before it runs).
fn server_stats(runs: &[(f64, u32)], mobs: MobTraffic, secs: f64) -> serde_json::Value {
    let ticks: u32 = runs.iter().map(|r| r.1).sum();
    if runs.is_empty() || ticks == 0 {
        return json!(null);
    }
    let busy: f64 = runs.iter().map(|r| r.0).sum();
    let ticking: Vec<f64> = runs.iter().filter(|r| r.1 > 0).map(|r| r.0).collect();
    json!({
        "work_ms_per_tick": busy / ticks as f64,
        "tick_run_ms": stats(&ticking),
        "busy_fraction": busy / (secs * 1e3),
        "ticks_per_s": ticks as f64 / secs,
        "mob_messages_per_tick": mobs.messages as f64 / ticks as f64,
        "mob_bytes_per_tick": mobs.bytes as f64 / ticks as f64,
        "mob_motion_messages_per_tick": mobs.motion_messages as f64 / ticks as f64,
        "mob_motion_bytes_per_tick": mobs.motion_bytes as f64 / ticks as f64,
    })
}

/// The mob messages the server sent, and their bytes, in all and on the channel of the motions.
struct MobTraffic {
    messages: u64,
    bytes: u64,
    motion_messages: u64,
    motion_bytes: u64,
}

/// Counts the mobs shown.
fn count_mobs(mut probe: ResMut<Probe>, mobs: Query<(), With<crate::mob::MobRoot>>) {
    probe.client_mobs = mobs.iter().count();
}

fn env_secs(name: &str) -> Option<f64> {
    std::env::var(name).ok().and_then(|s| s.parse().ok())
}

/// `RUSTCRAFT_PERF_LOOK=yaw,pitch` (degrees; pitch > 0 looks down) keeps the camera so, and
/// `RUSTCRAFT_PERF_SNAP=yaw,pitch` once the measure has ended.
fn look(probe: Res<Probe>, mut controllers: Query<&mut crate::camera::CameraController>) {
    let snap = matches!(probe.phase, Phase::Done(_))
        .then(|| std::env::var("RUSTCRAFT_PERF_SNAP").ok())
        .flatten();
    let Some(look) = snap.or_else(|| std::env::var("RUSTCRAFT_PERF_LOOK").ok()) else {
        return;
    };
    let Some((yaw, pitch)) = look.split_once(',') else {
        return;
    };
    let (yaw, pitch): (f32, f32) = (yaw.parse().unwrap(), pitch.parse().unwrap());
    for mut c in &mut controllers {
        c.angle_x = yaw.to_radians();
        c.angle_y = pitch.to_radians();
    }
}

/// The GPU time of whole frames, shadows and passes with no span of their own included: a
/// timestamp at the start of the render graph and one after its submission, read back a few
/// frames later without waiting (a ring of slots).
pub static GPU_FRAMES: Mutex<Vec<f64>> = Mutex::new(Vec::new());

const SLOTS: usize = 8;
pub static RING_COUNTS: [std::sync::atomic::AtomicUsize; 4] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 4];

struct Slot {
    readback: wgpu::Buffer,
    /// Mapped and ready to read, once the map asked for completes.
    ready: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Resource)]
struct GpuRing {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    slots: Vec<Slot>,
    frame: usize,
    /// Whether the current frame stamped its start.
    stamped: bool,
    period_ns: f32,
}

struct GpuRingPlugin;

impl Plugin for GpuRingPlugin {
    fn build(&self, _app: &mut App) {}
    fn finish(&self, app: &mut App) {
        gpu_ring(app);
    }
}

fn gpu_ring(app: &mut App) {
    use bevy::render::renderer::{RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue};
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    let world = render_app.world_mut();
    let device = world.resource::<RenderDevice>().wgpu_device().clone();
    let period_ns = world.resource::<RenderQueue>().get_timestamp_period();
    let buffer = |label, usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 256 * SLOTS as u64,
            usage,
            mapped_at_creation: false,
        })
    };
    let ring = GpuRing {
        queries: device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("perf_ring"),
            ty: wgpu::QueryType::Timestamp,
            count: 2 * SLOTS as u32,
        }),
        resolved: buffer(
            "perf_ring_resolved",
            wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        ),
        slots: (0..SLOTS)
            .map(|_| Slot {
                readback: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("perf_ring_readback"),
                    size: 16,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                ready: None,
            })
            .collect(),
        frame: 0,
        stamped: false,
        period_ns,
    };
    world.insert_resource(ring);
    render_app.add_systems(
        RenderGraph,
        (
            ring_begin.in_set(RenderGraphSystems::Begin),
            ring_end.after(RenderGraphSystems::Submit),
        ),
    );
}

fn stamp(queries: &wgpu::QuerySet, encoder: &mut wgpu::CommandEncoder, index: u32) {
    encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some("perf_ring"),
        timestamp_writes: Some(wgpu::ComputePassTimestampWrites {
            query_set: queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: None,
        }),
    });
}

fn ring_begin(
    mut ring: ResMut<GpuRing>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut pending: ResMut<bevy::render::renderer::PendingCommandBuffers>,
) {
    RING_COUNTS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = device.wgpu_device().poll(wgpu::PollType::Poll);
    ring.frame += 1;
    let i = ring.frame % SLOTS;
    let period = ring.period_ns as f64;
    let slot = &mut ring.slots[i];
    if let Some(ready) = &slot.ready {
        if !ready.load(std::sync::atomic::Ordering::Acquire) {
            ring.stamped = false;
            RING_COUNTS[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        {
            let range = slot.readback.slice(..).get_mapped_range();
            let a = u64::from_le_bytes(range[0..8].try_into().unwrap());
            let b = u64::from_le_bytes(range[8..16].try_into().unwrap());
            GPU_FRAMES
                .lock()
                .unwrap()
                .push(b.saturating_sub(a) as f64 * period / 1e6);
        }
        slot.readback.unmap();
        slot.ready = None;
    }
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    stamp(&ring.queries, &mut encoder, 2 * i as u32);
    pending.push([encoder.finish()]);
    ring.stamped = true;
}

fn ring_end(
    mut ring: ResMut<GpuRing>,
    device: Res<bevy::render::renderer::RenderDevice>,
    queue: Res<bevy::render::renderer::RenderQueue>,
) {
    if !ring.stamped {
        return;
    }
    let i = ring.frame % SLOTS;
    let mut encoder = device.wgpu_device().create_command_encoder(&default());
    stamp(&ring.queries, &mut encoder, 2 * i as u32 + 1);
    let at = 2 * i as u32;
    encoder.resolve_query_set(&ring.queries, at..at + 2, &ring.resolved, 256 * i as u64);
    encoder.copy_buffer_to_buffer(
        &ring.resolved,
        256 * i as u64,
        &ring.slots[i].readback,
        0,
        16,
    );
    queue.submit([encoder.finish()]);
    RING_COUNTS[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ready.clone();
    ring.slots[i]
        .readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |r| {
            RING_COUNTS[3].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if r.is_ok() {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        });
    ring.slots[i].ready = Some(ready);
}

/// `RUSTCRAFT_PERF_RD=N` sets the render distance to N two seconds into the game, as a player
/// raising it: joining at 64 straight away fails (the server's reliable channel overflows).
fn raise_render_distance(
    game: Res<State<GameState>>,
    mut since: Local<Option<Instant>>,
    mut done: Local<bool>,
    mut distance: ResMut<crate::world::RenderDistance>,
) {
    let Some(rd) = std::env::var("RUSTCRAFT_PERF_RD")
        .ok()
        .and_then(|rd| rd.parse::<u32>().ok())
    else {
        return;
    };
    if *done || *game.get() != GameState::Game {
        return;
    }
    let since = since.get_or_insert_with(Instant::now);
    if since.elapsed().as_secs_f64() > 2. {
        distance.set(rd);
        *done = true;
    }
}

/// `RUSTCRAFT_PERF_WALK=STEPS,BLOCKS,SECS` takes the player BLOCKS blocks east STEPS times, one
/// every SECS seconds from 5 s into the game, 120 high (`/tp ~BLOCKS 120 ~`): a player crossing
/// new land, which the animals are born in as it comes near.
fn walk(
    game: Res<State<GameState>>,
    mut since: Local<Option<Instant>>,
    mut steps: Local<u32>,
    client: Option<ResMut<bevy_renet::RenetClient>>,
) {
    use crate::network::SendGameMessageExtension;
    let Some([count, blocks, secs]) = std::env::var("RUSTCRAFT_PERF_WALK").ok().and_then(|walk| {
        let values: Vec<f64> = walk.split(',').filter_map(|v| v.parse().ok()).collect();
        <[f64; 3]>::try_from(values).ok()
    }) else {
        return;
    };
    let Some(mut client) = client else {
        return;
    };
    if *game.get() != GameState::Game || f64::from(*steps) >= count {
        return;
    }
    let since = since.get_or_insert_with(Instant::now);
    if since.elapsed().as_secs_f64() >= 5. + secs * f64::from(*steps) {
        client.send_game_message(shared::messages::ClientToServerMessage::ChatMessage(
            shared::messages::ChatMessageRequest {
                content: format!("/tp ~{blocks} 120 ~"),
            },
        ));
        *steps += 1;
    }
}

/// How long the chunks held and the meshes shown must stay the same for the loading to be over:
/// `RUSTCRAFT_PERF_STABLE`, default 15 s (the server pauses between batches at large distances).
fn stable_secs() -> f64 {
    std::env::var("RUSTCRAFT_PERF_STABLE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(15.)
}

/// Every 10 s, the 25 largest archetypes (entity count and the short names of their
/// components) into the probe's file.
fn archetypes(world: &mut World, mut last: Local<Option<Instant>>) {
    if last.is_some_and(|l| l.elapsed().as_secs_f64() < 10.) {
        return;
    }
    *last = Some(Instant::now());
    let components = world.components();
    let mut list: Vec<(usize, String)> = world
        .archetypes()
        .iter()
        .filter(|a| !a.is_empty())
        .map(|a| {
            let names: Vec<String> = a
                .components()
                .iter()
                .filter_map(|c| components.get_info(*c))
                .map(|info| {
                    let name = info.name().to_string();
                    name.rsplit("::").next().unwrap_or(&name).to_string()
                })
                .collect();
            (a.len() as usize, names.join(","))
        })
        .collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.0));
    list.truncate(25);
    let t = world.resource::<Probe>().started.elapsed().as_secs_f64();
    let line = json!({"archetypes_at": t, "top": list});
    world
        .resource_mut::<Probe>()
        .out
        .write_all(format!("{line}\n").as_bytes())
        .unwrap();
}
