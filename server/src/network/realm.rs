//! What a hosted world does with what its hub tells of its members: the lists follow them, the
//! players removed are dismissed, and a world the hub no longer knows stops. A public realm of
//! the official network (a lobby or a game, `RealmConfig::public`) has no whitelist: only its
//! operators, the hub's admins, follow the hub, and the accounts it mutes. Its players' reports
//! (`/report`) go to the hub from a thread, and their outcome comes back here. Its config also
//! carries the announcements of the network's admins, told in the chat to every player, and the
//! warnings given to its players, each shown to its player once (`RealmNotices`).

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use rustcraft_protocol::api::{Announcement, PlayerWarning, RealmConfig, ReportRequest};
use shared::messages::{FullChatMessage, ServerToClientMessage};
use shared::utils::unix_time_ms;
use uuid::Uuid;

use super::commands::SERVER_AUTHOR;
use super::extensions::SendGameMessageExtension;
use super::permissions::{Dismissals, Permissions, REMOVED};
use crate::content::server_chat;
use crate::hub::{
    send_report, warnings_delivered, RealmEvent, RealmLink, RealmWatch, ReportOutcome,
};
use crate::init::ServerLobby;
use crate::shutdown::save_and_exit;
use crate::world::data::ServerWorldMap;
use crate::world::save::SaveRequestEvent;

/// What the thread that reads the members sends, taken once per tick, and the answers to the
/// reports sent. In mutexes only for the resource to be shared between threads: nobody else
/// reads them.
#[derive(Resource)]
pub struct RealmEvents {
    events: Mutex<Receiver<RealmEvent>>,
    link: RealmLink,
    answers: Mutex<Receiver<(ClientId, String)>>,
    answer: Mutex<Sender<(ClientId, String)>>,
}

impl RealmEvents {
    pub fn new(watch: RealmWatch) -> Self {
        let (answer, answers) = channel();
        Self {
            events: Mutex::new(watch.events),
            link: watch.link,
            answers: Mutex::new(answers),
            answer: Mutex::new(answer),
        }
    }

    /// Sends the report of the player `client`, about the player called `name`, to the hub,
    /// from a thread of its own: the player is told how it went on a later tick.
    pub fn report(&self, client: ClientId, name: String, report: ReportRequest) {
        let link = self.link.clone();
        let answer = self
            .answer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        std::thread::spawn(move || {
            let text = match send_report(&link, &report) {
                ReportOutcome::Sent => {
                    format!("Your report about {name} was sent to the moderators")
                }
                ReportOutcome::TooMany => {
                    "You have sent too many reports: try again later".to_string()
                }
                ReportOutcome::Failed(err) => {
                    warn!("Could not send a report to the hub: {err}");
                    "Your report could not be sent: try again later".to_string()
                }
            };
            let _ = answer.send((client, text));
        });
    }
}

/// What an announcement of the network's admins starts with in the chat.
pub const ANNOUNCEMENT_PREFIX: &str = "[Announcement] ";
/// What a warning of a moderator starts with in the chat of its player.
pub const WARNING_PREFIX: &str = "[Warning] A moderator warns you: ";

/// What the hub tells the players of a realm of the official network through its config: the
/// announcements of its admins running now, told once to each player connected (again to one
/// who comes back), and the warnings of its players, each shown once.
#[derive(Resource, Default, Debug)]
pub struct RealmNotices {
    announcements: Vec<Announcement>,
    /// The announcements told, by player.
    told: HashSet<(ClientId, i64)>,
    /// The warnings shown.
    shown: HashSet<i64>,
}

impl RealmNotices {
    /// The announcements of the config the server starts with.
    pub fn new(config: &RealmConfig) -> Self {
        Self {
            announcements: config.announcements.clone(),
            ..default()
        }
    }

    /// The messages to send now: each announcement running to each player of `players` not told
    /// it yet. The players gone and the announcements over are forgotten, so that a player who
    /// comes back is told again.
    fn announcements_due(&mut self, players: &[ClientId]) -> Vec<(ClientId, String)> {
        let announcements = &self.announcements;
        self.told.retain(|(client, id)| {
            players.contains(client) && announcements.iter().any(|told| told.id == *id)
        });
        let mut messages = Vec::new();
        for announcement in &self.announcements {
            for client in players {
                if self.told.insert((*client, announcement.id)) {
                    messages.push((
                        *client,
                        format!("{ANNOUNCEMENT_PREFIX}{}", announcement.text),
                    ));
                }
            }
        }
        messages
    }

    /// The warnings of `warnings` to show now, each to its player among `players` (by account),
    /// with their ids: those of a player connected, not shown yet.
    fn warnings_due(
        &mut self,
        warnings: &[PlayerWarning],
        players: &[(ClientId, Option<Uuid>)],
    ) -> Vec<(ClientId, i64, String)> {
        let mut messages = Vec::new();
        for warning in warnings {
            if self.shown.contains(&warning.id) {
                continue;
            }
            let Some((client, _)) = players
                .iter()
                .find(|(_, account)| *account == Some(warning.account))
            else {
                continue;
            };
            self.shown.insert(warning.id);
            messages.push((
                *client,
                warning.id,
                format!("{WARNING_PREFIX}{}", warning.reason),
            ));
        }
        messages
    }
}

/// Tells each player connected the announcements running, once each ([`RealmNotices`]).
pub fn announce_system(
    mut notices: ResMut<RealmNotices>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
) {
    if notices.announcements.is_empty() && notices.told.is_empty() {
        return;
    }
    let players: Vec<ClientId> = lobby.players.keys().copied().collect();
    for (client, content) in notices.announcements_due(&players) {
        server.send_game_message(client, server_chat(content));
    }
}

/// Applies the last members the hub sent, and dismisses the connected players that are no
/// longer let in; the mods get the whim of the week and the week of the season of the config,
/// [`announce_system`] its announcements, and the players their warnings, which the hub is then
/// told were shown. A hub that does not know the world any more stops the server: it saves, then
/// exits, and the hub starts it again, with a new token, if it must.
pub fn realm_system(
    events: Res<RealmEvents>,
    notices: Option<ResMut<RealmNotices>>,
    mut permissions: ResMut<Permissions>,
    lobby: Res<ServerLobby>,
    mut dismissals: ResMut<Dismissals>,
    mut server: ResMut<RenetServer>,
    world_map: Res<ServerWorldMap>,
    mut save: MessageWriter<SaveRequestEvent>,
    mut exit: MessageWriter<AppExit>,
    mods: Option<Res<crate::mods::Mods>>,
) {
    let answers: Vec<_> = events
        .answers
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .try_iter()
        .collect();
    for (client, content) in answers {
        // a player who left is told nothing
        if lobby.players.contains_key(&client) {
            let message = FullChatMessage {
                author: SERVER_AUTHOR.to_string(),
                content,
                timestamp: unix_time_ms(),
            };
            server.send_game_message(client, ServerToClientMessage::ChatMessage(message));
        }
    }
    let mut latest = None;
    loop {
        let event = events
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .try_recv();
        match event {
            Ok(RealmEvent::Config(config)) => latest = Some(config),
            Ok(RealmEvent::Gone) => {
                error!("The hub no longer knows this hosted world or refuses its token: stopping");
                save_and_exit(&world_map, &mut save, &mut exit);
                return;
            }
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
        }
    }
    let Some(config) = latest else {
        return;
    };
    permissions.follow(&config);
    if let Some(mods) = &mods {
        mods.set_whim(config.whim.clone());
        mods.set_season(config.season.clone());
    }
    let warned = match notices {
        Some(mut notices) => {
            notices.announcements = config.announcements.clone();
            let players: Vec<(ClientId, Option<Uuid>)> = lobby
                .players
                .iter()
                .map(|(id, player)| (*id, player.account))
                .collect();
            notices.warnings_due(&config.warnings, &players)
        }
        None => Vec::new(),
    };
    if !warned.is_empty() {
        let mut ids = Vec::new();
        for (client, id, content) in warned {
            server.send_game_message(client, server_chat(content));
            ids.push(id);
        }
        // a failed call is only logged: this server does not show them again, and the hub gives
        // them to the next server the player joins
        let link = events.link.clone();
        std::thread::spawn(move || {
            if let Err(err) = warnings_delivered(&link, ids) {
                warn!("Could not tell the hub that warnings were shown: {err}");
            }
        });
    }
    let removed: Vec<_> = lobby
        .players
        .iter()
        .filter(|(_, player)| permissions.admission(&player.name, player.account).is_err())
        .map(|(id, _)| *id)
        .collect();
    for id in removed {
        dismissals.dismiss(&mut server, id, REMOVED.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcement(id: i64, text: &str) -> Announcement {
        Announcement {
            id,
            text: text.to_string(),
        }
    }

    #[test]
    fn an_announcement_is_told_once_to_each_player_and_again_to_one_who_comes_back() {
        let mut notices = RealmNotices {
            announcements: vec![announcement(1, "Maintenance at 21:00")],
            ..default()
        };
        let told = notices.announcements_due(&[10, 11]);
        assert_eq!(told.len(), 2);
        assert_eq!(told[0].1, "[Announcement] Maintenance at 21:00");
        assert!(notices.announcements_due(&[10, 11]).is_empty());
        // 11 leaves, 12 joins
        assert_eq!(
            notices.announcements_due(&[10, 12]),
            vec![(12, told[0].1.clone())]
        );
        // 11 comes back
        assert_eq!(notices.announcements_due(&[10, 11, 12]).len(), 1);
        // an announcement over is told no more
        notices.announcements.clear();
        assert!(notices.announcements_due(&[10, 11, 12]).is_empty());
        assert!(notices.told.is_empty());
    }

    #[test]
    fn a_warning_is_shown_once_to_its_player_connected() {
        let (alex, bob) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let warnings = [
            PlayerWarning {
                id: 7,
                account: alex,
                reason: "Spam".to_string(),
            },
            PlayerWarning {
                id: 8,
                account: bob,
                reason: "Insults".to_string(),
            },
        ];
        let mut notices = RealmNotices::default();
        let players = [(10, Some(alex)), (11, None)];
        assert_eq!(
            notices.warnings_due(&warnings, &players),
            vec![(10, 7, format!("{WARNING_PREFIX}Spam"))]
        );
        assert!(notices.warnings_due(&warnings, &players).is_empty());
        assert_eq!(notices.warnings_due(&warnings, &[(12, Some(bob))]).len(), 1);
    }
}
