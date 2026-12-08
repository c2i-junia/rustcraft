//! The groups of the official network: friends who play together. A player invites another
//! (`/party invite`), who accepts within [`INVITE_SECS`]; the inviter leads the group, and when
//! the leader goes the oldest member leads. A group has [`PARTY_MEMBERS`] members at most, and
//! ends when one member is left: a group of one is no group.
//!
//! Groups live here, so that they outlive the moves of their members from a server of the
//! network to another. Each server tells, every few seconds, the accounts connected to it
//! ([`presence`]): the hub keeps where each is, and answers what each must learn: its group,
//! the invites it has not answered, what happened to the group ([`PartyNotice`], each told
//! once), and where its leader took the group. A member gone from the network for
//! [`GONE_SECS`] leaves its group.
//!
//! Only the leader takes the group into a game: the queue ([`super::queue`]) places the leader
//! and every member who can follow in the same instance, at once, or in a new one when none has
//! room for them all. A member in a round stays there, and one who is not on the network is
//! left behind; the leader is told of both.
//!
//! Every change to the groups runs under one lock ([`lock_parties`]), taken before the slots'
//! one when both are needed.

use rustcraft_protocol::api::{
    AccountLevel, AccountLooks, ErrorCode, PartyCommand, PartyCommandResponse, PartyMember,
    PartyNotice, PartyPlace, PartyPlayer, PartyPresenceResponse, PartyText, PartyView,
    RealmAddress, PARTY_MEMBERS,
};
use rustcraft_protocol::progression::level_of;
use std::collections::{HashMap, HashSet};

use sqlx::{types::Json, Postgres, Transaction};
use uuid::Uuid;

use super::nights::{self, NightCommand};
use super::workshop;
use crate::{error::AppError, AppState};

/// How long an invite waits for its answer.
pub const INVITE_SECS: f64 = 60.0;
/// How long after its server last told it a player still counts as on the network.
pub const ONLINE_SECS: f64 = 15.0;
/// How long a member may be away from the network before it leaves its group.
pub const GONE_SECS: f64 = 300.0;
/// How long the place of a member who follows its leader is kept for it.
pub const MOVE_SECS: f64 = 60.0;
/// How long a notice waits for its player to be on a server that tells it.
const NOTICE_SECS: f64 = 300.0;
/// The most accounts a server tells at once.
pub const PRESENCE_ACCOUNTS: usize = 256;
/// The lock under which the groups change.
const PARTIES_LOCK: i64 = 0x5041_5254_4945;

/// Takes the lock under which the groups change, for the rest of `tx`.
pub(crate) async fn lock_parties(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(PARTIES_LOCK)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// A member of a group, as the hub reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub account: Uuid,
    pub name: String,
    pub leader: bool,
    pub place: PartyPlace,
    /// The realm it is on, when it is on the network.
    pub realm: Option<Uuid>,
    /// Whether it is in a round of a game (an instance `playing`).
    pub playing: bool,
}

/// The member who leads once `leaving` goes, of `members` in the order they joined: the
/// leader that stays, or else the oldest member left. None when no one is left.
pub fn next_leader(members: &[Member], leaving: Uuid) -> Option<Uuid> {
    let left = || members.iter().filter(|member| member.account != leaving);
    left()
        .find(|member| member.leader)
        .or_else(|| left().next())
        .map(|member| member.account)
}

/// The members of a group whose leader takes it into a game, other than the leader: those who
/// follow (in a lobby, or in an instance not in a round), those in a round, who stay, and those
/// not on the network.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Followers {
    pub follow: Vec<Member>,
    pub busy: Vec<Member>,
    pub offline: Vec<Member>,
}

/// Who of `members` follows `leader` into a game.
pub fn followers(members: &[Member], leader: Uuid) -> Followers {
    let mut followers = Followers::default();
    for member in members.iter().filter(|member| member.account != leader) {
        let to = match member.place {
            PartyPlace::Offline => &mut followers.offline,
            _ if member.playing => &mut followers.busy,
            _ => &mut followers.follow,
        };
        to.push(member.clone());
    }
    followers
}

/// An instance of a game as the queue weighs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Whether it runs (not only starts) and waits for players (its phase `waiting`).
    pub open: bool,
    /// Its players, with the places kept for the members on their way there.
    pub players: u32,
    /// The players of the group already in it.
    pub members_there: u32,
    pub slot: i16,
    /// The most players its round takes now, as its server last told (`realms.max_players`):
    /// none for a server that does not tell, or before it told.
    pub max_players: Option<u32>,
}

/// The most players an instance of a game takes: the catalogue's `max_players`, lowered by the
/// one its server last told, which an option of its waiting room may lower (one player per team
/// in Bed Wars). A server that does not tell it leaves the catalogue's.
pub fn room(catalogue: u32, told: Option<u32>) -> u32 {
    told.filter(|&told| told > 0)
        .map_or(catalogue, |told| told.min(catalogue))
}

/// Of `candidates`, the instance a group of `size` players (1 for a player alone) goes to: one
/// that is open and has room for the whole group, the one with the most of the group there
/// already, then with the most players, then the lowest slot. None when none has room: the
/// group is never split. An instance takes `max_players`, the catalogue's, or fewer when its
/// server said so ([`room`]): a group too big for all of them gets a new instance, which takes
/// the catalogue's until an option chosen there lowers it.
pub fn choose_instance(candidates: &[Candidate], size: u32, max_players: u32) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            let needed = size.saturating_sub(candidate.members_there);
            let room = room(max_players, candidate.max_players);
            candidate.open && candidate.players.saturating_add(needed) <= room
        })
        .max_by_key(|(_, candidate)| (candidate.members_there, candidate.players, -candidate.slot))
        .map(|(at, _)| at)
}

fn text(key: &str, args: &[&str]) -> PartyText {
    PartyText::new(key, args)
}

fn chat(key: &str, args: &[&str]) -> PartyNotice {
    PartyNotice {
        chat: text(key, args),
        action_bar: None,
    }
}

/// The key of the name of a game in the language files, which the client translates.
fn game_name(game: &str) -> String {
    format!("{game}.name")
}

/// The key of where a member is, which the client translates.
fn place_key(place: PartyPlace) -> &'static str {
    match place {
        PartyPlace::Lobby => "party.place.lobby",
        PartyPlace::Game => "party.place.game",
        PartyPlace::Offline => "party.place.offline",
    }
}

/// Tells `account` of `notice`, the next time its server asks.
pub(super) async fn notify(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    notice: &PartyNotice,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO network_party_notices (account_id, notice) VALUES ($1, $2)")
        .bind(account)
        .bind(Json(notice))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The group of `account`, if any.
pub(super) async fn party_of(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT party_id FROM network_party_members WHERE account_id = $1")
        .bind(account)
        .fetch_optional(&mut **tx)
        .await
}

/// A member as `members` reads it: its account, name, whether it leads, and the realm it is on
/// with its kind and phase.
type MemberRow = (
    Uuid,
    String,
    bool,
    Option<Uuid>,
    Option<String>,
    Option<String>,
);

/// The members of `party`, in the order they joined, with where each is.
pub(super) async fn members(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
) -> Result<Vec<Member>, sqlx::Error> {
    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.account_id, a.username::text, m.leader, r.id, r.kind, r.phase \
         FROM network_party_members m \
         JOIN accounts a ON a.id = m.account_id \
         LEFT JOIN network_presence p ON p.account_id = m.account_id \
             AND p.seen_at > now() - $2 * interval '1 second' \
         LEFT JOIN realms r ON r.id = p.realm_id AND r.state IN ('starting', 'running') \
         WHERE m.party_id = $1 \
         ORDER BY m.joined_at, m.account_id",
    )
    .bind(party)
    .bind(ONLINE_SECS)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(account, name, leader, realm, kind, phase)| {
            let place = match kind.as_deref() {
                Some("lobby") => PartyPlace::Lobby,
                Some(_) => PartyPlace::Game,
                None => PartyPlace::Offline,
            };
            Member {
                account,
                name,
                leader,
                place,
                realm,
                playing: phase.as_deref() == Some("playing"),
            }
        })
        .collect())
}

/// How a member left its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Departure {
    Left,
    Kicked,
    /// Away from the network for [`GONE_SECS`].
    Gone,
}

/// Takes `account` out of `party`, whose members are `members`, and tells the others: a new
/// leader when it led, and the end of the group when one member is left.
async fn remove(
    tx: &mut Transaction<'_, Postgres>,
    party: Uuid,
    members: &[Member],
    account: Uuid,
    departure: Departure,
) -> Result<(), sqlx::Error> {
    let Some(leaving) = members.iter().find(|member| member.account == account) else {
        return Ok(());
    };
    sqlx::query("DELETE FROM network_party_members WHERE account_id = $1")
        .bind(account)
        .execute(&mut **tx)
        .await?;
    let left: Vec<&Member> = members
        .iter()
        .filter(|member| member.account != account)
        .collect();
    let key = match departure {
        Departure::Left => "party.left",
        Departure::Kicked => "party.kick.other",
        Departure::Gone => "party.gone",
    };
    for member in &left {
        notify(tx, member.account, &chat(key, &[&leaving.name])).await?;
    }
    if left.len() <= 1 {
        sqlx::query("DELETE FROM network_parties WHERE id = $1")
            .bind(party)
            .execute(&mut **tx)
            .await?;
        for member in &left {
            notify(tx, member.account, &chat("party.disbanded", &[])).await?;
        }
        return Ok(());
    }
    if leaving.leader {
        if let Some(next) = next_leader(members, account) {
            sqlx::query("UPDATE network_party_members SET leader = true WHERE account_id = $1")
                .bind(next)
                .execute(&mut **tx)
                .await?;
            let name = left
                .iter()
                .find(|member| member.account == next)
                .map_or("", |member| member.name.as_str());
            for member in &left {
                notify(tx, member.account, &chat("party.leader", &[name])).await?;
            }
        }
    }
    Ok(())
}

/// Clears what expired: the invites (their inviters are told), the places kept for members who
/// arrived or never did, the notices never told, and the members away for too long.
async fn clean(tx: &mut Transaction<'_, Postgres>) -> Result<(), sqlx::Error> {
    let expired: Vec<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM network_party_invites i USING accounts a \
         WHERE i.expires_at <= now() AND a.id = i.account_id \
         RETURNING i.inviter_id, a.username::text",
    )
    .fetch_all(&mut **tx)
    .await?;
    for (inviter, name) in expired {
        notify(tx, inviter, &chat("party.invite.expired", &[&name])).await?;
    }
    sqlx::query(
        "DELETE FROM network_party_moves m \
         WHERE m.created_at <= now() - $1 * interval '1 second' \
             OR EXISTS (SELECT 1 FROM network_presence p \
                        WHERE p.account_id = m.account_id AND p.realm_id = m.realm_id)",
    )
    .bind(MOVE_SECS)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "DELETE FROM network_party_notices WHERE created_at <= now() - $1 * interval '1 second'",
    )
    .bind(NOTICE_SECS)
    .execute(&mut **tx)
    .await?;
    let gone: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT m.party_id, m.account_id FROM network_party_members m \
         LEFT JOIN network_presence p ON p.account_id = m.account_id \
         WHERE GREATEST(p.seen_at, m.joined_at) <= now() - $1 * interval '1 second'",
    )
    .bind(GONE_SECS)
    .fetch_all(&mut **tx)
    .await?;
    for (party, account) in gone {
        // an earlier departure may have ended the group
        let members = members(tx, party).await?;
        remove(tx, party, &members, account, Departure::Gone).await?;
    }
    Ok(())
}

/// The group of `party` as its members see it: the leader first, then by the time they joined;
/// those of `crowned` wear the crown of a Game Night.
fn view(members: &[Member], crowned: &HashSet<Uuid>, levels: &HashMap<Uuid, u32>) -> PartyView {
    let mut members: Vec<PartyMember> = members
        .iter()
        .map(|member| PartyMember {
            account: member.account,
            name: member.name.clone(),
            leader: member.leader,
            place: member.place,
            crown: crowned.contains(&member.account),
            level: levels.get(&member.account).copied().unwrap_or(1),
        })
        .collect();
    // stable: the others keep their order
    members.sort_by_key(|member| !member.leader);
    PartyView { members }
}

/// The server of the realm `realm` tells the hub that `accounts` are connected to it now, and
/// that no other is: the hub answers what each of them must learn of its group.
pub async fn presence(
    state: &AppState,
    realm: Uuid,
    accounts: &[Uuid],
) -> Result<PartyPresenceResponse, AppError> {
    if accounts.len() > PRESENCE_ACCOUNTS {
        return Err(AppError::new(
            ErrorCode::InvalidRequest,
            "A server tells 256 players at most.",
        ));
    }
    let mut tx = state.db.begin().await?;
    lock_parties(&mut tx).await?;
    // accounts the hub does not know are left out
    sqlx::query(
        "INSERT INTO network_presence (account_id, realm_id, seen_at) \
         SELECT a.id, $1, now() FROM accounts a WHERE a.id = ANY($2) \
         ON CONFLICT (account_id) DO UPDATE SET realm_id = $1, seen_at = now()",
    )
    .bind(realm)
    .bind(accounts)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE network_presence SET realm_id = NULL \
         WHERE realm_id = $1 AND NOT (account_id = ANY($2))",
    )
    .bind(realm)
    .bind(accounts)
    .execute(&mut *tx)
    .await?;
    clean(&mut tx).await?;

    let parties: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT account_id, party_id FROM network_party_members WHERE account_id = ANY($1)",
    )
    .bind(accounts)
    .fetch_all(&mut *tx)
    .await?;
    let invites: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT i.account_id, a.username::text FROM network_party_invites i \
         JOIN accounts a ON a.id = i.inviter_id \
         WHERE i.account_id = ANY($1) ORDER BY i.created_at",
    )
    .bind(accounts)
    .fetch_all(&mut *tx)
    .await?;
    // each group once, its night moved on before its members are told what happened
    let mut views = HashMap::new();
    let mut nights = HashMap::new();
    let mut to_place = Vec::new();
    for (_, party) in &parties {
        if views.contains_key(party) {
            continue;
        }
        let members = members(&mut tx, *party).await?;
        let crowned = nights::crowned(&mut tx, &ids(&members)).await?;
        let levels = levels(&mut tx, &ids(&members)).await?;
        views.insert(*party, view(&members, &crowned, &levels));
        let catalogue = &state.realms.games.get();
        if let Some((seen, moving)) = nights::tick(&mut tx, catalogue, *party, &members).await? {
            nights.insert(*party, seen);
            if moving {
                to_place.push(*party);
            }
        }
    }
    let notices: Vec<(Uuid, Json<PartyNotice>)> = sqlx::query_as(
        "WITH told AS (DELETE FROM network_party_notices WHERE account_id = ANY($1) \
                       RETURNING id, account_id, notice) \
         SELECT account_id, notice FROM told ORDER BY id",
    )
    .bind(accounts)
    .fetch_all(&mut *tx)
    .await?;
    let crowned = nights::crowned(&mut tx, accounts).await?;
    let transfers: Vec<(Uuid, Json<RealmAddress>)> = sqlx::query_as(
        "UPDATE network_party_moves SET delivered = true \
         WHERE account_id = ANY($1) AND NOT delivered \
         RETURNING account_id, address",
    )
    .bind(accounts)
    .fetch_all(&mut *tx)
    .await?;

    let mut players = Vec::new();
    for &account in accounts {
        let party = parties
            .iter()
            .find(|(member, _)| *member == account)
            .and_then(|(_, party)| views.get(party).cloned());
        let night = parties
            .iter()
            .find(|(member, _)| *member == account)
            .and_then(|(_, party)| nights.get(party))
            .and_then(|seen| seen.iter().find(|(member, _)| *member == account))
            .map(|(_, view)| view.clone());
        let player = PartyPlayer {
            account,
            party,
            invited_by: invites
                .iter()
                .filter(|(invited, _)| *invited == account)
                .map(|(_, name)| name.clone())
                .collect(),
            notices: notices
                .iter()
                .filter(|(told, _)| *told == account)
                .map(|(_, notice)| notice.0.clone())
                .collect(),
            transfer: transfers
                .iter()
                .find(|(moved, _)| *moved == account)
                .map(|(_, address)| address.0.clone()),
            night,
            crown: crowned.contains(&account),
        };
        if player.party.is_some()
            || !player.invited_by.is_empty()
            || !player.notices.is_empty()
            || player.transfer.is_some()
            || player.crown
        {
            players.push(player);
        }
    }
    let levels = levels(&mut tx, accounts)
        .await?
        .into_iter()
        .map(|(account, level)| AccountLevel { account, level })
        .collect();
    let looks = workshop::looks(&mut tx, accounts)
        .await?
        .into_iter()
        .map(|(account, looks)| AccountLooks { account, looks })
        .collect();
    tx.commit().await?;
    // the group of a night goes to its next game: its members learn where at the next presence
    for party in to_place {
        if let Err(err) = nights::place(state, party).await {
            tracing::warn!(
                "Could not place the group {party} of a Game Night: {}",
                err.message
            );
        }
    }
    Ok(PartyPresenceResponse {
        players,
        levels,
        looks,
    })
}

/// The levels of the accounts of `accounts` that played a round.
async fn levels(
    tx: &mut Transaction<'_, Postgres>,
    accounts: &[Uuid],
) -> Result<HashMap<Uuid, u32>, sqlx::Error> {
    let rows: Vec<(Uuid, i64)> =
        sqlx::query_as("SELECT account_id, xp FROM network_profiles WHERE account_id = ANY($1)")
            .bind(accounts)
            .fetch_all(&mut **tx)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(account, xp)| (account, level_of(u64::try_from(xp).unwrap_or(0))))
        .collect())
}

fn ids(members: &[Member]) -> Vec<Uuid> {
    members.iter().map(|member| member.account).collect()
}

/// The active account named `name`, and its name as written.
async fn account_named(
    tx: &mut Transaction<'_, Postgres>,
    name: &str,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, username::text FROM accounts WHERE username = $1::citext AND status = 'active'",
    )
    .bind(name)
    .fetch_optional(&mut **tx)
    .await
}

async fn name_of(tx: &mut Transaction<'_, Postgres>, account: Uuid) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT username::text FROM accounts WHERE id = $1")
        .bind(account)
        .fetch_one(&mut **tx)
        .await
}

/// Whether `account` is on a server of the network now.
async fn online(tx: &mut Transaction<'_, Postgres>, account: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM network_presence p JOIN realms r ON r.id = p.realm_id \
         WHERE p.account_id = $1 AND p.seen_at > now() - $2 * interval '1 second' \
             AND r.state IN ('starting', 'running'))",
    )
    .bind(account)
    .bind(ONLINE_SECS)
    .fetch_one(&mut **tx)
    .await
}

/// Invites `invited` into the group of `account` as its `/party invite` would, for an invite to
/// play of the friends (`crate::friends`) while both are on the network: the invited player sees
/// it in game, and accepts it with `/party accept`. Nothing is told to `account`, whose game
/// shows the friends' invite; an invite the group cannot take (`account` follows another
/// leader, the group is full, `invited` is not on the network) is left out.
pub(crate) async fn invite_friend(
    state: &AppState,
    account: Uuid,
    invited: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    lock_parties(&mut tx).await?;
    clean(&mut tx).await?;
    let name = name_of(&mut tx, invited).await?;
    invite(&mut tx, account, &name).await?;
    tx.commit().await
}

/// Runs the `/party` of `account`: the lines are told to it.
pub async fn command(
    state: &AppState,
    account: Uuid,
    in_lobby: bool,
    command: &PartyCommand,
) -> Result<PartyCommandResponse, AppError> {
    super::check_account(&state.db, account).await?;
    let mut tx = state.db.begin().await?;
    lock_parties(&mut tx).await?;
    clean(&mut tx).await?;
    let catalogue = &state.realms.games.get();
    let night = |tx, night| nights::command(tx, catalogue, account, in_lobby, night);
    let lines = match command {
        PartyCommand::Invite { name } => invite(&mut tx, account, name).await?,
        PartyCommand::Accept { name } => accept(&mut tx, account, name.as_deref()).await?,
        PartyCommand::Leave => match party_of(&mut tx, account).await? {
            None => vec![text("party.none", &[])],
            Some(party) => {
                let members = members(&mut tx, party).await?;
                remove(&mut tx, party, &members, account, Departure::Left).await?;
                vec![text("party.leave", &[])]
            }
        },
        PartyCommand::Kick { name } => kick(&mut tx, account, name).await?,
        PartyCommand::Night => night(&mut tx, NightCommand::Start).await?,
        PartyCommand::NightVote { choice } => night(&mut tx, NightCommand::Vote(*choice)).await?,
        PartyCommand::NightReady => night(&mut tx, NightCommand::Ready).await?,
        PartyCommand::NightStop => night(&mut tx, NightCommand::Stop).await?,
        PartyCommand::List => match party_of(&mut tx, account).await? {
            None => vec![text("party.none", &[])],
            Some(party) => {
                let members = members(&mut tx, party).await?;
                let count = members.len().to_string();
                let mut lines = vec![text("party.list", &[&count])];
                for member in view(&members, &HashSet::new(), &HashMap::new()).members {
                    let key = if member.leader {
                        "party.list.leader"
                    } else {
                        "party.list.member"
                    };
                    lines.push(text(key, &[&member.name, place_key(member.place)]));
                }
                lines
            }
        },
    };
    tx.commit().await?;
    Ok(PartyCommandResponse { lines })
}

async fn invite(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    name: &str,
) -> Result<Vec<PartyText>, sqlx::Error> {
    let Some((invited, invited_name)) = account_named(tx, name).await? else {
        return Ok(vec![text("party.no_player", &[name])]);
    };
    if invited == account {
        return Ok(vec![text("party.invite.self", &[])]);
    }
    let party = party_of(tx, account).await?;
    if let Some(party) = party {
        let members = members(tx, party).await?;
        if !members
            .iter()
            .any(|member| member.account == account && member.leader)
        {
            return Ok(vec![text("party.invite.not_leader", &[])]);
        }
        if members.iter().any(|member| member.account == invited) {
            return Ok(vec![text("party.invite.member", &[&invited_name])]);
        }
        if members.len() >= PARTY_MEMBERS {
            return Ok(vec![text("party.full", &[])]);
        }
    }
    if !online(tx, invited).await? {
        return Ok(vec![text("party.invite.offline", &[&invited_name])]);
    }
    sqlx::query(
        "INSERT INTO network_party_invites (account_id, inviter_id, expires_at) \
         VALUES ($1, $2, now() + $3 * interval '1 second') \
         ON CONFLICT (account_id, inviter_id) \
         DO UPDATE SET created_at = clock_timestamp(), expires_at = EXCLUDED.expires_at",
    )
    .bind(invited)
    .bind(account)
    .bind(INVITE_SECS)
    .execute(&mut **tx)
    .await?;
    let inviter = name_of(tx, account).await?;
    let notice = PartyNotice {
        chat: text("party.invite.received", &[&inviter]),
        action_bar: Some(text("party.invite.prompt", &[&inviter])),
    };
    notify(tx, invited, &notice).await?;
    Ok(vec![text("party.invite.sent", &[&invited_name])])
}

async fn accept(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    name: Option<&str>,
) -> Result<Vec<PartyText>, sqlx::Error> {
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT i.inviter_id, a.username::text FROM network_party_invites i \
         JOIN accounts a ON a.id = i.inviter_id \
         WHERE i.account_id = $1 AND ($2::text IS NULL OR a.username = $2::citext) \
         ORDER BY i.created_at DESC LIMIT 1",
    )
    .bind(account)
    .bind(name)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((inviter, inviter_name)) = found else {
        return Ok(vec![match name {
            Some(name) => text("party.accept.none_from", &[name]),
            None => text("party.accept.none", &[]),
        }]);
    };
    sqlx::query("DELETE FROM network_party_invites WHERE account_id = $1 AND inviter_id = $2")
        .bind(account)
        .bind(inviter)
        .execute(&mut **tx)
        .await?;
    let party = match party_of(tx, inviter).await? {
        Some(party) => {
            let members = members(tx, party).await?;
            if members.iter().any(|member| member.account == account) {
                return Ok(vec![text("party.accept.already", &[])]);
            }
            if members.len() >= PARTY_MEMBERS {
                return Ok(vec![text("party.full", &[])]);
            }
            party
        }
        None => {
            let party = Uuid::new_v4();
            sqlx::query("INSERT INTO network_parties (id) VALUES ($1)")
                .bind(party)
                .execute(&mut **tx)
                .await?;
            sqlx::query(
                "INSERT INTO network_party_members (account_id, party_id, leader) \
                 VALUES ($1, $2, true)",
            )
            .bind(inviter)
            .bind(party)
            .execute(&mut **tx)
            .await?;
            party
        }
    };
    // a player is in one group at most: it leaves the one it was in
    if let Some(before) = party_of(tx, account).await? {
        let members = members(tx, before).await?;
        remove(tx, before, &members, account, Departure::Left).await?;
    }
    sqlx::query("INSERT INTO network_party_members (account_id, party_id) VALUES ($1, $2)")
        .bind(account)
        .bind(party)
        .execute(&mut **tx)
        .await?;
    let name = name_of(tx, account).await?;
    for member in members(tx, party).await? {
        if member.account != account {
            notify(tx, member.account, &chat("party.joined", &[&name])).await?;
        }
    }
    let leader = members(tx, party)
        .await?
        .into_iter()
        .find(|member| member.leader)
        .map_or(inviter_name, |member| member.name);
    Ok(vec![text("party.accept", &[&leader])])
}

async fn kick(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    name: &str,
) -> Result<Vec<PartyText>, sqlx::Error> {
    let Some(party) = party_of(tx, account).await? else {
        return Ok(vec![text("party.none", &[])]);
    };
    let members = members(tx, party).await?;
    let Some(leader) = members.iter().find(|member| member.leader) else {
        return Ok(vec![text("party.none", &[])]);
    };
    if leader.account != account {
        return Ok(vec![text("party.kick.not_leader", &[])]);
    }
    let Some(kicked) = members
        .iter()
        .find(|member| member.name.eq_ignore_ascii_case(name))
    else {
        return Ok(vec![text("party.kick.not_member", &[name])]);
    };
    if kicked.account == account {
        return Ok(vec![text("party.kick.self", &[])]);
    }
    let (kicked, kicked_name, leader_name) =
        (kicked.account, kicked.name.clone(), leader.name.clone());
    remove(tx, party, &members, kicked, Departure::Kicked).await?;
    notify(tx, kicked, &chat("party.kick.you", &[&leader_name])).await?;
    Ok(vec![text("party.kick", &[&kicked_name])])
}

/// The players a queue of `account` takes into a game: alone, or its group when it leads one.
#[derive(Clone, Debug, Default)]
pub struct Group {
    /// The leader and the members who follow it, the leader first.
    pub players: Vec<Member>,
    pub followers: Followers,
}

impl Group {
    pub fn size(&self) -> u32 {
        u32::try_from(self.players.len().max(1)).unwrap_or(u32::MAX)
    }

    /// How many of the group are on the realm `realm` already.
    pub fn there(&self, realm: Uuid) -> u32 {
        let there = self
            .players
            .iter()
            .filter(|member| member.realm == Some(realm))
            .count();
        u32::try_from(there).unwrap_or(u32::MAX)
    }
}

/// Who a queue of `account` takes: `None` for a player in no group, its group when it leads
/// one; 409 `not_leader` for a member of a group led by someone else.
pub(super) async fn group(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
) -> Result<Option<Group>, AppError> {
    let Some(party) = party_of(tx, account).await? else {
        return Ok(None);
    };
    let members = members(tx, party).await?;
    let Some(leader) = members.iter().find(|member| member.leader) else {
        return Ok(None);
    };
    if leader.account != account {
        return Err(AppError::new(
            ErrorCode::NotLeader,
            format!(
                "You are in {}'s group: only the leader takes the group into a game. Ask them, or leave the group with /party leave.",
                leader.name
            ),
        ));
    }
    let followers = followers(&members, account);
    let mut players = vec![leader.clone()];
    players.extend(followers.follow.iter().cloned());
    Ok(Some(Group { players, followers }))
}

/// Sends the followers of `group` after their leader to the instance `realm` of `game`, at
/// `addresses` (each its own connect token), and tells everyone how it went.
pub(super) async fn follow(
    tx: &mut Transaction<'_, Postgres>,
    group: &Group,
    realm: Uuid,
    game: &str,
    address: impl Fn(Uuid) -> RealmAddress,
) -> Result<(), sqlx::Error> {
    let Some(leader) = group.players.first() else {
        return Ok(());
    };
    let game = game_name(game);
    for member in &group.followers.follow {
        if member.realm == Some(realm) {
            continue;
        }
        move_to(tx, member.account, realm, &address(member.account)).await?;
        let notice = chat("party.follow", &[&leader.name, &game]);
        notify(tx, member.account, &notice).await?;
    }
    for member in &group.followers.busy {
        let notice = chat("party.follow.busy", &[&leader.name, &game]);
        notify(tx, member.account, &notice).await?;
        let notice = chat("party.follow.left_busy", &[&member.name]);
        notify(tx, leader.account, &notice).await?;
    }
    for member in &group.followers.offline {
        let notice = chat("party.follow.left_offline", &[&member.name]);
        notify(tx, leader.account, &notice).await?;
    }
    Ok(())
}

/// Keeps a place for `account` in the instance `realm`, at `address`: its server sends it there
/// at its next presence.
pub(crate) async fn move_to(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
    realm: Uuid,
    address: &RealmAddress,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO network_party_moves (account_id, realm_id, address) VALUES ($1, $2, $3) \
         ON CONFLICT (account_id) DO UPDATE SET realm_id = $2, address = $3, \
             delivered = false, created_at = now()",
    )
    .bind(account)
    .bind(realm)
    .bind(Json(address))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(n: u128, leader: bool, place: PartyPlace, playing: bool) -> Member {
        Member {
            account: Uuid::from_u128(n),
            name: format!("P{n}"),
            leader,
            place,
            realm: None,
            playing,
        }
    }

    #[test]
    fn the_oldest_member_leads_once_the_leader_goes() {
        // in the order they joined: 2 leads, though 1 joined first (its inviter went)
        let members = [
            member(1, false, PartyPlace::Lobby, false),
            member(2, true, PartyPlace::Lobby, false),
            member(3, false, PartyPlace::Lobby, false),
        ];
        let id = Uuid::from_u128;
        assert_eq!(next_leader(&members, id(2)), Some(id(1)));
        // another member going leaves the leader leading
        assert_eq!(next_leader(&members, id(3)), Some(id(2)));
        assert_eq!(next_leader(&members, id(1)), Some(id(2)));
        assert_eq!(next_leader(&members[1..2], id(2)), None);
    }

    #[test]
    fn members_in_a_round_stay_and_those_away_are_left_behind() {
        let members = [
            member(1, true, PartyPlace::Lobby, false),
            member(2, false, PartyPlace::Lobby, false),
            member(3, false, PartyPlace::Game, false),
            member(4, false, PartyPlace::Game, true),
            member(5, false, PartyPlace::Offline, false),
        ];
        let followers = followers(&members, Uuid::from_u128(1));
        let ids = |members: &[Member]| -> Vec<u128> {
            members
                .iter()
                .map(|member| member.account.as_u128())
                .collect()
        };
        // one waiting in an instance, or reading its results, follows too
        assert_eq!(ids(&followers.follow), [2, 3]);
        assert_eq!(ids(&followers.busy), [4]);
        assert_eq!(ids(&followers.offline), [5]);
    }

    fn open(players: u32, members_there: u32, slot: i16) -> Candidate {
        Candidate {
            open: true,
            players,
            members_there,
            slot,
            max_players: None,
        }
    }

    #[test]
    fn a_group_goes_whole_to_an_instance_with_room_for_it_or_to_none() {
        // 6 of 8 taken: a pair fits, a trio does not
        let candidates = [open(6, 0, 0), open(2, 0, 1)];
        assert_eq!(choose_instance(&candidates, 2, 8), Some(0));
        assert_eq!(choose_instance(&candidates, 3, 8), Some(1));
        // never split: no instance has room for 7, a new one starts
        assert_eq!(choose_instance(&candidates, 7, 8), None);
        // an instance that plays or still starts takes no one
        let closed = Candidate {
            open: false,
            ..open(0, 0, 2)
        };
        assert_eq!(choose_instance(&[closed], 1, 8), None);
        // the places kept for members on their way count: 7 there, 1 more fits, 2 do not
        assert_eq!(choose_instance(&[open(7, 0, 0)], 1, 8), Some(0));
        assert_eq!(choose_instance(&[open(7, 0, 0)], 2, 8), None);
    }

    #[test]
    fn a_group_joins_the_instance_where_its_members_wait() {
        // a member who played again waits in slot 1: the leader and the other join it, though
        // slot 0 has more players
        let candidates = [open(5, 0, 0), open(2, 1, 1)];
        assert_eq!(choose_instance(&candidates, 3, 8), Some(1));
        // counted already, the member there takes no new place: 7 players and 1 there, a
        // group of 2 needs 1 more
        assert_eq!(choose_instance(&[open(7, 1, 0)], 2, 8), Some(0));
        // alone, the fullest, then the lowest slot, as before groups
        assert_eq!(
            choose_instance(&[open(3, 0, 1), open(3, 0, 0)], 1, 8),
            Some(1)
        );
        assert_eq!(
            choose_instance(&[open(3, 0, 1), open(4, 0, 0)], 1, 8),
            Some(1)
        );
    }

    #[test]
    fn an_instance_takes_no_more_than_its_server_told() {
        // one player per team in Bed Wars: 4 at most, though the catalogue says 8
        let solo = |players, slot| Candidate {
            max_players: Some(4),
            ..open(players, 0, slot)
        };
        // 4 there already: full, the player goes to the other instance
        assert_eq!(choose_instance(&[solo(4, 0), open(1, 0, 1)], 1, 8), Some(1));
        // 3 there: a player fits, a pair does not, and gets a new instance
        assert_eq!(choose_instance(&[solo(3, 0)], 1, 8), Some(0));
        assert_eq!(choose_instance(&[solo(3, 0)], 2, 8), None);
        // a group of 5 never goes to a round of 4, even an empty one
        assert_eq!(choose_instance(&[solo(0, 0)], 5, 8), None);
        // what the server tells never raises the catalogue's, and 0 is taken as nothing told
        assert_eq!(room(8, Some(12)), 8);
        assert_eq!(room(8, Some(0)), 8);
        assert_eq!(room(8, None), 8);
        assert_eq!(room(8, Some(4)), 4);
    }
}
