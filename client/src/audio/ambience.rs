//! The loops the blocks are heard by (`BlockProps::ambience`, `ambience: "waterfall"` in their
//! file): the meshing counts such blocks in each chunk it draws, and their centre
//! (`AmbientBlocks`), which become the sources here. Up to `MAX_LOOPS` loops play at the
//! nearest sources within `REACH` blocks, the louder the nearer and the more blocks, faded in
//! and out; the loops of one sound together are never louder than the loudest of them. A loop
//! that plays follows its source to the next one of its sound rather than starting again, so
//! that nothing clicks.
//!
//! The ambience of the biomes around the camera (`BiomeLook::ambience`, `biome_look`) is one
//! source more, at the ears, as loud as a source of `FULL_COUNT` blocks times the share of the
//! columns around that have it.
//!
//! As the thunder, a loop is no softer for its distance through the attenuation of the mix: its
//! emitter is kept two blocks from the ears, toward its source (`emitter_position`), and only
//! its balance between the ears follows the source; its volume is ours.

use bevy::audio::Volume;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::mix::Bus;
use super::settings::{AudioSettings, Channel};
use super::sounds::NamedSounds;
use super::voices::{Voice, VoiceSink};
use super::weather::{ease, emitter_position, sink_gain};
use crate::portal::PortalCamera;
use crate::state::GameState;
use crate::world::biome_look::BiomeAir;
use crate::world::meshing::AmbientBlocks;
use crate::world::ClientWorldMap;

/// The most loops that play at once.
pub const MAX_LOOPS: usize = 4;

/// How far a source is heard, in blocks.
pub const REACH: f32 = 64.;

/// Within this distance a source is heard at the volume of its count.
const NEAR: f32 = 6.;

/// The count of blocks from which a source is at its loudest.
const FULL_COUNT: f32 = 64.;

/// The loudest a loop plays, before the volume of the Effects channel.
const LOUDEST: f32 = 0.8;

/// The source of the ambience of the biomes around ears at `ears`, heard by `share` of the
/// columns around (`BiomeAir`).
fn biome_source(sound: &str, share: f32, ears: Vec3) -> AmbienceSource {
    AmbienceSource {
        chunk: (ears / shared::CHUNK_SIZE as f32).floor().as_ivec3(),
        sound: sound.to_string(),
        count: (share.clamp(0., 1.) * FULL_COUNT).round() as u32,
        centre: ears,
    }
}

/// Seconds for a loop's emitter to go most of the way to a new source.
const FOLLOW_SECS: f32 = 0.5;

/// The blocks of one kind of a chunk heard by the loop `sound`: how many, and their centre in
/// blocks of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct AmbienceSource {
    pub chunk: IVec3,
    pub sound: String,
    pub count: u32,
    pub centre: Vec3,
}

/// The sources of the chunks drawn, by group of chunks: those of a group are replaced each time
/// it is meshed (`world_render_system`), and those of a chunk unloaded are dropped.
#[derive(Resource, Default, Debug)]
pub struct AmbienceSources(HashMap<IVec3, Vec<AmbienceSource>>);

impl AmbienceSources {
    /// The sources of the group `group` are now those of `blocks`, the blocks heard by a loop
    /// its new meshes counted.
    pub(crate) fn set_group(&mut self, group: IVec3, blocks: Vec<AmbientBlocks>) {
        let sources: Vec<AmbienceSource> = blocks
            .into_iter()
            .filter_map(|blocks| {
                Some(AmbienceSource {
                    chunk: blocks.chunk,
                    sound: blocks.block.props().ambience.clone()?,
                    count: blocks.count,
                    centre: blocks.centre,
                })
            })
            .collect();
        if sources.is_empty() {
            self.0.remove(&group);
        } else {
            self.0.insert(group, sources);
        }
    }

    /// Drops the sources of the chunks that are not `loaded`.
    fn keep(&mut self, loaded: impl Fn(IVec3) -> bool) {
        self.0.retain(|_, sources| {
            sources.retain(|source| loaded(source.chunk));
            !sources.is_empty()
        });
    }

    pub fn iter(&self) -> impl Iterator<Item = &AmbienceSource> {
        self.0.values().flatten()
    }
}

/// A loop to play: its sound, where it comes from, and how loud, from 0 to 1, before the
/// volume of the channel.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick<'a> {
    pub sound: &'a str,
    pub centre: Vec3,
    pub volume: f32,
}

/// How loud a source of `count` blocks `distance` blocks away is heard: the more blocks the
/// louder, up to `FULL_COUNT`, and softer with the distance, from `NEAR`, to nothing at
/// `REACH`.
pub fn source_volume(distance: f32, count: u32) -> f32 {
    let far = ((distance - NEAR) / (REACH - NEAR)).clamp(0., 1.);
    let by_count = (count as f32 / FULL_COUNT).min(1.).sqrt();
    LOUDEST * (1. - far).powi(2) * by_count
}

/// The loops to play for ears at `ears`: those of the `MAX_LOOPS` sources nearest to them, nearer
/// than `REACH`, nearest first. The loops of one sound are softened together so that their sum
/// is no louder than the loudest of them, and never clips.
pub fn loops_to_play<'a>(
    sources: impl IntoIterator<Item = &'a AmbienceSource>,
    ears: Vec3,
) -> Vec<Pick<'a>> {
    let mut near: Vec<(f32, &AmbienceSource)> = sources
        .into_iter()
        .map(|source| (source.centre.distance(ears), source))
        .filter(|(distance, _)| *distance < REACH)
        .collect();
    // by distance, then by place, so that the order of the map never changes the picks
    near.sort_by(|(a, x), (b, y)| {
        a.total_cmp(b)
            .then_with(|| x.chunk.to_array().cmp(&y.chunk.to_array()))
            .then_with(|| x.sound.cmp(&y.sound))
    });
    near.truncate(MAX_LOOPS);
    let mut picks: Vec<Pick> = near
        .into_iter()
        .map(|(distance, source)| Pick {
            sound: &source.sound,
            centre: source.centre,
            volume: source_volume(distance, source.count),
        })
        .collect();
    // each sound's sum and loudest, before any is softened
    let of_sound = |sound: &str| {
        picks
            .iter()
            .filter(|pick| pick.sound == sound)
            .fold((0f32, 0f32), |(sum, loudest), pick| {
                (sum + pick.volume, loudest.max(pick.volume))
            })
    };
    let scales: Vec<f32> = picks
        .iter()
        .map(|pick| {
            let (sum, loudest) = of_sound(pick.sound);
            if sum > loudest {
                loudest / sum
            } else {
                1.
            }
        })
        .collect();
    for (pick, scale) in picks.iter_mut().zip(scales) {
        pick.volume *= scale;
    }
    picks
}

/// Which of the loops `playing` (their sound and where they come from) plays each of `picks`:
/// a loop of its sound, the nearest to it of those left, nearest picks first; `None` for a pick
/// no loop of its sound is left for.
fn match_loops(playing: &[(&str, Vec3)], picks: &[Pick]) -> Vec<Option<usize>> {
    let mut taken = vec![false; playing.len()];
    picks
        .iter()
        .map(|pick| {
            let found = playing
                .iter()
                .enumerate()
                .filter(|(i, (sound, _))| !taken[*i] && *sound == pick.sound)
                .min_by(|(_, (_, a)), (_, (_, b))| {
                    a.distance_squared(pick.centre)
                        .total_cmp(&b.distance_squared(pick.centre))
                })
                .map(|(i, _)| i);
            if let Some(i) = found {
                taken[i] = true;
            }
            found
        })
        .collect()
}

/// A loop of a block's ambience: where its source is, eased toward the one it plays now, and
/// its volume, eased toward its target, before the channel.
#[derive(Component, Debug)]
pub(crate) struct AmbienceLoop {
    sound: String,
    at: Vec3,
    target_at: Vec3,
    volume: f32,
    target: f32,
}

pub fn ambience_plugin(app: &mut App) {
    app.init_resource::<AmbienceSources>()
        .add_systems(
            OnExit(GameState::Game),
            |mut sources: ResMut<AmbienceSources>| sources.0.clear(),
        )
        .add_systems(Update, play_ambience.run_if(in_state(GameState::Game)));
}

#[allow(clippy::too_many_arguments)]
fn play_ambience(
    mut commands: Commands,
    time: Res<Time>,
    settings: Res<AudioSettings>,
    world_map: Res<ClientWorldMap>,
    mut sources: ResMut<AmbienceSources>,
    mut named: ResMut<NamedSounds>,
    asset_server: Res<AssetServer>,
    air: Option<Res<BiomeAir>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    mut loops: Query<(
        Entity,
        &mut AmbienceLoop,
        &mut Transform,
        Option<&mut VoiceSink>,
    )>,
) {
    sources.keep(|chunk| world_map.blocks.is_chunk_loaded(chunk));
    let ears = cameras.iter().next().map(GlobalTransform::translation);
    let biome = air
        .as_deref()
        .and_then(|air| air.target.ambience.as_ref())
        .zip(ears)
        .map(|((sound, share), ears)| biome_source(sound, *share, ears));
    let picks = ears.map_or_else(Vec::new, |ears| {
        loops_to_play(sources.iter().chain(biome.as_ref()), ears)
    });
    let mut playing: Vec<_> = loops.iter_mut().collect();
    let places: Vec<(&str, Vec3)> = playing
        .iter()
        .map(|(_, playing, _, _)| (playing.sound.as_str(), playing.target_at))
        .collect();
    let matched = match_loops(&places, &picks);
    let mut targets: Vec<Option<(f32, Vec3)>> = vec![None; playing.len()];
    let mut count = playing.len();
    for (pick, found) in picks.iter().zip(matched) {
        match found {
            Some(i) => targets[i] = Some((pick.volume, pick.centre)),
            // a loop more, if there is room: else it waits for one to fade out
            None if count < MAX_LOOPS => {
                let Some(source) = named.get(pick.sound, &asset_server) else {
                    continue;
                };
                count += 1;
                let from = ears.map_or(pick.centre, |ears| emitter_position(ears, pick.centre));
                commands.spawn((
                    Name::new("Ambience loop"),
                    Voice::new(source, Bus::Ambience),
                    PlaybackSettings::LOOP
                        .with_volume(Volume::Linear(0.))
                        .with_spatial(true),
                    Transform::from_translation(from),
                    AmbienceLoop {
                        sound: pick.sound.to_string(),
                        at: pick.centre,
                        target_at: pick.centre,
                        volume: 0.,
                        target: pick.volume,
                    },
                    DespawnOnExit(GameState::Game),
                ));
            }
            None => {}
        }
    }
    let channel = settings.volume_of(Channel::Effects);
    let secs = time.delta_secs();
    for ((entity, playing, transform, sink), target) in playing.iter_mut().zip(targets) {
        match target {
            Some((volume, at)) => {
                playing.target = volume;
                playing.target_at = at;
            }
            None => playing.target = 0.,
        }
        playing.volume = ease(playing.volume, playing.target, secs);
        if playing.volume <= 0. && playing.target <= 0. {
            commands.entity(*entity).despawn();
            continue;
        }
        let follow = 1. - (-secs / FOLLOW_SECS).exp();
        playing.at = playing.at.lerp(playing.target_at, follow);
        if let Some(ears) = ears {
            transform.translation = emitter_position(ears, playing.at);
        }
        let Some(sink) = sink else {
            continue;
        };
        let gain = sink_gain(playing.volume, channel);
        if gain <= 0. {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        sink.set_volume(Volume::Linear(gain));
        if sink.is_paused() {
            sink.play();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(x: f32, count: u32) -> AmbienceSource {
        AmbienceSource {
            chunk: IVec3::new(x as i32 / 16, 0, 0),
            sound: "waterfall".to_string(),
            count,
            centre: Vec3::new(x, 0., 0.),
        }
    }

    #[test]
    fn the_ambience_of_the_biomes_around_is_louder_the_more_columns_have_it() {
        let ears = Vec3::new(5., 70., -3.);
        let volume = |share| loops_to_play([&biome_source("forest", share, ears)], ears)[0].volume;
        assert!(volume(1.) > volume(0.25));
        assert!(volume(0.25) > 0.);
    }

    #[test]
    fn the_four_nearest_sources_within_64_play() {
        let ears = Vec3::ZERO;
        let mut quiet = source(20., 8);
        quiet.centre = Vec3::new(0., 0., -20.);
        quiet.chunk = IVec3::new(0, 0, -2);
        let sources = [
            source(50., 64),
            source(70., 64),
            source(30., 64),
            quiet.clone(),
            source(10., 64),
            source(40., 64),
            source(20., 64),
        ];
        let picks = loops_to_play(&sources, ears);
        let centres: Vec<Vec3> = picks.iter().map(|pick| pick.centre).collect();
        // the four nearest, nearest first (two at 20, by their chunk): 40, 50 and 70 do not play
        assert_eq!(
            centres,
            [
                Vec3::new(10., 0., 0.),
                quiet.centre,
                Vec3::new(20., 0., 0.),
                Vec3::new(30., 0., 0.)
            ]
        );
        assert!(picks.iter().all(|pick| pick.sound == "waterfall"));
        // softer with the distance, and with fewer blocks
        assert!(picks[0].volume > picks[2].volume);
        assert!(picks[2].volume > picks[3].volume);
        assert!(picks[1].volume < picks[2].volume);
        assert!(picks[1].volume > 0.);
        // the count raises it up to a cap
        assert_eq!(source_volume(20., 10_000), source_volume(20., 64));
        assert!(source_volume(20., 32) < source_volume(20., 64));
        // at its loudest near, and nothing at 64
        assert_eq!(source_volume(0., 64), LOUDEST);
        assert_eq!(source_volume(REACH, 64), 0.);
        // nothing beyond 64, and nothing to hear without sources
        assert!(loops_to_play(&[source(70., 64)], ears).is_empty());
        assert!(loops_to_play(&[source(64.5, 64)], ears).is_empty());
        assert!(loops_to_play(&[], ears).is_empty());
        // the order of the sources does not change the picks
        let mut reversed = sources.clone();
        reversed.reverse();
        assert_eq!(loops_to_play(&reversed, ears), picks);
    }

    #[test]
    fn the_loops_of_one_sound_together_are_no_louder_than_the_loudest_of_them() {
        let ears = Vec3::ZERO;
        let mut wind = source(-12., 64);
        wind.sound = "wind".to_string();
        wind.chunk = IVec3::new(-1, 0, 0);
        // four waterfalls as near as each other: alone, each would be this loud
        let alone = source_volume(10., 64);
        let around = [
            Vec3::new(10., 0., 0.),
            Vec3::new(-10., 0., 0.),
            Vec3::new(0., 0., 10.),
            Vec3::new(0., 0., -10.),
        ]
        .map(|centre| AmbienceSource {
            chunk: centre.as_ivec3(),
            centre,
            ..source(0., 64)
        });
        let picks = loops_to_play(&around, ears);
        assert_eq!(picks.len(), 4);
        let sum: f32 = picks.iter().map(|pick| pick.volume).sum();
        assert!((sum - alone).abs() < 1e-5, "{sum} for {alone} alone");
        // a near loop and a far one: the far one softens both, their order kept
        let near_and_far = [source(6., 64), source(50., 64)];
        let picks = loops_to_play(&near_and_far, ears);
        let sum: f32 = picks.iter().map(|pick| pick.volume).sum();
        assert!(sum <= source_volume(6., 64) + 1e-6);
        assert!(picks[0].volume > picks[1].volume && picks[1].volume > 0.);
        // a loop alone, or the only one of its sound, keeps its volume
        assert_eq!(
            loops_to_play(&[source(20., 64)], ears)[0].volume,
            source_volume(20., 64)
        );
        let sources = [source(10., 64), source(-10., 64), wind];
        let mixed = loops_to_play(&sources, ears);
        let wind = mixed.iter().find(|pick| pick.sound == "wind").unwrap();
        assert_eq!(wind.volume, source_volume(12., 64));
        let falls: f32 = mixed
            .iter()
            .filter(|pick| pick.sound == "waterfall")
            .map(|pick| pick.volume)
            .sum();
        assert!((falls - source_volume(10., 64)).abs() < 1e-5);
    }

    #[test]
    fn a_loop_follows_its_sound_to_the_next_source_rather_than_starting_again() {
        let pick = |sound, x: f32| Pick {
            sound,
            centre: Vec3::new(x, 0., 0.),
            volume: 0.5,
        };
        let playing = [
            ("waterfall", Vec3::new(0., 0., 0.)),
            ("waterfall", Vec3::new(40., 0., 0.)),
            ("cave", Vec3::new(10., 0., 0.)),
        ];
        // the player walked on: each source moved, the loops follow their nearest
        let picks = [
            pick("waterfall", 44.),
            pick("waterfall", 4.),
            pick("lava", 10.),
        ];
        assert_eq!(match_loops(&playing, &picks), [Some(1), Some(0), None]);
        // a loop plays one source at most
        let picks = [pick("cave", 9.), pick("cave", 11.)];
        assert_eq!(match_loops(&playing, &picks), [Some(2), None]);
    }

    #[test]
    fn the_sources_of_a_group_are_replaced_when_it_is_meshed_and_dropped_with_their_chunk() {
        let mut sources = AmbienceSources::default();
        let group = IVec3::ZERO;
        sources
            .0
            .insert(group, vec![source(4., 10), source(20., 3)]);
        sources.0.insert(IVec3::X, vec![source(40., 3)]);
        // meshed again without any: gone
        sources.set_group(group, Vec::new());
        assert_eq!(sources.iter().count(), 1);
        // a chunk unloaded takes its sources away
        sources.keep(|chunk| chunk != IVec3::new(2, 0, 0));
        assert_eq!(sources.iter().count(), 0);
        assert!(sources.0.is_empty());
    }
}
