//! The weight of the blows (`docs/design/combat.md`, B1 and B2). A blow the server confirms
//! (`PlayerStruck`, or the hurt of a mob the local player just struck) holds the drawn poses of
//! the two bodies and the local camera a moment (the hitstop, `hold_ms`); a killing blow then
//! slows the local view a little; a blow received kicks the camera the way it came. Only the
//! picture holds: the simulation, the prediction and the network go on, and the camera, once let
//! go, catches up with the eye.
//!
//! The swings are seen here too (`Swung`): the local player's at its click, as the recharge
//! counts it (`melee::Recharge`), the others' when their arm starts to strike.

use bevy::prelude::*;
use shared::players::melee::{Recharge, StruckKind, WeaponClass};
use shared::players::{melee, Player};
use shared::world::{CombatStyle, ItemId};

use super::hand::HeldItem;
use super::CurrentPlayerMarker;
use crate::audio::SwingWeight;
use crate::camera::staging::{CameraAway, SpectatorCamera, WatchMode};
use crate::camera::{CameraController, ViewSettings};
use crate::mob::strikes::PlayerStruckSeen;
use crate::mob::{Mob, MobHold, MobHurt};

/// How long a blow on a player of `kind` holds the picture, in ms: a light one briefly, a
/// critical one or a finisher longer, a held blow, a riposte or a guard knocked down or broken
/// longer still, a perfect parry more, and a killing blow longest. A momentum blow and a wall
/// splat hold as a critical blow, a plunge's shockwave and a stab in the back as a held blow, a
/// sweep, a hook and a shove a little more than a light blow; a tech, and a blow dodged or on a
/// shielded target, which met nothing, hold nothing.
pub fn hold_ms(kind: StruckKind) -> u32 {
    match kind {
        StruckKind::Tech | StruckKind::Dodged | StruckKind::Shielded => 0,
        StruckKind::Plain | StruckKind::Parried => 55,
        StruckKind::Sweep | StruckKind::Hooked | StruckKind::Shove => 75,
        StruckKind::Critical | StruckKind::Finisher | StruckKind::Splat | StruckKind::Momentum => {
            95
        }
        StruckKind::ShieldDown
        | StruckKind::GuardBroken
        | StruckKind::Held
        | StruckKind::Riposte
        | StruckKind::Plunge
        | StruckKind::Backstab => 115,
        StruckKind::PerfectParry => 140,
        StruckKind::Kill => 170,
    }
}

/// How long a blow of the local player on a mob holds the picture, in ms: shorter than on a
/// player, a critical one a little longer.
pub fn mob_hold_ms(critical: bool) -> u32 {
    if critical {
        70
    } else {
        40
    }
}

/// How long the local view is slowed after the hold of a killing blow it struck or took, in ms,
/// and how fast it goes meanwhile.
pub const KILL_SLOW_MS: u32 = 250;
pub const KILL_SLOW_RATE: f32 = 0.25;
/// How long the bodies of a duel the spectator camera follows go slowed after its killing blow,
/// in ms (`camera::staging`, F2 of `docs/design/combat.md`).
pub const WATCHED_KILL_SLOW_MS: u32 = 1200;

/// How long after a swing of the local player the hurt of a mob within its reach is taken for
/// its blow, in seconds: the server's answer comes a ping later.
const LOCAL_BLOW_WINDOW: f32 = 0.5;

/// How fast the camera let go catches up with the eye, as an exponential rate.
const CATCH_UP: f32 = 25.0;
/// A camera behind the eye by more than this, in blocks, jumps to it: the player was taken
/// elsewhere.
const MAX_LAG: f32 = 1.5;

/// How far the camera turns, in degrees, and is shoved, in blocks, at the top of the kick of a
/// blow received, and how long the kick lasts, in seconds, its first `KICK_RISE` going out.
const KICK_DEGREES: f32 = 2.5;
const KICK_SHOVE: f32 = 0.06;
const KICK_SECONDS: f32 = 0.2;
const KICK_RISE: f32 = 0.03;

/// A hold of the picture: how long it stands still, then how long it goes slowed, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hold {
    held: f32,
    slowed: f32,
}

impl Hold {
    /// Holds the picture `held_ms`, then slows it `slowed_ms`; a hold under way is lengthened,
    /// never shortened.
    pub fn start(&mut self, held_ms: u32, slowed_ms: u32) {
        self.held = self.held.max(held_ms as f32 / 1000.0);
        self.slowed = self.slowed.max(slowed_ms as f32 / 1000.0);
    }

    /// Moves the hold `delta` seconds on, and gives how many seconds the picture goes meanwhile:
    /// none while it holds, a quarter while it is slowed, all once it is over.
    pub fn advance(&mut self, delta: f32) -> f32 {
        let held = delta.min(self.held);
        self.held -= held;
        let slowed = (delta - held).min(self.slowed);
        self.slowed -= slowed;
        slowed * KILL_SLOW_RATE + (delta - held - slowed)
    }

    /// Whether the picture stands still.
    pub fn holds(&self) -> bool {
        self.held > 0.0
    }

    pub fn is_over(&self) -> bool {
        self.held <= 0.0 && self.slowed <= 0.0
    }
}

/// The hold of the drawn pose of a player (`model::animate_players_system`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseHold(pub Hold);

/// The local player swung (`melee::Recharge::step` made a swing of this input), holding `held`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct LocalSwing {
    pub held: Option<ItemId>,
}

/// A player swung a weapon: the local one at its click, another when its arm starts to strike.
/// Heard (`audio`) and followed by the trail of the blade (`trails`).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Swung {
    pub entity: Entity,
    pub weight: SwingWeight,
    pub local: bool,
    /// Where the player is drawn.
    pub at: Vec3,
}

/// The swings of another player as its arm shows them: a press of its button, and each full
/// recharge while it stays down, as `melee::Recharge` counts the local player's; under crossing
/// blades, each blow its fencing counts (`Fencing::blows`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct SeenSwings(Recharge, Option<u8>);

/// When the local player last swung, in seconds of the game's clock, whatever it held.
#[derive(Resource, Default, Debug)]
pub struct LocalSwingClock(Option<f32>);

/// Turns the swings of the local player and those of the others' arms into `Swung`, for the
/// weapons that whoosh (`SwingWeight::of`).
#[allow(clippy::type_complexity)]
pub fn see_swings(
    mut commands: Commands,
    time: Res<Time>,
    mut local_swings: MessageReader<LocalSwing>,
    mut clock: ResMut<LocalSwingClock>,
    mut players: Query<(
        Entity,
        &Player,
        &Transform,
        Option<&HeldItem>,
        Has<CurrentPlayerMarker>,
        Option<&mut SeenSwings>,
    )>,
    mut swung: MessageWriter<Swung>,
) {
    let delta_ms = (time.delta_secs() * 1000.0).round() as u64;
    let local_swing = local_swings.read().last().copied();
    if local_swing.is_some() {
        clock.0 = Some(time.elapsed_secs());
    }
    for (entity, player, transform, held, local, seen) in &mut players {
        let swing = if local {
            local_swing.map(|swing| swing.held)
        } else {
            let held = held.and_then(|held| held.item());
            let Some(mut seen) = seen else {
                commands.entity(entity).insert(SeenSwings::default());
                continue;
            };
            let classic = seen.0.step(held, player.is_swinging, delta_ms).is_some();
            let blows = player.fencing.blows;
            let struck = seen.1.replace(blows).is_some_and(|before| before != blows);
            let swung = match player.combat {
                CombatStyle::Classic => classic,
                CombatStyle::Crossed => struck,
            };
            swung.then_some(held)
        };
        if let Some(weight) = swing.and_then(|held| SwingWeight::of(WeaponClass::of(held))) {
            swung.write(Swung {
                entity,
                weight,
                local,
                at: transform.translation,
            });
        }
    }
}

/// The hold of the local camera, and its kick by a blow received, drawn over where the camera
/// is for one frame and taken off at the start of the next (`draw_the_held_view`).
#[derive(Resource, Default, Debug)]
pub struct ViewHold {
    hold: Hold,
    /// How far the camera drawn is from where it is: behind the eye while it holds.
    lag: Vec3,
    /// Where the camera was the frame before.
    last_eye: Option<Vec3>,
    /// The kick of the last blow received: the way it pushed, and the seconds since.
    kick: Option<(Vec3, f32)>,
    /// The camera before it was drawn held, to give back.
    known: Option<Transform>,
}

/// How far out a kick is `t` seconds after the blow, from 0 to 1: quickly out, slowly back.
pub fn kick_strength(t: f32) -> f32 {
    if t < KICK_RISE {
        t / KICK_RISE
    } else {
        let back = ((t - KICK_RISE) / (KICK_SECONDS - KICK_RISE)).min(1.0);
        (1.0 - back) * (1.0 - back)
    }
}

/// The turn of the camera kicked `strength` of the way by a blow pushing `toward`, its up being
/// `up`: the head tips the way it is pushed.
pub fn kick_turn(toward: Vec3, up: Vec3, strength: f32) -> Quat {
    let axis = up.cross(toward).normalize_or_zero();
    if axis == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    Quat::from_axis_angle(axis, KICK_DEGREES.to_radians() * strength)
}

/// Holds the pose of the player `entity` (`Hold::start`), giving it a `PoseHold` the first time.
fn hold_pose(
    commands: &mut Commands,
    entity: Entity,
    hold: Option<Mut<PoseHold>>,
    held_ms: u32,
    slowed_ms: u32,
) {
    match hold {
        Some(mut hold) => hold.0.start(held_ms, slowed_ms),
        None => {
            let mut hold = PoseHold::default();
            hold.0.start(held_ms, slowed_ms);
            commands.entity(entity).insert(hold);
        }
    }
}

/// Holds the pictures of each blow on a player the server tells of: the poses of its striker
/// and of its target, and the local camera when it is one of them, slowed after a killing blow.
/// A blow received by the local player kicks its camera, unless the motion is reduced. A wall
/// splat holds and kicks its target alone; a tech nothing. The killing blow of a fight the
/// spectator camera follows slows the two bodies longer, as a slow motion.
#[allow(clippy::type_complexity)]
pub fn weigh_player_blows(
    mut commands: Commands,
    mut struck: MessageReader<PlayerStruckSeen>,
    watch: Option<Res<SpectatorCamera>>,
    mut players: Query<(
        Entity,
        &Player,
        Option<&mut PoseHold>,
        Has<CurrentPlayerMarker>,
    )>,
    mut view: ResMut<ViewHold>,
    settings: Option<Res<ViewSettings>>,
) {
    let reduced = settings.is_some_and(|settings| settings.reduce_motion);
    for PlayerStruckSeen(blow) in struck.read() {
        let held = hold_ms(blow.kind);
        if held == 0 {
            continue;
        }
        let local = players
            .iter()
            .find(|(.., local)| *local)
            .map(|(_, player, ..)| player.id);
        // The thrower of a splat is not in it
        let striker = blow.kind.is_blow().then_some(blow.striker);
        let involved = local.is_some_and(|id| Some(id) == striker || id == blow.target);
        let watched = watch.as_deref().is_some_and(|watch| {
            matches!(watch.mode, WatchMode::Follow(id) if id == blow.striker || id == blow.target)
        });
        let slowed = match (blow.kind, involved, watched) {
            (StruckKind::Kill, _, true) => WATCHED_KILL_SLOW_MS,
            (StruckKind::Kill, true, false) => KILL_SLOW_MS,
            _ => 0,
        };
        let mut from = None;
        for (entity, player, hold, _) in &mut players {
            if player.id == blow.striker {
                from = Some(player.position);
            }
            if Some(player.id) != striker && player.id != blow.target {
                continue;
            }
            hold_pose(&mut commands, entity, hold, held, slowed);
        }
        if involved {
            view.hold.start(held, slowed);
        }
        if local == Some(blow.target) && !reduced {
            let toward = blow.at - from.unwrap_or(blow.at);
            if let Some(toward) = toward.try_normalize() {
                view.kick = Some((toward, 0.0));
            }
        }
    }
}

/// Holds the picture a little at each hurt of a mob the local player just swung at, within its
/// reach: its pose, the local camera and the clip of the mob.
#[allow(clippy::too_many_arguments)]
pub fn weigh_mob_blows(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<LocalSwingClock>,
    mut hurts: MessageReader<MobHurt>,
    mut local: Query<
        (&Player, Option<&HeldItem>, Option<&mut PoseHold>, Entity),
        With<CurrentPlayerMarker>,
    >,
    mobs: Query<(Entity, &Mob, &Transform)>,
    mut view: ResMut<ViewHold>,
) {
    let swung = clock
        .0
        .is_some_and(|at| time.elapsed_secs() - at <= LOCAL_BLOW_WINDOW);
    let Ok((player, held, hold, entity)) = local.single_mut() else {
        hurts.clear();
        return;
    };
    if !swung {
        hurts.clear();
        return;
    }
    let reach = melee::reach(held.and_then(|held| held.item()));
    let mut longest = None;
    for hurt in hurts.read() {
        let size = hurt.kind.size();
        if hurt.at.distance(player.position) > reach + size.x.max(size.y) + 1.0 {
            continue;
        }
        let ms = mob_hold_ms(hurt.struck == Some(shared::players::melee::Strike::Critical));
        longest = longest.max(Some(ms));
        // The mob drawn nearest to where the server says it was hurt
        let mob = mobs
            .iter()
            .filter(|(_, mob, _)| mob.kind == hurt.kind)
            .map(|(entity, _, at)| (entity, at.translation.distance_squared(hurt.at)))
            .filter(|(_, distance)| *distance < 4.0)
            .min_by(|(_, a), (_, b)| a.total_cmp(b));
        if let Some((mob, _)) = mob {
            commands.entity(mob).try_insert(MobHold(ms as f32 / 1000.0));
        }
    }
    let Some(ms) = longest else {
        return;
    };
    view.hold.start(ms, 0);
    hold_pose(&mut commands, entity, hold, ms, 0);
}

/// Draws the camera held and kicked for the frame: while the hold lasts it stays where it was,
/// slowed it follows the eye at a quarter of its pace, and once let go it catches up. Taken off
/// at the start of the next frame (`give_the_held_view_back`), so the inputs, the aim and the
/// prediction never see it.
pub fn draw_the_held_view(
    time: Res<Time>,
    mut view: ResMut<ViewHold>,
    away: Option<Res<CameraAway>>,
    mut camera: Query<(&mut Transform, &CameraController)>,
) {
    let Ok((mut transform, controller)) = camera.single_mut() else {
        return;
    };
    let delta = time.delta_secs();
    let eye = transform.translation;
    let moved = view
        .last_eye
        .replace(eye)
        .map_or(Vec3::ZERO, |last| eye - last);
    let went = view.hold.advance(delta);
    if delta > 0.0 {
        view.lag += moved * (went / delta - 1.0);
    }
    if view.hold.is_over() {
        view.lag *= (-delta * CATCH_UP).exp();
    }
    if view.lag.length() > MAX_LAG || view.lag.length() < 1e-4 || away.is_some_and(|away| away.0) {
        view.lag = Vec3::ZERO;
    }
    let kick = view.kick.as_mut().map(|(toward, t)| {
        *t += delta;
        (*toward, kick_strength(*t))
    });
    if view.kick.is_some_and(|(_, t)| t >= KICK_SECONDS) {
        view.kick = None;
    }
    if view.lag == Vec3::ZERO && kick.is_none() {
        return;
    }
    view.known = Some(*transform);
    transform.translation += view.lag;
    if let Some((toward, strength)) = kick {
        transform.translation += toward * KICK_SHOVE * strength;
        transform.rotation =
            kick_turn(toward, controller.gravity.up(), strength) * transform.rotation;
    }
}

/// Puts the camera back where it is, if it was drawn held the frame before.
pub fn give_the_held_view_back(
    mut view: ResMut<ViewHold>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    if let (Some(known), Ok(mut camera)) = (view.known.take(), camera.single_mut()) {
        *camera = known;
    }
}

/// Forgets the holds of an earlier session.
pub fn forget_held_view(mut view: ResMut<ViewHold>, mut clock: ResMut<LocalSwingClock>) {
    *view = ViewHold::default();
    clock.0 = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heavier_blow_holds_longer_and_a_kill_longest() {
        assert_eq!(hold_ms(StruckKind::Plain), 55);
        assert_eq!(hold_ms(StruckKind::Critical), 95);
        assert_eq!(hold_ms(StruckKind::Kill), 170);
        assert!(hold_ms(StruckKind::Parried) < hold_ms(StruckKind::ShieldDown));
        assert!(hold_ms(StruckKind::ShieldDown) < hold_ms(StruckKind::Kill));
        assert_eq!(hold_ms(StruckKind::Finisher), 95);
        assert_eq!(hold_ms(StruckKind::Held), 115);
        assert_eq!(hold_ms(StruckKind::PerfectParry), 140);
        assert_eq!(hold_ms(StruckKind::Momentum), 95);
        assert_eq!(hold_ms(StruckKind::Plunge), 115);
        assert!(hold_ms(StruckKind::Plain) < hold_ms(StruckKind::Sweep));
        assert_eq!(hold_ms(StruckKind::Backstab), 115);
        assert_eq!(hold_ms(StruckKind::Hooked), hold_ms(StruckKind::Shove));
        assert!(hold_ms(StruckKind::Plain) < hold_ms(StruckKind::Shove));
        // A mob's are short
        assert!(mob_hold_ms(true) < hold_ms(StruckKind::Critical));
        assert!(mob_hold_ms(false) < mob_hold_ms(true));
    }

    #[test]
    fn a_hold_stops_the_picture_then_slows_it_then_lets_it_go() {
        let mut hold = Hold::default();
        hold.start(50, 100);
        // Held: nothing goes
        assert_eq!(hold.advance(0.03), 0.0);
        // The rest of the hold, then a quarter of the slowed part
        assert!((hold.advance(0.03) - 0.01 * KILL_SLOW_RATE).abs() < 1e-6);
        assert!((hold.advance(0.08) - 0.08 * KILL_SLOW_RATE).abs() < 1e-6);
        assert!(!hold.is_over());
        // The last of the slowed part, then all of the time
        assert!((hold.advance(0.1) - (0.01 * KILL_SLOW_RATE + 0.09)).abs() < 1e-6);
        assert!(hold.is_over());
        assert_eq!(hold.advance(0.02), 0.02);
    }

    #[test]
    fn a_hold_under_way_is_lengthened_never_shortened() {
        let mut hold = Hold::default();
        hold.start(170, 0);
        hold.start(55, 0);
        assert_eq!(hold.advance(0.1), 0.0);
        assert!((hold.advance(0.1) - 0.03).abs() < 1e-6);
    }

    #[test]
    fn a_blow_holds_both_fighters_and_the_camera_of_the_local_one_and_kicks_it_away() {
        let mut app = App::new();
        app.add_message::<PlayerStruckSeen>()
            .init_resource::<ViewHold>()
            .add_systems(Update, weigh_player_blows);
        let mut spawn = |id, x: f32| {
            let at = Vec3::new(x, 64.0, 0.0);
            let player = Player::new(id, format!("p{id}"), at, Transform::default());
            app.world_mut().spawn(player).id()
        };
        let (me, foe, bystander) = (spawn(1, 0.0), spawn(2, 2.0), spawn(3, -5.0));
        app.world_mut()
            .entity_mut(me)
            .insert(CurrentPlayerMarker {});
        app.world_mut()
            .write_message(PlayerStruckSeen(shared::messages::PlayerStruck {
                striker: 2,
                target: 1,
                kind: StruckKind::Critical,
                at: Vec3::new(0.0, 64.0, 0.0),
            }));
        app.update();
        let held = |entity| {
            app.world()
                .get::<PoseHold>(entity)
                .is_some_and(|hold| hold.0.holds())
        };
        assert!(held(me) && held(foe) && !held(bystander));
        let view = app.world().resource::<ViewHold>();
        assert!(view.hold.holds());
        // Struck from +X, the camera is pushed toward -X
        let (toward, _) = view.kick.unwrap();
        assert!(toward.x < -0.99, "{toward}");
    }

    #[test]
    fn a_kick_goes_out_quickly_comes_back_slowly_and_ends() {
        assert_eq!(kick_strength(0.0), 0.0);
        assert_eq!(kick_strength(KICK_RISE), 1.0);
        assert!(kick_strength(0.1) > 0.0 && kick_strength(0.1) < 1.0);
        assert_eq!(kick_strength(KICK_SECONDS), 0.0);
    }

    #[test]
    fn a_kick_tips_the_head_the_way_the_blow_pushes() {
        let turn = kick_turn(Vec3::X, Vec3::Y, 1.0);
        let up = turn * Vec3::Y;
        assert!(up.x > 0.0 && up.y > 0.99, "{up}");
        // Pushed straight down, nothing to tip about
        assert_eq!(kick_turn(Vec3::NEG_Y, Vec3::Y, 1.0), Quat::IDENTITY);
    }
}
