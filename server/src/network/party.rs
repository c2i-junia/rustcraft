//! The groups of the official network, on one of its servers (a lobby or a game instance). The
//! hub keeps the groups (`hub/src/network/parties.rs`); this server tells it, every
//! `POLL_EVERY` from a thread of its own, the accounts connected here, and hands each player
//! what the hub answers: the lines of what happened to its group (`ModLangChat`, an invite over
//! the hotbar too), the transfer to the instance its leader took the group to, and, in a lobby,
//! the panel of its group (`ServerToClientMessage::Party`), sent when it changed. A game takes
//! the panel away: it stays out of the way of the round.
//!
//! `/party` (`Command::Party`) goes to the hub from a thread too, and its lines come back here.
//! A player whose portal the hub refused because its group's leader alone chooses the game is
//! told so in its language (`Mods::party_refusals`). The texts are keys of `data/lang/*.ron`
//! (`party.*`), which the clients translate.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use rustcraft_protocol::api::{
    PartyCommand, PartyPlace, PartyPlayer, PartyPresenceResponse, PartyText,
};
use rustcraft_protocol::netcode::decode_token;
use shared::messages::{
    LangText, PartyPanelMember, PartyPanelPlace, PartyPanelView, ServerToClientMessage,
};
use uuid::Uuid;

use super::extensions::SendGameMessageExtension;
use super::transfer::PendingTransfers;
use crate::hub::{party_command, party_presence, RealmLink};
use crate::init::ServerLobby;
use crate::mods::Mods;

/// How often the server tells the hub who is connected, and learns what they must.
pub const POLL_EVERY: Duration = Duration::from_secs(2);
/// The longest name the panel shows, and the most members and invites.
const NAME_CHARS: usize = 40;
const PANEL_MEMBERS: usize = 8;
const PANEL_INVITES: usize = 4;

/// What the threads send back.
enum Event {
    Presence(PartyPresenceResponse),
    /// The lines of the `/party` of a player, or why the hub could not be asked.
    Answer(ClientId, Result<Vec<PartyText>, String>),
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
        }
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

/// Hands the players what the hub said of their groups, tells it who is connected now, and
/// sends the panels that changed. Runs once the mods sent what they had to, before the
/// transfers of the tick are sent.
pub fn party_system(
    mut parties: ResMut<Parties>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
    mut transfers: ResMut<PendingTransfers>,
    mut mods: ResMut<Mods>,
) {
    let parties = &mut *parties;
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
            Event::Presence(answer) => {
                changed = true;
                // those the hub did not name are in no group and invited to none
                parties.known.clear();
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
                    parties.known.insert(player.account, player);
                }
            }
        }
    }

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
        }
    }

    #[test]
    fn the_panel_shows_the_group_and_the_invites_and_nothing_without_them() {
        let alone = PartyPlayer {
            account: Uuid::from_u128(2),
            party: None,
            invited_by: vec![],
            notices: vec![],
            transfer: None,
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
                },
                PartyPanelMember {
                    name: "B".repeat(40),
                    leader: false,
                    you: true,
                    place: PartyPanelPlace::Lobby,
                },
                PartyPanelMember {
                    name: "Casey".to_string(),
                    leader: false,
                    you: false,
                    place: PartyPanelPlace::Offline,
                },
            ]
        );
    }
}
