//! Who is where, now and over time.
//!
//! Now ([`current`]): the players of the official network (`network_presence`, as its servers
//! tell every few seconds), the realms that run with their number of players, and the sessions of
//! the relay (a host inviting friends, and the friends that came). `GET /v1/admin/presence`
//! (`crate::admin_web`) reads it, without the invites for a moderator.
//!
//! Over time ([`spawn`]): every [`TICK`], the stretches of presence (`presence_spans`: an account,
//! a mode, a start and an end) are brought in line with what is seen: those that start are
//! opened, those that ended are closed; at the hub's start, those left open are closed. Only the
//! mode is kept, never with whom: the file of a player tells "50 min with friend invites"
//! ([`time_by_mode`]). The same task writes down the closed invites (`crate::hosting::history`)
//! and, every minute, the metrics (`crate::metrics`).

use std::{collections::HashMap, time::Duration};

use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    hosting::{history, RelaySnapshot},
    live::Topic,
    metrics,
    network::parties::ONLINE_SECS,
    AppState,
};

/// How often the stretches of presence are brought in line.
pub const TICK: Duration = Duration::from_secs(30);
/// How often the relay is looked at for a change the Friend invites page shows: the `invites`
/// topic goes once per look at most, never per packet.
pub const RELAY_WATCH: Duration = Duration::from_secs(2);
/// How long the stretches are kept after their end.
pub const SPAN_DAYS: i64 = 90;

/// Where a player plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// On the official network: a lobby or a game.
    Official,
    /// In a realm (a hosted world).
    Realm,
    /// Inviting friends to their own world, through the relay.
    InviteHost,
    /// In a friend's world, through the relay.
    InviteGuest,
}

impl Mode {
    pub const ALL: [Mode; 4] = [
        Mode::Official,
        Mode::Realm,
        Mode::InviteHost,
        Mode::InviteGuest,
    ];

    /// Its name, as `presence_spans.mode` and the API write it.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Official => "official",
            Mode::Realm => "realm",
            Mode::InviteHost => "invite_host",
            Mode::InviteGuest => "invite_guest",
        }
    }

    pub fn parse(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// Whether it is a friend invite, which a moderator does not see.
    pub fn is_invite(self) -> bool {
        matches!(self, Mode::InviteHost | Mode::InviteGuest)
    }
}

/// A player online, in a mode.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Present {
    pub account_id: Uuid,
    pub username: String,
    pub mode: Mode,
    /// Where, in English, as the admin shows it: "Lobby", "Arena, playing", "Realm Castle",
    /// "Inviting 2 friends", "Friend of tob".
    pub place: String,
    /// Since when it is in this mode (Unix seconds): the start of its open stretch, or what the
    /// relay knows; none for a player seen for the first time since the last tick.
    pub since: Option<i64>,
    /// The realm it is on: a lobby, a game or a realm.
    pub realm_id: Option<Uuid>,
    /// For the official network: `lobby` or `game`, the game's id and its phase.
    pub kind: Option<String>,
    pub game: Option<String>,
    pub phase: Option<String>,
    /// For a friend: the host it is with.
    pub host_id: Option<Uuid>,
}

/// A realm that runs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RealmNow {
    pub realm_id: Uuid,
    pub name: String,
    pub owner_id: Option<Uuid>,
    pub owner: Option<String>,
    /// As its server's status port tells it.
    pub players: u32,
    /// Since when it runs (Unix seconds).
    pub running_since: i64,
    /// Its players' accounts, as its server tells them (an older server tells only their
    /// number): each is also in [`PresenceNow::players`] with the mode `realm`.
    pub accounts: Vec<Uuid>,
}

/// The players by mode. The invites are none for a moderator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ModeTotals {
    pub official: u32,
    /// The players of the realms, as their servers count them.
    pub realm: u32,
    pub invite_host: Option<u32>,
    pub invite_guest: Option<u32>,
    /// All of the above.
    pub total: u32,
}

/// Who is where now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PresenceNow {
    /// Unix seconds.
    pub at: i64,
    /// By mode, then by name.
    pub players: Vec<Present>,
    pub realms: Vec<RealmNow>,
    pub totals: ModeTotals,
}

impl PresenceNow {
    /// Without the friend invites, for a moderator.
    pub fn for_moderator(mut self) -> Self {
        self.players.retain(|present| !present.mode.is_invite());
        self.totals.total -= self.totals.invite_host.unwrap_or(0);
        self.totals.total -= self.totals.invite_guest.unwrap_or(0);
        self.totals.invite_host = None;
        self.totals.invite_guest = None;
        self
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// "Arena, playing": a lobby, or a game and where its round is.
pub fn official_place(kind: &str, game_name: Option<&str>, phase: Option<&str>) -> String {
    if kind == "lobby" {
        return "Lobby".into();
    }
    let name = game_name.unwrap_or("A game");
    match phase {
        Some("waiting") => format!("{name}, waiting for players"),
        Some("playing") => format!("{name}, playing"),
        Some("ending") => format!("{name}, round over"),
        _ => name.to_owned(),
    }
}

/// "Inviting 2 friends", for a host with `friends` arrived.
pub fn host_place(friends: usize) -> String {
    match friends {
        0 => "Inviting friends, none came yet".into(),
        1 => "Inviting 1 friend".into(),
        n => format!("Inviting {n} friends"),
    }
}

/// How long the list a hosted world told of its players is believed: three of its reports.
pub const CONNECTED_SECS: i64 = 90;

/// The accounts connected to each hosted world that runs, by world, as their servers tell
/// (`PUT /v1/realms/<id>/players`), when they told within [`CONNECTED_SECS`]. The realms of the
/// official network are not here: their players are on `network_presence`, once.
async fn realm_accounts(db: &PgPool) -> Result<HashMap<Uuid, Vec<Uuid>>, sqlx::Error> {
    let rows: Vec<(Uuid, Vec<Uuid>)> = sqlx::query_as(
        "SELECT id, connected FROM realms \
         WHERE kind = 'hosted' AND state = 'running' AND cardinality(connected) > 0 \
             AND connected_at > now() - $1 * interval '1 second'",
    )
    .bind(CONNECTED_SECS as f64)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// A player of the network: account, name, realm, its kind, game and phase.
type OfficialRow = (Uuid, String, Uuid, String, Option<String>, Option<String>);
/// A realm that runs: id, name, owner and its name, players, since when.
type RealmRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<String>,
    i32,
    OffsetDateTime,
);

/// Who is where now, as the hub sees it: the network's players, the realms that run, and the
/// relay's sessions. `since` is filled from the open stretches.
pub async fn current(state: &AppState) -> Result<PresenceNow, sqlx::Error> {
    current_with(state, &state.relay.snapshot()).await
}

/// As [`current`], with the relay as `relay` tells it.
pub async fn current_with(
    state: &AppState,
    relay: &RelaySnapshot,
) -> Result<PresenceNow, sqlx::Error> {
    let db = &state.db;
    let now = OffsetDateTime::now_utc();
    let mut players = Vec::new();

    // the official network: a player its server told recently, on a lobby or game that runs
    let official: Vec<OfficialRow> = sqlx::query_as(
        "SELECT p.account_id, a.username::text, r.id, r.kind, r.game, r.phase \
             FROM network_presence p \
             JOIN accounts a ON a.id = p.account_id \
             JOIN realms r ON r.id = p.realm_id AND r.kind <> 'hosted' \
                 AND r.state IN ('starting', 'running') \
             WHERE p.seen_at > now() - $1 * interval '1 second'",
    )
    .bind(ONLINE_SECS)
    .fetch_all(db)
    .await?;
    {
        let catalogue = state.realms.games.get();
        for (account_id, username, realm_id, kind, game, phase) in official {
            let name = game
                .as_deref()
                .and_then(|id| catalogue.game(id))
                .map(|game| game.name.clone());
            players.push(Present {
                account_id,
                username,
                mode: Mode::Official,
                place: official_place(&kind, name.as_deref().or(game.as_deref()), phase.as_deref()),
                since: None,
                realm_id: Some(realm_id),
                kind: Some(kind),
                game,
                phase,
                host_id: None,
            });
        }
    }

    // the realms that run
    let rows: Vec<RealmRow> = sqlx::query_as(
        "SELECT r.id, r.name, r.owner_id, a.username::text, r.players, r.state_changed_at \
             FROM realms r LEFT JOIN accounts a ON a.id = r.owner_id \
             WHERE r.kind = 'hosted' AND r.state = 'running' ORDER BY r.name, r.id",
    )
    .fetch_all(db)
    .await?;
    let mut by_realm = realm_accounts(db).await?;
    let mut realms = Vec::new();
    let mut realm_ids = Vec::new();
    for (realm_id, name, owner_id, owner, realm_players, since) in rows {
        let accounts = by_realm.remove(&realm_id).unwrap_or_default();
        realm_ids.extend(accounts.iter().map(|&account| (account, realm_id)));
        realms.push(RealmNow {
            realm_id,
            name,
            owner_id,
            owner,
            players: u32::try_from(realm_players).unwrap_or(0),
            running_since: since.unix_timestamp(),
            accounts,
        });
    }

    // the relay: each host, and the friends that came
    let mut relay_accounts: Vec<Uuid> = realm_ids.iter().map(|&(account, _)| account).collect();
    for session in &relay.sessions {
        relay_accounts.push(session.host);
        relay_accounts.extend(
            session
                .guests
                .iter()
                .filter(|guest| guest.arrived_secs.is_some())
                .map(|guest| guest.account),
        );
    }
    let names: HashMap<Uuid, String> = if relay_accounts.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, username::text FROM accounts WHERE id = ANY($1)",
        )
        .bind(&relay_accounts)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect()
    };
    let name_of = |id: &Uuid| names.get(id).cloned().unwrap_or_else(|| "unknown".into());
    for (account_id, realm_id) in realm_ids {
        let realm = realms.iter().find(|realm| realm.realm_id == realm_id);
        players.push(Present {
            account_id,
            username: name_of(&account_id),
            mode: Mode::Realm,
            place: format!("Realm {}", realm.map_or("", |realm| realm.name.as_str())),
            since: None,
            realm_id: Some(realm_id),
            kind: None,
            game: None,
            phase: None,
            host_id: None,
        });
    }
    let ago = |secs: u64| now.unix_timestamp() - i64::try_from(secs).unwrap_or(i64::MAX / 2);
    let (mut hosts, mut guests) = (0, 0);
    for session in &relay.sessions {
        let arrived: Vec<_> = session
            .guests
            .iter()
            .filter_map(|guest| Some((guest.account, guest.arrived_secs?)))
            .collect();
        hosts += 1;
        guests += arrived.len();
        let host = name_of(&session.host);
        players.push(Present {
            account_id: session.host,
            username: host.clone(),
            mode: Mode::InviteHost,
            place: host_place(arrived.len()),
            since: Some(ago(session.open_secs)),
            realm_id: None,
            kind: None,
            game: None,
            phase: None,
            host_id: None,
        });
        for (account_id, arrived_secs) in arrived {
            players.push(Present {
                account_id,
                username: name_of(&account_id),
                mode: Mode::InviteGuest,
                place: format!("Friend of {host}"),
                since: Some(ago(arrived_secs)),
                realm_id: None,
                kind: None,
                game: None,
                phase: None,
                host_id: Some(session.host),
            });
        }
    }

    // since when: the open stretch, where the relay does not tell better
    let open: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT account_id, mode, started_at FROM presence_spans WHERE ended_at IS NULL",
    )
    .fetch_all(db)
    .await?;
    let open: HashMap<(Uuid, &str), i64> = open
        .iter()
        .map(|(account, mode, at)| ((*account, mode.as_str()), at.unix_timestamp()))
        .collect();
    for present in &mut players {
        if present.since.is_none() {
            present.since = open
                .get(&(present.account_id, present.mode.name()))
                .copied();
        }
    }
    players.sort_by(|a, b| {
        (a.mode, a.username.to_lowercase(), a.account_id).cmp(&(
            b.mode,
            b.username.to_lowercase(),
            b.account_id,
        ))
    });

    let official = count(players.iter().filter(|p| p.mode == Mode::Official).count());
    let realm: u32 = realms.iter().map(|realm| realm.players).sum();
    let (invite_host, invite_guest) = (count(hosts), count(guests));
    Ok(PresenceNow {
        at: now.unix_timestamp(),
        players,
        realms,
        totals: ModeTotals {
            official,
            realm,
            invite_host: Some(invite_host),
            invite_guest: Some(invite_guest),
            total: official + realm + invite_host + invite_guest,
        },
    })
}

/// Brings the open stretches in line with `present` at `now`: closes those whose account is no
/// longer in their mode, opens one for each account in a mode without one, from its `since` when
/// known (never after `now`). Accounts that no longer exist are left out.
pub async fn reconcile(
    db: &PgPool,
    present: &[(Uuid, Mode, Option<OffsetDateTime>)],
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    let open: Vec<(i64, Uuid, String)> = sqlx::query_as(
        "SELECT id, account_id, mode FROM presence_spans WHERE ended_at IS NULL FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    let ended: Vec<i64> = open
        .iter()
        .filter(|(_, account, mode)| {
            !present
                .iter()
                .any(|(a, m, _)| a == account && m.name() == mode)
        })
        .map(|(id, _, _)| *id)
        .collect();
    if !ended.is_empty() {
        sqlx::query(
            "UPDATE presence_spans SET ended_at = GREATEST(started_at, $2) WHERE id = ANY($1)",
        )
        .bind(&ended)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    let mut accounts = Vec::new();
    let mut modes = Vec::new();
    let mut starts = Vec::new();
    for &(account, mode, since) in present {
        let is_open = open
            .iter()
            .any(|(_, a, m)| *a == account && m == mode.name());
        if !is_open {
            accounts.push(account);
            modes.push(mode.name());
            starts.push(since.map_or(now, |since| since.min(now)));
        }
    }
    if !accounts.is_empty() {
        sqlx::query(
            "INSERT INTO presence_spans (account_id, mode, started_at) \
             SELECT u.account, u.mode, u.start \
             FROM unnest($1::uuid[], $2::text[], $3::timestamptz[]) AS u(account, mode, start) \
             JOIN accounts a ON a.id = u.account \
             ON CONFLICT (account_id, mode) WHERE ended_at IS NULL DO NOTHING",
        )
        .bind(&accounts)
        .bind(&modes)
        .bind(&starts)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// Closes the stretches left open by a hub that stopped, at the last minute it wrote its
/// metrics (when it was still seeing them), `now` if none.
pub async fn close_left_open(db: &PgPool, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE presence_spans SET ended_at = GREATEST(started_at, \
             LEAST($1, COALESCE((SELECT max(at) FROM metrics_minute), $1))) \
         WHERE ended_at IS NULL",
    )
    .bind(now)
    .execute(db)
    .await?;
    Ok(done.rows_affected())
}

/// Forgets the stretches that ended [`SPAN_DAYS`] before `now`.
pub async fn purge(conn: &mut PgConnection, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
    let done = sqlx::query("DELETE FROM presence_spans WHERE ended_at < $1")
        .bind(now - time::Duration::days(SPAN_DAYS))
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

/// The time an account spent in each mode, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TimeByMode {
    pub official: i64,
    pub realm: i64,
    pub invite_host: i64,
    pub invite_guest: i64,
}

impl TimeByMode {
    pub fn get(&self, mode: Mode) -> i64 {
        match mode {
            Mode::Official => self.official,
            Mode::Realm => self.realm,
            Mode::InviteHost => self.invite_host,
            Mode::InviteGuest => self.invite_guest,
        }
    }
}

/// The time `account` spent in each mode over the `days` before `now`, an open stretch counted
/// until `now`: durations only, never where nor with whom.
pub async fn time_by_mode(
    db: &PgPool,
    account: Uuid,
    days: u32,
    now: OffsetDateTime,
) -> Result<TimeByMode, sqlx::Error> {
    let from = now - time::Duration::days(i64::from(days));
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT mode, COALESCE(sum(extract(epoch FROM \
                 LEAST(COALESCE(ended_at, $3), $3) - GREATEST(started_at, $2))), 0)::bigint \
         FROM presence_spans \
         WHERE account_id = $1 AND COALESCE(ended_at, $3) > $2 AND started_at < $3 \
         GROUP BY mode",
    )
    .bind(account)
    .bind(from)
    .bind(now)
    .fetch_all(db)
    .await?;
    let mut time = TimeByMode::default();
    for (mode, secs) in rows {
        let secs = secs.max(0);
        match Mode::parse(&mode) {
            Some(Mode::Official) => time.official = secs,
            Some(Mode::Realm) => time.realm = secs,
            Some(Mode::InviteHost) => time.invite_host = secs,
            Some(Mode::InviteGuest) => time.invite_guest = secs,
            None => {}
        }
    }
    Ok(time)
}

/// One look: the stretches brought in line with who is where, and the invites closed since the
/// last look written down.
pub async fn tick(state: &AppState) -> Result<(), sqlx::Error> {
    let now = OffsetDateTime::now_utc();
    let closed = state.relay.with_sessions(|sessions| sessions.take_closed());
    if let Err(error) = history::record(&state.db, &closed, now).await {
        // put back, for the next look
        state
            .relay
            .with_sessions(|sessions| sessions.put_back_closed(closed));
        return Err(error);
    }
    let presence = current(state).await?;
    let present: Vec<_> = presence
        .players
        .iter()
        .map(|p| {
            (
                p.account_id,
                p.mode,
                p.since
                    .and_then(|at| OffsetDateTime::from_unix_timestamp(at).ok()),
            )
        })
        .collect();
    reconcile(&state.db, &present, now).await
}

/// Closes the stretches left open, then looks every [`TICK`], writes the metrics every
/// minute, and tells the `invites` topic when the relay changed, every [`RELAY_WATCH`] at most.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        match close_left_open(&state.db, OffsetDateTime::now_utc()).await {
            Ok(closed) => tracing::info!(closed, "closed the stretches of presence left open"),
            Err(error) => tracing::warn!(%error, "could not close the stretches left open"),
        }
        let mut look = tokio::time::interval(TICK);
        let mut minute = tokio::time::interval(metrics::EVERY);
        let mut recorder = metrics::Recorder::default();
        let mut relay = tokio::time::interval(RELAY_WATCH);
        let mut generation = state.relay.with_sessions(|sessions| sessions.generation());
        loop {
            tokio::select! {
                _ = relay.tick() => {
                    // what changed in the UDP task: a friend came or left, a session expired
                    let now = state.relay.with_sessions(|sessions| sessions.generation());
                    if now != generation {
                        generation = now;
                        state.notify(Topic::Invites);
                    }
                }
                _ = look.tick() => {
                    if let Err(error) = tick(&state).await {
                        tracing::warn!(%error, "could not follow the presence");
                    }
                }
                _ = minute.tick() => {
                    if let Err(error) = recorder.record(&state).await {
                        tracing::warn!(%error, "could not write the metrics of the minute");
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_read_as_english() {
        assert_eq!(official_place("lobby", None, None), "Lobby");
        assert_eq!(
            official_place("game", Some("Arena"), Some("playing")),
            "Arena, playing"
        );
        assert_eq!(
            official_place("game", Some("Arena"), Some("waiting")),
            "Arena, waiting for players"
        );
        assert_eq!(official_place("game", Some("Course"), None), "Course");
        assert_eq!(host_place(1), "Inviting 1 friend");
        assert_eq!(host_place(2), "Inviting 2 friends");
        assert!(host_place(0).starts_with("Inviting friends"));
        for mode in Mode::ALL {
            assert_eq!(Mode::parse(mode.name()), Some(mode));
            assert_eq!(
                serde_json::to_value(mode).unwrap(),
                serde_json::json!(mode.name())
            );
        }
    }
}
