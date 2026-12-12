//! Who the player of this computer is in its solo worlds: one id, whatever name it shows, with an
//! account or without. A server keeps a player's inventory and position under its id
//! (`players/<id>.ron` in the world's folder), so logging in or out leaves the player its worlds.
//!
//! Before the accounts were optional, the id of a solo world's player was the hash of its name:
//! the one saved in `player.ron`, or the username of its account. Before a world opens, the file
//! of such a name becomes the one of the stable id ([`adopt_older_player`]).

use std::fs;
use std::io;
use std::path::Path;

use bevy::log::{info, warn};
use shared::messages::PlayerId;
use shared::GameFolderPaths;

use super::setup::hash_string_to_u64;
use crate::constants::{PLAYER_NAME_PATH, SAVE_PATH};

/// What the id of the solo player is the hash of. Never change it: the players of every solo
/// world are saved under it. It was the name of a player who never chose one, so their worlds
/// stay theirs as they were.
const SOLO_PLAYER_KEY: &str = "Player";

/// The id of the player of this computer in its solo worlds.
pub fn solo_player_id() -> PlayerId {
    hash_string_to_u64(SOLO_PLAYER_KEY)
}

/// The names the player of this computer may have had in its solo worlds before their id was
/// stable: the one of the old `player.ron`, which nothing else reads any more, and the username
/// of the account.
pub fn older_solo_names(paths: &GameFolderPaths, account_name: Option<&str>) -> Vec<String> {
    let saved = crate::storage::read_to_string(&paths.game_folder_path.join(PLAYER_NAME_PATH))
        .ok()
        .and_then(|content| ron::from_str::<OldPlayerName>(&content).ok())
        .map(|saved| saved.name.trim().to_string())
        .filter(|name| !name.is_empty());
    let mut names: Vec<String> = saved.into_iter().collect();
    names.extend(account_name.map(str::to_string));
    names.dedup();
    names
}

/// The content of the old `player.ron`.
#[derive(serde::Deserialize)]
struct OldPlayerName {
    name: String,
}

/// Gives the world `world` of `paths` its player of before, when it has none under the stable
/// id: the newest of the files of the names of before (`older_solo_names`). Nothing when it has
/// one, or none of them. Called before the server of the world starts.
pub fn adopt_older_player(paths: &GameFolderPaths, world: &str) {
    let account = crate::account::Account::load(paths);
    let account_name = account.profile().map(|(name, _)| name);
    let older_names = older_solo_names(paths, account_name.as_deref());
    let players = paths
        .game_folder_path
        .join(SAVE_PATH)
        .join(world)
        .join("players");
    match adopt_in(&players, &older_names) {
        Ok(Some(name)) => {
            info!(
                "The player {name:?} of the world {world} is now the solo player of this computer"
            )
        }
        Ok(None) => {}
        Err(e) => warn!("Cannot give the world {world} its player of before: {e}"),
    }
}

fn adopt_in(players: &Path, older_names: &[String]) -> io::Result<Option<String>> {
    let file_of = |id: PlayerId| players.join(format!("{id}.ron"));
    let stable = file_of(solo_player_id());
    if stable.exists() || !players.is_dir() {
        return Ok(None);
    }
    let newest = older_names
        .iter()
        .filter_map(|name| {
            let file = file_of(hash_string_to_u64(name));
            let modified = fs::metadata(&file).and_then(|m| m.modified()).ok()?;
            Some((modified, name, file))
        })
        .max_by_key(|(modified, ..)| *modified);
    let Some((_, name, file)) = newest else {
        return Ok(None);
    };
    fs::rename(file, stable)?;
    Ok(Some(name.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn player_file(players: &Path, name: &str, content: &str) {
        fs::write(
            players.join(format!("{}.ron", hash_string_to_u64(name))),
            content,
        )
        .unwrap();
    }

    fn stable(players: &Path) -> Option<String> {
        fs::read_to_string(players.join(format!("{}.ron", solo_player_id()))).ok()
    }

    #[test]
    fn the_solo_id_is_the_same_whatever_the_name_shown() {
        // it depends on nothing the player chooses: called twice, it is one id
        assert_eq!(solo_player_id(), solo_player_id());
        assert_ne!(solo_player_id(), hash_string_to_u64("Steve"));
    }

    #[test]
    fn a_world_of_before_keeps_its_player_under_the_stable_id() {
        let dir = tempfile::tempdir().unwrap();
        let players = dir.path();
        player_file(players, "Alex", "alex");
        player_file(players, "Somebody else", "other");

        let adopted = adopt_in(players, &["Alex".to_string()]).unwrap();

        assert_eq!(adopted.as_deref(), Some("Alex"));
        assert_eq!(stable(players).as_deref(), Some("alex"));
        // another player of the world is left as it was
        assert!(players
            .join(format!("{}.ron", hash_string_to_u64("Somebody else")))
            .exists());
    }

    #[test]
    fn the_newest_of_the_names_of_before_wins_and_a_stable_player_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let players = dir.path();
        player_file(players, "Alex", "old");
        player_file(players, "Steve", "new");
        let older = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(players.join(format!("{}.ron", hash_string_to_u64("Alex"))))
            .unwrap()
            .set_modified(older)
            .unwrap();

        adopt_in(players, &["Alex".to_string(), "Steve".to_string()]).unwrap();
        assert_eq!(stable(players).as_deref(), Some("new"));

        // the stable player stays, whatever is found under another name later
        player_file(players, "Alex", "later");
        assert_eq!(adopt_in(players, &["Alex".to_string()]).unwrap(), None);
        assert_eq!(stable(players).as_deref(), Some("new"));
    }

    #[test]
    fn the_old_saved_name_and_the_account_are_the_names_of_before() {
        let dir = tempfile::tempdir().unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.path().to_path_buf(),
            assets_folder_path: dir.path().to_path_buf(),
        };
        assert!(older_solo_names(&paths, None).is_empty());
        fs::write(dir.path().join(PLAYER_NAME_PATH), "(name: \" Alex \")").unwrap();
        assert_eq!(older_solo_names(&paths, Some("Steve")), ["Alex", "Steve"]);
    }
}
