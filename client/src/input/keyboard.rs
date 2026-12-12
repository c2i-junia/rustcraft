use crate::state::KeyMap;
use crate::ui::hud::hotbar::HOTBAR_KEYS;
use crate::{constants::BINDS_PATH, input::data::GameAction};
use bevy::prelude::*;
use bevy::{input::ButtonInput, prelude::KeyCode};
use ron::{from_str, ser::PrettyConfig};
use shared::GameFolderPaths;
use std::{collections::BTreeMap, path::PathBuf};

pub fn is_action_pressed(
    action: GameAction,
    keyboard_input: &ButtonInput<KeyCode>,
    key_map: &KeyMap,
) -> bool {
    if let Some(key_codes) = key_map.map.get(&action) {
        for key_code in key_codes {
            if keyboard_input.pressed(*key_code) {
                return true;
            }
        }
    }
    false
}

pub fn is_action_just_pressed(
    action: GameAction,
    keyboard_input: &ButtonInput<KeyCode>,
    key_map: &KeyMap,
) -> bool {
    if let Some(key_codes) = key_map.map.get(&action) {
        for key_code in key_codes {
            if keyboard_input.just_pressed(*key_code) {
                return true;
            }
        }
    }
    false
}

/// How many keys an action has: a primary one and a secondary one.
pub const MAX_KEYS_PER_ACTION: usize = 2;

/// The bindings of a game folder without a keybindings file.
pub fn default_bindings() -> KeyMap {
    let mut map = BTreeMap::new();
    map.insert(
        GameAction::MoveForward,
        vec![KeyCode::KeyW, KeyCode::ArrowUp],
    );
    map.insert(
        GameAction::MoveBackward,
        vec![KeyCode::KeyS, KeyCode::ArrowDown],
    );
    map.insert(
        GameAction::MoveLeft,
        vec![KeyCode::KeyA, KeyCode::ArrowLeft],
    );
    map.insert(
        GameAction::MoveRight,
        vec![KeyCode::KeyD, KeyCode::ArrowRight],
    );
    map.insert(GameAction::Jump, vec![KeyCode::Space]);
    map.insert(GameAction::Sprint, vec![KeyCode::ControlLeft]);
    // Beside Left Shift, which only sneaks
    map.insert(GameAction::SlideOrRoll, vec![KeyCode::KeyZ]);
    map.insert(GameAction::Escape, vec![KeyCode::Escape]);
    map.insert(GameAction::ToggleFps, vec![KeyCode::F3]);
    map.insert(GameAction::ToggleChunkDebugMode, vec![KeyCode::F4]);
    map.insert(GameAction::ToggleViewMode, vec![KeyCode::F5]);
    map.insert(GameAction::ToggleBlockWireframeDebugMode, vec![KeyCode::F6]);
    map.insert(GameAction::ToggleRaycastDebugMode, vec![KeyCode::F7]);
    map.insert(GameAction::CycleFpsCounter, vec![KeyCode::F8]);
    map.insert(GameAction::MarkLag, vec![KeyCode::F9]);
    // Flying is also toggled by a double jump, as in Minecraft (`player_movement_system`)
    map.insert(GameAction::ToggleFlyMode, vec![KeyCode::KeyF]);
    map.insert(GameAction::SwapHands, vec![KeyCode::KeyX]);
    map.insert(GameAction::UseAccessory, vec![KeyCode::KeyV]);
    // Every letter is taken: the key under Escape, by the left hand on the movement keys
    map.insert(GameAction::ToggleDampeners, vec![KeyCode::Backquote]);
    // At the helm of a ship in space, where their other uses mean nothing (`SHARED_KEYS`)
    map.insert(GameAction::RollLeft, vec![KeyCode::KeyZ]);
    map.insert(GameAction::RollRight, vec![KeyCode::KeyX]);
    map.insert(GameAction::LockTarget, vec![KeyCode::KeyG]);
    map.insert(GameAction::FreeLook, vec![KeyCode::AltLeft]);
    map.insert(GameAction::SpellWheel, vec![KeyCode::KeyR]);
    map.insert(GameAction::FlyUp, vec![KeyCode::Space]);
    map.insert(GameAction::FlyDown, vec![KeyCode::ShiftLeft]);
    map.insert(GameAction::ToggleInventory, vec![KeyCode::KeyE]);
    map.insert(GameAction::OpenChat, vec![KeyCode::KeyT]);
    map.insert(GameAction::RenderDistanceMinus, vec![KeyCode::KeyO]);
    map.insert(GameAction::RenderDistancePlus, vec![KeyCode::KeyP]);
    // R is the spell wheel's; F1 to F9 are taken
    map.insert(GameAction::ReloadChunks, vec![KeyCode::F10]);
    map.insert(GameAction::OpenMap, vec![KeyCode::KeyM]);
    map.insert(GameAction::OpenCodex, vec![KeyCode::F1]);
    map.insert(GameAction::MinimapZoomIn, vec![KeyCode::Equal]);
    map.insert(GameAction::MinimapZoomOut, vec![KeyCode::Minus]);
    map.insert(GameAction::Zoom, vec![KeyCode::KeyC]);
    map.insert(GameAction::Drop, vec![KeyCode::KeyQ]);
    map.insert(GameAction::ToggleReady, vec![KeyCode::KeyG]);
    map.insert(GameAction::BackToLobby, vec![KeyCode::KeyL]);
    // The options of the rules, on a row of keys free of the game's
    map.insert(GameAction::RoomOption1, vec![KeyCode::KeyY]);
    map.insert(GameAction::RoomOption2, vec![KeyCode::KeyU]);
    map.insert(GameAction::RoomOption3, vec![KeyCode::KeyI]);
    map.insert(GameAction::RoomOption4, vec![KeyCode::KeyK]);
    map.insert(GameAction::RoomOption5, vec![KeyCode::KeyH]);
    // Who a spectator follows: N for the next, B, beside it, for the one before
    map.insert(GameAction::SpectateNext, vec![KeyCode::KeyN]);
    map.insert(GameAction::SpectatePrevious, vec![KeyCode::KeyB]);
    map.insert(GameAction::OpenProfile, vec![KeyCode::KeyJ]);
    // Beside J, the profile: free of every other action and of the item browser
    map.insert(GameAction::OpenFriends, vec![KeyCode::F2]);
    // The last of the function keys, clear of F11, the full screen of most systems
    map.insert(GameAction::OpenThreads, vec![KeyCode::F12]);
    // The letters and the function keys are taken: under the right hand, as the chat is under the
    // left
    map.insert(GameAction::TalkToClaude, vec![KeyCode::Period]);
    // Free of every other action: the world edit of the operators, in Creative
    map.insert(GameAction::ArchitectMode, vec![KeyCode::Tab]);
    KeyMap { map }
}

/// The saved bindings over the default ones, action by action. An action keeps its first
/// `MAX_KEYS_PER_ACTION` distinct keys, and `Escape` always pauses.
pub fn get_bindings(game_folder_paths: &GameFolderPaths) -> KeyMap {
    let binds_path: PathBuf = game_folder_paths.game_folder_path.join(BINDS_PATH);
    let saved = crate::storage::read_to_string(binds_path.as_path())
        .ok()
        .and_then(|content| from_str::<KeyMap>(&content).ok());
    over_defaults(saved)
}

/// The bindings `saved` over the default ones. An action the saved map does not know (one added
/// since it was saved) gets its default keys but those the player already gave another action:
/// a new action never shares a key silently but with the actions it shares it with on purpose
/// (`SHARED_KEYS`), the player binds it in Controls.
fn over_defaults(saved: Option<KeyMap>) -> KeyMap {
    let mut binds = default_bindings();
    if let Some(mut saved) = saved {
        // Migrate players whose saved bindings kept the old default ReloadChunks on R before
        // SpellWheel existed: free KeyR from ReloadChunks (giving it F10 if left empty and F10
        // is free) so SpellWheel receives R.
        if !saved.map.contains_key(&GameAction::SpellWheel) {
            let f10_taken = saved.map.values().any(|keys| keys.contains(&KeyCode::F10));
            if let Some(keys) = saved.map.get_mut(&GameAction::ReloadChunks) {
                let had_r = keys.contains(&KeyCode::KeyR);
                keys.retain(|key| *key != KeyCode::KeyR);
                if had_r && keys.is_empty() && !f10_taken {
                    keys.push(KeyCode::F10);
                }
            }
        }
        let saved: Vec<(GameAction, Vec<KeyCode>)> = saved
            .map
            .into_iter()
            .map(|(action, keys)| {
                let mut kept: Vec<KeyCode> = Vec::new();
                for key in keys {
                    if !kept.contains(&key) && kept.len() < MAX_KEYS_PER_ACTION {
                        kept.push(key);
                    }
                }
                (action, kept)
            })
            .collect();
        for (action, keys) in &mut binds.map {
            if !saved.iter().any(|(known, _)| known == action) {
                keys.retain(|key| {
                    !saved.iter().any(|(other, theirs)| {
                        theirs.contains(key) && !share_on_purpose(*action, *other)
                    })
                });
            }
        }
        binds.map.extend(saved);
    }
    binds.map.insert(GameAction::Escape, vec![KeyCode::Escape]);

    binds
}

/// Binds `key` to the slot `slot` (0 for the primary key, 1 for the secondary one) of `action`,
/// in place of the key there, or after the keys of the action when the slot is empty. A key
/// already in the other slot is not repeated.
pub fn set_key(map: &mut KeyMap, action: GameAction, slot: usize, key: KeyCode) {
    let keys = map.map.entry(action).or_default();
    if let Some(bound) = keys.get_mut(slot) {
        *bound = key;
    } else {
        keys.push(key);
    }
    let mut kept = Vec::new();
    keys.retain(|key| {
        let first = !kept.contains(key);
        kept.push(*key);
        first
    });
}

/// Removes the key in the slot `slot` of `action`: clearing the primary key makes the secondary
/// key the primary one.
pub fn clear_key(map: &mut KeyMap, action: GameAction, slot: usize) {
    if let Some(keys) = map.map.get_mut(&action) {
        if slot < keys.len() {
            keys.remove(slot);
        }
    }
}

/// Pairs that share a key on purpose: Space jumps on foot and flies up in fly mode, and a pilot
/// in space, seated, neither slides, nor holds anything, nor waits for a mini-game.
pub const SHARED_KEYS: [(GameAction, GameAction); 4] = [
    (GameAction::Jump, GameAction::FlyUp),
    (GameAction::SlideOrRoll, GameAction::RollLeft),
    (GameAction::SwapHands, GameAction::RollRight),
    (GameAction::ToggleReady, GameAction::LockTarget),
];

fn share_on_purpose(a: GameAction, b: GameAction) -> bool {
    SHARED_KEYS.contains(&(a, b)) || SHARED_KEYS.contains(&(b, a))
}

/// What else a key bound to an action does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyUse {
    /// Another action bound to it.
    Action(GameAction),
    /// Selecting the hotbar slot of this index, hard-wired to the digits: `Digit1` is slot 0.
    HotbarSlot(usize),
}

/// For each action, the keys it shares with other actions or with the hotbar digits, and with
/// which. Escape always pauses: it is the key of the action `Escape`.
pub fn conflicts(map: &KeyMap) -> BTreeMap<GameAction, Vec<(KeyCode, KeyUse)>> {
    let mut found = BTreeMap::new();
    for (&action, keys) in &map.map {
        let mut shared = Vec::new();
        for &key in keys {
            for (&other, other_keys) in &map.map {
                if other != action && other_keys.contains(&key) && !share_on_purpose(action, other)
                {
                    shared.push((key, KeyUse::Action(other)));
                }
            }
            if let Some(slot) = HOTBAR_KEYS.iter().position(|&digit| digit == key) {
                shared.push((key, KeyUse::HotbarSlot(slot)));
            }
        }
        if !shared.is_empty() {
            found.insert(action, shared);
        }
    }
    found
}

/// Writes the bindings to `keybindings.ron` in the game folder.
pub fn write_keybindings(key_map: &KeyMap, paths: &GameFolderPaths) {
    let binds_path = paths.game_folder_path.join(BINDS_PATH);

    let pretty_config = PrettyConfig::new()
        .with_depth_limit(3)
        .with_separate_tuple_members(true)
        .with_enumerate_arrays(true);

    if let Ok(serialized) = ron::ser::to_string_pretty(key_map, pretty_config) {
        match crate::storage::write(&binds_path, serialized) {
            Ok(()) => info!("Keybindings successfully saved to {:?}", binds_path),
            Err(e) => error!("Error while saving keybindings to {:?}: {}", binds_path, e),
        }
    } else {
        error!("Failed to serialize keybindings");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_new_action_whose_default_key_the_player_took_is_left_unbound() {
        let mut saved = default_bindings();
        saved.map.remove(&GameAction::OpenFriends);
        saved.map.insert(GameAction::OpenProfile, vec![KeyCode::F2]);
        let binds = over_defaults(Some(saved));
        assert_eq!(binds.map[&GameAction::OpenProfile], [KeyCode::F2]);
        assert!(binds.map[&GameAction::OpenFriends].is_empty());
        // a new action whose key is free gets it
        let mut saved = default_bindings();
        saved.map.remove(&GameAction::OpenFriends);
        let binds = over_defaults(Some(saved));
        assert_eq!(binds.map[&GameAction::OpenFriends], [KeyCode::F2]);
    }

    #[test]
    fn saved_bindings_are_loaded_back_from_the_game_folder() {
        let dir =
            std::env::temp_dir().join(format!("rustcraft-keybindings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.clone(),
            // Nothing is saved there: bindings must not be read from it
            assets_folder_path: dir.join("assets"),
        };

        let mut key_map = get_bindings(&paths);
        key_map.map.insert(GameAction::Jump, vec![KeyCode::KeyJ]);

        write_keybindings(&key_map, &paths);

        let reloaded = get_bindings(&paths);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(reloaded.map[&GameAction::Jump], vec![KeyCode::KeyJ]);
    }

    fn temp_paths(name: &str) -> GameFolderPaths {
        let dir = std::env::temp_dir().join(format!("rustcraft-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        }
    }

    #[test]
    fn an_old_keybindings_file_still_loads() {
        let paths = temp_paths("old-keybindings");
        // What the game wrote before the settings screen
        let old = "(
    map: {
        MoveForward: [
            /*[0]*/ KeyW,
            /*[1]*/ ArrowUp,
            /*[2]*/ KeyZ,
        ],
        Jump: [
            /*[0]*/ Backslash,
        ],
        ToggleFlyMode: [
            /*[0]*/ KeyF,
        ],
        Escape: [
            /*[0]*/ Escape,
        ],
    },
)";
        fs::write(paths.game_folder_path.join(BINDS_PATH), old).unwrap();

        let loaded = get_bindings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        // An action the file does not know takes its default key: the off hand's, added after
        // it, one that F, still flying, leaves free
        assert_eq!(loaded.map[&GameAction::Drop], vec![KeyCode::KeyQ]);
        assert_eq!(loaded.map[&GameAction::ToggleFlyMode], vec![KeyCode::KeyF]);
        assert_eq!(loaded.map[&GameAction::SwapHands], vec![KeyCode::KeyX]);
        assert_eq!(loaded.map[&GameAction::UseAccessory], vec![KeyCode::KeyV]);
        assert!(conflicts(&loaded).is_empty());
        let mut expected = default_bindings().map;
        expected.insert(GameAction::Jump, vec![KeyCode::Backslash]);
        expected.insert(
            GameAction::MoveForward,
            vec![KeyCode::KeyW, KeyCode::ArrowUp],
        );
        assert_eq!(loaded.map, expected);
    }

    #[test]
    fn escape_always_pauses() {
        let paths = temp_paths("escape-keybindings");
        fs::write(
            paths.game_folder_path.join(BINDS_PATH),
            "(map: {Escape: [KeyP]})",
        )
        .unwrap();
        let loaded = get_bindings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        assert_eq!(loaded.map[&GameAction::Escape], vec![KeyCode::Escape]);
    }

    #[test]
    fn setting_and_clearing_key_slots() {
        let mut map = KeyMap {
            map: [(GameAction::Jump, vec![KeyCode::Space])].into(),
        };
        let keys = |map: &KeyMap| map.map[&GameAction::Jump].clone();
        set_key(&mut map, GameAction::Jump, 1, KeyCode::KeyJ);
        assert_eq!(keys(&map), [KeyCode::Space, KeyCode::KeyJ]);
        set_key(&mut map, GameAction::Jump, 0, KeyCode::KeyK);
        assert_eq!(keys(&map), [KeyCode::KeyK, KeyCode::KeyJ]);
        // a key already in the other slot is not repeated
        set_key(&mut map, GameAction::Jump, 1, KeyCode::KeyK);
        assert_eq!(keys(&map), [KeyCode::KeyK]);

        // an empty slot is filled by appending
        map.map.insert(GameAction::Jump, vec![]);
        set_key(&mut map, GameAction::Jump, 1, KeyCode::KeyJ);
        assert_eq!(keys(&map), [KeyCode::KeyJ]);

        // clearing the primary key promotes the secondary one
        map.map
            .insert(GameAction::Jump, vec![KeyCode::KeyK, KeyCode::KeyJ]);
        clear_key(&mut map, GameAction::Jump, 0);
        assert_eq!(keys(&map), [KeyCode::KeyJ]);
        clear_key(&mut map, GameAction::Jump, 1);
        assert_eq!(keys(&map), [KeyCode::KeyJ]);
    }

    #[test]
    fn conflicts_are_reported_on_both_actions() {
        let mut map = default_bindings();
        map.map
            .insert(GameAction::Jump, vec![KeyCode::Space, KeyCode::KeyW]);
        let expected = BTreeMap::from([
            (
                GameAction::Jump,
                vec![(KeyCode::KeyW, KeyUse::Action(GameAction::MoveForward))],
            ),
            (
                GameAction::MoveForward,
                vec![(KeyCode::KeyW, KeyUse::Action(GameAction::Jump))],
            ),
        ]);
        assert_eq!(conflicts(&map), expected);
    }

    #[test]
    fn the_keys_wired_in_code_are_conflicts_too() {
        let mut map = default_bindings();
        map.map.insert(
            GameAction::ToggleInventory,
            vec![KeyCode::KeyE, KeyCode::Digit1],
        );
        map.map.insert(GameAction::OpenChat, vec![KeyCode::Digit9]);
        // Escape always pauses
        map.map
            .insert(GameAction::ReloadChunks, vec![KeyCode::Escape]);
        let expected = BTreeMap::from([
            (
                GameAction::Escape,
                vec![(KeyCode::Escape, KeyUse::Action(GameAction::ReloadChunks))],
            ),
            (
                GameAction::ToggleInventory,
                vec![(KeyCode::Digit1, KeyUse::HotbarSlot(0))],
            ),
            (
                GameAction::OpenChat,
                vec![(KeyCode::Digit9, KeyUse::HotbarSlot(8))],
            ),
            (
                GameAction::ReloadChunks,
                vec![(KeyCode::Escape, KeyUse::Action(GameAction::Escape))],
            ),
        ]);
        assert_eq!(conflicts(&map), expected);
    }

    #[test]
    fn jump_and_fly_up_may_share_space() {
        assert!(conflicts(&default_bindings()).is_empty());
    }

    #[test]
    fn saved_reload_chunks_on_r_migrates_to_f10_for_spell_wheel() {
        let mut old = default_bindings();
        old.map.remove(&GameAction::SpellWheel);
        old.map
            .insert(GameAction::ReloadChunks, vec![KeyCode::KeyR]);
        let loaded = over_defaults(Some(old));
        assert_eq!(
            loaded.map.get(&GameAction::SpellWheel),
            Some(&vec![KeyCode::KeyR])
        );
        assert_eq!(
            loaded.map.get(&GameAction::ReloadChunks),
            Some(&vec![KeyCode::F10])
        );

        // With a secondary key on ReloadChunks, keep the secondary key and still free R.
        let mut old_two = default_bindings();
        old_two.map.remove(&GameAction::SpellWheel);
        old_two
            .map
            .insert(GameAction::ReloadChunks, vec![KeyCode::KeyR, KeyCode::KeyU]);
        let loaded_two = over_defaults(Some(old_two));
        assert_eq!(
            loaded_two.map.get(&GameAction::SpellWheel),
            Some(&vec![KeyCode::KeyR])
        );
        assert_eq!(
            loaded_two.map.get(&GameAction::ReloadChunks),
            Some(&vec![KeyCode::KeyU])
        );
    }

    #[test]
    fn an_unreadable_keybindings_file_gives_the_defaults() {
        let paths = temp_paths("garbage-keybindings");
        fs::write(paths.game_folder_path.join(BINDS_PATH), "garbage").unwrap();
        let loaded = get_bindings(&paths);
        fs::remove_dir_all(&paths.game_folder_path).unwrap();
        assert_eq!(loaded.map, default_bindings().map);
    }
}
