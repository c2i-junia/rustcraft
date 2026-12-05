//! The data of a performance report, written beside its text for the report viewer
//! (`tools/perf-viewer/`): the recording as it was measured (frames, seconds, events, the log),
//! with the suspects the text found. The viewer adds it up itself; the text stays the report
//! for a person or an agent who reads it alone.
//!
//! `version` grows when a field changes meaning or goes; a new field leaves it.

use serde_json::{json, Value};

use super::{
    in_game, is_wrapper, suspects, worst_hitches, Event, EventKind, Place, Recording, Second, Stats,
};
use crate::perf_report::recorder::{FrameSystem, WINDOW_SECS};

pub const FORMAT: &str = "rustcraft-perf-report";
pub const VERSION: u32 = 1;

/// `x` with two decimals at most, which a measure in ms or a percent never needs more of.
fn r(x: f32) -> f64 {
    (f64::from(x) * 100.).round() / 100.
}

fn stats(s: &Option<Stats>) -> Value {
    match s {
        Some(s) => json!({
            "n": s.n, "mean": r(s.mean), "p50": r(s.p50), "p95": r(s.p95), "p99": r(s.p99),
            "max": r(s.max),
        }),
        None => Value::Null,
    }
}

fn floats(values: &[f32]) -> Value {
    values.iter().map(|v| r(*v)).collect()
}

/// The measures of a list of a second (zones, systems): `[name id, total ms, runs, longest ms]`.
fn measures(list: &[(u16, f32, u32, f32)]) -> Value {
    list.iter()
        .map(|&(id, total, calls, max)| json!([id, r(total), calls, r(max)]))
        .collect()
}

fn second(s: &Second) -> Value {
    json!({
        "t": r(s.t),
        "state": s.state,
        "ui": s.ui,
        "in_game": in_game(s),
        "frame": stats(&s.frame),
        "main": stats(&s.main),
        "phases": floats(&s.phases_mean),
        "outside": floats(&s.outside_mean),
        "render_prepare": stats(&s.render_prepare),
        "render_graph": stats(&s.render_graph),
        "render": stats(&s.render_total),
        "gpu": stats(&s.gpu),
        "passes": s.passes.iter().map(|&(id, gpu, cpu)| json!([id, r(gpu), r(cpu)])).collect::<Value>(),
        "zones": measures(&s.scopes),
        "systems": measures(&s.systems),
        "hitches": s.hitches,
        "minimap": (s.minimap.frames > 0).then_some(s.minimap),
        "chunks": s.chunks,
        "groups": s.groups,
        "backlog": s.backlog,
        "meshes_started": s.meshes_started,
        "meshes_shown": s.meshes_shown,
        "chunks_received": s.chunks_received,
        "chunks_pending": s.chunks_pending,
        "messages_decoding": s.messages_decoding,
        "entities": s.entities,
        "render_load": s.render_load.map(|l| json!({
            "visible_meshes": l.visible_meshes,
            "visible_chunks": l.visible_chunks,
            "visible_triangles": l.visible_triangles,
            "chunk_meshes": l.chunk_meshes,
            "uploads": l.uploads,
            "upload_bytes": l.upload_bytes,
        })),
        "mobs": s.mobs,
        "rss_mib": r(s.rss_mib),
        "peak_mib": r(s.peak_mib),
        "cpu_busy": r(s.cpu_busy),
        "cpu_game": r(s.cpu_game),
        "player": s.player.map(|p| json!({
            "position": [r(p.position.x), r(p.position.y), r(p.position.z)],
            "yaw": r(p.yaw),
            "pitch": r(p.pitch),
            "speed": r(p.speed),
            "flying": p.flying,
        })),
        "day_tick": s.day_tick,
        "weather": s.weather,
        "render_distance": s.render_distance,
        "server": s.server.map(|v| json!({
            "runs": v.runs,
            "ticks": v.ticks,
            "tick": stats(&v.tick_runs),
            "fixed_tick": stats(&v.fixed_ticks),
            "fixed_ticks_over_50_ms": v.slow_ticks_count,
            "busy": r(v.busy),
            "mobs": v.mobs,
            "awake_mobs": v.awake_mobs,
            "clients": v.clients,
            "sent_kib_s": r(v.sent_kib_s),
            "mob_messages": v.mob_messages,
            "chunks_loaded": v.chunks_loaded,
            "dirty_chunks": v.dirty_chunks,
            "generation_queue": v.generation_queue,
            "generation_threads": v.generation_threads,
            "generation_queue_limit": v.generation_queue_limit,
            "generated_s": r(v.generated_s),
            "read_s": r(v.read_s),
            "dropped_s": r(v.dropped_s),
            "sent_chunks_s": r(v.sent_chunks_s),
            "sent_chunk_kib_s": r(v.sent_chunk_kib_s),
        })),
        "net": s.net.map(|n| json!({
            "rtt_ms": r(n.rtt_ms),
            "loss": r(n.loss),
            "sent_kib_s": r(n.sent_kib_s),
            "received_kib_s": r(n.received_kib_s),
        })),
        "messages": s.messages.iter().map(|&(id, n)| json!([id, n])).collect::<Value>(),
    })
}

fn named(list: &[(&'static str, f32)]) -> Value {
    list.iter()
        .map(|(name, ms)| json!([name, r(*ms)]))
        .collect()
}

fn frame_systems(list: &[FrameSystem]) -> Value {
    list.iter()
        .map(|(name, ms, place)| {
            let place = if is_wrapper(name) {
                Place::Wrapper
            } else {
                *place
            };
            json!([name, r(*ms), place.name()])
        })
        .collect()
}

fn event(e: &Event) -> Value {
    let t = r(e.t);
    match &e.kind {
        EventKind::Hitch {
            frame,
            main,
            phases,
            outside,
            render,
            scopes,
            main_scopes,
            systems,
        } => json!({
            "t": t, "kind": "hitch",
            "frame": r(*frame), "main": r(*main), "phases": floats(phases),
            "outside": floats(outside), "render": r(*render),
            "zones": named(scopes), "main_zones": named(main_scopes),
            "systems": frame_systems(systems),
        }),
        EventKind::Mark => json!({ "t": t, "kind": "mark" }),
        EventKind::State(text) => json!({ "t": t, "kind": "state", "text": text }),
        EventKind::Setting(text) => json!({ "t": t, "kind": "setting", "text": text }),
        EventKind::Window(text) => json!({ "t": t, "kind": "window", "text": text }),
        EventKind::Report(text) => json!({ "t": t, "kind": "report", "text": text }),
    }
}

/// The report's data, as the viewer reads it.
pub fn json(rec: &Recording) -> Value {
    let since = |at: std::time::Instant| r(at.saturating_duration_since(rec.origin).as_secs_f32());
    let game: Vec<&Second> = rec.seconds.iter().filter(|s| in_game(s)).collect();
    let worst = worst_hitches(&rec.events, 10);
    // A frame: t, frame, main, the 5 steps of main, the 3 parts outside it, the render thread's
    let frames: Vec<Value> = rec
        .frames
        .iter()
        .map(|f| {
            let mut row = vec![r(f.t), r(f.frame), r(f.main)];
            row.extend(f.phases.iter().chain(&f.outside).map(|v| r(*v)));
            row.push(r(f.render));
            json!(row)
        })
        .collect();
    json!({
        "format": FORMAT,
        "version": VERSION,
        "written_at": rec.written_at.to_rfc3339(),
        "started_at": rec.started_at.to_rfc3339(),
        "reason": rec.reason,
        "now": r(rec.now),
        "from": r((rec.now - WINDOW_SECS).max(0.)),
        "refresh_hz": rec.refresh_hz,
        "gpu_timing": rec.gpu_timing,
        "debug_build": rec.debug_build,
        "header": rec.header.iter().map(|(k, v)| json!([k, v])).collect::<Value>(),
        "names": rec.names,
        // Where each named system runs, by its name's index: null for a zone, a pass, a message
        "places": rec.names.iter().enumerate().map(|(id, name)| {
            if is_wrapper(name) {
                Some(Place::Wrapper.name())
            } else {
                rec.places.get(&(id as u16)).map(|place| place.name())
            }
        }).collect::<Vec<_>>(),
        "frame_columns": [
            "t", "frame", "main", "first", "fixed", "update", "post", "last",
            "wait render", "extract", "other", "render",
        ],
        "frames": frames,
        "seconds": rec.seconds.iter().map(second).collect::<Value>(),
        "events": rec.events.iter().map(event).collect::<Value>(),
        "frame_diagnostics": rec.frames.iter().filter(|f| f.frame >= 33.3).map(|f| json!({
            "t": r(f.t),
            "preceding_render_id": f.preceding_render_id,
            "minimap": (f.minimap.frames > 0).then_some(f.minimap),
        })).collect::<Value>(),
        "render_call_columns": super::super::render_trace::STAGES,
        "slow_render_frames": rec.render_traces.iter().map(|trace| json!({
            "t": since(trace.at),
            "sample": trace,
        })).collect::<Value>(),
        "server_tick_work_columns": shared::perf::server::WORK_NAMES,
        "slow_server_ticks": rec.slow_ticks().map(|s| json!({
            "t": since(s.start),
            "sample": s,
        })).collect::<Value>(),
        "slow_server_loops": rec.slow_loops().map(|s| json!({
            "t": since(s.start),
            "sample": s,
        })).collect::<Value>(),
        "suspects": suspects(rec, &game, &worst),
        "log": {
            "problems": rec.log.problems.iter().map(|p| json!({
                "level": p.level.to_string(),
                "target": p.target,
                "message": p.message,
                "count": p.count,
                "first": since(p.first),
                "last": since(p.last),
            })).collect::<Value>(),
            "infos": rec.log.infos.iter().map(|(at, target, message)| {
                json!([since(*at), target, message])
            }).collect::<Value>(),
        },
    })
}
