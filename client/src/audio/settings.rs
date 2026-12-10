//! The volumes the player chose (`rc_audio::settings`), saved in `audio.ron` in the game folder.

use bevy::prelude::*;
use ron::{from_str, ser::PrettyConfig};
use shared::GameFolderPaths;

pub use rc_audio::settings::{AudioSettings, Channel};

use crate::constants::AUDIO_SETTINGS_PATH;

/// The saved settings, or the default ones when none were saved or the file cannot be read.
pub fn load_audio_settings(paths: &GameFolderPaths) -> AudioSettings {
    let path = paths.game_folder_path.join(AUDIO_SETTINGS_PATH);
    crate::storage::read_to_string(&path)
        .ok()
        .and_then(|content| from_str(&content).ok())
        .unwrap_or_default()
}

/// Writes the settings to `audio.ron` in the game folder.
pub fn write_audio_settings(settings: &AudioSettings, paths: &GameFolderPaths) {
    let path = paths.game_folder_path.join(AUDIO_SETTINGS_PATH);
    let serialized = match ron::ser::to_string_pretty(settings, PrettyConfig::new()) {
        Ok(serialized) => serialized,
        Err(e) => {
            error!("Failed to serialize the audio settings: {e}");
            return;
        }
    };
    match crate::storage::write(&path, serialized) {
        Ok(()) => info!("Audio settings saved to {path:?}"),
        Err(e) => error!("Failed to save the audio settings to {path:?}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_audio::settings::DEFAULT_MUSIC_VOLUME;
    use std::fs;

    #[test]
    fn saved_settings_are_loaded_back_from_the_game_folder() {
        let dir = std::env::temp_dir().join(format!("rustcraft-audio-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        };
        assert_eq!(load_audio_settings(&paths), AudioSettings::default());

        let settings = AudioSettings {
            master: 0.3,
            effects: 0.6,
            interface: 0.0,
            weather: 0.25,
            music: 0.35,
        };
        write_audio_settings(&settings, &paths);

        let reloaded = load_audio_settings(&paths);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(reloaded, settings);
    }

    #[test]
    fn an_old_audio_file_still_loads() {
        let dir = std::env::temp_dir().join(format!("rustcraft-old-audio-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let paths = GameFolderPaths {
            game_folder_path: dir.clone(),
            assets_folder_path: dir.join("assets"),
        };
        fs::write(dir.join(AUDIO_SETTINGS_PATH), "(master: 0.7)").unwrap();
        let loaded = load_audio_settings(&paths);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            loaded,
            AudioSettings {
                master: 0.7,
                ..default()
            }
        );
        // the weather, which came later, at full volume, and the music at its default
        assert_eq!(loaded.weather, 1.0);
        assert_eq!(loaded.music, DEFAULT_MUSIC_VOLUME);
    }
}
