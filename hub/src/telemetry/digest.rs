//! The digest of the telemetry for an agent: `GET /v1/admin/telemetry/digest?since=`, English
//! text that says how to read it, how the period went against the one before, the levers that
//! cost the players most (with who they hit, where, since when, and where in the code), the
//! builds that made things worse, the machines left behind, and the servers.

use std::{collections::HashMap, fmt::Write};

use axum::{
    extract::State,
    http::header::CONTENT_TYPE,
    response::{IntoResponse, Response},
};
use rustcraft_protocol::api::ErrorCode;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use time::{format_description::well_known::Rfc3339, Duration, OffsetDateTime};

use super::{
    admin::{culprit_rows, first_seen, machine_rows, mod_times, server_rows, slow_work, BUDGET_MS},
    rollup::{daily_rows, rows_between},
    stats::{by_commit, changes, figures, matched, Change, Figures, MIN_HOURS},
    tokens::Reader,
};
use crate::{admin_web::ApiQuery, error::AppError, AppState};

/// The levers of each list.
const LEVERS: usize = 8;
/// The worst moments shown of a lever.
const WORST: usize = 3;
/// A server tick over this is slow (20 ticks a second).
const TICK_BUDGET_MS: f64 = 50.;
/// The days before the period whose builds a regression is looked for against.
const REGRESSION_DAYS: i64 = 14;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DigestQuery {
    since: Option<String>,
}

/// `GET /v1/admin/telemetry/digest?since=<RFC 3339>` (the last 24 hours by default):
/// `text/plain`.
pub(super) async fn digest(
    State(state): State<AppState>,
    _reader: Reader,
    ApiQuery(query): ApiQuery<DigestQuery>,
) -> Result<Response, AppError> {
    let now = OffsetDateTime::now_utc();
    let since = match query.since.as_deref() {
        None | Some("") => None,
        Some(text) => Some(OffsetDateTime::parse(text, &Rfc3339).map_err(|_| {
            AppError::new(
                ErrorCode::InvalidRequest,
                "since is a time in RFC 3339: 2026-12-03T00:00:00Z.",
            )
        })?),
    };
    if since.is_some_and(|since| since >= now) {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "since is a time in the past.",
        ));
    }
    let text = write(&state.db, since, now).await?;
    Ok(([(CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response())
}

/// The digest of the play since `since` (the last 24 hours when none).
pub async fn write(
    db: &PgPool,
    since: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Result<String, sqlx::Error> {
    let from = since.unwrap_or(now - Duration::days(1));
    let length = now - from;
    let mut out = String::new();

    // the header: who played, how long, on which builds
    let (players, accounts, sessions): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT installation_id), count(DISTINCT account_id), count(*) \
         FROM telemetry_sessions WHERE last_at >= $1 AND started_at < $2 \
             AND build_profile <> 'debug'",
    )
    .bind(from)
    .bind(now)
    .fetch_one(db)
    .await?;
    let left_out: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM telemetry_sessions WHERE last_at >= $1 AND started_at < $2 \
             AND build_profile = 'debug'",
    )
    .bind(from)
    .bind(now)
    .fetch_one(db)
    .await?;
    let rows = rows_between(db, from, now).await?;
    let total = figures(&rows);
    let mut builds: Vec<(String, f64)> = Vec::new();
    for row in &rows {
        match builds
            .iter_mut()
            .find(|(commit, _)| *commit == row.build_commit)
        {
            Some((_, hours)) => *hours += f64::from(row.hours),
            None => builds.push((row.build_commit.clone(), f64::from(row.hours))),
        }
    }
    builds.sort_by(|a, b| b.1.total_cmp(&a.1));
    let period = match since {
        None => "the last 24 hours".to_owned(),
        Some(since) => format!("since {}", stamp(since)),
    };
    let _ = writeln!(out, "# Rustcraft performance digest");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Period: {period}, to {} ({}).",
        stamp(now),
        span(length)
    );
    let _ = writeln!(
        out,
        "Played: {players} {} ({accounts} logged in), {} in game over {sessions} {}.",
        plural(players, "player", "players"),
        hours(total.hours),
        plural(sessions, "session", "sessions"),
    );
    if builds.is_empty() {
        let _ = writeln!(out, "Builds: none.");
    } else {
        let list: Vec<String> = builds
            .iter()
            .map(|(commit, h)| format!("{commit} ({})", hours(*h)))
            .collect();
        let _ = writeln!(out, "Builds: {}.", list.join(", "));
    }
    if left_out > 0 {
        let _ = writeln!(
            out,
            "Left out: {left_out} {} of a debug build (slow by design; see them in the admin's \
             sessions).",
            plural(left_out, "session", "sessions"),
        );
    }
    let _ = writeln!(out);
    out += HOW_TO_READ;

    // the verdict against the period before, on the machines and worlds both had
    let before = rows_between(db, from - length, from).await?;
    let _ = writeln!(out, "\n## Verdict\n");
    if rows.is_empty() {
        let _ = writeln!(out, "Nobody played in this period: nothing to say.");
    } else {
        let _ = writeln!(
            out,
            "This period: typical frame {} ms ({} FPS), p95 {} ms, {} of the time under 30 FPS, \
             {:.2} hitches a minute.",
            one(total.frame_p50),
            fps(total.frame_p50),
            one(total.frame_p95),
            percent(total.under30_share),
            total.hitches_per_min,
        );
        let newer: Vec<_> = rows.iter().collect();
        let older: Vec<_> = before.iter().collect();
        match matched(&newer, &older) {
            None => {
                let _ = writeln!(
                    out,
                    "Against the period as long before it: not compared, less than {} min of \
                     play on the same GPUs and kinds of world in each (the builds are compared \
                     with each other under Regressions).",
                    (MIN_HOURS * 60.) as i64
                );
            }
            Some((then, now_figures)) => {
                let worse = changes(&then, &now_figures);
                let better = changes(&now_figures, &then);
                let word = match (worse.is_empty(), better.is_empty()) {
                    (false, true) => "WORSE",
                    (true, false) => "BETTER",
                    (false, false) => "MIXED",
                    (true, true) => "STEADY (no figure moved by over 10 %)",
                };
                let _ = writeln!(
                    out,
                    "Against the period before, on the GPUs and kinds of world both had ({} now, \
                     {} then): {word}.",
                    hours(now_figures.hours),
                    hours(then.hours),
                );
                let _ = writeln!(out, "{}", compare(&then, &now_figures));
            }
        }
    }

    // the levers in the game: the causes of the hitches
    let culprits = culprit_rows(db, from).await?;
    let first_ever = first_hitches(db).await?;
    // a cause first seen in the newest build is its regression, when an older build was played
    let builds_seen = builds_by_age(db).await?;
    let newest = (builds_seen.len() > 1)
        .then(|| builds_seen.last().cloned())
        .flatten();
    let mut glossary: Vec<(String, String)> = Vec::new();
    let _ = writeln!(out, "\n## Levers in the game: the causes of the hitches\n");
    if culprits.is_empty() {
        let _ = writeln!(out, "No hitch in this period.");
    }
    for (rank, culprit) in culprits.iter().take(LEVERS).enumerate() {
        let key = culprit["culprit"].as_str().unwrap_or_default();
        let by = culprit["by"].as_str().unwrap_or_default();
        let name = culprit["name"].as_str();
        let what = match (by, name) {
            ("system", Some(name)) => format!("system {name}"),
            ("zone", Some(name)) => format!("timed zone {name}"),
            ("render", _) => "the render thread".to_owned(),
            ("unknown", _) => "unknown (no system or zone stood out)".to_owned(),
            (by, Some(name)) => format!("{by} {name}"),
            (by, None) => by.to_owned(),
        };
        let _ = writeln!(
            out,
            "{}. {what}: {} lost past the {:.1} ms frame",
            rank + 1,
            duration(culprit["lost_ms"].as_f64().unwrap_or(0.)),
            BUDGET_MS,
        );
        let players = culprit["players"].as_i64().unwrap_or(0);
        let sessions = culprit["sessions"].as_i64().unwrap_or(0);
        let _ = writeln!(
            out,
            "   {} hitches in {sessions} {} of {players} {}; typical {} ms, worst {} ms.",
            culprit["hitches"],
            plural(sessions, "session", "sessions"),
            plural(players, "player", "players"),
            one(culprit["median_ms"].as_f64().unwrap_or(0.)),
            one(culprit["max_ms"].as_f64().unwrap_or(0.)),
        );
        let _ = writeln!(
            out,
            "   Machines: {}.",
            strings(&culprit["gpus"]).join(", ")
        );
        if let Some((commit, at)) = first_ever.get(key) {
            let new = if newest.as_deref() == Some(commit.as_str()) {
                ", the newest build: a regression of it"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "   When: first seen in {commit} on {}{new}; last {}.",
                at.date(),
                stamp_unix(culprit["last_at"].as_f64().unwrap_or(0.)),
            );
        }
        let worst: Vec<String> = culprit["worst"]
            .as_array()
            .into_iter()
            .flatten()
            .take(WORST)
            .map(|w| {
                format!(
                    "{} ms in session {} at t={} s",
                    one(w["ms"].as_f64().unwrap_or(0.)),
                    w["session"].as_str().unwrap_or_default(),
                    w["t"].as_f64().unwrap_or(0.).round(),
                )
            })
            .collect();
        if !worst.is_empty() {
            let _ = writeln!(out, "   Worst: {}.", worst.join("; "));
        }
        let snapshots = strings(&culprit["snapshots"]);
        if !snapshots.is_empty() {
            let _ = writeln!(out, "   Full reports near one: {}.", snapshots.join(", "));
        }
        let code = game_code(by, name);
        let _ = writeln!(out, "   Code: {code}");
        glossary.push((name.unwrap_or(by).to_owned(), code));
    }

    // the levers on the servers: the causes of the slow ticks
    let ticks = slow_tick_levers(db, from).await?;
    let _ = writeln!(
        out,
        "\n## Levers on the servers: the causes of the slow ticks\n"
    );
    if ticks.is_empty() {
        let _ = writeln!(out, "No tick over {TICK_BUDGET_MS} ms in this period.");
    }
    for (rank, lever) in ticks.iter().take(LEVERS).enumerate() {
        let _ = writeln!(
            out,
            "{}. {}: {} of lag (ms past the {TICK_BUDGET_MS} ms tick × players online)",
            rank + 1,
            lever.work,
            duration(lever.cost_ms),
        );
        let _ = writeln!(
            out,
            "   {} slow {} in {} {} of {}; typical {} ms, worst {} ms.",
            lever.ticks,
            plural(lever.ticks, "tick", "ticks"),
            lever.runs,
            plural(lever.runs, "run", "runs"),
            lever.realms.join(", "),
            one(lever.median_ms),
            one(lever.max_ms),
        );
        let _ = writeln!(
            out,
            "   When: first in this period in {} on {}.",
            lever.first_commit,
            lever.first_at.date(),
        );
        let worst: Vec<String> = lever
            .worst
            .iter()
            .take(WORST)
            .map(|w| {
                format!(
                    "{} ms on {} at t={} s of run {}",
                    one(w["ms"].as_f64().unwrap_or(0.)),
                    w["realm"].as_str().unwrap_or_default(),
                    w["t"].as_f64().unwrap_or(0.).round(),
                    w["run"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        let _ = writeln!(out, "   Worst: {}.", worst.join("; "));
        let code = server_code(&lever.work);
        let _ = writeln!(out, "   Code: {code}");
        glossary.push((lever.work.clone(), code));
    }

    // the builds that made things worse
    let _ = writeln!(out, "\n## Regressions\n");
    let daily = daily_rows(db, from.date() - Duration::days(REGRESSION_DAYS), now).await?;
    let commits = by_commit(&daily, &first_seen(db).await?);
    let mut told = false;
    for commit in &commits {
        if commit.last_day < from.date().to_string() {
            continue;
        }
        if let Some(regression) = &commit.regression {
            told = true;
            let what: Vec<String> = regression.changes.iter().map(change).collect();
            let _ = writeln!(
                out,
                "- {} is worse than {} (the build played before it), on the same GPUs and kinds \
                 of world: {}.",
                commit.commit,
                regression.against,
                what.join("; "),
            );
        }
    }
    if !told {
        let _ = writeln!(
            out,
            "None: no build played in this period is over 10 % worse than the one before it \
             (with {} min of play on each side).",
            (MIN_HOURS * 60.) as i64
        );
    }

    // the machines left behind
    let _ = writeln!(out, "\n## Machines left behind\n");
    let machines = machine_rows(db, from).await?;
    let behind: Vec<&Value> = machines.iter().filter(|m| m["behind"] == true).collect();
    if behind.is_empty() {
        let _ = writeln!(out, "None.");
    }
    for machine in behind {
        let frame = machine["frame_p50"].as_f64().unwrap_or(0.);
        let players = machine["players"].as_i64().unwrap_or(0);
        let _ = writeln!(
            out,
            "- {} ({}, {} {}), {}: typical {} FPS, {} of the time under 30 FPS, {} {}, {}. CPU {}, \
             {} threads, {} GiB.",
            machine["gpu"].as_str().unwrap_or_default(),
            machine["backend"].as_str().unwrap_or_default(),
            plural(
                strings(&machine["drivers"]).len() as i64,
                "driver",
                "drivers"
            ),
            strings(&machine["drivers"]).join(", "),
            machine["os"].as_str().unwrap_or_default(),
            fps(frame),
            percent(machine["under30_share"].as_f64().unwrap_or(0.)),
            players,
            plural(players, "player", "players"),
            hours(machine["hours"].as_f64().unwrap_or(0.)),
            strings(&machine["cpus"]).join(", "),
            machine["cores"],
            (machine["ram_mib"].as_f64().unwrap_or(0.) / 1024.).round(),
        );
    }

    // the servers
    let _ = writeln!(out, "\n## Servers\n");
    let runs = server_rows(db, from, None).await?;
    if runs.is_empty() {
        let _ = writeln!(out, "No server sent its measures in this period.");
    } else {
        let mut realms: Vec<(String, Vec<&Value>)> = Vec::new();
        for run in &runs {
            let name = run["realm_name"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| run["realm_id"].as_str().unwrap_or_default().to_owned());
            match realms.iter_mut().find(|(realm, _)| *realm == name) {
                Some((_, list)) => list.push(run),
                None => realms.push((name, vec![run])),
            }
        }
        for (realm, list) in &realms {
            let sum = |field: &str| {
                list.iter()
                    .map(|r| r[field].as_f64().unwrap_or(0.))
                    .sum::<f64>()
            };
            let most = |field: &str| {
                list.iter()
                    .map(|r| r[field].as_f64().unwrap_or(0.))
                    .fold(0., f64::max)
            };
            let kind = list[0]["realm_kind"].as_str().unwrap_or("realm");
            let _ = writeln!(
                out,
                "- {realm} ({kind}): {} {}, {} measured, typical tick {} ms (p95 up to {} ms, \
                 longest {} ms), {} slow {}, up to {} players.",
                list.len(),
                plural(list.len() as i64, "run", "runs"),
                hours(sum("hours")),
                one(median(list.iter().filter_map(|r| r["tick_p50"].as_f64()))),
                one(most("tick_p95")),
                one(most("tick_max")),
                sum("slow_ticks"),
                plural(sum("slow_ticks") as i64, "tick", "ticks"),
                most("players"),
            );
        }
        let work = slow_work(db, from, None).await?;
        if !work.is_empty() {
            let list: Vec<String> = work
                .iter()
                .take(5)
                .map(|w| {
                    format!(
                        "{} {} ms in {} ticks",
                        w["name"].as_str().unwrap_or_default(),
                        w["total_ms"].as_f64().unwrap_or(0.).round(),
                        w["ticks"],
                    )
                })
                .collect();
            let _ = writeln!(out, "The work of their slow ticks: {}.", list.join(", "));
        }
        let mods = mod_times(db, from, None).await?;
        if !mods.is_empty() {
            let list: Vec<String> = mods
                .iter()
                .take(5)
                .map(|m| {
                    format!(
                        "{} {} ms over {} runs (longest {} ms)",
                        m["name"].as_str().unwrap_or_default(),
                        m["total_ms"].as_f64().unwrap_or(0.).round(),
                        m["runs"],
                        one(m["max_ms"].as_f64().unwrap_or(0.)),
                    )
                })
                .collect();
            let _ = writeln!(out, "Their mods' hooks: {}.", list.join(", "));
        }
    }

    out += "\n## Glossary: where each name is in the code\n\n";
    for (name, code) in &glossary {
        let _ = writeln!(out, "- {name}: {code}");
    }
    out += GLOSSARY;
    Ok(out)
}

/// A server lever: the work that took most of some slow ticks.
struct TickLever {
    work: String,
    ticks: i64,
    runs: i64,
    realms: Vec<String>,
    cost_ms: f64,
    median_ms: f64,
    max_ms: f64,
    first_commit: String,
    first_at: OffsetDateTime,
    worst: Vec<Value>,
}

/// The slow ticks of the servers since `from` by the work that took most of each, the
/// costliest first: the ms past [`TICK_BUDGET_MS`] times the players online then (at least one).
async fn slow_tick_levers(
    db: &PgPool,
    from: OffsetDateTime,
) -> Result<Vec<TickLever>, sqlx::Error> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        i64,
        i64,
        Vec<String>,
        f64,
        f64,
        f64,
        String,
        OffsetDateTime,
        Value,
    )> = sqlx::query_as(
        "WITH ticks AS ( \
             SELECT m.session_id, s.realm_id, s.build_commit, s.started_at, \
                 (st->>'t')::float8 AS t, (st->>'ms')::float8 AS ms, \
                 coalesce((SELECT w->>0 FROM jsonb_array_elements(st->'work') w \
                     ORDER BY (w->>1)::float8 DESC LIMIT 1), 'unknown') AS work \
             FROM server_telemetry_minutes m \
             JOIN server_telemetry_sessions s ON s.id = m.session_id, \
                 jsonb_array_elements(m.slow_ticks) st \
             WHERE m.at >= $1), \
         costed AS ( \
             SELECT k.*, GREATEST(coalesce(p.players, 0), 1) AS players, \
                 k.started_at + make_interval(secs => k.t) AS at \
             FROM ticks k LEFT JOIN LATERAL ( \
                 SELECT x.players FROM server_telemetry_seconds x \
                 WHERE x.session_id = k.session_id \
                     AND x.at BETWEEN k.started_at + make_interval(secs => k.t - 2) \
                         AND k.started_at + make_interval(secs => k.t + 2) \
                 ORDER BY abs(x.t - k.t) LIMIT 1) p ON true) \
         SELECT c.work, count(*), count(DISTINCT c.session_id), \
             array_agg(DISTINCT coalesce(r.name, c.realm_id::text)), \
             sum(GREATEST(c.ms - $2, 0) * c.players)::float8, \
             (percentile_cont(0.5) WITHIN GROUP (ORDER BY c.ms))::float8, max(c.ms)::float8, \
             (array_agg(c.build_commit ORDER BY c.at))[1], min(c.at), \
             (jsonb_agg(jsonb_build_object('run', c.session_id, 'realm', \
                 coalesce(r.name, c.realm_id::text), 't', c.t, 'ms', c.ms) ORDER BY c.ms DESC)) \
         FROM costed c LEFT JOIN realms r ON r.id = c.realm_id \
         GROUP BY c.work ORDER BY 5 DESC, 2 DESC",
    )
    .bind(from)
    .bind(TICK_BUDGET_MS)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(
                work,
                ticks,
                runs,
                realms,
                cost_ms,
                median_ms,
                max_ms,
                first_commit,
                first_at,
                worst,
            )| {
                TickLever {
                    work,
                    ticks,
                    runs,
                    realms,
                    cost_ms,
                    median_ms,
                    max_ms,
                    first_commit,
                    first_at,
                    worst: worst
                        .as_array()
                        .map(|list| list.iter().take(WORST).cloned().collect())
                        .unwrap_or_default(),
                }
            },
        )
        .collect())
}

/// The first hitch of each culprit kept (90 days): its build and when.
async fn first_hitches(
    db: &PgPool,
) -> Result<HashMap<String, (String, OffsetDateTime)>, sqlx::Error> {
    let rows: Vec<(String, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT DISTINCT ON (e.culprit) e.culprit, s.build_commit, e.at \
         FROM telemetry_events e JOIN telemetry_sessions s ON s.id = e.session_id \
         WHERE e.kind = 'hitch' AND e.culprit IS NOT NULL AND s.build_profile <> 'debug' \
         ORDER BY e.culprit, e.at",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(culprit, commit, at)| (culprit, (commit, at)))
        .collect())
}

/// The builds, the oldest first, by their first session.
async fn builds_by_age(db: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT build_commit FROM telemetry_sessions \
         WHERE build_commit <> 'unknown' AND build_profile <> 'debug' \
         GROUP BY build_commit ORDER BY min(started_at)",
    )
    .fetch_all(db)
    .await
}

/// Where a cause of hitches is in the code.
fn game_code(by: &str, name: Option<&str>) -> String {
    match (by, name) {
        ("system", Some(name)) => system_file(name),
        ("zone", Some(name)) => format!(
            "a span timed by perf_scope!(\"{name}\") (crates/rc_core/src/perf.rs): \
             grep -rn 'perf_scope!(\"{name}\"' client server shared crates"
        ),
        ("render", _) => "main waited for the render thread (\"wait render\", measured in \
             crates/rc_perf/src/timing.rs): its passes and the GPU's time are in a full \
             report"
            .to_owned(),
        _ => "nothing stood out in the frame's systems and zones: open a full report near one, \
             or time more of the code with perf_scope!"
            .to_owned(),
    }
}

/// The file of a system from its Rust path: `crate::a::b::f` is in `crate/src/a/b.rs` (or
/// `a/b/mod.rs`) for the game's crates; a Bevy crate's is Bevy's own.
fn system_file(name: &str) -> String {
    let mut plain = String::new();
    let mut depth = 0;
    for c in name.trim_end_matches(" [commands]").chars() {
        match c {
            '<' => depth += 1,
            '>' => depth -= 1,
            c if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let parts: Vec<&str> = plain
        .split("::")
        .filter(|part| !part.is_empty() && !part.starts_with('{'))
        .collect();
    match parts.as_slice() {
        [krate, modules @ .., function]
            if ["client", "server", "shared"].contains(krate) || krate.starts_with("rc_") =>
        {
            let krate = if krate.starts_with("rc_") {
                format!("crates/{krate}")
            } else {
                krate.to_string()
            };
            if modules.is_empty() {
                return format!("{krate}/src/lib.rs or main.rs (the system {function})");
            }
            let path = modules.join("/");
            let last = modules[modules.len() - 1];
            format!(
                "{krate}/src/{path}.rs (or {krate}/src/{path}/mod.rs), the system {function}; \
                 named {last}::{function} in a full report"
            )
        }
        [krate, ..] if krate.starts_with("bevy") => format!(
            "a system of Bevy ({krate}): look at what the game gives it (entities, assets, UI \
             nodes) rather than at Bevy"
        ),
        _ => format!(
            "grep -rn 'fn {}' client server shared crates",
            parts.last().unwrap_or(&name)
        ),
    }
}

/// Where a server's work of a tick is in the code.
fn server_code(work: &str) -> String {
    let file = match work {
        "collect_ready" | "request_generation" | "sync_read" | "sync_generate" => {
            "server/src/world/simulation.rs (the chunk loader: chunks read or generated are \
             collected into the world, and new ones asked of the pool)"
        }
        "encode" | "enqueue" => {
            "server/src/world/broadcast_world.rs (chunks encoded and queued for the players)"
        }
        _ => {
            return format!(
                "grep -rn '{work}' server/src (the tick's work is timed in \
                 server/src/perf/tick.rs and server/src/perf.rs)"
            )
        }
    };
    format!("{file}; timed as \"{work}\" in server/src/perf/tick.rs")
}

/// "frame p95 20.4 → 23.9 ms (+17 %)".
fn change(change: &Change) -> String {
    let (name, before, after) = match change.metric {
        "frame_p95" => (
            "frame p95",
            format!("{} ms", one(change.before)),
            format!("{} ms", one(change.after)),
        ),
        "under30_share" => (
            "time under 30 FPS",
            percent(change.before),
            percent(change.after),
        ),
        _ => (
            "hitches a minute",
            format!("{:.2}", change.before),
            format!("{:.2}", change.after),
        ),
    };
    format!(
        "{name} {before} → {after} (+{} %)",
        (change.worse * 100.).round()
    )
}

/// The figures of then and now, side by side.
fn compare(then: &Figures, now: &Figures) -> String {
    let moved = |before: f64, after: f64| {
        let percent = ((after / before - 1.) * 100.).round();
        if before <= 0. {
            "new".to_owned()
        } else if percent == 0. {
            "the same".to_owned()
        } else {
            format!("{percent:+} %")
        }
    };
    format!(
        "- typical frame {} → {} ms ({})\n- frame p95 {} → {} ms ({})\n- time under 30 FPS {} → \
         {}\n- hitches a minute {:.2} → {:.2} ({})",
        one(then.frame_p50),
        one(now.frame_p50),
        moved(then.frame_p50, now.frame_p50),
        one(then.frame_p95),
        one(now.frame_p95),
        moved(then.frame_p95, now.frame_p95),
        percent(then.under30_share),
        percent(now.under30_share),
        then.hitches_per_min,
        now.hitches_per_min,
        moved(then.hitches_per_min, now.hitches_per_min),
    )
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| (!v.is_null()).then(|| v.to_string()))
        })
        .collect()
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.collect();
    if values.is_empty() {
        return 0.;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn plural(count: i64, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 {
        one
    } else {
        many
    }
}

fn one(value: f64) -> String {
    format!("{value:.1}")
}

fn fps(frame_ms: f64) -> String {
    if frame_ms > 0. {
        format!("{}", (1000. / frame_ms).round())
    } else {
        "-".to_owned()
    }
}

fn percent(share: f64) -> String {
    format!("{:.1} %", share * 100.)
}

fn hours(value: f64) -> String {
    if value < 1. {
        format!("{} min", (value * 60.).round())
    } else {
        format!("{value:.1} h")
    }
}

/// 5.3 s, 850 ms.
fn duration(ms: f64) -> String {
    if ms >= 1000. {
        format!("{:.1} s", ms / 1000.)
    } else {
        format!("{} ms", ms.round())
    }
}

fn span(length: Duration) -> String {
    let hours = length.whole_hours();
    if hours < 48 {
        format!("{hours} h")
    } else {
        format!("{} days", (length.as_seconds_f64() / 86400.).round())
    }
}

/// 2026-12-03 18:02 UTC.
fn stamp(at: OffsetDateTime) -> String {
    let at = at.to_offset(time::UtcOffset::UTC);
    format!("{} {:02}:{:02} UTC", at.date(), at.hour(), at.minute())
}

fn stamp_unix(seconds: f64) -> String {
    OffsetDateTime::from_unix_timestamp(seconds as i64)
        .map(stamp)
        .unwrap_or_default()
}

const HOW_TO_READ: &str = "\
How to read this digest:
- It sums what the games with \"Send performance data\" on, and the hub's servers, sent over
  the period. Times are milliseconds unless marked; t is seconds since a session (one stay in
  a world) or a server's run began.
- frame: from the start of a frame to the start of the next (FPS = 1000 / frame). The typical
  frame is the median of the seconds' medians; p95 the 95th percentile of their 95th
  percentiles. A second under 30 FPS drew fewer than 30 frames.
- A hitch is a frame over 33.3 ms and over twice the typical frame of the second before. Its
  culprit is what took most of it: a system (a Bevy system, by its Rust path), a timed zone
  (a span of code timed by perf_scope!), the render thread (main waited for it), or unknown.
- The levers are ranked by their cost, and the first is the one to fix first. In the game, a
  lever's cost is the time its hitches took past the 16.7 ms frame of 60 FPS, summed over all
  players: what fixing it gives back. On the servers, a slow tick is one over 50 ms (20 ticks
  a second); its cause is the work that took most of it, and its cost the ms past 50 times the
  players online then (at least one): the lag of the world they felt. The two lists are not
  in the same unit: a hitch freezes a player's screen, a slow tick makes the world lag.
- Each lever says who it hit, on which machines, the first build it was seen in (a commit;
  one first seen in the newest build is a regression of that build), the worst moments, and
  the full reports sent near a hitch. A session: GET /v1/admin/telemetry/sessions/<id> (its
  seconds, events and minutes) and /sessions/<id>/minute?at=<t> (the systems, zones and GPU
  passes of that minute); a server run: /v1/admin/telemetry/servers/<id>. A full report:
  GET /v1/admin/telemetry/snapshots/<id>, the JSON of the game's performance report, which the
  perf viewer reads (tools/perf-viewer/, `just perf-viewer`); it holds the frames, systems and
  zones of each second around the hitch. With a telemetry token, send it as
  `Authorization: Bearer <token>`.
- A regression: a build over 10 % worse than the build played before it on frame p95, time
  under 30 FPS or hitches a minute, on the GPUs and kinds of world both were played on, with 30
  minutes of play on each side at least.
- Machines left behind: over 20 % of their time in game under 30 FPS, or a typical frame
  slower than 45 FPS.
- The Glossary at the end says where in the code each name is.
";

const GLOSSARY: &str = "
Where the measures are taken:
- frame, main, hitches and their culprit: crates/rc_perf/src/timing.rs and
  client/src/perf_report/mod.rs; the telemetry's seconds and events are cut from the same
  recorder (client/src/perf_report/).
- systems: crates/rc_perf/src/systems.rs (Bevy's system spans); a system's name is its
  Rust path, crate::module::function.
- timed zones: crates/rc_core/src/perf.rs (perf_scope!); grep the zone's name to find its code.
- gpu and render passes: crates/rc_perf/src/timing.rs (GpuRing) and Bevy's
  RenderDiagnosticsPlugin.
- server ticks, slow ticks and their work: server/src/perf.rs and server/src/perf/tick.rs
  (WORK_NAMES); the chunk loader's work in server/src/world/simulation.rs, the sending of
  chunks in server/src/world/broadcast_world.rs.
- mods' hooks: `<mod>.<hook>`, the time of a wasm mod's hook (docs/MODS.md); its source is in
  assets/content/<pack>/mod/.
- To measure a fix: the bench probe (client/src/perf_probe.rs, RUSTCRAFT_PERF) and the rim
  bench (tools/bench-rim/) time the same clocks in a run that can be repeated.
";
