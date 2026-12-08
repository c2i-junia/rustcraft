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
//!
//! `RUSTCRAFT_PERF_FLY=SECS[,LOW,HIGH[,FORWARD]]` flies the player as one does with the keys
//! (`fly`): a fast flight over land, with nothing the server has to correct, or a dive.
//! `RUSTCRAFT_PERF_TP=X,Y,Z` takes the player there as the flight begins.
//!
//! `RUSTCRAFT_PERF_PORTALS=SECS` shoots the portal gun every SECS seconds of the measure
//! (`shoot_portals`), and every frame of the measure over 25 ms is written as a line.

use std::io::Write;
use std::time::Instant;

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::renderer::RenderAdapterInfo;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::{PresentMode, PrimaryWindow, WindowResolution};
use serde_json::json;
use shared::world::world_position_to_chunk_position;

use crate::perf_report::timing::{GPU_FRAMES, RENDER_TIMES, RING_COUNTS};
use crate::state::GameState;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::menus::MenuState;
use crate::world::rendering::render::{MESHES_SHOWN, MESHES_STARTED};
use crate::world::{group_origin, liquid_group_origin, ClientWorldMap, MaterialResource};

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
    // the render thread's and the GPU's clocks are `perf_report::timing`'s, on with the measures
    shared::perf::set_enabled(true);
    // the performance report may have added them (`RUSTCRAFT_PERF_REPORT`)
    if !app.is_plugin_added::<RenderDiagnosticsPlugin>() {
        app.add_plugins(RenderDiagnosticsPlugin);
    }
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
    app.add_systems(PreUpdate, fly.after(bevy::input::InputSystems));
    app.add_systems(PreUpdate, shoot_portals.after(bevy::input::InputSystems));
    app.add_systems(
        Update,
        (
            // the camera's set, not `camera_control_system`: the loading card runs a second instance of
            // it, and a system added twice cannot be ordered against
            look.before(crate::state::GameSet::Camera),
            raise_render_distance,
            walk,
        ),
    );
    app.add_systems(Last, archetypes.after(frame_end));
    app.add_systems(Last, (count_mobs, frame_end).chain());
}

fn frame_start(mut probe: ResMut<Probe>) {
    let now = Instant::now();
    if let Some(last) = probe.last_frame {
        let ms = (now - last).as_secs_f64() * 1e3;
        probe.frames.push(ms);
        if matches!(probe.phase, Phase::Measuring(_)) {
            probe.measure_frames.push(ms);
            if ms > 25. {
                let t = probe.started.elapsed().as_secs_f64();
                let main = probe.mains.last().copied().unwrap_or(0.);
                let line = json!({"slow_frame": ms, "main": main, "t": t});
                probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
            }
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
        use crate::world::GlobalMaterial;
        let hidden: &[GlobalMaterial] = match hide.as_str() {
            "liquid" => &[GlobalMaterial::Liquids],
            _ => &[GlobalMaterial::Blocks, GlobalMaterial::OpaqueBlocks],
        };
        let wanted: Vec<_> = hidden
            .iter()
            .filter_map(|material| materials.chunk_materials.get(material))
            .collect();
        if !wanted.is_empty() {
            for (entity, _, _) in &meshes {
                if material_of
                    .get(entity)
                    .is_ok_and(|m| wanted.contains(&&m.0))
                {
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
    let server = crate::local_server::take_perf();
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
        let bytes = shared::encode_stored(map.blocks.chunk(pos).unwrap());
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
    for chunk_pos in render.chunks.iter() {
        let Some(chunk) = map.blocks.chunk(chunk_pos) else {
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

/// `RUSTCRAFT_PERF_FLY=SECS[,LOW,HIGH]` flies the player with its keys: 3 s into the game it
/// turns creative (`/gamemode creative`), takes off (the fly key, again until it flies), rises
/// to 150 high, then flies forward sprinting, 40 blocks a second, where the camera looks
/// (`RUSTCRAFT_PERF_LOOK`), for SECS seconds, and lets the keys go. With LOW and HIGH, it dives
/// and climbs between them all the while (40 blocks a second up or down too): the layers of
/// chunks under it come and go, as in a flight over hills or into the Abyss. FORWARD `0` keeps
/// it over the same column: a dive straight down and up again, as into the shaft of the Abyss,
/// once `RUSTCRAFT_PERF_TP=X,Y,Z` (sent as `/tp X Y Z` with `/gamemode creative`) put it there.
fn fly(
    game: Res<State<GameState>>,
    mut since: Local<Option<Instant>>,
    mut stage: Local<(u8, Option<Instant>)>,
    mut diving: Local<bool>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    key_map: Res<crate::state::KeyMap>,
    client: Option<ResMut<bevy_renet::RenetClient>>,
    player: Query<&shared::players::Player, With<crate::player::CurrentPlayerMarker>>,
) {
    use crate::input::data::GameAction;
    use crate::network::SendGameMessageExtension;
    let Some(fly_env) = std::env::var("RUSTCRAFT_PERF_FLY").ok() else {
        return;
    };
    let values: Vec<f32> = fly_env.split(',').filter_map(|v| v.parse().ok()).collect();
    let secs = f64::from(values[0]);
    let zigzag = (values.len() >= 3).then(|| (values[1], values[2]));
    let forward_on = values.get(3).is_none_or(|forward| *forward != 0.);
    let (Some(mut client), Ok(player)) = (client, player.single()) else {
        return;
    };
    if *game.get() != GameState::Game {
        return;
    }
    let key = |action| {
        key_map
            .map
            .get(&action)
            .and_then(|keys| keys.first().copied())
    };
    let (Some(fly), Some(up), Some(down), Some(forward), Some(sprint)) = (
        key(GameAction::ToggleFlyMode),
        key(GameAction::Jump),
        key(GameAction::FlyDown),
        key(GameAction::MoveForward),
        key(GameAction::Sprint),
    ) else {
        return;
    };
    let t = since
        .get_or_insert_with(Instant::now)
        .elapsed()
        .as_secs_f64();
    keys.release(fly);
    match stage.0 {
        0 if t >= 3. => {
            client.send_game_message(shared::messages::ClientToServerMessage::ChatMessage(
                shared::messages::ChatMessageRequest {
                    content: "/gamemode creative".into(),
                },
            ));
            if let Ok(tp) = std::env::var("RUSTCRAFT_PERF_TP") {
                client.send_game_message(shared::messages::ClientToServerMessage::ChatMessage(
                    shared::messages::ChatMessageRequest {
                        content: format!("/tp {}", tp.replace(',', " ")),
                    },
                ));
            }
            stage.0 = 1;
        }
        // the key again each second until the server lets it fly
        1 if t >= 4. && !player.is_flying => {
            if ((t * 10.) as u64).is_multiple_of(10) {
                keys.press(fly);
            }
        }
        1 if player.is_flying => {
            keys.press(up);
            if player.position.y >= 150. {
                keys.release(up);
                *stage = (2, Some(Instant::now()));
            }
        }
        2 => {
            let flying = stage
                .1
                .is_some_and(|start| start.elapsed().as_secs_f64() < secs);
            for key in [forward, sprint] {
                if flying && forward_on {
                    keys.press(key);
                } else {
                    keys.release(key);
                }
            }
            if let Some((low, high)) = zigzag.filter(|_| flying) {
                let y = player.position.y;
                if y <= low {
                    *diving = false;
                } else if y >= high {
                    *diving = true;
                }
                keys.release(if *diving { up } else { down });
                keys.press(if *diving { down } else { up });
            } else {
                keys.release(up);
                keys.release(down);
            }
        }
        _ => {}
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

/// `RUSTCRAFT_PERF_PORTALS=SECS`: 3 s into the game, turns creative and gives the player a
/// portal gun (`/give portal_gun 1`), selects it, then, while the measure lasts, shoots it every
/// SECS seconds, blue and orange in turn, each shot at the ground 40° down and 50° further
/// round than the one before: each shot moves a portal, the first two open the pair.
fn shoot_portals(
    game: Res<State<GameState>>,
    mut probe: ResMut<Probe>,
    mut since: Local<Option<Instant>>,
    mut state: Local<(u8, u32, Option<Instant>)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    client: Option<ResMut<bevy_renet::RenetClient>>,
    player: Query<&shared::players::Player, With<crate::player::CurrentPlayerMarker>>,
    mut controllers: Query<&mut crate::camera::CameraController>,
) {
    use crate::network::SendGameMessageExtension;
    use shared::world::ItemId;
    let Some(secs) = env_secs("RUSTCRAFT_PERF_PORTALS") else {
        return;
    };
    let (Some(mut client), Ok(player)) = (client, player.single()) else {
        return;
    };
    if *game.get() != GameState::Game {
        return;
    }
    let t = since
        .get_or_insert_with(Instant::now)
        .elapsed()
        .as_secs_f64();
    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for digit in DIGITS {
        keys.release(digit);
    }
    for button in [MouseButton::Left, MouseButton::Right] {
        mouse.release(button);
    }
    let (stage, shots, last) = &mut *state;
    match *stage {
        0 if t >= 3. => {
            for command in ["/gamemode creative", "/give portal_gun 1"] {
                client.send_game_message(shared::messages::ClientToServerMessage::ChatMessage(
                    shared::messages::ChatMessageRequest {
                        content: command.into(),
                    },
                ));
            }
            *stage = 1;
        }
        1 => {
            let slot = (0..9u32).find(|slot| {
                player
                    .inventory
                    .inner
                    .get(slot)
                    .is_some_and(|stack| stack.item_id == ItemId::PortalGun)
            });
            if let Some(slot) = slot {
                keys.press(DIGITS[slot as usize]);
                *stage = 2;
            }
        }
        2 if matches!(probe.phase, Phase::Measuring(_)) => {
            let yaw = (*shots as f32 * 50.0).to_radians();
            for mut c in &mut controllers {
                c.angle_x = yaw;
                c.angle_y = 40f32.to_radians();
            }
            // The camera turns this frame, the shot goes the frame after
            if last.is_none_or(|last| last.elapsed().as_secs_f64() >= secs) {
                *last = Some(Instant::now());
                *stage = 3;
            }
        }
        3 => {
            mouse.press(if (*shots).is_multiple_of(2) {
                MouseButton::Left
            } else {
                MouseButton::Right
            });
            let at = probe.started.elapsed().as_secs_f64();
            let line = json!({"portal_shot": *shots, "t": at});
            probe.out.write_all(format!("{line}\n").as_bytes()).unwrap();
            *shots += 1;
            *stage = 2;
        }
        _ => {}
    }
}
