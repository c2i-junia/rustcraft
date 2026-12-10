//! The volumes the player chose. The client saves them (`client/src/audio/settings.rs`).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// A volume the player sets. Every sound plays on `Effects`, `Interface` or `Weather`, and the
/// music on `Music`, scaled by `Master`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Master,
    Effects,
    Interface,
    /// The rain, the wind and the thunder: long and loud, so they have a volume of their own.
    Weather,
    /// The pieces of music (`audio::music`).
    Music,
}

impl Channel {
    pub const ALL: [Channel; 5] = [
        Channel::Master,
        Channel::Effects,
        Channel::Interface,
        Channel::Weather,
        Channel::Music,
    ];

    /// The key of its name in the language files.
    pub fn lang_key(self) -> &'static str {
        match self {
            Channel::Master => "audio.master",
            Channel::Effects => "audio.effects",
            Channel::Interface => "audio.interface",
            Channel::Weather => "audio.weather",
            Channel::Music => "audio.music",
        }
    }
}

/// Volumes from 0 (muted) to 1 (as the file is).
#[derive(Resource, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct AudioSettings {
    pub master: f32,
    pub effects: f32,
    pub interface: f32,
    pub weather: f32,
    /// Under half at first: the music stays behind the sounds of the world.
    pub music: f32,
}

/// The master volume before the player sets one: a little under full, so that the player can
/// still raise the game over the other sounds of the machine.
pub const DEFAULT_MASTER_VOLUME: f32 = 0.7;

/// The volume of the music before the player sets one.
pub const DEFAULT_MUSIC_VOLUME: f32 = 0.4;

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master: DEFAULT_MASTER_VOLUME,
            effects: 1.0,
            interface: 1.0,
            weather: 1.0,
            music: DEFAULT_MUSIC_VOLUME,
        }
    }
}

impl AudioSettings {
    pub fn get(&self, channel: Channel) -> f32 {
        match channel {
            Channel::Master => self.master,
            Channel::Effects => self.effects,
            Channel::Interface => self.interface,
            Channel::Weather => self.weather,
            Channel::Music => self.music,
        }
    }

    /// The volume a sound of `channel` plays at.
    pub fn volume_of(&self, channel: Channel) -> f32 {
        self.master * self.get(channel)
    }

    /// Sets the volume of `channel`, within 0 and 1.
    pub fn set(&mut self, channel: Channel, volume: f32) {
        let slot = match channel {
            Channel::Master => &mut self.master,
            Channel::Effects => &mut self.effects,
            Channel::Interface => &mut self.interface,
            Channel::Weather => &mut self.weather,
            Channel::Music => &mut self.music,
        };
        *slot = volume.clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_is_scaled_by_the_master_volume() {
        let settings = AudioSettings {
            master: 0.5,
            effects: 0.4,
            interface: 1.0,
            weather: 0.6,
            music: 0.8,
        };
        assert!((settings.volume_of(Channel::Effects) - 0.2).abs() < 1e-6);
        assert!((settings.volume_of(Channel::Music) - 0.4).abs() < 1e-6);
        assert_eq!(settings.volume_of(Channel::Interface), 0.5);
        assert!((settings.volume_of(Channel::Weather) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn setting_a_volume_clamps_it() {
        let mut settings = AudioSettings::default();
        for (volume, expected) in [(1.4, 1.0), (-0.1, 0.0), (0.55, 0.55)] {
            settings.set(Channel::Effects, volume);
            assert_eq!(settings.effects, expected);
            settings.set(Channel::Weather, volume);
            assert_eq!(settings.weather, expected);
            settings.set(Channel::Music, volume);
            assert_eq!(settings.music, expected);
        }
    }
}
