//! The loudest scenes of the game played offline through the mix, from the files of
//! `data/sounds/`, at the default volumes and the gains the game gives them: the output must stay
//! under the ceiling, never reaching full scale, however many loud sounds come together.
//! `cargo test -p client --lib -- audio::scenes --nocapture` prints the peaks of each, before and
//! after the limiter, which is what `mix::MIX_HEADROOM_DB` is tuned on.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bevy::audio::Source;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::mix::{
    gain_of_db, Bus, Feed, MixOutput, Mixer, Placement, VoiceControl, VoiceStart, CEILING_DB,
    MIX_RATE,
};
use super::playback::{Family, PLAYER_GAIN};
use super::settings::{AudioSettings, Channel};
use super::voices::{Duck, Ducking};

/// The variation of the volume a sound may get in the game (`playback::VOLUME_RANGE_DB`), at
/// its loudest: the scenes play every sound of the world 2 dB up.
const LOUDEST_VARIATION: f32 = 2.0;

/// The ears, at the origin, looking along -Z.
const RIGHT: Vec3 = Vec3::X;

/// A sound of a scene: its file, when it starts, from where (`None` played as is), its volume
/// before the channel and the place, its bus and channel, and from how far into the file.
struct Cue {
    file: &'static str,
    at_secs: f32,
    from: Option<Vec3>,
    volume: f32,
    bus: Bus,
    channel: Channel,
    looped: bool,
    skip_secs: f32,
    family: Option<Family>,
    duck: Option<Duck>,
}

impl Cue {
    fn new(file: &'static str, at_secs: f32, from: Option<Vec3>) -> Self {
        Self {
            file,
            at_secs,
            from,
            volume: gain_of_db(LOUDEST_VARIATION),
            bus: Bus::Effects,
            channel: Channel::Effects,
            looped: false,
            skip_secs: 0.0,
            family: None,
            duck: None,
        }
    }

    fn bus(mut self, bus: Bus, channel: Channel) -> Self {
        self.bus = bus;
        self.channel = channel;
        self
    }

    fn volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    fn looped(mut self, skip_secs: f32) -> Self {
        self.looped = true;
        self.skip_secs = skip_secs;
        self.volume = 1.0;
        self
    }

    fn family(mut self, family: Family) -> Self {
        self.family = Some(family);
        self
    }

    fn ducks(mut self, duck: Duck) -> Self {
        self.duck = Some(duck);
        self
    }
}

/// What a scene measured: its peak in dBFS before and after the limiter, and the frames of its
/// output at or past full scale.
#[derive(Debug)]
struct Measure {
    raw_peak_db: f32,
    peak_db: f32,
    clipped: usize,
    loudest_400ms_db: f32,
}

fn source(file: &str) -> AudioSource {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../data/sounds")
        .join(file);
    AudioSource {
        bytes: std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{path:?}: {e}"))
            .into(),
    }
}

/// Plays `cues` for `secs` through a new mix, its limiter on or off, as the game would: the
/// families capped as `playback` caps them, and the duckings driven each frame of 16 ms.
fn play(cues: &[Cue], secs: f32, limited: bool) -> Vec<[f32; 2]> {
    let settings = AudioSettings::default();
    let (mixer, mut output): (Mixer, MixOutput) = Mixer::new();
    output.set_limited(limited);
    let mut files: HashMap<&str, AudioSource> = HashMap::new();
    let mut order: Vec<&Cue> = cues.iter().collect();
    order.sort_by(|a, b| a.at_secs.total_cmp(&b.at_secs));
    let mut next = 0;
    let mut ducking = Ducking::default();
    let mut families: Vec<(Family, Arc<VoiceControl>)> = Vec::new();
    let frames = (secs * MIX_RATE as f32) as usize;
    let frame_frames = (0.016 * MIX_RATE as f32) as usize;
    let mut out = Vec::with_capacity(frames);
    while out.len() < frames {
        let now = out.len() as f32 / MIX_RATE as f32;
        families.retain(|(_, control)| !control.is_finished());
        // the sounds asked this frame, nearest first, as `playback::within_families` keeps them
        let mut asked = Vec::new();
        while next < order.len() && order[next].at_secs <= now {
            asked.push(order[next]);
            next += 1;
        }
        asked.sort_by(|a, b| {
            let distance = |cue: &Cue| cue.from.map_or(0.0, |at| at.length());
            distance(a).total_cmp(&distance(b))
        });
        for cue in asked {
            if let Some(family) = cue.family {
                let playing = families.iter().filter(|(f, _)| *f == family).count();
                if playing >= family.cap() {
                    continue;
                }
            }
            if let Some(duck) = cue.duck {
                ducking.trigger(duck);
            }
            let file = files.entry(cue.file).or_insert_with(|| source(cue.file));
            let player = if cue.from.is_none() && cue.channel == Channel::Effects {
                PLAYER_GAIN
            } else {
                1.0
            };
            let volume = cue.volume * settings.volume_of(cue.channel) * player;
            let control = Arc::new(VoiceControl::new(volume, 1.0, false));
            if let Some(at) = cue.from {
                control.place(Placement::of(Vec3::ZERO, RIGHT, at));
            }
            let opened = file.open();
            let source: Box<dyn Source + Send> = if cue.skip_secs > 0.0 {
                Box::new(opened.skip_duration(Duration::from_secs_f32(cue.skip_secs)))
            } else {
                opened
            };
            mixer.play(VoiceStart {
                feed: Box::new(file.clone()),
                source,
                bus: cue.bus,
                looped: cue.looped,
                control: control.clone(),
            });
            if let Some(family) = cue.family {
                families.push((family, control));
            }
        }
        let gains = ducking.advance(0.016);
        for bus in Bus::ALL {
            mixer.set_bus(bus, bus.trim() * gains[bus.index()]);
        }
        for _ in 0..frame_frames {
            out.push([output.next().unwrap(), output.next().unwrap()]);
        }
    }
    out
}

fn measure(cues: &[Cue], secs: f32) -> Measure {
    let db = |linear: f32| 20.0 * linear.max(1e-9).log10();
    let peak = |frames: &[[f32; 2]]| frames.iter().flatten().fold(0f32, |m, s| m.max(s.abs()));
    let raw = play(cues, secs, false);
    let limited = play(cues, secs, true);
    let window = (0.4 * MIX_RATE as f32) as usize;
    let energy: Vec<f64> = limited
        .iter()
        .map(|[l, r]| ((l * l + r * r) / 2.0) as f64)
        .collect();
    let mut loudest = 0f64;
    let mut sum: f64 = energy.iter().take(window).sum();
    for i in window..energy.len() {
        loudest = loudest.max(sum / window as f64);
        sum += energy[i] - energy[i - window];
    }
    Measure {
        raw_peak_db: db(peak(&raw)),
        peak_db: db(peak(&limited)),
        clipped: limited.iter().flatten().filter(|s| s.abs() >= 1.0).count(),
        loudest_400ms_db: 10.0 * loudest.max(1e-18).log10() as f32,
    }
}

fn check(name: &str, cues: &[Cue], secs: f32) -> Measure {
    let measure = measure(cues, secs);
    eprintln!(
        "{name}: peak {:.1} dBFS before the limiter, {:.1} after; loudest 400 ms {:.1} dBFS",
        measure.raw_peak_db, measure.peak_db, measure.loudest_400ms_db
    );
    assert!(
        measure.peak_db <= -1.0,
        "{name} peaks at {} dBFS",
        measure.peak_db
    );
    assert_eq!(measure.clipped, 0, "{name}");
    measure
}

fn rain() -> Cue {
    Cue::new("weather/rain.ogg", 0.0, None)
        .looped(0.0)
        .volume(0.8)
        .bus(Bus::Ambience, Channel::Weather)
}

fn at(x: f32, z: f32) -> Option<Vec3> {
    Some(Vec3::new(x, 0.0, z))
}

/// A blast under a thunderstorm: a close thunder, then a TNT going off two blocks away with
/// eight blocks broken around it in the same frame, in the rain.
fn blast_in_the_storm() -> Vec<Cue> {
    let mut cues = vec![
        rain(),
        Cue::new("weather/thunder_near1.ogg", 0.0, at(2.0, 0.0))
            .volume(1.0)
            .bus(Bus::Ambience, Channel::Weather)
            .ducks(Duck::Blast),
        Cue::new("tnt/explode.ogg", 0.5, at(-1.0, -1.5))
            .family(Family::Blast)
            .ducks(Duck::Blast),
    ];
    for (i, material) in [
        "stone", "dirt", "stone", "wood", "stone", "dirt", "stone", "dirt",
    ]
    .into_iter()
    .enumerate()
    {
        let file = match (material, i % 3) {
            ("stone", 0) => "break/stone1.ogg",
            ("stone", 1) => "break/stone2.ogg",
            ("stone", _) => "break/stone3.ogg",
            ("dirt", 0) => "break/dirt1.ogg",
            ("dirt", _) => "break/dirt2.ogg",
            _ => "break/wood1.ogg",
        };
        let angle = i as f32 * 0.8;
        cues.push(
            Cue::new(file, 0.5, at(2.5 * angle.cos(), 2.5 * angle.sin())).family(Family::Break),
        );
    }
    cues
}

/// A close fight: three creatures at the player's reach, critical blows and sweeps, the player
/// hurt, under the music of the boss.
fn close_fight() -> Vec<Cue> {
    let mut cues = vec![Cue::new("../music/boss.ogg", 0.0, None)
        .looped(30.0)
        .bus(Bus::Music, Channel::Music)];
    let creature = |file, t, x, z| {
        Cue::new(file, t, at(x, z))
            .bus(Bus::Creatures, Channel::Effects)
            .family(Family::Creature(shared::world::MobKind::Gnawer))
    };
    for k in 0..12 {
        let t = k as f32 * 0.55;
        cues.push(
            Cue::new("combat/critical.ogg", t, at(0.0, -2.0))
                .family(Family::Critical)
                .ducks(Duck::Combat),
        );
        cues.push(creature("mob/hushstalker/hurt.ogg", t, 0.5, -2.0));
        if k % 2 == 1 {
            cues.push(Cue::new("combat/sweep.ogg", t + 0.05, at(1.0, -1.5)).family(Family::Sweep));
            cues.push(creature("mob/wolf/hurt.ogg", t + 0.1, -1.5, -1.5));
        }
        if k % 3 == 0 {
            cues.push(Cue::new("player/hurt.ogg", t + 0.3, None).ducks(Duck::Combat));
            cues.push(creature("mob/hushstalker/attack.ogg", t + 0.25, 0.5, -2.0));
        }
    }
    cues.push(creature("mob/ember_mother/approach.ogg", 1.0, 3.0, -4.0));
    cues
}

/// Mining in the rain: a dig of the player every 0.2 s, a block broken each second at arm's
/// length, under the music of the day.
fn mining_in_the_rain() -> Vec<Cue> {
    let mut cues = vec![
        rain(),
        Cue::new("../music/day1.ogg", 0.0, None)
            .looped(40.0)
            .bus(Bus::Music, Channel::Music),
    ];
    for block in 0..6 {
        let t = block as f32 * 1.2;
        for hit in 0..5 {
            let file = ["dig/stone1.ogg", "dig/stone2.ogg", "dig/stone3.ogg"][hit % 3];
            cues.push(Cue::new(file, t + hit as f32 * 0.2, None).family(Family::Dig));
        }
        cues.push(Cue::new("break/stone1.ogg", t + 1.0, at(0.0, -1.5)).family(Family::Break));
    }
    cues
}

#[test]
fn a_blast_in_a_storm_never_clips() {
    let measure = check("blast in the storm", &blast_in_the_storm(), 3.0);
    // still a blast, with the files of any loudness the generators gave them
    assert!(measure.peak_db > CEILING_DB - 15.0, "{measure:?}");
}

#[test]
fn a_close_fight_never_clips() {
    check("close fight", &close_fight(), 7.0);
}

#[test]
fn mining_in_the_rain_leaves_the_limiter_alone() {
    let measure = check("mining in the rain", &mining_in_the_rain(), 7.0);
    // a scene of every minute: well under the ceiling before the limiter
    assert!(measure.raw_peak_db < CEILING_DB - 1.0, "{measure:?}");
}

#[test]
fn eight_blasts_at_once_and_no_cap_still_never_clip() {
    // past every family cap: the limiter alone holds
    let cues: Vec<Cue> = (0..8)
        .map(|i| {
            Cue::new("tnt/explode.ogg", 0.1, at(i as f32 * 0.3, -1.0))
                .volume(gain_of_db(LOUDEST_VARIATION))
        })
        .chain([rain()])
        .collect();
    let measure = check("eight blasts", &cues, 2.5);
    assert!(measure.raw_peak_db > 0.0, "{measure:?}");
}
