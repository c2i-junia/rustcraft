//! The groups of the official network, on one of its servers (a lobby or a game instance). The
//! hub keeps the groups (`hub/src/network/parties.rs`); this server tells it, every
//! `POLL_EVERY` from a thread of its own, the accounts connected here, and hands each player
//! what the hub answers: the lines of what happened to its group (`ModLangChat`, an invite over
//! the hotbar too), the transfer to the instance its leader took the group to, and, in a lobby,
//! the panel of its group (`ServerToClientMessage::Party`), sent when it changed. A game takes
//! the panel away: it stays out of the way of the round.
//!
//! The Game Night of a group (`/night`, `hub/src/network/nights.rs`) comes with the rest: each
//! member, on a lobby or a game, is sent it (`ServerToClientMessage::GameNight`) when it
//! changed, and each second while its standings show, their countdown kept here between two
//! answers of the hub. Inside a night, `/start` in the standings goes to the hub, and Play again
//! is refused: the next game comes from the night. The crown of the winner of a night shows
//! before its name in the chat and in the panel of its group.
//!
//! The levels of the players connected come with the groups: every player is sent them
//! (`ServerToClientMessage::PlayerLevels`) when they changed, for their names to show them.
//! `/profile` asks the hub for the profile of its player, which its client shows
//! (`ServerToClientMessage::Profile`). What the players wear of the Workshop comes the same way
//! (`ServerToClientMessage::PlayerLooks`), and `/workshop` does what its player asks of it on the
//! hub, whose answer opens its screen (`ServerToClientMessage::Workshop`); a mod opens one of these
//! screens for a player (`Mods::screen_asks`, the hosts of the lobby).
//!
//! `/party` (`Command::Party`) goes to the hub from a thread too, and its lines come back here.
//! A player whose portal the hub refused because its group's leader alone chooses the game is
//! told so in its language (`Mods::party_refusals`). A mod starts a Game Night for a player as
//! its `/night` (`Mods::night_asks`, the lectern of the lobby). The texts are keys of `assets/lang/*.ron`
//! (`party.*`), which the clients translate.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use rustcraft_protocol::api::{
    HallView, NetworkProfile, NightStage, NightView, PartyCommand, PartyPlace, PartyPlayer,
    PartyPresenceResponse, PartyText, WorkshopAction, WorkshopView, NIGHT_GAMES,
};
use rustcraft_protocol::netcode::decode_token;
use shared::messages::{
    FigureView, GameNightOption, GameNightRow, GameNightStage, GameNightView, LangText, LooksView,
    PartyPanelMember, PartyPanelPlace, PartyPanelView, PlayerId, ProfileView,
    ServerToClientMessage,
};
use uuid::Uuid;

use super::extensions::SendGameMessageExtension;
use super::progression::{figures, looks_view, profile_view, workshop_view};
use super::transfer::PendingTransfers;
use crate::hub::{
    network_hall, network_profile, network_workshop, party_command, party_presence, RealmLink,
};
use crate::init::ServerLobby;
use crate::mods::{HallPlinth, Mods};

/// The glyph of the crown of a Game Night, before the name of its winner in the chat (the accents
/// font of the client draws it).
pub const CROWN: &str = "\u{265B}";
/// How often the server tells the hub who is connected, and learns what they must.
pub const POLL_EVERY: Duration = Duration::from_secs(2);
/// How often the lobby asks the hub for the Hall of Records, while it shows one.
const HALL_EVERY: Duration = Duration::from_secs(60);
/// The longest name the panel shows, and the most members and invites.
const NAME_CHARS: usize = 40;
const PANEL_MEMBERS: usize = 8;
const PANEL_INVITES: usize = 4;

/// What the threads send back.
enum Event {
    Presence(PartyPresenceResponse),
    /// The lines of the `/party` of a player, or why the hub could not be asked.
    Answer(ClientId, Result<Vec<PartyText>, String>),
    /// The profile a player asked for with `/profile`, or from the Hall for its Carnet des
    /// rivalités (`true`), or why the hub could not be asked.
    Profile(ClientId, bool, Result<NetworkProfile, String>),
    /// The Hall of Records, or why the hub could not be asked.
    Hall(Result<HallView, String>),
    /// The Workshop as the player of the account asked it, or why the hub could not be asked.
    Workshop(ClientId, Uuid, Result<WorkshopView, String>),
}

/// The groups of the players of a server of the official network.
#[derive(Resource)]
pub struct Parties {
    link: RealmLink,
    /// Whether this server is a lobby, whose players see the panel of their group.
    lobby: bool,
    /// The accounts connected, which the thread tells the hub: it ends once they are dropped.
    connected: Arc<Mutex<Vec<Uuid>>>,
    events: Mutex<Receiver<Event>>,
    event: Mutex<Sender<Event>>,
    /// What the hub last said of each player in a group or invited to one, by account.
    known: HashMap<Uuid, PartyPlayer>,
    /// The panel each player was last sent; none sent to one never in a group.
    panels: HashMap<ClientId, Option<PartyPanelView>>,
    /// When the stage of the night of each player in one ends, as the hub last said.
    deadlines: HashMap<Uuid, Instant>,
    /// The night each player was last sent; none sent to one never in a night.
    nights: HashMap<ClientId, Option<GameNightView>>,
    /// The Braise level of each account connected, as the hub last said.
    levels: HashMap<Uuid, u32>,
    /// The levels the clients were last sent (`ServerToClientMessage::PlayerLevels`).
    sent_levels: Vec<(PlayerId, u32)>,
    /// What each account connected wears, as the hub last said, or its Workshop since.
    looks: HashMap<Uuid, LooksView>,
    /// The looks the clients were last sent (`ServerToClientMessage::PlayerLooks`).
    sent_looks: Vec<(PlayerId, LooksView)>,
    /// The plinths of the Hall of Records the lobby set, the Hall the hub last told, when it
    /// was asked last, and the statues the clients were last sent.
    plinths: Vec<HallPlinth>,
    hall: HallView,
    hall_asked: Option<Instant>,
    sent_figures: Vec<FigureView>,
}

impl Parties {
    /// The groups of the server of the network `link`, a lobby when `lobby`, which asks the hub
    /// every `every`.
    pub fn new(link: RealmLink, lobby: bool, every: Duration) -> Self {
        let (event, events) = channel();
        let connected = Arc::new(Mutex::new(Vec::new()));
        let watched = Arc::downgrade(&connected);
        let (sender, polled) = (event.clone(), link.clone());
        std::thread::Builder::new()
            .name("parties".to_string())
            .spawn(move || poll(&polled, &watched, &sender, every))
            .expect("a thread for the groups");
        Self {
            link,
            lobby,
            connected,
            events: Mutex::new(events),
            event: Mutex::new(event),
            known: HashMap::new(),
            panels: HashMap::new(),
            deadlines: HashMap::new(),
            nights: HashMap::new(),
            levels: HashMap::new(),
            sent_levels: Vec::new(),
            looks: HashMap::new(),
            sent_looks: Vec::new(),
            plinths: Vec::new(),
            hall: HallView::default(),
            hall_asked: None,
            sent_figures: Vec::new(),
        }
    }

    /// The stage of the Game Night of the player of `account`, when its group plays one.
    pub fn night_stage(&self, account: Uuid) -> Option<NightStage> {
        let player = self.known.get(&account)?;
        player.night.as_ref().map(|night| night.stage)
    }

    /// Whether the player of `account` wears the crown of a Game Night.
    pub fn crowned(&self, account: Uuid) -> bool {
        self.known.get(&account).is_some_and(|player| player.crown)
    }

    /// Asks the hub for the profile of the player of `client`, of `account`, from a thread of
    /// its own: its screen opens on a later tick (`/profile`), on its Carnet des rivalités when
    /// `rivals`.
    pub fn profile(&self, client: ClientId, account: Uuid, rivals: bool) {
        let link = self.link.clone();
        let event = self
            .event
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        std::thread::spawn(move || {
            let profile = network_profile(&link, account);
            let _ = event.send(Event::Profile(client, rivals, profile));
        });
    }

    /// Asks the hub for the Hall of Records, from a thread of its own.
    fn ask_hall(&mut self) {
        self.hall_asked = Some(Instant::now());
        let link = self.link.clone();
        let event = self
            .event
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        std::thread::spawn(move || {
            let _ = event.send(Event::Hall(network_hall(&link)));
        });
    }

    /// Does what the player of `client`, of `account`, asks of the Workshop on the hub, from a
    /// thread of its own: its screen opens on a later tick (`/workshop`).
    pub fn workshop(&self, client: ClientId, account: Uuid, action: WorkshopAction) {
        let link = self.link.clone();
        let event = self
            .event
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        std::thread::spawn(move || {
            let workshop = network_workshop(&link, account, action);
            let _ = event.send(Event::Workshop(client, account, workshop));
        });
    }

    /// Runs the `/party` of the player of `client`, of `account`, on the hub, from a thread of
    /// its own: the player is told the answer on a later tick.
    pub fn command(&self, client: ClientId, account: Uuid, command: PartyCommand) {
        let link = self.link.clone();
        let event = self
            .event
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        std::thread::spawn(move || {
            let lines = party_command(&link, account, command);
            let _ = event.send(Event::Answer(client, lines));
        });
    }
}

/// Tells the hub who is connected every `every`, until the server drops the list.
fn poll(
    link: &RealmLink,
    connected: &Weak<Mutex<Vec<Uuid>>>,
    event: &Sender<Event>,
    every: Duration,
) {
    let mut failing = false;
    loop {
        std::thread::sleep(every);
        let Some(connected) = connected.upgrade() else {
            return;
        };
        let accounts = connected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        drop(connected);
        match party_presence(link, accounts) {
            Ok(answer) => {
                failing = false;
                if event.send(Event::Presence(answer)).is_err() {
                    return;
                }
            }
            // said once, until it works again
            Err(err) if !failing => {
                failing = true;
                warn!("Could not tell the hub who is connected, for the groups: {err}");
            }
            Err(_) => {}
        }
    }
}

fn lang(text: PartyText) -> LangText {
    LangText {
        key: text.key,
        args: text.args,
    }
}

fn cut(name: &str) -> String {
    name.chars().take(NAME_CHARS).collect()
}

/// The panel of `player`, of `account`: none when it is in no group and invited to none.
pub fn panel(player: &PartyPlayer, account: Uuid) -> Option<PartyPanelView> {
    let members: Vec<PartyPanelMember> = player
        .party
        .iter()
        .flat_map(|party| &party.members)
        .take(PANEL_MEMBERS)
        .map(|member| PartyPanelMember {
            name: cut(&member.name),
            leader: member.leader,
            you: member.account == account,
            place: match member.place {
                PartyPlace::Lobby => PartyPanelPlace::Lobby,
                PartyPlace::Game => PartyPanelPlace::Game,
                PartyPlace::Offline => PartyPanelPlace::Offline,
            },
            crown: member.crown,
            level: member.level,
        })
        .collect();
    // the latest invites, the latest last
    let skip = player.invited_by.len().saturating_sub(PANEL_INVITES);
    let invited_by: Vec<String> = player.invited_by[skip..]
        .iter()
        .map(|name| cut(name))
        .collect();
    (!members.is_empty() || !invited_by.is_empty()).then_some(PartyPanelView {
        members,
        invited_by,
    })
}

/// The night `night` as the player of `account` sees it, `seconds` before its stage ends.
pub fn night_view(night: &NightView, account: Uuid, seconds: u32) -> GameNightView {
    let key = |game: &str| format!("{game}.name");
    GameNightView {
        stage: match night.stage {
            NightStage::Moving | NightStage::Playing => GameNightStage::Playing,
            NightStage::Results => GameNightStage::Results,
            NightStage::Vote => GameNightStage::Vote,
            NightStage::Finale => GameNightStage::Finale,
            NightStage::Podium => GameNightStage::Podium,
        },
        game: night.game,
        games: NIGHT_GAMES,
        multiplier: night.multiplier,
        rows: night
            .standings
            .iter()
            .take(PANEL_MEMBERS)
            .map(|score| GameNightRow {
                name: cut(&score.name),
                points: score.points,
                gained: score.gained,
                color: score.color,
                you: score.account == account,
            })
            .collect(),
        options: night
            .options
            .iter()
            .map(|option| GameNightOption {
                game: key(&option.game),
                votes: option.votes,
            })
            .collect(),
        vote: night.vote,
        ready: night.ready,
        players: night.players,
        seconds,
        finale: night.finale.as_deref().map(key).unwrap_or_default(),
        finalists: night.finalists.iter().map(|name| cut(name)).collect(),
        winner: night.winner.as_deref().map(cut),
    }
}

/// The group of each account the hub named in one, as a key the same for all its members:
/// the least account among them, which stays while it stays in the group (its leader may
/// change). The mods read it (`players.party`) to put a group in one team.
pub fn party_keys(answer: &PartyPresenceResponse) -> HashMap<Uuid, Uuid> {
    answer
        .players
        .iter()
        .filter_map(|player| {
            let party = player.party.as_ref()?;
            let key = party.members.iter().map(|member| member.account).min()?;
            Some((player.account, key))
        })
        .collect()
}

/// Hands the players what the hub said of their groups, tells it who is connected now, and
/// sends the panels that changed. Runs once the mods sent what they had to, before the
/// transfers of the tick are sent.
pub fn party_system(
    mut parties: ResMut<Parties>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
    mut transfers: ResMut<PendingTransfers>,
    mut mods: ResMut<Mods>,
    mut world_map: Option<ResMut<crate::world::data::ServerWorldMap>>,
) {
    let parties = &mut *parties;
    // the habitants show their level and title as accounts do (`bots::spawn_habitant`)
    let habitants: Vec<(PlayerId, crate::bots::HabitantLook)> = world_map
        .as_deref()
        .map(|world_map| {
            world_map
                .bots
                .habitants()
                .map(|(id, look)| (id, look.clone()))
                .collect()
        })
        .unwrap_or_default();
    // the panels are weighed again only when the players or their groups may have changed
    let mut changed = lobby.is_changed();
    let clients: HashMap<Uuid, ClientId> = lobby
        .players
        .iter()
        .filter_map(|(&client, player)| Some((player.account?, client)))
        .collect();
    {
        let mut connected = parties
            .connected
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if connected.len() != clients.len()
            || connected
                .iter()
                .any(|account| !clients.contains_key(account))
        {
            *connected = clients.keys().copied().collect();
        }
    }
    let tell = |server: &mut RenetServer, client: ClientId, message: ServerToClientMessage| {
        server.send_game_message(client, message);
    };

    for client in std::mem::take(&mut mods.party_refusals) {
        if lobby.players.contains_key(&client) {
            let text = PartyText::new("party.queue.not_leader", &[]);
            tell(
                &mut server,
                client,
                ServerToClientMessage::ModLangActionBar(lang(text.clone())),
            );
            tell(
                &mut server,
                client,
                ServerToClientMessage::ModLangChat(lang(text)),
            );
        }
    }

    // the Game Nights the mods asked for, as their players' `/night`
    for client in std::mem::take(&mut mods.night_asks) {
        if let Some(account) = lobby.players.get(&client).and_then(|player| player.account) {
            parties.command(client, account, PartyCommand::Night);
        }
    }

    // the screens the mods opened, as their players' commands
    for (client, screen) in std::mem::take(&mut mods.screen_asks) {
        let Some(account) = lobby.players.get(&client).and_then(|player| player.account) else {
            continue;
        };
        match screen.as_str() {
            "profile" => parties.profile(client, account, false),
            "rivals" => parties.profile(client, account, true),
            "workshop" => parties.workshop(client, account, WorkshopAction::View),
            _ => {}
        }
    }

    // the Hall of Records the lobby set, asked for at once and every minute after
    if let Some(plinths) = mods.hall.take() {
        parties.plinths = plinths;
        parties.hall_asked = None;
    }
    let due = parties
        .hall_asked
        .is_none_or(|asked| asked.elapsed() >= HALL_EVERY);
    if !parties.plinths.is_empty() && due {
        parties.ask_hall();
    }

    let events: Vec<Event> = parties
        .events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .try_iter()
        .collect();
    for event in events {
        match event {
            // a player who left is told nothing
            Event::Answer(client, _) if !lobby.players.contains_key(&client) => {}
            Event::Answer(client, Ok(lines)) => {
                for line in lines {
                    tell(
                        &mut server,
                        client,
                        ServerToClientMessage::ModLangChat(lang(line)),
                    );
                }
            }
            Event::Answer(client, Err(err)) => {
                warn!("Could not run a /party on the hub: {err}");
                let text = PartyText::new("party.unavailable", &[]);
                tell(
                    &mut server,
                    client,
                    ServerToClientMessage::ModLangChat(lang(text)),
                );
            }
            Event::Profile(client, _, _) if !lobby.players.contains_key(&client) => {}
            Event::Profile(client, rivals, Ok(profile)) => {
                let name = &lobby.players[&client].name;
                let view = ProfileView {
                    open_rivals: rivals,
                    ..profile_view(name, &profile)
                };
                tell(&mut server, client, ServerToClientMessage::Profile(view));
            }
            Event::Profile(client, _, Err(err)) => {
                warn!("Could not ask the hub for a profile: {err}");
                let text = PartyText::new("profile.unavailable", &[]);
                tell(
                    &mut server,
                    client,
                    ServerToClientMessage::ModLangChat(lang(text)),
                );
            }
            Event::Workshop(client, _, _) if !lobby.players.contains_key(&client) => {}
            Event::Workshop(client, account, Ok(workshop)) => {
                // worn at once, before the hub says it with the presence
                let looks = looks_view(&workshop.looks);
                if workshop.looks.is_empty() {
                    parties.looks.remove(&account);
                } else {
                    parties.looks.insert(account, looks);
                }
                if let Some(refused) = &workshop.refused {
                    let text = PartyText::new(refused, &[]);
                    tell(
                        &mut server,
                        client,
                        ServerToClientMessage::ModLangChat(lang(text)),
                    );
                }
                let view = workshop_view(&workshop);
                tell(&mut server, client, ServerToClientMessage::Workshop(view));
            }
            Event::Workshop(client, _, Err(err)) => {
                warn!("Could not ask the hub for the Workshop: {err}");
                let text = PartyText::new("workshop.unavailable", &[]);
                tell(
                    &mut server,
                    client,
                    ServerToClientMessage::ModLangChat(lang(text)),
                );
            }
            Event::Hall(Ok(hall)) => parties.hall = hall,
            Event::Hall(Err(err)) => warn!("Could not ask the hub for the Hall of Records: {err}"),
            Event::Presence(answer) => {
                changed = true;
                // those the hub did not name are in no group and invited to none
                parties.known.clear();
                parties.deadlines.clear();
                if let Some(world_map) = world_map.as_deref_mut() {
                    world_map.parties = party_keys(&answer).into_iter().collect();
                }
                for player in answer.players {
                    let Some(&client) = clients.get(&player.account) else {
                        continue;
                    };
                    for notice in &player.notices {
                        let chat = lang(notice.chat.clone());
                        tell(
                            &mut server,
                            client,
                            ServerToClientMessage::ModLangChat(chat),
                        );
                        if let Some(text) = notice.action_bar.clone() {
                            let bar = ServerToClientMessage::ModLangActionBar(lang(text));
                            tell(&mut server, client, bar);
                        }
                    }
                    if let Some(address) = &player.transfer {
                        follow(&mut transfers, client, address);
                    }
                    if let Some(night) = &player.night {
                        let left = Duration::from_secs(u64::from(night.seconds));
                        parties
                            .deadlines
                            .insert(player.account, Instant::now() + left);
                    }
                    parties.known.insert(player.account, player);
                }
                parties.levels = answer
                    .levels
                    .iter()
                    .map(|level| (level.account, level.level))
                    .collect();
                parties.looks = answer
                    .looks
                    .iter()
                    .map(|worn| (worn.account, looks_view(&worn.looks)))
                    .collect();
            }
        }
    }

    send_nights(parties, &clients, &mut server);
    send_levels(
        parties,
        &clients,
        &habitants,
        &mut server,
        lobby.is_changed(),
    );
    send_looks(
        parties,
        &clients,
        &habitants,
        &mut server,
        lobby.is_changed(),
    );
    send_figures(parties, &clients, &mut server, lobby.is_changed());
    if !changed {
        return;
    }
    parties
        .panels
        .retain(|client, _| lobby.players.contains_key(client));
    for (&account, &client) in &clients {
        let wanted = match parties.known.get(&account) {
            Some(player) if parties.lobby => panel(player, account),
            _ => None,
        };
        let last = parties.panels.get(&client);
        // none is sent to a player never shown one
        if last.map_or(wanted.is_none(), |last| *last == wanted) {
            continue;
        }
        parties.panels.insert(client, wanted.clone());
        tell(&mut server, client, ServerToClientMessage::Party(wanted));
    }
}

/// Sends every player the levels of those connected and of the `habitants` when they changed,
/// or when `joined` (a player came, who knows none yet).
fn send_levels(
    parties: &mut Parties,
    clients: &HashMap<Uuid, ClientId>,
    habitants: &[(PlayerId, crate::bots::HabitantLook)],
    server: &mut RenetServer,
    joined: bool,
) {
    let mut levels: Vec<(PlayerId, u32)> = clients
        .iter()
        .filter_map(|(account, &client)| Some((client, *parties.levels.get(account)?)))
        .chain(habitants.iter().map(|(id, look)| (*id, look.level)))
        .collect();
    levels.sort_unstable();
    if levels == parties.sent_levels && !joined {
        return;
    }
    for &client in clients.values() {
        server.send_game_message(client, ServerToClientMessage::PlayerLevels(levels.clone()));
    }
    parties.sent_levels = levels;
}

/// Sends every player what those connected wear, and the titles of the `habitants`, when it
/// changed, or when `joined` (a player came, who knows none of it yet).
fn send_looks(
    parties: &mut Parties,
    clients: &HashMap<Uuid, ClientId>,
    habitants: &[(PlayerId, crate::bots::HabitantLook)],
    server: &mut RenetServer,
    joined: bool,
) {
    let mut looks: Vec<(PlayerId, LooksView)> = clients
        .iter()
        .filter_map(|(account, &client)| Some((client, parties.looks.get(account)?.clone())))
        .chain(habitants.iter().filter_map(|(id, look)| {
            let title = look.title.clone()?;
            Some((
                *id,
                LooksView {
                    title: Some(title),
                    ..Default::default()
                },
            ))
        }))
        .collect();
    looks.sort_unstable_by_key(|(client, _)| *client);
    if looks == parties.sent_looks && !joined {
        return;
    }
    for &client in clients.values() {
        server.send_game_message(client, ServerToClientMessage::PlayerLooks(looks.clone()));
    }
    parties.sent_looks = looks;
}

/// Sends every player the statues of the Hall of Records when they changed, or when `joined` (a
/// player came, who sees none yet).
fn send_figures(
    parties: &mut Parties,
    clients: &HashMap<Uuid, ClientId>,
    server: &mut RenetServer,
    joined: bool,
) {
    let figures = figures(&parties.plinths, &parties.hall);
    // a player who came sees none yet, and needs none when there are none
    if figures == parties.sent_figures && (!joined || figures.is_empty()) {
        return;
    }
    for &client in clients.values() {
        server.send_game_message(client, ServerToClientMessage::Figures(figures.clone()));
    }
    parties.sent_figures = figures;
}

/// Sends each player its night when it changed: its countdown each second.
fn send_nights(parties: &mut Parties, clients: &HashMap<Uuid, ClientId>, server: &mut RenetServer) {
    parties
        .nights
        .retain(|client, _| clients.values().any(|known| known == client));
    let now = Instant::now();
    for (&account, &client) in clients {
        let wanted = parties
            .known
            .get(&account)
            .and_then(|player| player.night.as_ref())
            .map(|night| {
                let seconds = parties.deadlines.get(&account).map_or(0, |deadline| {
                    deadline.saturating_duration_since(now).as_secs_f32().ceil() as u32
                });
                night_view(night, account, seconds)
            });
        let last = parties.nights.get(&client);
        if last.map_or(wanted.is_none(), |last| *last == wanted) {
            continue;
        }
        parties.nights.insert(client, wanted.clone());
        server.send_game_message(client, ServerToClientMessage::GameNight(wanted));
    }
}

/// Sends the player of `client` where its leader took the group, with the hub's connect token.
fn follow(
    transfers: &mut PendingTransfers,
    client: ClientId,
    address: &rustcraft_protocol::api::RealmAddress,
) {
    let token = match address.connect_token.as_deref() {
        None => None,
        Some(text) => match decode_token(text) {
            Some(token) => Some(token),
            None => {
                warn!("The hub's connect token for client {client} is not readable");
                return;
            }
        },
    };
    let host = if address.host.contains(':') && !address.host.starts_with('[') {
        format!("[{}]", address.host)
    } else {
        address.host.clone()
    };
    if transfers
        .push(client, format!("{host}:{}", address.port), token)
        .is_err()
    {
        warn!("The hub gave no connect token for client {client} to follow its group");
    }
}

#[cfg(test)]
mod tests {
    use rustcraft_protocol::api::{PartyMember, PartyView};

    use super::*;

    fn member(n: u128, name: &str, leader: bool, place: PartyPlace) -> PartyMember {
        PartyMember {
            account: Uuid::from_u128(n),
            name: name.to_string(),
            leader,
            place,
            crown: n == 1,
            level: 1,
        }
    }

    #[test]
    fn the_members_of_a_group_share_its_key_and_no_other_group_has_it() {
        let alone = PartyPlayer {
            account: Uuid::from_u128(9),
            party: None,
            invited_by: vec![],
            notices: vec![],
            transfer: None,
            night: None,
            crown: false,
        };
        let group = |members: &[u128]| PartyView {
            members: members
                .iter()
                .enumerate()
                .map(|(i, &n)| member(n, &format!("P{n}"), i == 0, PartyPlace::Game))
                .collect(),
        };
        // the leader is not the least account: the key must not depend on who leads
        let (first, second) = (group(&[3, 1]), group(&[4, 5]));
        let in_group = |account: u128, party: &PartyView| PartyPlayer {
            account: Uuid::from_u128(account),
            party: Some(party.clone()),
            ..alone.clone()
        };
        let answer = PartyPresenceResponse {
            players: vec![
                in_group(3, &first),
                in_group(1, &first),
                in_group(4, &second),
                in_group(5, &second),
                alone.clone(),
            ],
            ..Default::default()
        };
        let keys = party_keys(&answer);
        let key = |n: u128| keys.get(&Uuid::from_u128(n)).copied();
        assert!(key(3).is_some());
        assert_eq!(key(3), key(1), "one group, one key");
        assert_eq!(key(4), key(5));
        assert_ne!(key(1), key(4), "two groups, two keys");
        assert_eq!(key(9), None, "a player in no group has none");
        // a new leader keeps the key of the group
        let led_again = group(&[1, 3]);
        let again = PartyPresenceResponse {
            players: vec![in_group(3, &led_again)],
            ..Default::default()
        };
        assert_eq!(party_keys(&again).get(&Uuid::from_u128(3)).copied(), key(3));
    }

    #[test]
    fn the_panel_shows_the_group_and_the_invites_and_nothing_without_them() {
        let alone = PartyPlayer {
            account: Uuid::from_u128(2),
            party: None,
            invited_by: vec![],
            notices: vec![],
            transfer: None,
            night: None,
            crown: false,
        };
        assert_eq!(panel(&alone, Uuid::from_u128(2)), None);
        let invited = PartyPlayer {
            invited_by: (1..=6).map(|n| format!("P{n}")).collect(),
            ..alone.clone()
        };
        assert_eq!(
            panel(&invited, Uuid::from_u128(2)).unwrap().invited_by,
            ["P3", "P4", "P5", "P6"],
            "the latest four"
        );
        let grouped = PartyPlayer {
            party: Some(PartyView {
                members: vec![
                    member(1, "Alex", true, PartyPlace::Game),
                    member(2, &"B".repeat(50), false, PartyPlace::Lobby),
                    member(3, "Casey", false, PartyPlace::Offline),
                ],
            }),
            ..alone
        };
        let view = panel(&grouped, Uuid::from_u128(2)).unwrap();
        assert_eq!(
            view.members,
            [
                PartyPanelMember {
                    name: "Alex".to_string(),
                    leader: true,
                    you: false,
                    place: PartyPanelPlace::Game,
                    crown: true,
                    level: 1,
                },
                PartyPanelMember {
                    name: "B".repeat(40),
                    leader: false,
                    you: true,
                    place: PartyPanelPlace::Lobby,
                    crown: false,
                    level: 1,
                },
                PartyPanelMember {
                    name: "Casey".to_string(),
                    leader: false,
                    you: false,
                    place: PartyPanelPlace::Offline,
                    crown: false,
                    level: 1,
                },
            ]
        );
    }

    #[test]
    fn a_night_shows_its_standings_in_colour_and_its_games_as_keys() {
        use rustcraft_protocol::api::{NightOption, NightScore};
        let score = |n: u128, name: &str, points, color| NightScore {
            account: Uuid::from_u128(n),
            name: name.to_string(),
            points,
            gained: 50,
            color,
        };
        let night = NightView {
            stage: NightStage::Vote,
            game: 2,
            current: None,
            multiplier: 150,
            standings: vec![
                score(2, "Blair", 250, 0x5FE1FF),
                score(1, "Alex", 200, 0xFF6A1A),
            ],
            options: vec![NightOption {
                game: "wall".to_string(),
                votes: 1,
            }],
            vote: Some(1),
            ready: false,
            players: 2,
            seconds: 25,
            finale: None,
            finalists: vec![],
            winner: None,
        };
        let view = night_view(&night, Uuid::from_u128(1), 24);
        assert_eq!(view.stage, GameNightStage::Vote);
        assert_eq!((view.game, view.games, view.multiplier), (2, 5, 150));
        assert_eq!(view.seconds, 24);
        assert_eq!(
            view.rows,
            [
                GameNightRow {
                    name: "Blair".to_string(),
                    points: 250,
                    gained: 50,
                    color: 0x5FE1FF,
                    you: false,
                },
                GameNightRow {
                    name: "Alex".to_string(),
                    points: 200,
                    gained: 50,
                    color: 0xFF6A1A,
                    you: true,
                },
            ]
        );
        assert_eq!(view.options[0].game, "wall.name");
        assert_eq!(view.finale, "");
        // the group on its way to a game shows as playing it
        let moving = NightView {
            stage: NightStage::Moving,
            ..night
        };
        assert_eq!(
            night_view(&moving, Uuid::from_u128(1), 0).stage,
            GameNightStage::Playing
        );
    }
}
