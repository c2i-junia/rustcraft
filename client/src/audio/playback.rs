use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::{seq::SliceRandom, Rng};

use super::decoded::DecodedSounds;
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

/// The most sounds started in a frame, and the most heard from a place playing at once. A
/// minigame that clears its arena changes hundreds of blocks in one tick: as many sounds at
/// once are only noise, and mixing them starves the audio thread.
const MAX_STARTED_PER_FRAME: usize = 8;
const MAX_PLAYING: usize = 32;

/// A sound played once, heard from a place: those `MAX_PLAYING` counts.
#[derive(Component)]
pub struct OneShot;

/// A sound to play once.
struct Asked {
    source: Handle<AudioSource>,
    playback: PlaybackSettings,
    at: Option<Vec3>,
}

/// Which of the sounds asked in a frame are played, given where each comes from, when only
/// `room` may start: the nearest to `ear`, those played as is first.
fn heard(asked: &[Option<Vec3>], ear: Vec3, room: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..asked.len()).collect();
    if asked.len() > room {
        let distance = |index: &usize| asked[*index].map_or(0.0, |at| at.distance_squared(ear));
        indices.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        indices.truncate(room);
    }
    indices
}

/// Starts the sounds played once.
#[derive(SystemParam)]
pub struct OneShots<'w, 's> {
    commands: Commands<'w, 's>,
    sources: Res<'w, Assets<AudioSource>>,
    decoded: ResMut<'w, DecodedSounds>,
    playing: Query<'w, 's, (), With<OneShot>>,
    listener: Query<'w, 's, &'static GlobalTransform, With<SpatialListener>>,
}

impl OneShots<'_, '_> {
    /// Spawns one entity per sound of `asked` that is played, which despawns once the sound
    /// has played: all of them, or the nearest ones when they are too many.
    fn play(&mut self, mut asked: Vec<Asked>) {
        if asked.is_empty() {
            return;
        }
        let ear = self
            .listener
            .iter()
            .next()
            .map_or(Vec3::ZERO, GlobalTransform::translation);
        let positions: Vec<_> = asked.iter().map(|sound| sound.at).collect();
        let mut room_from_a_place = MAX_PLAYING.saturating_sub(self.playing.iter().len());
        let mut played = heard(&positions, ear, MAX_STARTED_PER_FRAME);
        // from the last, so that taking one out moves none of those left to take
        played.sort_unstable_by(|a, b| b.cmp(a));
        for index in played {
            let Asked {
                source,
                playback,
                at,
            } = asked.swap_remove(index);
            if at.is_some() {
                if room_from_a_place == 0 {
                    continue;
                }
                room_from_a_place -= 1;
            }
            let mut entity = match self.decoded.get(&source, &self.sources) {
                Some(decoded) => self.commands.spawn((AudioPlayer(decoded), playback)),
                None => self.commands.spawn((AudioPlayer::new(source), playback)),
            };
            if let Some(position) = at {
                entity.insert((Transform::from_translation(position), OneShot));
            }
        }
    }
}

/// Plays the sounds asked for.
pub fn play_sounds(
    mut requests: MessageReader<PlaySound>,
    library: Res<SoundLibrary>,
    settings: Res<AudioSettings>,
    mut one_shots: OneShots,
) {
    let mut rng = rand::thread_rng();
    let mut asked = Vec::new();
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
        asked.push(Asked {
            source: source.clone(),
            playback,
            at: request.at,
        });
    }
    one_shots.play(asked);
}

/// Plays the named sounds asked for, as `play_sounds` plays one heard from a position, on the
/// channel of the effects. A file is loaded the first time its name is asked for, and its handle
/// kept; a name that cannot be one is logged once (and a missing file by the asset server).
pub fn play_named_sounds(
    mut requests: MessageReader<PlayNamedSound>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    settings: Res<AudioSettings>,
    mut one_shots: OneShots,
) {
    let mut rng = rand::thread_rng();
    let mut asked = Vec::new();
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
        asked.push(Asked {
            source,
            playback,
            at: request.at,
        });
    }
    one_shots.play(asked);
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
    fn too_many_sounds_at_once_leave_the_nearest() {
        let ear = Vec3::new(10.0, 0.0, 0.0);
        let at = |x: f32| Some(Vec3::new(x, 0.0, 0.0));
        let asked = [at(50.0), at(11.0), None, at(-30.0), at(9.0)];
        assert_eq!(heard(&asked, ear, 5), [0, 1, 2, 3, 4]);
        assert_eq!(heard(&asked, ear, 9), [0, 1, 2, 3, 4]);
        // The one played as is, then the two nearest
        let mut nearest = heard(&asked, ear, 3);
        nearest.sort_unstable();
        assert_eq!(nearest, [1, 2, 4]);
        assert!(heard(&asked, ear, 0).is_empty());
    }

    /// An app that plays the sounds asked for, all of them `Sound::Click`, from one file.
    fn app() -> App {
        use super::super::decoded::DecodedSound;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_asset::<DecodedSound>()
            .init_resource::<DecodedSounds>()
            .init_resource::<AudioSettings>()
            .add_message::<PlaySound>()
            .add_systems(Update, play_sounds);
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/sounds/ui/click.ogg");
        let click = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource {
                bytes: std::fs::read(file).unwrap().into(),
            });
        app.insert_resource(SoundLibrary(
            [(Sound::Click, vec![click])].into_iter().collect(),
        ));
        app
    }

    /// The sounds started, from their file or from their samples.
    fn started(app: &mut App) -> usize {
        let mut players = app.world_mut().query::<&PlaybackSettings>();
        players.iter(app.world()).count()
    }

    #[test]
    fn a_burst_of_sounds_starts_a_few_and_no_more_than_may_play_at_once() {
        let mut app = app();
        for _ in 0..600 {
            let at = Vec3::new(3.0, 0.0, 0.0);
            app.world_mut()
                .write_message(PlaySound::at(Sound::Click, at));
        }
        app.update();
        assert_eq!(started(&mut app), MAX_STARTED_PER_FRAME);

        // Burst after burst, those heard from a place stop at `MAX_PLAYING`; one played as
        // is, as the interface's are, is still heard
        for _ in 0..10 {
            for _ in 0..20 {
                app.world_mut()
                    .write_message(PlaySound::at(Sound::Click, Vec3::ZERO));
            }
            app.update();
        }
        assert_eq!(started(&mut app), MAX_PLAYING);
        app.world_mut().write_message(PlaySound::here(Sound::Click));
        app.update();
        assert_eq!(started(&mut app), MAX_PLAYING + 1);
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
