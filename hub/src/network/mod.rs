//! The official network: a lobby that every account of the hub joins, and the instances of its
//! games, which players reach from the lobby. Both are realms (`realms.kind` `lobby` and
//! `game`) without an owner, which the agent runs with the profile of their kind, their network
//! pack and nothing saved, on a budget of their own (`--network-max-running`). They live the life
//! of a hosted world (`crate::realms`): the monitor makes them `running`, and stops them after
//! some time without a player (10 minutes unless the admins set another, [`settings`]). A
//! stopped instance's row is started again rather than a new one made. An admin may wake the
//! lobby ([`wake_lobby`]).
//!
//! Its games and seasons are its configuration ([`Catalogue`]), kept in the
//! database in versions ([`versions`]) that the admins publish while the hub runs.
//!
//! The servers of the network ask the hub, with their realm token, for a place in a game
//! ([`queue`]) or a lobby ([`to_lobby`]), tell it their phase, and report the results of their
//! rounds ([`profiles`]), which credit the players' coins. Its admins mute accounts and read
//! the players' reports ([`moderation`]).

pub mod announcements;
pub mod catalogue;
pub mod ghosts;
pub mod hall;
pub mod moderation;
pub mod netcode;
pub mod nights;
pub mod parties;
pub mod profiles;
pub mod progression;
mod routes;
pub mod seasons;
pub mod settings;
pub mod versions;
pub mod waits;
pub mod workshop;

use rustcraft_protocol::api::{
    ErrorCode, LobbyPending, MemberRole, NetworkGame, NetworkGameInfo, NetworkLobby, NetworkPlace,
    RealmAddress, RealmKind, RealmMember, RealmSettings, StartRealmResponse,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    admin::Actor,
    error::AppError,
    realms::{self, claim, launch, Claim, Hosting, SLOTS_LOCK},
    update::Updates,
    AppState,
};

pub use catalogue::{Catalogue, Game, LiveCatalogue, Problem, Rewards, Season};
pub use routes::routes;

/// The hub's admins, active ones only: the operators of every realm of the network.
pub(crate) async fn operators(db: &PgPool) -> Result<Vec<RealmMember>, sqlx::Error> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT a.id, a.username::text FROM accounts a \
         JOIN account_roles r ON r.account_id = a.id AND r.role = 'admin' \
         WHERE a.status = 'active' ORDER BY a.username",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, username)| RealmMember {
            id,
            username,
            role: MemberRole::Operator,
        })
        .collect())
}

/// Takes the lock under which slots are taken, for the rest of `tx`.
pub(crate) async fn lock_slots(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SLOTS_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Takes a slot for a new instance of `kind` (`game` for a game), in `tx`, which holds the
/// slots' lock: a stopped or failed instance of the same kind and game is started again, or a
/// new one is made.
async fn claim_instance(
    tx: &mut Transaction<'_, Postgres>,
    hosting: &Hosting,
    kind: RealmKind,
    game: Option<&str>,
) -> Result<Claim, AppError> {
    debug_assert!(kind.is_public());
    let stopped: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM realms \
         WHERE kind = $1 AND game IS NOT DISTINCT FROM $2 AND state IN ('stopped', 'failed') \
         ORDER BY created_at, id LIMIT 1 FOR UPDATE",
    )
    .bind(kind.name())
    .bind(game)
    .fetch_optional(&mut **tx)
    .await?;
    let id = match stopped {
        Some(id) => id,
        None => {
            let id = Uuid::new_v4();
            let name = game.unwrap_or("Lobby");
            sqlx::query("INSERT INTO realms (id, kind, game, name) VALUES ($1, $2, $3, $4)")
                .bind(id)
                .bind(kind.name())
                .bind(game)
                .bind(name)
                .execute(&mut **tx)
                .await?;
            id
        }
    };
    let game = game.map(str::to_owned);
    claim(tx, hosting, id, RealmSettings::default(), kind, game, None).await
}

/// Starts an instance of `game` (a lobby when `None`), on the network's budget: 503
/// `no_free_slot` when it is spent. The instance is `starting` at the address answered.
pub async fn start_instance(
    state: &AppState,
    game: Option<&str>,
) -> Result<(Uuid, StartRealmResponse), AppError> {
    let kind = match game {
        Some(game) if state.realms.games.get().game(game).is_none() => return Err(no_such_game()),
        Some(_) => RealmKind::Game,
        None => RealmKind::Lobby,
    };
    if state.updates.as_deref().is_some_and(Updates::switching) {
        return Err(crate::update::updating());
    }
    let mut tx = state.db.begin().await?;
    lock_slots(&mut tx).await?;
    let claim = claim_instance(&mut tx, &state.realms, kind, game).await?;
    tx.commit().await?;
    let (id, slot) = (claim.id, claim.slot);
    launch(state, claim).await?;
    Ok((
        id,
        StartRealmResponse {
            state: rustcraft_protocol::api::RealmState::Starting,
            host: state.realms.host.clone(),
            port: state.realms.game_port(slot),
        },
    ))
}

/// Where the player of `account` joins the network: the running lobby where the most members of
/// its group are, then with the fewest players, but full ones, with a connect token for
/// `account` (`netcode`), or `starting` while one starts. When none runs, or all the running
/// ones are full, a new one starts; when the network's budget is spent then, 503 `no_free_slot`.
pub async fn lobby(state: &AppState, account: Uuid) -> Result<NetworkLobby, AppError> {
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    // under the lock, so that two players arriving together start one lobby, not two
    lock_slots(&mut tx).await?;
    // with the members of the player's group on each, whom it joins first
    let lobbies: Vec<(String, i16, i32, Vec<u8>, i32)> = sqlx::query_as(
        "SELECT r.state, r.slot, r.players, r.token_hash, \
             (SELECT count(*) FROM network_party_members me \
              JOIN network_party_members mate ON mate.party_id = me.party_id \
              JOIN network_presence p ON p.account_id = mate.account_id AND p.realm_id = r.id \
              WHERE me.account_id = $1 AND mate.account_id <> $1)::int \
         FROM realms r \
         WHERE r.kind = 'lobby' AND r.state IN ('starting', 'running') AND r.slot IS NOT NULL \
             AND r.token_hash IS NOT NULL",
    )
    .bind(account)
    .fetch_all(&mut *tx)
    .await?;
    let roomiest = lobbies
        .iter()
        .filter(|(state, _, players, _, _)| {
            state == "running" && u32::try_from(*players).unwrap_or(0) < hosting.lobby_players
        })
        .min_by_key(|(_, slot, players, _, mates)| (-mates, *players, *slot));
    if let Some((_, slot, _, token_hash, _)) = roomiest {
        return Ok(NetworkLobby::Address(RealmAddress {
            host: hosting.host.clone(),
            port: hosting.game_port(*slot),
            connect_token: netcode::token(hosting, token_hash, *slot, account),
        }));
    }
    if lobbies
        .iter()
        .any(|(state, _, _, _, _)| state == "starting")
    {
        return Ok(NetworkLobby::Pending(LobbyPending::Starting));
    }
    start_lobby(state, tx, None).await?;
    Ok(NetworkLobby::Pending(LobbyPending::Starting))
}

/// Starts a new lobby, in `tx`, which holds the slots' lock: takes its slot, commits, and asks
/// the agent. Refused while an update switches images, and 503 `no_free_slot` when the budget is
/// spent. An admin who wakes it is audited in `tx`. Its id.
async fn start_lobby(
    state: &AppState,
    mut tx: Transaction<'_, Postgres>,
    admin: Option<&Actor>,
) -> Result<Uuid, AppError> {
    if state.updates.as_deref().is_some_and(Updates::switching) {
        return Err(crate::update::updating());
    }
    let claim = claim_instance(&mut tx, &state.realms, RealmKind::Lobby, None).await?;
    let id = claim.id;
    if let Some(admin) = admin {
        admin
            .record(
                &mut tx,
                "network_lobby_woken",
                None,
                serde_json::json!({"realm_id": id.to_string()}),
            )
            .await?;
    }
    tx.commit().await?;
    let state = state.clone();
    // the start runs to its end even if the one who asked goes away
    tokio::spawn(async move { launch(&state, claim).await })
        .await
        .map_err(|_| realms::internal())??;
    Ok(id)
}

/// What waking the lobby did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// A lobby started: its realm.
    Started(Uuid),
    /// A lobby was starting or running already: nothing started.
    Awake,
}

/// Wakes the lobby for `admin`, with no player's account: a lobby starts unless one is starting
/// or running already, under the slots' lock as for the players, so that a player arriving at
/// once does not start a second one.
pub async fn wake_lobby(state: &AppState, admin: &Actor) -> Result<Wake, AppError> {
    let mut tx = state.db.begin().await?;
    lock_slots(&mut tx).await?;
    let awake: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM realms \
             WHERE kind = 'lobby' AND state IN ('starting', 'running') AND slot IS NOT NULL)",
    )
    .fetch_one(&mut *tx)
    .await?;
    if awake {
        return Ok(Wake::Awake);
    }
    Ok(Wake::Started(start_lobby(state, tx, Some(admin)).await?))
}

/// What putting the lobby to sleep did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slept {
    /// The lobbies stopped.
    pub stopped: Vec<Uuid>,
    /// The players they held, disconnected.
    pub players: i64,
}

/// Puts the lobby to sleep at once for `admin`: every lobby starting or running stops, as the
/// monitor stops one after its time without a player. With players in them, only when `force`
/// (they are disconnected; the next player who comes wakes a lobby again). Audited
/// `network_lobby_slept` when one stopped.
pub async fn sleep_lobby(state: &AppState, admin: &Actor, force: bool) -> Result<Slept, AppError> {
    let lobbies: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, players FROM realms \
         WHERE kind = 'lobby' AND state IN ('starting', 'running') ORDER BY id",
    )
    .fetch_all(&state.db)
    .await?;
    let players: i64 = lobbies.iter().map(|&(_, n)| i64::from(n)).sum();
    if players > 0 && !force {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!(
                "The lobby has {players} player{}: confirm to disconnect {}.",
                if players == 1 { "" } else { "s" },
                if players == 1 { "them" } else { "them all" }
            ),
        ));
    }
    let mut stopped = Vec::new();
    for &(id, _) in &lobbies {
        // asleep by an admin's hand, not for its time without a player
        sqlx::query("UPDATE realms SET idle_stopped_after = NULL WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await?;
        realms::stop(state, id, None).await?;
        stopped.push(id);
    }
    if !stopped.is_empty() {
        let mut conn = state.db.acquire().await?;
        let ids: Vec<String> = stopped.iter().map(Uuid::to_string).collect();
        admin
            .record(
                &mut conn,
                "network_lobby_slept",
                None,
                serde_json::json!({"realm_ids": ids, "players": players}),
            )
            .await?;
    }
    Ok(Slept { stopped, players })
}

/// The games that have instances starting or running, with their players, by id.
pub async fn games(db: &PgPool) -> Result<Vec<NetworkGame>, sqlx::Error> {
    let rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT game, count(*), COALESCE(sum(players), 0)::bigint FROM realms \
         WHERE kind = 'game' AND state IN ('starting', 'running') \
         GROUP BY game ORDER BY game",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, instances, players)| NetworkGame {
            id,
            players: u32::try_from(players).unwrap_or(u32::MAX),
            instances: u32::try_from(instances).unwrap_or(u32::MAX),
        })
        .collect())
}

/// [`games`] as the players see them (the lobby's islands, the game's menu): with the habitants
/// the instances of each game run (`crate::habitants`), which the web admin, the public status
/// and the live feed leave out.
pub async fn games_shown(state: &AppState) -> Result<Vec<NetworkGame>, sqlx::Error> {
    let mut games = games(&state.db).await?;
    let habitants = state.habitants.by_game(std::time::Instant::now());
    for game in &mut games {
        if let Some(&n) = habitants.get(&game.id) {
            game.players = game.players.saturating_add(n);
        }
    }
    Ok(games)
}

/// The rounds of each game reported in the last 7 days, by game id: those a game played.
pub async fn rounds_week(db: &PgPool) -> Result<Vec<(String, u32)>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT game, count(*) FROM network_rounds \
         WHERE reported_at > now() - interval '7 days' GROUP BY game ORDER BY game",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(game, rounds)| (game, u32::try_from(rounds).unwrap_or(u32::MAX)))
        .collect())
}

fn no_such_game() -> AppError {
    AppError::new(ErrorCode::InvalidRequest, "There is no such game.")
}

/// The answer of the queue for a game an admin turned off (`Game::enabled`).
fn turned_off(name: &str) -> AppError {
    AppError::new(
        ErrorCode::InvalidRequest,
        format!("{name} is closed for now. Try another game."),
    )
}

/// The answer when the network cannot take a player: every instance is busy or full and the
/// network's budget is spent.
fn full() -> AppError {
    AppError::new(
        ErrorCode::Full,
        "The official network is full. Try again in a moment.",
    )
}

/// `no_free_slot` as `full`, for the servers of the network.
fn full_when_no_slot(error: AppError) -> AppError {
    match error.code {
        ErrorCode::NoFreeSlot => full(),
        _ => error,
    }
}

/// Fails unless `account` is an active account of the hub.
pub(crate) async fn check_account(db: &PgPool, account: Uuid) -> Result<(), AppError> {
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM accounts WHERE id = $1 AND status = 'active')",
    )
    .bind(account)
    .fetch_one(db)
    .await?;
    if !active {
        return Err(AppError::new(
            ErrorCode::NotFound,
            "No active account has that id.",
        ));
    }
    Ok(())
}

/// An instance of a game as `queue` reads it: its id, state, slot, players with the places kept
/// for the members on their way there, phase and token hash.
type InstanceRow = (Uuid, String, i16, i32, Option<String>, Vec<u8>, Option<i32>);

/// A place for `account` in an instance of `game`: the running instance waiting for players
/// with the most of them but full ones, which counts the player at once, so that the next one
/// does not overfill it before the probe or the server tells; `starting` while one starts. When
/// none waits or starts, one starts, and when the network's budget is spent then, 503 `full`.
/// An instance `playing` or `ending`, or full, takes no one.
///
/// The leader of a group takes its group (`parties`): the instance must have room for the
/// leader and every member who follows, which it goes to together, the instance where some of
/// them wait first; the followers get their places through their servers. A member of a group
/// led by someone else gets 409 `not_leader`, and a group bigger than the game takes 400.
///
/// While an instance starts, the request waits for it, up to `Hosting::place_wait`, looking
/// whether it answers every `PLACE_LOOK_EVERY` (`monitor::check_starting_of`): the player is
/// sent there as soon as it does, where the server that asked would ask again every 2 s, and
/// the instance counted as running only at the next check of the monitor, every 5 s (a `/play`
/// of a game with no instance took 8 to 9 s, its server answering in about 2 s).
pub async fn queue(state: &AppState, account: Uuid, game: &str) -> Result<NetworkPlace, AppError> {
    wait_for_a_start(
        state,
        ("game", Some(game)),
        || queue_once(state, account, game),
        place_pending,
    )
    .await
}

fn place_pending(place: &NetworkPlace) -> bool {
    matches!(place, NetworkPlace::Pending { .. })
}

/// [`lobby`], waited for as a game is (`queue`) while the lobby starts: `GET /v1/network`, which
/// the game asks when it joins the network, every 2 s while the lobby starts.
pub async fn lobby_waited(state: &AppState, account: Uuid) -> Result<NetworkLobby, AppError> {
    wait_for_a_start(
        state,
        ("lobby", None),
        || lobby(state, account),
        |lobby| matches!(lobby, NetworkLobby::Pending(_)),
    )
    .await
}

/// How often a request for a place that waits for an instance to start looks whether it
/// answers (`queue`).
pub const PLACE_LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// The place `place` gives, asked again while it says that an instance of `kind` (`lobby`,
/// `game`) and `game` starts, every `PLACE_LOOK_EVERY` once the starting ones were probed, for
/// `Hosting::place_wait` at most.
async fn wait_for_a_start<T, F, Fut>(
    state: &AppState,
    of: (&str, Option<&str>),
    place: F,
    pending: fn(&T) -> bool,
) -> Result<T, AppError>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<T, AppError>>,
{
    let started = tokio::time::Instant::now();
    loop {
        let answer = place().await?;
        if !pending(&answer) || started.elapsed() + PLACE_LOOK_EVERY > state.realms.place_wait {
            return Ok(answer);
        }
        tokio::time::sleep(PLACE_LOOK_EVERY).await;
        let now = time::OffsetDateTime::now_utc();
        crate::realms::monitor::check_starting_of(state, of, PLACE_LOOK_EVERY, now).await?;
    }
}

async fn queue_once(state: &AppState, account: Uuid, game: &str) -> Result<NetworkPlace, AppError> {
    let max_players = {
        let catalogue = state.realms.games.get();
        let catalogued = catalogue.game(game).ok_or_else(no_such_game)?;
        if !catalogued.enabled {
            return Err(turned_off(&catalogued.name));
        }
        catalogued.max_players
    };
    check_account(&state.db, account).await?;
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    // the groups' lock before the slots' one, as everywhere both are taken
    parties::lock_parties(&mut tx).await?;
    let group = parties::group(&mut tx, account).await?.unwrap_or_default();
    let size = group.size();
    if size > max_players {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            format!("Your group has {size} players, and this game takes {max_players} at most."),
        ));
    }
    lock_slots(&mut tx).await?;
    let instances: Vec<InstanceRow> = sqlx::query_as(
        "SELECT r.id, r.state, r.slot, \
             r.players + (SELECT count(*) FROM network_party_moves m WHERE m.realm_id = r.id)::int, \
             r.phase, r.token_hash, r.max_players FROM realms r \
         WHERE r.kind = 'game' AND r.game = $1 AND r.state IN ('starting', 'running') \
             AND r.slot IS NOT NULL AND r.token_hash IS NOT NULL",
    )
    .bind(game)
    .fetch_all(&mut *tx)
    .await?;
    let waiting = |phase: &Option<String>| phase.as_deref().is_none_or(|phase| phase == "waiting");
    let candidates: Vec<parties::Candidate> = instances
        .iter()
        .map(
            |(id, state, slot, players, phase, _, told)| parties::Candidate {
                open: state == "running" && waiting(phase),
                players: u32::try_from(*players).unwrap_or(u32::MAX),
                members_there: group.there(*id),
                slot: *slot,
                max_players: told.and_then(|told| u32::try_from(told).ok()),
            },
        )
        .collect();
    let chosen = parties::choose_instance(&candidates, size, max_players);
    if let Some((id, _, slot, _, _, token_hash, _)) = chosen.map(|at| &instances[at]) {
        // the players placed, the leader and those who follow it there, wait from now
        // (`waits`)
        let placed = i32::try_from(size.saturating_sub(group.there(*id)).max(1)).unwrap_or(1);
        sqlx::query(
            "UPDATE realms SET players = players + 1, \
                 queued_at = queued_at || array_fill(now(), ARRAY[$2]) WHERE id = $1",
        )
        .bind(id)
        .bind(placed)
        .execute(&mut *tx)
        .await?;
        let address = |account| RealmAddress {
            host: hosting.host.clone(),
            port: hosting.game_port(*slot),
            connect_token: netcode::token(hosting, token_hash, *slot, account),
        };
        parties::follow(&mut tx, &group, *id, game, address).await?;
        tx.commit().await?;
        return Ok(NetworkPlace::Address(address(account)));
    }
    let pending = NetworkPlace::Pending {
        state: LobbyPending::Starting,
    };
    if instances
        .iter()
        .any(|(_, state, _, _, phase, _, _)| state == "starting" && waiting(phase))
    {
        return Ok(pending);
    }
    if state.updates.as_deref().is_some_and(Updates::switching) {
        return Err(crate::update::updating());
    }
    let claim = claim_instance(&mut tx, hosting, RealmKind::Game, Some(game))
        .await
        .map_err(full_when_no_slot)?;
    tx.commit().await?;
    let state = state.clone();
    // the start runs to its end even if the server that asked goes away
    tokio::spawn(async move { launch(&state, claim).await })
        .await
        .map_err(|_| realms::internal())??;
    Ok(pending)
}

/// A lobby for `account`, back from a game: as [`lobby`], with 503 `full` when none can start.
/// A lobby that starts is waited for as a game is (`queue`).
pub async fn to_lobby(state: &AppState, account: Uuid) -> Result<NetworkPlace, AppError> {
    check_account(&state.db, account).await?;
    wait_for_a_start(
        state,
        ("lobby", None),
        || async move {
            Ok(
                match lobby(state, account).await.map_err(full_when_no_slot)? {
                    NetworkLobby::Address(address) => NetworkPlace::Address(address),
                    NetworkLobby::Pending(state) => NetworkPlace::Pending { state },
                },
            )
        },
        place_pending,
    )
    .await
}

/// The games of the catalogue the queue takes players to, with their instances now and their
/// rounds of the week; those turned off are left out.
pub async fn catalogue(state: &AppState) -> Result<Vec<NetworkGameInfo>, sqlx::Error> {
    let live = games_shown(state).await?;
    let week = rounds_week(&state.db).await?;
    Ok(state
        .realms
        .games
        .get()
        .games
        .iter()
        .filter(|game| game.enabled)
        .map(|game| {
            let now = live.iter().find(|live| live.id == game.id);
            NetworkGameInfo {
                id: game.id.clone(),
                name: game.name.clone(),
                min_players: game.min_players,
                max_players: game.max_players,
                players: now.map_or(0, |now| now.players),
                instances: now.map_or(0, |now| now.instances),
                rounds_week: week
                    .iter()
                    .find(|(id, _)| *id == game.id)
                    .map_or(0, |&(_, rounds)| rounds),
            }
        })
        .collect())
}

/// The ids of the games of the catalogue, in its order.
pub fn catalogue_ids(state: &AppState) -> Vec<String> {
    state
        .realms
        .games
        .get()
        .games
        .iter()
        .map(|game| game.id.clone())
        .collect()
}
