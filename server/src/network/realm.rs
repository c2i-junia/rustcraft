//! What a hosted world does with what its hub tells of its members: the lists follow them, the
//! players removed are dismissed, and a world the hub no longer knows stops. A public realm of
//! the official network (a lobby or a game, `RealmConfig::public`) has no whitelist: only its
//! operators, the hub's admins, follow the hub, and the accounts it mutes. Its players' reports
//! (`/report`) go to the hub from a thread, and their outcome comes back here.

use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use rustcraft_protocol::api::ReportRequest;
use shared::messages::{FullChatMessage, ServerToClientMessage};
use shared::utils::unix_time_ms;

use super::commands::SERVER_AUTHOR;
use super::extensions::SendGameMessageExtension;
use super::permissions::{Dismissals, Permissions, REMOVED};
use crate::hub::{send_report, RealmEvent, RealmLink, RealmWatch, ReportOutcome};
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

/// Applies the last members the hub sent, and dismisses the connected players that are no
/// longer let in; the mods get the whim of the week and the week of the season of the config. A hub that does not know the world any more stops the server: it saves, then
/// exits, and the hub starts it again, with a new token, if it must.
pub fn realm_system(
    events: Res<RealmEvents>,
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
