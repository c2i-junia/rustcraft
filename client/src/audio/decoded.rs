//! The sounds played once, from samples decoded once. Bevy plays an `AudioSource` by opening a
//! decoder on its file, on the main thread, each time: about 2 ms a sound for a Vorbis file,
//! whose headers are parsed again. A burst of sounds held a frame for as long, 35 blocks broken
//! in one tick for 70 ms. So a sound is decoded in a task the first time it is asked for, and
//! played from its samples from then on, which costs nothing to start.

use std::sync::Arc;
use std::time::Duration;

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};

/// A file larger than this is always played from its file: its samples would take megabytes,
/// and a long sound is not one played in bursts.
const MAX_FILE_BYTES: usize = 128 * 1024;

/// The samples of a sound, of all its channels in turn.
#[derive(Asset, TypePath, Clone)]
pub struct DecodedSound {
    samples: Arc<[Sample]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
}

impl DecodedSound {
    /// Decodes the whole of `source`.
    pub fn of(source: &AudioSource) -> Self {
        let decoder = source.decoder();
        Self {
            channels: decoder.channels(),
            sample_rate: decoder.sample_rate(),
            samples: decoder.collect(),
        }
    }
}

impl Decodable for DecodedSound {
    type Decoder = DecodedSamples;

    fn decoder(&self) -> DecodedSamples {
        DecodedSamples {
            sound: self.clone(),
            next: 0,
        }
    }
}

/// A `DecodedSound` being played.
pub struct DecodedSamples {
    sound: DecodedSound,
    next: usize,
}

impl Iterator for DecodedSamples {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        let sample = self.sound.samples.get(self.next).copied();
        self.next += 1;
        sample
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.sound.samples.len().saturating_sub(self.next);
        (left, Some(left))
    }
}

impl Source for DecodedSamples {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.sound.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sound.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let frames = self.sound.samples.len() as f64 / self.sound.channels.get() as f64;
        Some(Duration::from_secs_f64(
            frames / self.sound.sample_rate.get() as f64,
        ))
    }
}

/// The sounds decoded, and those a task is decoding.
#[derive(Resource, Default)]
pub struct DecodedSounds {
    ready: HashMap<AssetId<AudioSource>, Handle<DecodedSound>>,
    decoding: HashMap<AssetId<AudioSource>, Task<DecodedSound>>,
}

impl DecodedSounds {
    /// The samples of `source`, once decoded. The first time a loaded source is asked for, a
    /// task starts decoding it: until it is done the sound is played from its file.
    pub fn get(
        &mut self,
        source: &Handle<AudioSource>,
        sources: &Assets<AudioSource>,
    ) -> Option<Handle<DecodedSound>> {
        let id = source.id();
        if let Some(decoded) = self.ready.get(&id) {
            return Some(decoded.clone());
        }
        if !self.decoding.contains_key(&id) {
            if let Some(source) = sources.get(id) {
                if source.bytes.len() <= MAX_FILE_BYTES {
                    let source = source.clone();
                    let task =
                        AsyncComputeTaskPool::get().spawn(async move { DecodedSound::of(&source) });
                    self.decoding.insert(id, task);
                }
            }
        }
        None
    }
}

/// Keeps the sounds the tasks have decoded, and forgets those of a file that changed or is no
/// longer loaded.
pub fn keep_decoded_sounds(
    mut decoded: ResMut<DecodedSounds>,
    mut sounds: ResMut<Assets<DecodedSound>>,
    mut events: MessageReader<AssetEvent<AudioSource>>,
) {
    let decoded = &mut *decoded;
    for event in events.read() {
        if let AssetEvent::Modified { id }
        | AssetEvent::Removed { id }
        | AssetEvent::Unused { id } = event
        {
            decoded.ready.remove(id);
            decoded.decoding.remove(id);
        }
    }
    decoded.decoding.retain(|id, task| {
        let Some(sound) = check_ready(task) else {
            return true;
        };
        decoded.ready.insert(*id, sounds.add(sound));
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn source(file: &str) -> AudioSource {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        AudioSource {
            bytes: std::fs::read(data.join(file)).unwrap().into(),
        }
    }

    #[test]
    fn a_decoded_sound_plays_the_samples_of_its_file() {
        let source = source("sounds/ui/click.ogg");
        let from_file = source.decoder();
        let (channels, rate) = (from_file.channels(), from_file.sample_rate());
        let expected: Vec<Sample> = from_file.collect();
        assert!(!expected.is_empty());

        let decoded = DecodedSound::of(&source);
        for _ in 0..2 {
            let playing = decoded.decoder();
            assert_eq!(
                (playing.channels(), playing.sample_rate()),
                (channels, rate)
            );
            assert_eq!(playing.size_hint(), (expected.len(), Some(expected.len())));
            let frames = expected.len() as f64 / channels.get() as f64;
            let length = playing.total_duration().unwrap().as_secs_f64();
            assert!((length - frames / rate.get() as f64).abs() < 1e-6);
            assert_eq!(playing.collect::<Vec<_>>(), expected);
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_asset::<DecodedSound>()
            .init_resource::<DecodedSounds>()
            .add_systems(Update, keep_decoded_sounds);
        app
    }

    fn get(app: &mut App, handle: &Handle<AudioSource>) -> Option<Handle<DecodedSound>> {
        app.world_mut()
            .resource_scope(|world, mut decoded: Mut<DecodedSounds>| {
                decoded.get(handle, world.resource::<Assets<AudioSource>>())
            })
    }

    /// Runs frames until `handle` is decoded.
    fn decoded(app: &mut App, handle: &Handle<AudioSource>) -> Handle<DecodedSound> {
        for _ in 0..2000 {
            if let Some(decoded) = get(app, handle) {
                return decoded;
            }
            app.update();
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the sound was never decoded");
    }

    #[test]
    fn a_sound_is_decoded_once_in_a_task_then_played_from_its_samples() {
        let mut app = app();
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(source("sounds/ui/click.ogg"));
        // The first time, the samples are not there yet: the sound is played from its file
        assert!(get(&mut app, &handle).is_none());
        let first = decoded(&mut app, &handle);
        assert_eq!(get(&mut app, &handle), Some(first.clone()));
        let sounds = app.world().resource::<Assets<DecodedSound>>();
        assert!(sounds.get(&first).is_some());
        assert_eq!(sounds.len(), 1);
    }

    #[test]
    fn a_sound_whose_file_changed_is_decoded_again() {
        let mut app = app();
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(source("sounds/ui/click.ogg"));
        let first = decoded(&mut app, &handle);
        let first_length = app
            .world()
            .resource::<Assets<DecodedSound>>()
            .get(&first)
            .unwrap()
            .samples
            .len();

        *app.world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .get_mut(&handle)
            .unwrap() = source("sounds/weather/thunder_far1.ogg");
        app.update();
        app.update();
        let second = decoded(&mut app, &handle);
        assert_ne!(first, second);
        let second_length = app
            .world()
            .resource::<Assets<DecodedSound>>()
            .get(&second)
            .unwrap()
            .samples
            .len();
        assert_ne!(first_length, second_length);
    }

    #[test]
    fn a_long_sound_is_left_to_its_file() {
        let mut app = app();
        let long = source("sounds/ambient/wind.ogg");
        assert!(long.bytes.len() > MAX_FILE_BYTES);
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(long);
        for _ in 0..3 {
            assert!(get(&mut app, &handle).is_none());
            app.update();
        }
        assert!(app.world().resource::<DecodedSounds>().decoding.is_empty());
    }
}
