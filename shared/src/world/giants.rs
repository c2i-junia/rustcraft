//! The giants (`docs/rfcs/giants.md`): very large creatures of three families, one kind each
//! (`MobKind::is_giant`), every one at any size. What a giant is rides on its `ServerMob`
//! (`ServerMob::giant`), saved and sent: its size and what it does (`GiantPose`). The server
//! moves it (`server::mob::giants`); the clients draw its model scaled, play the clip of its
//! pose, and feel the ground shake under its steps (`Quake`).

use std::ops::RangeInclusive;

use bevy::math::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::MobKind;
use crate::content::MobClip;
use crate::features::FeatureCodec;

/// The smallest and the largest a giant is, in blocks (`Giant::size`).
pub const SIZE_RANGE: RangeInclusive<f32> = 8.0..=128.0;

/// The names of the families as `/giant` writes them, and their kinds.
pub const FAMILIES: [(&str, MobKind); 3] = [
    ("titan", MobKind::Titan),
    ("wyrm", MobKind::EmberWyrm),
    ("behemoth", MobKind::Behemoth),
];

/// The words `/giant` takes first, for its usage: the names of `FAMILIES`, which summon one, and
/// `kill`, which fells the giant nearest to its author.
pub const GIANT_WORDS: [&str; 4] = [FAMILIES[0].0, FAMILIES[1].0, FAMILIES[2].0, "kill"];

/// The giant kind of the family `name` (`FAMILIES`).
pub fn family(name: &str) -> Option<MobKind> {
    FAMILIES
        .iter()
        .find(|(family, _)| *family == name)
        .map(|&(_, kind)| kind)
}

/// `size` brought within `SIZE_RANGE`; the smallest for a size that is not a number.
pub fn clamp_size(size: f32) -> f32 {
    if size.is_nan() {
        return *SIZE_RANGE.start();
    }
    size.clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end())
}

/// How much slower than as built a giant plays its clips that play once (`Giant::tempo`): as
/// the square root of its scale, within these bounds, so that a titan of a hundred blocks does
/// not stomp in a second and a half, nor one of eight in half a second.
pub const TEMPO_RANGE: RangeInclusive<f32> = 0.8..=2.5;

/// Where a wyrm's mouth is as it breathes, in its model's axes at its native size (`left`, `up`,
/// `forward`, in blocks from the bottom-centre of its box: `model_point`). Its breath comes out
/// of there, on the server as on the clients.
pub const WYRM_MOUTH: Vec3 = Vec3::new(0.0, 1.8, 8.3);

/// Where a point of a giant's model is in the world: `local` in the model's axes at its native
/// size (`x` its left, `y` up, `z` its front, from the bottom-centre of its box), for a giant
/// whose feet are at `feet`, turned by `rotation` and drawn at `scale`.
pub fn model_point(feet: Vec3, rotation: Quat, scale: f32, local: Vec3) -> Vec3 {
    feet + rotation * local * scale
}

/// What a giant does, which the clients play as the clip of the same name
/// (`GiantPose::clip`). Append only: sent by index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GiantPose {
    #[default]
    Idle,
    Walk,
    Roar,
    Stomp,
    Sweep,
    Throw,
    Fly,
    Breath,
    Land,
    Charge,
    Stunned,
    /// It falls dead, and lies as it fell.
    Fall,
    Bite,
}

impl GiantPose {
    /// The clip of its model a giant in this pose plays.
    pub fn clip(self) -> MobClip {
        match self {
            GiantPose::Idle => MobClip::Idle,
            GiantPose::Walk => MobClip::Walk,
            GiantPose::Roar => MobClip::Roar,
            GiantPose::Stomp => MobClip::Stomp,
            GiantPose::Sweep => MobClip::Sweep,
            GiantPose::Throw => MobClip::Throw,
            GiantPose::Fly => MobClip::Fly,
            GiantPose::Breath => MobClip::Breath,
            GiantPose::Land => MobClip::Land,
            GiantPose::Charge => MobClip::Charge,
            GiantPose::Stunned => MobClip::Stunned,
            GiantPose::Fall => MobClip::Fall,
            GiantPose::Bite => MobClip::Bite,
        }
    }

    /// The poses a giant of `kind` takes, which its model has the clips of: none for a kind
    /// that is not a giant.
    pub fn of_kind(kind: MobKind) -> &'static [GiantPose] {
        use GiantPose::*;
        match kind {
            MobKind::Titan => &[Idle, Walk, Roar, Stomp, Sweep, Throw, Fall],
            MobKind::EmberWyrm => &[Idle, Walk, Roar, Fly, Breath, Land, Fall, Bite],
            MobKind::Behemoth => &[Idle, Walk, Roar, Charge, Stunned, Fall],
            _ => &[],
        }
    }
}

/// What a giant is, beside what every mob is (`ServerMob::giant`): its size, and what it does.
/// The rest is the server's alone (`GiantMind`), neither saved nor sent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Giant {
    /// Its size in blocks: the height of a titan or a behemoth standing, the wingspan of a
    /// wyrm. Its model is drawn and its box made at `scale` (`size / native`).
    pub size: f32,
    /// What it does, which the clients play.
    pub pose: GiantPose,
    /// How many poses it started, wrapping: a client that sees it change starts the clip of the
    /// pose again, even the same pose (a second roar).
    pub poses: u8,
    /// Where its attack goes: the way of its breath, the target of its throw.
    pub aim: Vec3,
    /// What the server keeps of it from one tick to the next.
    #[serde(skip)]
    pub mind: GiantMind,
}

impl Giant {
    /// A giant of `size` blocks, standing idle.
    pub fn new(size: f32) -> Self {
        Self {
            size,
            pose: GiantPose::Idle,
            poses: 0,
            aim: Vec3::ZERO,
            mind: GiantMind::default(),
        }
    }

    /// How much bigger than its model as built a giant of `kind` is drawn (`GiantProps::native`).
    pub fn scale(&self, kind: MobKind) -> f32 {
        match kind.native_size() {
            Some(native) if native > 0.0 && self.size.is_finite() => self.size / native,
            _ => 1.0,
        }
    }

    /// How many times slower than as built it plays its clips that play once, and the server
    /// times what happens in them: the square root of its scale, within `TEMPO_RANGE`.
    pub fn tempo(&self, kind: MobKind) -> f32 {
        self.scale(kind)
            .max(0.0)
            .sqrt()
            .clamp(*TEMPO_RANGE.start(), *TEMPO_RANGE.end())
    }

    /// Its points of health: those of its kind at its native size, times its scale to the power
    /// 1.5, at least one.
    pub fn health(&self, kind: MobKind) -> u32 {
        let scaled = kind.health() as f32 * self.scale(kind).powf(1.5);
        (scaled.round() as u32).max(1)
    }

    /// Starts `pose`, which counts as a new one (`poses`) when it differs from the one it is in
    /// or plays once: a second roar is heard again. Returns whether it started one.
    pub fn take_pose(&mut self, pose: GiantPose) -> bool {
        if pose == self.pose && !pose.clip().plays_once() {
            return false;
        }
        self.pose = pose;
        self.poses = self.poses.wrapping_add(1);
        true
    }
}

/// What the server keeps of a giant from one tick to the next: neither saved nor sent, a giant
/// loaded starting afresh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GiantMind {
    /// Where it lives: what a wyrm circles, where a walker comes back to. Set the first time it
    /// thinks.
    pub home: Option<Vec3>,
    /// Where a walker walks to, its feet there.
    pub goal: Option<Vec3>,
    /// Ticks left of what it does now: a pause, a pose.
    pub wait: u32,
    /// How far through its walk cycle it is, in cycles: a foot lands at each half.
    pub gait: f32,
    /// How fast it goes over the ground now, in blocks a second.
    pub speed: f32,
    /// The angle of a wyrm about its home, in radians.
    pub angle: f32,
    /// Ticks it walked without getting nearer its goal: past a while, it gives the goal up.
    pub stuck: u32,
}

/// A blow the ground takes that the players feel (`docs/rfcs/giants.md`, Quake): the step of
/// a giant, a slam, a landing, a fall. Sent to the players within `power * QUAKE_REACH` blocks
/// of `at` in the envelope of the features (`FeatureCodec`): the client shakes its camera, plays
/// a boom once the sound came, and raises a ring of dust.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Quake {
    pub at: Vec3,
    /// How hard: the size of the giant for a step, in blocks.
    pub power: f32,
    pub kind: QuakeKind,
}

/// A blow of a giant that hurts a player, which the death screen names
/// (`DeathCause::Giant`). Append only: sent by index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GiantBlow {
    /// A titan's foot slammed down.
    Stomp,
    /// A titan's fist swept along the ground.
    Sweep,
    /// A titan's boulder bursting.
    Boulder,
    /// A wyrm's fire.
    Breath,
    /// A wyrm's jaws.
    Bite,
    /// A wyrm falling dead.
    Crash,
    /// A behemoth's charge.
    Charge,
}

impl GiantBlow {
    pub const ALL: [GiantBlow; 7] = [
        GiantBlow::Stomp,
        GiantBlow::Sweep,
        GiantBlow::Boulder,
        GiantBlow::Breath,
        GiantBlow::Bite,
        GiantBlow::Crash,
        GiantBlow::Charge,
    ];
}

/// What made a quake, which sets its boom. Append only: sent by index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuakeKind {
    /// A footfall.
    Step,
    /// A foot or a fist brought down hard.
    Slam,
    /// A flyer landing.
    Land,
    /// A giant falling, dead.
    Crash,
    /// Something thrown landing.
    Impact,
}

impl FeatureCodec for Quake {
    const FEATURE: &'static str = "rustcraft:core/quake";
}

/// How far a quake is felt, in blocks a unit of its power: the step of a titan of 16 blocks is
/// felt 192 blocks away.
pub const QUAKE_REACH: f32 = 12.0;

impl Quake {
    /// How far from `at` it is felt, in blocks.
    pub fn reach(&self) -> f32 {
        self.power.max(0.0) * QUAKE_REACH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_brought_within_the_range_of_the_giants() {
        assert_eq!(clamp_size(0.0), *SIZE_RANGE.start());
        assert_eq!(clamp_size(1e6), *SIZE_RANGE.end());
        assert_eq!(clamp_size(f32::NAN), *SIZE_RANGE.start());
        let inside = (SIZE_RANGE.start() + SIZE_RANGE.end()) / 2.0;
        assert_eq!(clamp_size(inside), inside);
    }

    #[test]
    fn a_pose_counts_once_but_a_clip_played_once_counts_each_time() {
        let mut giant = Giant::new(20.0);
        assert!(giant.take_pose(GiantPose::Walk));
        let walking = giant.poses;
        assert!(!giant.take_pose(GiantPose::Walk), "a loop goes on");
        assert_eq!(giant.poses, walking);
        assert!(giant.take_pose(GiantPose::Roar));
        assert!(giant.take_pose(GiantPose::Roar), "a second roar is heard");
        assert_ne!(giant.poses, walking);
    }

    #[test]
    fn a_bigger_giant_has_more_health() {
        for (_, kind) in FAMILIES {
            let native = kind.native_size().unwrap();
            let small = Giant::new(native);
            let big = Giant::new(native * 4.0);
            assert_eq!(small.health(kind), kind.health());
            assert!(big.health(kind) > small.health(kind) * 4, "{kind:?}");
        }
    }

    #[test]
    fn a_bigger_giant_plays_its_attacks_slower_within_bounds() {
        for (_, kind) in FAMILIES {
            let native = kind.native_size().unwrap();
            let tempo = |size: f32| Giant::new(size).tempo(kind);
            assert!(tempo(native * 4.0) > tempo(native), "{kind:?}");
            assert!(tempo(native / 2.0) <= tempo(native), "{kind:?}");
            for size in [*SIZE_RANGE.start(), *SIZE_RANGE.end(), f32::NAN] {
                assert!(TEMPO_RANGE.contains(&tempo(size)), "{kind:?} {size}");
            }
        }
    }

    #[test]
    fn a_point_of_a_model_turns_and_grows_with_its_giant() {
        let feet = Vec3::new(10.0, 5.0, -3.0);
        let ahead = Vec3::new(0.0, 0.0, 2.0);
        assert_eq!(
            model_point(feet, Quat::IDENTITY, 3.0, ahead),
            feet + ahead * 3.0
        );
        let turned = model_point(
            feet,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            1.0,
            ahead,
        );
        assert!(
            turned.distance(feet + Vec3::X * 2.0) < 1e-4,
            "facing +x: {turned}"
        );
    }

    #[test]
    fn a_quake_comes_through_its_envelope() {
        let quake = Quake {
            at: Vec3::new(1.0, 2.0, 3.0),
            power: 16.0,
            kind: QuakeKind::Crash,
        };
        assert_eq!(Quake::decode(&quake.encode().unwrap()), Ok(quake));
    }

    #[test]
    fn every_family_is_a_giant_kind_with_a_native_size() {
        for (name, kind) in FAMILIES {
            assert!(kind.is_giant(), "{name}");
            assert_eq!(family(name), Some(kind));
            assert!(kind.native_size().is_some_and(|native| native > 0.0));
        }
        let giants = MobKind::ALL.into_iter().filter(|kind| kind.is_giant());
        assert_eq!(giants.count(), FAMILIES.len());
    }

    #[test]
    fn every_pose_of_a_giant_plays_a_clip_its_model_has() {
        for (_, kind) in FAMILIES {
            let clips = &kind.props().clips;
            for pose in GiantPose::of_kind(kind) {
                assert!(clips.contains(&pose.clip()), "{kind:?} {pose:?}");
            }
            assert!(
                GiantPose::of_kind(kind).contains(&GiantPose::Idle),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_giant_keeps_its_size_and_pose_through_a_save_and_a_mob_saved_before_the_giants_loads() {
        use crate::world::ServerMob;
        let pretty = |mob: &ServerMob| {
            ron::ser::to_string_pretty(mob, ron::ser::PrettyConfig::new()).unwrap()
        };
        let mut titan = ServerMob::new_giant(MobKind::Titan, Vec3::ZERO, 48.0);
        titan.giant.as_mut().unwrap().take_pose(GiantPose::Roar);
        let loaded: ServerMob = ron::from_str(&pretty(&titan)).unwrap();
        let (saved, loaded_giant) = (titan.giant.clone().unwrap(), loaded.giant.clone().unwrap());
        assert_eq!(
            (loaded_giant.size, loaded_giant.pose, loaded_giant.poses),
            (saved.size, saved.pose, saved.poses)
        );
        assert_eq!(loaded.max_health(), titan.max_health());
        assert_eq!(loaded.kind_box(), titan.kind_box());
        // a mob of a world saved before the giants has no `giant`
        let sheep = pretty(&ServerMob::new(MobKind::Sheep, Vec3::ZERO));
        let before: Vec<&str> = sheep
            .lines()
            .filter(|line| !line.trim_start().starts_with("giant:"))
            .collect();
        assert!(
            before.len() < sheep.lines().count(),
            "the field was written"
        );
        let loaded: ServerMob = ron::from_str(&before.join("\n")).unwrap();
        assert_eq!(loaded.giant, None);
    }
}
