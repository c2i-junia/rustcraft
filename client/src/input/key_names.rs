//! The names of the keys on the player's keyboard layout.
//!
//! A binding is the place of a key (`KeyCode`), named after a US QWERTY keyboard: `KeyW` is the
//! key left of `E`. That keeps the default keys under the same fingers on every layout, but a cap
//! must show what the player's layout prints on that key: `Z` on AZERTY, not `W`. No portable API
//! tells the layout, so the game learns the name of a key each time it is pressed, from the
//! character it types, and keeps those names in `key_names.ron` for the next launch. A key never
//! pressed keeps its QWERTY name.

use crate::constants::KEY_NAMES_PATH;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use shared::GameFolderPaths;
use std::collections::BTreeMap;

/// Changed each time the name of a key is learned, so that the screens showing keys draw them
/// again.
#[derive(Resource, Default)]
pub struct KeyNamesLearned;

pub fn key_names_plugin(app: &mut App) {
    app.init_resource::<KeyNamesLearned>()
        .add_systems(PreUpdate, learn_key_names.after(bevy::input::InputSystems));
}

#[cfg(not(test))]
static NAMES: std::sync::RwLock<BTreeMap<KeyCode, String>> =
    std::sync::RwLock::new(BTreeMap::new());

#[cfg(test)]
thread_local! {
    /// The names a test learned, seen by its own thread only: the tests beside it keep QWERTY.
    static NAMES: std::cell::RefCell<BTreeMap<KeyCode, String>> =
        const { std::cell::RefCell::new(BTreeMap::new()) };
}

fn with_names<R>(f: impl FnOnce(&mut BTreeMap<KeyCode, String>) -> R) -> R {
    #[cfg(not(test))]
    return f(&mut NAMES.write().unwrap_or_else(|e| e.into_inner()));
    #[cfg(test)]
    NAMES.with(|names| f(&mut names.borrow_mut()))
}

/// What the player's layout prints on `key`, if it was learned.
pub fn layout_name(key: KeyCode) -> Option<String> {
    with_names(|names| names.get(&key).cloned())
}

/// The keys named by the character they type, and their QWERTY name. The digits are not: their
/// caps carry the digit on every layout, and they select the hotbar slots.
fn qwerty_name(key: KeyCode) -> Option<&'static str> {
    Some(match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Backquote => "`",
        KeyCode::Backslash => "\\",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Comma => ",",
        KeyCode::Equal => "=",
        KeyCode::Minus => "-",
        KeyCode::Period => ".",
        KeyCode::Quote => "'",
        KeyCode::Semicolon => ";",
        KeyCode::Slash => "/",
        KeyCode::IntlBackslash => "<",
        _ => return None,
    })
}

/// The name of `key` that `logical` (what it typed, without modifiers) tells: the character in
/// capitals, or the accent of a dead key.
fn name_typed(key: KeyCode, logical: &Key) -> Option<String> {
    qwerty_name(key)?;
    let text = match logical {
        Key::Character(text) => text.to_string(),
        Key::Dead(Some(accent)) => accent.to_string(),
        _ => return None,
    };
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() && !c.is_whitespace() => {
            Some(c.to_uppercase().collect())
        }
        _ => None,
    }
}

/// Learns that `key` typed `logical`, without modifiers. Says if a name changed. A name equal to
/// the QWERTY one is forgotten rather than kept: QWERTY players keep no names.
fn learn(key: KeyCode, logical: &Key) -> bool {
    let Some(name) = name_typed(key, logical) else {
        return false;
    };
    with_names(|names| {
        if qwerty_name(key) == Some(name.as_str()) {
            names.remove(&key).is_some()
        } else {
            names.insert(key, name.clone()).as_ref() != Some(&name)
        }
    })
}

/// Learns the names of the keys pressed without a modifier, which would change their character
/// (Shift, AltGr...), and saves them when one changed.
fn learn_key_names(
    mut inputs: MessageReader<KeyboardInput>,
    held: Res<ButtonInput<KeyCode>>,
    paths: Option<Res<GameFolderPaths>>,
    mut learned: ResMut<KeyNamesLearned>,
) {
    let modified = held.any_pressed([
        KeyCode::ShiftLeft,
        KeyCode::ShiftRight,
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::AltLeft,
        KeyCode::AltRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let mut changed = false;
    for input in inputs.read() {
        if !modified && input.state.is_pressed() {
            changed |= learn(input.key_code, &input.logical_key);
        }
    }
    if changed {
        learned.set_changed();
        if let Some(paths) = paths {
            save(&paths);
        }
    }
}

/// Reads the names learned before, from `key_names.ron` in the game folder.
pub fn load(paths: &GameFolderPaths) {
    let path = paths.game_folder_path.join(KEY_NAMES_PATH);
    let Ok(text) = crate::storage::read_to_string(&path) else {
        return;
    };
    match ron::from_str::<BTreeMap<KeyCode, String>>(&text) {
        Ok(read) => with_names(|names| *names = read),
        Err(e) => warn!("{path:?} cannot be read, the keys keep their QWERTY names: {e}"),
    }
}

fn save(paths: &GameFolderPaths) {
    let path = paths.game_folder_path.join(KEY_NAMES_PATH);
    let text = with_names(|names| ron::ser::to_string_pretty(names, Default::default()));
    match text {
        Ok(text) => {
            if let Err(e) = crate::storage::write(&path, text) {
                error!("The key names cannot be saved to {path:?}: {e}");
            }
        }
        Err(e) => error!("The key names cannot be written: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::menus::settings::controls::key_label;

    /// Starts a test with no names learned, and forgets those it learned when it ends, even when
    /// it panics.
    fn no_names() -> impl Drop {
        struct Forget;
        impl Drop for Forget {
            fn drop(&mut self) {
                with_names(BTreeMap::clear);
            }
        }
        with_names(BTreeMap::clear);
        Forget
    }

    fn typed(text: &str) -> Key {
        Key::Character(text.into())
    }

    /// Presses the keys of the top and middle rows of a French AZERTY keyboard.
    fn press_azerty() {
        for (key, text) in [
            (KeyCode::KeyQ, "a"),
            (KeyCode::KeyW, "z"),
            (KeyCode::KeyE, "e"),
            (KeyCode::KeyA, "q"),
            (KeyCode::KeyS, "s"),
            (KeyCode::KeyD, "d"),
            (KeyCode::Semicolon, "m"),
            (KeyCode::Quote, "ù"),
        ] {
            learn(key, &typed(text));
        }
        learn(KeyCode::BracketLeft, &Key::Dead(Some('^')));
    }

    #[test]
    fn a_cap_shows_the_letter_of_the_azerty_layout() {
        let _names = no_names();
        press_azerty();
        assert_eq!(key_label(KeyCode::KeyW), "Z");
        assert_eq!(key_label(KeyCode::KeyA), "Q");
        assert_eq!(key_label(KeyCode::KeyQ), "A");
        assert_eq!(key_label(KeyCode::KeyS), "S");
        assert_eq!(key_label(KeyCode::Semicolon), "M");
        assert_eq!(key_label(KeyCode::Quote), "Ù");
        assert_eq!(key_label(KeyCode::BracketLeft), "^");
        // never pressed: its QWERTY name
        assert_eq!(key_label(KeyCode::KeyX), "X");
        assert_eq!(key_label(KeyCode::Space), "Space");
    }

    #[test]
    fn only_the_keys_typing_a_character_are_learned() {
        let _names = no_names();
        assert!(!learn(KeyCode::Digit1, &typed("&")));
        assert!(!learn(KeyCode::Space, &Key::Space));
        assert!(!learn(
            KeyCode::KeyW,
            &Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified)
        ));
        assert!(!learn(KeyCode::KeyW, &typed("\u{1a}")));
        assert_eq!(key_label(KeyCode::Digit1), "1");
        assert_eq!(key_label(KeyCode::KeyW), "W");
    }

    #[test]
    fn a_qwerty_name_is_forgotten_and_the_names_are_saved() {
        let _names = no_names();
        let dir = std::env::temp_dir().join(format!("rustcraft-key-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        };
        press_azerty();
        // the layout went back to QWERTY for that key
        assert!(learn(KeyCode::KeyW, &typed("w")));
        assert!(!learn(KeyCode::KeyW, &typed("w")));
        save(&paths);
        with_names(BTreeMap::clear);
        load(&paths);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(key_label(KeyCode::KeyW), "W");
        assert_eq!(key_label(KeyCode::KeyQ), "A");
        assert_eq!(layout_name(KeyCode::KeyE), None);
    }
}
