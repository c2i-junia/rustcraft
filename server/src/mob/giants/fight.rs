//! What every family of giants does in a fight (`docs/rfcs/giants.md`, Families): its prey, the
//! blows it deals and the players it throws, its death, and what it leaves. Each family's own
//! attacks are in its module (`titan`, `wyrm`, `behemoth`), its numbers at the top of it.
//!
//! A giant's prey is its `ServerMob::target`: the player who struck it (`combat::wound`), or one
//! it saw. A giant fights no one in a Peaceful world. The fight's state is the server's alone
//! (`Fight`): neither saved nor sent, a giant loaded starts calm.

use bevy::math::{Vec3, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::game_mode::DamageSource;
use shared::players::Player;
use shared::world::giants::{Giant, GiantBlow, GiantPose, Quake, QuakeKind};
use shared::world::hostiles::{distance_to_box, is_prey, Difficulty};
use shared::world::{ChunkMap, ItemId, MobId, MobKind, MobTarget, ServerMob};

use super::crush;

/// The most points of health a blow of a giant takes, however big: a player in full armour
/// lives through one.
pub const MOST_DAMAGE: u32 = 36;
/// How long a giant lies where it fell once its clip is over, in seconds, before it is gone
/// (and a titan's cairn rises).
pub const LINGER_SECONDS: f32 = 3.0;
/// The most experience a giant leaves, however big.
const MOST_EXPERIENCE: u32 = 2500;
/// What a giant leaves, by its size in blocks: an iron ingot per `IRON_PER` blocks; from
/// `GOLD_FROM` a gold ingot per `GOLD_PER`; from `DIAMOND_FROM` a diamond per `DIAMOND_PER`.
const IRON_PER: f32 = 8.0;
const GOLD_FROM: f32 = 32.0;
const GOLD_PER: f32 = 24.0;
const DIAMOND_FROM: f32 = 64.0;
const DIAMOND_PER: f32 = 40.0;

/// What a giant does in a fight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Act {
    /// No fight: it wanders, or flies about its home.
    #[default]
    Calm,
    /// A pose that plays once, what happens in it timed by `Fight::clock`.
    Plays(GiantPose),
    /// A behemoth runs at where its prey was (`Fight::target`).
    Charge,
    /// A behemoth that ran into what it could not break.
    Stunned,
    /// A wyrm flies low at its prey, then breathes on it as it passes.
    Run,
    /// A wyrm climbs away after a run, and turns.
    Climb,
    /// A wyrm flies to the high ground it lands on (`Fight::target`).
    Landing,
    /// A wyrm stands on the ground, between its landing and its taking off.
    Grounded,
    /// It falls dead, then lies.
    Dying,
}

/// What the server keeps of a giant's fight from one tick to the next.
#[derive(Clone, Debug, Default)]
pub struct Fight {
    pub act: Act,
    /// Ticks since the act began.
    pub clock: u32,
    /// Ticks before it may attack again.
    pub rest: u32,
    /// Whether it roared at its prey yet.
    pub roared: bool,
    /// Where its act goes: the end of a charge, the spot a wyrm lands on.
    pub target: Option<Vec3>,
    /// The strafing runs of a wyrm since it last landed; the steps of its stay on the ground.
    pub runs: u32,
    pub stage: u32,
    /// Ticks a player stood at its feet.
    pub near: u32,
    /// Whether a wyrm stands on the ground.
    pub grounded: bool,
    /// A falling wyrm's speed down and the pull that brings it down as its clip strikes the
    /// ground, in blocks a second and a second squared.
    pub fall: (f32, f32),
    /// The players its act struck already: each is struck once by a blow.
    pub struck: Vec<PlayerId>,
}

impl Fight {
    /// Begins `act`, in `pose`.
    pub fn begin(&mut self, act: Act, giant: &mut Giant, pose: GiantPose) {
        self.act = act;
        self.clock = 0;
        self.struck.clear();
        giant.take_pose(pose);
    }

    /// Whether the act is at `seconds` of its clip (at its native tempo) now, for a giant
    /// playing it `tempo` times slower.
    pub fn at(&self, seconds: f32, tempo: f32) -> bool {
        self.clock == ticks(seconds, tempo)
    }

    /// Whether the act is past `seconds` of its clip.
    pub fn past(&self, seconds: f32, tempo: f32) -> bool {
        self.clock >= ticks(seconds, tempo)
    }

    /// Where it is in its clip, in seconds at the native tempo.
    pub fn seconds(&self, tempo: f32) -> f32 {
        self.clock as f32 * shared::WORLD_TICK_SECS / tempo.max(1e-3)
    }

    /// The fight is over: calm, its prey forgotten.
    pub fn calm(&mut self, mob: &mut ServerMob) {
        mob.target = MobTarget::None;
        *self = Fight {
            grounded: self.grounded,
            ..Fight::default()
        };
    }
}

/// The ticks `seconds` of a clip last for a giant playing it `tempo` times slower.
pub fn ticks(seconds: f32, tempo: f32) -> u32 {
    (seconds * tempo * shared::WORLD_TICKS_PER_SECOND as f32).round() as u32
}

/// What the giants of a tick did that the rest of the world takes after them.
#[derive(Default)]
pub struct Deeds {
    pub quakes: Vec<Quake>,
    /// The blasts: their centre, their power, and the blow they hurt the players as.
    pub blasts: Vec<(Vec3, f32, DamageSource)>,
    /// The boulders thrown, to add to the mobs.
    pub boulders: Vec<ServerMob>,
    /// The giants whose fall is over, to take out of the world with what they leave.
    pub ended: Vec<MobId>,
}

/// What a giant's tick may read and change of the world around it.
pub struct Around<'a> {
    pub chunks: &'a ChunkMap,
    pub players: &'a mut HashMap<PlayerId, Player>,
    pub backlog: &'a mut crush::Backlog,
    /// Whether the giants may break the world (`WorldRules::giant_breaking`): off, nothing is
    /// broken, set alight or built, and the blows still hurt.
    pub breaking: bool,
    pub difficulty: Difficulty,
    pub deeds: &'a mut Deeds,
    pub delta: f32,
}

impl Around<'_> {
    /// Queues what `crush` breaks, sets alight or builds, if the giants may break the world.
    pub fn crush(&mut self, crush: impl FnOnce(&ChunkMap, &mut crush::Backlog)) {
        if self.breaking {
            crush(self.chunks, self.backlog);
        }
    }

    /// Whether the giants fight in this world: not in a Peaceful one.
    pub fn fights(&self) -> bool {
        self.difficulty.has_hostiles()
    }

    pub fn quake(&mut self, at: Vec3, power: f32, kind: QuakeKind) {
        self.deeds.quakes.push(Quake { at, power, kind });
    }
}

/// The feet of `mob`: the bottom-centre of its box.
pub fn feet(mob: &ServerMob) -> Vec3 {
    mob.position - Vec3::Y * mob.height / 2.0
}

/// The prey of `mob`, if it still is one: the player it is angry at, alive, hurt by blows, and
/// within `forget` blocks of it. A prey lost, it calms down (`Fight::calm`).
pub fn prey(mob: &mut ServerMob, fight: &mut Fight, around: &Around, forget: f32) -> Option<Vec3> {
    let MobTarget::Player(id) = mob.target else {
        return None;
    };
    let found = around
        .players
        .get(&id)
        .filter(|player| is_prey(player) && around.fights())
        .map(|player| player.position)
        .filter(|at| at.distance(mob.position) <= forget);
    if found.is_none() {
        fight.calm(mob);
    }
    found
}

/// The player nearest to `from` for which `near` holds, that a giant may take as its prey.
pub fn nearest_prey(
    around: &Around,
    from: Vec3,
    near: impl Fn(&Player) -> bool,
) -> Option<PlayerId> {
    if !around.fights() {
        return None;
    }
    around
        .players
        .values()
        .filter(|player| is_prey(player) && near(player))
        .min_by(|a, b| {
            let (a, b) = (a.position.distance(from), b.position.distance(from));
            a.total_cmp(&b)
        })
        .map(|player| player.id)
}

/// The points of health a blow of a giant of `scale` takes, whose kind takes `base` at its
/// native size: more the bigger, as the square root of its scale, within `1..=MOST_DAMAGE`, and
/// as the difficulty of the world makes a hostile's.
pub fn damage(base: f32, scale: f32, difficulty: Difficulty) -> u32 {
    let scaled = (base * scale.max(0.0).sqrt()).round();
    difficulty.strike_damage((scaled as u32).clamp(1, MOST_DAMAGE))
}

/// The velocity a giant of `scale` throws a player at from `from`: `across` blocks a second
/// away along the ground and `up` blocks a second up at its native size, a little more the
/// bigger.
pub fn throw_velocity(from: Vec3, at: Vec3, (across, up): (f32, f32), scale: f32) -> Vec3 {
    let grow = scale.max(0.0).powf(0.25);
    let away = (at - from).with_y(0.0).normalize_or(Vec3::X);
    (away * across + Vec3::Y * up) * grow
}

/// A `blow` of a giant of `kind` and `scale`: each player `reaches` holds for and not struck yet
/// in this act takes `base` damage (`damage`) and is thrown away from `from`
/// (`throw_velocity`). Returns how many it struck.
pub fn strike(
    around: &mut Around,
    fight: &mut Fight,
    (kind, scale, blow): (MobKind, f32, GiantBlow),
    reaches: impl Fn(&Player) -> bool,
    (base, from, throw): (f32, Vec3, (f32, f32)),
) -> usize {
    let points = damage(base, scale, around.difficulty);
    let mut struck = 0;
    for player in around.players.values_mut() {
        if !is_prey(player) || fight.struck.contains(&player.id) || !reaches(player) {
            continue;
        }
        fight.struck.push(player.id);
        player.hurt(points, DamageSource::Giant(kind, blow));
        player.launch(throw_velocity(from, player.position, throw, scale));
        struck += 1;
    }
    struck
}

/// Whether `player`'s box comes within `radius` of `point`.
pub fn within(player: &Player, point: Vec3, radius: f32) -> bool {
    distance_to_box(point, player.position, player.half_size()) <= radius
}

/// How far `player` is from `point` along the ground.
pub fn across(player: &Player, point: Vec3) -> f32 {
    player.position.xz().distance(point.xz())
}

/// How a family falls dead: how long its clip lasts and when it strikes the ground, in seconds
/// at its native tempo.
pub struct FallClip {
    pub length: f32,
    pub crash: f32,
}

/// What the fall of a dying giant came to this tick.
#[derive(Debug, PartialEq, Eq)]
pub enum Dying {
    Falling,
    /// It struck the ground now.
    Crashed,
    /// It lay long enough: it is to be taken out of the world (`Deeds::ended`).
    Over,
}

/// One tick of a giant dead: it begins its fall (`GiantPose::Fall`) once, strikes the ground
/// at its clip's time, and lies, its box where it stood, until `LINGER_SECONDS` after its clip.
pub fn dying(mob: &mut ServerMob, giant: &mut Giant, fight: &mut Fight, clip: &FallClip) -> Dying {
    mob.velocity = Vec3::ZERO;
    giant.mind.speed = 0.0;
    if fight.act != Act::Dying {
        fight.begin(Act::Dying, giant, GiantPose::Fall);
        return Dying::Falling;
    }
    fight.clock += 1;
    let tempo = giant.tempo(mob.kind);
    if fight.at(clip.crash, tempo) {
        Dying::Crashed
    } else if fight.clock >= ticks(clip.length, tempo) + ticks(LINGER_SECONDS, 1.0) {
        Dying::Over
    } else {
        Dying::Falling
    }
}

/// What a giant of `size` blocks leaves besides what its kind drops: iron, then gold and
/// diamonds from the sizes of `GOLD_FROM` and `DIAMOND_FROM`.
pub fn spoils(size: f32) -> Vec<(ItemId, u32)> {
    let count = |per: f32| (size / per).round().max(1.0) as u32;
    let mut spoils = vec![(ItemId::IronIngot, count(IRON_PER))];
    if size >= GOLD_FROM {
        spoils.push((ItemId::GoldIngot, count(GOLD_PER)));
    }
    if size >= DIAMOND_FROM {
        spoils.push((
            ItemId::Diamond,
            (size / DIAMOND_PER).floor().max(1.0) as u32,
        ));
    }
    spoils
}

/// The experience a giant leaves: its kind's, grown with its scale as its health is, up to
/// `MOST_EXPERIENCE`.
pub fn experience(mob: &ServerMob) -> u32 {
    let scale = mob
        .giant
        .as_ref()
        .map_or(1.0, |giant| giant.scale(mob.kind));
    let scaled = mob.experience() as f32 * scale.max(0.0).powf(1.5);
    (scaled.round() as u32).clamp(1, MOST_EXPERIENCE)
}

/// Turns `rotation` toward `to` from `from`, at most `most` radians; returns how far it is still
/// off, in radians.
pub fn turn_toward(rotation: &mut bevy::math::Quat, from: Vec3, to: Vec3, most: f32) -> f32 {
    let way = (to - from).xz();
    if way.length_squared() < 1e-6 {
        return 0.0;
    }
    let yaw = super::yaw_of(*rotation);
    let off = super::wrap(way.x.atan2(way.y) - yaw);
    *rotation = bevy::math::Quat::from_rotation_y(yaw + off.clamp(-most, most));
    (off.abs() - most).max(0.0)
}

/// A random point within `radius` of `centre` along the ground.
pub fn around_point(centre: Vec3, radius: f32, rng: &mut impl Rng) -> Vec3 {
    let angle = rng.gen_range(0.0..std::f32::consts::TAU);
    let length = radius * rng.gen_range(0.3_f32..1.0).sqrt();
    centre + Vec3::new(angle.sin(), 0.0, angle.cos()) * length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bigger_giant_strikes_harder_within_bounds_and_leaves_more() {
        let hard = Difficulty::Normal;
        assert!(damage(8.0, 4.0, hard) > damage(8.0, 1.0, hard));
        assert!(damage(8.0, 1e6, hard) <= hard.strike_damage(MOST_DAMAGE));
        assert!(damage(0.0, 1.0, hard) >= 1);
        let total = |size| spoils(size).iter().map(|(_, n)| n).sum::<u32>();
        assert!(total(100.0) > total(16.0));
        let has = |size, item| spoils(size).iter().any(|&(i, _)| i == item);
        assert!(!has(16.0, ItemId::Diamond) && has(100.0, ItemId::Diamond));
        assert!(!has(16.0, ItemId::GoldIngot) && has(GOLD_FROM, ItemId::GoldIngot));
    }

    #[test]
    fn a_throw_goes_away_from_the_blow_and_up_harder_for_a_bigger_giant() {
        let from = Vec3::ZERO;
        let at = Vec3::new(3.0, 0.0, 4.0);
        let thrown = throw_velocity(from, at, (10.0, 5.0), 1.0);
        assert!(thrown.xz().dot(at.xz()) > 0.0 && thrown.y > 0.0);
        assert!(throw_velocity(from, at, (10.0, 5.0), 8.0).length() > thrown.length());
    }
}
