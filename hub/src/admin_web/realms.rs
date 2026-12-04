//! The Realms page of the web admin, admins only: `GET /v1/admin/realms` (the hosted worlds of
//! a state, with what they hold on the disk, the counts of each state and the capacity of the
//! machine for them) and `GET /v1/admin/realms/{id}` (one world: its members, who is in it
//! now, when it stops by itself, its last start and its last 7 days). The sizes and the memory
//! come from the machine's probe, and are none without it. The actions (start, stop, archive)
//! are in `super`, audited.

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json as SqlJson;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{filter, invalid, realm_id, unix, ApiQuery};
use crate::{
    error::AppError,
    presence::{self, Mode},
    realms::{
        monitor::Timings,
        runs::{self, LastStart, RealmWeek},
    },
    sessions::AdminSession,
    AppState,
};
use rustcraft_protocol::api::{ErrorCode, RealmSettings};

/// The prefix of the names of a world's container and volume, before its id.
const PREFIX: &str = "rustcraft-realm-";
/// What follows the id in the name of an archive's volume.
const ARCHIVED: &str = "-archived-";
/// The days of a world's history on its page.
const WEEK_DAYS: i64 = 7;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/realms", get(list))
        .route("/realms/{id}", get(detail).delete(super::archive_realm))
}

#[derive(Debug, Serialize)]
struct Owner {
    id: Uuid,
    username: String,
}

/// A hosted world in the list.
#[derive(Debug, Serialize)]
struct RealmItem {
    id: Uuid,
    name: String,
    owner: Owner,
    /// `stopped`, `starting`, `running`, `stopping`, `failed` or `archived`.
    state: String,
    slot: Option<i16>,
    /// The game port of the slot.
    port: Option<u16>,
    players: i32,
    /// The owner and the members.
    member_count: i64,
    /// The size of its world on the disk; none without the probe, or before its first start.
    disk: Option<u64>,
    last_played_at: Option<i64>,
    failed_reason: Option<String>,
    created_at: i64,
    state_changed_at: i64,
}

/// The worlds by state, all of them archived ones included.
#[derive(Debug, Default, Serialize)]
struct StateCounts {
    /// All but the archived ones.
    all: i64,
    stopped: i64,
    starting: i64,
    running: i64,
    stopping: i64,
    failed: i64,
    archived: i64,
}

/// The slots of the hosted worlds.
#[derive(Debug, Serialize)]
struct Slots {
    /// The worlds that hold one: starting, running or stopping.
    used: i64,
    /// `--max-running`.
    max: u16,
}

/// The memory the worlds would take if every slot ran, from what those running take now.
#[derive(Debug, Serialize)]
struct MemoryEstimate {
    /// The memory of the running worlds' containers, by world.
    running: Vec<WorldMemory>,
    /// The mean of `running` times the slots; none when no world runs.
    if_all_ran: Option<u64>,
    /// The machine's memory that can be had without swapping, and its total.
    available: Option<u64>,
    total: Option<u64>,
}

#[derive(Debug, Serialize)]
struct WorldMemory {
    id: Uuid,
    name: String,
    bytes: u64,
}

/// The worlds' files on the disk.
#[derive(Debug, Serialize)]
struct Files {
    /// The volumes of the worlds that are not archived, and their size.
    worlds: usize,
    bytes: u64,
    /// The archives left on the disk: the agent's daily purge removes each after its
    /// `archive_days` (30 by default), which the hub does not know.
    archives: usize,
    archive_bytes: u64,
    /// When the oldest archive was made (Unix seconds).
    oldest_archive_at: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Capacity {
    slots: Slots,
    /// None without the probe.
    memory: Option<MemoryEstimate>,
    files: Option<Files>,
}

#[derive(Debug, Serialize)]
struct RealmPage {
    realms: Vec<RealmItem>,
    counts: StateCounts,
    capacity: Capacity,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RealmsQuery {
    state: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RealmRow {
    id: Uuid,
    name: String,
    owner_id: Uuid,
    owner_name: String,
    state: String,
    slot: Option<i16>,
    players: i32,
    members: i64,
    last_played_at: Option<OffsetDateTime>,
    failed_reason: Option<String>,
    created_at: OffsetDateTime,
    state_changed_at: OffsetDateTime,
}

const REALM_ROW: &str = "SELECT r.id, r.name, r.owner_id, o.username::text AS owner_name, \
         r.state, r.slot, r.players, \
         1 + (SELECT count(*) FROM realm_members m WHERE m.realm_id = r.id) AS members, \
         r.last_played_at, r.failed_reason, r.created_at, r.state_changed_at \
     FROM realms r JOIN accounts o ON o.id = r.owner_id";

/// What the probe tells of the worlds: the size of each volume, and the memory of each
/// container, by world; the archives; the machine's memory.
#[derive(Default)]
struct Measures {
    volumes: Option<HashMap<Uuid, u64>>,
    archives: Vec<(Option<i64>, u64)>,
    containers: Option<HashMap<Uuid, u64>>,
    available: Option<u64>,
    total: Option<u64>,
}

/// The world of a volume or container's name, and whether it is an archive (with its time, from
/// `-archived-<yyyymmddHHMMSS>`).
fn world_of(name: &str) -> Option<(Uuid, Option<Option<i64>>)> {
    let rest = name.strip_prefix(PREFIX)?;
    let id = Uuid::parse_str(rest.get(..36)?).ok()?;
    match &rest[36..] {
        "" => Some((id, None)),
        tail => {
            let stamp = tail.strip_prefix(ARCHIVED)?;
            Some((id, Some(archive_time(stamp))))
        }
    }
}

/// `yyyymmddHHMMSS`, UTC, in Unix seconds.
fn archive_time(stamp: &str) -> Option<i64> {
    let format = time::macros::format_description!("[year][month][day][hour][minute][second]");
    time::PrimitiveDateTime::parse(stamp, &format)
        .ok()
        .map(|at| at.assume_utc().unix_timestamp())
}

async fn measures(state: &AppState) -> Measures {
    let (volumes, overview) = tokio::join!(
        state.probe.get("/v1/volumes"),
        state.probe.get("/v1/overview")
    );
    let mut measures = Measures::default();
    if let Ok(volumes) = volumes {
        let mut sizes = HashMap::new();
        for volume in volumes["volumes"].as_array().into_iter().flatten() {
            let (Some(name), size) = (volume["name"].as_str(), volume["size"].as_u64()) else {
                continue;
            };
            match world_of(name) {
                Some((id, None)) => {
                    sizes.insert(id, size.unwrap_or(0));
                }
                Some((_, Some(at))) => measures.archives.push((at, size.unwrap_or(0))),
                None => {}
            }
        }
        measures.volumes = Some(sizes);
    }
    if let Ok(overview) = overview {
        let mut memory = HashMap::new();
        for container in overview["containers"].as_array().into_iter().flatten() {
            let name = container["name"].as_str().unwrap_or_default();
            if let (Some((id, None)), Some(bytes)) = (world_of(name), container["memory"].as_u64())
            {
                memory.insert(id, bytes);
            }
        }
        measures.containers = Some(memory);
        let host: &Value = &overview["host"]["memory"];
        measures.available = host["available"].as_u64();
        measures.total = host["total"].as_u64();
    }
    measures
}

fn item(row: RealmRow, state: &AppState, measures: &Measures) -> RealmItem {
    RealmItem {
        disk: measures
            .volumes
            .as_ref()
            .and_then(|sizes| sizes.get(&row.id).copied()),
        id: row.id,
        name: row.name,
        owner: Owner {
            id: row.owner_id,
            username: row.owner_name,
        },
        state: row.state,
        slot: row.slot,
        port: row.slot.map(|slot| state.realms.game_port(slot)),
        players: row.players,
        member_count: row.members,
        last_played_at: row.last_played_at.map(unix),
        failed_reason: row.failed_reason,
        created_at: unix(row.created_at),
        state_changed_at: unix(row.state_changed_at),
    }
}

/// `GET /v1/admin/realms?state=`: the hosted worlds in `state`, or all but the archived ones,
/// oldest first, with the counts of each state and the capacity. The realms of the official
/// network, which have no owner, are on `GET /v1/admin/network`.
async fn list(
    State(state): State<AppState>,
    _session: AdminSession,
    ApiQuery(query): ApiQuery<RealmsQuery>,
) -> Result<Json<RealmPage>, AppError> {
    let wanted = filter(query.state)?;
    if wanted.as_deref().is_some_and(|wanted| {
        !matches!(
            wanted,
            "stopped" | "starting" | "running" | "stopping" | "failed" | "archived"
        )
    }) {
        return Err(invalid(
            "The state is stopped, starting, running, stopping, failed or archived.",
        ));
    }
    let rows: Vec<RealmRow> = sqlx::query_as(&format!(
        "{REALM_ROW} WHERE r.kind = 'hosted' AND CASE WHEN $1::text IS NULL THEN r.state <> 'archived' \
             ELSE r.state = $1 END \
         ORDER BY r.created_at, r.id"
    ))
    .bind(&wanted)
    .fetch_all(&state.db)
    .await?;
    let by_state: Vec<(String, i64)> =
        sqlx::query_as("SELECT state, count(*) FROM realms WHERE kind = 'hosted' GROUP BY state")
            .fetch_all(&state.db)
            .await?;
    let mut counts = StateCounts::default();
    for (name, count) in by_state {
        match name.as_str() {
            "stopped" => counts.stopped = count,
            "starting" => counts.starting = count,
            "running" => counts.running = count,
            "stopping" => counts.stopping = count,
            "failed" => counts.failed = count,
            "archived" => counts.archived = count,
            _ => {}
        }
        if name != "archived" {
            counts.all += count;
        }
    }
    let running: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM realms WHERE kind = 'hosted' AND slot IS NOT NULL ORDER BY name",
    )
    .fetch_all(&state.db)
    .await?;

    let measures = measures(&state).await;
    let max = state.realms.max_running;
    let memory = measures.containers.as_ref().map(|containers| {
        let running: Vec<WorldMemory> = running
            .iter()
            .filter_map(|(id, name)| {
                Some(WorldMemory {
                    id: *id,
                    name: name.clone(),
                    bytes: *containers.get(id)?,
                })
            })
            .collect();
        let if_all_ran = (!running.is_empty()).then(|| {
            let sum: u64 = running.iter().map(|world| world.bytes).sum();
            sum / running.len() as u64 * u64::from(max)
        });
        MemoryEstimate {
            running,
            if_all_ran,
            available: measures.available,
            total: measures.total,
        }
    });
    let files = measures.volumes.as_ref().map(|sizes| Files {
        worlds: sizes.len(),
        bytes: sizes.values().sum(),
        archives: measures.archives.len(),
        archive_bytes: measures.archives.iter().map(|(_, size)| size).sum(),
        oldest_archive_at: measures.archives.iter().filter_map(|(at, _)| *at).min(),
    });
    let realms = rows
        .into_iter()
        .map(|row| item(row, &state, &measures))
        .collect();
    Ok(Json(RealmPage {
        realms,
        capacity: Capacity {
            slots: Slots {
                used: i64::try_from(running.len()).unwrap_or(i64::MAX),
                max,
            },
            memory,
            files,
        },
        counts,
    }))
}

#[derive(Debug, Serialize)]
struct Member {
    id: Uuid,
    username: String,
    /// `owner`, `operator` or `member`.
    role: String,
}

#[derive(Debug, Serialize)]
struct InNow {
    id: Uuid,
    username: String,
    /// Since when it is in a realm (Unix seconds); none when it just came.
    since: Option<i64>,
}

#[derive(Debug, Serialize)]
struct RealmDetail {
    #[serde(flatten)]
    realm: RealmItem,
    settings: RealmSettings,
    members: Vec<Member>,
    /// The players its server says are connected, by name; empty from an older server, which
    /// tells only their number (`players`).
    in_now: Vec<InNow>,
    /// When a running world without players saves and stops by itself (Unix seconds): the
    /// last player left at `last_empty_at`, and it waits `idle_timeout_secs`.
    stops_at: Option<i64>,
    idle_timeout_secs: i64,
    /// The memory of its container now; none when it does not run, or without the probe.
    memory: Option<u64>,
    /// The `PROTOCOL_ID` its server answered with at its last check.
    protocol: Option<i64>,
    /// When its volume was archived (Unix seconds), for an archived world.
    archived_at: Option<i64>,
    last_start: Option<LastStart>,
    week: RealmWeek,
}

type DetailRow = (
    SqlJson<RealmSettings>,
    Option<OffsetDateTime>,
    Option<i64>,
    Option<OffsetDateTime>,
);

/// `GET /v1/admin/realms/{id}`: a hosted world, for the panel of the Realms page.
async fn detail(
    State(state): State<AppState>,
    _session: AdminSession,
    Path(id): Path<String>,
) -> Result<Json<RealmDetail>, AppError> {
    let id = realm_id(&id)?;
    let no_such = || AppError::new(ErrorCode::NotFound, "There is no such world.");
    let row: RealmRow = sqlx::query_as(&format!(
        "{REALM_ROW} WHERE r.id = $1 AND r.kind = 'hosted'"
    ))
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(no_such)?;
    let (SqlJson(settings), last_empty_at, protocol, archived_at): DetailRow = sqlx::query_as(
        "SELECT settings, last_empty_at, protocol, volume_archived_at FROM realms WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    let mut members = vec![Member {
        id: row.owner_id,
        username: row.owner_name.clone(),
        role: "owner".into(),
    }];
    let others: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT a.id, a.username::text, m.role FROM realm_members m \
         JOIN accounts a ON a.id = m.account_id WHERE m.realm_id = $1 \
         ORDER BY m.role = 'member', lower(a.username::text)",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    members.extend(
        others
            .into_iter()
            .map(|(id, username, role)| Member { id, username, role }),
    );

    let running = row.state == "running";
    let in_now = if running {
        presence::current(&state)
            .await?
            .players
            .into_iter()
            .filter(|present| present.mode == Mode::Realm && present.realm_id == Some(id))
            .map(|present| InNow {
                id: present.account_id,
                username: present.username,
                since: present.since,
            })
            .collect()
    } else {
        Vec::new()
    };
    let idle = Timings::default().idle_timeout;
    let stops_at = last_empty_at
        .filter(|_| running && row.players == 0)
        .map(|since| unix(since + idle));
    // an archived world has no volume nor container left to measure
    let measures = if row.state == "archived" {
        Measures::default()
    } else {
        measures(&state).await
    };
    let memory = measures
        .containers
        .as_ref()
        .and_then(|containers| containers.get(&id).copied())
        .filter(|_| row.slot.is_some());
    let now = OffsetDateTime::now_utc();
    Ok(Json(RealmDetail {
        settings,
        members,
        in_now,
        stops_at,
        idle_timeout_secs: idle.whole_seconds(),
        memory,
        protocol,
        archived_at: archived_at.map(unix),
        last_start: runs::last(&state.db, id).await?,
        week: runs::week(&state.db, id, WEEK_DAYS, now).await?,
        realm: item(row, &state, &measures),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_its_world_and_whether_it_is_an_archive() {
        let id = Uuid::from_u128(7);
        assert_eq!(world_of(&format!("{PREFIX}{id}")), Some((id, None)));
        assert_eq!(
            world_of(&format!("{PREFIX}{id}-archived-20261204193000")),
            Some((id, Some(Some(1_796_412_600))))
        );
        assert_eq!(
            world_of(&format!("{PREFIX}{id}-archived-nope")),
            Some((id, Some(None)))
        );
        assert_eq!(world_of(&format!("{PREFIX}{id}-other")), None);
        assert_eq!(world_of("rustcraft-hub_db-data"), None);
        assert_eq!(world_of(&format!("{PREFIX}not-a-uuid")), None);
    }
}
