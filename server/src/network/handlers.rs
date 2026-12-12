//! One handler per kind of client message, called by `handle_client_messages_system`.

use std::ops::ControlFlow;
use std::time::Instant;

use bevy::prelude::*;
use bevy_renet::renet::{ClientId, DisconnectReason};
use bevy_renet::RenetServer;
use rustcraft_protocol::api::PartyCommand;
use shared::messages::{
    sanitize_username, AuthRegisterRequest, AuthRegisterResponse, ChatConversation,
    ChatMessageRequest, FeatureMessage, FullChatMessage, LangText, PlayerFrameInput, PlayerSave,
    PlayerSpawnEvent, ServerToClientMessage,
};
use shared::players::Player;
use shared::utils::unix_time_ms;
use shared::world::WorldSeed;
use uuid::Uuid;

use shared::{GameFolderPaths, GameServerConfig, ServerAuth};

use crate::content::ContentFiles;
use crate::init::{LobbyPlayer, ServerLobby, ServerTime};
use crate::mods::{ModEvent, Mods};
use crate::network::broadcast_chat::{
    record_chat_message, system_line, tell_players, ChatRate, CHAT_MUTED, CHAT_TOO_FAST,
};
use crate::network::cleanup::cleanup_player_from_world;
use crate::network::commands::{
    command_line, list_players, mod_place_answer, modules_answer, packs_answer, parse_command,
    refusal, run_command, Command, Place, OPEN_COMMANDS, SERVER_AUTHOR,
};
use crate::network::extensions::SendGameMessageExtension;
use crate::network::join::{check_proof, BAD_NAME};
use crate::network::party::{Parties, CROWN};
use crate::network::permissions::{
    same_name, Admin, Dismissals, Permissions, WhitelistAction, HOSTED_REFUSAL,
};
use crate::network::profiles::ProfileLookups;
use crate::network::realm::RealmEvents;
use crate::network::transfer::{PendingTransfers, TransferRefused};
use crate::network::world_commands;
use crate::world::data::{ServerWorldMap, KEPT_CHUNKS_WAIT};
use crate::world::generation::WorldGeneration;
use crate::world::load_from_file::load_player_data;
use crate::world::locate::Locator;
use crate::world::portals::all_portals;
use crate::world::save::SaveRequestEvent;
use crate::world::weather::{send_to_players, ServerWeather};

/// The commands of the operators whose answer the other operators are not told: the admin
/// commands announce what they did themselves (`announce_admin`), and the others only look.
const QUIET_COMMANDS: &[&str] = &[
    "op",
    "deop",
    "kick",
    "ban",
    "pardon",
    "whitelist",
    "locate",
    "list",
    "packs",
    "modules",
    "seed",
    "find",
];

/// The transport and the authenticated players, which most handlers need.
pub(super) struct Clients<'a> {
    pub server: &'a mut RenetServer,
    pub lobby: &'a mut ServerLobby,
}

/// What a player proves its account against, in hub mode.
pub(super) struct Join<'a> {
    pub auth: &'a ServerAuth,
    /// The challenge of this connection.
    pub nonce: Option<&'a [u8; 32]>,
    pub server_key: &'a [u8; 32],
    /// The key under which clients keep the chunks of the world (`world_cache_key`).
    pub world_cache: Option<u64>,
    /// The rules of the world now, which the player is told as it joins.
    pub rules: shared::world::WorldRules,
    /// What the world has on (`shared::ActiveFeatures`), everything when the server keeps none.
    pub features: Option<&'a shared::ActiveFeatures>,
}

/// The key under which clients keep the chunks of this world (`AuthRegisterResponse::
/// world_cache`): a hash of the server's world name, the seed, the generation settings, the
/// biomes and the names of the mods. A chunk kept is used only when its cells are the server's
/// (`Chunk::content_hash`), so a key shared by two worlds, or kept across a change of a worldgen
/// mod, costs chunks sent again, never a wrong one: an ephemeral world is given the seed 0, so
/// that the lobby, started again with a new seed when it woke up, keeps its key. None for a
/// solo world, on the player's disk already.
pub(super) fn world_cache_key(
    config: &GameServerConfig,
    seed: u32,
    generation: &WorldGeneration,
    mods: &Mods,
) -> Option<u64> {
    use bincode::Options;
    if config.is_solo {
        return None;
    }
    let bytes = bincode::options()
        .serialize(&(
            &config.world_name,
            seed,
            &generation.settings,
            generation.biomes.defs(),
            mods.names(),
        ))
        .ok()?;
    Some(shared::stable_hash(&bytes))
}

/// Who may do what, and the clients being dismissed.
pub(super) struct Access<'a> {
    pub permissions: &'a mut Permissions,
    pub dismissals: &'a mut Dismissals,
    /// Whether the author has the rights of the solo player (`GameServerConfig::is_owner`).
    pub is_owner: bool,
    /// How the players are known: by their account in hub mode, whose names are asked to the hub.
    pub auth: &'a ServerAuth,
    pub lookups: &'a mut ProfileLookups,
}

/// Runs `admin` for the player `caller` (its client and its name), on the account `account` of
/// its player in hub mode, dismisses the players it bans or kicks, and announces what it did in
/// the chat (`announce_admin`). Returns the answer to its author.
pub(super) fn run_admin(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    (permissions, dismissals): (&mut Permissions, &mut Dismissals),
    admin: Admin,
    account: Option<Uuid>,
    caller: (ClientId, &str),
) -> String {
    let outcome = permissions.apply(
        admin.clone(),
        |name| lobby.players.values().any(|p| same_name(&p.name, name)),
        account,
    );
    // the players the command is about, by account in hub mode
    let targets = |name: &str| {
        lobby
            .players
            .iter()
            .filter(|(_, p)| match account {
                Some(account) => p.account == Some(account),
                None => same_name(&p.name, name),
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>()
    };
    let mut dismissed = Vec::new();
    if let Some((name, message)) = &outcome.dismiss {
        dismissed = targets(name);
        for &id in &dismissed {
            dismissals.dismiss(server, id, message.clone());
            // the chat says why it goes: not that it left
            dismissals.announced(id);
        }
    }
    if outcome.done {
        let named = admin_name(&admin).map(|name| {
            // as the player online spells it
            let ids = targets(name);
            let spelt = ids
                .first()
                .and_then(|id| lobby.players.get(id))
                .map_or(name, |p| p.name.as_str());
            (spelt.to_string(), ids)
        });
        let (name, ids) = named.unwrap_or_default();
        let operators: Vec<ClientId> = lobby
            .players
            .iter()
            .filter(|(_, p)| permissions.is_operator(&p.name, p.account))
            .map(|(id, _)| *id)
            .collect();
        announce_admin(
            server,
            lobby,
            &admin,
            (caller, &name, &ids),
            (&operators, &dismissed),
        );
    }
    outcome.answer
}

/// The player an `Admin` command is about, as typed: none for the whitelist on, off or listed.
fn admin_name(admin: &Admin) -> Option<&str> {
    match admin {
        Admin::Op(name)
        | Admin::Deop(name)
        | Admin::Kick { name, .. }
        | Admin::Ban { name, .. }
        | Admin::Pardon(name)
        | Admin::Whitelist(WhitelistAction::Add(name))
        | Admin::Whitelist(WhitelistAction::Remove(name)) => Some(name),
        Admin::Whitelist(_) => None,
    }
}

/// Tells the chat what `admin`, run by `caller` on the player `name` (online as the clients
/// `targets`), did: a kick, a ban or a pardon to every player, an operator made or removed to
/// that player and to the other `operators`, a change of the whitelist to the operators. The
/// caller has its answer, and the players `dismissed` their reason, instead.
fn announce_admin(
    server: &mut RenetServer,
    lobby: &ServerLobby,
    admin: &Admin,
    ((caller_id, caller), name, targets): ((ClientId, &str), &str, &[ClientId]),
    (operators, dismissed): (&[ClientId], &[ClientId]),
) {
    let mut except = vec![caller_id];
    except.extend_from_slice(dismissed);
    let to_operators =
        |server: &mut RenetServer, line: ServerToClientMessage, except: &[ClientId]| {
            for id in operators.iter().filter(|id| !except.contains(id)) {
                server.send_game_message(*id, line.clone());
            }
        };
    let with_reason = |key: &str, reason: &Option<String>| match reason {
        Some(reason) => system_line(&format!("{key}_reason"), &[caller, name, reason]),
        None => system_line(key, &[caller, name]),
    };
    match admin {
        Admin::Op(_) | Admin::Deop(_) => {
            let (yours, theirs) = match admin {
                Admin::Op(_) => ("op_you", "op"),
                _ => ("deop_you", "deop"),
            };
            for &id in targets.iter().filter(|id| **id != caller_id) {
                server.send_game_message(id, system_line(yours, &[]));
            }
            except.extend_from_slice(targets);
            to_operators(server, system_line(theirs, &[caller, name]), &except);
        }
        Admin::Kick { reason, .. } => {
            tell_players(server, lobby, &with_reason("kicked", reason), &except);
        }
        Admin::Ban { reason, .. } => {
            tell_players(server, lobby, &with_reason("banned", reason), &except);
        }
        Admin::Pardon(_) => {
            tell_players(
                server,
                lobby,
                &system_line("pardoned", &[caller, name]),
                &except,
            );
        }
        Admin::Whitelist(action) => {
            let line = match action {
                WhitelistAction::On => system_line("whitelist_on", &[caller]),
                WhitelistAction::Off => system_line("whitelist_off", &[caller]),
                WhitelistAction::Add(_) => system_line("whitelist_add", &[caller, name]),
                WhitelistAction::Remove(_) => system_line("whitelist_remove", &[caller, name]),
                WhitelistAction::List => return,
            };
            to_operators(server, line, &except);
        }
    }
}

pub(super) fn client_connected(client_id: ClientId) {
    info!("Player {} connected.", client_id);
}

/// Forgets a client that left, cleanly or timed out, and has the others take its player out of
/// their worlds.
pub(super) fn client_disconnected(
    server: &mut RenetServer,
    client_id: &ClientId,
    reason: &DisconnectReason,
    lobby: &mut ServerLobby,
    world_map: &mut ServerWorldMap,
    ev_save_request: &mut MessageWriter<SaveRequestEvent>,
    announced: bool,
) {
    info!("Player {} disconnected: {}", client_id, reason);
    let left = lobby.players.remove(client_id);
    cleanup_player_from_world(world_map, client_id, ev_save_request);
    if let Some(left) = left {
        world_map.mod_events.push(ModEvent::Left(*client_id));
        // The client that left is no longer connected: the others are told
        server.broadcast_game_message(ServerToClientMessage::PlayerLeft(*client_id));
        // a kick or a ban said so already
        if !announced {
            tell_players(server, lobby, &system_line("left", &[&left.name]), &[]);
        }
    }
}

/// Breaks when the client was refused: the rest of its messages of this frame are dropped.
pub(super) fn auth_register_request(
    clients: Clients,
    client_id: ClientId,
    auth_req: AuthRegisterRequest,
    world_map: &mut ServerWorldMap,
    chat_conversation: &ChatConversation,
    time: &ServerTime,
    (seed, generation): (WorldSeed, &WorldGeneration),
    game_folder_paths: &GameFolderPaths,
    max_render_distance: u32,
    mods: &Mods,
    weather: &ServerWeather,
    access: Access,
    join: Join,
) -> ControlFlow<()> {
    let Clients { server, lobby } = clients;

    if lobby.players.contains_key(&client_id) {
        debug!("Ignoring a second authentication request from client {client_id}");
        return ControlFlow::Continue(());
    }
    // the ids of the bots are theirs (`bots::BOT_IDS`)
    if crate::bots::is_bot(client_id) {
        warn!("Refusing client {client_id}: the id of a bot");
        server.disconnect(client_id);
        return ControlFlow::Break(());
    }
    // In hub mode the player is the account of its certificate, whatever name it asks for
    let (username, certificate) = match join.auth {
        ServerAuth::Offline => {
            let Some(username) = sanitize_username(&auth_req.username) else {
                warn!("Invalid username, disconnecting client {client_id}");
                server.disconnect(client_id);
                return ControlFlow::Break(());
            };
            (username.to_string(), None)
        }
        ServerAuth::Hub(trust) => {
            let now = unix_time_ms() / 1000;
            let checked = check_proof(
                trust,
                auth_req.proof.as_ref(),
                client_id,
                join.nonce,
                join.server_key,
                now,
            )
            .and_then(|certificate| match sanitize_username(&certificate.name) {
                Some(name) => Ok((name.to_string(), certificate)),
                None => Err(BAD_NAME.to_string()),
            });
            match checked {
                Ok((name, certificate)) => (name, Some(certificate)),
                Err(reason) => {
                    warn!("Refusing client {client_id}: {reason}");
                    access.dismissals.dismiss(server, client_id, reason);
                    return ControlFlow::Break(());
                }
            }
        }
    };
    let username = username.as_str();
    // on the bench, whose hub has no accounts, a player is the account of its name
    let account = match &certificate {
        Some(certificate) => Some(certificate.account),
        None if mods.bench() => Some(crate::bench::bench_account(username)),
        None => None,
    };
    // Whatever the case, as the operators and the bans are known; by account in hub mode
    if lobby.players.values().any(|player| match account {
        Some(account) => player.account == Some(account),
        None => same_name(&player.name, username),
    }) {
        warn!("Username already in use: {username}, disconnecting client {client_id}");
        server.disconnect(client_id);
        return ControlFlow::Break(());
    }
    // A banned player, or one off the whitelist, is told why before it is disconnected
    if let Some(account) = account {
        access.permissions.identify(username, account);
    }
    if let Err(message) = access.permissions.admission(username, account) {
        warn!("Refusing {username}, client {client_id}: {message}");
        access.dismissals.dismiss(server, client_id, message);
        return ControlFlow::Break(());
    }

    // a player file holding content that is gone gives it placeholders
    let generation_before = shared::content::content().generation;
    if !world_map.players.contains_key(&client_id) && world_map.ephemeral {
        // nothing of it is read: a new player at the spawn, with nothing
        let mut player = Player::new(
            client_id,
            username.to_string(),
            world_map.spawn,
            Transform::default(),
        );
        player.game_mode = world_map.game_mode;
        world_map.players.insert(client_id, player);
    } else if !world_map.players.contains_key(&client_id) {
        let spawn = world_map.spawn;
        match load_player_data(
            &world_map.name,
            &client_id,
            username,
            account,
            spawn,
            world_map.game_mode,
            game_folder_paths,
        ) {
            Ok(player) => world_map.players.insert(client_id, player),
            Err(err) => {
                error!("Refusing player {client_id}: {err}");
                server.disconnect(client_id);
                return ControlFlow::Break(());
            }
        };
    }
    if let Some(account) = account {
        world_map.accounts.insert(client_id, account);
    }
    if let Some(player) = world_map.players.get_mut(&client_id) {
        player.skin = auth_req.skin.validated();
    }
    world_map
        .render_distances
        .set(client_id, auth_req.render_distance, max_render_distance);
    lobby.players.insert(
        client_id,
        LobbyPlayer {
            account,
            certificate: certificate.as_ref().map(|certificate| certificate.id),
            ..LobbyPlayer::new(username.to_string())
        },
    );
    info!("Player {username} authenticated as client {client_id}");

    let players: Vec<PlayerSpawnEvent> = world_map
        .players
        .iter()
        .map(|(id, player)| spawn_event(*id, player))
        .collect();
    let joiner = players.iter().find(|spawn| spawn.id == client_id).cloned();

    let auth_res = AuthRegisterResponse {
        username: username.to_string(),
        session_token: client_id,
        tick: time.0,
        timestamp_ms: unix_time_ms(),
        players,
        max_render_distance,
        seed: seed.0,
        generation: generation.settings.clone(),
        biomes: generation.biomes.defs().to_vec(),
        mod_names: mods.names(),
        weather: weather.kind,
        sky_wells: mods.sky_wells(),
        world_cache: join.world_cache,
        active_features: join
            .features
            .cloned()
            .unwrap_or_else(shared::ActiveFeatures::all_default),
        rules: join.rules,
        vault: mods.vault(),
        bodies: mods.declared_bodies(),
    };
    // a client that keeps chunks says which before it is sent any
    if join.world_cache.is_some() && auth_req.chunk_cache {
        world_map
            .sent_chunks
            .entry(client_id)
            .or_default()
            .kept
            .waiting_until = Some(std::time::Instant::now() + KEPT_CHUNKS_WAIT);
    }
    server.send_game_message(client_id, auth_res.into());
    let content = ServerToClientMessage::Content(shared::content::content().clone());
    if shared::content::content().generation == generation_before {
        server.send_game_message(client_id, content);
    } else {
        // the other players learn the placeholders too
        for player in lobby.players.keys() {
            server.send_game_message(*player, content.clone());
        }
    }

    for message in &chat_conversation.messages {
        server.send_game_message(
            client_id,
            ServerToClientMessage::ChatMessage(message.clone()),
        );
    }
    server.send_game_message(client_id, all_portals(&world_map.chunks));
    server.send_game_message(
        client_id,
        crate::world::ziplines::all_ziplines(&world_map.chunks),
    );
    if !world_map.chunks.power_lines().is_empty() {
        if let Some(lines) = crate::world::power::lines::all_power_lines(&world_map.chunks) {
            server.send_game_message(client_id, lines);
        }
    }
    server.send_game_message(
        client_id,
        crate::world::ether::all_columns(&world_map.chunks),
    );
    if let Some(movers) = crate::world::movers::all_movers(&world_map.chunks) {
        server.send_game_message(client_id, movers);
    }
    let scenery = mods.scenery();
    if !scenery.is_empty() {
        server.send_game_message(client_id, ServerToClientMessage::Scenery(scenery));
    }

    // The players already there learn about the new one
    if let Some(joiner) = joiner {
        server.broadcast_game_message(ServerToClientMessage::PlayerSpawn(joiner));
    }
    // after the history: the newcomer reads it last
    tell_players(server, lobby, &system_line("joined", &[username]), &[]);
    world_map.mod_events.push(ModEvent::Joined(client_id));
    ControlFlow::Continue(())
}

/// What a client needs to show `player`.
fn spawn_event(id: ClientId, player: &Player) -> PlayerSpawnEvent {
    PlayerSpawnEvent {
        id,
        name: player.name.clone(),
        data: PlayerSave {
            position: player.position,
            camera_transform: player.camera_transform,
            is_flying: player.is_flying,
        },
        skin: player.skin.clone(),
    }
}

/// The longest reason of a `/report`, in `char`s: the hub's.
const REPORT_REASON_LENGTH: usize = rustcraft_protocol::api::REPORT_REASON_LENGTH;

/// `/report <player> <reason>` of the player `reporter`: on a realm of the official network
/// (`realm`), the report goes to the hub from a thread, and the player is told how it went on a
/// later tick (`realm::realm_system`); the immediate answer, empty then, is a refusal.
fn report(
    lobby: &ServerLobby,
    (client_id, reporter): (ClientId, Option<Uuid>),
    (name, reason): (String, String),
    realm: Option<&RealmEvents>,
    chat: &ChatConversation,
) -> String {
    let (Some(realm), Some(reporter)) = (realm, reporter) else {
        return "/report is only available on the official server".to_string();
    };
    let Some((reported_name, reported)) = lobby
        .players
        .values()
        .find(|player| same_name(&player.name, &name))
        .and_then(|player| Some((player.name.clone(), player.account?)))
    else {
        return format!("No player named {name} is online");
    };
    if reported == reporter {
        return "You cannot report yourself".to_string();
    }
    if reason.chars().count() > REPORT_REASON_LENGTH {
        return format!("The reason has at most {REPORT_REASON_LENGTH} characters");
    }
    realm.report(
        client_id,
        reported_name,
        rustcraft_protocol::api::ReportRequest {
            reporter,
            reported,
            reason,
            chat: Some(report_chat(chat)),
        },
    );
    String::new()
}

/// The last lines of the chat of this server, joined to a report for the moderators.
fn report_chat(chat: &ChatConversation) -> Vec<rustcraft_protocol::api::ReportChatLine> {
    use rustcraft_protocol::api::{chat_extract, ReportChatLine, REPORT_CHAT_LINES};
    let skip = chat.messages.len().saturating_sub(REPORT_CHAT_LINES);
    chat_extract(
        chat.messages[skip..]
            .iter()
            .map(|message| ReportChatLine {
                author: message.author.clone(),
                text: message.content.clone(),
                at_ms: message.timestamp,
            })
            .collect(),
    )
}

/// Sends `lines` to `client_id` from the server, all but the last at once: the last is
/// returned, the answer to the command.
fn send_lines(server: &mut RenetServer, client_id: ClientId, mut lines: Vec<String>) -> String {
    let last = lines.pop().unwrap_or_default();
    for content in lines {
        let line = FullChatMessage {
            author: SERVER_AUTHOR.to_string(),
            content,
            timestamp: unix_time_ms(),
        };
        server.send_game_message(client_id, ServerToClientMessage::ChatMessage(line));
    }
    last
}

/// Keeps the rules `/gamerule` set in the manifest of the world, which its next save writes
/// (`save::keep_rules`): a world made before the manifests is given one, of what it has on
/// (`features`, everything when the server keeps none), so that the rule set lasts.
fn keep_rules_of_command(
    world_map: &mut ServerWorldMap,
    features: Option<&shared::ActiveFeatures>,
    rules: shared::world::WorldRules,
) {
    if world_map.manifest.is_none() {
        let features = features
            .cloned()
            .unwrap_or_else(shared::ActiveFeatures::all_default);
        world_map.manifest = Some(features.to_manifest(rules));
    }
    crate::world::save::keep_rules(world_map, rules);
}

/// Tells `client_id` what its command answered, unless it has nothing to say.
pub(super) fn answer_command(server: &mut RenetServer, client_id: ClientId, answer: String) {
    if answer.is_empty() {
        return;
    }
    let line = FullChatMessage {
        author: SERVER_AUTHOR.to_string(),
        content: answer,
        timestamp: unix_time_ms(),
    };
    server.send_game_message(client_id, ServerToClientMessage::ChatMessage(line));
}

/// Takes the chat message of `client_id`: runs a command, or sends a line to every player.
/// Returns what a command answers its author (`answer_command` tells them), empty when it answered
/// otherwise or not yet, and `None` for a line or a command not run.
pub(super) fn chat_message(
    clients: Clients,
    client_id: ClientId,
    chat_msg: ChatMessageRequest,
    chat_conversation: &mut ChatConversation,
    world_map: &mut ServerWorldMap,
    time: &mut ServerTime,
    weather: &mut ServerWeather,
    mods: &mut Mods,
    (seed, generation, locator): (WorldSeed, &WorldGeneration, &Locator),
    access: Access,
    content_files: Option<&mut ContentFiles>,
    transfers: &mut PendingTransfers,
    rules: &mut shared::world::WorldRules,
    (rate, realm, parties): (&mut ChatRate, Option<&RealmEvents>, Option<&Parties>),
    game_folder_paths: &GameFolderPaths,
    // what the world has on, everything when the server keeps none
    features: Option<&shared::ActiveFeatures>,
) -> Option<String> {
    let Clients { server, lobby } = clients;
    let current_author = lobby.players.get(&client_id)?;
    let author = current_author.name.clone();
    let author_account = current_author.account;

    if let Some(line) = command_line(&chat_msg.content) {
        // An authenticated client always has its player in the world
        let player = world_map.players.get_mut(&client_id)?;
        let clock = time.0;
        let sky = weather.kind;
        let from = player.position.floor().as_ivec3();
        let name = line.split_whitespace().next().unwrap_or_default();
        let known = shared::commands::COMMANDS
            .iter()
            .any(|command| command.name == name)
            || mods.command_names().iter().any(|command| command == name);
        let is_operator = access
            .permissions
            .may_run(&author, author_account, access.is_owner);
        let refused = refusal(name, known, is_operator || mods.is_open_command(name));
        // what an operator's command did is told to the other operators
        let feedback = known
            && refused.is_none()
            && !OPEN_COMMANDS.contains(&name)
            && !mods.is_open_command(name)
            && !QUIET_COMMANDS.contains(&name);
        let mut overflow = Vec::new();
        // inside a Game Night, `/start` in its standings is the night's, and the next game comes
        // from it, not from Play again
        let night = parties
            .zip(author_account)
            .and_then(|(parties, account)| Some((parties, account, parties.night_stage(account)?)));
        let answer = match parse_command(line) {
            _ if line.starts_with("sign ") => {
                crate::world::home::write_sign(world_map, client_id, &line[5..])
            }
            _ if line.trim() == "start"
                && night.is_some_and(|(_, _, stage)| stage.shows_standings()) =>
            {
                if let Some((parties, account, _)) = night {
                    parties.command(client_id, account, PartyCommand::NightReady);
                }
                String::new()
            }
            _ if line.trim() == "again" && night.is_some() => {
                let text = LangText {
                    key: "game_night.no_again".to_string(),
                    args: Vec::new(),
                };
                server.send_game_message(client_id, ServerToClientMessage::ModLangChat(text));
                String::new()
            }
            // a game of the night is a single round with the rules it came with
            _ if name == "option" && night.is_some() => {
                let text = LangText {
                    key: "game_night.no_options".to_string(),
                    args: Vec::new(),
                };
                server.send_game_message(client_id, ServerToClientMessage::ModLangChat(text));
                String::new()
            }
            _ if refused.is_some() => refused.unwrap_or_default(),
            // the habitants are named as players
            Ok(Command::List) => list_players(
                lobby
                    .players
                    .values()
                    .map(|p| p.name.as_str())
                    .chain(
                        world_map
                            .bots
                            .habitants()
                            .filter_map(|(id, _)| world_map.players.get(&id))
                            .map(|p| p.name.as_str()),
                    )
                    .collect(),
            ),
            // every line but the last is sent at once, the last as the answer
            Ok(Command::Orders(action)) => {
                let day = shared::world::trade::market_day(time.0);
                let mut lines =
                    crate::world::orders::orders_command(world_map, client_id, action, day);
                let last = lines.pop().unwrap_or_default();
                for content in lines {
                    let line = FullChatMessage {
                        author: SERVER_AUTHOR.to_string(),
                        content,
                        timestamp: unix_time_ms(),
                    };
                    server.send_game_message(client_id, ServerToClientMessage::ChatMessage(line));
                }
                last
            }
            // the outcome is told once the files are read, an error to the operators alone
            Ok(Command::Reload) => match content_files {
                Some(files) => {
                    files.ask_reload();
                    String::new()
                }
                None => "This server reads no content files".to_string(),
            },
            Ok(Command::GameRule { name, value: None }) => match rules.get(&name) {
                Some(value) => format!("{name} is {value}"),
                None => format!("Unknown rule: {name}"),
            },
            Ok(Command::Packs) => {
                let all = shared::ActiveFeatures::all_default();
                let features = features.unwrap_or(&all);
                let discovered = crate::content::content_folder(game_folder_paths)
                    .map(|base| shared::content::discover_pack_manifests(&base))
                    .unwrap_or(Ok(Vec::new()));
                match discovered {
                    Ok(discovered) => {
                        let enabled = content_files
                            .as_deref()
                            .and_then(ContentFiles::enabled_packs)
                            .or(mods.enabled_packs());
                        let lines =
                            packs_answer(&discovered, enabled, features, &mods.loaded_packs());
                        send_lines(server, client_id, lines)
                    }
                    Err(err) => format!("Could not read the packs: {err}"),
                }
            }
            Ok(Command::Modules) => {
                let all = shared::ActiveFeatures::all_default();
                send_lines(server, client_id, modules_answer(features.unwrap_or(&all)))
            }
            Ok(Command::GameRule {
                name,
                value: Some(value),
            }) => {
                if rules.set(&name, value) {
                    info!("{author} set the rule {name} to {value}");
                    keep_rules_of_command(world_map, features, *rules);
                    format!("{name} set to {value}")
                } else {
                    format!("Unknown rule: {name}")
                }
            }
            Ok(Command::GameRuleChoice { name, value: None }) => match rules.get_by_name(&name) {
                Some(value) => format!("{name} is {value}"),
                None => format!("Unknown rule: {name}"),
            },
            Ok(Command::GameRuleChoice {
                name,
                value: Some(value),
            }) => match rules.set_by_name(&name, &value) {
                Ok(()) => {
                    info!("{author} set the rule {name} to {value}");
                    keep_rules_of_command(world_map, features, *rules);
                    format!("{name} set to {value}")
                }
                Err(reason) => reason,
            },
            Ok(Command::Transfer { name, address }) => {
                match lobby
                    .players
                    .iter()
                    .find(|(_, p)| same_name(&p.name, &name))
                {
                    // the hub places the players of the official network, with their tokens
                    Some((&id, player)) => match transfers.push(id, address.clone(), None) {
                        Ok(()) => format!("Sending {} to {address}", player.name),
                        Err(TransferRefused::NoToken) => {
                            "Only the hub sends players to another server of the official network"
                                .to_string()
                        }
                    },
                    None => format!("{name} is not online"),
                }
            }
            Ok(Command::Report { name, reason }) => report(
                lobby,
                (client_id, author_account),
                (name, reason),
                realm.filter(|_| access.permissions.is_network()),
                chat_conversation,
            ),
            Ok(Command::Party(command)) => match (parties, author_account) {
                (Some(parties), Some(account)) => {
                    parties.command(client_id, account, command);
                    String::new()
                }
                _ => "/party is only available on the official server".to_string(),
            },
            Ok(Command::Night(command)) => match (parties, author_account) {
                (Some(parties), Some(account)) => {
                    parties.command(client_id, account, command);
                    String::new()
                }
                _ => "/night is only available on the official server".to_string(),
            },
            Ok(Command::Profile) => match (parties, author_account) {
                (Some(parties), Some(account)) => {
                    parties.profile(client_id, account, false);
                    String::new()
                }
                _ => "/profile is only available on the official server".to_string(),
            },
            // the director runs it on its next world tick, and answers then
            Ok(Command::Disaster(order)) => {
                let on = features
                    .is_none_or(|features| features.is_enabled(shared::features::ids::DISASTERS));
                if on {
                    let feet = player.position - Vec3::Y * player.height / 2.0;
                    let facing = player.camera_transform.forward().as_vec3();
                    world_map.disasters.request(client_id, order, feet, facing);
                } else {
                    let text = LangText {
                        key: "disaster.module_off".to_string(),
                        args: Vec::new(),
                    };
                    server.send_game_message(client_id, ServerToClientMessage::ModLangChat(text));
                }
                String::new()
            }
            // the bridge opens or closes on its next world tick, and answers then
            Ok(Command::Agent(on)) => {
                world_map.agent_switches.push((client_id, on));
                String::new()
            }
            // Claude is asked on the next world tick, which answers its author then
            Ok(Command::Claude(message)) => {
                world_map.claude_messages.push((client_id, message));
                String::new()
            }
            Ok(Command::Workshop(action)) => match (parties, author_account) {
                (Some(parties), Some(account)) => {
                    parties.workshop(client_id, account, action);
                    String::new()
                }
                _ => "/workshop is only available on the official server".to_string(),
            },
            Ok(Command::Admin(admin)) if access.permissions.refuses(&admin) => {
                HOSTED_REFUSAL.to_string()
            }
            Ok(Command::Admin(admin)) => {
                let hub = match access.auth {
                    ServerAuth::Hub(trust) => Some(trust.url.as_str()),
                    ServerAuth::Offline => None,
                };
                let to_resolve = hub.and_then(|hub| {
                    let name = access.permissions.name_to_resolve(&admin)?;
                    Some((hub, name.to_string()))
                });
                match to_resolve {
                    None => run_admin(
                        server,
                        lobby,
                        (access.permissions, access.dismissals),
                        admin,
                        None,
                        (client_id, &author),
                    ),
                    Some((hub, name)) => {
                        let online = lobby
                            .players
                            .values()
                            .find(|p| same_name(&p.name, &name))
                            .and_then(|p| p.account);
                        if online.is_some() {
                            run_admin(
                                server,
                                lobby,
                                (access.permissions, access.dismissals),
                                admin,
                                online,
                                (client_id, &author),
                            )
                        } else {
                            access
                                .lookups
                                .start(hub, (client_id, &author), admin, &name);
                            format!("Looking up {name}...")
                        }
                    }
                }
            }
            // the habitants are named as players, as in /list
            Ok(Command::TeleportToPlayer(name)) => {
                let target = lobby
                    .players
                    .keys()
                    .copied()
                    .chain(world_map.bots.habitants().map(|(id, _)| id))
                    .filter_map(|id| world_map.players.get(&id))
                    .find(|target| same_name(&target.name, &name))
                    .map(|target| (target.name.clone(), target.position, target.gravity));
                match target {
                    Some((target_name, position, gravity)) => {
                        if let Some(player) = world_map.players.get_mut(&client_id) {
                            // still, so that it does not take the fall it was in with it
                            player.teleport(position, gravity);
                        }
                        format!("Teleported to {target_name}")
                    }
                    None => format!("{name} is not online"),
                }
            }
            Ok(Command::Giant { kind, size }) => {
                crate::mob::giants::summon(world_map, client_id, kind, size)
            }
            Ok(Command::KillGiant) => crate::mob::giants::fell(world_map, client_id),
            Ok(Command::Fill {
                corners,
                material,
                fill,
                shape,
                mask,
            }) => {
                crate::world_edit::fill_command(
                    world_map,
                    client_id,
                    corners,
                    material,
                    (fill, shape, mask),
                );
                String::new()
            }
            Ok(Command::World(command)) => world_commands::run(
                &mut world_commands::Place {
                    server,
                    lobby,
                    world_map,
                    rules,
                    seed: seed.0,
                    game_folder: &game_folder_paths.game_folder_path,
                    assets_folder: &game_folder_paths.assets_folder_path,
                },
                client_id,
                command,
            ),
            // to someone else, who is in the world
            Ok(Command::Give {
                item,
                count,
                to: Some(name),
            }) => {
                let receiver = lobby
                    .players
                    .iter()
                    .find(|(_, player)| same_name(&player.name, &name))
                    .map(|(id, _)| *id);
                match receiver.and_then(|id| world_map.players.get_mut(&id)) {
                    Some(player) => {
                        let mut overflow = Vec::new();
                        let given = run_command(
                            Command::Give {
                                item,
                                count,
                                to: None,
                            },
                            (time, weather, &mut world_map.difficulty),
                            player,
                            |_, _| String::new(),
                            &mut overflow,
                        );
                        for stack in overflow {
                            world_map.dropped_items.drop_from_player(stack, player);
                        }
                        format!("{given} ({})", player.name)
                    }
                    None => format!("{name} is not online"),
                }
            }
            Ok(Command::Undo) => {
                let order = shared::world::world_edit::EditOrder::Undo;
                world_map
                    .world_edit
                    .order(client_id, order, crate::world_edit::Origin::Chat);
                String::new()
            }
            Ok(Command::Redo) => {
                let order = shared::world::world_edit::EditOrder::Redo;
                world_map
                    .world_edit
                    .order(client_id, order, crate::world_edit::Origin::Chat);
                String::new()
            }
            Ok(Command::SaveMap { name, corners }) => crate::world::saved_map::save_map_command(
                world_map,
                client_id,
                &game_folder_paths.game_folder_path,
                &name,
                corners,
            ),
            Ok(Command::Vehicle(command)) => crate::vehicles::command::run(
                world_map,
                client_id,
                &game_folder_paths.game_folder_path,
                command,
            ),
            Ok(command) => run_command(
                command,
                (time, weather, &mut world_map.difficulty),
                player,
                |place, from| match place {
                    Place::Biome(key) => locator.start(client_id, (seed.0, generation), &key, from),
                    Place::Dungeon(kind) => {
                        locator.start_dungeon(client_id, (seed.0, generation), kind, from)
                    }
                    Place::Village => locator.start_village(client_id, (seed.0, generation), from),
                    Place::Wreck => locator.start_wreck(client_id, (seed.0, generation), from),
                    Place::Cave(biome) => {
                        locator.start_cave(client_id, (seed.0, generation), biome, from)
                    }
                },
                &mut overflow,
            ),
            // a place of the game's `/locate` is parsed: the others may be a mod's
            Err(error) => match line.split_whitespace().collect::<Vec<_>>()[..] {
                ["locate", place] => mods
                    .locate(place, from, world_map)
                    .map(|found| mod_place_answer(place, from, found))
                    .unwrap_or(error),
                _ => mods
                    .run_command(line, client_id, world_map)
                    .unwrap_or(error),
            },
        };
        if let Some(player) = world_map.players.get(&client_id) {
            for stack in overflow {
                world_map.dropped_items.drop_from_player(stack, player);
            }
        }
        if time.0 != clock {
            // a day that stands still stands at the time set
            if world_map.day_frozen_at.is_some() {
                world_map.day_frozen_at = Some(time.0);
            }
            // A night cut short is not lived through
            for player in world_map.players.values_mut() {
                player.progress.night = None;
            }
            for &id in lobby.players.keys() {
                server.send_game_message(id, ServerToClientMessage::TimeSet(time.0));
            }
        }
        if weather.kind != sky {
            send_to_players(
                server,
                lobby,
                ServerToClientMessage::WeatherSet(weather.kind),
            );
        }
        if answer.is_empty() {
            return Some(answer);
        }
        if feedback {
            let line = system_line("feedback", &[&author, &answer]);
            for (&id, player) in &lobby.players {
                if id != client_id && access.permissions.is_operator(&player.name, player.account) {
                    server.send_game_message(id, line.clone());
                }
            }
        }
        return Some(answer);
    }

    let refusal = if access.permissions.is_muted(author_account) {
        Some(CHAT_MUTED)
    } else if !access.is_owner && !rate.allow(&author, Instant::now()) {
        // a solo world's player bothers nobody; its friends follow the rule of any server
        Some(CHAT_TOO_FAST)
    } else {
        None
    };
    if let Some(refusal) = refusal {
        let answer = FullChatMessage {
            author: SERVER_AUTHOR.to_string(),
            content: refusal.to_string(),
            timestamp: unix_time_ms(),
        };
        server.send_game_message(client_id, ServerToClientMessage::ChatMessage(answer));
        return None;
    }
    // the winner of a Game Night wears its crown before its name
    let author = match (parties, author_account) {
        (Some(parties), Some(account)) if parties.crowned(account) => format!("{CROWN} {author}"),
        _ => author,
    };
    let Some(message) =
        record_chat_message(chat_conversation, &author, chat_msg.content, unix_time_ms())
    else {
        warn!("Rejected chat message from client {}", client_id);
        return None;
    };
    // Only authenticated clients: the others are not in the lobby yet.
    for &id in lobby.players.keys() {
        server.send_game_message(id, ServerToClientMessage::ChatMessage(message.clone()));
    }
    mods.heard(client_id, &message.content);
    None
}

/// A message of a feature module from `client_id` (`ClientToServerMessage::Feature`): routed to
/// the module on that handles it once the commands apply (`crate::modules::FeatureMessageRouter`),
/// dropped when none does.
pub(super) fn feature_message(commands: &mut Commands, client_id: ClientId, msg: FeatureMessage) {
    crate::modules::queue_feature_message(commands, client_id, msg);
}

pub(super) fn exit(
    clients: Clients,
    client_id: ClientId,
    config: &GameServerConfig,
    ev_save_request: &mut MessageWriter<SaveRequestEvent>,
    ev_app_exit: &mut MessageWriter<AppExit>,
) {
    let Clients { server, lobby } = clients;
    debug!("Received shutdown order...");

    // Save player data on exit
    ev_save_request.write(SaveRequestEvent::Player(client_id));

    // The solo player owns its server: leaving stops it. On a dedicated server, or as a friend
    // in a solo world, a player only leaves.
    if config.is_owner(client_id) {
        info!("Server is going down...");
        ev_app_exit.write(AppExit::Success);
    } else {
        server.disconnect(client_id);
        if let Some(left) = lobby.players.remove(&client_id) {
            tell_players(server, lobby, &system_line("left", &[&left.name]), &[]);
        }
        info!("Player {:?} disconnected", client_id);
    }
}

/// Queues the inputs of a message of the client `client_id` (`input_queue`): the simulation
/// takes one a tick. The copies of the inputs already taken (`INPUT_REDUNDANCY`) are dropped
/// there, without a word.
pub(super) fn player_inputs(
    client_id: ClientId,
    inputs: Vec<PlayerFrameInput>,
    queues: &mut super::input_queue::InputQueues,
) {
    queues.push(client_id, inputs);
}

pub(super) fn set_render_distance(
    client_id: ClientId,
    asked: u32,
    world_map: &mut ServerWorldMap,
    max_render_distance: u32,
) {
    world_map
        .render_distances
        .set(client_id, asked, max_render_distance);
    debug!(
        "Client {client_id} asked for a render distance of {asked}, granted {}",
        world_map.render_distances.get(client_id)
    );
}

/// Brings the player of `client_id` back to the spawn, if it is dead.
pub(super) fn respawn(client_id: ClientId, world_map: &mut ServerWorldMap) {
    if !crate::world::home::respawn(world_map, client_id) {
        debug!("Ignoring a respawn request from client {client_id}, not connected or alive");
    }
}

pub(super) fn save_world_request(
    client_id: ClientId,
    config: &GameServerConfig,
    ev_save_request: &mut MessageWriter<SaveRequestEvent>,
) {
    debug!("Save request received from client with session token");

    // Only the solo player may ask for a save: a dedicated server has no notion of admin
    // yet and relies on its autosave.
    if config.is_owner(client_id) {
        ev_save_request.write(SaveRequestEvent::World);
        ev_save_request.write(SaveRequestEvent::Player(client_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::game_mode::{DamageSource, MAX_HEALTH};
    use shared::players::{air::MAX_AIR, hunger::MAX_FOOD};
    use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

    #[test]
    fn a_report_joins_the_last_lines_of_the_chat() {
        let chat = ChatConversation {
            messages: (0..25u64)
                .map(|i| FullChatMessage {
                    author: format!("P{i}"),
                    content: format!("line {i}"),
                    timestamp: 1_000 + i,
                })
                .collect(),
        };
        let lines = report_chat(&chat);
        assert_eq!(lines.len(), rustcraft_protocol::api::REPORT_CHAT_LINES);
        assert_eq!(
            (
                lines[0].author.as_str(),
                lines[0].text.as_str(),
                lines[0].at_ms
            ),
            ("P5", "line 5", 1_005)
        );
        assert_eq!(lines.last().unwrap().text, "line 24");
        assert!(report_chat(&ChatConversation::default()).is_empty());
    }

    #[test]
    fn a_respawn_in_the_tick_of_the_death_keeps_nothing() {
        use shared::world::{ItemId, ItemStack};
        let mut world_map = world_with_a_bedroll();
        let player = world_map.players.get_mut(&1).unwrap();
        player.experience.gain(100);
        let stack = ItemStack {
            item_id: ItemId::Diamond,
            item_type: ItemId::Diamond.get_default_type(),
            nb: 3,
        };
        player.inventory.inner.insert(0, stack);
        respawn(1, &mut world_map);
        let player = &world_map.players[&1];
        assert!(!player.is_dead() && player.inventory.inner.is_empty());
        assert_eq!(player.experience.total(), 0);
        assert_eq!(world_map.dropped_items.to_saved().len(), 2);
    }

    /// A world whose spawn is at (0, 10, 0), with a bedroll at (20, 1, 0) for the player
    /// "sleeper", who died there starving, out of air and burning.
    #[test]
    fn friends_in_a_solo_world_have_the_rights_of_any_server() {
        let host = shared::SoloHost::new(1);
        let mut config = GameServerConfig {
            world_name: "w".into(),
            is_solo: true,
            solo_host: Some(host.clone()),
            saves: None,
            max_render_distance: 32,
            max_players: shared::MAX_PLAYERS,
            new_world: Default::default(),
            auth: Default::default(),
            content: Default::default(),
            mods: Default::default(),
        };
        assert!(config.is_owner(1));
        assert!(!config.is_owner(2));
        assert!(config.admits(1));
        assert!(!config.admits(2), "closed to friends");
        host.set_open(true);
        assert!(config.admits(2));
        assert!(!config.is_owner(2), "a friend is no operator");
        assert_eq!(config.max_render_distance_of(1), 32);
        assert_eq!(
            config.max_render_distance_of(2),
            shared::FRIEND_RENDER_DISTANCE
        );
        // a solo server that does not know its player, as in the tests: everyone is
        config.solo_host = None;
        assert!(config.is_owner(2) && config.admits(2));
        assert_eq!(config.max_render_distance_of(2), 32);
        // a dedicated server: no one
        config.is_solo = false;
        config.solo_host = Some(shared::SoloHost::new(1));
        assert!(!config.is_owner(1) && config.admits(2));
        assert_eq!(config.max_render_distance_of(2), 32);
    }

    fn world_with_a_bedroll() -> ServerWorldMap {
        let bedroll = IVec3::new(20, 1, 0);
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(0, 0, -16), IVec3::new(31, 15, 15));
        chunks.set_block(
            bedroll,
            BlockData::new(BlockId::Bedroll, BlockDirection::Front),
        );
        let mut world_map = ServerWorldMap {
            chunks,
            spawn: Vec3::new(0.5, 10.0, 0.5),
            ..Default::default()
        };
        world_map.places.bedrolls.insert("sleeper".into(), bedroll);
        let mut player = Player::new(1, "sleeper".into(), Vec3::new(5.0, 2.0, 5.0), default());
        player.food = 0;
        player.air = 0;
        player.burning_ticks = 50;
        player.hurt(100, DamageSource::Starvation);
        world_map.players.insert(1, player);
        world_map
    }

    #[test]
    fn a_dead_player_respawns_on_its_bedroll_fed_breathing_and_put_out() {
        let mut world_map = world_with_a_bedroll();
        respawn(1, &mut world_map);
        let player = &world_map.players[&1];
        assert!(!player.is_dead());
        assert_eq!(player.health, MAX_HEALTH);
        assert_eq!(player.food, MAX_FOOD);
        assert_eq!(player.air, MAX_AIR);
        assert!(!player.is_burning());
        assert_eq!(player.death_cause, None);
        let on_bedroll = Vec3::new(20.5, 1.5875 + player.height / 2.0, 0.5);
        assert!(
            player.position.distance(on_bedroll) < 1e-5,
            "{}",
            player.position
        );
    }

    #[test]
    fn without_its_bedroll_a_dead_player_respawns_at_the_spawn() {
        let mut world_map = world_with_a_bedroll();
        world_map.chunks.remove_block(IVec3::new(20, 1, 0));
        respawn(1, &mut world_map);
        assert_eq!(world_map.players[&1].position, world_map.spawn);
    }
}
