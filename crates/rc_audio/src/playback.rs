use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::world::MobKind;

use super::decoded::DecodedSounds;
use super::mix::{gain_of_db, Bus};
use super::settings::{AudioSettings, Channel};
use super::sounds::{CreatureCall, NamedSounds, Sound, SoundLibrary};
use super::voices::{Duck, Ducking, Voice};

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

/// Playback speeds a sound is picked from, which shift its pitch, and the range of the volume
/// it is weighed by, in dB: the same sound played twice in a row does not sound mechanical. A
/// few percent is enough to hide a repeat; more makes the blows and the steps sound out of tune.
const SPEED_RANGE: std::ops::Range<f32> = 0.96..1.04;
const VOLUME_RANGE_DB: std::ops::Range<f32> = -2.0..2.0;

/// The gain of the sounds the player makes itself, played as is (its steps, its mining, its
/// hurts): they are right at the ear, where a sound of the world two blocks away (the reference
/// distance of the mix) is at its full volume, so they are softened to sit among them.
pub const PLAYER_GAIN: f32 = 0.65;

/// The least time between two clicks of the interface: a click on each of several widgets
/// activated at once, or a key held on a slider, would rattle.
const CLICK_INTERVAL_SECS: f32 = 0.05;

/// The most sounds started in a frame, and the most heard from a place playing at once. A
/// minigame that clears its arena changes hundreds of blocks in one tick: as many sounds at
/// once are only noise, and mixing them starves the audio thread.
const MAX_STARTED_PER_FRAME: usize = 8;
const MAX_PLAYING: usize = 32;

/// How near a fight must be for the music to give way to it (`voices::Duck::Combat`), and a
/// blast, in blocks.
const COMBAT_REACH: f32 = 12.0;
const BLAST_REACH: f32 = 32.0;

/// The name of the sound of a blast (`world::tnt`).
const BLAST_SOUND: &str = "tnt/explode";

/// The name of the sound of a Tesla coil's arc (the client's `world::power`).
pub const ZAP_SOUND: &str = "power/zap";

/// A sound played once, heard from a place: those `MAX_PLAYING` counts.
#[derive(Component)]
pub struct OneShot;

/// The sounds that sound alike, of which only a few play at once: eight blocks broken in one
/// frame are heard as three, the nearest.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Break,
    Dig,
    Place,
    Step,
    Critical,
    Sweep,
    Swing,
    Impact,
    ArrowHit,
    /// What creatures of one kind say: two of a kind at most.
    Creature(MobKind),
    Blast,
    /// The arcs of the Tesla coils.
    Zap,
}

impl Family {
    pub fn of(sound: Sound) -> Option<Self> {
        Some(match sound {
            Sound::Break(_) => Self::Break,
            Sound::Dig(_) => Self::Dig,
            Sound::Place(_) => Self::Place,
            Sound::Step(_) => Self::Step,
            Sound::CriticalHit => Self::Critical,
            Sound::Sweep => Self::Sweep,
            Sound::Swing(_) => Self::Swing,
            Sound::Impact(_) => Self::Impact,
            Sound::ArrowHitBlock | Sound::ArrowHitCreature | Sound::ArrowHitPlayer => {
                Self::ArrowHit
            }
            Sound::Creature(kind, _) => Self::Creature(kind),
            _ => return None,
        })
    }

    fn of_name(name: &str) -> Option<Self> {
        match name {
            BLAST_SOUND => Some(Self::Blast),
            ZAP_SOUND => Some(Self::Zap),
            _ => None,
        }
    }

    /// The most of the family that play at once.
    pub fn cap(self) -> usize {
        match self {
            Self::Break | Self::Step | Self::ArrowHit => 3,
            _ => 2,
        }
    }
}

/// The bus a sound plays on.
pub fn bus_of(sound: Sound) -> Bus {
    match sound.channel() {
        Channel::Interface => Bus::Interface,
        Channel::Music => Bus::Music,
        Channel::Weather => Bus::Ambience,
        Channel::Effects | Channel::Master => match sound {
            Sound::Creature(..) | Sound::WolfBite | Sound::MobSplash => Bus::Creatures,
            _ => Bus::Effects,
        },
    }
}

/// The ducking a sound brings when it is heard near enough (`OneShots::play`), if any.
fn duck_of(sound: Sound) -> Option<Duck> {
    let fight = matches!(
        sound,
        Sound::CriticalHit
            | Sound::Sweep
            | Sound::Impact(_)
            | Sound::GuardClash
            | Sound::GuardBreak
            | Sound::WolfBite
            | Sound::Hurt
            | Sound::Creature(_, CreatureCall::Attack)
    );
    fight.then_some(Duck::Combat)
}

/// Which of `count` variants to play, never `last` again when there are others.
fn pick_variant(count: usize, last: Option<usize>, rng: &mut impl Rng) -> usize {
    match last {
        Some(last) if count > 1 && last < count => {
            let pick = rng.gen_range(0..count - 1);
            if pick >= last {
                pick + 1
            } else {
                pick
            }
        }
        _ => rng.gen_range(0..count.max(1)),
    }
}

/// A sound to play once.
struct Asked {
    source: Handle<AudioSource>,
    playback: PlaybackSettings,
    at: Option<Vec3>,
    bus: Bus,
    family: Option<Family>,
    duck: Option<Duck>,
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

/// Which of the sounds asked in a frame their families leave room for, `playing` of each
/// playing already: the nearest of each, those played as is first. In the order asked.
fn within_families(
    asked: &[(Option<Vec3>, Option<Family>)],
    ear: Vec3,
    mut playing: HashMap<Family, usize>,
) -> Vec<usize> {
    let distance = |index: &usize| asked[*index].0.map_or(0.0, |at| at.distance_squared(ear));
    let mut nearest: Vec<usize> = (0..asked.len()).collect();
    nearest.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
    let mut kept: Vec<usize> = nearest
        .into_iter()
        .filter(|index| {
            let Some(family) = asked[*index].1 else {
                return true;
            };
            let count = playing.entry(family).or_default();
            *count += 1;
            *count <= family.cap()
        })
        .collect();
    kept.sort_unstable();
    kept
}

/// Starts the sounds played once.
#[derive(SystemParam)]
pub struct OneShots<'w, 's> {
    commands: Commands<'w, 's>,
    sources: Res<'w, Assets<AudioSource>>,
    decoded: ResMut<'w, DecodedSounds>,
    ducking: Option<ResMut<'w, Ducking>>,
    playing: Query<'w, 's, (), With<OneShot>>,
    families: Query<'w, 's, &'static Family>,
    listener: Query<'w, 's, &'static GlobalTransform, With<SpatialListener>>,
}

impl OneShots<'_, '_> {
    /// Spawns one entity per sound of `asked` that is played, which despawns once the sound
    /// has played: all of them, or the nearest ones when they are too many, of all or of their
    /// family.
    fn play(&mut self, asked: Vec<Asked>) {
        if asked.is_empty() {
            return;
        }
        let ear = self
            .listener
            .iter()
            .next()
            .map_or(Vec3::ZERO, GlobalTransform::translation);
        let mut playing = HashMap::new();
        for family in &self.families {
            *playing.entry(*family).or_default() += 1;
        }
        let kinds: Vec<_> = asked.iter().map(|sound| (sound.at, sound.family)).collect();
        let kept = within_families(&kinds, ear, playing);
        let mut asked: Vec<Option<Asked>> = asked.into_iter().map(Some).collect();
        let positions: Vec<_> = kept.iter().map(|index| kinds[*index].0).collect();
        let mut played: Vec<usize> = heard(&positions, ear, MAX_STARTED_PER_FRAME)
            .into_iter()
            .map(|index| kept[index])
            .collect();
        played.sort_unstable();
        let mut room_from_a_place = MAX_PLAYING.saturating_sub(self.playing.iter().len());
        for index in played {
            let Some(Asked {
                source,
                playback,
                at,
                bus,
                family,
                duck,
            }) = asked[index].take()
            else {
                continue;
            };
            if at.is_some() {
                if room_from_a_place == 0 {
                    continue;
                }
                room_from_a_place -= 1;
            }
            let distance = at.map_or(0.0, |at| at.distance(ear));
            if let (Some(duck), Some(ducking)) = (duck, self.ducking.as_mut()) {
                let reach = match duck {
                    Duck::Blast => BLAST_REACH,
                    Duck::Combat => COMBAT_REACH,
                };
                if distance <= reach {
                    ducking.trigger(duck);
                }
            }
            let decoded = self.decoded.get(&source, &self.sources);
            let mut entity = self.commands.spawn((
                Voice {
                    file: source,
                    decoded,
                    bus,
                },
                playback,
            ));
            if let Some(position) = at {
                entity.insert((Transform::from_translation(position), OneShot));
            }
            if let Some(family) = family {
                entity.insert(family);
            }
        }
    }
}

/// The volume a sound of `channel` asked at `volume` is played at: varied by a little for the
/// sounds of the world, and softened for those the player makes, played as is.
fn varied_volume(volume: f32, channel: Channel, here: bool, rng: &mut impl Rng) -> f32 {
    match channel {
        Channel::Effects | Channel::Weather | Channel::Master => {
            let player = if here { PLAYER_GAIN } else { 1.0 };
            volume * player * gain_of_db(rng.gen_range(VOLUME_RANGE_DB))
        }
        Channel::Interface | Channel::Music => volume,
    }
}

/// Plays the sounds asked for.
pub fn play_sounds(
    mut requests: MessageReader<PlaySound>,
    library: Res<SoundLibrary>,
    settings: Res<AudioSettings>,
    time: Res<Time<Real>>,
    mut last_variants: Local<HashMap<Sound, usize>>,
    mut last_click: Local<Option<f32>>,
    mut one_shots: OneShots,
) {
    let mut rng = rand::thread_rng();
    let now = time.elapsed_secs();
    let mut asked = Vec::new();
    for request in requests.read() {
        let channel = request.sound.channel();
        let volume = settings.volume_of(channel);
        if volume <= 0.0 {
            continue;
        }
        if request.sound == Sound::Click && request.at.is_none() {
            if last_click.is_some_and(|last| now - last < CLICK_INTERVAL_SECS) {
                continue;
            }
            *last_click = Some(now);
        }
        let Some(variants) = library.0.get(&request.sound).filter(|v| !v.is_empty()) else {
            continue;
        };
        let last = last_variants.get(&request.sound).copied();
        let pick = pick_variant(variants.len(), last, &mut rng);
        last_variants.insert(request.sound, pick);

        let volume = varied_volume(volume, channel, request.at.is_none(), &mut rng);
        let playback = PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(volume))
            .with_speed(request.speed.unwrap_or_else(|| rng.gen_range(SPEED_RANGE)))
            .with_spatial(request.at.is_some());
        asked.push(Asked {
            source: variants[pick].clone(),
            playback,
            at: request.at,
            bus: bus_of(request.sound),
            family: Family::of(request.sound),
            duck: duck_of(request.sound),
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
        let volume = varied_volume(volume, Channel::Effects, request.at.is_none(), &mut rng);
        let playback = PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(volume))
            .with_speed(speed)
            .with_spatial(request.at.is_some());
        let blast = request.name == BLAST_SOUND;
        asked.push(Asked {
            source,
            playback,
            at: request.at,
            bus: if request.name.starts_with("mob/") {
                Bus::Creatures
            } else {
                Bus::Effects
            },
            family: Family::of_name(&request.name),
            duck: blast.then_some(Duck::Blast),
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
        let file = shared::paths::source_assets().join("sounds/ui/click.ogg");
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

    #[test]
    fn of_a_family_only_the_nearest_few_play_and_others_all() {
        let ear = Vec3::ZERO;
        let at = |x: f32| Some(Vec3::new(x, 0.0, 0.0));
        let breaking = Some(Family::Break);
        let asked = [
            (at(9.0), breaking),
            (at(2.0), breaking),
            (at(5.0), None),
            (at(7.0), breaking),
            (at(1.0), breaking),
            (at(3.0), breaking),
        ];
        assert_eq!(within_families(&asked, ear, HashMap::new()), [1, 2, 4, 5]);
        // two already play: one more
        let playing = [(Family::Break, 2)].into_iter().collect();
        assert_eq!(within_families(&asked, ear, playing), [2, 4]);
        assert_eq!(Family::of(Sound::CriticalHit).unwrap().cap(), 2);
    }

    #[test]
    fn a_sound_of_several_variants_never_plays_the_same_twice_in_a_row() {
        let mut rng = rand::thread_rng();
        for count in [2, 3, 5] {
            let mut last = None;
            let mut seen = vec![false; count];
            for _ in 0..200 {
                let pick = pick_variant(count, last, &mut rng);
                assert!(pick < count);
                assert_ne!(Some(pick), last);
                seen[pick] = true;
                last = Some(pick);
            }
            assert!(seen.iter().all(|seen| *seen), "{count}");
        }
        assert_eq!(pick_variant(1, Some(0), &mut rng), 0);
        // fewer variants than before (a pack changed): still one of them
        assert!(pick_variant(2, Some(4), &mut rng) < 2);
    }

    #[test]
    fn the_player_sounds_are_softened_and_the_world_varies_by_a_little() {
        let mut rng = rand::thread_rng();
        for _ in 0..100 {
            let world = varied_volume(1.0, Channel::Effects, false, &mut rng);
            assert!((gain_of_db(-2.0)..=gain_of_db(2.0)).contains(&world));
            let own = varied_volume(1.0, Channel::Effects, true, &mut rng);
            assert!(own <= PLAYER_GAIN * gain_of_db(2.0) && own >= PLAYER_GAIN * gain_of_db(-2.0));
        }
        assert_eq!(varied_volume(0.7, Channel::Interface, true, &mut rng), 0.7);
        assert_eq!(bus_of(Sound::Click), Bus::Interface);
        assert_eq!(bus_of(Sound::Rain), Bus::Ambience);
        assert_eq!(bus_of(Sound::Victory), Bus::Music);
        assert_eq!(
            bus_of(Sound::Creature(MobKind::Gnawer, CreatureCall::Cry)),
            Bus::Creatures
        );
        assert_eq!(bus_of(Sound::CriticalHit), Bus::Effects);
    }

    #[test]
    fn clicks_of_the_interface_come_one_at_a_time() {
        let mut app = app();
        for _ in 0..5 {
            app.world_mut().write_message(PlaySound::here(Sound::Click));
        }
        app.update();
        assert_eq!(started(&mut app), 1);
    }

    #[test]
    fn a_burst_of_one_family_plays_its_nearest_few() {
        let mut app = app();
        let breaking = Sound::Break(super::super::sounds::SoundMaterial::Stone);
        let click = app.world().resource::<SoundLibrary>().0[&Sound::Click].clone();
        app.world_mut()
            .resource_mut::<SoundLibrary>()
            .0
            .insert(breaking, click);
        for x in 0..8 {
            let at = Vec3::new(x as f32, 0.0, 0.0);
            app.world_mut().write_message(PlaySound::at(breaking, at));
        }
        app.update();
        assert_eq!(started(&mut app), Family::Break.cap());
        let mut families = app.world_mut().query::<(&Family, &Transform)>();
        let mut xs: Vec<f32> = families
            .iter(app.world())
            .map(|(_, transform)| transform.translation.x)
            .collect();
        xs.sort_by(f32::total_cmp);
        assert_eq!(xs, [0.0, 1.0, 2.0]);
    }

    #[test]
    fn a_burst_of_zaps_plays_its_nearest_few() {
        let mut app = app();
        app.add_message::<PlayNamedSound>()
            .init_resource::<NamedSounds>()
            .add_systems(Update, play_named_sounds);
        let zap = Family::of_name(ZAP_SOUND).expect("the zaps are a family");
        for x in 0..zap.cap() * 4 {
            app.world_mut().write_message(PlayNamedSound {
                name: ZAP_SOUND.to_string(),
                at: Some(Vec3::new(x as f32, 0.0, 0.0)),
                volume: 1.0,
                pitch: None,
            });
        }
        app.update();
        assert_eq!(started(&mut app), zap.cap());
    }
}
