//! The sounds of the game as entities, played through the mix (`mix`). A `Voice` is to the mix
//! what Bevy's `AudioPlayer` is to its own output, read with Bevy's `PlaybackSettings`: once
//! its file is loaded the voice starts and gets a `VoiceSink`, through which the game sets its
//! volume, its pitch and its pause; a voice heard from a place (`PlaybackSettings::spatial`) is
//! placed between the ears each frame from its `GlobalTransform`. The mix itself is one sound
//! Bevy plays (`MixMaster`), which the global volume weighs.

use std::sync::Arc;

use bevy::audio::{AudioSinkPlayback, GlobalVolume, PlaybackMode, Volume};
use bevy::prelude::*;
use bevy::tasks::IoTaskPool;
use bevy::transform::TransformSystems;

use super::decoded::DecodedSound;
use super::mix::{gain_of_db, Bus, Feed, MixBus, Mixer, Placement, VoiceControl, VoiceStart};

/// A sound to play through the mix: its file, its samples when they are decoded
/// (`decoded::DecodedSounds`), and its bus.
#[derive(Component, Clone, Debug)]
#[require(PlaybackSettings)]
pub struct Voice {
    pub file: Handle<AudioSource>,
    pub decoded: Option<Handle<DecodedSound>>,
    pub bus: Bus,
}

impl Voice {
    pub fn new(file: Handle<AudioSource>, bus: Bus) -> Self {
        Self {
            file,
            decoded: None,
            bus,
        }
    }
}

/// The control of a voice that plays. Dropping it, as its entity despawns, stops the voice.
#[derive(Component, Debug)]
pub struct VoiceSink {
    control: Arc<VoiceControl>,
}

impl VoiceSink {
    /// Read back by the tests.
    #[cfg(test)]
    pub fn volume(&self) -> Volume {
        Volume::Linear(self.control.volume())
    }

    pub fn set_volume(&mut self, volume: Volume) {
        self.control.set_volume(volume.to_linear());
    }

    pub fn set_speed(&self, speed: f32) {
        self.control.set_speed(speed);
    }

    pub fn play(&self) {
        self.control.play();
    }

    pub fn pause(&self) {
        self.control.pause();
    }

    pub fn is_paused(&self) -> bool {
        self.control.is_paused()
    }

    /// Whether the voice is over.
    pub fn empty(&self) -> bool {
        self.control.is_finished()
    }

    /// Where the voice is heard from now.
    #[cfg(test)]
    /// Read back by the tests.
    #[cfg(test)]
    pub fn placement(&self) -> Placement {
        self.control.placement()
    }
}

impl Drop for VoiceSink {
    fn drop(&mut self) {
        self.control.stop();
    }
}

/// The entity Bevy plays the mix from.
#[derive(Component)]
pub struct MixMaster;

pub fn voices_plugin(app: &mut App) {
    let (mixer, output) = Mixer::new();
    let mix = app
        .world_mut()
        .resource_mut::<Assets<MixBus>>()
        .add(MixBus::new(output));
    app.insert_resource(mixer)
        .init_resource::<Ducking>()
        .add_systems(Startup, move |mut commands: Commands| {
            commands.spawn((
                Name::new("Mix"),
                AudioPlayer(mix.clone()),
                PlaybackSettings::ONCE,
                MixMaster,
            ));
        })
        .add_systems(
            PostUpdate,
            (start_voices, place_voices, end_voices, drive_buses)
                .chain()
                .after(TransformSystems::Propagate),
        )
        .add_systems(Last, follow_global_volume);
}

/// Where the ears are and which way is their right: the `SpatialListener` (the camera of the
/// player, never that of a portal).
fn ears(listener: &Query<&GlobalTransform, With<SpatialListener>>) -> Option<(Vec3, Vec3)> {
    listener
        .iter()
        .next()
        .map(|ears| (ears.translation(), ears.right().as_vec3()))
}

/// Where a voice at `at` is heard from: in the middle when there are no ears.
fn placement(ears: Option<(Vec3, Vec3)>, at: Vec3) -> Placement {
    ears.map_or(Placement::CENTRE, |(ears, right)| {
        Placement::of(ears, right, at)
    })
}

/// Starts the voices whose sound is loaded. A voice whose samples are not decoded yet plays from
/// its file, which is opened on the async compute pool: reading its container and readying its
/// codec took up to 17 ms of a frame on the main thread. Its sink is there at once, and what is
/// set on it holds once it plays. One whose file cannot load is over at once, as `end_voices`
/// ends a voice played to its end: a one-shot of a sound the game lacks would otherwise wait for
/// good, counted among those playing (`playback::MAX_PLAYING`).
#[allow(clippy::type_complexity)]
pub fn start_voices(
    mut commands: Commands,
    mixer: Option<Res<Mixer>>,
    asset_server: Res<AssetServer>,
    files: Res<Assets<AudioSource>>,
    decoded: Res<Assets<DecodedSound>>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    voices: Query<
        (Entity, &Voice, &PlaybackSettings, Option<&GlobalTransform>),
        Without<VoiceSink>,
    >,
) {
    let Some(mixer) = mixer else {
        return;
    };
    let ears = ears(&listener);
    for (entity, voice, settings, transform) in &voices {
        let decoded = voice
            .decoded
            .as_ref()
            .and_then(|handle| decoded.get(handle));
        let (feed, from_file): (Box<dyn Feed>, _) = match (decoded, files.get(&voice.file)) {
            (Some(decoded), _) => (Box::new(decoded.clone()), false),
            (None, Some(file)) => (Box::new(file.clone()), true),
            (None, None) => {
                if asset_server.load_state(&voice.file).is_failed() {
                    end(&mut commands, entity, settings.mode);
                }
                continue;
            }
        };
        let volume = if settings.muted {
            0.0
        } else {
            settings.volume.to_linear()
        };
        let control = Arc::new(VoiceControl::new(volume, settings.speed, settings.paused));
        if settings.spatial {
            let at = transform.map_or(Vec3::ZERO, GlobalTransform::translation);
            control.place(placement(ears, at));
        }
        let bus = voice.bus;
        let looped = matches!(settings.mode, PlaybackMode::Loop);
        let start = {
            let control = control.clone();
            move || VoiceStart {
                source: feed.open(),
                feed,
                bus,
                looped,
                control,
            }
        };
        if from_file {
            let mixer = Mixer::clone(&mixer);
            IoTaskPool::get()
                .spawn(async move { mixer.play(start()) })
                .detach();
        } else {
            mixer.play(start());
        }
        commands.entity(entity).insert(VoiceSink { control });
    }
}

/// Places the voices heard from a place between the ears, as they and the ears move.
fn place_voices(
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    voices: Query<(&VoiceSink, &PlaybackSettings, &GlobalTransform)>,
) {
    let ears = ears(&listener);
    for (sink, settings, transform) in &voices {
        if settings.spatial {
            sink.control.place(placement(ears, transform.translation()));
        }
    }
}

/// Despawns the voices played to their end, or takes their sound off, as their mode says.
fn end_voices(mut commands: Commands, voices: Query<(Entity, &VoiceSink, &PlaybackSettings)>) {
    for (entity, sink, settings) in &voices {
        if sink.empty() {
            end(&mut commands, entity, settings.mode);
        }
    }
}

/// Ends the voice of `entity`, played in `mode`: despawns it, or takes its sound off.
fn end(commands: &mut Commands, entity: Entity, mode: PlaybackMode) {
    match mode {
        PlaybackMode::Despawn => {
            commands.entity(entity).try_despawn();
        }
        PlaybackMode::Remove => {
            commands
                .entity(entity)
                .remove::<(Voice, VoiceSink, PlaybackSettings)>();
        }
        PlaybackMode::Once | PlaybackMode::Loop => {}
    }
}

/// Weighs the whole mix by the global volume, after its limiter: Bevy weighs a sound by it only
/// as it starts, and the mix starts once.
fn follow_global_volume(
    global: Res<GlobalVolume>,
    mut master: Query<&mut AudioSink, With<MixMaster>>,
) {
    for mut sink in &mut master {
        if sink.volume() != global.volume {
            sink.set_volume(global.volume);
        }
    }
}

/// What lowers the beds of the mix for a moment, so that what matters is heard through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duck {
    /// A blast or a close thunder: the ambience and the music give way.
    Blast,
    /// A fight close by: the music gives way, the ambience a little.
    Combat,
}

impl Duck {
    /// How long the ducking holds after its last cause, in seconds.
    fn hold(self) -> f32 {
        match self {
            Duck::Blast => 1.5,
            Duck::Combat => 2.0,
        }
    }

    /// How much it lowers `bus`, in dB.
    fn depth(self, bus: Bus) -> f32 {
        match (self, bus) {
            (Duck::Blast, Bus::Ambience | Bus::Music) => -6.0,
            (Duck::Combat, Bus::Music) => -4.0,
            (Duck::Combat, Bus::Ambience) => -2.0,
            _ => 0.0,
        }
    }

    const ALL: [Duck; 2] = [Duck::Blast, Duck::Combat];
}

/// Seconds for a bus to go most of the way down as a ducking starts, and back up as it ends.
const DUCK_ATTACK_SECS: f32 = 0.04;
const DUCK_RELEASE_SECS: f32 = 0.8;

/// The duckings under way, and the gain each bus is at for them.
#[derive(Resource, Debug)]
pub struct Ducking {
    /// Seconds each ducking still holds.
    left: [f32; Duck::ALL.len()],
    gains: [f32; Bus::COUNT],
}

impl Default for Ducking {
    fn default() -> Self {
        Self {
            left: [0.0; Duck::ALL.len()],
            gains: [1.0; Bus::COUNT],
        }
    }
}

impl Ducking {
    pub fn trigger(&mut self, duck: Duck) {
        let left = &mut self.left[duck as usize];
        *left = left.max(duck.hold());
    }

    /// The duckings `secs` later; the gain each bus is at for them.
    pub fn advance(&mut self, secs: f32) -> [f32; Bus::COUNT] {
        let mut targets = [1.0f32; Bus::COUNT];
        for duck in Duck::ALL {
            let left = &mut self.left[duck as usize];
            if *left <= 0.0 {
                continue;
            }
            *left -= secs;
            for bus in Bus::ALL {
                let target = &mut targets[bus.index()];
                *target = target.min(gain_of_db(duck.depth(bus)));
            }
        }
        for (gain, target) in self.gains.iter_mut().zip(targets) {
            let secs_to = if target < *gain {
                DUCK_ATTACK_SECS
            } else {
                DUCK_RELEASE_SECS
            };
            *gain += (target - *gain) * (1.0 - (-secs / secs_to).exp());
        }
        self.gains
    }
}

/// Sets the gains of the buses: their trim, lowered by the duckings.
fn drive_buses(time: Res<Time<Real>>, mut ducking: ResMut<Ducking>, mixer: Res<Mixer>) {
    let gains = ducking.advance(time.delta_secs());
    for bus in Bus::ALL {
        mixer.set_bus(bus, bus.trim() * gains[bus.index()]);
    }
}

#[cfg(test)]
mod tests {
    use bevy::audio::{Decodable, Sample};

    use super::*;

    #[test]
    fn a_blast_ducks_the_beds_then_lets_them_back_up() {
        let mut ducking = Ducking::default();
        assert_eq!(ducking.advance(0.016), [1.0; Bus::COUNT]);
        ducking.trigger(Duck::Blast);
        let mut gains = [1.0; Bus::COUNT];
        for _ in 0..20 {
            gains = ducking.advance(0.016);
        }
        let music = gains[Bus::Music.index()];
        assert!((music - gain_of_db(-6.0)).abs() < 0.02, "{music}");
        assert_eq!(gains[Bus::Effects.index()], 1.0);
        assert_eq!(gains[Bus::Creatures.index()], 1.0);
        // a fight on top lowers the music no further than the deepest of the two
        ducking.trigger(Duck::Combat);
        let gains = ducking.advance(0.016);
        assert!(gains[Bus::Music.index()] >= gain_of_db(-6.0) - 0.02);
        for _ in 0..800 {
            ducking.advance(0.016);
        }
        let gains = ducking.advance(0.016);
        assert!(
            gains.iter().all(|gain| (gain - 1.0).abs() < 1e-3),
            "{gains:?}"
        );
    }

    /// An app that starts the voices, placed by ears at the origin looking along -Z.
    fn app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_asset::<DecodedSound>()
            .init_asset::<MixBus>()
            .init_resource::<GlobalVolume>()
            .add_plugins((bevy::transform::TransformPlugin, voices_plugin));
        app.world_mut()
            .spawn((SpatialListener::new(1.0), Transform::default()));
        let file = shared::paths::source_assets().join("sounds/ui/click.ogg");
        let click = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource {
                bytes: std::fs::read(file).unwrap().into(),
            });
        let voice = app
            .world_mut()
            .spawn((
                Voice::new(click, Bus::Effects),
                PlaybackSettings::DESPAWN
                    .with_spatial(true)
                    .with_volume(Volume::Linear(0.5)),
                Transform::from_xyz(8.0, 0.0, 0.0),
            ))
            .id();
        (app, voice)
    }

    #[test]
    fn a_voice_starts_once_loaded_placed_where_it_is_and_stops_with_its_entity() {
        let (mut app, voice) = app();
        app.update();
        let sink = app.world().get::<VoiceSink>(voice).expect("started");
        assert_eq!(sink.volume(), Volume::Linear(0.5));
        let placement = sink.placement();
        assert!(placement.right > placement.left, "{placement:?}");
        assert!((placement.right - 0.25).abs() < 1e-5, "{placement:?}");
        let control = sink.control.clone();

        // the ears turn round: the voice is now on their left
        let mut ears = app
            .world_mut()
            .query_filtered::<&mut Transform, With<SpatialListener>>();
        *ears.single_mut(app.world_mut()).unwrap() =
            Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::PI));
        app.update();
        let placement = app.world().get::<VoiceSink>(voice).unwrap().placement();
        assert!(placement.left > placement.right, "{placement:?}");

        app.world_mut().despawn(voice);
        assert!(control.is_stopped());
    }

    /// A one-shot whose file never loads (a sound the server names that the game lacks) goes,
    /// rather than wait for good among the `MAX_PLAYING` it counts toward.
    #[test]
    fn a_one_shot_whose_file_cannot_load_goes_and_holds_no_slot() {
        let (mut app, _) = app();
        let missing = app
            .world()
            .resource::<AssetServer>()
            .load::<AudioSource>("sounds/no_such_sound.ogg");
        let voice = app
            .world_mut()
            .spawn((
                Voice::new(missing, Bus::Effects),
                PlaybackSettings::DESPAWN.with_spatial(true),
                Transform::from_xyz(8.0, 0.0, 0.0),
                crate::playback::OneShot,
            ))
            .id();
        let mut one_shots = app
            .world_mut()
            .query_filtered::<(), With<crate::playback::OneShot>>();
        // the load fails on another thread: a few frames
        let gone = (0..2_000).any(|_| {
            app.update();
            app.world().get_entity(voice).is_err()
        });
        assert!(gone, "still waiting for its file");
        assert_eq!(one_shots.iter(app.world()).count(), 0);
    }

    #[test]
    fn a_voice_opened_from_its_file_off_the_main_thread_is_heard() {
        let (mut app, voice) = app();
        app.update();
        assert!(app.world().get::<VoiceSink>(voice).is_some(), "started");
        let mut masters = app
            .world_mut()
            .query_filtered::<&AudioPlayer<MixBus>, With<MixMaster>>();
        let mix = masters.single(app.world()).unwrap().0.clone();
        let mut output = app
            .world()
            .resource::<Assets<MixBus>>()
            .get(&mix)
            .unwrap()
            .decoder();
        // The file is opened on a thread of the pool: the mix plays silence until it is
        let heard = (0..10_000).any(|_| {
            let block: Vec<Sample> = output.by_ref().take(1024).collect();
            std::thread::yield_now();
            block.iter().any(|sample| *sample != 0.0)
        });
        assert!(heard);
    }

    #[test]
    fn the_mix_is_played_once_by_bevy() {
        let (mut app, _) = app();
        app.update();
        let mut masters = app
            .world_mut()
            .query_filtered::<&AudioPlayer<MixBus>, With<MixMaster>>();
        assert_eq!(masters.iter(app.world()).count(), 1);
    }
}
