//! The hand of a bot: what makes of its orders the input of a person rather than a machine's.
//! An order does not take effect at once but after a reaction time (`Bots::order`); the camera
//! turns at a bounded speed toward where the bot means to look, goes past it and comes back,
//! aims a little beside it at first and corrects, and never stands quite still; the keys of the
//! moves go down and up at uneven points, a little differently left and right; a bot standing
//! idle looks around, hops, crouches or scrolls the hotbar and back; and a dead one clicks
//! Respawn after one to three seconds and a half. How much of each, per bot, is its
//! [`BotStyle`]; [`BotStyle::exact`] keeps none of it, for the tests and the games that need a
//! machine. The chance in it is the bot's own ([`Dice`], seeded with its id): two runs of the
//! same orders give the same inputs.
//!
//! None of it changes what an order does in the end: an aim error and the shake shrink to well
//! within a player's body or a block's face as the hand corrects, a block is broken or laid
//! only once the camera's ray meets it, and a gesture of an idle bot stops as soon as it is
//! given something to do.

use bevy::math::{Quat, Vec2, Vec3};
use bevy::prelude::Transform;
use shared::TICKS_PER_SECOND;

/// The seconds of a tick.
const TICK_SECONDS: f32 = 1.0 / TICKS_PER_SECOND as f32;
/// The steps of the spring of the camera in a tick, for it to stay stable at its stiffest.
const AIM_STEPS: u32 = 5;
/// The furthest the camera looks up or down, in radians (as the client's, 89 degrees).
const MAX_PITCH: f32 = 89.0 * std::f32::consts::PI / 180.0;
/// A turn of the point aimed at wider than this, in radians, between two ticks is a new target:
/// the hand aims beside it again (`BotStyle::aim_error`).
const NEW_TARGET: f32 = 0.2;
/// How fast the aim error shrinks as the hand corrects: its time constant, in seconds.
const CORRECTION_SECONDS: f32 = 0.3;
/// The time constant of the shake of the camera, in seconds.
const SHAKE_SECONDS: f32 = 0.25;
/// The spread of a reaction time around its median (the sigma of its log-normal law), and the
/// bounds it is kept within, in milliseconds.
const REACTION_SPREAD: f32 = 0.22;
const REACTION_MS: (f32, f32) = (120.0, 900.0);
/// The share of its reaction a hand takes to see where the others are (`BotStyle::perception_ms`),
/// and the bounds of that time, in milliseconds.
const PERCEPTION_SHARE: f32 = 0.45;
const PERCEPTION_MS: (f32, f32) = (100.0, 150.0);
/// The ticks a bot stands idle before it starts its gestures.
const IDLE_TICKS: u32 = 30;

/// How a bot plays: the speed and the precision of its hand. The default is an average player
/// (`of_skill(0.5)`). Every field is kept within sense when it is set (`sanitized`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotStyle {
    /// No hand at all: the orders take effect at once, the camera looks straight where it is
    /// told, the keys follow the way exactly, no gesture, a respawn after a second.
    pub exact: bool,
    /// Its skill, from 0 (a beginner) to 1 (a very good player): how often its fingers slip
    /// off the keys of the moves, and what `of_skill` makes of the rest.
    pub skill: f32,
    /// Its median reaction time, in milliseconds: a change of its target, its goal or its
    /// action takes effect after a time drawn around it (a log-normal law).
    pub reaction_ms: f32,
    /// How far beside a new target it aims first, in degrees (the spread of a normal law); the
    /// hand corrects it in about a third of a second.
    pub aim_error: f32,
    /// How far past the point it turns to the camera goes, as a share of the turn (0.1: 10 %).
    pub overshoot: f32,
    /// The milliseconds the camera takes to settle on the point it turns to.
    pub settle_ms: f32,
    /// The fastest the camera turns, in degrees per second.
    pub turn_speed: f32,
    /// How much the camera shakes, in degrees: a smooth noise, never still.
    pub shake: f32,
    /// How many idle gestures it makes in a minute when it stands with nothing to do (looks
    /// around, a hop, a crouch, a scroll of the hotbar and back).
    pub fidget: f32,
    /// The bounds of the time it takes to respawn, in milliseconds, the short ones likelier.
    pub respawn_min_ms: u32,
    pub respawn_max_ms: u32,
}

impl Default for BotStyle {
    fn default() -> Self {
        Self::of_skill(0.5)
    }
}

impl BotStyle {
    /// A player of `skill`, from 0 (a beginner) to 1 (a very good player); 0.5 is an average
    /// one: a reaction in 260 ms, an aim 3.75 degrees off at first, 10 % past the target and
    /// settled in 185 ms.
    pub fn of_skill(skill: f32) -> Self {
        let skill = if skill.is_finite() {
            skill.clamp(0.0, 1.0)
        } else {
            0.5
        };
        Self {
            exact: false,
            skill,
            reaction_ms: 330.0 - 140.0 * skill,
            aim_error: 6.0 - 4.5 * skill,
            overshoot: 0.15 - 0.10 * skill,
            settle_ms: 250.0 - 130.0 * skill,
            turn_speed: 400.0 + 600.0 * skill,
            shake: 1.2 - 0.9 * skill,
            fidget: 6.0,
            respawn_min_ms: 1000,
            respawn_max_ms: 3500,
        }
    }

    /// How late the bot sees where the others are, in milliseconds: the eyes and the mind of a
    /// player see a move about that long after it is made, a share of its reaction, from 100 ms
    /// (a very good player) to 150 ms (a beginner). A machine (`exact`) sees it at once.
    pub fn perception_ms(&self) -> f32 {
        if self.exact {
            return 0.0;
        }
        (self.reaction_ms * PERCEPTION_SHARE)
            .clamp(PERCEPTION_MS.0.min(self.reaction_ms), PERCEPTION_MS.1)
    }

    /// A machine: no hand at all (`exact`).
    pub fn exact() -> Self {
        Self {
            exact: true,
            ..Self::default()
        }
    }

    /// The style with each field within sense: a field not finite takes the average player's.
    pub fn sanitized(self) -> Self {
        let average = Self::of_skill(self.skill);
        let within = |value: f32, fallback: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                fallback
            }
        };
        let respawn_min_ms = self.respawn_min_ms.min(60_000);
        Self {
            exact: self.exact,
            skill: average.skill,
            reaction_ms: within(self.reaction_ms, average.reaction_ms, 0.0, 2000.0),
            aim_error: within(self.aim_error, average.aim_error, 0.0, 30.0),
            overshoot: within(self.overshoot, average.overshoot, 0.0, 0.6),
            settle_ms: within(self.settle_ms, average.settle_ms, 50.0, 2000.0),
            turn_speed: within(self.turn_speed, average.turn_speed, 30.0, 3600.0),
            shake: within(self.shake, average.shake, 0.0, 10.0),
            fidget: within(self.fidget, average.fidget, 0.0, 60.0),
            respawn_min_ms,
            respawn_max_ms: self.respawn_max_ms.clamp(respawn_min_ms, 60_000),
        }
    }

    /// The damping and the stiffness (in radians per second) of the spring of the camera, for
    /// it to go `overshoot` past a turn and settle in `settle_ms`.
    fn spring(&self) -> (f32, f32) {
        let damping = if self.overshoot <= 0.001 {
            1.0
        } else {
            let ln = self.overshoot.ln();
            (-ln / (std::f32::consts::PI.powi(2) + ln * ln).sqrt()).clamp(0.2, 1.0)
        };
        let stiffness = 4.0 / (damping * self.settle_ms / 1000.0);
        (damping, stiffness)
    }
}

/// The chance of one bot: a SplitMix64 seeded with its id, the same draws on every run.
#[derive(Clone, Debug, Default)]
pub struct Dice(u64);

impl Dice {
    pub fn seeded(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in [0, 1).
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A number of a normal law, of mean 0 and spread 1.
    pub fn normal(&mut self) -> f32 {
        let a = self.unit().max(1e-7);
        let b = self.unit();
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }

    /// True once in `1 / p`.
    pub fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    /// A number in [low, high).
    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

/// What an idle bot is doing for a while.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    /// Looks toward this yaw and pitch.
    Look { yaw: f32, pitch: f32 },
    /// Crouches.
    Crouch,
    /// Holds another slot of its hotbar, then takes back `back`.
    Slot { slot: u32, back: u32 },
}

/// What the gestures of an idle bot add to its input this tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fidget {
    /// Where it looks, yaw and pitch, instead of where it looked.
    pub look: Option<(f32, f32)>,
    pub jump: bool,
    pub sneak: bool,
    /// The slot of the hotbar it holds instead.
    pub slot: Option<u32>,
}

/// The state of the hand of a bot.
#[derive(Clone, Debug, Default)]
pub struct Hand {
    pub dice: Dice,
    /// Whether `yaw` and `pitch` were taken from its camera yet.
    aimed: bool,
    /// Where its camera looks, in radians, as `players.teleport-facing`: a yaw of 0 toward -z,
    /// a pitch down when positive; and how fast each turns, in radians per second.
    yaw: f32,
    pitch: f32,
    yaw_speed: f32,
    pitch_speed: f32,
    /// The direction it meant to look at the last tick.
    last_ideal: Option<Vec3>,
    /// How far beside its target it aims now, and the shake, yaw and pitch, in radians.
    offset: Vec2,
    shake: Vec2,
    /// The keys forward, backward, right and left: whether each is down, and the share of the
    /// way along it that presses it and that lets it go, its own for each key.
    keys: [bool; 4],
    press: [f32; 4],
    release: [f32; 4],
    /// The ticks its fingers are still off the keys of the moves.
    slip_ticks: u32,
    /// The ticks it has stood idle, its gesture and the ticks it has left.
    idle_ticks: u32,
    gesture: Option<(Gesture, u32)>,
    /// Whether it holds the button that uses its item (`BotOrders::use_item`): held, it is not
    /// let go when the shake takes its look off the point.
    using: bool,
    /// The ticks it has been dead, and those it waits before it respawns, once drawn.
    pub dead_ticks: u32,
    respawn_ticks: Option<u32>,
}

impl Hand {
    /// The hand of the bot `id`: its chance and its uneven keys.
    pub fn seeded(id: u64) -> Self {
        let mut dice = Dice::seeded(id);
        let mut press = [0.0; 4];
        let mut release = [0.0; 4];
        for (press, release) in press.iter_mut().zip(&mut release) {
            *press = dice.between(0.28, 0.48);
            *release = *press - dice.between(0.08, 0.2);
        }
        Self {
            dice,
            press,
            release,
            ..Default::default()
        }
    }

    /// A reaction time of `style`, in ticks, at least one.
    pub fn reaction_ticks(&mut self, style: &BotStyle) -> u64 {
        let ms = (style.reaction_ms * (REACTION_SPREAD * self.dice.normal()).exp())
            .clamp(REACTION_MS.0.min(style.reaction_ms), REACTION_MS.1);
        ((ms / 1000.0 * TICKS_PER_SECOND as f32).round() as u64).max(1)
    }

    /// The ticks the bot, just dead, waits before it respawns, drawn once per death.
    pub fn respawn_ticks(&mut self, style: &BotStyle) -> u32 {
        if let Some(ticks) = self.respawn_ticks {
            return ticks;
        }
        let (low, high) = (style.respawn_min_ms as f32, style.respawn_max_ms as f32);
        // the short ones likelier: a player clicks soon, now and then later
        let u = self.dice.unit();
        let ms = low + (high - low) * u * u;
        let ticks = ((ms / 1000.0 * TICKS_PER_SECOND as f32).round() as u32).max(1);
        self.respawn_ticks = Some(ticks);
        ticks
    }

    pub fn using(&self) -> bool {
        self.using
    }

    pub fn set_using(&mut self, using: bool) {
        self.using = using;
    }

    /// The bot came back to life: the next death draws its time again.
    pub fn respawned(&mut self) {
        self.dead_ticks = 0;
        self.respawn_ticks = None;
    }

    /// The camera of a bot at `eyes` whose camera was `camera`, turned this tick toward
    /// `ideal`, the direction it means to look in (none: where it looks), `quick` when it only
    /// looks where it walks.
    pub fn aim(
        &mut self,
        style: &BotStyle,
        eyes: Vec3,
        camera: &Transform,
        ideal: Option<Vec3>,
        quick: bool,
    ) -> Transform {
        if !self.aimed {
            (self.yaw, self.pitch) = angles_of(camera.forward().as_vec3());
            self.aimed = true;
        }
        let ideal = ideal.filter(|ideal| ideal.length_squared() > 1e-6);
        // a new target: aimed at beside it first
        if let Some(ideal) = ideal {
            let new = self
                .last_ideal
                .is_none_or(|last| last.angle_between(ideal) > NEW_TARGET);
            if new && !quick {
                let error = style.aim_error.to_radians();
                self.offset =
                    Vec2::new(self.dice.normal() * error, self.dice.normal() * error * 0.5);
            }
        }
        self.last_ideal = ideal;
        // the hand corrects its error
        self.offset *= (-TICK_SECONDS / CORRECTION_SECONDS).exp();
        // the shake: a smooth noise around nothing, of spread `shake`
        let keep = (-TICK_SECONDS / SHAKE_SECONDS).exp();
        let spread = style.shake.to_radians() * (1.0 - keep * keep).sqrt();
        self.shake =
            self.shake * keep + Vec2::new(self.dice.normal(), self.dice.normal() * 0.6) * spread;

        let (want_yaw, want_pitch) = match ideal {
            Some(ideal) => angles_of(ideal),
            None => (self.yaw, self.pitch),
        };
        let want_yaw = want_yaw + self.offset.x + self.shake.x;
        let want_pitch = (want_pitch + self.offset.y + self.shake.y).clamp(-MAX_PITCH, MAX_PITCH);
        let (damping, mut stiffness) = style.spring();
        if quick {
            stiffness *= 1.4;
        }
        let fastest = style.turn_speed.to_radians();
        let step = TICK_SECONDS / AIM_STEPS as f32;
        for _ in 0..AIM_STEPS {
            let (yaw, speed) = spring_step(
                self.yaw,
                self.yaw_speed,
                wrap(want_yaw - self.yaw),
                (damping, stiffness, fastest),
                step,
            );
            (self.yaw, self.yaw_speed) = (wrap(yaw), speed);
            let (pitch, speed) = spring_step(
                self.pitch,
                self.pitch_speed,
                want_pitch - self.pitch,
                (damping, stiffness, fastest),
                step,
            );
            (self.pitch, self.pitch_speed) = (pitch.clamp(-MAX_PITCH, MAX_PITCH), speed);
        }
        Transform::from_translation(eyes).with_rotation(rotation_of(self.yaw, self.pitch))
    }

    /// The keys forward, backward, right and left of a bot that wants to go `ahead` along its
    /// camera and `aside` to its right (shares of its way): each goes down past its own share
    /// and up below a smaller one, and now and then, more often for a beginner, the fingers
    /// slip off them all for a tick or three, but while it runs.
    pub fn keys(&mut self, style: &BotStyle, ahead: f32, aside: f32, running: bool) -> [bool; 4] {
        if self.slip_ticks > 0 {
            self.slip_ticks -= 1;
            self.keys = [false; 4];
            return self.keys;
        }
        let moving = ahead.abs() + aside.abs() > 0.1;
        if moving && !running && self.dice.chance(0.012 * (1.0 - style.skill)) {
            self.slip_ticks = 1 + (self.dice.unit() * 3.0) as u32;
            self.keys = [false; 4];
            return self.keys;
        }
        for (key, along) in [ahead, -ahead, aside, -aside].into_iter().enumerate() {
            self.keys[key] = if self.keys[key] {
                along > self.release[key]
            } else {
                along > self.press[key]
            };
        }
        // never both of a pair
        if self.keys[0] && self.keys[1] {
            self.keys[1] = false;
        }
        if self.keys[2] && self.keys[3] {
            self.keys[3] = false;
        }
        self.keys
    }

    /// The gestures of a bot `idle` this tick (nothing to do, not moving), holding `slot`:
    /// after `IDLE_TICKS`, about `fidget` a minute. Anything to do ends them.
    pub fn fidget(&mut self, style: &BotStyle, idle: bool, slot: u32) -> Fidget {
        if !idle {
            self.idle_ticks = 0;
            let mut fidget = Fidget::default();
            // a slot held for fun is let go of at once
            if let Some((Gesture::Slot { back, .. }, _)) = self.gesture.take() {
                fidget.slot = Some(back);
            }
            return fidget;
        }
        self.idle_ticks = self.idle_ticks.saturating_add(1);
        let mut fidget = Fidget::default();
        match &mut self.gesture {
            Some((gesture, left)) => {
                let gesture = *gesture;
                *left = left.saturating_sub(1);
                let done = *left == 0;
                match gesture {
                    Gesture::Look { yaw, pitch } => fidget.look = Some((yaw, pitch)),
                    Gesture::Crouch => fidget.sneak = !done,
                    Gesture::Slot { slot: held, back } => {
                        fidget.slot = Some(if done { back } else { held })
                    }
                }
                if done {
                    self.gesture = None;
                }
            }
            None if self.idle_ticks >= IDLE_TICKS => {
                let per_tick = style.fidget / 60.0 / TICKS_PER_SECOND as f32;
                if self.dice.chance(per_tick) {
                    fidget = self.start_gesture(slot);
                }
            }
            None => {}
        }
        fidget
    }

    /// Starts a gesture of an idle bot holding `slot`.
    fn start_gesture(&mut self, slot: u32) -> Fidget {
        let roll = self.dice.unit();
        let ticks = |dice: &mut Dice, low: f32, high: f32| {
            (dice.between(low, high) * TICKS_PER_SECOND as f32) as u32 + 1
        };
        let mut fidget = Fidget::default();
        if roll < 0.5 {
            let yaw = wrap(self.yaw + self.dice.normal() * 50f32.to_radians());
            let pitch = (5.0 + self.dice.normal() * 12.0)
                .to_radians()
                .clamp(-MAX_PITCH, MAX_PITCH);
            let left = ticks(&mut self.dice, 1.0, 4.0);
            self.gesture = Some((Gesture::Look { yaw, pitch }, left));
            fidget.look = Some((yaw, pitch));
        } else if roll < 0.65 {
            // a hop: the key pressed once
            fidget.jump = true;
        } else if roll < 0.8 {
            let left = ticks(&mut self.dice, 0.2, 0.8);
            self.gesture = Some((Gesture::Crouch, left));
            fidget.sneak = true;
        } else {
            let other = (slot + 1 + (self.dice.unit() * 8.0) as u32) % 9;
            let left = ticks(&mut self.dice, 0.6, 2.0);
            self.gesture = Some((
                Gesture::Slot {
                    slot: other,
                    back: slot,
                },
                left,
            ));
            fidget.slot = Some(other);
        }
        fidget
    }
}

/// One step of `seconds` of a spring that pulls `at`, turning at `speed`, toward a point `off`
/// away, with its `damping`, `stiffness` and fastest speed: where it is and how fast it turns.
fn spring_step(
    at: f32,
    speed: f32,
    off: f32,
    (damping, stiffness, fastest): (f32, f32, f32),
    seconds: f32,
) -> (f32, f32) {
    let pull = stiffness * stiffness * off - 2.0 * damping * stiffness * speed;
    let speed = (speed + pull * seconds).clamp(-fastest, fastest);
    (at + speed * seconds, speed)
}

/// `angle` within -pi..pi.
fn wrap(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

/// The yaw and the pitch of the direction `look`, as `Hand::yaw` and `Hand::pitch`.
pub fn angles_of(look: Vec3) -> (f32, f32) {
    let look = look.normalize_or(Vec3::NEG_Z);
    (
        (-look.x).atan2(-look.z),
        (-look.y)
            .clamp(-1.0, 1.0)
            .asin()
            .clamp(-MAX_PITCH, MAX_PITCH),
    )
}

/// The rotation of a camera looking toward `yaw` and `pitch`, as the client's camera turns.
pub fn rotation_of(yaw: f32, pitch: f32) -> Quat {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_and_rotations_agree() {
        for (yaw, pitch) in [(0.0f32, 0.0f32), (1.2, 0.3), (-2.5, -0.8), (3.0, 1.2)] {
            let look = rotation_of(yaw, pitch) * Vec3::NEG_Z;
            let (y, p) = angles_of(look);
            assert!(
                wrap(y - yaw).abs() < 1e-4 && (p - pitch).abs() < 1e-4,
                "{yaw} {pitch}"
            );
        }
        // a yaw of 90 degrees looks toward -x, a positive pitch down
        let look = rotation_of(90f32.to_radians(), 0.5) * Vec3::NEG_Z;
        assert!(look.x < -0.8 && look.y < -0.4, "{look}");
    }

    #[test]
    fn the_same_seed_draws_the_same_numbers() {
        let (mut a, mut b, mut c) = (Dice::seeded(7), Dice::seeded(7), Dice::seeded(8));
        let draws = |dice: &mut Dice| (0..20).map(|_| dice.unit()).collect::<Vec<_>>();
        let (da, db, dc) = (draws(&mut a), draws(&mut b), draws(&mut c));
        assert_eq!(da, db);
        assert_ne!(da, dc);
        assert!(da.iter().all(|u| (0.0..1.0).contains(u)));
    }

    #[test]
    fn reaction_times_spread_around_their_median() {
        let style = BotStyle::default();
        let mut hand = Hand::seeded(3);
        let times: Vec<u64> = (0..400).map(|_| hand.reaction_ticks(&style)).collect();
        let mean = times.iter().sum::<u64>() as f32 / times.len() as f32;
        // 260 ms is 5.2 ticks
        assert!((4.5..6.2).contains(&mean), "{mean}");
        assert!(times.iter().any(|&t| t <= 4) && times.iter().any(|&t| t >= 7));
    }

    #[test]
    fn the_camera_goes_past_its_target_then_settles_on_it() {
        let style = BotStyle {
            shake: 0.0,
            aim_error: 0.0,
            ..BotStyle::default()
        };
        let mut hand = Hand::seeded(1);
        let camera = Transform::default();
        let target = rotation_of(60f32.to_radians(), 0.0) * Vec3::NEG_Z;
        let mut yaws = Vec::new();
        for _ in 0..30 {
            let camera = hand.aim(&style, Vec3::ZERO, &camera, Some(target), false);
            yaws.push(angles_of(camera.forward().as_vec3()).0.to_degrees());
        }
        // not at once, past it, then on it
        assert!(yaws[0] < 45.0, "{yaws:?}");
        assert!(yaws.iter().any(|&yaw| yaw > 60.5), "{yaws:?}");
        assert!(
            yaws[20..].iter().all(|&yaw| (yaw - 60.0).abs() < 0.5),
            "{yaws:?}"
        );
    }

    #[test]
    fn the_aim_error_and_the_shake_stay_within_a_body() {
        let style = BotStyle::of_skill(0.0);
        for seed in 0..20 {
            let mut hand = Hand::seeded(seed);
            let camera = Transform::default();
            let target = Vec3::new(1.0, -0.2, -3.0);
            let mut worst: f32 = 0.0;
            for tick in 0..60 {
                let camera = hand.aim(&style, Vec3::ZERO, &camera, Some(target), false);
                if tick >= 30 {
                    worst = worst.max(camera.forward().as_vec3().angle_between(target));
                }
            }
            // a body 0.6 across at 3 blocks is about 5.5 degrees each side
            assert!(
                worst.to_degrees() < 4.0,
                "seed {seed}: {}",
                worst.to_degrees()
            );
        }
    }

    #[test]
    fn a_style_out_of_sense_is_brought_back_within_it() {
        let style = BotStyle {
            reaction_ms: f32::NAN,
            overshoot: 5.0,
            respawn_min_ms: 4000,
            respawn_max_ms: 10,
            ..BotStyle::default()
        }
        .sanitized();
        assert_eq!(style.reaction_ms, BotStyle::default().reaction_ms);
        assert_eq!(style.overshoot, 0.6);
        assert_eq!((style.respawn_min_ms, style.respawn_max_ms), (4000, 4000));
    }
}
