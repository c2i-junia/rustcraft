use bevy::audio::Volume;
use bevy::prelude::*;
use rand::{seq::SliceRandom, Rng};

use super::settings::{AudioSettings, Channel};
use super::sounds::{NamedSounds, Sound, SoundLibrary};

/// Asks for `sound` to be played once.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct PlaySound {
    pub sound: Sound,
    /// Where in the world the sound comes from, heard from the camera. `None` plays it as is,
    /// as the interface and the local player's own steps are.
    pub at: Option<Vec3>,
    /// The speed it plays at, which sets its pitch; `None` picks one in `SPEED_RANGE`.
    pub speed: Option<f32>,
}

impl PlaySound {
    pub fn here(sound: Sound) -> Self {
        Self {
            sound,
            at: None,
            speed: None,
        }
    }

    pub fn at(sound: Sound, position: Vec3) -> Self {
        Self {
            sound,
            at: Some(position),
            speed: None,
        }
    }

    /// `sound` played as is, at `speed`: higher above 1, lower under it.
    pub fn pitched(sound: Sound, speed: f32) -> Self {
        Self {
            sound,
            at: None,
            speed: Some(speed),
        }
    }
}

/// Asks for the sound of the assets named `name` to be played once, heard from `at`: one a mod
/// of the server plays (`ServerToClientMessage::ModSound`), or plays to the local player alone,
/// as is (`ModSoundHere`, `at` `None`). `abyss/seal_open` is the file
/// `sounds/abyss/seal_open.ogg`.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct PlayNamedSound {
    pub name: String,
    pub at: Option<Vec3>,
    pub volume: f32,
    /// The speed it plays at, which sets its pitch; `None` picks one about 1.
    pub pitch: Option<f32>,
}

/// Whether `name` can name a sound of the assets: a path of `[a-z0-9_/]` that is neither empty,
/// nor starts with `/`, nor holds `//`, so that it stays in the sounds folder.
pub fn is_sound_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains("//")
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'/')
}

/// Playback speeds a sound is picked from, which shift its pitch: the same sound played twice
/// in a row does not sound mechanical.
const SPEED_RANGE: std::ops::Range<f32> = 0.92..1.08;

/// Spawns one entity per requested sound, which despawns once the sound has played.
pub fn play_sounds(
    mut commands: Commands,
    mut requests: MessageReader<PlaySound>,
    library: Res<SoundLibrary>,
    settings: Res<AudioSettings>,
) {
    let mut rng = rand::thread_rng();
    for request in requests.read() {
        let volume = settings.volume_of(request.sound.channel());
        if volume <= 0.0 {
            continue;
        }
        let Some(source) = library
            .0
            .get(&request.sound)
            .and_then(|variants| variants.choose(&mut rng))
        else {
            continue;
        };

        let playback = PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(volume))
            .with_speed(request.speed.unwrap_or_else(|| rng.gen_range(SPEED_RANGE)))
            .with_spatial(request.at.is_some());
        let mut entity = commands.spawn((AudioPlayer::new(source.clone()), playback));
        if let Some(position) = request.at {
            entity.insert(Transform::from_translation(position));
        }
    }
}

/// Plays the named sounds asked for, as `play_sounds` plays one heard from a position, on the
/// channel of the effects. A file is loaded the first time its name is asked for, and its handle
/// kept; a name that cannot be one is logged once (and a missing file by the asset server).
pub fn play_named_sounds(
    mut commands: Commands,
    mut requests: MessageReader<PlayNamedSound>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    settings: Res<AudioSettings>,
) {
    let mut rng = rand::thread_rng();
    for request in requests.read() {
        let Some(source) = named.get(&request.name, &asset_server) else {
            continue;
        };
        let Some(volume) = named_volume(settings.volume_of(Channel::Effects), request.volume)
        else {
            continue;
        };
        if request.at.is_some_and(|at| !at.is_finite()) {
            continue;
        }
        let speed = match request.pitch {
            Some(pitch) if pitch.is_finite() => pitch.clamp(0.5, 2.0),
            _ => rng.gen_range(SPEED_RANGE),
        };
        let playback = PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(volume))
            .with_speed(speed)
            .with_spatial(request.at.is_some());
        let mut entity = commands.spawn((AudioPlayer::new(source), playback));
        if let Some(at) = request.at {
            entity.insert(Transform::from_translation(at));
        }
    }
}

/// The volume a named sound asked at `asked` is played at, on a channel of the effects at
/// `effects`: `None` when it is not heard, a NaN of the server's included, which `clamp` keeps.
fn named_volume(effects: f32, asked: f32) -> Option<f32> {
    let volume = effects * asked.clamp(0.0, 1.0);
    (volume > 0.0).then_some(volume)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_sound_of_no_volume_or_of_a_nan_is_not_heard() {
        assert_eq!(named_volume(0.5, 2.0), Some(0.5));
        assert_eq!(named_volume(0.5, 0.5), Some(0.25));
        for asked in [0.0, -1.0, f32::NAN] {
            assert_eq!(named_volume(1.0, asked), None, "{asked}");
        }
        assert_eq!(named_volume(f32::NAN, 1.0), None);
    }

    #[test]
    fn a_sound_name_is_a_plain_path() {
        for ok in ["abyss/seal_open", "ui/depth"] {
            assert!(is_sound_name(ok), "{ok}");
        }
        for bad in ["", "../x", "/abs", "a//b", "A", "a.ogg", "a b"] {
            assert!(!is_sound_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_named_sound_is_loaded_once_and_a_bad_name_never() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_resource::<NamedSounds>();
        let asset_server = app.world().resource::<AssetServer>().clone();
        let mut named = app.world_mut().resource_mut::<NamedSounds>();
        let first = named.get("ui/depth", &asset_server).unwrap();
        let again = named.get("ui/depth", &asset_server).unwrap();
        assert_eq!(first, again);
        assert_eq!(
            asset_server.get_path(&first).unwrap().to_string(),
            "sounds/ui/depth.ogg"
        );
        assert!(named.get("../secret", &asset_server).is_none());
        assert!(named.get("../secret", &asset_server).is_none());
    }
}
