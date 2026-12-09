//! The fixed step of the local player (`docs/design/netcode-v2.md`, §1). The client simulates
//! its player at the server's real-time rate, `REALTIME_TICKS_PER_SECOND`, whatever its frame
//! rate: each frame runs as many fixed steps as the time since the last one holds (none at
//! 240 fps three frames in four, two at 30 fps), each one input for the server of exactly one
//! fixed step (`shared::fixed_step_ms`), which the server simulates the same.
//!
//! - `SimClock` counts the steps of each frame from the real time, a little faster or slower so
//!   that the inputs reach the server just ahead of the ticks that take them (`nudge`, from
//!   `OwnMotion::input_buffer_margin`), and tells how far the frame is into the next step
//!   (`alpha`), which the player is drawn at (`smoothing::StepBack`).
//! - A frame longer than `MAX_STEPS_PER_FRAME` steps drops the time beyond, but the server's
//!   ticks went on meanwhile, making up the inputs it missed from the keys of the last one
//!   (`shared::MAX_COAST_TICKS` of them at most): the frame runs that much of the time it drops
//!   first, the same way (`SimClock::coasted`), so that its own inputs come after those the
//!   server made up rather than in their place, dropped as late.
//! - An input of the client the server made up (`OwnMotion::inputs_made_up`) came late, and so
//!   would the next ones, by as many ticks: each input made up took the number of one of the
//!   client's, and the client sends one a tick. The frames that run steps run one more each
//!   until they won those ticks back (`catch_up`), rather than the nudge's 1.5 % taking seconds
//!   while the server makes up the first inputs of each frame.
//! - The frames between two steps still see the keys and the mouse: what they saw is latched
//!   (`LatchedInput`) and taken by the next step, so that a press shorter than a step is never
//!   lost, and the moment of the first instant action within its step is told the server
//!   (`PlayerFrameInput::subtick_frac`).

use std::hash::Hash;

use bevy::prelude::*;
use shared::{fixed_step_ms, MAX_COAST_TICKS, REALTIME_TICK_SECS};

use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::state::KeyMap;

/// The most fixed steps a frame runs with its own keys: 100 ms. A longer frame (a stall, a
/// window dragged) drops the time beyond, but for the steps the server made up meanwhile
/// (`SimClock::coasted`): the player goes on from where it was rather than racing to catch up.
pub const MAX_STEPS_PER_FRAME: u32 = 6;
/// The most fixed steps a frame runs: its own, those the server made up meanwhile
/// (`SimClock::coasted`), and one to catch up (`SimClock::catch_up`).
#[cfg(test)]
pub const MAX_FRAME_STEPS: u32 = MAX_STEPS_PER_FRAME + MAX_COAST_TICKS + 1;
/// How much faster or slower the clock runs to bring the inputs back to the depth the server
/// aims at: 1.5 %, a step every 1.1 s, too little to be felt.
pub const CLOCK_NUDGE: f64 = 0.015;
/// The margin of the server's queue (`OwnMotion::input_buffer_margin`) from which the clock
/// slows down: one input of cushion more than the server aims at is let be, the jitter of the
/// network moves it by one.
const SLOW_DOWN_MARGIN: i8 = 2;
/// How far the clock of the inputs may drift from the real one before it takes it again, in
/// ms: a stall, or a clock of the system set.
const RESYNC_MS: u64 = 1000;
/// A thousandth of a microsecond: the frames of a 60 Hz display, `1/60` s each, run one step
/// each rather than none and two by the rounding of the floats.
const EPSILON_SECS: f64 = 1e-9;

/// The clock of the local player's fixed steps.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SimClock {
    /// The time not simulated yet, in seconds, under a step after each frame.
    accumulator: f64,
    /// How fast the clock runs against the real time: 1, or 1 ± `CLOCK_NUDGE`.
    rate: f64,
    /// The fixed steps of this frame.
    steps: u32,
    /// Of them, the first ones, which repeat the last step's keys.
    coasted: u32,
    /// The steps the clock is behind the server's ticks by, which the frames that run steps run
    /// one more each for (`catch_up`).
    behind: u32,
    /// The number of the last input acknowledged by a state of the server whose made-up inputs
    /// the clock caught up for: each of them once.
    caught_up_to: u32,
    /// The time of the last step, in ms of the clock of the frames (`SyncTime`).
    last_step_ms: Option<u64>,
}

impl Default for SimClock {
    fn default() -> Self {
        Self {
            accumulator: 0.0,
            rate: 1.0,
            steps: 0,
            coasted: 0,
            behind: 0,
            caught_up_to: 0,
            last_step_ms: None,
        }
    }
}

impl SimClock {
    /// Takes `real_secs` of real time, a frame's: gives the fixed steps it runs, those it
    /// coasts included.
    pub fn advance(&mut self, real_secs: f64) -> u32 {
        self.accumulator += real_secs.max(0.0) * self.rate;
        let due = ((self.accumulator + EPSILON_SECS) / REALTIME_TICK_SECS).floor() as u32;
        let own = due.min(MAX_STEPS_PER_FRAME);
        self.coasted = (due - own).min(MAX_COAST_TICKS);
        let steps = own + self.coasted;
        self.accumulator = (self.accumulator - f64::from(steps) * REALTIME_TICK_SECS).max(0.0);
        if due > steps {
            // the time beyond is dropped, as the server, out of inputs past those it made up,
            // left the player still meanwhile: the next step is a whole step away. A frame a
            // little over `MAX_STEPS_PER_FRAME` keeps the share of a step it ran into, which
            // the server's ticks run too
            self.accumulator = 0.0;
        }
        // and one of the steps the inputs came late by, with the frame's keys
        let steps = if steps > 0 && self.behind > 0 {
            self.behind -= 1;
            steps + 1
        } else {
            steps
        };
        self.steps = steps;
        steps
    }

    /// Catches up with the inputs of the client the server made up, told by a state of it
    /// acknowledging `last_ack_seq`, the last `inputs_made_up` of them made up (`OwnMotion`),
    /// `last_sent` the last input the client numbered: those it had sent came after their ticks,
    /// and the next ones would too, by as many ticks. Those it had not numbered yet are no
    /// lateness: the client sent none meanwhile (a player held, or dead), and the server leaves
    /// its player still until it does. The frames that run steps run one more each for every
    /// one not caught up for yet, `MAX_COAST_TICKS` at most.
    pub fn catch_up(&mut self, last_ack_seq: u32, inputs_made_up: u8, last_sent: u32) {
        let first_made_up = last_ack_seq.saturating_sub(u32::from(inputs_made_up));
        let late = last_ack_seq
            .min(last_sent)
            .saturating_sub(first_made_up.max(self.caught_up_to));
        self.caught_up_to = self.caught_up_to.max(last_ack_seq);
        self.behind = (self.behind + late).min(MAX_COAST_TICKS);
    }

    /// The fixed steps of this frame.
    pub fn steps(&self) -> u32 {
        self.steps
    }

    /// How many of the first steps of this frame repeat the keys of the step before, without
    /// what it did once, as the server makes up an input missing at its tick: those of the time
    /// a stalled frame overran `MAX_STEPS_PER_FRAME` by, `MAX_COAST_TICKS` at most. The server's
    /// ticks went on meanwhile and ran out of this client's inputs: the inputs it made up take
    /// those steps' numbers, and the frame's own come after them.
    pub fn coasted(&self) -> u32 {
        self.coasted
    }

    /// The number the last input of this frame takes, `last_seq` the last one queued before
    /// it: the frame runs one step at least (`player_movement_system`).
    pub fn last_step_seq(&self, last_seq: u32) -> u32 {
        next_seq(last_seq, self.steps.max(1))
    }

    /// How far the frame is into the next step, in [0, 1): the share of the last step's move
    /// the player is drawn short of.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / REALTIME_TICK_SECS).clamp(0.0, 1.0) as f32
    }

    /// How fast the clock runs against the real time.
    #[cfg(test)]
    pub(crate) fn rate(&self) -> f64 {
        self.rate
    }

    /// Follows the margin of the server's queue of the inputs of this client
    /// (`OwnMotion::input_buffer_margin`): an input missing at its tick (a negative margin) runs
    /// the clock faster, so that the inputs leave earlier; a queue deeper than it needs, slower,
    /// so that they wait less there.
    pub fn nudge(&mut self, margin: i8) {
        self.rate = if margin < 0 {
            1.0 + CLOCK_NUDGE
        } else if margin >= SLOW_DOWN_MARGIN {
            1.0 - CLOCK_NUDGE
        } else {
            1.0
        };
    }

    /// The ms of the steps of this frame, the input before the first numbered `last_seq`.
    pub fn frame_ms(&self, last_seq: u32) -> u64 {
        (1..=self.steps)
            .map(|step| fixed_step_ms(u64::from(next_seq(last_seq, step))))
            .sum()
    }

    /// When, within the step that takes them, the actions of this frame happen, in 256ths of
    /// the step (`PlayerFrameInput::subtick_frac`): a frame that runs steps runs them after the
    /// action, at the end of the first one's time; another, as far into the coming step as
    /// the frame is. Never 0, which tells no action.
    pub fn subtick(&self) -> u8 {
        if self.steps > 0 {
            u8::MAX
        } else {
            (self.alpha() * 256.0).round().clamp(1.0, 255.0) as u8
        }
    }

    /// The time of the step of `delta_ms` after the last one, in a frame at `now_ms`: the time of
    /// the last step and its length, so that the times of the inputs grow with their steps; the
    /// frame's time when the two drifted apart.
    pub fn step_time_ms(&mut self, now_ms: u64, delta_ms: u64) -> u64 {
        let next = self
            .last_step_ms
            .map_or(now_ms, |last| last.saturating_add(delta_ms));
        let next = if next.abs_diff(now_ms) > RESYNC_MS {
            now_ms
        } else {
            next
        };
        self.last_step_ms = Some(next);
        next
    }
}

/// The number of the `step`-th input after `last_seq`, as `PlayerTickInputsBuffer::queue` numbers
/// them: never 0.
fn next_seq(last_seq: u32, step: u32) -> u32 {
    (0..step).fold(last_seq, |seq, _| seq.wrapping_add(1).max(1))
}

/// What the frames since the last fixed step saw of the keys and the mouse, for the next step:
/// each key or button held in one of them is held, and pressed if it was pressed in one.
#[derive(Resource, Default, Debug)]
pub struct LatchedInput {
    keys: ButtonInput<KeyCode>,
    mouse: ButtonInput<MouseButton>,
    /// `SimClock::subtick` of the first frame that saw an instant action, 0 without one.
    subtick: u8,
}

impl LatchedInput {
    /// The keys as the step of this frame sees them: those of the frame, with those latched.
    pub fn keys(&self, now: &ButtonInput<KeyCode>) -> ButtonInput<KeyCode> {
        merged(now, &self.keys)
    }

    /// The mouse buttons as the step of this frame sees them.
    pub fn mouse(&self, now: &ButtonInput<MouseButton>) -> ButtonInput<MouseButton> {
        merged(now, &self.mouse)
    }

    /// Takes in what a frame that ran no step saw.
    fn fold(&mut self, keys: &ButtonInput<KeyCode>, mouse: &ButtonInput<MouseButton>) {
        fold(&mut self.keys, keys);
        fold(&mut self.mouse, mouse);
    }
}

/// `latched` with what `now` holds and pressed: a key pressed and let go within the frame is
/// held.
fn fold<T: Copy + Eq + Hash + Send + Sync + 'static>(
    latched: &mut ButtonInput<T>,
    now: &ButtonInput<T>,
) {
    let held: Vec<T> = now
        .get_pressed()
        .chain(now.get_just_pressed())
        .copied()
        .collect();
    for button in held {
        let pressed = latched.just_pressed(button) || now.just_pressed(button);
        latched.press(button);
        if !pressed {
            latched.clear_just_pressed(button);
        }
    }
}

/// `now` with what `latched` held: held, and pressed if it was pressed in either.
fn merged<T: Copy + Eq + Hash + Send + Sync + 'static>(
    now: &ButtonInput<T>,
    latched: &ButtonInput<T>,
) -> ButtonInput<T> {
    let mut merged = now.clone();
    for &button in latched.get_pressed() {
        let pressed = latched.just_pressed(button) || now.just_pressed(button);
        merged.reset(button);
        merged.press(button);
        if !pressed {
            merged.clear_just_pressed(button);
        }
    }
    merged
}

/// Whether the frame saw an instant action pressed: a click, or the press of a key that acts
/// at once.
pub fn instant_press(
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    key_map: &KeyMap,
) -> bool {
    mouse.any_just_pressed([MouseButton::Left, MouseButton::Right])
        || [
            GameAction::Jump,
            GameAction::SlideOrRoll,
            GameAction::UseAccessory,
            GameAction::ToggleFlyMode,
        ]
        .into_iter()
        .any(|action| is_action_just_pressed(action, keys, key_map))
}

/// Gives the frame's input the moment of its first instant action within its step
/// (`PlayerFrameInput::subtick_frac`): that of a frame since the last step, or this frame's.
pub fn stamp_subtick(
    clock: Res<SimClock>,
    latched: Res<LatchedInput>,
    (keys, mouse, key_map): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Res<KeyMap>,
    ),
    mut frame_inputs: ResMut<CurrentFrameInputs>,
) {
    frame_inputs.0.subtick_frac = if latched.subtick != 0 {
        latched.subtick
    } else if instant_press(&keys, &mouse, &key_map) {
        clock.subtick()
    } else {
        0
    };
}

/// At the end of a frame: one that ran no step latches what it saw for the next step; one that
/// ran steps gave them what was latched, which starts over.
pub fn latch_frame_input(
    clock: Res<SimClock>,
    (keys, mouse, key_map): (
        Res<ButtonInput<KeyCode>>,
        Res<ButtonInput<MouseButton>>,
        Res<KeyMap>,
    ),
    mut latched: ResMut<LatchedInput>,
) {
    if clock.steps() > 0 {
        *latched = LatchedInput::default();
        return;
    }
    if latched.subtick == 0 && instant_press(&keys, &mouse, &key_map) {
        latched.subtick = clock.subtick();
    }
    latched.fold(&keys, &mouse);
}

/// Starts the clock, the latch and the step drawn of a new session afresh.
pub fn reset_sim_clock(
    mut clock: ResMut<SimClock>,
    mut latched: ResMut<LatchedInput>,
    mut step_back: ResMut<super::smoothing::StepBack>,
) {
    *clock = SimClock::default();
    *latched = LatchedInput::default();
    *step_back = super::smoothing::StepBack::default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::REALTIME_TICKS_PER_SECOND;

    /// The steps of a second of frames at `fps`, and how far into the next step each frame is.
    fn second_at(fps: u32) -> (u32, Vec<f32>) {
        let mut clock = SimClock::default();
        let mut steps = 0;
        let mut alphas = Vec::new();
        for _ in 0..fps {
            steps += clock.advance(1.0 / f64::from(fps));
            assert!(clock.steps() <= 3, "{fps} fps: {} steps", clock.steps());
            alphas.push(clock.alpha());
        }
        (steps, alphas)
    }

    #[test]
    fn a_second_runs_sixty_steps_at_any_frame_rate() {
        for fps in [24, 30, 60, 75, 144, 165, 240, 360] {
            let (steps, alphas) = second_at(fps);
            assert!(
                (steps as i64 - REALTIME_TICKS_PER_SECOND as i64).abs() <= 1,
                "{fps} fps: {steps} steps"
            );
            assert!(alphas.iter().all(|alpha| (0.0..1.0).contains(alpha)));
        }
    }

    #[test]
    fn a_frame_at_sixty_hertz_runs_exactly_one_step() {
        let mut clock = SimClock::default();
        for _ in 0..600 {
            assert_eq!(clock.advance(REALTIME_TICK_SECS), 1);
        }
    }

    #[test]
    fn a_stall_runs_a_hundred_ms_of_steps_after_those_the_server_made_up_and_drops_the_rest() {
        let mut clock = SimClock::default();
        assert_eq!(clock.advance(2.0), MAX_STEPS_PER_FRAME + MAX_COAST_TICKS);
        assert_eq!(clock.coasted(), MAX_COAST_TICKS);
        assert!(clock.alpha() < 1.0);
        // and goes on at its pace
        assert_eq!(clock.advance(REALTIME_TICK_SECS), 1);
        assert_eq!(clock.coasted(), 0);
        // a frame of 125 ms overran 100 by a step and a half: one step made up
        let mut clock = SimClock::default();
        assert_eq!(clock.advance(0.125), MAX_STEPS_PER_FRAME + 1);
        assert_eq!(clock.coasted(), 1);
        // and one of 100 ms none
        let mut clock = SimClock::default();
        assert_eq!(clock.advance(0.1), MAX_STEPS_PER_FRAME);
        assert_eq!(clock.coasted(), 0);
        // frames of 110 ms keep the time they ran past their steps: 66 steps a second
        let mut clock = SimClock::default();
        let steps: u32 = (0..100).map(|_| clock.advance(0.11)).sum();
        assert!((659..=660).contains(&steps), "{steps} steps");
    }

    /// The server made up the inputs 11 to 13, the client's, come late: the next three frames
    /// that run steps run one more each, once only, whatever state tells of them again.
    #[test]
    fn the_inputs_made_up_by_the_server_are_caught_up_for_a_step_a_frame_and_once() {
        let mut clock = SimClock::default();
        clock.catch_up(10, 0, 20);
        clock.catch_up(12, 2, 20);
        clock.catch_up(13, 3, 20);
        // a frame without time runs none
        assert_eq!(clock.advance(0.0), 0);
        let frames: Vec<u32> = (0..5).map(|_| clock.advance(REALTIME_TICK_SECS)).collect();
        assert_eq!(frames, [2, 2, 2, 1, 1]);
        // told again, or by an older state come late, they change nothing
        clock.catch_up(13, 3, 20);
        clock.catch_up(12, 2, 20);
        assert_eq!(clock.advance(REALTIME_TICK_SECS), 1);
        // never more than the server makes up in a row
        clock.catch_up(30, 3, 50);
        clock.catch_up(40, 3, 50);
        let frames: Vec<u32> = (0..5).map(|_| clock.advance(REALTIME_TICK_SECS)).collect();
        assert_eq!(frames, [2, 2, 2, 1, 1]);
        // and those the client had not numbered yet, sending none meanwhile, are no lateness
        clock.catch_up(63, 3, 60);
        assert_eq!(clock.advance(REALTIME_TICK_SECS), 1);
        clock.catch_up(66, 3, 64);
        let frames: Vec<u32> = (0..2).map(|_| clock.advance(REALTIME_TICK_SECS)).collect();
        assert_eq!(frames, [2, 1]);
    }

    #[test]
    fn the_margin_of_the_server_nudges_the_clock_by_a_step_and_a_half_a_hundred() {
        let mut clock = SimClock::default();
        clock.nudge(-2);
        assert_eq!(clock.rate(), 1.0 + CLOCK_NUDGE);
        clock.nudge(0);
        assert_eq!(clock.rate(), 1.0);
        clock.nudge(1);
        assert_eq!(clock.rate(), 1.0);
        clock.nudge(3);
        assert_eq!(clock.rate(), 1.0 - CLOCK_NUDGE);
        // 1000 frames of 60 Hz run 15 steps less
        let steps: u32 = (0..1000).map(|_| clock.advance(REALTIME_TICK_SECS)).sum();
        assert_eq!(steps, 985);
    }

    /// A client on a 144 Hz display whose inputs reach the server `ONE_WAY` ticks later, the
    /// server taking one each tick from its queue (an input missing at its tick is made up, and
    /// the real one dropped when it comes) and telling the client its margin back as late:
    /// started with a queue too deep, or starved, the nudged clock brings the queue to the depth
    /// the server aims at within seconds, and keeps it there.
    #[test]
    fn the_nudged_clock_brings_the_queue_of_the_server_to_its_target() {
        use std::collections::VecDeque;
        const TARGET: i64 = 2;
        const ONE_WAY: u64 = 6;
        let frame = 1.0 / 144.0;
        for start_depth in [0i64, 10] {
            let mut clock = SimClock::default();
            // the inputs on their way up, and the margins on their way down, by the tick they
            // arrive at
            let mut up: VecDeque<u64> = VecDeque::new();
            let mut down: VecDeque<(u64, i8)> = VecDeque::new();
            let (mut depth, mut made_up) = (start_depth, 0);
            let mut client_time = 0.0;
            let mut margins = Vec::new();
            for tick in 0..60 * 60u64 {
                let tick_end = (tick + 1) as f64 * REALTIME_TICK_SECS;
                while client_time + frame <= tick_end {
                    client_time += frame;
                    for _ in 0..clock.advance(frame) {
                        up.push_back(tick + ONE_WAY);
                    }
                }
                while up.front().is_some_and(|at| *at <= tick) {
                    up.pop_front();
                    if made_up > 0 {
                        made_up -= 1;
                    } else {
                        depth += 1;
                    }
                }
                let margin = (depth - TARGET) as i8;
                if depth == 0 {
                    made_up += 1;
                }
                depth = (depth - 1).max(0);
                margins.push(margin);
                down.push_back((tick + ONE_WAY, margin));
                while down.front().is_some_and(|(at, _)| *at <= tick) {
                    let (_, margin) = down.pop_front().unwrap();
                    clock.nudge(margin);
                }
            }
            // the last 10 s: at the target, a cushion of one more or one less
            let late = &margins[margins.len() - 600..];
            let off = late.iter().filter(|m| !(-1..=1).contains(*m)).count();
            assert!(
                off * 20 < late.len(),
                "from a depth of {start_depth}: {off} ticks of {} off the target",
                late.len()
            );
            let starved = late.iter().filter(|m| **m <= -TARGET as i8).count();
            assert!(
                starved * 100 < late.len(),
                "from a depth of {start_depth}: {starved} inputs made up"
            );
        }
    }

    #[test]
    fn a_press_between_two_steps_is_held_and_pressed_for_the_next() {
        let mut latched = LatchedInput::default();
        let mut keys = ButtonInput::<KeyCode>::default();
        let mouse = ButtonInput::<MouseButton>::default();
        // pressed and let go within a frame that ran no step
        keys.press(KeyCode::Space);
        keys.release(KeyCode::Space);
        latched.fold(&keys, &mouse);
        keys.clear();
        // the frame of the next step sees it pressed and held
        let seen = latched.keys(&keys);
        assert!(seen.just_pressed(KeyCode::Space));
        assert!(seen.pressed(KeyCode::Space));
        // a key held since before is held, not pressed again
        keys.press(KeyCode::KeyW);
        keys.clear();
        let mut latched = LatchedInput::default();
        latched.fold(&keys, &mouse);
        let seen = latched.keys(&keys);
        assert!(seen.pressed(KeyCode::KeyW));
        assert!(!seen.just_pressed(KeyCode::KeyW));
    }

    #[test]
    fn the_inputs_of_a_frame_are_numbered_and_timed_as_their_steps() {
        let mut clock = SimClock::default();
        clock.advance(3.0 * REALTIME_TICK_SECS);
        assert_eq!(clock.steps(), 3);
        // three steps make a world tick, 50 ms
        assert_eq!(clock.frame_ms(0), 50);
        assert_eq!(clock.frame_ms(u32::MAX), 50);
        assert_eq!(clock.subtick(), u8::MAX);
        // the times of the steps follow their lengths
        let first = clock.step_time_ms(10_000, 17);
        assert_eq!(first, 10_000);
        assert_eq!(clock.step_time_ms(10_000, 17), 10_017);
        // a clock that drifted takes the frame's again
        assert_eq!(clock.step_time_ms(20_000, 16), 20_000);
        // a frame without a step: its actions happen as far into the coming step as it is
        clock.advance(REALTIME_TICK_SECS / 2.0);
        assert_eq!(clock.steps(), 0);
        assert_eq!(clock.subtick(), 128);
    }
}
