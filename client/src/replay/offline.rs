//! A saved replay watched from the menu (`ui::menus::replays`): it plays in a world of its own,
//! empty (`WorldPreset::Void`) and hidden from the Singleplayer screen (`VIEWER_WORLD`), on the
//! chunks the file holds, again and again until the player leaves.
//!
//! The world is a solo world like another, so that the replay goes through the code of the game
//! as one played after a round: the chunks of the file are applied as a `WorldUpdate`, then the
//! replay plays, and the messages of the world wait meanwhile (`Replays::held`), never applied.

use bevy::prelude::*;
use shared::messages::{ChatMessageRequest, ClientToServerMessage, ReplayView};
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::{WorldGenSettings, WorldPreset};
use shared::GameFolderPaths;

use super::file::SavedReplay;
use super::{Playing, ReplaySent, Replays};
use crate::network::SendGameMessageExtension;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::menus::worlds::{create_world, start_world, NewWorldOptions};
use crate::ui::menus::MenuState;
use bevy_renet::RenetClient;

/// The world saved replays play in: a name the Singleplayer screen does not list, which no
/// world a player names can have (a leading dot).
pub const VIEWER_WORLD: &str = ".replays";

/// The saved replay to watch: set by the menu, played once the viewer's world is loaded.
#[derive(Resource)]
pub struct Watching {
    pub replay: SavedReplay,
    /// Whether it started to play.
    pub started: bool,
}

/// Opens the world of the viewer, made the first time, to watch `replay`.
pub fn watch(
    replay: SavedReplay,
    paths: &GameFolderPaths,
    selected: &mut SelectedWorld,
    commands: &mut Commands,
    game: &mut NextState<GameState>,
    menu: &mut NextState<MenuState>,
) -> std::io::Result<()> {
    let saves = paths.game_folder_path.join(crate::constants::SAVE_PATH);
    if !saves.join(VIEWER_WORLD).exists() {
        let options = NewWorldOptions {
            generation: WorldGenSettings {
                preset: WorldPreset::Void,
                ..WorldGenSettings::default()
            },
            game_mode: GameMode::Creative,
            ..NewWorldOptions::default()
        };
        create_world(&saves, VIEWER_WORLD, 0, options)?;
    }
    commands.insert_resource(Watching {
        replay,
        started: false,
    });
    start_world(VIEWER_WORLD, selected, commands, game, menu);
    Ok(())
}

/// The view a saved replay plays with: its own, with no one to vote, and passes without end.
pub fn view_of(replay: &SavedReplay) -> ReplayView {
    ReplayView {
        votes: 0,
        voters: 0,
        voted: false,
        passes: u8::MAX,
        ..replay.view.clone()
    }
}

/// Once the player of the viewer's world is there, lays the chunks of the file, starts the
/// replay, and takes the player of the viewer, flying, over the place of the replay.
pub fn start_watching(
    watching: Option<ResMut<Watching>>,
    mut replays: ResMut<Replays>,
    mut sent: ResMut<ReplaySent>,
    mut own: Query<&mut Player, With<CurrentPlayerMarker>>,
    mut client: ResMut<RenetClient>,
) {
    let Some(mut watching) = watching else {
        return;
    };
    if watching.started {
        return;
    }
    let Ok(mut player) = own.single_mut() else {
        return;
    };
    watching.started = true;
    let saved = &watching.replay;
    replays.feed.push((
        shared::messages::ServerToClientMessage::WorldUpdate(saved.chunks.clone()),
        false,
    ));
    let view = view_of(saved);
    let mut playing = Playing::new(saved.reel.clone(), view.clone());
    (playing.blocks, playing.after) = saved.map_holds;
    replays.playing = Some(playing);
    sent.0 = Some(view);
    player.is_flying = true;
    if let Some(at) = saved.place() {
        client.send_game_message(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: format!("/tp {} {} {}", at.x, at.y, at.z),
        }));
    }
}

/// Forgets the replay watched once the viewer's world is left.
pub fn stop_watching(mut commands: Commands) {
    commands.remove_resource::<Watching>();
}
