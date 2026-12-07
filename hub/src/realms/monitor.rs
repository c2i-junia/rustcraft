//! Follows the worlds that have a container: a starting world is `running` once it answers on
//! its status port, or `failed` after [`Timings::start_timeout`]; a running world stops after
//! [`Timings::idle_timeout`] without a player (a network game that is `ending` after
//! [`Timings::ending_grace`]), and ends `stopped` or `failed` when its server
//! exits by itself. The lobbies and games of the network take the idle timeout and the grace
//! the admins set (`network::settings`), read at each check, and these when none is set. Each
//! check takes the time it runs at, so that tests choose it.

use std::time::Duration;

use rustcraft_agent_protocol::{RealmState as ContainerState, Request, Response};
use rustcraft_protocol::status::status_port;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{finish_stop, probe::Status, runs, stop, SLOTS_LOCK};
use crate::{
    live::Watch,
    network::settings::{self, Sleep},
    AppState,
};

/// How often the monitor looks, and how long it waits.
#[derive(Clone, Debug)]
pub struct Timings {
    /// How often starting worlds are probed.
    pub starting_every: Duration,
    /// How often running worlds are probed, and stopping ones looked at.
    pub running_every: Duration,
    /// How long a world has to answer on its status port after its start.
    pub start_timeout: time::Duration,
    /// How long a running world may have no player.
    pub idle_timeout: time::Duration,
    /// How long a network game in its `ending` phase may have no player: its round is over,
    /// and it would hold a place of the network's budget until the idle timeout. The grace
    /// lets the last transfers to the lobby go.
    pub ending_grace: time::Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            starting_every: Duration::from_secs(1),
            running_every: Duration::from_secs(30),
            start_timeout: time::Duration::seconds(60),
            idle_timeout: time::Duration::minutes(10),
            ending_grace: time::Duration::seconds(30),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Active {
    id: Uuid,
    state: String,
    slot: i16,
    state_changed_at: OffsetDateTime,
    last_empty_at: Option<OffsetDateTime>,
    kind: String,
    phase: Option<String>,
}

impl Active {
    /// How long the world may have no player before it stops: a hosted world after `timings`,
    /// a realm of the network after `network`.
    fn idle_timeout(&self, timings: &Timings, network: &Sleep) -> time::Duration {
        if self.kind == "hosted" {
            return timings.idle_timeout;
        }
        if self.kind == "game" && self.phase.as_deref() == Some("ending") {
            network.ending_grace.min(network.idle)
        } else {
            network.idle
        }
    }
}

async fn active(state: &AppState, states: &[&str]) -> Result<Vec<Active>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, state, slot, state_changed_at, last_empty_at, kind, phase FROM realms \
         WHERE state = ANY($1) AND slot IS NOT NULL ORDER BY slot",
    )
    .bind(states)
    .fetch_all(&state.db)
    .await
}

async fn players(state: &AppState, slot: i16) -> Option<Status> {
    let port = status_port(state.realms.game_port(slot))?;
    state.realms.probe.status(port).await
}

/// The state of a world's container, or nothing when the agent does not tell.
async fn container(state: &AppState, id: Uuid) -> Option<ContainerState> {
    match state.realms.agent.call(Request::Status { realm: id }).await {
        Ok(Response::Status { state }) => Some(state),
        other => {
            tracing::warn!(%id, ?other, "the agent did not tell the state of a world");
            None
        }
    }
}

/// Why a world whose container is gone failed, or nothing when its server ended well.
fn exit_failure(container: ContainerState) -> Option<String> {
    match container {
        ContainerState::Exited { exit_code: Some(0) } | ContainerState::Running => None,
        ContainerState::Exited {
            exit_code: Some(code),
        } => Some(format!("The server exited with code {code}.")),
        ContainerState::Exited { exit_code: None } | ContainerState::Absent => {
            Some("The server is gone.".into())
        }
    }
}

/// Ends a world whose container is gone: `stopped`, or `failed` with `reason`.
async fn gone(state: &AppState, id: Uuid, reason: Option<String>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE realms SET state = 'stopping', failed_reason = COALESCE($2, failed_reason) \
         WHERE id = $1 AND state IN ('starting', 'running', 'stopping')",
    )
    .bind(id)
    .bind(reason)
    .execute(&state.db)
    .await?;
    finish_stop(&state.db, id).await
}

/// Records what a probe of a running world found at `now`, in the world and in its run; a
/// world that does not answer counts as empty, so that a server that hangs stops too.
async fn record_players(
    state: &AppState,
    id: Uuid,
    status: Option<Status>,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let players = status.map_or(0, |status| status.players);
    let protocol = status
        .and_then(|status| status.protocol)
        .and_then(|protocol| i64::try_from(protocol).ok());
    sqlx::query(
        "UPDATE realms SET players = $2, \
             last_empty_at = CASE WHEN $2 = 0 THEN COALESCE(last_empty_at, $3) END, \
             last_played_at = CASE WHEN $2 > 0 THEN $3 ELSE last_played_at END, \
             protocol = COALESCE($4, protocol) \
         WHERE id = $1",
    )
    .bind(id)
    .bind(i32::try_from(players).unwrap_or(i32::MAX))
    .bind(now)
    .bind(protocol)
    .execute(&state.db)
    .await?;
    runs::checked(&state.db, id, players, now).await
}

/// A starting world that answered with `status` at `now` is `running`.
async fn answered(
    state: &AppState,
    id: Uuid,
    status: Status,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE realms SET state = 'running', state_changed_at = $2 \
         WHERE id = $1 AND state = 'starting'",
    )
    .bind(id)
    .bind(now)
    .execute(&state.db)
    .await?
    .rows_affected();
    if changed > 0 {
        runs::running(&state.db, id, now).await?;
    }
    record_players(state, id, Some(status), now).await
}

/// Probes the starting worlds of the official network of `kind` (`lobby` or `game`) and `game`
/// at once, each given `wait` to answer: those that answer are `running`. A request for a place
/// waits for them so (`network::queue`), not for the next check, up to `Timings::starting_every`
/// later. Says whether one answered.
pub async fn check_starting_of(
    state: &AppState,
    (kind, game): (&str, Option<&str>),
    wait: Duration,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let starting: Vec<(Uuid, i16)> = sqlx::query_as(
        "SELECT id, slot FROM realms WHERE kind = $1 AND game IS NOT DISTINCT FROM $2 \
             AND state = 'starting' AND slot IS NOT NULL",
    )
    .bind(kind)
    .bind(game)
    .fetch_all(&state.db)
    .await?;
    let mut any = false;
    for (id, slot) in starting {
        if let Ok(Some(status)) = tokio::time::timeout(wait, players(state, slot)).await {
            answered(state, id, status, now).await?;
            any = true;
        }
    }
    Ok(any)
}

/// Probes the starting worlds: those that answer are `running`, those whose server is gone or
/// that have not answered within the timeout are stopped and `failed`.
pub async fn check_starting(
    state: &AppState,
    timings: &Timings,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    for realm in active(state, &["starting"]).await? {
        if let Some(count) = players(state, realm.slot).await {
            answered(state, realm.id, count, now).await?;
            continue;
        }
        match container(state, realm.id).await {
            Some(ContainerState::Absent | ContainerState::Exited { .. }) => {
                let reason = "The server ended before it answered.".to_owned();
                gone(state, realm.id, Some(reason)).await?;
            }
            _ if now - realm.state_changed_at >= timings.start_timeout => {
                let reason = format!(
                    "The server did not answer within {} seconds.",
                    timings.start_timeout.whole_seconds()
                );
                // A world the agent does not stop stays `stopping`, which `check_running` retries
                let _ = stop(state, realm.id, Some(&reason)).await;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Looks at the running and stopping worlds: a world whose container is gone ends, a stopping
/// one whose container runs is stopped again, and a running one stops once it has had no
/// player for the idle timeout, or for the ending grace when it is a network game whose round
/// has ended.
pub async fn check_running(
    state: &AppState,
    timings: &Timings,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let network = settings::sleep(&state.db, timings).await?;
    for realm in active(state, &["running", "stopping"]).await? {
        let Some(container) = container(state, realm.id).await else {
            continue;
        };
        if container != ContainerState::Running {
            // A stopping world's container is gone because it was stopped: the stop ends
            let reason = match realm.state.as_str() {
                "running" => exit_failure(container),
                _ => None,
            };
            gone(state, realm.id, reason).await?;
            continue;
        }
        if realm.state == "stopping" {
            let _ = stop(state, realm.id, None).await;
            continue;
        }
        let count = players(state, realm.slot).await;
        let idle = realm.idle_timeout(timings, &network);
        let empty = count.is_none_or(|status| status.players == 0);
        if empty && realm.last_empty_at.is_some_and(|since| now - since >= idle) {
            tracing::info!(id = %realm.id, "stopping a world without players");
            // told on the web admin: why the lobby sleeps
            sqlx::query("UPDATE realms SET idle_stopped_after = $2 WHERE id = $1")
                .bind(realm.id)
                .bind(i32::try_from(idle.whole_seconds()).unwrap_or(i32::MAX))
                .execute(&state.db)
                .await?;
            let _ = stop(state, realm.id, None).await;
            continue;
        }
        record_players(state, realm.id, count, now).await?;
    }
    // the runs of the worlds archived, or stopped elsewhere, end
    runs::close_ended(&state.db).await?;
    Ok(())
}

/// Brings the database in line with the agent, when the hub starts and every day: a world whose
/// container is gone ends, a stopping one is stopped again, and the container of a world
/// without a slot, left by a start whose row was cleared while the agent started it, is
/// stopped. Starting worlds go on with their timeout.
pub async fn reconcile(state: &AppState) -> Result<(), sqlx::Error> {
    for realm in active(state, &["starting", "running", "stopping"]).await? {
        match container(state, realm.id).await {
            Some(ContainerState::Running) if realm.state == "stopping" => {
                let _ = stop(state, realm.id, None).await;
            }
            Some(container @ (ContainerState::Absent | ContainerState::Exited { .. })) => {
                let reason = match realm.state.as_str() {
                    "starting" => Some("The server ended before it answered.".to_owned()),
                    "running" => exit_failure(container),
                    _ => None,
                };
                gone(state, realm.id, reason).await?;
            }
            _ => {}
        }
    }
    let idle: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM realms WHERE state IN ('stopped', 'failed')")
            .fetch_all(&state.db)
            .await?;
    for id in idle {
        // Only a running container: an exited one is removed by the next start
        if container(state, id).await == Some(ContainerState::Running) {
            stop_stray(state, id).await?;
        }
    }
    Ok(())
}

/// The longest a stray stop holds the starts back: the agent's Docker client gives up on a
/// stop after 120 s, and its stop grace is at most 100 s.
const STRAY_STOP_TIMEOUT: Duration = Duration::from_secs(120);

/// Stops the container of world `id` if the world still has no slot. The check and the stop
/// run under the lock the starts take their slot under, so that a start made since the
/// container was seen is not stopped, and a start made now waits until the agent has the stop.
async fn stop_stray(state: &AppState, id: Uuid) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SLOTS_LOCK)
        .execute(&mut *tx)
        .await?;
    let slotless: Option<bool> = sqlx::query_scalar(
        "SELECT state IN ('stopped', 'failed') AND slot IS NULL FROM realms \
         WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if slotless != Some(true) {
        return Ok(());
    }
    tracing::warn!(%id, "stopping the container of a world without a slot");
    let stop = state.realms.agent.call(Request::Stop { realm: id });
    match tokio::time::timeout(STRAY_STOP_TIMEOUT, stop).await {
        Ok(stopped) => {
            if let Some(reason) = super::agent::failure(&stopped) {
                tracing::warn!(%id, reason, "could not stop a stray container");
            }
        }
        // The agent has the stop, and a later start waits for it on the agent's side
        Err(_) => tracing::warn!(%id, "a stray container takes long to stop"),
    }
    tx.commit().await
}

/// Reconciles, then checks the starting and the running worlds at their intervals.
pub fn spawn(state: AppState, timings: Timings) {
    tokio::spawn(async move {
        if let Err(error) = reconcile(&state).await {
            tracing::warn!(%error, "could not reconcile the worlds with the agent");
        }
        let mut starting = tokio::time::interval(timings.starting_every);
        let mut running = tokio::time::interval(timings.running_every);
        let now = OffsetDateTime::now_utc;
        // what the checks changed, told to the web admin's pages
        let mut watch = Watch::default();
        loop {
            let result = tokio::select! {
                _ = starting.tick() => check_starting(&state, &timings, now()).await,
                _ = running.tick() => check_running(&state, &timings, now()).await,
            };
            if let Err(error) = result {
                tracing::warn!(%error, "could not check the worlds");
            }
            if let Err(error) = watch.look(&state).await {
                tracing::warn!(%error, "could not look for changes for the web admin");
            }
        }
    });
}
