//! The mix: every sound of the game plays as a voice of one mixer, which Bevy plays as a single
//! sound (`MixBus`). Bevy's own output adds its sounds straight up with no protection, so that
//! three or four loud sounds together went past full scale and were cut flat; here each voice is
//! weighed by its bus (`Bus`, whose gain the ducking lowers), the sum is lowered by
//! `MIX_HEADROOM_DB`, and a limiter that looks ahead (`Limiter`) keeps the output under
//! `CEILING_DB`, whatever plays.
//!
//! The game drives a voice from its systems through a `VoiceControl` of atomics (its volume, its
//! place between the ears, its pitch, its pause), which the audio thread reads once a block of
//! `BLOCK_FRAMES`, ramping toward them over the block so that nothing clicks.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::audio::{ChannelCount, Decodable, Sample, SampleRate, Source};
use bevy::prelude::*;

/// The rate the voices are mixed at, that of almost every file of the game: the device's own is
/// reached by Bevy's output, once, after the mix.
pub const MIX_RATE: u32 = 44_100;

/// How much the sum of the voices is lowered before the limiter, in dB: a little, the files
/// leaving room of their own (about -6 dBTP at most since their levels were made over). With it,
/// the default master volume (`settings::DEFAULT_MASTER_VOLUME`, another -3 dB) and the caps of
/// the families, the scenes of `scenes` peak before the limiter at about -12 dBFS mining in the
/// rain under the music, -10 dBFS in a close fight and -5 dBFS for a blast in a storm: the
/// limiter only works on what is rarer still, the master turned up or blasts by the dozen.
pub const MIX_HEADROOM_DB: f32 = -2.0;

/// The most the output ever reaches, in dBFS: a little under -1, so that the conversion to the
/// rate of the device, which may overshoot a fraction of a dB between samples, stays under it.
pub const CEILING_DB: f32 = -1.2;

/// How far ahead the limiter looks, in frames (about 2 ms): its gain goes down over that long
/// before a peak, so that the peak itself is under the ceiling, without a click.
const LOOKAHEAD_FRAMES: usize = 96;

/// Seconds for the limiter's gain to come most of the way back up after a peak: slow enough not
/// to pump on the low notes of the music, quick enough that a blast does not hold the world down.
const RELEASE_SECS: f32 = 0.15;

/// The frames mixed at a time: the controls of the voices are read once a block, and their gains
/// ramped over it.
const BLOCK_FRAMES: usize = 64;

/// The most voices waiting for the audio thread to take them. Without a device nothing ever
/// takes them: the voices past this are dropped, as finished, rather than piling up.
const MAX_WAITING: usize = 256;

/// The linear gain of `db` decibels.
pub fn gain_of_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// A group of voices weighed together, lowered together by the ducking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bus {
    /// The blocks, the steps, the blows, the spells and the items.
    Effects,
    /// What the creatures say.
    Creatures,
    /// The weather and the loops of the places: rain, wind, waterfalls, hums.
    Ambience,
    /// The clicks and the sounds of the screens.
    Interface,
    /// The pieces of music and the stings.
    Music,
}

impl Bus {
    pub const ALL: [Bus; 5] = [
        Bus::Effects,
        Bus::Creatures,
        Bus::Ambience,
        Bus::Interface,
        Bus::Music,
    ];
    pub const COUNT: usize = Self::ALL.len();

    pub fn index(self) -> usize {
        self as usize
    }

    /// The gain of the bus before any ducking: the balance between the buses, the player's
    /// volumes coming on top. The effects lead; the creatures, whose cries fall where the ear
    /// is the most sensitive (2 to 5 kHz), a little under; the beds of ambience under them; and
    /// the interface, heard right at the ear many times a minute, well under.
    pub fn trim(self) -> f32 {
        match self {
            Bus::Effects | Bus::Music => 1.0,
            Bus::Creatures => gain_of_db(-1.0),
            Bus::Ambience => gain_of_db(-1.5),
            Bus::Interface => gain_of_db(-4.5),
        }
    }
}

/// An `f32` shared between the game and the audio thread.
#[derive(Debug)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// Where a voice is heard from: its gain in each ear and how much of its highs are left, from
/// the game (`Placement::of`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub left: f32,
    pub right: f32,
    /// The coefficient of a one-pole low-pass filter, 1 to let everything through.
    pub lowpass: f32,
}

/// Within this distance, in blocks, a sound is heard at its full volume; beyond, it falls as the
/// inverse of the distance, 6 dB each time the distance doubles, the way sound spreads in the
/// open. Bevy's attenuation fell as the square of the distance (12 dB each time) from 4 blocks:
/// everything was either right at the ear or gone.
pub const REFERENCE_DISTANCE: f32 = 2.0;

/// The softest a sound within hearing is, whatever its distance (-22 dB), and from how far it
/// fades out, to nothing at `MAX_DISTANCE`.
const FLOOR: f32 = 0.08;
const FADE_FROM: f32 = 36.0;
pub const MAX_DISTANCE: f32 = 48.0;

/// The highs of a sound are dulled from this distance, as the air takes them: the cutoff of the
/// filter goes from `OPEN_CUTOFF_HZ` there down to `FAR_CUTOFF_HZ` at `MAX_DISTANCE`.
const DULL_FROM: f32 = 8.0;
const OPEN_CUTOFF_HZ: f32 = 16_000.0;
const FAR_CUTOFF_HZ: f32 = 2_500.0;

/// How much softer a sound right on one side is in the far ear (-4.4 dB). Bevy's ears, one block
/// apart at a quarter of the scale, played it at half the volume of the near ear, which made a
/// creature walking round the player swing hard from one ear to the other.
const FAR_EAR: f32 = 0.6;

impl Placement {
    /// Heard right in the middle, as the interface and the player's own sounds are.
    pub const CENTRE: Self = Self {
        left: 1.0,
        right: 1.0,
        lowpass: 1.0,
    };

    /// How a sound at `at` is heard by ears at `ears` whose right is `right`.
    pub fn of(ears: Vec3, right: Vec3, at: Vec3) -> Self {
        let offset = at - ears;
        let distance = offset.length();
        let gain = distance_gain(distance);
        let side = if distance > 1e-3 {
            (offset / distance).dot(right).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let (left, right) = if side >= 0.0 {
            (1.0 - (1.0 - FAR_EAR) * side, 1.0)
        } else {
            (1.0, 1.0 + (1.0 - FAR_EAR) * side)
        };
        Self {
            left: left * gain,
            right: right * gain,
            lowpass: lowpass_of(distance),
        }
    }
}

/// The gain of a sound `distance` blocks away.
pub fn distance_gain(distance: f32) -> f32 {
    if distance >= MAX_DISTANCE {
        return 0.0;
    }
    let spread = (REFERENCE_DISTANCE / distance.max(REFERENCE_DISTANCE)).max(FLOOR);
    let fade = 1.0 - ((distance - FADE_FROM) / (MAX_DISTANCE - FADE_FROM)).clamp(0.0, 1.0);
    spread * fade
}

/// The coefficient of the low-pass filter of a sound `distance` blocks away.
fn lowpass_of(distance: f32) -> f32 {
    if distance <= DULL_FROM {
        return 1.0;
    }
    let far = ((distance - DULL_FROM) / (MAX_DISTANCE - DULL_FROM)).clamp(0.0, 1.0);
    // from one cutoff to the other evenly in octaves
    let cutoff = OPEN_CUTOFF_HZ * (FAR_CUTOFF_HZ / OPEN_CUTOFF_HZ).powf(far);
    1.0 - (-std::f32::consts::TAU * cutoff / MIX_RATE as f32).exp()
}

/// What the game sets of a voice, and reads of it.
#[derive(Debug)]
pub struct VoiceControl {
    volume: AtomicF32,
    left: AtomicF32,
    right: AtomicF32,
    lowpass: AtomicF32,
    speed: AtomicF32,
    paused: AtomicBool,
    stopped: AtomicBool,
    finished: AtomicBool,
}

impl VoiceControl {
    pub fn new(volume: f32, speed: f32, paused: bool) -> Self {
        Self {
            volume: AtomicF32::new(volume),
            left: AtomicF32::new(1.0),
            right: AtomicF32::new(1.0),
            lowpass: AtomicF32::new(1.0),
            speed: AtomicF32::new(speed),
            paused: AtomicBool::new(paused),
            stopped: AtomicBool::new(false),
            finished: AtomicBool::new(false),
        }
    }

    /// Read back by the tests.
    #[cfg(test)]
    pub fn volume(&self) -> f32 {
        self.volume.get()
    }

    pub fn set_volume(&self, volume: f32) {
        self.volume.set(if volume.is_finite() {
            volume.max(0.0)
        } else {
            0.0
        });
    }

    pub fn set_speed(&self, speed: f32) {
        if speed.is_finite() && speed > 0.0 {
            self.speed.set(speed);
        }
    }

    pub fn place(&self, placement: Placement) {
        self.left.set(placement.left);
        self.right.set(placement.right);
        self.lowpass.set(placement.lowpass);
    }

    /// Read back by the tests.
    #[cfg(test)]
    pub fn placement(&self) -> Placement {
        Placement {
            left: self.left.get(),
            right: self.right.get(),
            lowpass: self.lowpass.get(),
        }
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    pub fn play(&self) {
        self.paused.store(false, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// Stops the voice for good: it fades out over a block and is dropped.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// Whether the voice played to its end, or was stopped and is gone.
    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    fn finish(&self) {
        self.finished.store(true, Ordering::Release);
    }
}

/// What a voice plays, which can be opened again from its start: a looped voice opens it again
/// each time it ends.
pub trait Feed: Send + Sync + 'static {
    fn open(&self) -> Box<dyn Source + Send>;
}

impl<T: Decodable> Feed for T
where
    T::Decoder: 'static,
{
    fn open(&self) -> Box<dyn Source + Send> {
        Box::new(self.decoder())
    }
}

/// A voice to start: what it plays, already opened, and how.
pub struct VoiceStart {
    pub feed: Box<dyn Feed>,
    pub source: Box<dyn Source + Send>,
    pub bus: Bus,
    pub looped: bool,
    pub control: Arc<VoiceControl>,
}

/// A voice the audio thread plays: its source read frame by frame, resampled to `MIX_RATE` at its
/// speed, turned to stereo, filtered and weighed.
struct Playing {
    control: Arc<VoiceControl>,
    bus: usize,
    looped: bool,
    feed: Box<dyn Feed>,
    source: Box<dyn Source + Send>,
    channels: usize,
    rate: f64,
    /// The two frames of the source the output is between, and how far between.
    previous: [f32; 2],
    next: [f32; 2],
    between: f64,
    /// The source has no more frames: `next` is the silence after its last.
    ended: bool,
    /// The gains of the ears now, ramped toward those of the control.
    gain: [f32; 2],
    /// The state of the low-pass filter of each ear.
    low: [f32; 2],
}

impl Playing {
    fn new(start: VoiceStart) -> Self {
        let mut playing = Self {
            control: start.control,
            bus: start.bus.index(),
            looped: start.looped,
            feed: start.feed,
            channels: 1,
            rate: MIX_RATE as f64,
            source: start.source,
            previous: [0.0; 2],
            next: [0.0; 2],
            between: 0.0,
            ended: false,
            gain: [0.0; 2],
            low: [0.0; 2],
        };
        playing.read_format();
        match playing.read_frame() {
            Some(frame) => playing.next = frame,
            None => playing.ended = true,
        }
        // The first frame is reached at once: no silence before it
        playing.between = 1.0;
        playing
    }

    fn read_format(&mut self) {
        self.channels = self.source.channels().get() as usize;
        self.rate = self.source.sample_rate().get() as f64;
    }

    /// The next frame of the source, in stereo; for a looped voice, its start again after its
    /// end. A sample that is not a number is heard as silence.
    fn read_frame(&mut self) -> Option<[f32; 2]> {
        for attempt in 0..2 {
            if let Some(first) = self.source.next() {
                let frame = if self.channels == 1 {
                    [first, first]
                } else {
                    let second = self.source.next().unwrap_or(first);
                    for _ in 2..self.channels {
                        self.source.next();
                    }
                    [first, second]
                };
                return Some(frame.map(|s| if s.is_finite() { s } else { 0.0 }));
            }
            if !self.looped || attempt == 1 {
                return None;
            }
            self.source = self.feed.open();
            self.read_format();
        }
        None
    }

    /// Adds the next `out.len()` frames of the voice to `out`, weighed by `bus`. False once it
    /// is over: played to its end, or stopped and faded out.
    fn render(&mut self, out: &mut [[f32; 2]], bus: f32) -> bool {
        let control = &self.control;
        let stopped = control.stopped.load(Ordering::Relaxed);
        let running = !stopped && !control.paused.load(Ordering::Relaxed);
        let target = if running {
            let volume = control.volume.get() * bus;
            [volume * control.left.get(), volume * control.right.get()]
        } else {
            [0.0; 2]
        };
        if !running && self.gain == [0.0; 2] {
            // Silent, paused or stopped: a paused voice waits where it is
            return !stopped;
        }
        let alpha = control.lowpass.get().clamp(0.01, 1.0);
        let step = self.rate * control.speed.get().clamp(0.05, 8.0) as f64 / MIX_RATE as f64;
        let frames = out.len() as f32;
        let delta = [
            (target[0] - self.gain[0]) / frames,
            (target[1] - self.gain[1]) / frames,
        ];
        for frame in out.iter_mut() {
            while self.between >= 1.0 {
                self.between -= 1.0;
                self.previous = self.next;
                if self.ended {
                    self.gain = [0.0; 2];
                    return false;
                }
                match self.read_frame() {
                    Some(next) => self.next = next,
                    None => {
                        self.ended = true;
                        self.next = [0.0; 2];
                    }
                }
            }
            let t = self.between as f32;
            self.between += step;
            for ear in 0..2 {
                let sample = self.previous[ear] + (self.next[ear] - self.previous[ear]) * t;
                self.low[ear] += alpha * (sample - self.low[ear]);
                self.gain[ear] += delta[ear];
                frame[ear] += self.low[ear] * self.gain[ear];
            }
        }
        self.gain = target;
        !(stopped && target == [0.0; 2])
    }
}

/// The gains of the buses, which the game sets.
#[derive(Debug)]
struct MixControl {
    buses: [AtomicF32; Bus::COUNT],
}

/// The game's end of the mix: it starts the voices and sets the gains of the buses.
#[derive(Resource, Clone)]
pub struct Mixer {
    waiting: SyncSender<VoiceStart>,
    control: Arc<MixControl>,
}

impl Mixer {
    /// A mixer, and the output that plays it.
    pub fn new() -> (Self, MixOutput) {
        let (waiting, inbox) = sync_channel(MAX_WAITING);
        let control = Arc::new(MixControl {
            buses: Bus::ALL.map(|bus| AtomicF32::new(bus.trim())),
        });
        let output = MixOutput {
            inbox,
            control: control.clone(),
            voices: Vec::new(),
            sum: vec![[0.0; 2]; BLOCK_FRAMES],
            block: vec![[0.0; 2]; BLOCK_FRAMES],
            next: BLOCK_FRAMES * 2,
            limiter: Limiter::new(gain_of_db(CEILING_DB), LOOKAHEAD_FRAMES, RELEASE_SECS),
            limited: true,
        };
        (Self { waiting, control }, output)
    }

    /// Hands `start` to the audio thread. When too many wait, it is dropped and marked finished.
    pub fn play(&self, start: VoiceStart) {
        let control = start.control.clone();
        if self.waiting.try_send(start).is_err() {
            control.finish();
        }
    }

    /// Sets the gain of `bus`, its trim and its ducking together.
    pub fn set_bus(&self, bus: Bus, gain: f32) {
        self.control.buses[bus.index()].set(gain);
    }
}

/// The mix as a source of samples: the voices summed, lowered by the headroom and limited, in
/// stereo at `MIX_RATE`, without end.
pub struct MixOutput {
    inbox: Receiver<VoiceStart>,
    control: Arc<MixControl>,
    voices: Vec<Playing>,
    sum: Vec<[f32; 2]>,
    block: Vec<[f32; 2]>,
    /// The next sample of `block` to give, of its two ears in turn.
    next: usize,
    limiter: Limiter,
    /// Whether the limiter works: always, but to measure what it does.
    limited: bool,
}

impl MixOutput {
    /// Turns the limiter off, or back on: the scenes measure what reaches it.
    #[cfg(test)]
    pub fn set_limited(&mut self, limited: bool) {
        self.limited = limited;
    }

    /// How many voices play.
    #[cfg(test)]
    pub fn voices(&self) -> usize {
        self.voices.len()
    }

    fn render(&mut self) {
        while let Ok(start) = self.inbox.try_recv() {
            self.voices.push(Playing::new(start));
        }
        self.sum.fill([0.0; 2]);
        let buses = self.control.buses.each_ref().map(AtomicF32::get);
        let sum = &mut self.sum;
        self.voices.retain_mut(|voice| {
            let playing = voice.render(sum, buses[voice.bus]);
            if !playing {
                voice.control.finish();
            }
            playing
        });
        let headroom = gain_of_db(MIX_HEADROOM_DB);
        for (out, frame) in self.block.iter_mut().zip(self.sum.iter()) {
            let frame = frame.map(|s| s * headroom);
            *out = if self.limited {
                self.limiter.process(frame)
            } else {
                frame
            };
        }
    }
}

impl Iterator for MixOutput {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.next >= BLOCK_FRAMES * 2 {
            self.render();
            self.next = 0;
        }
        let sample = self.block[self.next / 2][self.next % 2];
        self.next += 1;
        Some(sample)
    }
}

impl Source for MixOutput {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(MIX_RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// A limiter that looks ahead: for each frame, the gain that would bring it under the ceiling;
/// the least of those over the next `lookahead` frames, let back up slowly (`release`), then
/// averaged over `lookahead` frames, so that the gain glides down before a peak and is, at the
/// peak, at most what it needs. The frames come out `lookahead - 1` frames late. Both ears are
/// weighed alike, so that a sound does not move.
pub struct Limiter {
    ceiling: f32,
    lookahead: usize,
    release: f32,
    delayed: VecDeque<[f32; 2]>,
    /// The gains needed over the window, increasing from front to back, with their frame.
    least: VecDeque<(u64, f32)>,
    held: f32,
    averaged: VecDeque<f32>,
    sum: f64,
    frame: u64,
}

impl Limiter {
    pub fn new(ceiling: f32, lookahead: usize, release_secs: f32) -> Self {
        let lookahead = lookahead.max(1);
        Self {
            ceiling,
            lookahead,
            release: 1.0 - (-1.0 / (release_secs * MIX_RATE as f32)).exp(),
            delayed: std::iter::repeat_n([0.0; 2], lookahead - 1).collect(),
            least: VecDeque::with_capacity(lookahead + 1),
            held: 1.0,
            averaged: std::iter::repeat_n(1.0, lookahead).collect(),
            sum: lookahead as f64,
            frame: 0,
        }
    }

    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let peak = frame[0].abs().max(frame[1].abs());
        let needed = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        while self.least.back().is_some_and(|&(_, gain)| gain >= needed) {
            self.least.pop_back();
        }
        self.least.push_back((self.frame, needed));
        while self
            .least
            .front()
            .is_some_and(|&(at, _)| at + self.lookahead as u64 <= self.frame)
        {
            self.least.pop_front();
        }
        let least = self.least.front().map_or(1.0, |&(_, gain)| gain);
        self.held = if least < self.held {
            least
        } else {
            self.held + (least - self.held) * self.release
        };
        self.averaged.push_back(self.held);
        self.sum += self.held as f64;
        if let Some(oldest) = self.averaged.pop_front() {
            self.sum -= oldest as f64;
        }
        let gain = (self.sum / self.lookahead as f64) as f32;
        self.delayed.push_back(frame);
        let out = self.delayed.pop_front().unwrap_or([0.0; 2]);
        self.frame += 1;
        // The average is at most the gain each frame of its window needs; the clamp only keeps
        // the rounding of the sum from ever showing
        out.map(|s| (s * gain).clamp(-self.ceiling, self.ceiling))
    }
}

/// The mix, as an asset Bevy plays: its output is taken by the first player of it, and any
/// other plays nothing.
#[derive(Asset, TypePath)]
pub struct MixBus {
    output: Mutex<Option<MixOutput>>,
}

impl MixBus {
    pub fn new(output: MixOutput) -> Self {
        Self {
            output: Mutex::new(Some(output)),
        }
    }
}

/// The mix played by Bevy, or nothing for a second player of it.
pub struct MixPlayback(Option<MixOutput>);

impl Decodable for MixBus {
    type Decoder = MixPlayback;

    fn decoder(&self) -> MixPlayback {
        let output = self.output.lock().ok().and_then(|mut output| output.take());
        if output.is_none() {
            warn!("The mix is played twice: the second player is silent");
        }
        MixPlayback(output)
    }
}

impl Iterator for MixPlayback {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        self.0.as_mut()?.next()
    }
}

impl Source for MixPlayback {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(MIX_RATE).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound of constant samples, `frames` long, of `channels` at `rate`.
    #[derive(Clone)]
    struct Constant {
        value: f32,
        frames: usize,
        channels: u16,
        rate: u32,
    }

    struct ConstantSamples {
        sound: Constant,
        left: usize,
    }

    impl Iterator for ConstantSamples {
        type Item = Sample;
        fn next(&mut self) -> Option<Sample> {
            self.left = self.left.checked_sub(1)?;
            Some(self.sound.value)
        }
    }

    impl Source for ConstantSamples {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            ChannelCount::new(self.sound.channels).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            SampleRate::new(self.sound.rate).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    impl Feed for Constant {
        fn open(&self) -> Box<dyn Source + Send> {
            Box::new(ConstantSamples {
                sound: self.clone(),
                left: self.frames * self.channels as usize,
            })
        }
    }

    fn start(
        mixer: &Mixer,
        sound: Constant,
        bus: Bus,
        looped: bool,
        volume: f32,
    ) -> Arc<VoiceControl> {
        let control = Arc::new(VoiceControl::new(volume, 1.0, false));
        mixer.play(VoiceStart {
            source: sound.open(),
            feed: Box::new(sound),
            bus,
            looped,
            control: control.clone(),
        });
        control
    }

    fn pull(output: &mut MixOutput, frames: usize) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|_| [output.next().unwrap(), output.next().unwrap()])
            .collect()
    }

    const fn constant(value: f32, frames: usize) -> Constant {
        Constant {
            value,
            frames,
            channels: 1,
            rate: MIX_RATE,
        }
    }

    #[test]
    fn the_limiter_keeps_every_frame_under_its_ceiling_and_leaves_soft_ones_alone() {
        let ceiling = gain_of_db(-1.0);
        let mut limiter = Limiter::new(ceiling, 64, 0.1);
        let mut out = Vec::new();
        // a soft tone, then a burst eight times over full scale, then the soft tone again
        for i in 0..40_000 {
            let tone = (i as f32 * 0.05).sin();
            let loud = if (5_000..5_400).contains(&i) {
                8.0
            } else {
                0.3
            };
            out.push(limiter.process([tone * loud, -tone * loud * 0.5]));
        }
        let peak = out.iter().flatten().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= ceiling, "{peak}");
        // long before the burst, nothing changed but the delay of the lookahead
        for (i, frame) in out.iter().enumerate().take(4_000).skip(100) {
            let tone = ((i - 63) as f32 * 0.05).sin() * 0.3;
            assert!((frame[0] - tone).abs() < 1e-5, "{i}");
        }
        // and long after, the gain came back up
        let late = 39_000;
        let tone = ((late - 63) as f32 * 0.05).sin() * 0.3;
        assert!((out[late][0] - tone).abs() < 1e-3);
    }

    #[test]
    fn the_limiter_catches_a_single_sample_spike() {
        let ceiling = gain_of_db(-1.0);
        let mut limiter = Limiter::new(ceiling, 32, 0.1);
        let peak = (0..200)
            .flat_map(|i| limiter.process(if i == 50 { [4.0, -4.0] } else { [0.1, 0.1] }))
            .fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= ceiling && peak > 0.8, "{peak}");
    }

    #[test]
    fn voices_are_summed_weighed_by_their_bus_then_limited() {
        let (mixer, mut output) = Mixer::new();
        let headroom = gain_of_db(MIX_HEADROOM_DB);
        start(&mixer, constant(0.1, 10_000), Bus::Effects, false, 1.0);
        start(&mixer, constant(0.1, 10_000), Bus::Music, false, 0.5);
        mixer.set_bus(Bus::Music, 0.5);
        let out = pull(&mut output, 2_000);
        let expected = (0.1 + 0.1 * 0.5 * 0.5) * headroom;
        let frame = out[1_000];
        assert!(
            (frame[0] - expected).abs() < 1e-4,
            "{frame:?} for {expected}"
        );
        assert_eq!(frame[0], frame[1]);

        // twenty loud voices together never pass the ceiling
        for _ in 0..20 {
            start(&mixer, constant(0.9, 10_000), Bus::Effects, false, 1.0);
        }
        let out = pull(&mut output, 4_000);
        let peak = out.iter().flatten().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= gain_of_db(CEILING_DB) + 1e-6, "{peak}");
    }

    #[test]
    fn a_voice_ends_with_its_sound_unless_looped_and_a_stopped_one_fades_out() {
        let (mixer, mut output) = Mixer::new();
        let once = start(&mixer, constant(0.2, 1_000), Bus::Effects, false, 1.0);
        let looped = start(&mixer, constant(0.2, 300), Bus::Ambience, true, 1.0);
        pull(&mut output, 2_000);
        assert!(once.is_finished());
        assert!(!looped.is_finished());
        assert_eq!(output.voices(), 1);
        looped.stop();
        pull(&mut output, BLOCK_FRAMES * 3);
        assert!(looped.is_finished());
        assert_eq!(output.voices(), 0);
        // once out of the delay of the limiter
        let silent = pull(&mut output, LOOKAHEAD_FRAMES + BLOCK_FRAMES * 2);
        assert!(silent[LOOKAHEAD_FRAMES..]
            .iter()
            .flatten()
            .all(|s| *s == 0.0));
    }

    #[test]
    fn a_paused_voice_waits_where_it_is() {
        let (mixer, mut output) = Mixer::new();
        let voice = start(&mixer, constant(0.2, 2_000), Bus::Effects, false, 1.0);
        pull(&mut output, 512);
        voice.pause();
        let paused = pull(&mut output, 20_000);
        assert!(!voice.is_finished());
        assert!(paused[LOOKAHEAD_FRAMES + BLOCK_FRAMES * 2..]
            .iter()
            .flatten()
            .all(|s| *s == 0.0));
        voice.play();
        pull(&mut output, 512);
        let resumed = pull(&mut output, 512);
        assert!(resumed[0][0] > 0.0);
        pull(&mut output, 2_000);
        assert!(voice.is_finished());
    }

    #[test]
    fn a_voice_plays_at_its_speed_whatever_its_rate() {
        // a second of a sound at 22 050 Hz, played twice as fast: half a second at the mix rate
        let (mixer, mut output) = Mixer::new();
        let sound = Constant {
            value: 0.2,
            frames: 22_050,
            channels: 2,
            rate: 22_050,
        };
        let control = Arc::new(VoiceControl::new(1.0, 2.0, false));
        mixer.play(VoiceStart {
            source: sound.open(),
            feed: Box::new(sound),
            bus: Bus::Effects,
            looped: false,
            control: control.clone(),
        });
        let out = pull(&mut output, MIX_RATE as usize);
        let heard = out.iter().filter(|frame| frame[0] > 0.01).count();
        let half = MIX_RATE as usize / 2;
        assert!(heard.abs_diff(half) < 200, "{heard}");
        assert!(control.is_finished());
    }

    #[test]
    fn too_many_voices_waiting_are_dropped_as_finished() {
        let (mixer, _output) = Mixer::new();
        let controls: Vec<_> = (0..MAX_WAITING + 3)
            .map(|_| start(&mixer, constant(0.1, 10), Bus::Effects, false, 1.0))
            .collect();
        assert!(!controls[0].is_finished());
        assert!(controls[MAX_WAITING..].iter().all(|c| c.is_finished()));
    }

    #[test]
    fn a_sound_is_softer_and_duller_the_farther_and_never_swings_hard_to_one_ear() {
        assert_eq!(distance_gain(0.5), 1.0);
        assert_eq!(distance_gain(REFERENCE_DISTANCE), 1.0);
        assert!((distance_gain(4.0) - 0.5).abs() < 1e-6);
        assert!((distance_gain(16.0) - 0.125).abs() < 1e-6);
        assert_eq!(distance_gain(30.0), FLOOR);
        assert!(distance_gain(42.0) < FLOOR && distance_gain(42.0) > 0.0);
        assert_eq!(distance_gain(MAX_DISTANCE), 0.0);
        assert_eq!(lowpass_of(4.0), 1.0);
        assert!(lowpass_of(20.0) < lowpass_of(10.0));
        assert!(lowpass_of(MAX_DISTANCE) > 0.2);

        let ears = Vec3::ZERO;
        let right = Vec3::X;
        let ahead = Placement::of(ears, right, Vec3::new(0.0, 0.0, -1.0));
        assert_eq!((ahead.left, ahead.right), (1.0, 1.0));
        let side = Placement::of(ears, right, Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(side.right, 1.0);
        assert!((side.left - FAR_EAR).abs() < 1e-6);
        let left = Placement::of(ears, right, Vec3::new(-8.0, 0.0, 0.0));
        assert!(left.left > left.right && left.right > 0.0);
        assert!((left.left - 0.25).abs() < 1e-6);
    }
}
