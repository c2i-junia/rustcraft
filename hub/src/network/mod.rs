//! The official network: a lobby that every account of the hub joins, and the instances of its
//! games, which players reach from the lobby. Both are realms (`realms.kind` `lobby` and
//! `game`) without an owner, which the agent runs with the profile of their kind, their network
//! pack and nothing saved, on a budget of their own (`--network-max-running`). They live the life
//! of a hosted world (`crate::realms`): the monitor makes them `running`, and stops them after
//! 10 minutes without a player. A stopped instance's row is started again rather than a new
//! one made.
//!
//! The servers of the network ask the hub, with their realm token, for a place in a game
//! ([`queue`]) or a lobby ([`to_lobby`]), tell it their phase, and report the results of their
//! rounds ([`profiles`]), which credit the players' coins. Its admins mute accounts and read
//! the players' reports ([`moderation`]).

mod catalogue;
pub mod moderation;
pub mod netcode;
pub mod profiles;
mod routes;

use rustcraft_protocol::api::{
    ErrorCode, LobbyPending, MemberRole, NetworkGame, NetworkGameInfo, NetworkLobby, NetworkPlace,
    RealmAddress, RealmKind, RealmMember, RealmSettings, StartRealmResponse,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    error::AppError,
    realms::{self, claim, launch, Claim, Hosting, SLOTS_LOCK},
    update::Updates,
    AppState,
};

pub use catalogue::{Catalogue, Game, Rewards};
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
async fn lock_slots(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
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
    claim(tx, hosting, id, RealmSettings::default(), kind, game).await
}

/// Starts an instance of `game` (a lobby when `None`), on the network's budget: 503
/// `no_free_slot` when it is spent. The instance is `starting` at the address answered.
pub async fn start_instance(
    state: &AppState,
    game: Option<&str>,
) -> Result<(Uuid, StartRealmResponse), AppError> {
    let kind = match game {
        Some(game) if state.realms.games.game(game).is_none() => return Err(no_such_game()),
        Some(_) => RealmKind::Game,
        None => RealmKind::Lobby,
    };
    if state.updates.as_deref().is_some_and(Updates::busy) {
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

/// Where the player of `account` joins the network: the running lobby with the fewest players
/// but full ones, with a connect token for `account` (`netcode`), or `starting` while one
/// starts. When none runs, or all the running ones are full, a new one starts; when the
/// network's budget is spent then, 503 `no_free_slot`.
pub async fn lobby(state: &AppState, account: Uuid) -> Result<NetworkLobby, AppError> {
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    // under the lock, so that two players arriving together start one lobby, not two
    lock_slots(&mut tx).await?;
    let lobbies: Vec<(String, i16, i32, Vec<u8>)> = sqlx::query_as(
        "SELECT state, slot, players, token_hash FROM realms \
         WHERE kind = 'lobby' AND state IN ('starting', 'running') AND slot IS NOT NULL \
             AND token_hash IS NOT NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    let roomiest = lobbies
        .iter()
        .filter(|(state, _, players, _)| {
            state == "running" && u32::try_from(*players).unwrap_or(0) < hosting.lobby_players
        })
        .min_by_key(|(_, slot, players, _)| (*players, *slot));
    if let Some((_, slot, _, token_hash)) = roomiest {
        return Ok(NetworkLobby::Address(RealmAddress {
            host: hosting.host.clone(),
            port: hosting.game_port(*slot),
            connect_token: netcode::token(hosting, token_hash, *slot, account),
        }));
    }
    if lobbies.iter().any(|(state, _, _, _)| state == "starting") {
        return Ok(NetworkLobby::Pending(LobbyPending::Starting));
    }
    if state.updates.as_deref().is_some_and(Updates::busy) {
        return Err(crate::update::updating());
    }
    let claim = claim_instance(&mut tx, hosting, RealmKind::Lobby, None).await?;
    tx.commit().await?;
    let state = state.clone();
    // the start runs to its end even if the player goes away
    tokio::spawn(async move { launch(&state, claim).await })
        .await
        .map_err(|_| realms::internal())??;
    Ok(NetworkLobby::Pending(LobbyPending::Starting))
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

fn no_such_game() -> AppError {
    AppError::new(ErrorCode::InvalidRequest, "There is no such game.")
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

/// An instance of a game as `queue` reads it: its id, state, slot, players, phase and token hash.
type InstanceRow = (Uuid, String, i16, i32, Option<String>, Vec<u8>);

/// A place for `account` in an instance of `game`: the running instance waiting for players
/// with the most of them but full ones, which counts the player at once, so that the next one
/// does not overfill it before the probe or the server tells; `starting` while one starts. When
/// none waits or starts, one starts, and when the network's budget is spent then, 503 `full`.
/// An instance `playing` or `ending`, or full, takes no one.
pub async fn queue(state: &AppState, account: Uuid, game: &str) -> Result<NetworkPlace, AppError> {
    let max_players = state
        .realms
        .games
        .game(game)
        .ok_or_else(no_such_game)?
        .max_players;
    check_account(&state.db, account).await?;
    let hosting = &state.realms;
    let mut tx = state.db.begin().await?;
    lock_slots(&mut tx).await?;
    let instances: Vec<InstanceRow> = sqlx::query_as(
        "SELECT id, state, slot, players, phase, token_hash FROM realms \
         WHERE kind = 'game' AND game = $1 AND state IN ('starting', 'running') \
             AND slot IS NOT NULL AND token_hash IS NOT NULL",
    )
    .bind(game)
    .fetch_all(&mut *tx)
    .await?;
    let waiting = |phase: &Option<String>| phase.as_deref().is_none_or(|phase| phase == "waiting");
    let fullest = instances
        .iter()
        .filter(|(_, state, _, players, phase, _)| {
            state == "running"
                && waiting(phase)
                && u32::try_from(*players).unwrap_or(u32::MAX) < max_players
        })
        .max_by_key(|(_, _, slot, players, _, _)| (*players, -slot));
    if let Some((id, _, slot, _, _, token_hash)) = fullest {
        sqlx::query("UPDATE realms SET players = players + 1 WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(NetworkPlace::Address(RealmAddress {
            host: hosting.host.clone(),
            port: hosting.game_port(*slot),
            connect_token: netcode::token(hosting, token_hash, *slot, account),
        }));
    }
    let pending = NetworkPlace::Pending {
        state: LobbyPending::Starting,
    };
    if instances
        .iter()
        .any(|(_, state, _, _, phase, _)| state == "starting" && waiting(phase))
    {
        return Ok(pending);
    }
    if state.updates.as_deref().is_some_and(Updates::busy) {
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
pub async fn to_lobby(state: &AppState, account: Uuid) -> Result<NetworkPlace, AppError> {
    check_account(&state.db, account).await?;
    Ok(
        match lobby(state, account).await.map_err(full_when_no_slot)? {
            NetworkLobby::Address(address) => NetworkPlace::Address(address),
            NetworkLobby::Pending(state) => NetworkPlace::Pending { state },
        },
    )
}

/// The games of the catalogue, with their instances now.
pub async fn catalogue(state: &AppState) -> Result<Vec<NetworkGameInfo>, sqlx::Error> {
    let live = games(&state.db).await?;
    Ok(state
        .realms
        .games
        .games
        .iter()
        .map(|game| {
            let now = live.iter().find(|live| live.id == game.id);
            NetworkGameInfo {
                id: game.id.clone(),
                name: game.name.clone(),
                min_players: game.min_players,
                max_players: game.max_players,
                players: now.map_or(0, |now| now.players),
                instances: now.map_or(0, |now| now.instances),
            }
        })
        .collect())
}
