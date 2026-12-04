//! A hosted world tells its hub who is connected to it, for the web admin's Realms page: the
//! accounts of its players, when they change and every [`REALM_PLAYERS_EVERY`] besides, from a
//! thread of its own (`PUT /v1/realms/<id>/players`). The realms of the official network tell
//! theirs with their groups (`super::party`).

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use bevy::prelude::*;
use uuid::Uuid;

use crate::hub::{realm_players, RealmLink};
use crate::init::ServerLobby;

/// How often the list goes to the hub even when it did not change: the hub forgets a list older
/// than three of these.
pub const REALM_PLAYERS_EVERY: Duration = Duration::from_secs(30);

/// The accounts last handed to the thread, and the way to hand it the next ones.
#[derive(Resource)]
pub struct RealmPlayers {
    sent: Option<Vec<Uuid>>,
    sender: Mutex<Sender<Vec<Uuid>>>,
}

impl RealmPlayers {
    /// Lists handed to `sender` instead of a thread.
    #[cfg(test)]
    fn to(sender: Sender<Vec<Uuid>>) -> Self {
        Self {
            sent: None,
            sender: Mutex::new(sender),
        }
    }

    /// Tells the hub of the hosted world `link` its players, every `every` and when they change.
    pub fn new(link: RealmLink, every: Duration) -> Self {
        let (sender, lists) = channel();
        std::thread::Builder::new()
            .name("realm-players".to_string())
            .spawn(move || tell(&link, &lists, every))
            .expect("a thread for the players of the realm");
        Self {
            sent: None,
            sender: Mutex::new(sender),
        }
    }
}

/// Sends each list it gets, the last of a burst, and the last one again after `every` without
/// a new one, until the server drops its sender.
fn tell(link: &RealmLink, lists: &Receiver<Vec<Uuid>>, every: Duration) {
    let mut accounts = Vec::new();
    let mut failing = false;
    loop {
        match lists.recv_timeout(every) {
            Ok(list) => {
                accounts = list;
                // a burst of joins makes one call
                if let Some(last) = lists.try_iter().last() {
                    accounts = last;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        match realm_players(link, accounts.clone()) {
            Ok(()) => failing = false,
            // said once, until it works again
            Err(err) if !failing => {
                failing = true;
                warn!("Could not tell the hub who is connected to this realm: {err}");
            }
            Err(_) => {}
        }
    }
}

/// The accounts of the players connected, sorted: what the hub is told.
fn accounts_of(lobby: &ServerLobby) -> Vec<Uuid> {
    let mut accounts: Vec<Uuid> = lobby
        .players
        .values()
        .filter_map(|player| player.account)
        .collect();
    accounts.sort_unstable();
    accounts.dedup();
    accounts
}

/// Hands the thread the players connected when they changed.
pub fn realm_players_system(lobby: Res<ServerLobby>, mut players: ResMut<RealmPlayers>) {
    if !lobby.is_changed() && players.sent.is_some() {
        return;
    }
    let accounts = accounts_of(&lobby);
    if players.sent.as_ref() == Some(&accounts) {
        return;
    }
    let _ = players
        .sender
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .send(accounts.clone());
    players.sent = Some(accounts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::init::LobbyPlayer;

    fn player(name: &str, account: Option<u128>) -> LobbyPlayer {
        LobbyPlayer {
            account: account.map(Uuid::from_u128),
            ..LobbyPlayer::new(name.into())
        }
    }

    #[test]
    fn the_players_go_to_the_thread_when_their_accounts_change() {
        let (sender, lists) = channel();
        let mut app = App::new();
        let mut lobby = ServerLobby::default();
        lobby.players.insert(1, player("b", Some(2)));
        lobby.players.insert(2, player("a", Some(1)));
        app.insert_resource(lobby)
            .insert_resource(RealmPlayers::to(sender))
            .add_systems(Update, realm_players_system);

        app.update();
        let first = [Uuid::from_u128(1), Uuid::from_u128(2)];
        assert_eq!(lists.try_recv(), Ok(first.to_vec()));
        app.update();
        assert!(lists.try_recv().is_err(), "nothing changed");

        // a player without an account changes the lobby, not the list
        let mut lobby = app.world_mut().resource_mut::<ServerLobby>();
        lobby.players.insert(3, player("guest", None));
        app.update();
        assert!(lists.try_recv().is_err());

        let mut lobby = app.world_mut().resource_mut::<ServerLobby>();
        lobby.players.remove(&2);
        app.update();
        assert_eq!(lists.try_recv(), Ok(vec![Uuid::from_u128(2)]));
    }
}
